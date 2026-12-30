//! What can go wrong, in terms an app can act on.
use std::fmt;

/// What an app can do about an [`Error`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorKind {
    /// ArtCraft did not accept the session. The person signs in again.
    Auth,
    /// Too many requests. [`Error::retry_after_secs`] says how long to wait, when the server did.
    RateLimited,
    /// The request itself is wrong, such as a service address this module does not send to.
    InvalidRequest,
    /// ArtCraft could not be reached.
    Network,
    /// ArtCraft failed or sent something unusable.
    Provider,
    /// A record, an agreement or a picture could not be read, written or removed.
    Storage,
    /// The record is not usable and will not be later.
    Damaged,
    /// The call cannot be made as the program is set up now.
    Internal,
    /// A [`crate::account::CancelToken`] stopped the call.
    Cancelled,
    /// The record or the picture is no longer there, or this account may no longer see it.
    Gone,
    /// The session belongs to another account than the records.
    OtherAccount,
    /// ArtCraft gave an address for a picture that this module does not download from.
    UnknownAddress,
    /// The picture has more bytes or more pixels than this module accepts.
    TooLarge,
    /// The file is damaged or is not a PNG, JPEG, GIF or WebP picture.
    NotAPicture,
}

/// A failure. The message is in English, is for people and holds no session and no picture address.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Error {
    /// The category callers can use to handle the failure.
    pub kind: ErrorKind,
    /// English text safe to show to the person.
    pub message: String,
    /// How long the server asked to wait.
    pub retry_after_secs: Option<u64>,
}

impl Error {
    /// An error with no waiting time.
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            retry_after_secs: None,
        }
    }

    /// Asking the same thing again may work.
    pub(crate) fn may_pass(&self) -> bool {
        matches!(
            self.kind,
            ErrorKind::RateLimited | ErrorKind::Network | ErrorKind::Provider
        )
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}
