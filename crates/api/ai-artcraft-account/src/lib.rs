//! The ArtCraft account: signing in through the browser, checking the session, reading the credit
//! balance and signing out. It draws nothing and opens nothing; the app does both.
//!
//! ```text
//! ArtCraftAccount::start_sign_in   one request; gives the link and the code to show
//!   PendingSignIn::wait            asks until the browser answers, or a CancelToken stops it
//!     UnconfirmedSignIn            the app asks "Is this you?" and shows the account
//!       confirm                    saves the session in a SecretStore and ends the one it replaces
//!       reject                     ends it on the server
//! ```
//!
//! Invariants:
//!
//! - A sign-in creates one login request. Nothing here sends a second one by itself.
//! - A session that is not saved is ended on the server. When that fails, the caller gets a
//!   [`StillOpen`] and can try again. When the answer that held it was lost for good,
//!   [`SignInEnded::maybe_open`] says so.
//! - A save that fails puts back the session the store gave before. When that fails too,
//!   [`SaveFailed::not_restored`] says so.
//! - A session, a device token and an approval link never appear in `Debug` output or an error, and
//!   this crate logs nothing. The HTTP client writes raw bytes to the log at trace level under the
//!   target `ureq_proto::util`. No request is sent while that is on, but it can be turned on while
//!   an answer is on its way, so an app's logger must always drop that target.
//! - Every call blocks, some for minutes, so an app runs them away from its interface thread and
//!   closes its dialog without waiting for them.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

mod account;
mod clock;
mod config;
mod confirm;
mod http;
mod notice;
mod save;
mod service;
mod session;
mod sign_in;
mod web;

pub use account::{Account, ArtCraftAccount, Credits, SessionCheck, SignOutFailed};
pub use clock::{CancelToken, Clock, SystemClock};
pub use config::AccountConfig;
pub use confirm::{Confirmed, NotRestored, SaveFailed, UnconfirmedSignIn};
pub use notice::{CreditNotice, LOW_BELOW_PICTURES, credit_notice};
pub use session::{Session, StillOpen};
pub use sign_in::{EndReason, PendingSignIn, SignInEnded, WaitState};
pub use web::WebPage;
