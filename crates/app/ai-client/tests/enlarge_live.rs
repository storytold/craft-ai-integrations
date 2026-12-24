//! Downloads the real enlarging model (19 MB) from the catalogue's address into a temporary folder
//! and enlarges a picture with it, as an app does on first use.
#![cfg(feature = "rten")]

use std::sync::atomic::AtomicBool;

use craft_ai_client::enlarge::{Enlarger, Picture, SCALE, Samples};
use craft_ai_client::{FolderDesk, ModelDownloadConfig, ModelDownloader, NativeInstall};
use craft_ai_features::enlarge_picture;
use craft_ai_native::shared::SharedStore;

/// The address serves the exact file, and the engine runs it.
#[test]
#[ignore = "downloads the real 19 MB enlarging model"]
fn the_first_use_downloads_the_model_and_enlarges() {
    let dir = tempfile::tempdir().unwrap();
    let desk = FolderDesk::new(SharedStore::new(dir.path().join("connections.json")));
    desk.ensure_default_at(&dir.path().join("models")).unwrap();
    let cancel = AtomicBool::new(false);
    let route = enlarge_picture();
    let weights = desk
        .ready_native(
            &route,
            NativeInstall {
                downloader: &ModelDownloader::new(ModelDownloadConfig::default()),
                token: None,
                licences_accepted: false,
                cancel: &cancel,
                progress: &mut |_, _| {},
            },
        )
        .unwrap();
    let picture = Picture {
        width: 60,
        height: 30,
        channels: 3,
        samples: Samples::Eight([200, 40, 40].repeat(60 * 30)),
    };
    let large = Enlarger::load(&weights, &route.models[0].sha256)
        .unwrap()
        .enlarge(&picture, &cancel, &mut |_| {})
        .unwrap();
    assert_eq!((large.width, large.height), (60 * SCALE, 30 * SCALE));
    let Samples::Eight(bytes) = large.samples else {
        panic!("the depth changed");
    };
    let far = bytes
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|p| [p[0].abs_diff(200), p[1].abs_diff(40), p[2].abs_diff(40)]);
    assert!(far.max().unwrap() < 12);
}
