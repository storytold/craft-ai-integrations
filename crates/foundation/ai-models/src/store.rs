//! Which folders hold the suite's models, and which one a new model goes to.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use craft_ai_core::model_folders::{FolderOrigin, ModelFolder};
use craft_ai_core::{AiError, ErrorKind};
use craft_ai_native::paths;
use craft_ai_native::shared::SharedStore;

use crate::place::same_place_key;

/// The name the suite's own folder has in the person's list.
const SUITE_LABEL: &str = "ArtCraft models";
/// The id it has there, when no other folder took it.
const SUITE_ID: &str = "artcraft-models";

/// The model folders every Craft app and the launcher share. Cheap to make and to clone; it reads
/// the shared list again on each call, so a change in the launcher is seen at once.
#[derive(Clone, Debug)]
pub struct ModelStore {
    shared: SharedStore,
    /// The suite's own folder, whether or not it exists or is in the list.
    suite: Option<PathBuf>,
}

impl ModelStore {
    /// The store every app on this computer uses.
    pub fn at_default_location() -> Result<Self, AiError> {
        Ok(Self::new(SharedStore::at_default_location()?))
    }

    /// The store over a given shared file. The suite's own folder belongs to the default file only,
    /// so a test or a separate profile never sees this computer's real models.
    pub fn new(shared: SharedStore) -> Self {
        let suite = paths::store_path()
            .filter(|default| default == shared.path())
            .and_then(|_| paths::suggested_models_dir());
        Self { shared, suite }
    }

    /// The same store with the suite's own folder given.
    #[must_use]
    pub fn with_suite_folder(mut self, folder: impl Into<PathBuf>) -> Self {
        self.suite = Some(folder.into());
        self
    }

    /// The shared settings file. The download locks and the list of checked files are beside it.
    pub fn shared(&self) -> &SharedStore {
        &self.shared
    }

    /// Every folder to look for a model in, each place once: the download folder, the other linked
    /// folders, then the suite's own folder. The last one counts even when it is not in the list,
    /// so files an app put there are never downloaded again.
    pub fn folders(&self) -> Result<Vec<PathBuf>, AiError> {
        let mut listed = self.shared.load()?.model_folders;
        listed.sort_by_key(|f| !is_download_folder(f));
        let mut seen = BTreeSet::new();
        Ok(listed
            .into_iter()
            .map(|f| PathBuf::from(f.path))
            .chain(self.suite.clone())
            .filter(|path| seen.insert(same_place_key(path)))
            .collect())
    }

    /// The folder the person or an app already chose for downloads, or `None` when nobody has.
    /// Never a folder that is only linked, and never another program's.
    pub fn chosen_folder(&self) -> Result<Option<ModelFolder>, AiError> {
        let folders = self.shared.load()?.model_folders;
        Ok(folders.into_iter().find(is_download_folder))
    }

    /// The folder new models go to. The one already chosen, or the suite's own folder, made and put
    /// in the list so the launcher and every other app use it too.
    pub fn download_folder(&self) -> Result<PathBuf, AiError> {
        Ok(PathBuf::from(self.ensure_chosen()?.path))
    }

    /// The folder [`download_folder`](Self::download_folder) would give, for showing it before the
    /// person agrees to a download. Makes and chooses nothing. `None` when there is no place, also
    /// when the suite's own folder is in the list as another program's.
    pub fn planned_folder(&self) -> Result<Option<PathBuf>, AiError> {
        let folders = self.shared.load()?.model_folders;
        if let Some(chosen) = folders.iter().find(|f| is_download_folder(f)) {
            return Ok(Some(PathBuf::from(&chosen.path)));
        }
        let suite = self.suite.clone();
        Ok(suite.filter(|path| !is_another_programs(&folders, &same_place_key(path))))
    }

    /// [`download_folder`](Self::download_folder) as it is in the shared list.
    pub fn ensure_chosen(&self) -> Result<ModelFolder, AiError> {
        if let Some(folder) = self.chosen_folder()? {
            return Ok(folder);
        }
        let suite = self.suite.as_deref().ok_or_else(|| {
            AiError::invalid("this computer gives no place for app files; choose a model folder")
        })?;
        self.choose_suite(suite)
    }

