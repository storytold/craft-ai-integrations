//! Finds a model by its bytes, in any shared folder and under any name.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use craft_ai_core::AiError;

use crate::store::ModelStore;
use crate::verified::Verified;
use crate::walk::files_of_size;

/// One file of a model, as the app's own catalogue pins it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wanted<'a> {
    pub filename: &'a str,
    pub size: u64,
    /// Hexadecimal SHA-256, in any case.
    pub sha256: &'a str,
}

/// How far to go to recognise a file.
pub enum Check<'a> {
    /// Only files checked before and unchanged since. Reads no model.
    Known,
    /// Also files of the right name and size that nobody has checked yet. Reads no model, so it can
    /// say what is installed on a settings page. The app checks the bytes before it trusts them.
    Named,
    /// Also read files of the right size that nobody has checked yet. Several gigabytes can take
    /// some seconds, so call it on a worker.
    Hash {
        cancel: &'a AtomicBool,
        /// Bytes read and the file's size.
        progress: &'a mut dyn FnMut(u64, u64),
    },
}

/// How a file is named while it is still being downloaded: by our own downloader, by the apps, by
/// Hugging Face's tools and by browsers.
const UNFINISHED: [&str; 6] = [
    "part",
    "tmp",
    "partial",
    "incomplete",
    "crdownload",
    "download",
];

impl ModelStore {
    /// A file with `wanted`'s bytes, under whatever name it has. `None` when no shared folder holds
    /// one, or when it was not checked yet and `check` is [`Check::Known`].
    pub fn find_file(
        &self,
        wanted: &Wanted<'_>,
        check: &mut Check<'_>,
    ) -> Result<Option<PathBuf>, AiError> {
        let mut verified = Verified::load(self.shared());
        let mut candidates = Vec::new();
        for folder in self.folders()? {
            candidates.extend(files_of_size(&folder, &[wanted.size], &|| go_on(check))?);
        }
        // A download that is complete but not in place yet: it gets its real name in a moment.
        candidates.retain(|(path, _)| !is_unfinished(path));
        // The expected name first: most likely right, so the fewest files are read.
        candidates.sort_by_key(|(path, _)| !has_name(path, wanted.filename));
        let known = |path: &Path| verified.matches(path, wanted.sha256) == Some(true);
        if let Some((path, _)) = candidates.iter().find(|(path, _)| known(path)) {
            return Ok(Some(path.clone()));
        }
        for (path, _) in candidates {
            if is_model(&mut verified, &path, wanted, check)? {
                return Ok(Some(path));
            }
        }
        go_on(check)?;
        Ok(None)
    }

    /// A folder that holds every file of a model under its own name, for a loader that is given a
    /// folder. Files spread over several folders are not a model that can be opened.
    pub fn find_set(
        &self,
        wanted: &[Wanted<'_>],
        check: &mut Check<'_>,
    ) -> Result<Option<PathBuf>, AiError> {
        let Some(first) = wanted.first() else {
            return Ok(None);
        };
        let mut verified = Verified::load(self.shared());
        for folder in self.folders()? {
            for (path, _) in files_of_size(&folder, &[first.size], &|| go_on(check))? {
                let Some(folder) = folder_of(&path, first.filename) else {
                    continue;
                };
                if holds_all(&mut verified, folder, wanted, check)? {
                    return Ok(Some(folder.to_owned()));
                }
            }
        }
        go_on(check)?;
        Ok(None)
    }

    /// Records that the file at `path` has this SHA-256, so no app has to read it again. For a file
    /// the caller has just downloaded and checked itself. It is forgotten when the file changes.
    pub fn remember(&self, path: &Path, sha256: &str) {
        Verified::load(self.shared()).record(path, sha256);
    }

    /// Forgets what is recorded of the file at `path`, so the next search reads it. For a file the
    /// caller has just read and found to have other bytes: size and time of change can be the same as
    /// before the damage.
    pub fn forget(&self, path: &Path) {
        Verified::load(self.shared()).remove(path);
    }
}

/// An error once the person has cancelled. Asked while folders are listed, which can take long on a
/// network drive, after each reading, and before a search says "not there": that answer makes an app
/// download.
fn go_on(check: &Check<'_>) -> Result<(), AiError> {
    match check {
        Check::Hash { cancel, .. } if cancel.load(Ordering::Relaxed) => Err(AiError::cancelled()),
        _ => Ok(()),
    }
}

/// Whether `path` ends in `name`, which may have folders in it (`onnx/model.onnx`).
fn has_name(path: &Path, name: &str) -> bool {
    path.ends_with(name)
}

/// The folder that holds the file at `path` as `name`: with `name` in a sub-folder, the one above it.
fn folder_of<'a>(path: &'a Path, name: &str) -> Option<&'a Path> {
    let up = Path::new(name).components().count();
    path.ancestors().nth(up).filter(|_| has_name(path, name))
}

fn is_unfinished(path: &Path) -> bool {
    let end = path.extension().unwrap_or_default();
    UNFINISHED.iter().any(|e| end.eq_ignore_ascii_case(e))
}

/// Whether every file of `wanted` is in `folder`. Sizes come first: nothing is read for a folder
/// that lacks one.
fn holds_all(
    verified: &mut Verified,
    folder: &Path,
    wanted: &[Wanted<'_>],
    check: &mut Check<'_>,
) -> Result<bool, AiError> {
    let there = |w: &Wanted<'_>| {
        std::fs::metadata(folder.join(w.filename)).is_ok_and(|m| m.is_file() && m.len() == w.size)
    };
    if !wanted.iter().all(there) {
        return Ok(false);
    }
    for file in wanted {
        if !is_model(verified, &folder.join(file.filename), file, check)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether the file at `path` has `wanted`'s bytes. One that cannot be read does not. Cancel is an
/// error at once: taken for "no", the search would go on and could still give another copy.
pub(crate) fn is_model(
    verified: &mut Verified,
    path: &Path,
    wanted: &Wanted<'_>,
    check: &mut Check<'_>,
) -> Result<bool, AiError> {
    if let Some(answer) = verified.matches(path, wanted.sha256) {
        return Ok(answer);
    }
    match check {
        Check::Known => Ok(false),
        Check::Named => Ok(has_name(path, wanted.filename)),
        Check::Hash { .. } => has_bytes(verified, path, wanted, check),
    }
}

/// [`is_model`] from the bytes alone, whatever is recorded of the file. Only [`Check::Hash`] reads.
pub(crate) fn has_bytes(
    verified: &mut Verified,
    path: &Path,
    wanted: &Wanted<'_>,
    check: &mut Check<'_>,
) -> Result<bool, AiError> {
    let answer = match check {
        Check::Known | Check::Named => false,
        Check::Hash { cancel, progress } => verified
            .hash(path, cancel, progress)
            .is_some_and(|sha256| sha256.eq_ignore_ascii_case(wanted.sha256)),
    };
    go_on(check)?;
    Ok(answer)
}
