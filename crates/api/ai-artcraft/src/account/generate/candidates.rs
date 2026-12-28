//! Finding the picture of a request whose answer was lost.
use super::{
    Generator, Inner,
    record::{Job, JobId, Record, Stage, token},
    records::{Actor, only_a_person, unix},
};
use crate::account::{
    clock::CancelToken,
    error::{Error, ErrorKind},
    http::{Fail, Reply},
    picture::for_one_line,
};
use serde_json::Value;
use std::{collections::HashSet, fmt};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const RECENT_JOBS: &str = "/v1/jobs/session";
/// How long before and after the press a job can have started, in seconds.
const BEFORE: i64 = 2 * 60;
const AFTER: i64 = 10 * 60;
const MAX_NAME: usize = 100;

/// What can answer the question whether a picture was started.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Candidates {
    /// The jobs of this account from about the time of the press. An empty list proves nothing: ArtCraft
    /// lists the last 36 hours only, and not every finished job.
    pub found: Vec<Candidate>,
    /// The credits before the request.
    pub balance_was: u64,
    /// The credits now, when they could be read.
    pub balance_now: Option<u64>,
}

/// A job that may be the one that was asked for.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Candidate {
    /// The picture it was found for.
    pub(super) picture: JobId,
    pub(super) job: String,
    /// The model name to show, if ArtCraft supplied one.
    pub model_name: Option<String>,
    /// In Unix seconds, by ArtCraft's clock.
    pub created_at: i64,
    /// How many seconds after the press it started, also when this computer's clock is wrong. Below zero
    /// for one that started before.
    pub after_press: i64,
}

impl fmt::Debug for Candidate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Candidate")
            .field("model_name", &self.model_name)
            .field("created_at", &self.created_at)
            .finish_non_exhaustive()
    }
}

fn no_question() -> Error {
    Error::new(
        ErrorKind::InvalidRequest,
        "there is no open question about this picture",
    )
}

impl Generator {
    /// Looks for the jobs that an unsure request may have started. Nothing here chooses one.
    ///
    /// # Errors
    /// [`ErrorKind::InvalidRequest`] when there is no open question or the request is still on its way,
    /// [`ErrorKind::OtherAccount`], and the errors of a request.
    pub fn candidates(&self, id: &JobId, cancel: &CancelToken) -> Result<Candidates, Error> {
        let id = id.clone();
        self.run(cancel, move |inner, cancel| inner.candidates(&id, cancel))
    }

    /// The person said that this job is the picture. It is followed from then on. Uses no network.
    ///
    /// # Errors
    /// [`ErrorKind::InvalidRequest`] for [`Actor::Automation`], when there is no question, while the
    /// request is on its way, when the candidate was found for another picture, and when another picture
    /// already has this job. [`ErrorKind::Storage`] when the system does not give the file of another
    /// record, since that picture can have the job.
    pub fn adopt(&self, id: &JobId, candidate: &Candidate, actor: Actor) -> Result<Job, Error> {
        only_a_person(actor)?;
        if candidate.picture != *id {
            return Err(Error::new(
                ErrorKind::InvalidRequest,
                "this job was found for another picture",
            ));
        }
        let records = &self.inner.records;
        let listed = records.disk.every_record()?;
        if taken(
            &listed
                .kept
                .iter()
                .map(|kept| &kept.record)
                .collect::<Vec<_>>(),
        )
        .contains(candidate.job.as_str())
        {
            return Err(Error::new(
                ErrorKind::InvalidRequest,
                "another picture already has this job",
            ));
        }
        if let Some(error) = listed.not_read {
            return Err(error);
        }
        let kept = records.answer(id, |record| {
            (record.stage, record.job) = (Stage::Started, Some(candidate.job.clone()));
            Ok(())
        })?;
        Ok(records.disk.job_when(&kept, false))
    }
}

/// The jobs that a record has.
fn taken<'a>(records: &[&'a Record]) -> HashSet<&'a str> {
    records
        .iter()
        .filter_map(|record| record.job.as_deref())
        .collect()
}

impl Inner {
    pub(super) fn candidates(&self, id: &JobId, cancel: &CancelToken) -> Result<Candidates, Error> {
        let listed = self.records.disk.records()?;
        let records: Vec<&Record> = listed.kept.iter().map(|kept| &kept.record).collect();
        let record = records
            .iter()
            .find(|record| record.id == *id && record.stage == Stage::Sending)
            .ok_or_else(no_question)?;
        if self.records.disk.is_worked_on(id) {
            return Err(no_question());
        }
        cancel.check()?;
        self.same_account()?;
        cancel.check()?;
        let core = &self.signed.core;
        let session = self.session().with_cancel(cancel);
        let reply = core
            .http
            .get_list(RECENT_JOBS, &session)
            .map_err(|fail| fail.error)?;
        // This computer's clock can have been set since the press, so what the record says comes first.
        let ahead = record.clock_ahead.or_else(|| self.clock_ahead(&reply));
        let pressed = record.pressed_at.saturating_add(ahead.unwrap_or(0));
        let window = pressed.saturating_sub(BEFORE)..=pressed.saturating_add(AFTER);
        let taken = taken(&records);
        let jobs = reply
            .body
            .get("jobs")
            .and_then(Value::as_array)
            .ok_or_else(|| Fail::unexpected().error)?;
        let found = jobs
            .iter()
            .filter_map(|entry| Candidate::read(entry, record, pressed))
            .filter(|candidate| {
                window.contains(&candidate.created_at) && !taken.contains(candidate.job.as_str())
            })
            .collect();
        cancel.check()?;
        let balance_now = core.credits(&session).ok().map(|credits| credits.total);
        cancel.check()?;
        Ok(Candidates {
            found,
            balance_was: record.balance,
            balance_now,
        })
    }

    /// How many seconds ArtCraft's clock is ahead of this computer's, by an answer that just came.
    pub(super) fn clock_ahead(&self, reply: &Reply) -> Option<i64> {
        Some(
            reply
                .time?
                .saturating_sub(unix(self.signed.core.clock.date())),
        )
    }
}

impl Candidate {
    /// An opaque key that stays the same when the results are reordered.
    pub fn key(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        self.picture.hash(&mut hash);
        self.job.hash(&mut hash);
        hash.finish()
    }

    /// `None` for a job of another model and for an entry that cannot be used.
    fn read(entry: &Value, record: &Record, pressed: i64) -> Option<Self> {
        let text = |path: &str| {
            entry
                .pointer(path)
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
        };
        if text("/request/maybe_model_type")
            .is_some_and(|theirs| theirs != record.settings.model.as_str())
        {
            return None;
        }
        let created_at = OffsetDateTime::parse(text("/created_at")?, &Rfc3339)
            .ok()?
            .unix_timestamp();
        Some(Self {
            picture: record.id.clone(),
            job: token(entry.get("job_token"))?,
            model_name: text("/request/maybe_model_title")
                .map(|name| for_one_line(name, MAX_NAME))
                .filter(|name| !name.is_empty()),
            created_at,
            after_press: created_at.saturating_sub(pressed),
        })
    }
}
