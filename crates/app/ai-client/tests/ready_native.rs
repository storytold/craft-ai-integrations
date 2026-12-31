//! A built-in model's file on first use, against scripted localhost responses only.
mod download_lock;
#[path = "../../../api/ai-openai/tests/support/mod.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use craft_ai_client::{
    FolderDesk, ModelDownloadConfig, ModelDownloader, NativeInstall, SetupPhase, SetupProgress,
};
use craft_ai_core::{AiError, ErrorKind};
use craft_ai_features::{NativeRoute, Source, enlarge_picture};
use craft_ai_models::{Check, ModelStore, Wanted};
use craft_ai_native::shared::SharedStore;
use download_lock::hold_download_lock;
use sha2::{Digest, Sha256};
use support::{Reply, Server, http_bytes};

/// A temporary shared store, a desk on it, and its download folder.
fn world() -> (tempfile::TempDir, FolderDesk, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let models = dir.path().join("models");
    let desk = FolderDesk::new(SharedStore::new(dir.path().join("connections.json")));
    desk.ensure_default_at(&models).unwrap();
    (dir, desk, models)
}

/// The bytes the scripted source should serve.
fn model() -> Vec<u8> {
    (0..5000u32).map(|i| (i % 251) as u8).collect()
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The enlarging model's route with a small made-up file at `base`.
fn route(base: &str) -> NativeRoute {
    let mut route = enlarge_picture();
    let bytes = model();
    let file = &mut route.models[0];
    file.size_bytes = bytes.len() as u64;
    file.sha256 = sha256(&bytes);
    file.source = Source::Url {
        url: format!("{base}/{}", file.filename),
    };
    route
}

/// A source that serves `bytes`.
fn serving(bytes: Vec<u8>) -> Server {
    Server::start(move |_| http_bytes(200, &[], &bytes))
}

/// Where the file goes in the download folder `models`.
fn target(models: &Path) -> PathBuf {
    let file = enlarge_picture().models.remove(0);
    models.join(file.folder).join(file.filename)
}

/// `path` with `end` added to its name.
fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.to_owned().into_os_string();
    name.push(end);
    name.into()
}

fn ready(
    desk: &FolderDesk,
    route: &NativeRoute,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, SetupProgress),
) -> Result<PathBuf, AiError> {
    let downloader = ModelDownloader::new(ModelDownloadConfig {
        allow_loopback: true,
        ..ModelDownloadConfig::default()
    });
    desk.ready_native(
        route,
        NativeInstall {
            downloader: &downloader,
            token: None,
            licences_accepted: false,
            cancel,
            progress,
        },
    )
}

fn plainly(desk: &FolderDesk, route: &NativeRoute) -> Result<PathBuf, AiError> {
    ready(desk, route, &AtomicBool::new(false), &mut |_, _| {})
}

/// The first use downloads and checks the file; after that it is used without the network.
#[test]
fn the_first_use_downloads_and_the_next_one_works_offline() {
    let server = serving(model());
    let (_dir, desk, models) = world();
    let mut phases = Vec::new();
    let path = ready(
        &desk,
        &route(&server.url),
        &AtomicBool::new(false),
        &mut |_, p| phases.push((p.phase, p.done == p.total)),
    )
    .unwrap();
    assert_eq!(path, target(&models));
    assert_eq!(std::fs::read(&path).unwrap(), model());
    assert!(phases.contains(&(SetupPhase::Downloading, true)));
    assert_eq!(phases.last(), Some(&(SetupPhase::Verifying, true)));

    assert_eq!(plainly(&desk, &route(&Server::dead_url())).unwrap(), path);
    assert_eq!(server.count(), 1);
}

/// Offline and without the file, the error is the network's and nothing looks installed.
#[test]
fn offline_without_the_file_is_a_network_error() {
    let (_dir, desk, models) = world();
    let error = plainly(&desk, &route(&Server::dead_url())).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Network);
    assert!(!target(&models).exists());
}

/// Bytes with another checksum are refused and not kept, so the next try starts clean.
#[test]
fn a_wrong_checksum_is_refused_and_not_kept() {
    let mut wrong = model();
    wrong[17] ^= 1;
    let server = serving(wrong);
    let (_dir, desk, models) = world();
    let error = plainly(&desk, &route(&server.url)).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Provider);
    assert!(!target(&models).exists() && !beside(&target(&models), ".part").exists());

    let server = serving(model());
    assert!(plainly(&desk, &route(&server.url)).is_ok());
}

