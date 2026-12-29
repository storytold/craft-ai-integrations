//! What this module needs of a sign-in: the header for one request.
use crate::account::error::{Error, ErrorKind};
use craft_ai_core::SecretString;
use std::sync::Arc;

/// Longer than any session or access token.
const MAX_SECRET: usize = 16 * 1024;

/// A person's sign-in to ArtCraft, as the app keeps it. This module does not sign anybody in or
/// out, and saves nothing of a sign-in.
///
/// ```
/// use craft_ai_artcraft::account::{AccountSession, Error, SessionHeader};
/// use craft_ai_core::SecretString;
///
/// struct Website(SecretString);
///
/// impl AccountSession for Website {
///     fn header(&self) -> Result<SessionHeader, Error> {
///         SessionHeader::website(&self.0)
///     }
/// }
/// ```
pub trait AccountSession: Send + Sync {
    /// The header for a request that goes out now. It is asked for before every request that needs
    /// one, on a thread that may wait, so an access token that is about to end can be renewed here.
    ///
    /// # Errors
    /// [`ErrorKind::Auth`] when the person has to sign in again. Any other kind says that there is no
    /// header now, and that the sign-in may still be good. The message must hold no secret.
    fn header(&self) -> Result<SessionHeader, Error>;
}

impl<T: AccountSession + ?Sized> AccountSession for Arc<T> {
    fn header(&self) -> Result<SessionHeader, Error> {
        (**self).header()
    }
}

/// One of the two headers that ArtCraft accepts. `Debug` does not show its value.
#[derive(Clone, Debug)]
pub struct SessionHeader {
    pub(crate) name: &'static str,
    pub(crate) value: SecretString,
}

impl SessionHeader {
    /// For a session that the ArtCraft website gave.
    ///
    /// # Errors
    /// [`ErrorKind::Auth`] for a value that no header can hold.
    pub fn website(session: &SecretString) -> Result<Self, Error> {
        checked(session)?;
        Ok(Self {
            name: "session",
            value: session.clone(),
        })
    }

    /// For an access token of an OAuth sign-in.
    ///
    /// # Errors
    /// [`ErrorKind::Auth`] for a value that no header can hold.
    pub fn bearer(token: &SecretString) -> Result<Self, Error> {
        checked(token)?;
        Ok(Self {
            name: "authorization",
            value: SecretString::new(format!("Bearer {}", token.expose())),
        })
    }

    /// Whether `other` sends the same.
    pub(crate) fn is(&self, other: &Self) -> bool {
        self.name == other.name && self.value.expose() == other.value.expose()
    }
}

/// Visible ASCII without spaces, so that nothing can be added to the request.
fn checked(secret: &SecretString) -> Result<(), Error> {
    let text = secret.expose();
    let fits = !text.is_empty() && text.len() <= MAX_SECRET;
    if fits && text.bytes().all(|b| b.is_ascii_graphic()) {
        Ok(())
    } else {
        Err(Error::new(
            ErrorKind::Auth,
            "the ArtCraft sign-in on this computer cannot be used",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_holds_one_visible_value_and_does_not_show_it() {
        let secret = |text: &str| SecretString::new(text);
        let bearer = SessionHeader::bearer(&secret("needle")).unwrap();
        assert_eq!(
            (bearer.name, bearer.value.expose()),
            ("authorization", "Bearer needle")
        );
        assert!(!format!("{bearer:?}").contains("needle"));
        let long = "a".repeat(MAX_SECRET + 1);
        for bad in ["", "a b", "a\r\nx: y", "é", &long] {
            for made in [
                SessionHeader::website(&secret(bad)),
                SessionHeader::bearer(&secret(bad)),
            ] {
                assert_eq!(made.unwrap_err().kind, ErrorKind::Auth);
            }
        }
    }
}
