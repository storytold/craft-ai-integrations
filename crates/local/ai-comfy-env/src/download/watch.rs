//! Ends a file transfer that is canceled, or whose source sends no more of the file.
//!
//! One read of a response body returns only with data, at the end or with an error. The HTTP
//! client's limit on a read starts again at every byte that arrives, so a source that sends chunk
//! framing or trailers without data could keep a read going without a limit. A second thread
//! watches the transfer and shuts its connection, which ends the read.

use craft_ai_core::{AiError, ErrorKind};
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How often the watching thread looks.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// One transfer, and what the watching thread and the transfer tell each other.
pub(super) struct Watch<'a> {
    agent: ureq::Agent,
    cancel: &'a AtomicBool,
    /// When the read in progress began, `None` between reads: time spent on writing the file is
    /// not the source's.
    reading_since: Mutex<Option<Instant>>,
    stalled: AtomicBool,
}

impl<'a> Watch<'a> {
    /// Runs `transfer`, and shuts `agent` down for good when `cancel` is set or when one
    /// [`read`](Self::read) goes on for longer than `limit`. `agent` must serve this transfer only.
    /// A name lookup and a TCP connection being made are not interrupted.
    pub(super) fn over<T>(
        agent: ureq::Agent,
        limit: Duration,
        cancel: &'a AtomicBool,
        transfer: impl FnOnce(&Self) -> Result<T, AiError>,
    ) -> Result<T, AiError> {
        let watch = Self {
            agent,
            cancel,
            reading_since: Mutex::new(None),
            stalled: AtomicBool::new(false),
        };
        let watch = &watch;
        std::thread::scope(|scope| {
            // `_transferring` is dropped when the transfer ends, by a panic too. That ends the
            // watching thread, which the scope waits for.
            let (_transferring, ended) = channel::<()>();
            let watching = move || {
                while ended.recv_timeout(LOOK_AGAIN) == Err(RecvTimeoutError::Timeout) {
                    if watch.is_over(limit) {
                        watch.agent.clone().shutdown();
                        return;
                    }
                }
            };
            std::thread::Builder::new()
                .spawn_scoped(scope, watching)
                .map_err(|_| AiError::new(ErrorKind::Internal, "could not start the download"))?;
            transfer(watch)
        })
    }

    /// The agent the transfer uses.
    pub(super) fn agent(&self) -> &ureq::Agent {
        &self.agent
    }

    pub(super) fn canceled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Reads from `body` with the time running.
    pub(super) fn read(&self, body: &mut impl Read, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.set_reading(Some(Instant::now()));
        let read = body.read(buffer);
        self.set_reading(None);
        read
    }

    /// Whether the connection was shut because the source sent no more of the file.
    pub(super) fn stalled(&self) -> bool {
        self.stalled.load(Ordering::Relaxed)
    }

    fn set_reading(&self, since: Option<Instant>) {
        *self
            .reading_since
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = since;
    }

    /// Whether the transfer has to end now, and notes when that is because of a stall.
    fn is_over(&self, limit: Duration) -> bool {
        let since = *self
            .reading_since
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let stalled = since.is_some_and(|since| since.elapsed() > limit);
        self.stalled.store(stalled, Ordering::Relaxed);
        stalled || self.canceled()
    }
}
