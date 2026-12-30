//! Remembers which files were checked, so that each app does not read gigabytes again.
//!
//! `verified-models.json` beside the shared store has one entry per file, under its exact path: which
//! version of the file was read, and its SHA-256. An entry counts only while the path leads to that same
//! version ([`Version`]). The file saves work and decides nothing else: without it, or with a damaged
//! one, files are read again. Two apps that write at once can lose an entry, which costs one more read.
//!
//! A path is resolved once, and the entry's name, its version, and the bytes all come from that file.
//! Resolved again for each of them, a link that changes meanwhile gives one file the SHA-256 of another.
//!
//! shortcut: on Windows a program that writes other bytes into the same file, of the same length, and
//! then sets the time of change back is not noticed; a file put in its place is. Unix has a time for this
//! that no program can set. Windows has one too (`ChangeTime`), but no safe call for it: add it once the
//! standard library has one.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use craft_ai_native::owner_only;
use craft_ai_native::shared::SharedStore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::place::resolved;

const FILE: &str = "verified-models.json";
/// A larger file is not ours, and is not read.
const MAX_BYTES: u64 = 1024 * 1024;
/// Most entries kept. Past this, the entries of files that are gone are dropped first.
const MAX_ENTRIES: usize = 2_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    version: Version,
    sha256: String,
}

/// What tells one state of a file from every other: another file at the same path, however it got
/// there, or a change of this one, gives another version. A copy or a restore can keep size and
/// time of change, so those two are not enough.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Version {
    size: u64,
    modified: Time,
    /// The file system's own number for the file. Zero where it has none.
    id: u64,
    /// Unix: when the file system last changed anything of the file, which no program can set.
    /// Windows: when the file was made. Its file systems can use a number again.
    changed: Time,
}

impl Version {
    /// Of the open file, not of its path.
    fn of(file: &File) -> Option<Self> {
        let meta = file.metadata().ok()?;
        let (id, changed) = identity(file, &meta)?;
        Some(Self {
            size: meta.len(),
            modified: time(meta.modified().ok()?)?,
            id,
            changed,
        })
    }

    /// Of the file at `path` now.
    fn at(path: &Path) -> Option<Self> {
        Self::of(&File::open(path).ok()?)
    }

    /// Whether the file system tells files apart at all. When not, the file is read each time.
    fn is_certain(&self) -> bool {
        self.id != 0
    }
}

#[cfg(unix)]
fn identity(_file: &File, meta: &std::fs::Metadata) -> Option<(u64, Time)> {
    use std::os::unix::fs::MetadataExt;
    let nanos = u32::try_from(meta.ctime_nsec()).ok()?;
    Some((meta.ino(), (meta.ctime(), nanos)))
}

#[cfg(windows)]
fn identity(file: &File, meta: &std::fs::Metadata) -> Option<(u64, Time)> {
    // A file system without these numbers still has the file: it is read each time.
    let id = winapi_util::file::information(file).map_or(0, |info| info.file_index());
    Some((id, meta.created().ok().and_then(time).unwrap_or_default()))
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
        let entry = self.entries.get(file.to_str()?)?;
        let version = Version::at(&file)?;
        (version.is_certain() && entry.version == version)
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
        let mut input = File::open(&file).ok()?;
        // Of the open file: these are the bytes that are read.
        let before = Version::of(&input)?;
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
            progress(done, before.size);
        }
        let sha256: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if resolved(path) != file || Version::at(&file)? != before {
            return None;
        }
        // With the version that was read: the file may be replaced from here on.
        self.record(&file, before, &sha256);
        Some(sha256)
    }

    /// Adds the file to those on disk now, which another app may have written meanwhile. `file` is
    /// resolved, and `version` is the one whose bytes have this SHA-256. A path that is not valid text
    /// has no entry: two such paths can look the same as text, so those files are read each time.
    fn record(&mut self, file: &Path, version: Version, sha256: &str) {
        let Some(key) = file.to_str().filter(|_| version.is_certain()) else {
            return;
        };
        let entry = Entry {
            version,
            sha256: sha256.to_ascii_lowercase(),
        };
        self.entries = read(&self.file);
        self.entries.insert(key.to_owned(), entry);
        self.save();
    }

    /// Drops what is recorded of the file, from the entries on disk now.
    pub(crate) fn remove(&mut self, path: &Path) {
        self.entries = read(&self.file);
        let file = resolved(path);
        if file
            .to_str()
            .is_some_and(|key| self.entries.remove(key).is_some())
        {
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

/// A time from before 1970 counts too: some programs that unpack or copy files leave one, and without
/// a version the file is never the model.
fn time(time: SystemTime) -> Option<Time> {
    let seconds = |d: Duration| i64::try_from(d.as_secs()).ok();
    Some(match time.duration_since(UNIX_EPOCH) {
        Ok(after) => (seconds(after)?, after.subsec_nanos()),
        Err(before) => {
            let before = before.duration();
            match before.subsec_nanos() {
                0 => (-seconds(before)?, 0),
                nanos => (-seconds(before)? - 1, 1_000_000_000 - nanos),
            }
        }
    })
}
