//! What a [`super::Generator`] tried for each job since it was made.
use super::{
    Inner,
    record::{JobId, Privacy, Record, Stage},
};
use std::{path::PathBuf, sync::PoisonError, time::Duration};

/// The failed tries that go on in a later call, since ArtCraft asked for a long pause or could not be
/// reached.
#[derive(Clone, Copy, Default)]
pub(super) struct Tries {
    pub failed: u32,
    /// When the next one may be sent. `None` when none waits.
    pub not_before: Option<Duration>,
}

/// What was tried for one job.
#[derive(Clone, Default)]
pub(super) struct Run {
    /// When this generator asked for the first time.
    pub first: Option<Duration>,
    pub errors: u32,
    pub missing: u32,
    pub empty: u32,
    /// A job that was given up was asked about once more.
    pub asked_missing: bool,
    /// Marking private came to an end, and the record says how.
    pub marked: bool,
    /// Saving came to an end, and the record says how.
    pub saved: bool,
    pub mark: Tries,
    pub save: Tries,
    /// The picture that was written while its record could not be changed.
    pub file: Option<PathBuf>,
}

impl Run {
    /// Whether marking the finished picture private is left to do.
    pub fn has_to_mark(&self, record: &Record) -> bool {
        match record.private {
            Privacy::Private => false,
            Privacy::NotYet => true,
            Privacy::Failed => !self.marked,
        }
    }

    /// Whether saving the finished picture is left to do.
    pub fn has_to_save(&self, record: &Record) -> bool {
        record.stage == Stage::Finished && !self.saved
    }
}

impl Inner {
    pub(super) fn run_of(&self, id: &JobId) -> Run {
        let runs = self.runs.lock().unwrap_or_else(PoisonError::into_inner);
        runs.get(id).cloned().unwrap_or_default()
    }

    /// Changes what is known about the tries.
    pub(super) fn change_run(&self, id: &JobId, change: impl FnOnce(&mut Run)) -> Run {
        let mut runs = self.runs.lock().unwrap_or_else(PoisonError::into_inner);
        let run = runs.entry(id.clone()).or_default();
        change(run);
        run.clone()
    }
}
