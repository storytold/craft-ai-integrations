//! Remembers which files were checked, so that each app does not read gigabytes again.
//!
//! `verified-models.json` beside the shared store has one entry per file: its size, its time of
//! change and its SHA-256. An entry counts only while size and time are the same. The file saves
//! work and decides nothing else: without it, or with a damaged one, files are read again. Two apps
//! that write at once can lose an entry, which costs one more read.
//!
//! A path is resolved once, and the entry's name, its size and time, and the bytes all come from that
//! file. Resolved again for each of them, a link that changes meanwhile gives one file the SHA-256 of
//! another.
//!
//! shortcut: size and time stand for the file, as in the index of Git. A program that may write in a
//! model folder, and gives a file of the same size the same time, is not noticed. Such a program can
//! also change a file between the check and the loading, with or without this list. Add the file
//! system's own number for the file once the standard library gives one on Windows.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use craft_ai_native::owner_only;
use craft_ai_native::shared::SharedStore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::place::{key_of_resolved, resolved};

const FILE: &str = "verified-models.json";
/// A larger file is not ours, and is not read.
const MAX_BYTES: u64 = 1024 * 1024;
/// Most entries kept. Past this, the entries of files that are gone are dropped first.
const MAX_ENTRIES: usize = 2_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    size: u64,
    modified: Time,
    sha256: String,
}

/// Whole seconds since 1970, below zero for a time from before, and the nanoseconds after that second.
/// Not one number of nanoseconds: 1601, where the time of Windows starts, does not fit an `i64`. And
/// nothing coarser: two changes close together would look like none.
type Time = (i64, u32);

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
        let file = resolved(path);
        let entry = self.entries.get(&key(&file)?)?;
        let (size, modified) = stamp(&std::fs::metadata(&file).ok()?)?;
        (entry.size == size && entry.modified == modified)
            .then(|| entry.sha256.eq_ignore_ascii_case(sha256))
    }

    /// Reads the file and remembers its SHA-256. `None` when it cannot be read, when it changed or
    /// `path` led to another file while it was read, or when `cancel` was set.
    pub(crate) fn hash(
        &mut self,
        path: &Path,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Option<String> {
        let file = resolved(path);
        let mut input = std::fs::File::open(&file).ok()?;
        // Of the open file, not of its path: these are the bytes that are read.
        let before = stamp(&input.metadata().ok()?)?;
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
        if resolved(path) != file || stamp(&std::fs::metadata(&file).ok()?)? != before {
            return None;
        }
        // With the stamp from before the reading: the file may be replaced from here on.
        self.record_at(&file, before, &sha256);
        Some(sha256)
    }

    /// Adds the file to those on disk now, which another app may have written meanwhile.
    pub(crate) fn record(&mut self, path: &Path, sha256: &str) {
        let file = resolved(path);
        if let Some(stamp) = std::fs::metadata(&file).ok().as_ref().and_then(stamp) {
            self.record_at(&file, stamp, sha256);
        }
    }

    /// `file` is resolved already, as in [`key`].
    fn record_at(&mut self, file: &Path, (size, modified): (u64, Time), sha256: &str) {
        let Some(key) = key(file) else {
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
        self.save();
    }

    /// Drops what is recorded of the file, from the entries on disk now as [`record`](Self::record).
    pub(crate) fn remove(&mut self, path: &Path) {
        self.entries = read(&self.file);
        if key(&resolved(path)).is_some_and(|key| self.entries.remove(&key).is_some()) {
            self.save();
        }
    }

    fn save(&mut self) {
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

/// The name in the list of a file whose path is [`resolved`] already. `None` when that path is not
/// valid text: two such paths can look the same as text, so those files are read each time.
fn key(file: &Path) -> Option<String> {
    Some(key_of_resolved(file)).filter(|key| !key.contains(char::REPLACEMENT_CHARACTER))
}

/// Size and time of change. A time from before 1970 counts too: some programs that unpack or copy
/// files leave one, and without a stamp the file is never the model.
fn stamp(meta: &std::fs::Metadata) -> Option<(u64, Time)> {
    let seconds = |d: Duration| i64::try_from(d.as_secs()).ok();
    let modified = match meta.modified().ok()?.duration_since(UNIX_EPOCH) {
        Ok(after) => (seconds(after)?, after.subsec_nanos()),
        Err(before) => {
            let before = before.duration();
            match before.subsec_nanos() {
                0 => (-seconds(before)?, 0),
                nanos => (-seconds(before)? - 1, 1_000_000_000 - nanos),
            }
        }
    };
    Some((meta.len(), modified))
}
