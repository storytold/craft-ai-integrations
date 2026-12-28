//! What an app sees of a job, the agreement and the small file of an account.
use super::files::{private, read_up_to};
use super::{Disk, Kept, LockTime, MAX_RECORD, change_refused, storage};
use crate::account::error::Error;
use crate::account::generate::record::{Job, JobId, Stage};
use craft_atomic::RenameRetry;
use std::{io, sync::PoisonError};

impl Disk {
    pub fn set_percent(&self, id: &JobId, percent: Option<u8>) {
        let mut memory = self.memory();
        match percent {
            Some(percent) => memory.percent.insert(id.clone(), percent),
            None => memory.percent.remove(id),
        };
    }

    /// The job as an app sees it.
    pub fn job(&self, kept: &Kept) -> Job {
        let on_its_way = kept.record.stage == Stage::Sending && self.is_worked_on(&kept.record.id);
        self.job_when(kept, on_its_way)
    }

    /// Like [`Self::job`], for a caller that knows whether the request is on its way.
    pub fn job_when(&self, kept: &Kept, on_its_way: bool) -> Job {
        let percent = self.memory().percent.get(&kept.record.id).copied();
        kept.record
            .to_job(kept.record.state(on_its_way, percent), kept.unsaved)
    }

    /// Runs `save`, which writes another agreement. Nothing is allowed after it failed, until another one
    /// works. With `at_once` nothing is allowed while it runs either.
    pub fn change_agreement(
        &self,
        at_once: bool,
        save: impl FnOnce() -> Result<(), Error>,
    ) -> Result<(), Error> {
        // Before the wait for another change, which can take as long as the disk does.
        self.memory().taking_back += usize::from(at_once);
        let _alone = self
            .agreement
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let saved = save();
        let mut memory = self.memory();
        // The file says it from here on, also when another window changes it.
        memory.forbidden = saved.is_err();
        memory.taking_back -= usize::from(at_once);
        saved
    }

    pub fn is_forbidden(&self) -> bool {
        let memory = self.memory();
        memory.forbidden || memory.taking_back > 0
    }

    /// Reads, changes and writes a small file of this folder. `change` gets no bytes when there is no
    /// file or a damaged one.
    pub fn change_file(
        &self,
        name: &str,
        change: impl FnOnce(Option<Vec<u8>>) -> Result<String, Error>,
    ) -> Result<(), Error> {
        let _lock = self
            .lock_change(&mut LockTime::new())
            .map_err(change_refused)?;
        let text = change(self.small_file(name)?)?;
        if !u64::try_from(text.len()).is_ok_and(|len| len <= MAX_RECORD) {
            return Err(storage("write", &io::ErrorKind::FileTooLarge.into()));
        }
        let file = self.dir.join(name);
        private()
            .atomic_write_custom(self.fs(), RenameRetry::platform(), &file, text.as_bytes())
            .map_err(|error| storage("write", &error))
    }

    /// `None` when there is no such file or it is too large to be one of ours.
    pub fn small_file(&self, name: &str) -> Result<Option<Vec<u8>>, Error> {
        match read_up_to(&self.dir.join(name), MAX_RECORD) {
            Ok(bytes) => Ok(bytes),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(storage("read", &error)),
        }
    }
}
