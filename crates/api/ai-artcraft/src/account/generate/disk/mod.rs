//! The files of one account: a record for each job, the locks, and the stages that could not be
//! written yet.
use super::record::{JobId, Record};
use super::records::ACCOUNT_FILE;
use crate::account::error::{Error, ErrorKind};
use craft_atomic::{AtomicFs, RealFs};
use files::{create_private_folder, settled};
use std::{
    collections::{BTreeMap, HashMap},
    fs::{File, TryLockError},
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

mod change;
mod erase;
mod files;
mod read;
mod state;

#[cfg(test)]
pub(super) use read::read_again;

/// Held by the one window that sends a request for the account.
const SEND_LOCK: &str = "send.lock";
/// Held for the moment in which a file is read, changed and written.
const CHANGE_LOCK: &str = "change.lock";
/// How long to wait for another window to release a lock.
const LOCK_WAIT: Duration = Duration::from_secs(2);
/// How long one call waits for locks in all, however often it asks for one.
pub(super) const LOCK_WAITS: Duration = LOCK_WAIT.saturating_mul(2);
const LOCK_POLL: Duration = Duration::from_millis(10);
/// How often the records are read until the system gives every one of them, with [`LOCK_POLL`] between.
const READ_TRIES: u32 = 50;
/// How many tries one call makes in all, when the lock is refused between them and the reads start again.
const ALL_TRIES: u32 = 2 * READ_TRIES;
/// A larger file is not read, and a larger record is not written.
const MAX_RECORD: u64 = 256 * 1024;
/// How long the record of a removed row is kept after its last change. One with work left stays longer.
const REMOVED_KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

pub(super) type FileSystem = Arc<dyn AtomicFs + Send + Sync>;

/// Every handle of this process to the same folder shares one of these.
pub(super) struct Disk {
    dir: PathBuf,
    /// The account's identifier.
    account: String,
    fs: FileSystem,
    memory: Mutex<Memory>,
    /// Held while the agreement changes.
    agreement: Mutex<()>,
    /// How many of the next reads of a record fail, as while another program has the file.
    #[cfg(test)]
    pub reads_refused: Mutex<u32>,
    /// How long another window has the change lock at each of the next requests for it, the next one first.
    /// No time passes for it. It is free for the requests after the last entry.
    #[cfg(test)]
    pub change_held: Mutex<Vec<Duration>>,
    /// The sum of what the requests waited for [`Self::change_held`].
    #[cfg(test)]
    pub change_waited: Mutex<Duration>,
    /// How many of the next requests for the change lock fail, as while another program has the lock file.
    #[cfg(test)]
    pub change_failed: Mutex<u32>,
    #[cfg(test)]
    pub before_change_lock: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// How often a call found a lock held and waited for it.
    #[cfg(test)]
    pub waits: std::sync::atomic::AtomicU32,
}

#[derive(Default)]
struct Memory {
    /// Records that are newer than their file, since the write failed. `None` is a record that could not
    /// be deleted, or that was deleted without the lock, so another window can write it back.
    newer: BTreeMap<JobId, Option<Newer>>,
    percent: HashMap<JobId, u8>,
    /// The last change of the agreement failed. The file may still have an old one.
    forbidden: bool,
    /// How many calls are taking the agreement back.
    taking_back: usize,
}

/// A record that could not be written.
struct Newer {
    record: Record,
    /// The record before the pending changes.
    from: Record,
    /// Whether `from` is what the file had.
    from_disk: bool,
}

/// A record and whether it is newer than its file.
#[derive(Clone)]
pub(super) struct Kept {
    pub record: Record,
    pub unsaved: bool,
}

pub(super) struct Listed {
    pub kept: Vec<Kept>,
    pub unreadable: usize,
    /// Why the system did not give one of the unreadable files. What that record says is not known, and
    /// a later try can work. `None` when each of them was read and cannot be used.
    pub not_read: Option<Error>,
    /// The jobs whose file the system did not give.
    pub unread: Vec<JobId>,
}

/// Holds a lock until it is dropped.
pub(super) struct Held(pub(super) File);

impl Drop for Held {
    /// Closing the file is not enough: a program that another thread starts has a copy of the open file for
    /// a moment, and the lock would stay until that copy is closed too.
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Somebody else has the lock, or there can be no lock.
pub(super) enum NoLock {
    Held,
    Failed(Error),
}

/// The time that one call can still wait for locks. With none left, a lock that is not free is refused at once.
pub(super) struct LockTime(pub Duration);

impl LockTime {
    pub fn new() -> Self {
        Self(LOCK_WAITS)
    }

    /// The longest wait for the next lock.
    fn next(&self) -> Duration {
        self.0.min(LOCK_WAIT)
    }

    fn spend(&mut self, waited: Duration) {
        self.0 = self.0.saturating_sub(waited);
    }

    fn is_spent(&self) -> bool {
        self.0.is_zero()
    }
}

fn storage(what: &str, error: &io::Error) -> Error {
    Error::new(
        ErrorKind::Storage,
        format!("couldn't {what} the records of pictures ({error})"),
    )
}

fn no_such_job() -> Error {
    Error::new(ErrorKind::Gone, "there is no record of this picture")
}

fn change_refused(refused: NoLock) -> Error {
    match refused {
        NoLock::Held => Error::new(
            ErrorKind::Storage,
            "another window is changing the records of pictures",
        ),
        NoLock::Failed(error) => error,
    }
}

/// The job whose record has this file name.
fn job_of(name: &str) -> Option<JobId> {
    JobId::parse(name.strip_suffix(".json")?)
}

/// The name of the file that a staging file with this name was written for, as [`craft_atomic::temp_name`]
/// gives it. `None` for every other file, and for one that does not become a file of this module.
fn staged_for(name: &str) -> Option<&str> {
    let (target, writer) = name
        .strip_prefix('.')?
        .strip_suffix(".craft_tmp")?
        .rsplit_once('.')?;
    let (process, count) = writer.split_once('-')?;
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let is_ours = target == ACCOUNT_FILE || job_of(target).is_some();
    (is_ours && is_number(process) && is_number(count)).then_some(target)
}

/// The file system has no way to flush a folder. That is no failure, as in [`craft_atomic`].
fn cannot_flush(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput
    )
}

impl Disk {
    /// The files in `dir`. Handles to one folder share what is not on disk yet, also when all of
    /// them were dropped in between.
    pub fn open(dir: &Path, account: &str, fs: Option<FileSystem>) -> Arc<Self> {
        static OPEN: Mutex<BTreeMap<PathBuf, Arc<Disk>>> = Mutex::new(BTreeMap::new());
        let dir = settled(dir);
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        let new = || Self {
            dir: dir.clone(),
            account: account.to_owned(),
            fs: fs.unwrap_or_else(|| Arc::new(RealFs)),
            memory: Mutex::default(),
            agreement: Mutex::default(),
            #[cfg(test)]
            reads_refused: Mutex::default(),
            #[cfg(test)]
            change_held: Mutex::default(),
            #[cfg(test)]
            change_waited: Mutex::default(),
            #[cfg(test)]
            change_failed: Mutex::default(),
            #[cfg(test)]
            before_change_lock: Mutex::default(),
            #[cfg(test)]
            waits: std::sync::atomic::AtomicU32::default(),
        };
        Arc::clone(open.entry(dir.clone()).or_insert_with(|| Arc::new(new())))
    }

    pub fn account(&self) -> &str {
        &self.account
    }

    pub fn fs(&self) -> &dyn AtomicFs {
        &*self.fs
    }

    fn memory(&self) -> MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn record_file(&self, id: &JobId) -> PathBuf {
        self.dir.join(format!("{}.json", id.as_str()))
    }

    fn lock_file(&self, id: &JobId) -> PathBuf {
        self.dir.join(format!("{}.lock", id.as_str()))
    }

    fn open_lock(&self, file: &Path) -> io::Result<File> {
        create_private_folder(self.fs(), &self.dir)?;
        craft_atomic::open_lock_file(file)
    }

    fn try_lock(&self, file: &Path) -> Result<Held, NoLock> {
        let failed = |error: io::Error| NoLock::Failed(storage("lock", &error));
        let file = self.open_lock(file).map_err(failed)?;
        match file.try_lock() {
            Ok(()) => Ok(Held(file)),
            Err(TryLockError::WouldBlock) => Err(NoLock::Held),
            Err(TryLockError::Error(error)) => Err(failed(error)),
        }
    }

    /// The right to send a request for this account.
    pub fn lock_sending(&self) -> Result<Held, NoLock> {
        self.try_lock(&self.dir.join(SEND_LOCK))
    }

    /// The right to work on one job.
    pub fn lock_job(&self, id: &JobId) -> Result<Held, NoLock> {
        self.forget_deleted(id);
        self.try_lock(&self.lock_file(id))
    }

    /// Whether somebody works on the job now.
    pub(super) fn is_worked_on(&self, id: &JobId) -> bool {
        self.has_worker(id).unwrap_or(false)
    }

    /// Like [`Self::is_worked_on`], with an error when the system does not say it.
    fn has_worker(&self, id: &JobId) -> io::Result<bool> {
        // The file is not created here, since reading a list changes nothing.
        let file = match craft_atomic::open_existing_lock_file(
            File::options().read(true),
            &self.lock_file(id),
        ) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        };
        match file.try_lock_shared() {
            Ok(()) => {
                drop(Held(file));
                Ok(false)
            }
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    /// Like [`Self::lock_job`], for something the person asked for. It waits a moment, since another
    /// window can hold the lock only to look at the job.
    pub fn lock_job_soon(&self, id: &JobId) -> Result<Held, Error> {
        self.forget_deleted(id);
        if !matches!(self.memory().newer.get(id), Some(Some(_))) && self.has_no_files(id) {
            return Err(no_such_job());
        }
        self.lock_soon(&self.lock_file(id), &mut LockTime::new())
            .map_err(|refused| match refused {
                NoLock::Held => Error::new(
                    ErrorKind::InvalidRequest,
                    "another window is working on this picture",
                ),
                NoLock::Failed(error) => error,
            })
    }

    /// Waits a moment for another window's change. A call that asks more than once passes the same `time`.
    pub fn lock_change(&self, time: &mut LockTime) -> Result<Held, NoLock> {
        #[cfg(test)]
        {
            let before = self.before_change_lock.lock().unwrap().take();
            if let Some(before) = before {
                before();
            }
            let mut left = self.change_failed.lock().unwrap();
            if *left > 0 {
                *left -= 1;
                return Err(NoLock::Failed(Error::new(ErrorKind::Storage, "in use")));
            }
            let mut held = self.change_held.lock().unwrap();
            if !held.is_empty() {
                let (held, longest) = (held.remove(0), time.next());
                time.spend(held.min(longest));
                *self.change_waited.lock().unwrap() += held.min(longest);
                if held > longest {
                    return Err(NoLock::Held);
                }
            }
        }
        self.lock_soon(&self.dir.join(CHANGE_LOCK), time)
    }

    fn lock_soon(&self, file: &Path, time: &mut LockTime) -> Result<Held, NoLock> {
        let (start, longest) = (Instant::now(), time.next());
        let result = loop {
            match self.try_lock(file) {
                Err(NoLock::Held) if start.elapsed() < longest => {
                    #[cfg(test)]
                    self.waits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    std::thread::sleep(LOCK_POLL);
                }
                result => break result,
            }
        };
        time.spend(start.elapsed());
        result
    }
}
