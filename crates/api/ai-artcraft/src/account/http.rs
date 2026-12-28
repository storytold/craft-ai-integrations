//! Calls to the account service and the picture host. No cookies, no redirects, and no server text
//! or picture address in an error.
use crate::account::{
    clock::CancelToken,
    config::AccountConfig,
    error::{Error, ErrorKind},
    last_look::LastLook,
    session::AccountSession,
};
use serde_json::Value;
use std::{
    io::Read,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use time::{OffsetDateTime, format_description::well_known::Rfc2822};
use ureq::unversioned::{
    resolver::DefaultResolver,
    transport::{Connector, DefaultConnector},
};
use ureq::{Agent, Body, Timeout, config::Config, http::Response};

/// More than any account answer needs.
const MAX_REPLY: u64 = 64 * 1024;
/// More than a list of models or of jobs needs.
const MAX_LIST: u64 = 4 * 1024 * 1024;
/// How much of a picture is read between two looks at the cancel token.
const PIECE: u64 = 64 * 1024;

/// A call that gave no usable answer.
pub(crate) struct Fail {
    pub error: Error,
    /// The status the server answered with, when it answered.
    pub status: Option<u16>,
    /// The server may have acted on the request and its answer did not arrive.
    pub lost: bool,
}

impl Fail {
    fn no_answer(message: &str, lost: bool) -> Self {
        let error = Error::new(ErrorKind::Network, message);
        Self {
            error,
            status: None,
            lost,
        }
    }

    /// Not JSON. A page from a proxy in between looks like this.
    fn unreadable() -> Self {
        Self {
            lost: true,
            ..Self::unexpected()
        }
    }

    /// A whole answer without the expected fields. The next one would be the same.
    pub fn unexpected() -> Self {
        let message = "ArtCraft sent an answer that could not be read";
        Self::refused_here(Error::new(ErrorKind::Provider, message))
    }

    /// This crate did not send it, or the answer is final.
    pub fn refused_here(error: Error) -> Self {
        Self {
            error,
            status: None,
            lost: false,
        }
    }

    /// `ours` is an answer with ArtCraft's own error body. A firewall or a proxy in between can send
    /// 401 and 403 too, and that says nothing about the session.
    fn refused(status: u16, ours: bool, retry_after: Option<u64>) -> Self {
        let (kind, message) = match status {
            401 if ours => (ErrorKind::Auth, "ArtCraft did not accept the sign-in"),
            401 | 403 => (
                ErrorKind::Provider,
                "ArtCraft or this network refused the request",
            ),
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
        let mut error = Error::new(kind, message);
        error.retry_after_secs = retry_after;
        Self {
            error,
            status: Some(status),
            lost: matches!(status, 408 | 500..=599),
        }
    }
}

pub(crate) struct Reply {
    pub body: Value,
    /// The server's own time in Unix seconds, from the `Date` header.
    pub time: Option<i64>,
}

pub(crate) struct Http {
    base: String,
    settings: Config,
    made_picture_timeout: Duration,
    generate_timeout: Duration,
}

/// What is known about a request that is sent only once.
pub(crate) enum Once {
    Yes(Reply),
    /// Refused by ArtCraft itself with 400, 401 or 402.
    Refused {
        status: u16,
        message: String,
    },
    /// The request was not sent.
    NotSent(Error),
    /// ArtCraft may have acted on it.
    Unsure,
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
            made_picture_timeout: config.made_picture_timeout,
            generate_timeout: config.generate_timeout,
        }
    }

    /// A new agent for every call. The server also sends the session as a cookie, and an agent
    /// would send it again when another crate turns on the client's cookie feature.
    fn agent(&self) -> Agent {
        Agent::new_with_config(self.settings.clone())
    }

    pub fn get(&self, path: &str, session: &dyn AccountSession) -> Result<Reply, Fail> {
        self.get_up_to(MAX_REPLY, path, session)
    }

    /// Like [`Self::get`], for an answer with many entries.
    pub fn get_list(&self, path: &str, session: &dyn AccountSession) -> Result<Reply, Fail> {
        self.get_up_to(MAX_LIST, path, session)
    }

    fn get_up_to(
        &self,
        limit: u64,
        path: &str,
        session: &dyn AccountSession,
    ) -> Result<Reply, Fail> {
        log_is_safe().map_err(Fail::refused_here)?;
        let signed = session.header().map_err(Fail::refused_here)?;
        let request = self.agent().get(format!("{}{path}", self.base));
        decode(
            request.header(signed.name, signed.value.expose()).call(),
            limit,
        )
    }

    /// Downloads a picture of up to `limit` bytes. The picture host gets no session.
    ///
    /// The caller has checked that `address` is on the picture host.
    pub fn picture(
        &self,
        address: &str,
        limit: u64,
        cancel: &CancelToken,
    ) -> Result<Vec<u8>, Error> {
        log_is_safe()?;
        let request = self.agent().get(address);
        let request = request
            .config()
            .timeout_global(Some(self.made_picture_timeout))
            .build();
        let response = request
            .call()
            .map_err(|_| Error::new(ErrorKind::Network, "could not reach ArtCraft's pictures"))?;
        let status = response.status().as_u16();
        if !response.status().is_success() {
            return Err(no_picture(status, retry_after(&response)));
        }
        let body = response.into_body();
        if body.content_length().is_some_and(|length| length > limit) {
            return Err(too_large());
        }
        read_picture(body.into_reader(), limit, cancel)
    }

    pub fn post(
        &self,
        path: &str,
        body: &Value,
        session: Option<&dyn AccountSession>,
    ) -> Result<Reply, Fail> {
        log_is_safe().map_err(Fail::refused_here)?;
        let mut request = self
            .agent()
            .post(format!("{}{path}", self.base))
            .content_type("application/json");
        if let Some(session) = session {
            let signed = session.header().map_err(Fail::refused_here)?;
            request = request.header(signed.name, signed.value.expose());
        }
        decode(request.send(body.to_string().as_bytes()), MAX_REPLY)
    }

    /// Sends a request that can cost credits. The caller must not send it again after
    /// [`Once::Unsure`].
    ///
    /// `last_look` is asked when the connection is there, right before the request is written. When it
    /// refuses, the request is not sent and its reason is the error. Through a proxy it is asked twice,
    /// as [`LastLook`] says.
    pub fn post_once<E: std::error::Error + Send + Sync + 'static>(
        &self,
        path: &str,
        body: &Value,
        session: &dyn AccountSession,
        last_look: impl Fn() -> Result<(), E> + Send + Sync + 'static,
    ) -> Result<Once, E> {
        if let Err(error) = log_is_safe() {
            return Ok(Once::NotSent(error));
        }
        let signed = match session.header() {
            Ok(header) => header,
            Err(error) => return Ok(Once::NotSent(error)),
        };
        // An agent of its own, as in `agent`.
        let reached = Arc::new(AtomicBool::new(false));
        let connector = DefaultConnector::new().chain(LastLook {
            wanted: last_look,
            reached: Arc::clone(&reached),
            has_proxy: self.settings.proxy().is_some(),
        });
        let agent = Agent::with_parts(self.settings.clone(), connector, DefaultResolver::default());
        let request = agent
            .post(format!("{}{path}", self.base))
            .content_type("application/json");
        let request = request.header(signed.name, signed.value.expose());
        let request = request
            .config()
            .timeout_global(Some(self.generate_timeout))
            .build();
        let mut response = match request.send(body.to_string().as_bytes()) {
            Ok(response) => response,
            Err(error) => {
                if let ureq::Error::Other(error) = error
                    && let Ok(refused) = error.downcast::<E>()
                {
                    return Err(*refused);
                }
                return Ok(if reached.load(Ordering::Relaxed) {
                    Once::Unsure
                } else {
                    Once::NotSent(Error::new(ErrorKind::Network, "could not reach ArtCraft"))
                });
            }
        };
        let status = response.status().as_u16();
        let time = server_time(&response);
        Ok(match (status, read(&mut response, MAX_REPLY)) {
            (200, Ok(body)) if succeeded(&body) == Some(true) => Once::Yes(Reply { body, time }),
            (400..=402, Ok(body)) if succeeded(&body) == Some(false) => {
                let message = body
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                Once::Refused { status, message }
            }
            _ => Once::Unsure,
        })
    }
}

