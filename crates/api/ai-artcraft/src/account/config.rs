//! Where the account service is and how long to wait for it.
use crate::account::{
    clock::{Clock, SystemClock},
    error::{Error, ErrorKind},
};
use std::{net::SocketAddr, sync::Arc, time::Duration};

/// The only remote address a session is sent to.
pub(crate) const SERVICE: &str = "https://api.storyteller.ai";

/// Settings for [`crate::account::ArtCraftAccount`]. The default talks to the ArtCraft service.
#[derive(Clone)]
#[non_exhaustive]
pub struct AccountConfig {
    /// The ArtCraft service, or for tests an address on this computer such as
    /// `http://127.0.0.1:8080`.
    pub base: String,
    /// How long to wait for a connection.
    pub connect_timeout: Duration,
    /// How long an ordinary request may take.
    pub request_timeout: Duration,
    /// How long to wait for the answer to the request that costs credits.
    pub generate_timeout: Duration,
    /// How long the download of a picture may take.
    pub made_picture_timeout: Duration,
    /// The clock used for waits, approvals, and record timestamps.
    pub clock: Arc<dyn Clock>,
}

impl Default for AccountConfig {
    fn default() -> Self {
        Self::new(SERVICE)
    }
}

impl AccountConfig {
    /// The usual settings for a service at `base`.
    pub fn new(base: impl Into<String>) -> Self {
        Self {
            base: base.into(),
            connect_timeout: Duration::from_secs(10),
            request_timeout: Duration::from_secs(20),
            generate_timeout: Duration::from_secs(180),
            made_picture_timeout: Duration::from_secs(600),
            clock: Arc::new(SystemClock::default()),
        }
    }

    /// Whether the service is on this computer. Any other address than that and the ArtCraft service
    /// is an error, so that no session goes there.
    pub(crate) fn is_local(&self) -> Result<bool, Error> {
        if self.base == SERVICE {
            return Ok(false);
        }
        let host = self.base.strip_prefix("http://");
        if host.is_some_and(is_this_computer) {
            Ok(true)
        } else {
            Err(Error::new(
                ErrorKind::InvalidRequest,
                "the ArtCraft account address is not the ArtCraft service",
            ))
        }
    }
}

/// Whether `host` is an address and port of this computer, such as `127.0.0.1:8080`.
pub(crate) fn is_this_computer(host: &str) -> bool {
    host.parse::<SocketAddr>()
        .is_ok_and(|address| address.ip().is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_goes_to_the_service_or_to_this_computer_only() {
        let local = |base: &str| AccountConfig::new(base).is_local().ok();
        assert_eq!(AccountConfig::default().is_local(), Ok(false));
        assert_eq!(local("http://127.0.0.1:8080"), Some(true));
        assert_eq!(local("http://[::1]:8080"), Some(true));
        for other in [
            "https://api.storyteller.ai.example",
            "https://api.storyteller.ai@example.com",
            "http://api.storyteller.ai",
            "https://api.storyteller.ai/",
            "http://192.0.2.1:80",
            "http://127.0.0.1:80@example.com",
            "http://localhost:80",
            "",
        ] {
            assert_eq!(local(other), None, "{other}");
        }
    }
}
