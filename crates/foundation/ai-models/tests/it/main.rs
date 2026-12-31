//! One models folder for every app: what is found, what is not, and where a new model goes.

mod obtain;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use craft_ai_core::AiError;
use craft_ai_core::model_folders::{FolderOrigin, ModelFolder};
use craft_ai_models::{Check, ModelStore, ObtainError, Wanted};
use craft_ai_native::shared::SharedStore;
use sha2::{Digest, Sha256};

/// A computer of its own: a shared settings file and a suite folder that nobody made yet.
struct Computer {
    dir: tempfile::TempDir,
}

impl Computer {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("ai")).unwrap();
        Self { dir }
    }

    fn shared(&self) -> SharedStore {
        SharedStore::new(self.dir.path().join("ai").join("connections.json"))
    }

    /// The store as one app opens it.
    fn app(&self) -> ModelStore {
        ModelStore::new(self.shared()).with_suite_folder(self.suite())
    }

    fn suite(&self) -> PathBuf {
        self.dir.path().join("models")
    }

    fn write(&self, path: &str, bytes: &[u8]) -> PathBuf {
        let path = self.dir.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn link(&self, id: &str, origin: FolderOrigin, default: bool) {
        let path = self.dir.path().join(id);
        std::fs::create_dir_all(&path).unwrap();
        let folder = ModelFolder {
            id: id.into(),
            label: id.into(),
            path: path.to_str().unwrap().into(),
            default,
            origin,
            kinds: Default::default(),
        };
        self.shared()
            .update(|store| store.model_folders.push(folder))
            .unwrap();
    }
}

/// Makes `link` a directory link to `target`. Fails where the machine does not allow links.
fn link_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return std::os::windows::fs::symlink_dir(target, link);
}

/// Removes a directory link, not what it points to.
fn unlink_dir(link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::fs::remove_file(link);
    #[cfg(windows)]
    return std::fs::remove_dir(link);
}

