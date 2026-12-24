//! A signed-in account: who it is, what it has, and signing out.
use crate::{
    config::AccountConfig,
    http::{Fail, Http},
    service::Core,
    session::Session,
    sign_in::PendingSignIn,
};
use craft_ai_core::{AiError, ErrorKind, SecretRef};
use craft_ai_native::secrets::SecretStore;
use serde_json::Value;
use std::{fmt, sync::Arc};

/// Longer than any name or identifier the server gives.
const MAX_TEXT: usize = 256;

/// Whose account it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// The server's identifier. It tells two accounts apart and is not a secret.
    pub id: String,
    /// The name to show, as in `@mira`.
    pub username: String,
}

impl Account {
    pub(crate) fn read(body: &Value) -> Option<Self> {
        let text = |field: &str| {
            let text = body.pointer(field)?.as_str()?;
            // The server allows ASCII names only, so a hidden or look-alike character is refused.
            let plain = text.bytes().all(|b| b.is_ascii_graphic());
            (plain && !text.is_empty() && text.len() <= MAX_TEXT).then(|| text.to_owned())
        };
        Some(Self {
            id: text("/user/user_token")?,
            username: text("/user/username")?,
        })
    }
}

/// A sign-out that did not finish.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignOutFailed {
    pub error: AiError,
    /// The server ended the session, and only removing it from this computer failed. When false,
    /// the saved session was left as it was.
    pub ended: bool,
}

/// What the server says about a saved session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionCheck {
    SignedIn(Account),
    /// Expired, ended, or the account is not allowed in. The server gives one answer for all.
    SignedOut,
    /// The server cannot read the session at all.
    NotAccepted,
}

/// The credit balance. The server spends monthly credits before banked ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Credits {
    pub free: u64,
    /// From the plan, renewed each month.
    pub monthly: u64,
    /// Bought.
    pub banked: u64,
    pub total: u64,
}

impl Credits {
    fn read(body: &Value) -> Option<Self> {
        let amount = |field: &str| body.get(field)?.as_u64();
        Some(Self {
            free: amount("free_credits")?,
            monthly: amount("monthly_credits")?,
            banked: amount("banked_credits")?,
            total: amount("sum_total_credits")?,
        })
    }
}

/// The ArtCraft account service.
#[derive(Clone)]
pub struct ArtCraftAccount {
    core: Arc<Core>,
}

impl fmt::Debug for ArtCraftAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArtCraftAccount").finish_non_exhaustive()
    }
}

impl ArtCraftAccount {
    /// # Errors
    /// Refuses an address that is neither the ArtCraft service nor on this computer.
    pub fn new(config: AccountConfig) -> Result<Self, AiError> {
        let local = config.is_local()?;
        Ok(Self {
            core: Arc::new(Core {
                http: Http::new(&config),
                clock: config.clock,
                local,
            }),
        })
    }

    /// Asks the server for a link to approve in the browser. Sends one request and never repeats
    /// it, so a lost answer is an error and the person decides whether to start again.
    ///
    /// Call [`Session::load`] first. When the store cannot be read, the sign-in cannot be saved.
    ///
    /// # Errors
    /// No connection, too many attempts from this network, a server fault, or a link that does
    /// not lead to the ArtCraft approval page.
    pub fn start_sign_in(&self) -> Result<PendingSignIn, AiError> {
        PendingSignIn::start(&self.core)
    }

    /// Asks whether a saved session still works.
    ///
    /// # Errors
    /// No usable answer. That says nothing about the session, so keep it.
    pub fn check_session(&self, session: &Session) -> Result<SessionCheck, AiError> {
        self.core.check(session).map_err(|fail| fail.error)
    }

    /// Reads the balance.
    ///
    /// # Errors
    /// [`craft_ai_core::ErrorKind::Auth`] when the session has ended. The server answers a session
    /// it cannot read with a general error, so after two errors in a row call
    /// [`Self::check_session`]. An unknown balance is an error and never 0.
    pub fn credits(&self, session: &Session) -> Result<Credits, AiError> {
        self.core
            .http
            .get("/v1/credits/namespace/artcraft", session)
            .and_then(|reply| Credits::read(&reply.body).ok_or_else(Fail::unexpected))
            .map_err(|fail| fail.error)
    }

    /// Ends the session saved under `key` on the server, then removes it from the store. Does
    /// nothing when none is saved.
    ///
    /// Unlock the store first. A store that includes a locked keys file reports a failed removal
    /// even when the session is gone from the other places it saves to. When such a store holds an
    /// older session behind this one, that one is removed without being ended.
    ///
    /// # Errors
    /// When the server did not confirm the end, the saved session stays so the person can try
    /// again. [`Self::forget`] removes it without the server.
    pub fn sign_out(&self, store: &dyn SecretStore, key: &SecretRef) -> Result<(), SignOutFailed> {
        let before = |error| SignOutFailed {
            error,
            ended: false,
        };
        let Some(session) = Session::load(store, key).map_err(before)? else {
            return Ok(());
        };
        self.core.end_once(&session).map_err(before)?;
        // Another app may have signed in under the same key meanwhile. That session is kept.
        if session.is_saved(store, key) == Ok(false) {
            return Ok(());
        }
        let after = |error| SignOutFailed { error, ended: true };
        store.delete(key).map_err(|e| after(session.hide(&e)))?;
        // A store made of several can leave a place it is not allowed to write to.
        if session.is_saved(store, key).map_err(after)? {
            return Err(after(AiError::new(
                ErrorKind::Internal,
                "the ended ArtCraft sign-in could not be removed from this computer",
            )));
        }
        Ok(())
    }

    /// Removes the saved session from this computer only. ArtCraft accepts it until it expires,
    /// so say that before calling this.
    ///
    /// # Errors
    /// The store's own error.
    pub fn forget(store: &dyn SecretStore, key: &SecretRef) -> Result<(), AiError> {
        store.delete(key)
    }
}
