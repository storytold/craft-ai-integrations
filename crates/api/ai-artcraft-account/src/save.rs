//! Saving a session in a store that may refuse, and putting the earlier value back when it does.
use crate::session::Session;
use craft_ai_core::{AiError, ErrorKind, SecretRef, SecretString};
use craft_ai_native::secrets::SecretStore;

/// A session that was not saved.
pub(crate) struct NotSaved {
    pub error: AiError,
    /// Set when the store could not be put back as it was.
    pub not_restored: Option<Lost>,
}

/// A store that could not be put back.
pub(crate) struct Lost {
    pub error: AiError,
    /// What it held before, unless it still gives that back.
    pub earlier: Option<Session>,
}

/// Saves `session` and returns the different one it replaced. Reads the store first and writes
/// nothing when that fails.
pub(crate) fn save(
    session: &Session,
    store: &dyn SecretStore,
    key: &SecretRef,
) -> Result<Option<Session>, NotSaved> {
    let earlier = store.get(key).map_err(|e| NotSaved {
        error: session.hide(&e),
        not_restored: None,
    })?;
    Saving {
        session,
        store,
        key,
        earlier,
    }
    .run()
}

struct Saving<'a> {
    session: &'a Session,
    store: &'a dyn SecretStore,
    key: &'a SecretRef,
    earlier: Option<SecretString>,
}

type Held = Result<Option<SecretString>, AiError>;

impl Saving<'_> {
    fn run(self) -> Result<Option<Session>, NotSaved> {
        let written = self
            .store
            .set(self.key, self.session.secret())
            .map_err(|e| self.hide(&e));
        let held = self.held();
        let error = match (&written, &held) {
            (Ok(()), Ok(now)) if self.is_new(now.as_ref()) => {
                return Ok(self.earlier().filter(|e| !e.is(self.session)));
            }
            // A store made of several can save in one and read from another.
            (Ok(()), Ok(_)) => AiError::new(
                ErrorKind::Internal,
                "another saved ArtCraft sign-in is in the way",
            ),
            (Err(error), _) | (Ok(()), Err(error)) => error.clone(),
        };
        let undone = self.undo(written.is_ok(), held);
        Err(NotSaved {
            error,
            not_restored: undone.err(),
        })
    }

    /// Puts the earlier value back unless the store shows that nothing of this save is left in it.
    /// A session another app saved meanwhile stays, when the store lets it be seen.
    fn undo(&self, wrote: bool, held: Held) -> Result<(), Lost> {
        let held = held.or_else(|_| self.held());
        let touched = match &held {
            Ok(now) if self.is_earlier(now.as_ref()) => wrote,
            Ok(Some(now)) => self.is_new(Some(now)),
            // The earlier value is gone, or nobody can look.
            Ok(None) | Err(_) => true,
        };
        let (put_back, held) = if touched {
            (self.put_back(wrote), self.held())
        } else {
            (Ok(()), held)
        };
        let as_before = matches!(&held, Ok(now) if self.is_earlier(now.as_ref()));
        let lost = match &held {
            Ok(now) => self.is_new(now.as_ref()) || (self.earlier.is_some() && !as_before),
            // The store does not let anyone look, so its own answer counts.
            Err(_) => false,
        };
        let error = match put_back {
            Err(error) => error,
            Ok(()) if lost => AiError::new(
                ErrorKind::Internal,
                "the ArtCraft sign-in saved before could not be put back",
            ),
            Ok(()) => return Ok(()),
        };
        Err(Lost {
            error,
            earlier: self.earlier().filter(|_| !as_before),
        })
    }

    fn put_back(&self, wrote: bool) -> Result<(), AiError> {
        // A store made of several writes to the first place that accepts and deletes from all, so
        // only a delete reaches a copy in another place.
        let cleared = if wrote || self.earlier.is_none() {
            self.store.delete(self.key).map_err(|e| self.hide(&e))
        } else {
            Ok(())
        };
        if let Some(earlier) = &self.earlier {
            // A place that is only read, such as an environment variable, still gives it back.
            let there = wrote && matches!(self.held(), Ok(now) if self.is_earlier(now.as_ref()));
            if !there {
                self.store
                    .set(self.key, earlier)
                    .map_err(|e| self.hide(&e))?;
            }
        }
        cleared
    }

    fn held(&self) -> Held {
        self.store.get(self.key).map_err(|e| self.hide(&e))
    }

    fn earlier(&self) -> Option<Session> {
        Session::read(self.earlier.as_ref()?.expose())
    }

    fn is_new(&self, value: Option<&SecretString>) -> bool {
        value.is_some_and(|v| v.expose() == self.session.expose())
    }

    fn is_earlier(&self, value: Option<&SecretString>) -> bool {
        value.map(SecretString::expose) == self.earlier.as_ref().map(SecretString::expose)
    }

    /// A store writes its own message, which could repeat either value.
    fn hide(&self, error: &AiError) -> AiError {
        let error = self.session.hide(error);
        match &self.earlier {
            Some(earlier) => AiError::redacted(error.kind, &error.message, &[earlier]),
            None => error,
        }
    }
}
