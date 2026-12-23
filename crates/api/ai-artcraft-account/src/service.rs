//! What every part of an account shares: the HTTP calls, the clock, and ending a session.
use crate::{
    account::{Account, SessionCheck},
    clock::Clock,
    http::{Fail, Http},
    session::Session,
};
use craft_ai_core::{AiError, Backoff, ErrorKind};
use serde_json::{Value, json};
use std::sync::Arc;

pub(crate) struct Core {
    pub http: Http,
    pub clock: Arc<dyn Clock>,
    /// The service is on this computer, so its approval page is too.
    pub local: bool,
}

impl Core {
    /// Asks who the session belongs to. The server answers 200 with `logged_in: false` for an
    /// ended session and 401 for one it cannot read.
    pub fn check(&self, session: &Session) -> Result<SessionCheck, Fail> {
        let body = match self.http.get("/v1/session", session) {
            Ok(reply) => reply.body,
            Err(fail) if fail.status == Some(401) => return Ok(SessionCheck::NotAccepted),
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

    /// Ends the session on the server, trying more than once.
    pub fn end(&self, session: &Session) -> Result<(), AiError> {
        self.retry(|| self.end_once(session))
    }

    /// Runs a call that is safe to repeat, up to three times.
    pub fn retry<T>(&self, call: impl FnMut() -> Result<T, AiError>) -> Result<T, AiError> {
        Backoff::STANDARD.run(
            |error| error.is_retryable() || error.kind == ErrorKind::Provider,
            call,
            |pause| self.clock.pause(pause, None),
        )
    }

    /// One attempt to end the session. Ending a session that has already ended succeeds.
    pub fn end_once(&self, session: &Session) -> Result<(), AiError> {
        let Err(fail) = self.logout(session) else {
            return Ok(());
        };
        // Sign-out answers with a general error for a session the server cannot read. When the
        // check no longer accepts the session, nothing is left to end.
        let ended = fail.status.is_some()
            && matches!(
                self.check(session),
                Ok(SessionCheck::NotAccepted | SessionCheck::SignedOut)
            );
        if ended { Ok(()) } else { Err(fail.error) }
    }

    fn logout(&self, session: &Session) -> Result<(), Fail> {
        self.http
            .post("/v1/logout", &json!({}), Some(session))
            .map(drop)
    }
}
