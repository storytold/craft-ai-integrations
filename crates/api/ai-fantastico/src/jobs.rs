//! Jobs: a worker thread per request, and the shared cell the provider polls.
//!
//! Submit validates and builds the request on the caller's thread, so a bad request fails before
//! anything is sent, then hands it to a worker that writes into a [`JobCell`]. Polls read the cell.
//!
//! While a worker waits on the account client, the transport under it runs on that same thread,
//! so the worker names its cell in a thread-local [`with_sink`] and streamed text goes straight
//! into it.
//!
//! Cancelling marks the job `Cancelled` at once and discards whatever the worker produces later.
//! A streamed reply is also closed at its next line, which ends the provider's work. A reply that
//! is not streamed cannot be interrupted mid-flight; its worker finishes and is discarded, within
//! the request's time budget. A cancelled worker sends nothing further, and it keeps its place
//! under the connection's cap until it has finished, so cancelling never lets more workers run
//! than the cap.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use craft_ai_core::job::{Event, JobSnapshot, JobState};
use craft_ai_core::{AiError, ErrorKind, JobId, Usage};

/// Finished jobs kept for polling before the oldest are forgotten.
const KEEP_FINISHED: usize = 64;
/// Most events one job keeps while waiting to be polled: past it the job fails rather than grows.
pub(crate) const MAX_EVENTS: usize = 65_536;

struct Inner {
    state: JobState,
    events: Vec<Event>,
    usage: Option<Usage>,
}

/// One job's shared state. Terminal states are final: later writes are ignored.
pub(crate) struct JobCell {
    inner: Mutex<Inner>,
}

impl JobCell {
    fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                state: JobState::Queued,
                events: Vec::new(),
                usage: None,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_terminal(&self) -> bool {
        self.lock().state.is_terminal()
    }

    pub fn start(&self) {
        let mut g = self.lock();
        if g.state == JobState::Queued {
            g.state = JobState::Running { percent: None };
        }
    }

    pub fn push(&self, event: Event) {
        let mut g = self.lock();
        if g.state.is_terminal() {
            return;
        }
        if g.events.len() >= MAX_EVENTS {
            g.state = JobState::Failed {
                error: AiError::new(
                    ErrorKind::Provider,
                    "too many events are waiting; poll the job while it runs",
                ),
            };
            g.events.clear();
            return;
        }
        g.events.push(event);
    }

    pub fn succeed(&self, usage: Option<Usage>) {
        let mut g = self.lock();
        if !g.state.is_terminal() {
            g.state = JobState::Succeeded;
            g.usage = usage;
        }
    }

    pub fn fail(&self, error: AiError) {
        let mut g = self.lock();
        if !g.state.is_terminal() {
            g.state = JobState::Failed { error };
        }
    }

    pub fn cancel(&self) {
        let mut g = self.lock();
        if !g.state.is_terminal() {
            g.state = JobState::Cancelled;
            g.events.clear();
        }
    }

    /// The state now and the events since the last call.
    pub fn snapshot(&self) -> JobSnapshot {
        let mut g = self.lock();
        JobSnapshot {
            state: g.state.clone(),
            events: std::mem::take(&mut g.events),
            usage: g.usage.clone(),
        }
    }
}

/// A worker's place under the connection's cap, given back when dropped (on a panic too).
struct Permit(Arc<AtomicUsize>);

