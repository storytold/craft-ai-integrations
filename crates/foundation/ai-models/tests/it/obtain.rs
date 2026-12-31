//! Getting a model: one download for everybody, of the right bytes, and nothing replaced.

use std::cell::Cell;
use std::sync::Barrier;

use craft_ai_core::ErrorKind;

use super::*;

/// Gets `file` in the model folder `folder` as an app does whose downloader, like our own
/// `Downloader::fetch`, makes the whole path and takes a file of the right size as it is. `source`
/// is what the network gives; `None` when the download must not run.
fn get(
    pc: &Computer,
    folder: &str,
    file: &Wanted<'_>,
    source: Option<&[u8]>,
) -> Result<PathBuf, ObtainError<()>> {
    let cancel = AtomicBool::new(false);
    pc.app()
        .obtain_file(folder, file, &cancel, &mut |_, _| {}, |folder| {
            let source = source.expect("nothing is downloaded");
            let path = folder.join(file.filename);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            if std::fs::metadata(&path).map(|m| m.len()).ok() != Some(file.size) {
                std::fs::write(&path, source).unwrap();
            }
            Ok(())
        })
}

fn refusal<T: std::fmt::Debug, E: std::fmt::Debug>(answer: Result<T, ObtainError<E>>) -> AiError {
    match answer {
        Err(ObtainError::Store(e)) => e,
        other => panic!("not a refusal: {other:?}"),
    }
}

/// A damaged file at its full size is never given as the model, although the downloader would take
/// it. The model is downloaded beside it, and the damaged file is left for the person.
#[test]
fn a_damaged_file_is_not_the_model_and_does_not_block_it() {
    let pc = Computer::new();
    let sha = sha256(b"weights");
    let file = wanted("a.onnx", b"weights", &sha);
    let damaged = pc.write("models/m/a.onnx", b"wXights");
    let path = get(&pc, "m", &file, Some(b"weights")).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"weights");
    assert_eq!(std::fs::read(&damaged).unwrap(), b"wXights");
    assert_eq!(get(&pc, "m", &file, None).unwrap(), path);
}

/// A download that gives other bytes is an error, and no app takes them for the model afterwards.
/// The next try works, and when that is damaged too the person is told where, not given a third copy.
#[test]
fn a_download_of_other_bytes_is_refused_and_not_recorded() {
    let pc = Computer::new();
    let sha = sha256(b"weights");
    let file = wanted("a.onnx", b"weights", &sha);
    let error = refusal(get(&pc, "m", &file, Some(b"wXights")));
    assert_eq!(error.kind, ErrorKind::Provider);
    assert_eq!(pc.app().find_file(&file, &mut Check::Known).unwrap(), None);

    let path = get(&pc, "m", &file, Some(b"weights")).unwrap();
    std::fs::write(&path, b"weightX").unwrap();
    let error = refusal(get(&pc, "m", &file, None));
    let folder = path.parent().unwrap().file_name().unwrap();
    assert!(
        error.message.contains(folder.to_str().unwrap()),
        "{error:?}"
    );
    std::fs::remove_file(&path).unwrap();
    assert_eq!(get(&pc, "m", &file, Some(b"weights")).unwrap(), path);
}

/// A download folder that is gone, for example with its drive, is reported. The downloader would
/// make the whole path again, maybe on another disk.
#[test]
fn a_download_folder_that_is_gone_is_not_made_again() {
    let pc = Computer::new();
    pc.link("drive", FolderOrigin::Chosen, true);
    let drive = pc.dir.path().join("drive");
    std::fs::remove_dir(&drive).unwrap();
    let sha = sha256(b"weights");
    let file = wanted("a.onnx", b"weights", &sha);
    let error = refusal(get(&pc, "m", &file, None));
    assert!(error.message.contains("missing"), "{error:?}");
    assert!(!drive.exists());
}

