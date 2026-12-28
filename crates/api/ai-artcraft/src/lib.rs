//! ArtCraft Omni, by either of two ways to pay.
//!
//! - [`ArtCraftProvider`] uses an API key and is a provider like those of the other crates.
//! - `account`, behind the `account` feature, uses the credits of a person who is signed in to
//!   ArtCraft. It is no provider, so only the person can start a request there.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]
#[cfg(feature = "account")]
pub mod account;
mod fill;
mod http;
mod models;
mod provider;
mod result;
pub use provider::{ArtCraftConfig, ArtCraftProvider};