/// What a status other than success says about a picture.
fn no_picture(status: u16, retry_after: Option<u64>) -> Error {
    match status {
        300..=399 => Error::new(
            ErrorKind::UnknownAddress,
            "ArtCraft sent this picture's request to another address, which was not opened",
        ),
        404 | 410 => Error::new(ErrorKind::Gone, "this picture is no longer available"),
        _ => Fail::refused(status, false, retry_after).error,
    }
}

pub(crate) fn too_large() -> Error {
    Error::new(ErrorKind::TooLarge, "this picture is too large")
}

/// Reads up to `limit` bytes and stops at the first one past it, without waiting for the rest of a
/// piece.
fn read_picture(mut from: impl Read, limit: u64, cancel: &CancelToken) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    let mut left = limit;
    loop {
        cancel.check()?;
        let read = from
            .by_ref()
            .take(PIECE.min(left.saturating_add(1)))
            .read_to_end(&mut bytes);
        let read = read.map_err(|_| {
            Error::new(
                ErrorKind::Network,
                "the download of the picture was interrupted",
            )
        })?;
        left = u64::try_from(read)
            .ok()
            .and_then(|read| left.checked_sub(read))
            .ok_or_else(too_large)?;
        if read == 0 {
            return Ok(bytes);
        }
    }
}

