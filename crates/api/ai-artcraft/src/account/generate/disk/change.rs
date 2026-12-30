//! Writing and changing the records.
use super::files::{private, text_of};
use super::read::{is_not_given, was_found};
use super::{
    ALL_TRIES, Disk, Kept, LOCK_POLL, LockTime, Memory, Newer, NoLock, READ_TRIES, no_such_job,
    storage,
};
use crate::account::error::Error;
use crate::account::generate::record::{JobId, Privacy, Record};
use craft_atomic::RenameRetry;
use std::{fs, io, time::Duration};

impl Disk {
    /// Writes the first record of a job. When its file or the folder cannot be flushed, the record counts
    /// as not written and is taken away again. A file system that has no way to flush a folder is no
    /// failure, as in [`craft_atomic`]. A power failure there can still take a new record.
    pub fn create(&self, record: &Record) -> Result<(), Error> {
        let file = self.record_file(&record.id);
        let text = text_of(record).map_err(|error| storage("write", &error))?;
        let error = match private().write_new_custom(self.fs(), &file, text.as_bytes()) {
            Ok(()) => return Ok(()),
            Err(error) => error,
        };
        if error.kind() != io::ErrorKind::AlreadyExists {
            self.delete(&record.id);
        }
        Err(storage("write", &error))
    }

    /// Keeps a record whose file was lost or damaged, to write it again.
    pub fn keep(&self, record: Record) {
        self.memory().newer.insert(
            record.id.clone(),
            Some(Newer {
                from: record.clone(),
                record,
                from_disk: false,
            }),
        );
    }

    /// Reads the record again, changes it and writes it. A change that cannot be written stays in
    /// memory, and [`Self::write_newer`] writes it later. `change` can refuse, and then nothing changes.
    pub fn change(
        &self,
        id: &JobId,
        change: impl FnOnce(&mut Record) -> Result<(), Error>,
    ) -> Result<Kept, Error> {
        // While the system does not give the file, this waits a little without the locks, which hold up the
        // other calls and windows.
        let (mut all, mut tries, mut time) = (1, 1, LockTime::new());
        let (lock, mut memory, on_disk) = loop {
            let lock = self.lock_change(&mut time).ok();
            let memory = self.memory();
            let on_disk = self.read_file(id);
            let given = !is_not_given(&on_disk);
            // With no time left, another window can have the lock for just this moment, so the tries go on.
            let refused_at_once = lock.is_none() && time.is_spent();
            let waited_enough = lock.is_some() && tries >= READ_TRIES;
            if (given && !refused_at_once) || waited_enough || all >= ALL_TRIES {
                // A file that was not waited for long enough is not written over. The change then stays in
                // memory, as it does without the lock.
                break (lock.filter(|_| given || waited_enough), memory, on_disk);
            }
            // The window that has the lock may be changing the same file, so the reads start again.
            tries = if lock.is_some() { tries + 1 } else { 1 };
            all += 1;
            drop((lock, memory));
            std::thread::sleep(LOCK_POLL);
        };
        let earlier = memory.newer.get(id).and_then(Option::as_ref);
        let from = match &on_disk {
            Ok(Some(record)) => Some(record.clone()),
            // The paid picture may be known only here, so a later change does not count its record as erased.
            Ok(None) if earlier.is_some_and(|newer| newer.record.job.is_some()) => None,
            // What the file had is still known from the change before this one.
            Ok(None) | Err(_) => earlier
                .filter(|newer| newer.from_disk)
                .map(|newer| newer.from.clone()),
        };
        let from_disk = from.is_some();
        let from = from.or_else(|| earlier.map(|newer| newer.from.clone()));
        let before = self
            .newest(&mut memory, id, on_disk)?
            .ok_or_else(no_such_job)?;
        let mut record = before.record.clone();
        change(&mut record)?;
        if record == before.record && !before.unsaved {
            return Ok(before);
        }
        let unsaved = lock.is_none() || self.write(&record).is_err();
        if unsaved {
            memory.newer.insert(
                id.clone(),
                Some(Newer {
                    record: record.clone(),
                    from: from.unwrap_or(before.record),
                    from_disk,
                }),
            );
        } else {
            memory.newer.remove(id);
        }
        Ok(Kept { record, unsaved })
    }

