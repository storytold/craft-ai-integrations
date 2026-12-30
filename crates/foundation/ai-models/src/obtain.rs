//! Gets a model: the copy that is there already, or the app's own download, once.
//!
//! What the app's download leaves is read before it counts, whatever the app checked itself: a
//! downloader may take a file of the right size as it is, and a file recorded as checked is trusted
//! by every app.
//!
//! Nothing is ever replaced. When the model's folder has a file of the same name with other bytes (a
//! damaged file, or another version that another app pins), the model goes into a folder beside it
//! with part of its SHA-256 in the name. So a damaged file never blocks a new download, and two
//! versions do not take turns overwriting each other.

use std::io::ErrorKind as Io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use craft_ai_core::{AiError, ErrorKind};
use sha2::{Digest, Sha256};

use crate::find::{Check, Wanted, has_bytes, is_model};
use crate::store::ModelStore;
use crate::verified::Verified;

/// Why a model could not be had.
#[derive(Debug)]
pub enum ObtainError<E> {
    /// The shared folders could not be used, the download gave other bytes than the model's, or the
    /// person canceled while a file was read or while another app was downloading the model.
    Store(AiError),
    /// The app's own download failed.
    Download(E),
}

impl<E> From<AiError> for ObtainError<E> {
    fn from(error: AiError) -> Self {
        Self::Store(error)
    }
}

/// Looks for the model in the shared folders.
type Find<'a> = dyn Fn(&mut Check<'_>) -> Result<Option<PathBuf>, AiError> + 'a;

impl ModelStore {
    /// The path of a model of one file: a copy with its bytes, under whatever name, else the file
    /// `download` put in the folder it is given. That folder is `folder` in the download folder, or
    /// one beside it when `folder` has a file of that name with other bytes: use the path this
    /// returns, not one you put together.
    ///
    /// `download` runs while no other app gets the same file through this store, and not at all when
    /// another app has just finished it. Its file is read afterwards, and one with other bytes is an
    /// error; the file stays, as this store deletes none, so `download` should not leave one.
    /// `progress` gets the bytes read of a file that is being checked. Call this on a worker.
    pub fn obtain_file<E>(
        &self,
        folder: &str,
        wanted: &Wanted<'_>,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
        download: impl FnOnce(&Path) -> Result<(), E>,
    ) -> Result<PathBuf, ObtainError<E>> {
        let check = &mut Check::Hash { cancel, progress };
        let find = |check: &mut Check<'_>| self.find_file(wanted, check);
        if let Some(path) = find(check)? {
            return Ok(path);
        }
        let files = std::slice::from_ref(wanted);
        let there = self.download_once(folder, files, cancel, check, &find, download)?;
        Ok(there.unwrap_or_else(|folder| folder.join(wanted.filename)))
    }

    /// The same for a model whose loader opens a folder: a folder with every file under its own
    /// name. `download` is given a folder that may hold some of the files already, from a download
    /// that was cut off.
    pub fn obtain_set<E>(
        &self,
        folder: &str,
        wanted: &[Wanted<'_>],
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
        download: impl FnOnce(&Path) -> Result<(), E>,
    ) -> Result<PathBuf, ObtainError<E>> {
        let check = &mut Check::Hash { cancel, progress };
        let find = |check: &mut Check<'_>| self.find_set(wanted, check);
        if let Some(folder) = find(check)? {
            return Ok(folder);
        }
        let there = self.download_once(folder, wanted, cancel, check, &find, download)?;
        Ok(there.unwrap_or_else(|folder| folder))
    }

    /// `Ok` with what `find` found once the locks were held, or `Err` with the folder `download`
    /// filled.
    fn download_once<E>(
        &self,
        folder: &str,
        wanted: &[Wanted<'_>],
        cancel: &AtomicBool,
        check: &mut Check<'_>,
        find: &Find<'_>,
        download: impl FnOnce(&Path) -> Result<(), E>,
    ) -> Result<Result<PathBuf, PathBuf>, ObtainError<E>> {
        let root = self.download_folder()?;
        // The model first, then the folder: every caller takes them in this order, so two never wait
        // for each other. The model's own lock is what keeps apart two apps that name its folder
        // differently; the folder's is shared with the callers of `download_lock`.
        let _model = self.model_locks(wanted, cancel)?;
        let spare = beside(folder, wanted);
        for name in [folder, spare.as_str()] {
            let destination = root.join(name);
            let _folder = self.download_lock(&destination, cancel, &mut || Ok(()))?;
            if let Some(path) = find(check)? {
                return Ok(Ok(path));
            }
            if !self.has_room(&destination, wanted, check)? {
                continue;
            }
            // After the wait, which can be long. A downloader makes the whole path, so a folder that
            // went with its drive would be made again on the disk that is there.
            if !root.is_dir() {
                return Err(ObtainError::Store(AiError::invalid(
                    "the chosen model folder is missing; choose a new one",
                )));
            }
            download(&destination).map_err(ObtainError::Download)?;
            self.check_download(&destination, wanted, check)?;
            return Ok(Err(destination));
        }
        Err(ObtainError::Store(AiError::invalid(format!(
            "a file in the model folder \"{spare}\" is damaged; remove that folder and try again"
        ))))
    }

    /// Whether the model can go into `destination`: every file of it is either not there or is the
    /// right one already.
    fn has_room(
        &self,
        destination: &Path,
        wanted: &[Wanted<'_>],
        check: &mut Check<'_>,
    ) -> Result<bool, AiError> {
        let mut verified = Verified::load(self.shared());
        for file in wanted {
            let path = destination.join(file.filename);
            let right = match std::fs::metadata(&path) {
                Err(e) if e.kind() == Io::NotFound => continue,
                Ok(meta) => meta.is_file() && meta.len() == file.size,
                Err(_) => false,
            };
            if !right || !is_model(&mut verified, &path, file, check)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Reads what the download left, and records it as checked. An error when a file has other bytes.
    fn check_download(
        &self,
        destination: &Path,
        wanted: &[Wanted<'_>],
        check: &mut Check<'_>,
    ) -> Result<(), AiError> {
        let mut verified = Verified::load(self.shared());
        for file in wanted {
            if !has_bytes(&mut verified, &destination.join(file.filename), file, check)? {
                return Err(AiError::new(
                    ErrorKind::Provider,
                    "the downloaded file is not the expected model; try again",
                ));
            }
        }
        Ok(())
    }
}

/// `folder` with part of the model's SHA-256 behind it: of its file, or of all its files' together.
fn beside(folder: &str, wanted: &[Wanted<'_>]) -> String {
    let id = match wanted {
        [file] => file.sha256.to_ascii_lowercase(),
        files => {
            let mut all: Vec<_> = files
                .iter()
                .map(|f| f.sha256.to_ascii_lowercase())
                .collect();
            all.sort();
            let digest = Sha256::digest(all.concat().as_bytes());
            digest.iter().map(|b| format!("{b:02x}")).collect()
        }
    };
    let short: String = id.chars().take(12).collect();
    format!("{folder}-{short}")
}