/// Refuses to send while the program's log would record the raw bytes of a request or a whole
/// address. Addresses hold the identifiers of a person's jobs and pictures.
pub(crate) fn log_is_safe() -> Result<(), Error> {
    if craft_http_log::records_bytes() || craft_http_log::records_addresses() {
        let message = "the ArtCraft account is off while the log records network data; turn off trace logging";
        return Err(Error::new(ErrorKind::Internal, message));
    }
    Ok(())
}

/// Whether a failed call may have reached the server. Only a failure that certainly came before a
/// connection counts as not sent. A wrong "maybe" costs the person a question. After a wrong "no" the
/// same picture could be paid for twice.
fn may_have_arrived(error: &ureq::Error) -> bool {
    match error {
        ureq::Error::HostNotFound
        | ureq::Error::ConnectionFailed
        | ureq::Error::ConnectProxyFailed(_)
        | ureq::Error::Tls(_)
        | ureq::Error::Rustls(_)
        | ureq::Error::Timeout(Timeout::Resolve | Timeout::Connect) => false,
        ureq::Error::Io(e) => {
            e.kind() != std::io::ErrorKind::ConnectionRefused && !is_failed_look_up(e)
        }
        _ => true,
    }
}

/// Whether the host's address was not found. The standard library has no stable error kind for it:
/// Windows gives its own codes, and other systems this message.
fn is_failed_look_up(error: &std::io::Error) -> bool {
    /// `WSAHOST_NOT_FOUND` to `WSANO_DATA`.
    const WINDOWS_CODES: std::ops::RangeInclusive<i32> = 11001..=11004;
    match error.raw_os_error() {
        Some(code) => cfg!(windows) && WINDOWS_CODES.contains(&code),
        None => error
            .to_string()
            .starts_with("failed to lookup address information"),
    }
}

/// The time of the `Date` header, in Unix seconds.
fn server_time(response: &Response<Body>) -> Option<i64> {
    let date = response.headers().get("date")?.to_str().ok()?;
    Some(OffsetDateTime::parse(date, &Rfc2822).ok()?.unix_timestamp())
}

fn retry_after(response: &Response<Body>) -> Option<u64> {
    response
        .headers()
        .get("retry-after")?
        .to_str()
        .ok()?
        .parse()
        .ok()
}

fn decode(reply: Result<Response<Body>, ureq::Error>, limit: u64) -> Result<Reply, Fail> {
    let mut response =
        reply.map_err(|e| Fail::no_answer("could not reach ArtCraft", may_have_arrived(&e)))?;
    let status = response.status();
    if !status.is_success() {
        let retry_after = retry_after(&response);
        let ours = status.as_u16() == 401
            && read(&mut response, MAX_REPLY).is_ok_and(|body| succeeded(&body) == Some(false));
        return Err(Fail::refused(status.as_u16(), ours, retry_after));
    }
    let time = server_time(&response);
    let body = read(&mut response, limit)?;
    if succeeded(&body) != Some(true) {
        return Err(Fail::unexpected());
    }
    Ok(Reply { body, time })
}

/// Every answer of the service, an error included, has this field.
fn succeeded(body: &Value) -> Option<bool> {
    body.get("success")?.as_bool()
}

fn read(response: &mut Response<Body>, limit: u64) -> Result<Value, Fail> {
    let mut bytes = Vec::new();
    let mut reader = response.body_mut().as_reader().take(limit + 1);
    reader
        .read_to_end(&mut bytes)
        .map_err(|_| Fail::no_answer("the connection to ArtCraft was interrupted", true))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        return Err(Fail::unreadable());
    }
    serde_json::from_slice(&bytes).map_err(|_| Fail::unreadable())
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
