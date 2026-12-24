//! The session: the secret itself, and the guard that ends one nobody saved.
use crate::service::Core;
use craft_ai_core::{AiError, SecretRef, SecretString};
use craft_ai_native::secrets::SecretStore;
use std::{fmt, sync::Arc};

/// Longer than any session the server signs.
const MAX_LEN: usize = 4096;

/// A signed-in session. It works as the whole account, so its value cannot be read or printed
/// outside this crate.
#[derive(Clone, Debug)]
pub struct Session(SecretString);

impl Session {
    /// The session saved under `key`, or `None` when nobody is signed in.
    ///
    /// # Errors
    /// [`craft_ai_core::ErrorKind::InvalidRequest`] when the saved value cannot be a session, so it can be
    /// removed. Any other error is the store's own, such as a locked password storage. That says
    /// nothing about the session, so keep it.
    pub fn load(store: &dyn SecretStore, key: &SecretRef) -> Result<Option<Self>, AiError> {
        let Some(saved) = store.get(key)? else {
            return Ok(None);
        };
        Self::read(saved.expose())
            .map(Some)
            .ok_or_else(|| AiError::invalid("the saved ArtCraft sign-in is damaged"))
    }

    /// Accepts only what can travel in a request header.
    pub(crate) fn read(value: &str) -> Option<Self> {
        let fits = !value.is_empty() && value.len() <= MAX_LEN;
        (fits && value.bytes().all(|b| b.is_ascii_graphic()))
            .then(|| Self(SecretString::new(value)))
    }

    pub(crate) fn expose(&self) -> &str {
        self.0.expose()
    }

    pub(crate) fn secret(&self) -> &SecretString {
        &self.0
    }

    pub(crate) fn is(&self, other: &Self) -> bool {
        self.expose() == other.expose()
    }

    /// Whether the store gives back this session.
    pub(crate) fn is_saved(
        &self,
        store: &dyn SecretStore,
        key: &SecretRef,
    ) -> Result<bool, AiError> {
        let saved = store.get(key).map_err(|e| self.hide(&e))?;
        Ok(saved.is_some_and(|saved| saved.expose() == self.expose()))
    }

    /// A store writes its own message, which could repeat the value.
    pub(crate) fn hide(&self, error: &AiError) -> AiError {
        AiError::redacted(error.kind, &error.message, &[&self.0])
    }
}

/// A session that is open on the server and saved nowhere. Dropping it makes one attempt to end
/// it, so a closed dialog or a panic does not leave it open.
pub(crate) struct Unsaved {
    core: Arc<Core>,
    session: Option<Session>,
}

impl Unsaved {
    pub fn new(core: Arc<Core>, session: Session) -> Self {
        Self {
            core,
            session: Some(session),
        }
    }

    pub fn session(&self) -> Option<&Session> {
        self.session.as_ref()
    }

    pub fn core(&self) -> Arc<Core> {
        Arc::clone(&self.core)
    }

    /// The session has been saved, so it stays open.
    pub fn keep(mut self) {
        self.session = None;
    }

    pub fn end(mut self) -> Result<(), StillOpen> {
        match self.session.take() {
            Some(session) => end(Arc::clone(&self.core), session),
            None => Ok(()),
        }
    }
}

impl Drop for Unsaved {
    fn drop(&mut self) {
        if let Some(session) = self.session.take() {
            // Nobody is left to tell.
            let _ = self.core.end_once(&session);
        }
    }
}

/// Ends a session on the server, or gives it back.
pub(crate) fn end(core: Arc<Core>, session: Session) -> Result<(), StillOpen> {
    match core.end(&session) {
        Ok(()) => Ok(()),
        Err(error) => Err(StillOpen::new(core, session, error)),
    }
}

/// A session that is still open. ArtCraft accepts it until it expires, so tell the person.
#[must_use = "the session is still open on the server"]
pub struct StillOpen(Box<Open>);

struct Open {
    core: Arc<Core>,
    session: Session,
    error: AiError,
}

impl StillOpen {
    pub(crate) fn new(core: Arc<Core>, session: Session, error: AiError) -> Self {
        Self(Box::new(Open {
            core,
            session,
            error,
        }))
    }

    /// Why it is still open.
    pub fn error(&self) -> &AiError {
        &self.0.error
    }

    /// Tries to end it, up to three times. Blocks for up to two and a half minutes with the
    /// default time limits.
    ///
    /// # Errors
    /// Gives the session back when it still could not be ended.
    pub fn end(self) -> Result<(), Self> {
        end(self.0.core, self.0.session)
    }
}

impl fmt::Debug for StillOpen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StillOpen")
            .field("error", &self.0.error)
            .finish_non_exhaustive()
    }
}
