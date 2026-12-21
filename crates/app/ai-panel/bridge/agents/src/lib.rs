//! The suite's own agent permissions, plus the editor integration from this checkout.
// The parent workspace formats this module with its own rustfmt settings.
#[rustfmt::skip]
#[path = "../../../../ai-agents/src/lib.rs"]
mod permissions;
pub use craft_wingman as wingman;
pub use permissions::*;
#[cfg(feature = "panel")]
pub use {image, regex};