/// Two apps that keep the same model in folders of different names still download it once.
#[test]
fn apps_that_name_the_folder_differently_download_a_model_once() {
    let pc = Computer::new();
    let sha = sha256(b"weights");
    let (downloads, start) = (AtomicUsize::new(0), Barrier::new(2));
    let paths = std::thread::scope(|s| {
        let apps = ["sam", "segment"].map(|folder| {
            let (pc, sha, downloads, start) = (&pc, &sha, &downloads, &start);
            s.spawn(move || {
                let file = wanted("a.onnx", b"weights", sha);
                let cancel = AtomicBool::new(false);
                start.wait();
                pc.app()
                    .obtain_file(folder, &file, &cancel, &mut |_, _| {}, |folder| {
                        downloads.fetch_add(1, Ordering::SeqCst);
                        // Long enough for the other app to arrive; a slower machine only tests less.
                        std::thread::sleep(Duration::from_millis(200));
                        std::fs::create_dir_all(folder)?;
                        std::fs::write(folder.join("a.onnx"), b"weights")
                    })
                    .unwrap()
            })
        });
        apps.map(|app| app.join().unwrap())
    });
    assert_eq!(downloads.load(Ordering::SeqCst), 1);
    assert_eq!(paths[0], paths[1]);
}

/// Two apps that pin different versions of one file, of the same size or not, each keep their own:
/// neither overwrites the other's, so each is downloaded once.
#[test]
fn versions_with_one_name_do_not_replace_each_other() {
    for versions in [
        [b"version 1", b"version 2"].map(|v| v.as_slice()),
        [b"old", b"newer"],
    ] {
        let pc = Computer::new();
        for source in [true, false] {
            for bytes in versions {
                let sha = sha256(bytes);
                let file = wanted("a.onnx", bytes, &sha);
                let path = get(&pc, "m", &file, source.then_some(bytes)).unwrap();
                assert_eq!(std::fs::read(path).unwrap(), bytes);
            }
        }
    }
}

/// A model of several files: a download that was cut off goes on in the same folder and keeps the
/// file it finished, the next app uses that folder without a download, and a folder that has a file
/// of another version is left alone. Its first file is in a sub-folder, as many models have it.
#[test]
fn a_set_is_downloaded_once_into_one_folder() {
    let pc = Computer::new();
    let contents: [(&str, &[u8]); 2] = [("onnx/model.onnx", b"weights"), ("vocab.json", b"words")];
    let shas = contents.map(|(_, bytes)| sha256(bytes));
    let files = [0, 1].map(|i| wanted(contents[i].0, contents[i].1, &shas[i]));
    let written = Cell::new(0);
    // Downloads the files that are not there, at most `most` of them.
    let get = |pc: &Computer, most: usize| {
        let cancel = AtomicBool::new(false);
        pc.app()
            .obtain_set("m", &files, &cancel, &mut |_, _| {}, |folder| {
                let missing = contents
                    .iter()
                    .filter(|(name, _)| !folder.join(name).exists());
                for (n, (name, bytes)) in missing.enumerate() {
                    if n == most {
                        return Err("cut");
                    }
                    let path = folder.join(name);
                    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                    std::fs::write(path, bytes).unwrap();
                    written.set(written.get() + 1);
                }
                Ok(())
            })
    };
    assert!(matches!(get(&pc, 1), Err(ObtainError::Download("cut"))));
    let folder = pc.suite().join("m");
    assert_eq!(get(&pc, 2).unwrap(), folder);
    assert_eq!(get(&pc, 0).unwrap(), folder);
    assert_eq!(written.get(), 2, "each file once");
    let named = pc.app().find_set(&files, &mut Check::Named).unwrap();
    assert_eq!(named, Some(folder), "also on a settings page");

    let other = Computer::new();
    let vocab = other.write("models/m/vocab.json", b"other");
    let folder = get(&other, 2).unwrap();
    assert_ne!(folder, vocab.parent().unwrap());
    assert_eq!(std::fs::read(vocab).unwrap(), b"other");
}

/// Cancel while the download is checked is a cancel, and the file is there for the next try.
#[test]
fn cancel_after_the_download_keeps_the_file() {
    let pc = Computer::new();
    let sha = sha256(b"weights");
    let file = wanted("a.onnx", b"weights", &sha);
    let cancel = AtomicBool::new(false);
    let canceled = pc
        .app()
        .obtain_file("m", &file, &cancel, &mut |_, _| {}, |_| {
            pc.write("models/m/a.onnx", b"weights");
            cancel.store(true, Ordering::Relaxed);
            Ok::<_, ()>(())
        });
    assert_eq!(refusal(canceled).kind, ErrorKind::Cancelled);
    let path = get(&pc, "m", &file, None).unwrap();
    assert_eq!(path, pc.suite().join("m").join("a.onnx"));
}
