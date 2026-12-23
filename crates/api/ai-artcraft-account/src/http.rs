//! Calls to the account service. No cookies, no redirects, and no server text in an error.
use crate::{config::AccountConfig, session::Session};
use craft_ai_core::{AiError, ErrorKind};
use craft_ai_http::json;
use serde_json::Value;
use std::io::Read;
use ureq::{Agent, Body, Timeout, config::Config, http::Response};

/// More than any account answer needs.
const MAX_REPLY: u64 = 256 * 1024;
/// Memory the parsed answer may take.
const MAX_PARSED: usize = 2 * 1024 * 1024;
/// Where the HTTP client writes the raw bytes of every request and answer at trace level.
const RAW_LOG: &str = "ureq_proto::util";

/// A call that gave no usable answer.
pub(crate) struct Fail {
    pub error: AiError,
    /// The status the server answered with, when it answered.
    pub status: Option<u16>,
    /// Asking the same thing again may work.
    pub again: bool,
    /// The server may have acted on the request and its answer did not arrive.
    pub lost: bool,
}

impl Fail {
    fn no_answer(message: &str, lost: bool) -> Self {
        Self {
            error: AiError::new(ErrorKind::Network, message),
            status: None,
            again: true,
            lost,
        }
    }

    /// Not JSON. A page from a proxy in between looks like this, so asking again is allowed.
    fn unreadable() -> Self {
        Self {
            again: true,
            lost: true,
            ..Self::unexpected()
        }
    }

    /// A whole answer without the expected fields. The next one would be the same.
    pub fn unexpected() -> Self {
        Self {
            error: AiError::new(
                ErrorKind::Provider,
                "ArtCraft sent an answer that could not be read",
            ),
            status: None,
            again: false,
            lost: false,
        }
    }

    fn refused(status: u16, retry_after: Option<u64>) -> Self {
        let (kind, message) = match status {
            401 | 403 => (ErrorKind::Auth, "ArtCraft did not accept the sign-in"),
            429 => (
                ErrorKind::RateLimited,
                "ArtCraft received too many requests from this network",
            ),
            400 | 404 | 405 | 413 | 422 => (
                ErrorKind::InvalidRequest,
                "ArtCraft did not accept the request",
            ),
            _ => (ErrorKind::Provider, "ArtCraft is not responding right now"),
        };
        let mut error = AiError::new(kind, message);
        error.retry_after_secs = retry_after;
        Self {
            error,
            status: Some(status),
            again: matches!(status, 408 | 429 | 500..=599),
            lost: matches!(status, 408 | 500..=599),
        }
    }
}

pub(crate) struct Reply {
    pub body: Value,
    /// The server's own time, from the `Date` header.
    pub date: Option<String>,
}

pub(crate) struct Http {
    base: String,
    settings: Config,
}

impl Http {
    pub fn new(config: &AccountConfig) -> Self {
        let settings = ureq::Agent::config_builder()
            .tls_config(craft_ai_http::tls_config())
            .proxy(craft_ai_http::proxy_for(&config.base))
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .timeout_resolve(Some(config.connect_timeout))
            .timeout_connect(Some(config.connect_timeout))
            .timeout_global(Some(config.request_timeout))
            .build();
        Self {
            base: config.base.clone(),
            settings,
        }
    }

    /// A new agent for every call. The server also sends the session as a cookie, and an agent
    /// would send it again when another crate turns on the client's cookie feature.
    fn agent(&self) -> Agent {
        Agent::new_with_config(self.settings.clone())
    }

    pub fn get(&self, path: &str, session: &Session) -> Result<Reply, Fail> {
        log_is_safe()?;
        decode(
            self.agent()
                .get(format!("{}{path}", self.base))
                .header("session", session.expose())
                .call(),
        )
    }

    pub fn post(&self, path: &str, body: &Value, session: Option<&Session>) -> Result<Reply, Fail> {
        log_is_safe()?;
        let mut request = self
            .agent()
            .post(format!("{}{path}", self.base))
            .content_type("application/json");
        if let Some(session) = session {
            request = request.header("session", session.expose());
        }
        decode(request.send(body.to_string().as_bytes()))
    }
}

/// Refuses to send while the program's log would record the raw bytes of a request.
fn log_is_safe() -> Result<(), Fail> {
    if log::log_enabled!(target: RAW_LOG, log::Level::Trace) {
        return Err(Fail {
            error: AiError::new(
                ErrorKind::Internal,
                "the ArtCraft account is off while the log records network data; turn off trace logging",
            ),
            status: None,
            again: false,
            lost: false,
        });
    }
    Ok(())
}

/// Whether a failed call may have reached the server. Failing to look up the host or to connect
/// did not. The client reports most of those as an I/O error, so only the kinds that an open
/// connection gives count.
fn may_have_arrived(error: &ureq::Error) -> bool {
    use std::io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, UnexpectedEof};
    match error {
        ureq::Error::HostNotFound
        | ureq::Error::ConnectionFailed
        | ureq::Error::ConnectProxyFailed(_)
        | ureq::Error::Tls(_)
        | ureq::Error::Rustls(_)
        | ureq::Error::Timeout(Timeout::Resolve | Timeout::Connect) => false,
        ureq::Error::Io(e) => matches!(
            e.kind(),
            BrokenPipe | ConnectionAborted | ConnectionReset | UnexpectedEof
        ),
        _ => true,
    }
}

fn decode(reply: Result<Response<Body>, ureq::Error>) -> Result<Reply, Fail> {
    let mut response =
        reply.map_err(|e| Fail::no_answer("could not reach ArtCraft", may_have_arrived(&e)))?;
    let header = |name: &str| {
        let value = response.headers().get(name)?.to_str().ok()?;
        Some(value.to_owned())
    };
    let status = response.status();
    if !status.is_success() {
        let retry_after = header("retry-after").and_then(|s| s.parse().ok());
        return Err(Fail::refused(status.as_u16(), retry_after));
    }
    let date = header("date");
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(MAX_REPLY + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Fail::no_answer("the connection to ArtCraft was interrupted", true))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_REPLY {
        return Err(Fail::unreadable());
    }
    let body = json::parse(&bytes, MAX_PARSED).map_err(|_| Fail::unreadable())?;
    if body.get("success").and_then(Value::as_bool) != Some(true) {
        return Err(Fail::unexpected());
    }
    Ok(Reply { body, date })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_from_an_offline_computer_did_not_arrive() {
        use std::io::{Error, ErrorKind};
        // A failed look-up of the host has no kind of its own.
        let offline = [
            Error::other("failed to look up address information"),
            Error::from(ErrorKind::NetworkUnreachable),
            Error::from(ErrorKind::ConnectionRefused),
        ];
        for error in offline {
            assert!(!may_have_arrived(&ureq::Error::Io(error)));
        }
        let reset = Error::from(ErrorKind::ConnectionReset);
        assert!(may_have_arrived(&ureq::Error::Io(reset)));
        assert!(may_have_arrived(&ureq::Error::Timeout(Timeout::Global)));
    }
}