impl Permit {
    fn take(workers: &Arc<AtomicUsize>, max: usize) -> Option<Self> {
        // Counted first and given back when refused: the count never lets more than `max` through.
        let before = workers.fetch_add(1, Ordering::SeqCst);
        let permit = Self(Arc::clone(workers));
        (before < max).then_some(permit)
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// All jobs of one provider.
pub(crate) struct Registry {
    next: AtomicU64,
    max_active: usize,
    /// Workers still running, whatever their jobs show: a cancelled job's worker counts until it ends.
    workers: Arc<AtomicUsize>,
    jobs: Mutex<Vec<(JobId, Arc<JobCell>)>>,
}

impl Registry {
    pub fn new(max_active: usize) -> Self {
        Self {
            next: AtomicU64::new(1),
            max_active: max_active.max(1),
            workers: Arc::new(AtomicUsize::new(0)),
            jobs: Mutex::new(Vec::new()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<(JobId, Arc<JobCell>)>> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self, id: &JobId) -> Option<Arc<JobCell>> {
        self.lock()
            .iter()
            .find(|(j, _)| j == id)
            .map(|(_, c)| Arc::clone(c))
    }

    /// Starts a worker that runs `work` and records how it ended.
    pub fn spawn(
        &self,
        work: impl FnOnce(&Arc<JobCell>) -> Result<Option<Usage>, AiError> + Send + 'static,
    ) -> Result<JobId, AiError> {
        let cell = Arc::new(JobCell::new());
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        let id = JobId::new(format!("fantastico-{n}"))
            .map_err(|e| AiError::new(ErrorKind::Internal, e.to_string()))?;
        let permit = Permit::take(&self.workers, self.max_active).ok_or_else(|| {
            AiError::new(
                ErrorKind::RateLimited,
                "too many jobs are running on this FANTASTICO connection; wait for one to finish",
            )
        })?;
        {
            let mut jobs = self.lock();
            jobs.push((id.clone(), Arc::clone(&cell)));
            while jobs.len() > KEEP_FINISHED {
                match jobs.iter().position(|(_, c)| c.is_terminal()) {
                    Some(i) => {
                        jobs.remove(i);
                    }
                    None => break,
                }
            }
        }
        let worker_cell = Arc::clone(&cell);
        let spawned = std::thread::Builder::new()
            .name(format!("craft-ai-{id}"))
            .spawn(move || {
                worker_cell.start();
                let outcome = work(&worker_cell);
                // Free before the job shows as finished, so whoever sees that can submit the next.
                drop(permit);
                match outcome {
                    Ok(usage) => worker_cell.succeed(usage),
                    Err(e) => worker_cell.fail(e),
                }
            });
        if spawned.is_err() {
            self.lock().retain(|(j, _)| j != &id);
            return Err(AiError::new(
                ErrorKind::Internal,
                "could not start a worker thread",
            ));
        }
        Ok(id)
    }
}

/// Where the streaming transport on this thread delivers text.
struct Sink {
    cell: Arc<JobCell>,
    /// False for a structured request: its text is JSON, delivered whole at the end.
    deltas: bool,
    /// Whether the last reply came as a stream, so its text has gone out as deltas. A server may
    /// answer a streaming request with a whole reply, whose text then still has to be delivered.
    streamed: Cell<bool>,
    /// Whether any text has gone out as deltas. Deltas cannot be taken back, so from then on the
    /// request is not sent again: a second reply would follow the first one's beginning.
    shown: Cell<bool>,
}

thread_local! {
    static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
}

fn set_sink(sink: Option<Sink>) {
    SINK.with(|s| {
        if let Ok(mut slot) = s.try_borrow_mut() {
            *slot = sink;
        }
    });
}

/// Runs `f` with this thread's streamed text going to `cell`. Also says whether the last reply
/// `f` received came as a stream ([`note_reply_streamed`]).
pub(crate) fn with_sink<R>(cell: &Arc<JobCell>, deltas: bool, f: impl FnOnce() -> R) -> (R, bool) {
    set_sink(Some(Sink {
        cell: Arc::clone(cell),
        deltas,
        streamed: Cell::new(false),
        shown: Cell::new(false),
    }));
    let r = f();
    let streamed = SINK.with(|s| {
        s.try_borrow()
            .ok()
            .and_then(|slot| slot.as_ref().map(|k| k.streamed.get()))
            .unwrap_or(false)
    });
    set_sink(None);
    (r, streamed)
}

/// Records whether the reply just read came as a stream, for the job this thread works for.
pub(crate) fn note_reply_streamed(streamed: bool) {
    SINK.with(|s| {
        if let Ok(slot) = s.try_borrow()
            && let Some(sink) = slot.as_ref()
        {
            sink.streamed.set(streamed);
        }
    });
}

/// A piece of streamed text, for the job this thread works for (if any).
pub(crate) fn emit_text(text: &str) {
    SINK.with(|s| {
        if let Ok(slot) = s.try_borrow()
            && let Some(sink) = slot.as_ref().filter(|k| k.deltas)
        {
            sink.shown.set(true);
            sink.cell.push(Event::TextDelta {
                text: text.to_owned(),
            });
        }
    });
}

/// Whether text of the job this thread works for has already gone out as deltas.
pub(crate) fn text_shown() -> bool {
    SINK.with(|s| {
        s.try_borrow()
            .ok()
            .and_then(|slot| slot.as_ref().map(|k| k.shown.get()))
            .unwrap_or(false)
    })
}

/// Whether the job this thread works for has ended (cancelled, or failed on its backlog).
pub(crate) fn sink_stopped() -> bool {
    SINK.with(|s| {
        s.try_borrow()
            .ok()
            .and_then(|slot| slot.as_ref().map(|k| k.cell.is_terminal()))
            .unwrap_or(false)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Event {
        Event::TextDelta { text: s.into() }
    }

    #[test]
    fn events_are_delivered_once_and_terminal_states_are_final() {
        let c = JobCell::new();
        c.start();
        c.push(text("a"));
        assert_eq!(c.snapshot().events.len(), 1);
        assert!(c.snapshot().events.is_empty());
        c.cancel();
        c.push(text("late"));
        c.succeed(None);
        c.fail(AiError::new(ErrorKind::Provider, "late"));
        let s = c.snapshot();
        assert_eq!(s.state, JobState::Cancelled);
        assert!(s.events.is_empty());
    }

    #[test]
    fn a_backlog_past_the_cap_fails_the_job() {
        let c = JobCell::new();
        c.start();
        for _ in 0..MAX_EVENTS {
            c.push(text("a"));
        }
        c.push(text("one too many"));
        let s = c.snapshot();
        assert!(matches!(s.state, JobState::Failed { .. }));
        assert!(s.events.is_empty());
    }

    #[test]
    fn the_sink_reaches_only_its_own_thread_and_only_while_set() {
        let cell = Arc::new(JobCell::new());
        cell.start();
        emit_text("before");
        with_sink(&cell, true, || {
            emit_text("in");
            std::thread::scope(|s| {
                s.spawn(|| emit_text("other thread"));
            });
            assert!(!sink_stopped());
        });
        emit_text("after");
        let events = cell.snapshot().events;
        assert_eq!(events, [text("in")]);
        with_sink(&cell, false, || emit_text("structured"));
        assert!(cell.snapshot().events.is_empty());
        cell.cancel();
        with_sink(&cell, true, || assert!(sink_stopped()));
        assert!(!sink_stopped());
    }
}
