//! The model that enlarges a small picture 4 times: waifu2x `swin_unet`, art, noise level 2. The
//! recipe is in `craft-ai-engine-rten`'s `enlarge` module.

use crate::recipe::{Licence, ModelFile, NativeRoute, Source};

/// Where the file is downloaded from. The author releases it only inside a 701 MB archive
/// (nagadomi/nunif, release 0.0.0, `waifu2x_onnx_models_20250502.zip`). This public copy serves it
/// on its own; its SHA-256 is that of the file in the author's archive.
const REPO: &str = "deepghs/waifu2x_onnx";
const REVISION: &str = "333b95cc88a6a9f39abb6426ab580f0d673f1185";
const FILE: &str = "20250502/onnx_models/swin_unet/art/noise2_scale4x.onnx";

/// The file that enlarges a picture on this computer. `FolderDesk::ready_native` in
/// `craft-ai-client` finds or downloads it.
///
/// It is not in [`builtin`](crate::builtin): an app calls the engine with pixels, so there is no
/// connection to set up and nothing for a model picker to list.
pub fn enlarge_picture() -> NativeRoute {
    NativeRoute {
        provider: "rten".to_owned(),
        model: "waifu2x-art-4x".to_owned(),
        label: "waifu2x, built in (on the processor)".to_owned(),
        models: vec![ModelFile {
            folder: "waifu2x".to_owned(),
            filename: "swin_unet_art_noise2_scale4x.onnx".to_owned(),
            size_bytes: 18_905_524,
            sha256: "4208071a78b033fb4d060ede560f80ee6733c3b5a36b822b3cca250f028ff73f".to_owned(),
            source: Source::HuggingFace {
                repo: REPO.to_owned(),
                file: FILE.to_owned(),
                revision: Some(REVISION.to_owned()),
            },
            licence: Licence {
                name: "MIT, as declared by the author of waifu2x".to_owned(),
                url: Some("https://github.com/nagadomi/nunif/blob/master/LICENSE".to_owned()),
                accept_required: false,
                note: Some(
                    "The author confirms that the license covers the released model files: https://github.com/nagadomi/waifu2x/issues/478. The publisher of this copy states no license of its own."
                        .to_owned(),
                ),
            },
        }],
        note: None,
        fast_on_processor: true,
    }
}