/// Sets the time of change of the file at `path`.
fn set_time(path: &Path, time: std::time::SystemTime) {
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn wanted<'a>(filename: &'a str, bytes: &[u8], sha256: &'a str) -> Wanted<'a> {
    Wanted {
        filename,
        size: bytes.len() as u64,
        sha256,
    }
}

/// Finds with reading allowed; the second value is how many bytes were read.
fn find(store: &ModelStore, file: &Wanted<'_>) -> (Option<PathBuf>, u64) {
    let mut read = 0;
    let found = store
        .find_file(
            file,
            &mut Check::Hash {
                cancel: &AtomicBool::new(false),
                progress: &mut |done, _| read = done,
            },
        )
        .unwrap();
    (found, read)
}

fn same(found: Option<PathBuf>, expected: &Path) {
    let found = found.expect("the model is found");
    assert_eq!(
        std::fs::canonicalize(found).unwrap(),
        std::fs::canonicalize(expected).unwrap()
    );
}

/// The case that wastes 387 MB: the person has the VitMatte file as its source names it, an app wants
/// it under the name in our catalogue. A file of that name and size with other bytes is not the model.
#[test]
fn a_model_another_program_named_differently_is_found() {
    let pc = Computer::new();
    pc.link("comfy", FolderOrigin::ComfyUi, false);
    pc.write("models/app/vitmatte-base.onnx", b"other weights");
    let there = pc.write("comfy/vitmatte/model.onnx", b"model weights");
    let sha = sha256(b"model weights");
    let file = wanted("vitmatte-base.onnx", b"model weights", &sha);
    same(find(&pc.app(), &file).0, &there);
}

/// Another app's download is complete but still has its name for the time of the download: the path
/// would be gone a moment later.
#[test]
fn a_download_not_in_place_yet_is_not_found() {
    let pc = Computer::new();
    for end in ["part", "tmp", "incomplete", "CRDOWNLOAD"] {
        pc.write(&format!("models/m/a.onnx.{end}"), b"weights");
    }
    let sha = sha256(b"weights");
    let file = wanted("a.onnx", b"weights", &sha);
    assert_eq!(find(&pc.app(), &file).0, None);
    let there = pc.write("models/m/a.onnx", b"weights");
    same(find(&pc.app(), &file).0, &there);
}

/// A folder that is reached by a long way and by a short one is looked in from the short one, so
/// the depth limit hides nothing. A file found through a link out of the shared folder is shared too.
#[test]
fn a_linked_folder_is_searched_by_its_shortest_way_and_its_files_are_shared() {
    let pc = Computer::new();
    let models: [(&str, &[u8]); 2] = [("one", b"weights"), ("two", b"other weights")];
    // Each folder has the short way to one model and the long way to the other. A search that goes
    // down before it goes across loses the other model of the folder it enters first, whichever
    // that is: the order of a folder's entries is not ours to choose.
    for (here, there) in [("one", "two"), ("two", "one")] {
        let deep = pc.suite().join(here).join("m/1/2/3");
        std::fs::create_dir_all(&deep).unwrap();
        let outside = |name: &str| pc.dir.path().join("outside").join(name);
        if link_dir(&outside(there), &deep.join("link")).is_err() {
            eprintln!("skipped: this machine does not allow directory links");
            return;
        }
        link_dir(&outside(here), &pc.suite().join(here).join("near")).unwrap();
    }
    for (name, bytes) in models {
        pc.write(&format!("outside/{name}/sub/a.onnx"), bytes);
        let sha = sha256(bytes);
        let found = find(&pc.app(), &wanted("a.onnx", bytes, &sha)).0;
        let found = found.unwrap_or_else(|| panic!("model {name} is found"));
        assert!(pc.app().holds(&found).unwrap());
    }
    let up = pc.suite().join("..").join("outside/one/sub/a.onnx");
    assert!(!pc.app().holds(&up).unwrap(), "a step up leaves the folder");
}

/// Files in the suite's own folder count although the folder is not in the list.
#[test]
fn the_suite_folder_counts_without_being_listed() {
    let pc = Computer::new();
    let there = pc.write("models/whisper/model.bin", b"speech");
    let sha = sha256(b"speech");
    assert!(pc.shared().load().unwrap().model_folders.is_empty());
    same(
        find(&pc.app(), &wanted("model.bin", b"speech", &sha)).0,
        &there,
    );
}

/// One app reads the file, the next one does not have to, until the file changes.
#[test]
fn a_file_is_read_once_for_all_apps() {
    let pc = Computer::new();
    let there = pc.write("models/m/a.onnx", b"weights");
    let time = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    set_time(&there, time);
    let sha = sha256(b"weights");
    let file = wanted("a.onnx", b"weights", &sha);
    let quick = |store: &ModelStore| store.find_file(&file, &mut Check::Known).unwrap();

    assert_eq!(quick(&pc.app()), None, "nobody has checked it yet");
    assert!(find(&pc.app(), &file).1 > 0);
    same(quick(&pc.app()), &there);
    assert_eq!(find(&pc.app(), &file).1, 0, "the second app reads nothing");

    std::fs::write(&there, b"WEIGHTS").unwrap();
    // The smallest step that Windows can tell.
    set_time(&there, time + Duration::from_nanos(100));
    assert_eq!(quick(&pc.app()), None, "a changed file is not the model");
    assert_eq!(find(&pc.app(), &file).0, None);
}

/// A copy or a restore can keep the time of change. Another file in the place of a checked one is read,
/// also with the same size and time.
#[test]
fn a_file_put_in_the_place_of_a_checked_one_is_not_trusted() {
    let pc = Computer::new();
    let time = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let there = pc.write("models/m/a.onnx", b"weights");
    let other = pc.write("restored.onnx", b"WEIGHTS");
    set_time(&there, time);
    set_time(&other, time);
    let sha = sha256(b"weights");
    let file = wanted("a.onnx", b"weights", &sha);
    same(find(&pc.app(), &file).0, &there);
    assert_eq!(find(&pc.app(), &file).1, 0, "unchanged, it is not read");

    std::fs::rename(&other, &there).unwrap();
    let (found, read) = find(&pc.app(), &file);
    assert_eq!((found, read > 0), (None, true));
}

/// The same for other bytes written into the checked file itself. Windows has no safe call for the time
/// that shows this: see the shortcut in `verified.rs`.
#[cfg(unix)]
#[test]
fn a_checked_file_changed_with_its_time_set_back_is_not_trusted() {
    let pc = Computer::new();
    let time = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let there = pc.write("models/m/a.onnx", b"weights");
    set_time(&there, time);
    let sha = sha256(b"weights");
    let file = wanted("a.onnx", b"weights", &sha);
    same(find(&pc.app(), &file).0, &there);

    // Longer than one step of the clock that file systems use.
    std::thread::sleep(Duration::from_millis(50));
    std::fs::write(&there, b"WEIGHTS").unwrap();
    set_time(&there, time);
    assert_eq!(find(&pc.app(), &file).0, None);
}

/// Where the file system tells `a.onnx` from `A.onnx`, one does not vouch for the other.
#[test]
fn names_that_differ_only_in_case_are_two_files() {
    let pc = Computer::new();
    let folder = pc.suite().join("m");
    std::fs::create_dir_all(&folder).unwrap();
    // Windows can do this for a single folder.
    #[cfg(windows)]
    let _ = std::process::Command::new("fsutil")
        .args(["file", "setCaseSensitiveInfo"])
        .arg(&folder)
        .arg("enable")
        .output();
    let time = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let lower = pc.write("models/m/a.onnx", b"weights");
    if folder.join("A.onnx").exists() {
        eprintln!("skipped: this file system does not tell letters apart");
        return;
    }
    let upper = pc.write("models/m/A.onnx", b"WEIGHTS");
    set_time(&lower, time);
    set_time(&upper, time);
    let (small, large) = (sha256(b"weights"), sha256(b"WEIGHTS"));
    let small = wanted("a.onnx", b"weights", &small);
    let large = wanted("a.onnx", b"WEIGHTS", &large);
    // Compared as text: on Windows a path is opened without regard to case where it can be.
    assert_eq!(find(&pc.app(), &small).0, Some(lower.clone()));
    assert_eq!(find(&pc.app(), &large).0, Some(upper.clone()));
    for (file, path) in [(&small, &lower), (&large, &upper)] {
        let known = pc.app().find_file(file, &mut Check::Known).unwrap();
        assert_eq!(known.as_ref(), Some(path), "both are remembered");
    }
    std::fs::remove_file(&lower).unwrap();
    assert_eq!(find(&pc.app(), &small).0, None);
}

/// Some programs leave a time from before 1970 on a file. It is the model all the same, and is read
/// once.
#[test]
fn a_file_from_before_1970_is_found_and_read_once() {
    let pc = Computer::new();
    let there = pc.write("models/m/a.onnx", b"weights");
    set_time(&there, std::time::UNIX_EPOCH - Duration::from_millis(1_500));
    let sha = sha256(b"weights");
    let file = wanted("a.onnx", b"weights", &sha);
    same(find(&pc.app(), &file).0, &there);
    assert_eq!(find(&pc.app(), &file).1, 0, "the second app reads nothing");
}

/// A link that leads to another file while the first one is read: the second file, of the same size
/// and time, does not get the first one's SHA-256.
#[test]
fn a_link_changed_during_the_reading_vouches_for_no_file() {
    let pc = Computer::new();
    let time = std::time::SystemTime::now();
    for (path, bytes) in [("old/a.onnx", b"weights"), ("new/a.onnx", b"WEIGHTS")] {
        set_time(&pc.write(path, bytes), time);
    }
    std::fs::create_dir(pc.suite()).unwrap();
    let link = pc.suite().join("link");
    if link_dir(&pc.dir.path().join("old"), &link).is_err() {
        eprintln!("skipped: this machine does not allow directory links");
        return;
    }
    let sha = sha256(b"weights");
    let file = wanted("a.onnx", b"weights", &sha);
    let found = pc.app().find_file(
        &file,
        &mut Check::Hash {
            cancel: &AtomicBool::new(false),
            progress: &mut |_, _| {
                unlink_dir(&link).unwrap();
                link_dir(&pc.dir.path().join("new"), &link).unwrap();
            },
        },
    );
    assert_eq!(found.unwrap(), None, "the path leads to other bytes now");
    let known = pc.app().find_file(&file, &mut Check::Known).unwrap();
    assert_eq!(known, None, "and nobody has checked those");
}

/// What a settings page asks: the name counts until somebody read the file, then only its bytes do.
#[test]
fn a_name_is_enough_only_until_the_file_was_read() {
    let pc = Computer::new();
    let there = pc.write("models/m/a.onnx", b"damaged");
    let sha = sha256(b"weights");
    let file = wanted("a.onnx", b"weights", &sha);
    let named = |file| pc.app().find_file(&file, &mut Check::Named).unwrap();
    same(named(file), &there);
    assert_eq!(named(wanted("b.onnx", b"weights", &sha)), None);
    assert_eq!(find(&pc.app(), &file).0, None);
    assert_eq!(named(file), None, "read, and it is another file");
}

/// A damaged list of checked files costs another read, never an error or a wrong answer.
#[test]
fn a_damaged_list_of_checked_files_is_ignored() {
    let pc = Computer::new();
    let there = pc.write("models/m/a.onnx", b"weights");
    pc.write("ai/verified-models.json", b"{\"half");
    let sha = sha256(b"weights");
    same(
        find(&pc.app(), &wanted("a.onnx", b"weights", &sha)).0,
        &there,
    );
}

/// A loader that opens a folder needs all files in one folder, under their own names.
#[test]
fn a_model_of_several_files_must_be_in_one_folder() {
    let pc = Computer::new();
    pc.write("models/one/model.bin", b"weights");
    pc.write("models/two/vocab.json", b"words");
    let (weights, words) = (sha256(b"weights"), sha256(b"words"));
    let files = [
        wanted("model.bin", b"weights", &weights),
        wanted("vocab.json", b"words", &words),
    ];
    let set = |pc: &Computer| {
        pc.app()
            .find_set(
                &files,
                &mut Check::Hash {
                    cancel: &AtomicBool::new(false),
                    progress: &mut |_, _| {},
                },
            )
            .unwrap()
    };
    assert_eq!(set(&pc), None, "split over two folders");
    pc.write("models/one/vocab.json", b"wordz");
    assert_eq!(set(&pc), None, "a file with other bytes");
    pc.write("models/three/vocab.json", b"words");
    let folder = pc.write("models/three/model.bin", b"weights");
    same(set(&pc), folder.parent().unwrap());
}

/// Cancel ends the search with an error, so an app never takes it for "not there" and downloads. Also
/// when there is no file to read.
#[test]
fn cancel_is_not_the_same_as_not_found() {
    let pc = Computer::new();
    let sha = sha256(b"weights");
    let file = wanted("a.onnx", b"weights", &sha);
    // Canceled before the search, or not until the first file is being read.
    let ask = |before: bool, reading: bool| {
        let cancel = AtomicBool::new(before);
        let mut progress = |_, _| cancel.store(reading, Ordering::Relaxed);
        let mut check = Check::Hash {
            cancel: &cancel,
            progress: &mut progress,
        };
        let set = pc.app().find_set(&[file], &mut check);
        [set, pc.app().find_file(&file, &mut check)].map(|answer| answer.map_err(|e| e.kind))
    };
    let stopped = Err(craft_ai_core::ErrorKind::Cancelled);
    assert_eq!(
        ask(true, false),
        [stopped.clone(), stopped.clone()],
        "no file"
    );
    let first = pc.write("models/a/a.onnx", b"weights");
    assert_eq!(
        ask(true, false),
        [stopped.clone(), stopped.clone()],
        "one to read"
    );

    // A copy that was checked before does not turn a cancelled reading into an answer.
    std::fs::remove_file(&first).unwrap();
    pc.write("models/b/a.onnx", b"weights");
    assert!(
        ask(false, false)
            .iter()
            .all(|answer| matches!(answer, Ok(Some(_))))
    );
    pc.write("models/a/a.onnx", b"weights");
    assert_eq!(
        ask(false, true)[0],
        stopped,
        "one to read before a checked one"
    );
}

/// Every app gets the same folder, and it is in the list the launcher shows.
#[test]
fn every_app_downloads_into_the_same_folder() {
    let pc = Computer::new();
    assert_eq!(pc.app().planned_folder().unwrap(), Some(pc.suite()));
    assert!(!pc.suite().exists(), "asking makes nothing");
    let first = pc.app().download_folder().unwrap();
    assert_eq!(first, pc.suite());
    assert!(first.is_dir());
    assert_eq!(pc.app().download_folder().unwrap(), first);
    let listed = pc.shared().load().unwrap().model_folders;
    assert_eq!(listed.len(), 1);
    assert!(listed[0].default);
}

/// The person's choice wins. A folder that is only linked, or another program's, is never written to.
#[test]
fn only_a_chosen_folder_replaces_the_suite_folder() {
    let pc = Computer::new();
    pc.link("comfy", FolderOrigin::ComfyUi, false);
    pc.link("linked", FolderOrigin::Chosen, false);
    assert_eq!(pc.app().download_folder().unwrap(), pc.suite());

    let pc = Computer::new();
    pc.link("big-disk", FolderOrigin::Chosen, true);
    assert_eq!(
        pc.app().download_folder().unwrap(),
        pc.dir.path().join("big-disk")
    );
    assert!(!pc.suite().exists(), "the suggestion is not made");
}

/// The suite's folder is in the list as another program's: nothing is downloaded there, and it is not
/// listed a second time.
#[test]
fn another_programs_folder_never_becomes_the_download_folder() {
    let pc = Computer::new();
    pc.link("models", FolderOrigin::ComfyUi, false);
    assert_eq!(pc.app().planned_folder().unwrap(), None, "nor is it shown");
    assert!(pc.app().download_folder().is_err());
    let listed = pc.shared().load().unwrap().model_folders;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].origin, FolderOrigin::ComfyUi);
}

