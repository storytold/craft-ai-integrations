//! What every test here shares: a clock, a session and the plain answers of the service.
use crate::server::Reply;
use craft_ai_artcraft::account::{AccountSession, CancelToken, Clock, Error, SessionHeader};
use craft_ai_core::SecretString;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

pub const SESSION: &str = "needle-session.signed_value";
pub const CHECK: &str = "/v1/session";
pub const CREDITS: &str = "/v1/credits/namespace/artcraft";

/// The date when a [`TestClock`] starts, in Unix seconds: 2026-12-23 10:00.
pub const START: u64 = 1_798_020_000;

/// The session of a person who signed in on the website.
pub struct Website;

impl AccountSession for Website {
    fn header(&self) -> Result<SessionHeader, Error> {
        SessionHeader::website(&SecretString::new(SESSION))
    }
}

/// Time that moves only when the code under test pauses, or when a test moves the date.
pub struct TestClock {
    now: Mutex<Duration>,
    /// Added to `now`, in seconds.
    date: Mutex<i64>,
}

impl Default for TestClock {
    fn default() -> Self {
        Self {
            now: Mutex::default(),
            date: Mutex::new(START.cast_signed()),
        }
    }
}

impl TestClock {
    /// Moves the date alone, as while the computer sleeps or when its clock is set.
    pub fn move_date(&self, seconds: i64) {
        *self.date.lock().unwrap() += seconds;
    }
}

impl Clock for TestClock {
    fn now(&self) -> Duration {
        *self.now.lock().unwrap()
    }

    fn pause(&self, time: Duration, cancel: Option<&CancelToken>) {
        if !cancel.is_some_and(CancelToken::is_cancelled) {
            *self.now.lock().unwrap() += time;
        }
    }

    fn date(&self) -> SystemTime {
        let date = Duration::from_secs(self.date.lock().unwrap().unsigned_abs());
        SystemTime::UNIX_EPOCH + date + self.now()
    }
}

pub fn json(body: &str) -> Reply {
    Reply::Json(200, body.to_owned())
}

/// The server's error body.
pub fn status(code: u16) -> Reply {
    Reply::Json(
        code,
        format!(r#"{{"success":false,"error_code":{code},"error_code_str":null}}"#),
    )
}

/// Too many requests, with the seconds the server asks to wait.
pub fn busy(seconds: &str) -> Reply {
    let headers = vec![("Retry-After", seconds.to_owned())];
    Reply::JsonWith(429, headers, "{}".to_owned())
}

/// An answer whose end never arrives.
pub fn cut_off() -> Reply {
    Reply::Raw(b"HTTP/1.1 200 OK\r\nContent-Length: 900\r\n\r\n{\"success\":tr".to_vec())
}

pub fn signed_in(name: &str) -> Reply {
    let body = serde_json::json!({
        "success": true,
        "logged_in": true,
        "user": { "user_token": "user_1", "username": name },
    });
    Reply::Json(200, body.to_string())
}

/// The start of a picture of this size.
pub fn png(width: u32, height: u32) -> Vec<u8> {
    [
        b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".as_slice(),
        &width.to_be_bytes(),
        &height.to_be_bytes(),
        &[8, 6, 0, 0, 0],
    ]
    .concat()
}

pub fn file(bytes: &[u8]) -> Reply {
    let length = bytes.len();
    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
    Reply::Raw([head.as_bytes(), bytes].concat())
}