    /// Whether `path` is in one of the shared folders, also through a link in one that leads out of
    /// it. An app must not offer to delete such a file as its own: another app may use it.
    pub fn holds(&self, path: &Path) -> Result<bool, AiError> {
        let place = PathBuf::from(same_place_key(path));
        // As it is written, it says where the file is only without a step up.
        let plain = !path.components().any(|c| c == Component::ParentDir);
        Ok(self.folders()?.iter().any(|folder| {
            place.starts_with(same_place_key(folder)) || (plain && path.starts_with(folder))
        }))
    }

    /// Makes `path` and chooses it for downloads, unless another app chose a folder meanwhile: then
    /// that one is returned. A folder that is in the list already is not added again, and one that
    /// is there as another program's is refused.
    fn choose_suite(&self, path: &Path) -> Result<ModelFolder, AiError> {
        // The path is stored as text, so one that is not valid text cannot be kept faithfully.
        let text = path
            .to_str()
            .filter(|_| path.is_absolute())
            .ok_or_else(|| {
                AiError::invalid(
                    "that is not a folder path this app can keep; choose a model folder",
                )
            })?;
        if std::fs::create_dir_all(path).is_err() {
            let failed = || AiError::new(ErrorKind::Internal, "that folder could not be created");
            return self.chosen_folder()?.ok_or_else(failed);
        }
        let place = same_place_key(path);
        self.shared.try_update(|store| {
            let folders = &mut store.model_folders;
            if let Some(folder) = folders.iter().find(|f| is_download_folder(f)) {
                return Ok(folder.clone());
            }
            // Again under the lock, although `planned_folder` asks it too: the list may have changed.
            if is_another_programs(folders, &place) {
                return Err(AiError::invalid(
                    "that folder belongs to another program; choose a model folder",
                ));
            }
            for folder in folders.iter_mut() {
                folder.default = false;
            }
            if let Some(folder) = folders.iter_mut().find(|f| is_at(f, &place)) {
                folder.default = true;
                return Ok(folder.clone());
            }
            let folder = ModelFolder {
                id: free_id(folders),
                label: SUITE_LABEL.to_owned(),
                path: text.to_owned(),
                default: true,
                origin: FolderOrigin::Chosen,
                kinds: Default::default(),
            };
            folders.push(folder.clone());
            Ok(folder)
        })?
    }
}

/// Whether downloads go to `folder`: chosen by the person or an app, and marked as the default.
fn is_download_folder(folder: &ModelFolder) -> bool {
    folder.origin == FolderOrigin::Chosen && folder.default
}

/// Whether `folder` is the place with this [`same_place_key`].
fn is_at(folder: &ModelFolder, place: &str) -> bool {
    same_place_key(Path::new(&folder.path)) == place
}

/// Whether that place is in the list as another program's. Nothing is downloaded there.
fn is_another_programs(folders: &[ModelFolder], place: &str) -> bool {
    let others = |f: &&ModelFolder| f.origin != FolderOrigin::Chosen;
    folders.iter().filter(others).any(|f| is_at(f, place))
}

/// [`SUITE_ID`], or with a number behind it when a folder has that id already.
fn free_id(taken: &[ModelFolder]) -> String {
    let mut id = SUITE_ID.to_owned();
    let mut n = 2;
    while taken.iter().any(|f| f.id == id) {
        id = format!("{SUITE_ID}-{n}");
        n += 1;
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When another app chose a default while the suite's folder was being added, that default is
    /// the folder returned, not the suite's.
    #[test]
    fn a_default_chosen_meanwhile_is_the_folder_returned() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(SharedStore::new(dir.path().join("connections.json")));
        let chosen = store.choose_suite(&dir.path().join("chosen")).unwrap();
        let folder = store.choose_suite(&dir.path().join("suite")).unwrap();
        assert_eq!(folder.id, chosen.id);
        assert_eq!(store.shared().load().unwrap().model_folders.len(), 1);
    }
}
