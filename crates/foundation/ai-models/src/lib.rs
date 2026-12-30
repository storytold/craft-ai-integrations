//! One place for model files, for every Craft app and the launcher.
//!
//! An app that needs a model file asks [`ModelStore`] first. When any Craft app, the launcher or
//! the person already put those bytes in one of the shared folders, the app uses them where they
//! are. Otherwise the app downloads into [`ModelStore::download_folder`], where the next app finds
//! them. An app keeps its own downloader, licence notice and loader.
//!
//! ```no_run
//! use craft_ai_models::{ModelStore, ObtainError, Wanted};
//! # fn my_download(_: &std::path::Path) -> Result<(), String> { Ok(()) }
//! # fn main() -> Result<(), ObtainError<String>> {
//! let store = ModelStore::at_default_location().map_err(ObtainError::Store)?;
//! let model = Wanted {
//!     filename: "model.onnx",
//!     size: 1234,
//!     sha256: "0000000000000000000000000000000000000000000000000000000000000000",
//! };
//! let cancel = std::sync::atomic::AtomicBool::new(false);
//! // Uses the copy another app has, or runs the app's own download and checks what it left.
//! let _path = store.obtain_file("my-model", &model, &cancel, &mut |_, _| {}, my_download)?;
//! # Ok(())
//! # }
//! ```
//!
//! # Rules this crate keeps
//!
//! - A model is its bytes: size and SHA-256. A name alone never identifies one, and a file with the
//!   right bytes under another name is the same model.
//! - It never moves, renames, links, replaces or deletes a model file. A model whose name is taken by
//!   other bytes goes into a folder beside them.
//! - The person's own choice of download folder always wins over the suite's suggestion.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

mod find;
mod lock;
mod obtain;
mod place;
mod store;
mod verified;
mod walk;

pub use craft_ai_core::{AiError, ErrorKind};
pub use craft_ai_native::shared::SharedStore;
pub use find::{Check, Wanted};
pub use obtain::ObtainError;
pub use place::same_place_key;
pub use store::ModelStore;
