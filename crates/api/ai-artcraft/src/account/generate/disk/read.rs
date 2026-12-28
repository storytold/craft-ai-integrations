//! Reading the records.
use super::files::read_up_to;
use super::{
    Disk, Kept, LOCK_POLL, Listed, MAX_RECORD, Memory, Newer, READ_TRIES, job_of, no_such_job,
    storage,
};
use crate::account::error::{Error, ErrorKind};
use crate::account::generate::record::{JobId, Record};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::PathBuf,
};

impl Disk {
    /// The record in its file. `None` when there is none, and an error when it cannot be read.
    pub(super) fn read_file(&self, id: &JobId) -> Result<Option<Record>, Error> {
        let file = self.record_file(id);
        #[cfg(test)]
        {
            let mut left = self.reads_refused.lock().unwrap();
            if *left > 0 {
                *left -= 1;
                return Err(Error::new(ErrorKind::Storage, "in use"));
            }
        }
        let bytes = match read_up_to(&file, MAX_RECORD) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            // It holds up the next picture, so the person has to know which file it is.
            Err(error) => {
                return Err(Error::new(
                    ErrorKind::Storage,
                    format!("couldn't read the record {} ({error})", file.display()),
                ));
            }
        };
        let damaged = || {
            Error::new(
                ErrorKind::Damaged,
                "the record of this picture cannot be read",
            )
        };
        let ours = |record: &Record| record.id == *id && record.account == self.account;
        bytes
            .as_deref()
            .and_then(Record::from_json)
            .filter(ours)
            .map(Some)
            .ok_or_else(damaged)
    }

    /// The newest copy of a record.
    pub(super) fn current(&self, memory: &mut Memory, id: &JobId) -> Result<Option<Kept>, Error> {
        self.newest(memory, id, self.read_file(id))
    }

    /// The records that count as deleted here and whose files have a job, since another window may have found
    /// the picture. A request that costs credits looks at them too.
    pub fn found_after_deletion(&self) -> Vec<Record> {
        let memory = self.memory();
        let deleted = memory.newer.iter().filter(|(_, newer)| newer.is_none());
        let on_disk = deleted.map(|(id, _)| self.read_file(id)).filter(was_found);
        on_disk.filter_map(|record| record.ok().flatten()).collect()
    }

    /// The newest copy of a record whose file has `on_disk`.
    pub(super) fn newest(
        &self,
        memory: &mut Memory,
        id: &JobId,
        on_disk: Result<Option<Record>, Error>,
    ) -> Result<Option<Kept>, Error> {
        if let (Some(Some(newer)), Ok(Some(record))) = (memory.newer.get(id), &on_disk)
            && newer.has_other_job(record)
        {
            memory.newer.remove(id);
            memory.percent.remove(id);
        }
        Ok(match memory.newer.get(id) {
            Some(None) => {
                on_disk?;
                None
            }
            Some(Some(newer)) if self.was_deleted(newer) || newer.was_erased(&on_disk) => None,
            Some(Some(newer)) => Some(Kept {
                record: newer.with(on_disk.ok().flatten().as_ref()),
                unsaved: true,
            }),
            None => on_disk?.map(|record| Kept {
                record,
                unsaved: false,
            }),
        })
    }

    /// Another window deleted the record this change came from, as for a request that was not sent. Then the
    /// lock file of the job is gone too. Without the record alone, the question about the request stays open.
    /// A copy with a job is kept, since the paid picture may be known only here.
    pub(super) fn was_deleted(&self, newer: &Newer) -> bool {
        newer.from.is_some() && newer.record.job.is_none() && self.has_no_files(&newer.record.id)
    }

    pub(super) fn has_no_files(&self, id: &JobId) -> bool {
        let is_gone = |file: PathBuf| matches!(fs::exists(file), Ok(false));
        is_gone(self.record_file(id)) && is_gone(self.lock_file(id))
    }

    /// Forgets a change of a record that another window deleted. A lock on the job creates its lock file
    /// again, and [`Self::was_deleted`] could not tell after that.
    pub(super) fn forget_deleted(&self, id: &JobId) {
        let mut memory = self.memory();
        if matches!(memory.newer.get(id), Some(Some(newer)) if self.was_deleted(newer)) {
            memory.newer.remove(id);
        }
    }

    pub fn record(&self, id: &JobId) -> Result<Option<Kept>, Error> {
        self.current(&mut self.memory(), id)
    }

    /// The record of a job that has to be there. Like [`Self::every_record`], it waits a little for a file
    /// that the system does not give now, unless a newer copy is in memory.
    pub fn known(&self, id: &JobId) -> Result<Kept, Error> {
        read_soon(|| self.record(id))?.ok_or_else(no_such_job)
    }

    /// The names of the files in the folder. A folder that is not there is empty.
    pub(super) fn names(&self) -> Result<Vec<String>, Error> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(storage("list", &error)),
        };
        let mut names = Vec::new();
        for entry in entries {
            names.extend(
                entry
                    .map_err(|error| storage("list", &error))?
                    .file_name()
                    .into_string()
                    .ok(),
            );
        }
        Ok(names)
    }

    /// The jobs that have a record on the disk or in memory, each one once.
    pub(super) fn ids(&self, memory: &Memory) -> Result<BTreeSet<JobId>, Error> {
        let mut ids: BTreeSet<JobId> = memory.newer.keys().cloned().collect();
        ids.extend(self.names()?.iter().filter_map(|name| job_of(name)));
        Ok(ids)
    }

    /// Every record, newest first.
    pub fn records(&self) -> Result<Listed, Error> {
        let mut memory = self.memory();
        let mut listed = Listed {
            kept: Vec::new(),
            unreadable: 0,
            not_read: None,
            unread: Vec::new(),
        };
        for id in self.ids(&memory)? {
            match self.current(&mut memory, &id) {
                Ok(kept) => listed.kept.extend(kept),
                Err(error) => {
                    listed.unreadable += 1;
                    if error.kind == ErrorKind::Storage {
                        listed.not_read = Some(error);
                        listed.unread.push(id);
                    }
                }
            }
        }
        newest_first(&mut listed.kept);
        Ok(listed)
    }

    /// Like [`Self::records`], for a decision that needs all of them. Another program can keep a file
    /// from being read for a moment, so it waits a little for such a file, as [`read_again`] does.
    pub fn every_record(&self) -> Result<Listed, Error> {
        read_again(|| self.records())
    }
}

