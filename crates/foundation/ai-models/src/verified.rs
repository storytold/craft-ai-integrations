//! Remembers which files were checked, so that each app does not read gigabytes again.
//!
//! `verified-models.json` beside the shared store has one entry per file: its size, its time of
//! change and its SHA-256. An entry counts only while size and time are the same. The file saves
//! work and decides nothing else: without it, or with a damaged one, files are read again. Two apps
//! that write at once can lose an entry, which costs one more read.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

use craft_ai_native::owner_only;
use craft_ai_native::shared::SharedStore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::place::same_place_key;

const FILE: &str = "verified-models.json";
/// A larger file is not ours, and is not read.
const MAX_BYTES: u64 = 1024 * 1024;
/// Most entries kept. Past this, the entries of files that are gone are dropped first.
const MAX_ENTRIES: usize = 2_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    size: u64,
    /// Nanoseconds since 1970.
    modified: u64,
    sha256: String,
}

type Entries = BTreeMap<String, Entry>;

pub(crate) struct Verified {
    file: PathBuf,
    entries: Entries,
}

impl Verified {
    pub(crate) fn load(shared: &SharedStore) -> Self {
        let file = shared.path().with_file_name(FILE);
        let entries = read(&file);
        Self { file, entries }
    }

    /// Whether the file has this SHA-256, or `None` when it was never checked or changed since.
    pub(crate) fn matches(&self, path: &Path, sha256: &str) -> Option<bool> {
        let entry = self.entries.get(&key(path)?)?;
        let (size, modified) = stamp(path)?;
        (entry.size == size && entry.modified == modified)
            .then(|| entry.sha256.eq_ignore_ascii_case(sha256))
    }

    /// Reads the file and remembers its SHA-256. `None` when it cannot be read, changed while it
    /// was read, or `cancel` was set.
    pub(crate) fn hash(
        &mut self,
        path: &Path,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Option<String> {
        let before = stamp(path)?;
        let mut input = std::fs::File::open(path).ok()?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; 1024 * 1024];
        let mut done = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let read = input.read(&mut buffer).ok()?;
            if read == 0 {
                break;
            }
            hasher.update(buffer.get(..read)?);
            done += read as u64;
            progress(done, before.0);
        }
        let sha256: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if stamp(path)? != before {
            return None;
        }
        // With the stamp from before the reading: the file may be replaced from here on.
        self.record_at(path, before, &sha256);
        Some(sha256)
    }

    /// Adds the file to those on disk now, which another app may have written meanwhile.
    pub(crate) fn record(&mut self, path: &Path, sha256: &str) {
        if let Some(stamp) = stamp(path) {
            self.record_at(path, stamp, sha256);
        }
    }

    fn record_at(&mut self, path: &Path, (size, modified): (u64, u64), sha256: &str) {
        let Some(key) = key(path) else {
            return;
        };
        let sha256 = sha256.to_ascii_lowercase();
        let entry = Entry {
            size,
            modified,
            sha256,
        };
        self.entries = read(&self.file);
        self.entries.insert(key, entry);
        if self.entries.len() > MAX_ENTRIES {
            self.entries.retain(|path, _| Path::new(path).is_file());
        }
        if self.entries.len() > MAX_ENTRIES {
            return;
        }
        if let Ok(text) = serde_json::to_vec_pretty(&self.entries) {
            // Not being able to save costs only another read next time.
            let _ = owner_only::write_atomic(&self.file, &text);
        }
    }
}

fn read(file: &Path) -> Entries {
    let small = std::fs::metadata(file).is_ok_and(|m| m.len() <= MAX_BYTES);
    small
        .then(|| std::fs::read(file).ok())
        .flatten()
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default()
}

/// The file's name in the list. `None` when its path is not valid text: two such paths can look the
/// same as text, so those files are read each time.
fn key(path: &Path) -> Option<String> {
    Some(same_place_key(path)).filter(|key| !key.contains(char::REPLACEMENT_CHARACTER))
}

/// Size and time of change.
fn stamp(path: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((meta.len(), u64::try_from(modified.as_nanos()).ok()?))
}
