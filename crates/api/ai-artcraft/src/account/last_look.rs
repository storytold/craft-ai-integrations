//! A question between the connection and the request that uses it.
use std::{
    error::Error,
    fmt,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use ureq::unversioned::transport::{ConnectionDetails, Connector, Transport};

/// Asks once more whether the request is wanted, as the last link of the client's connectors. The
/// connection is there by then, the TLS handshake of an HTTPS address is done, and nothing of the
/// request was written. With a proxy it asks twice: when the proxy is connected, and when the service
/// is connected through it.
///
/// A refusal is the client's [`ureq::Error::Other`] with the reason in it.
pub(crate) struct LastLook<F> {
    pub wanted: F,
    /// Set when the connection to the service itself is ready. Before that nothing of the request is sent.
    pub reached: Arc<AtomicBool>,
    /// Whether the client uses a proxy.
    pub has_proxy: bool,
}

impl<F> fmt::Debug for LastLook<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LastLook").finish_non_exhaustive()
    }
}

impl<In, E, F> Connector<In> for LastLook<F>
where
    In: Transport,
    E: Error + Send + Sync + 'static,
    F: Fn() -> Result<(), E> + Send + Sync + 'static,
{
    type Out = In;

    fn connect(
        &self,
        details: &ConnectionDetails<'_>,
        connection: Option<In>,
    ) -> Result<Option<In>, ureq::Error> {
        // The CONNECT proxy runs this chain with the proxy removed from its config.
        if !self.has_proxy || details.config.proxy().is_some() {
            self.reached.store(true, Ordering::Relaxed);
        }
        (self.wanted)().map_err(|refused| ureq::Error::Other(Box::new(refused)))?;
        Ok(connection)
    }
}