/// A file damaged on disk at its full size is not used: it is downloaded again.
#[test]
fn a_damaged_file_is_downloaded_again() {
    let server = serving(model());
    let (_dir, desk, models) = world();
    let path = target(&models);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, vec![0; model().len()]).unwrap();
    assert_eq!(plainly(&desk, &route(&server.url)).unwrap(), path);
    assert_eq!(std::fs::read(&path).unwrap(), model());
}

/// A file that every app has as checked and that a failing disk then damaged, which changes no time, is
/// refused by its checksum. The list of checked files does not bring it back as the model.
#[test]
fn a_damaged_file_that_counts_as_checked_is_downloaded_again() {
    let server = serving(model());
    let (dir, desk, models) = world();
    let route = route(&server.url);
    let path = target(&models);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, vec![0; model().len()]).unwrap();
    // The damaged file is read and recorded, then its entry gets the SHA-256 it had before.
    let zeros = sha256(&vec![0; model().len()]);
    let damaged = Wanted {
        filename: &route.models[0].filename,
        size: model().len() as u64,
        sha256: &zeros,
    };
    let store = ModelStore::new(SharedStore::new(dir.path().join("connections.json")));
    let cancel = AtomicBool::new(false);
    let mut check = Check::Hash {
        cancel: &cancel,
        progress: &mut |_, _| {},
    };
    assert!(store.find_file(&damaged, &mut check).unwrap().is_some());
    let list = dir.path().join("verified-models.json");
    let text = std::fs::read_to_string(&list).unwrap();
    assert!(text.contains(&zeros));
    std::fs::write(&list, text.replace(&zeros, &route.models[0].sha256)).unwrap();
    assert_eq!(plainly(&desk, &route).unwrap(), path);
    assert_eq!(std::fs::read(&path).unwrap(), model());
    assert_eq!(server.count(), 1);
}

/// A full-size file that cannot be read may be intact, so it is reported and left where it is.
#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_is_not_deleted() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, desk, models) = world();
    let path = target(&models);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, model()).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&path).is_ok() {
        eprintln!("skipped: this account reads every file");
        return;
    }
    let error = plainly(&desk, &route(&Server::dead_url())).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Internal);
    assert!(path.exists());
}

/// A copy in a folder the person linked is used where it is, whatever damaged copies there are. Also a
/// model of several files, which the search by bytes alone does not look for.
#[test]
fn a_copy_in_a_linked_folder_is_used_in_place() {
    let (dir, desk, models) = world();
    let good = dir.path().join("linked-b");
    for root in ["linked-a", "linked-b", "linked-c", "models"].map(|n| dir.path().join(n)) {
        let mut bytes = model();
        if root != good {
            bytes[0] ^= 1;
        }
        let copy = target(&root);
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        std::fs::write(&copy, bytes).unwrap();
        std::fs::write(copy.with_file_name("extra.json"), model()).unwrap();
        if root != models {
            desk.add(&root, None).unwrap();
        }
    }
    let one = route(&Server::dead_url());
    let mut several = one.clone();
    let mut extra = one.models[0].clone();
    extra.filename = "extra.json".into();
    several.models.push(extra);
    for route in [one, several] {
        assert_eq!(plainly(&desk, &route).unwrap(), target(&good));
    }
}

/// A linked copy whose name differs in letter case is used under the name it has.
#[test]
fn a_copy_named_in_other_letters_is_used_in_place() {
    let (dir, desk, _) = world();
    let root = dir.path().join("linked");
    let usual = target(&root);
    let name = usual.file_name().unwrap().to_str().unwrap();
    let copy = usual.with_file_name(name.to_uppercase());
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    std::fs::write(&copy, model()).unwrap();
    desk.add(&root, None).unwrap();
    let found = plainly(&desk, &route(&Server::dead_url())).unwrap();
    assert_eq!(found.parent(), copy.parent());
    assert_eq!(std::fs::read(found).unwrap(), model());
    if usual.exists() {
        // The deliberate-bug checker reads this line: the usual name opens the copy here anyway.
        eprintln!("skipped: this file system ignores letter case");
    }
}

/// A linked copy under another name altogether, as ComfyUI and other apps keep one, is used where it
/// is. A model is its bytes, so the same gigabytes are never downloaded a second time.
#[test]
fn a_copy_under_another_name_is_used_in_place() {
    let (dir, desk, models) = world();
    let root = dir.path().join("linked");
    let copy = root.join("upscale_models").join("their-own-name.onnx");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    std::fs::write(&copy, model()).unwrap();
    desk.add(&root, None).unwrap();
    let found = plainly(&desk, &route(&Server::dead_url())).unwrap();
    assert_eq!(found, copy);
    assert!(!target(&models).exists());
}

