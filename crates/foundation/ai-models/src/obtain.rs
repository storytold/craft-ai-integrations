//! Gets a model: the copy that is there already, or the app's own download, once.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use craft_ai_core::AiError;

use crate::find::{Check, Wanted};
use crate::store::ModelStore;

/// Why a model could not be had.
#[derive(Debug)]
pub enum ObtainError<E> {
    /// The shared folders could not be used, or the person canceled while a file was read or while
    /// another app was downloading the model.
    Store(AiError),
    /// The app's own download failed.
    Download(E),
}

impl ModelStore {
    /// The path of a model of one file: a copy with its bytes, under whatever name, else the file
    /// `download` put in the folder it is given. That folder is `folder` in the download folder.
    ///
    /// `download` must check the bytes itself. It runs while no other app downloads the same model,
    /// and not at all when another app has just finished it. `progress` gets the bytes read of a
    /// copy that is being checked. Call this on a worker.
    pub fn obtain_file<E>(
        &self,
        folder: &str,
        wanted: &Wanted<'_>,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
        download: impl FnOnce(&Path) -> Result<(), E>,
    ) -> Result<PathBuf, ObtainError<E>> {
        let mut find = || self.find_file(wanted, &mut Check::Hash { cancel, progress });
        if let Some(path) = find().map_err(ObtainError::Store)? {
            return Ok(path);
        }
        let files = std::slice::from_ref(wanted);
        let there = self.download_once(folder, files, cancel, &mut find, download)?;
        Ok(there.unwrap_or_else(|folder| folder.join(wanted.filename)))
    }

    /// The same for a model whose loader opens a folder: a folder with every file under its own
    /// name.
    pub fn obtain_set<E>(
        &self,
        folder: &str,
        wanted: &[Wanted<'_>],
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64, u64),
        download: impl FnOnce(&Path) -> Result<(), E>,
    ) -> Result<PathBuf, ObtainError<E>> {
        let mut find = || self.find_set(wanted, &mut Check::Hash { cancel, progress });
        if let Some(folder) = find().map_err(ObtainError::Store)? {
            return Ok(folder);
        }
        let there = self.download_once(folder, wanted, cancel, &mut find, download)?;
        Ok(there.unwrap_or_else(|folder| folder))
    }

    /// `Ok` with what `find` found once the lock was held, or `Err` with the folder `download`
    /// filled.
    fn download_once<E>(
        &self,
        folder: &str,
        wanted: &[Wanted<'_>],
        cancel: &AtomicBool,
        find: &mut dyn FnMut() -> Result<Option<PathBuf>, AiError>,
        download: impl FnOnce(&Path) -> Result<(), E>,
    ) -> Result<Result<PathBuf, PathBuf>, ObtainError<E>> {
        let destination = self
            .download_folder()
            .map_err(ObtainError::Store)?
            .join(folder);
        let _lock = self
            .download_lock(&destination, cancel, &mut || Ok(()))
            .map_err(ObtainError::Store)?;
        if let Some(path) = find().map_err(ObtainError::Store)? {
            return Ok(Ok(path));
        }
        download(&destination).map_err(ObtainError::Download)?;
        for file in wanted {
            self.remember(&destination.join(file.filename), file.sha256);
        }
        Ok(Err(destination))
    }
}
