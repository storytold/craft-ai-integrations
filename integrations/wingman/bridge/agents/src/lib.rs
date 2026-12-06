//! The suite's own agent permissions, plus the editor integration from this checkout.
#[path = "../../../../../crates/app/ai-agents/src/lib.rs"]
mod permissions;
pub use craft_wingman as wingman;
pub use permissions::*;
#[cfg(feature = "panel")]
pub use {image, regex};