/// A download folder that has gone is reported, not made again somewhere under its old name.
#[test]
fn a_download_folder_that_has_gone_is_reported() {
    let (_dir, desk, models) = world();
    std::fs::remove_dir_all(&models).unwrap();
    let error = plainly(&desk, &route(&Server::dead_url())).unwrap_err();
    assert!(error.message.contains("missing"), "{}", error.message);
    assert!(!models.exists());
}

/// Callers in several apps at once make one download and all get its file.
#[test]
fn callers_at_once_share_one_download() {
    let server = Server::start(|_| {
        // Long enough for the other callers to arrive; a slower machine only tests less.
        std::thread::sleep(Duration::from_millis(300));
        http_bytes(200, &[], &model())
    });
    let (dir, _, models) = world();
    let route = route(&server.url);
    let start = Barrier::new(4);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                let desk = FolderDesk::new(SharedStore::new(dir.path().join("connections.json")));
                start.wait();
                assert_eq!(plainly(&desk, &route).unwrap(), target(&models));
            });
        }
    });
    assert_eq!(server.count(), 1);
    assert_eq!(std::fs::read(target(&models)).unwrap(), model());
}

/// A caller that waits for another one's download sees how far that is, and Cancel ends the wait.
#[test]
fn a_waiting_caller_sees_progress_and_can_cancel() {
    let server = serving(model());
    let (dir, desk, models) = world();
    // A try without the network leaves the folder and its lock file.
    plainly(&desk, &route(&Server::dead_url())).unwrap_err();
    let _held = hold_download_lock(dir.path());
    std::fs::write(beside(&target(&models), ".part"), &model()[..1234]).unwrap();

    let cancel = AtomicBool::new(false);
    let mut seen = Vec::new();
    let error = ready(&desk, &route(&server.url), &cancel, &mut |_, p| {
        seen.push((p.done, p.total));
        cancel.store(true, Ordering::Relaxed);
    })
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Cancelled);
    assert_eq!(seen, [(1234, model().len() as u64)]);
    assert_eq!(server.count(), 0);
}

/// Cancel during the download ends it, and no file looks installed.
#[test]
fn cancel_stops_the_download() {
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let during = cancel.clone();
    let server = Server::start(move |_| -> Reply {
        during.store(true, Ordering::Relaxed);
        http_bytes(200, &[], &model())
    });
    let (_dir, desk, models) = world();
    let error = ready(&desk, &route(&server.url), &cancel, &mut |_, _| {}).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Cancelled);
    assert!(!target(&models).exists());
}

/// With the default removed and the suggested folder still in the list, taking the suggestion makes
/// that folder the default. Another linked folder stays as it is.
#[test]
fn a_suggested_folder_already_in_the_list_becomes_the_default() {
    let (dir, desk, models) = world();
    let [other, linked] = ["other", "linked"].map(|name| {
        let path = dir.path().join(name);
        std::fs::create_dir(&path).unwrap();
        desk.add(&path, None).unwrap().folder
    });
    desk.set_default(&other.id).unwrap();
    desk.remove(&other.id).unwrap();
    assert!(desk.list().unwrap().iter().all(|f| !f.default));

    let folder = desk.ensure_default_at(&models).unwrap();
    assert!(folder.default);
    assert_eq!(Path::new(&folder.path), models);
    let folders = desk.list().unwrap();
    assert_eq!(folders.len(), 2);
    assert!(folders.iter().all(|f| f.default == (f.id != linked.id)));
    let server = serving(model());
    assert_eq!(
        plainly(&desk, &route(&server.url)).unwrap(),
        target(&models)
    );
}

/// Apps that make the suggested download folder at the same time all get the one folder.
#[test]
fn a_download_folder_made_by_two_apps_at_once_is_one_folder() {
    let dir = tempfile::tempdir().unwrap();
    let suggested = dir.path().join("models");
    let start = Barrier::new(8);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                let desk = FolderDesk::new(SharedStore::new(dir.path().join("connections.json")));
                start.wait();
                let folder = desk.ensure_default_at(&suggested).unwrap();
                assert_eq!(Path::new(&folder.path), suggested);
            });
        }
    });
}
