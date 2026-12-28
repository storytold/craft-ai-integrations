//! Pictures that a signed-in person pays for with ArtCraft credits.
//!
//! The crate's [`ArtCraftProvider`](crate::ArtCraftProvider) needs an API key. This module needs a
//! person's own sign-in instead. It does not sign anybody in: the app gives it an
//! [`AccountSession`], which says what to send with each request, so it works with every way to sign
//! in.
//!
//! ```text
//! ArtCraftAccount::check_session   whose session it is
//! ArtCraftAccount::credits         the balance
//! ArtCraftAccount::generator       makes pictures: see `generate`
//! ```
//!
//! Nothing here is a [`Provider`](craft_ai_core::Provider), and no provider factory can build it. An
//! assistant, a script or a workflow that uses the shared client can therefore not reach it, and
//! [`generate::Quote::approve`] refuses every request that is not a person's.
//!
//! The calls use the network and the disk and can wait, so an app makes them outside its UI thread.
mod clock;
mod config;
mod error;
pub mod generate;
mod http;
mod last_look;
mod person;
mod picture;
mod service;
mod session;
mod signed;

pub use clock::{CancelToken, Clock, SystemClock};
pub use config::AccountConfig;
pub use error::{Error, ErrorKind};
pub use person::{Account, Credits, SessionCheck};
pub use service::ArtCraftAccount;
pub use session::{AccountSession, SessionHeader};
