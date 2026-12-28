//! Deleting records and what stopped writes left.
use super::read::{is_not_given, was_found};
use super::{
    CHANGE_LOCK, Disk, Held, LOCK_POLL, LockTime, NoLock, READ_TRIES, REMOVED_KEPT, cannot_flush,
    change_refused, job_of, staged_for, storage,
};
use crate::account::error::Error;
use crate::account::generate::record::{JobId, Record};
use std::{collections::BTreeSet, fs, io, path::Path, time::SystemTime};

impl Disk {
    /// Deletes every record that does not have to stay and that nobody works on, and what stopped writes
    /// left. Returns how many jobs still have a record. It waits a little for a file that the system does
    /// not give now.
    pub fn erase(&self) -> Result<usize, Error> {
        // A lock would create the folder.
        if self.names()?.is_empty() && self.memory().newer.is_empty() {
            return Ok(0);
        }
        let lock = self
            .lock_change(&mut LockTime::new())
            .map_err(change_refused)?;
        let mut erased = self.erase_now(&lock);
        drop(lock);
        for _ in 1..READ_TRIES {
            if erased.is_ok() {
                break;
            }
            std::thread::sleep(LOCK_POLL);
            // The wait for another window can be long, so it comes only once, above.
            if let Ok(lock) = self.try_lock(&self.dir.join(CHANGE_LOCK)) {
                erased = self.erase_now(&lock);
            }
        }
        erased
    }

    /// Like [`Self::erase`], once, for a caller that holds the change lock.
    pub(super) fn erase_now(&self, change: &Held) -> Result<usize, Error> {
        let (mut left, mut failed) = self.delete_staging(change)?;
        let mut memory = self.memory();
        for id in self.ids(&memory)? {
            let on_disk = self.read_file(&id);
            if is_not_given(&on_disk) {
                // Another window may have brought the job further.
                failed = on_disk.err();
                continue;
            }
            if was_found(&on_disk) && matches!(memory.newer.get(&id), Some(None)) {
                // From here on it is a record like the others.
                memory.newer.remove(&id);
            }
            let has_to_stay = match self.newest(&mut memory, &id, on_disk) {
                Ok(kept) => kept.is_some_and(|kept| kept.record.has_to_stay()),
                // It was read and cannot be used, so nobody knows whether its picture is done.
                Err(_) => true,
            };
            if has_to_stay {
                left.insert(id);
                continue;
            }
            // Another call may be asking for the picture of this job, or saving it, and needs the record then.
            // `lock_job` would wait for `memory`, which is held here.
            let _job = match self.try_lock(&self.lock_file(&id)) {
                Ok(lock) => lock,
                Err(NoLock::Held) => {
                    left.insert(id);
                    continue;
                }
                Err(NoLock::Failed(error)) => {
                    failed = Some(error);
                    continue;
                }
            };
            if let Err(error) = self.remove_if_there(&self.record_file(&id)) {
                // The record stays as it is, since its job can go on until the next call.
                failed = Some(storage("delete", &error));
                continue;
            }
            memory.newer.remove(&id);
            memory.percent.remove(&id);
            // The lock file means nothing without the record.
            let _ = fs::remove_file(self.lock_file(&id));
        }
        drop(memory);
        // Also when this try deleted nothing, since an earlier one may have failed only here.
        if let Err(error) = self.fs.sync_dir(&self.dir)
            && !cannot_flush(&error)
        {
            failed = Some(storage("delete", &error));
        }
        failed.map_or(Ok(left.len()), Err)
    }

    /// Deletes what stopped writes left. When another window changes a file now, a later start does it.
    pub fn delete_stopped_writes(&self) {
        // Nothing is locked for an ordinary folder.
        let is_needed = self
            .names()
            .is_ok_and(|names| names.iter().any(|name| staged_for(name).is_some()));
        if is_needed && let Ok(lock) = self.try_lock(&self.dir.join(CHANGE_LOCK)) {
            let _ = self.delete_staging(&lock);
        }
    }

    /// Deletes the staging files that belong to no write. Returns the jobs that somebody works on, whose
    /// first record may be the one being written, and why a file could not be deleted.
    ///
    /// Each write holds the change lock, which the caller has. Only [`Self::create`] does not, and the lock
    /// of its job is held then.
    pub(super) fn delete_staging(
        &self,
        _change: &Held,
    ) -> Result<(BTreeSet<JobId>, Option<Error>), Error> {
        let (mut written, mut failed) = (BTreeSet::new(), None);
        for name in self.names()? {
            let Some(target) = staged_for(&name) else {
                continue;
            };
            if let Some(id) = job_of(target) {
                match self.has_worker(&id) {
                    Ok(false) => {}
                    Ok(true) => {
                        written.insert(id);
                        continue;
                    }
                    // Without this file its write would fail, and the picture could not start.
                    Err(error) => {
                        failed = Some(storage("lock", &error));
                        continue;
                    }
                }
            }
            if let Err(error) = self.remove_if_there(&self.dir.join(&name)) {
                failed = Some(storage("delete", &error));
            }
        }
        Ok((written, failed))
    }

    pub(super) fn remove_if_there(&self, file: &Path) -> io::Result<()> {
        self.fs.remove(file).or_else(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                Ok(())
            } else {
                Err(error)
            }
        })
    }

    /// Deletes the records of rows that were removed long ago and have no work left. The pictures stay.
    pub fn delete_old(&self) {
        let is_old = |record: &Record| {
            let changed =
                fs::metadata(self.record_file(&record.id)).and_then(|file| file.modified());
            record.removed
                && !record.has_work()
                && changed.is_ok_and(|changed| {
                    SystemTime::now()
                        .duration_since(changed)
                        .is_ok_and(|age| age > REMOVED_KEPT)
                })
        };
        let Ok(listed) = self.records() else {
            return;
        };
        let mut time = LockTime::new();
        for old in listed
            .kept
            .iter()
            .filter(|kept| !kept.unsaved && is_old(&kept.record))
        {
            // Another window may be working on it.
            let Ok(_job) = self.lock_job(&old.record.id) else {
                continue;
            };
            // This can wait for the next start, so nothing is deleted without the lock.
            let Ok(_change) = self.lock_change(&mut time) else {
                return;
            };
            if self
                .record(&old.record.id)
                .is_ok_and(|kept| kept.is_some_and(|kept| !kept.unsaved && is_old(&kept.record)))
            {
                self.delete_now(&old.record.id);
            }
        }
    }
}