/// Reads the records until the system gives all of their files, up to [`READ_TRIES`] times. A record that
/// the last try did not get is listed as an earlier one read it, and `not_read` is set all the same.
pub(in crate::account::generate) fn read_again(
    mut read: impl FnMut() -> Result<Listed, Error>,
) -> Result<Listed, Error> {
    let mut earlier = BTreeMap::new();
    for _ in 1..READ_TRIES {
        let listed = read()?;
        if listed.not_read.is_none() {
            return Ok(listed);
        }
        earlier.extend(
            listed
                .kept
                .into_iter()
                .map(|kept| (kept.record.id.clone(), kept)),
        );
        std::thread::sleep(LOCK_POLL);
    }
    let mut listed = read()?;
    listed
        .kept
        .extend(listed.unread.iter().filter_map(|id| earlier.remove(id)));
    newest_first(&mut listed.kept);
    Ok(listed)
}

pub(super) fn newest_first(kept: &mut [Kept]) {
    kept.sort_by(|a, b| {
        (b.record.pressed_at, &b.record.id).cmp(&(a.record.pressed_at, &a.record.id))
    });
}

/// Reads one record until the system gives its file, up to [`READ_TRIES`] times.
pub(super) fn read_soon<T>(mut read: impl FnMut() -> Result<T, Error>) -> Result<T, Error> {
    for _ in 1..READ_TRIES {
        let result = read();
        if !is_not_given(&result) {
            return result;
        }
        std::thread::sleep(LOCK_POLL);
    }
    read()
}

/// The system did not give the file now. What it says is not known, and a later try can work.
pub(super) fn is_not_given<T>(read: &Result<T, Error>) -> bool {
    read.as_ref()
        .is_err_and(|error| error.kind == ErrorKind::Storage)
}

/// The file has a request with its picture. A record that was deleted here has none, so another window
/// found the picture meanwhile.
pub(super) fn was_found(on_disk: &Result<Option<Record>, Error>) -> bool {
    matches!(on_disk, Ok(Some(record)) if record.job.is_some() && !record.removed)
}
