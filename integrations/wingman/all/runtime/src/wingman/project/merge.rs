use super::{Project, SavedThread, VERSION, wire};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, hash_map::RandomState};
use std::hash::BuildHasher;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Default, PartialEq, Eq)]
pub(super) struct Versions {
    current: String,
    threads: BTreeMap<String, [u8; 32]>,
}
impl Versions {
    pub(super) fn contains(&self, id: &str) -> bool {
        self.threads.contains_key(id)
    }
}

pub(super) fn new_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    #[cfg(target_arch = "wasm32")]
    let epoch = (u128::from(js_sys::Date::now().to_bits()) << 64) | u128::from(js_sys::Math::random().to_bits());
    #[cfg(not(target_arch = "wasm32"))]
    let epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos());
    format!("{:016x}{serial:016x}", RandomState::new().hash_one((epoch, serial)))
}

fn fingerprint(thread: &SavedThread) -> Result<[u8; 32], String> {
    struct Hash(Sha256);
    impl std::io::Write for Hash {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut hash = Hash(Sha256::new());
    serde_json::to_writer(&mut hash, thread).map_err(|e| e.to_string())?;
    Ok(hash.0.finalize().into())
}

pub(super) fn identity(bytes: [u8; 32]) -> String {
    bytes.iter().flat_map(|b| [b >> 4, b & 15]).map(|n| char::from(b"0123456789abcdef"[usize::from(n)])).collect()
}

pub(super) fn read(value: &Value) -> Result<Project, String> {
    wire::check_size(value)?;
    if !value.get("version").and_then(Value::as_u64).is_some_and(|v| (1..=u64::from(VERSION)).contains(&v)) {
        return Err("This project's conversation format is newer or unsupported; its stored data has been left unchanged.".into());
    }
    let mut project = Project::deserialize(value).map_err(|e| format!("Cannot read saved conversations: {e}"))?;
    let mut ids = std::collections::BTreeSet::new();
    for (index, thread) in std::iter::once(&mut project.current).chain(&mut project.archives).enumerate() {
        // Compare and merge only portable messages, including threads from
        // another window that have never passed through the active panel.
        for batch in &mut thread.history {
            *batch = wire::messages(batch)?;
        }
        if thread.id.is_empty() {
            thread.id = format!("legacy-{index}-{}", identity(fingerprint(thread)?));
        }
        if thread.id.len() > 128 || !ids.insert(thread.id.clone()) {
            return Err("Saved conversations contain invalid or repeated thread identities.".into());
        }
    }
    Ok(project)
}

pub(super) fn versions(value: &Value) -> Result<Versions, String> {
    if value.is_null() {
        return Ok(Versions::default());
    }
    project_versions(&read(value)?)
}

fn project_versions(project: &Project) -> Result<Versions, String> {
    Ok(Versions {
        current: project.current.id.clone(),
        threads: std::iter::once(&project.current)
            .chain(&project.archives)
            .map(|t| Ok((t.id.clone(), fingerprint(t)?)))
            .collect::<Result<_, String>>()?,
    })
}

/// Independent windows may add threads, but must not overwrite another window's newer history.
pub(super) fn reconcile(local: Value, remote: &Value, base: &Versions) -> Result<Value, String> {
    Ok(merge_changes(&local, remote, base)?.unwrap_or(local))
}

/// An unchanged remote does not require a second copy of the local snapshot.
pub(super) fn merge_changes(local: &Value, remote: &Value, base: &Versions) -> Result<Option<Value>, String> {
    let remote = (!remote.is_null()).then(|| read(remote)).transpose()?;
    let remote_versions = remote.as_ref().map(project_versions).transpose()?.unwrap_or_default();
    if &remote_versions == base {
        return Ok(None);
    }
    if remote_versions.current != base.current && base.contains(&remote_versions.current) {
        return Err("Another window selected a different saved chat. Your conversation is retained; reload saved chats before saving.".into());
    }
    if local.is_null() {
        return Err(
            "Another window changed saved chats. Clearing this pane cannot delete that newer history; reload it or use Delete all chats explicitly."
                .into(),
        );
    }
    if base.threads.keys().any(|id| !remote_versions.threads.contains_key(id)) {
        return Err("Another window deleted saved chats. Your unsaved conversation is retained; copy it or discard it before reloading.".into());
    }
    let mut local = read(local)?;
    let remote = remote.ok_or("Another window cleared the saved conversations.")?;
    for mut incoming in std::iter::once(remote.current).chain(remote.archives) {
        let next = fingerprint(&incoming)?;
        if base.threads.get(&incoming.id) == Some(&next) {
            continue;
        }
        if incoming.id == local.current.id {
            let current = fingerprint(&local.current)?;
            if current == next {
                continue;
            }
            if base.threads.get(&incoming.id) == Some(&current) {
                local.current = incoming;
                continue;
            }
            local.current.id = new_id();
        }
        if let Some(existing) = local.archives.iter_mut().find(|t| t.id == incoming.id) {
            let current = fingerprint(existing)?;
            if current == next {
                continue;
            }
            if base.threads.get(&incoming.id) == Some(&current) {
                *existing = incoming;
                continue;
            }
            incoming.id = format!("conflict-{}", identity(next));
        }
        if !local.archives.iter().any(|t| t.id == incoming.id) {
            local.archives.push(incoming);
        }
    }
    if local.archives.len() > 1024 {
        return Err("The combined project has too many saved conversations.".into());
    }
    local.version = VERSION;
    let value = serde_json::to_value(local).map_err(|e| e.to_string())?;
    wire::check_size(&value)?;
    Ok(Some(value))
}
