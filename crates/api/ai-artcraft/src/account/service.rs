//! What every call shares: the HTTP client, the clock, and the questions about a session.
use crate::account::{
    clock::Clock,
    config::AccountConfig,
    error::{Error, ErrorKind},
    generate::{Generator, Records},
    http::{Fail, Http},
    person::{Account, Credits, SessionCheck},
    session::AccountSession,
};
use serde_json::Value;
use std::{fmt, sync::Arc};

pub(crate) struct Core {
    pub http: Http,
    pub clock: Arc<dyn Clock>,
    /// The service is on this computer, so its pictures are too.
    pub local: bool,
}

impl Core {
    /// Asks who the session belongs to. The server answers 200 with `logged_in: false` for an
    /// ended session and 401 for one it cannot read.
    pub fn check(&self, session: &dyn AccountSession) -> Result<SessionCheck, Fail> {
        let body = match self.http.get("/v1/session", session) {
            Ok(reply) => reply.body,
            // The app's own sign-in has ended, so ArtCraft was not asked.
            Err(fail) if fail.error.kind == ErrorKind::Auth && fail.status.is_none() => {
                return Ok(SessionCheck::SignedOut);
            }
            Err(fail) if fail.error.kind == ErrorKind::Auth => {
                return Ok(SessionCheck::NotAccepted);
            }
            Err(fail) => return Err(fail),
        };
        match body.get("logged_in").and_then(Value::as_bool) {
            Some(false) => Ok(SessionCheck::SignedOut),
            Some(true) => Account::read(&body)
                .map(SessionCheck::SignedIn)
                .ok_or_else(Fail::unexpected),
            None => Err(Fail::unexpected()),
        }
    }

    /// Reads the balance.
    pub fn credits(&self, session: &dyn AccountSession) -> Result<Credits, Error> {
        let read = self.http.get("/v1/credits/namespace/artcraft", session);
        read.and_then(|reply| Credits::read(&reply.body).ok_or_else(Fail::unexpected))
            .map_err(|fail| fail.error)
    }
}

/// The ArtCraft account service, for a person who is signed in to it. The app has the sign-in, as an
/// [`AccountSession`].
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
    /// Sends nothing.
    ///
    /// # Errors
    /// Refuses an address that is neither the ArtCraft service nor on this computer.
    pub fn new(config: AccountConfig) -> Result<Self, Error> {
        let core = Core {
            local: config.is_local()?,
            http: Http::new(&config),
            clock: config.clock,
        };
        Ok(Self {
            core: Arc::new(core),
        })
    }

    /// Asks whether a session still works, and whose it is.
    ///
    /// # Errors
    /// No usable answer. That says nothing about the session, so keep it.
    pub fn check_session(&self, session: &dyn AccountSession) -> Result<SessionCheck, Error> {
        self.core.check(session).map_err(|fail| fail.error)
    }

    /// Reads the balance.
    ///
    /// # Errors
    /// [`ErrorKind::Auth`] when the session has ended. The server answers a session it cannot read
    /// with a general error, so after two errors in a row call [`Self::check_session`]. An unknown
    /// balance is an error and never 0.
    pub fn credits(&self, session: &dyn AccountSession) -> Result<Credits, Error> {
        self.core.credits(session)
    }

    /// Makes pictures for `session` and keeps them in `records`, which has to be of the same account.
    /// Sends nothing.
    pub fn generator(&self, session: Arc<dyn AccountSession>, records: &Records) -> Generator {
        Generator::new(Arc::clone(&self.core), session, records.clone())
    }
}
