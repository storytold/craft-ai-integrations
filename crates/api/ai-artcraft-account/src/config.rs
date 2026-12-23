//! Where the account service is and how long to wait for it.
use crate::clock::{Clock, SystemClock};
use craft_ai_core::{AiError, endpoint::Endpoint};
use std::{sync::Arc, time::Duration};

/// The only remote address a session is sent to.
const SERVICE: &str = "https://api.storyteller.ai";

/// Settings for [`crate::ArtCraftAccount`]. The default talks to the ArtCraft service.
#[derive(Clone)]
pub struct AccountConfig {
    /// The ArtCraft service, or an address on this computer for tests.
    pub base: String,
    pub connect_timeout: Duration,
    pub request_timeout: Duration,
    pub clock: Arc<dyn Clock>,
}

impl Default for AccountConfig {
    fn default() -> Self {
        Self::new(SERVICE)
    }
}

impl AccountConfig {
    pub fn new(base: impl Into<String>) -> Self {
        Self {
            base: base.into(),
            connect_timeout: Duration::from_secs(10),
            request_timeout: Duration::from_secs(20),
            clock: Arc::new(SystemClock::default()),
        }
    }

    /// Whether the service runs on this computer. Any other address than the ArtCraft service is
    /// refused.
    pub(crate) fn is_local(&self) -> Result<bool, AiError> {
        if self.base == SERVICE {
            return Ok(false);
        }
        let local = Endpoint::parse(&self.base)
            .is_ok_and(|e| e.is_loopback() && e.fingerprint() == self.base);
        if local {
            Ok(true)
        } else {
            Err(AiError::invalid(
                "the ArtCraft account address is not the ArtCraft service",
            ))
        }
    }
}