    pub(super) fn write(&self, record: &Record) -> io::Result<()> {
        private().atomic_write_custom(
            self.fs(),
            RenameRetry::platform(),
            &self.record_file(&record.id),
            text_of(record)?.as_bytes(),
        )
    }

    /// Tries again to write what is only in memory.
    pub fn write_newer(&self) {
        // Another window may have brought a job further, so its file is waited for a little, without the
        // locks. One that is still not given is written all the same: the paid job may be known only here,
        // and that is worth more than what another window may have saved during the wait.

        // `None` until the lock was given once, and stands for all jobs.
        let mut unread: Option<Vec<JobId>> = None;
        let mut time = if self.is_only_deleted() {
            LockTime(Duration::ZERO)
        } else {
            LockTime::new()
        };
        let mut tries = 1;
        for all in 1..=ALL_TRIES {
            match self.write_newer_of(unread.as_deref(), tries >= READ_TRIES, &mut time) {
                Some(left) if left.is_empty() => return,
                Some(left) => (unread, tries) = (Some(left), tries + 1),
                None if self.is_only_deleted() => return,
                // The window that has the lock may be changing the same file, so the reads start again. This
                // try read nothing.
                None => tries = 1,
            }
            if all < ALL_TRIES {
                std::thread::sleep(LOCK_POLL);
            }
        }
        // What is left stays in memory for the next call: nothing is written without the lock.
    }

    /// Whether all that is in memory are deleted records whose files are gone. They are only looked at again
    /// in case another window writes one back, and no call has to wait for the lock for that.
    pub(super) fn is_only_deleted(&self) -> bool {
        self.memory().newer.iter().all(|(id, newer)| {
            newer.is_none() && matches!(fs::exists(self.record_file(id)), Ok(false))
        })
    }

    /// Writes what is only in memory, of all jobs or of `only` these. Returns the jobs whose file the
    /// system does not give now. They are left out, but not when this is the `last` try. `None` when
    /// the lock was refused and nothing was written.
    pub(super) fn write_newer_of(
        &self,
        only: Option<&[JobId]>,
        last: bool,
        time: &mut LockTime,
    ) -> Option<Vec<JobId>> {
        let mut unread = Vec::new();
        if self.memory().newer.is_empty() {
            return Some(unread);
        }
        let _lock = self.lock_change(time).ok()?;
        let mut memory = self.memory();
        let Memory { newer, percent, .. } = &mut *memory;
        newer.retain(|id, newer| {
            if only.is_some_and(|only| !only.contains(id)) {
                return true;
            }
            let on_disk = self.read_file(id);
            let given = !is_not_given(&on_disk);
            if !last && !given {
                unread.push(id.clone());
                return true;
            }
            let Some(newer) = newer else {
                if was_found(&on_disk) {
                    return false;
                }
                return !given || !self.delete_file(id);
            };
            if self.was_deleted(newer) || newer.was_erased(&on_disk) {
                return false;
            }
            let on_disk = on_disk.ok().flatten();
            if on_disk
                .as_ref()
                .is_some_and(|record| newer.has_other_job(record))
            {
                percent.remove(id);
                return false;
            }
            self.write(&newer.with(on_disk.as_ref())).is_err()
        });
        Some(unread)
    }

