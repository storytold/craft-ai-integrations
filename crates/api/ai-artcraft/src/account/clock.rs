//! Waiting that a person can stop, and the clock behind it.
use crate::account::error::{Error, ErrorKind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

/// The threads that wait for ArtCraft's answers.
const THREAD: &str = "artcraft-account";

/// Stops a call from another thread. Clones share one state, and a cancel is permanent.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<(Mutex<bool>, Condvar)>);

impl CancelToken {
    /// A token nobody has canceled.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stops the call that holds this token, and returns at once. The call ends without waiting for
    /// its request. The one exception is a paid request that went out:
    /// [`crate::account::generate::Generator::submit`] waits for its answer.
    pub fn cancel(&self) {
        *lock(&self.0.0) = true;
        self.0.1.notify_all();
    }

    /// Whether this token or a clone of it was canceled.
    pub fn is_cancelled(&self) -> bool {
        *lock(&self.0.0)
    }

    /// Waits for `time`, or until the token is canceled.
    pub fn wait(&self, time: Duration) {
        let guard = lock(&self.0.0);
        drop(self.0.1.wait_timeout_while(guard, time, |stop| !*stop));
    }

    /// An error of kind [`ErrorKind::Cancelled`] once this token is canceled.
    pub(crate) fn check(&self) -> Result<(), Error> {
        if self.is_cancelled() {
            Err(Error::new(ErrorKind::Cancelled, "the request was stopped"))
        } else {
            Ok(())
        }
    }

    /// Runs `work` on a thread of its own and waits for its answer or for a cancel. After a cancel
    /// the thread ends by itself, and its answer is dropped.
    pub(crate) fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Self) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        self.check()?;
        let answer = Arc::new(Mutex::new(None));
        let mut report = Report {
            cancel: self.clone(),
            slot: Arc::clone(&answer),
            value: None,
        };
        let failed = || Error::new(ErrorKind::Internal, "the request could not be run");
        let started = std::thread::Builder::new()
            .name(THREAD.to_owned())
            .spawn(move || {
                let value = work(&report.cancel);
                report.fill(value);
            });
        started.map_err(|_| failed())?;
        let guard = lock(&self.0.0);
        let waited = self
            .0
            .1
            .wait_while(guard, |stop| !*stop && lock(&answer).is_none());
        drop(waited);
        self.check()?;
        lock(&answer)
            .take()
            .flatten()
            .unwrap_or_else(|| Err(failed()))
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Hands over the answer when the thread ends. A thread that panicked hands over nothing, so
/// nobody waits for it forever.
struct Report<T> {
    cancel: CancelToken,
    slot: Arc<Mutex<Option<Option<T>>>>,
    value: Option<T>,
}

impl<T> Report<T> {
    fn fill(&mut self, value: T) {
        self.value = Some(value);
    }
}

impl<T> Drop for Report<T> {
    fn drop(&mut self) {
        // The waiting side looks at the slot under this lock, so it cannot miss the notice.
        let _waiting = lock(&self.cancel.0.0);
        *lock(&self.slot) = Some(self.value.take());
        self.cancel.0.1.notify_all();
    }
}

/// Time as this module sees it. Tests supply their own so no test sleeps.
pub trait Clock: Send + Sync {
    /// Time since a fixed point. It never goes back.
    fn now(&self) -> Duration;

    /// Waits for `time`. With a token, a cancel ends the wait early.
    fn pause(&self, time: Duration, cancel: Option<&CancelToken>);

    /// The date and time. [`Self::now`] can stand still while the computer sleeps, and this does not.
    fn date(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// The computer's own clock.
pub struct SystemClock(Instant);

impl Default for SystemClock {
    fn default() -> Self {
        Self(Instant::now())
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }

    fn pause(&self, time: Duration, cancel: Option<&CancelToken>) {
        match cancel {
            Some(cancel) => cancel.wait(time),
            None => std::thread::sleep(time),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    #[test]
    fn a_canceled_call_returns_while_its_request_still_runs() {
        let (end, wait) = mpsc::channel::<()>();
        let ended = Arc::new(AtomicBool::new(false));
        let mark = Arc::clone(&ended);
        let stopped = CancelToken::new().run(move |cancel| {
            cancel.cancel();
            // The time is only for a broken build, which would wait for this request.
            let _ = wait.recv_timeout(Duration::from_secs(10));
            mark.store(true, Ordering::SeqCst);
            Ok(())
        });
        assert_eq!(stopped.unwrap_err().kind, ErrorKind::Cancelled);
        assert!(
            !ended.load(Ordering::SeqCst),
            "the call waited for the request"
        );
        drop(end);
    }

    #[test]
    fn a_canceled_token_starts_no_request() {
        let cancel = CancelToken::new();
        cancel.cancel();
        let (ran, runs) = mpsc::channel();
        let stopped = cancel.run(move |_| {
            ran.send(())
                .map_err(|_| Error::new(ErrorKind::Internal, "nobody listens"))
        });
        assert_eq!(stopped.unwrap_err().kind, ErrorKind::Cancelled);
        // Without a request the sender is gone, so this does not wait.
        assert!(runs.recv().is_err());
    }

    #[test]
    fn a_request_that_panics_is_an_error_and_not_a_wait_without_end() {
        let failed = CancelToken::new()
            .run::<()>(|_| panic!("a fault"))
            .unwrap_err();
        assert_eq!(failed.kind, ErrorKind::Internal);
    }
}
