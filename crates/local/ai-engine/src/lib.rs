// Read by rustdoc alone (the docs, and the guide's examples as doc tests): a vendored copy of this crate has no
// file outside its own folder, so an ordinary build must not need the guide.
#![cfg_attr(any(doc, doctest), doc = include_str!("../../../../docs/ADD-AN-ENGINE.md"))]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

mod job;
mod memory;
mod provider;
mod registry;
mod runner;
pub mod testing;

pub use memory::{FreeMemory, LoadAdmission, LoadedModelInfo, Unloaded};
pub use provider::EngineProvider;
pub use registry::EngineRegistry;
pub use runner::{LoadedModel, ModelRunner, RunContext};