    /// Deletes the record. One that cannot be deleted now counts as deleted in this process, and
    /// [`Self::write_newer`] deletes it later. When the app ends before that, the file asks its question
    /// at the next start.
    pub fn delete(&self, id: &JobId) {
        // A file that stays asks a question in the other windows, so this waits for as long as it can.
        let (mut failed, mut time) = (0, LockTime::new());
        let lock = loop {
            match self.lock_change(&mut time) {
                Err(NoLock::Held) if !time.is_spent() => {}
                // Another program can keep the lock file from being opened for a moment.
                Err(NoLock::Failed(_)) if failed + 1 < READ_TRIES => {
                    failed += 1;
                    std::thread::sleep(LOCK_POLL);
                }
                result => break result,
            }
        };
        if matches!(lock, Err(NoLock::Held)) {
            // The window that has the lock may have read the file for a change, and would write it back.
            let mut memory = self.memory();
            memory.newer.insert(id.clone(), None);
            memory.percent.remove(id);
            return;
        }
        // The file goes also when no try could open the lock file. If that never works, the record would ask its
        // question at every start, and the answer could not be written.
        self.delete_now(id);
        if lock.is_err() {
            // Another window may still have the lock and write the file back. `write_newer` then deletes it again.
            self.memory().newer.insert(id.clone(), None);
        }
    }

    /// Like [`Self::delete`], for a caller that asked for the change lock.
    pub(super) fn delete_now(&self, id: &JobId) {
        let mut memory = self.memory();
        if self.delete_file(id) {
            memory.newer.remove(id);
        } else {
            memory.newer.insert(id.clone(), None);
        }
        memory.percent.remove(id);
    }

    /// Whether the file is gone.
    pub(super) fn delete_file(&self, id: &JobId) -> bool {
        let gone = match self.fs.remove(&self.record_file(id)) {
            Ok(()) => {
                // A record that comes back after a power failure asks a question and sends nothing.
                let _ = self.fs.sync_dir(&self.dir);
                true
            }
            Err(error) => error.kind() == io::ErrorKind::NotFound,
        };
        if gone {
            // The lock file means nothing without the record.
            let _ = fs::remove_file(self.lock_file(id));
        }
        gone
    }
}

impl Newer {
    pub(super) fn has_other_job(&self, on_disk: &Record) -> bool {
        matches!((&self.record.job, &on_disk.job), (Some(a), Some(b)) if a != b)
    }

    /// Another window erased the file this change came from, and the record can go.
    pub(super) fn was_erased(&self, on_disk: &Result<Option<Record>, Error>) -> bool {
        matches!(on_disk, Ok(None)) && self.from_disk && !self.record.has_to_stay()
    }

    /// This record together with what another window wrote into the file since then.
    pub(super) fn with(&self, on_disk: Option<&Record>) -> Record {
        let newer = &self.record;
        let Some(on_disk) = on_disk else {
            return newer.clone();
        };
        let mut record = if newer.job == on_disk.job && newer.stage == on_disk.stage {
            let mut record = on_disk.clone();
            macro_rules! keep_changed {
                ($($field:ident),+ $(,)?) => {
                    $(if newer.$field != self.from.$field {
                        record.$field.clone_from(&newer.$field);
                    })+
                };
            }
            keep_changed!(media, file, save_problem, private);
            // These two say together whether the job is asked for again. A failure without
            // `missing_since` came from ArtCraft and is final.
            let answer = |record: &Record| (record.failure, record.missing_since);
            let is_final =
                |record: &Record| record.failure.is_some() && record.missing_since.is_none();
            if answer(newer) != answer(&self.from) && (is_final(newer) || !is_final(on_disk)) {
                (record.failure, record.missing_since) = answer(newer);
            }
            record
        } else {
            // A file that is still at the stage this record came from is the older one, also when its
            // stage is a later one: a job that failed can go on. It can also fail again, for another reason.
            let place = |record: &Record| (record.stage, record.failure, record.missing_since);
            let moved = !self.from_disk || place(&self.from) != place(on_disk);
            if moved && on_disk.progress() > newer.progress() {
                on_disk.clone()
            } else {
                newer.clone()
            }
        };
        record.waiting = newer.waiting && on_disk.waiting;
        record.removed = newer.removed || on_disk.removed;
        if newer.private == Privacy::Private || on_disk.private == Privacy::Private {
            record.private = Privacy::Private;
        }
        record
    }
}