/// With no suggestion from the computer, a folder the person chose is still the default, and only a
/// person with no folder at all is told to choose one.
#[test]
fn a_chosen_folder_needs_no_suggestion() {
    let pc = Computer::new();
    let store = ModelStore::new(pc.shared());
    assert!(store.download_folder().is_err());
    pc.link("chosen", FolderOrigin::Chosen, true);
    assert_eq!(
        store.download_folder().unwrap(),
        pc.dir.path().join("chosen")
    );
}

/// An app asks this before it offers to delete a model.
#[test]
fn a_shared_file_is_told_from_an_apps_own() {
    let pc = Computer::new();
    let shared = pc.write("models/m/a.onnx", b"weights");
    let own = pc.write("models-of-one-app/a.onnx", b"weights");
    assert!(pc.app().holds(&shared).unwrap());
    assert!(!pc.app().holds(&own).unwrap());
}

/// Two apps that want the same model at the same time: one downloads it, and both get that file. A
/// download that failed before them leaves nothing that counts as the model.
#[test]
fn apps_that_want_a_model_at_once_download_it_once() {
    let pc = Computer::new();
    let sha = sha256(b"weights");
    let downloads = AtomicUsize::new(0);
    let get = |fails: bool| {
        let file = wanted("a.onnx", b"weights", &sha);
        let cancel = AtomicBool::new(false);
        pc.app()
            .obtain_file("m", &file, &cancel, &mut |_, _| {}, |folder| {
                downloads.fetch_add(1, Ordering::SeqCst);
                std::fs::create_dir_all(folder).unwrap();
                std::thread::sleep(Duration::from_millis(50));
                if fails {
                    std::fs::write(folder.join("a.onnx.part"), b"weigh").unwrap();
                    return Err("cut");
                }
                std::fs::write(folder.join("a.onnx"), b"weights").unwrap();
                Ok(())
            })
    };
    assert!(matches!(get(true), Err(ObtainError::Download("cut"))));
    let paths = std::thread::scope(|s| {
        let apps = [(); 2].map(|()| s.spawn(|| get(false).unwrap()));
        apps.map(|app| app.join().unwrap())
    });
    assert_eq!(paths, [(); 2].map(|()| pc.suite().join("m").join("a.onnx")));
    assert_eq!(
        downloads.load(Ordering::SeqCst),
        2,
        "the failed one, and one for both"
    );
}
