//! The pictures one account asked for in one app, and what the person agreed to.
use super::{
    agreement::Agreement,
    disk::{Disk, FileSystem, Kept},
    record::{Job, JobId, Record, Stage, hex},
};
use crate::account::{
    error::{Error, ErrorKind},
    person::Account,
};
use craft_ai_core::{AppId, ConsentTerm, Disclosure};
use craft_ai_native::ConsentFile;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

/// The day of the last notice about low credits.
pub(super) const ACCOUNT_FILE: &str = "account.json";
const ACCOUNT_VERSION: u64 = 1;
/// How many digits of an account's key stand in the name of its pictures folder.
const SHORT_KEY: usize = 8;
const LONGEST_NAME: usize = 40;

/// Where one app keeps pictures, their records and the person's agreement.
#[derive(Clone, Debug)]
pub struct Folders {
    /// The app that the agreement is for.
    pub app: AppId,
    /// Gets one folder for each account with its records, for this person alone.
    pub records: PathBuf,
    /// Gets one folder for each account with its pictures, such as `Pictures/ArtCraft`.
    pub pictures: PathBuf,
    /// The app's consent file, the same one that its other AI features use.
    pub consent: ConsentFile,
}

impl Folders {
    /// The records in `<base>/generated/<app>`, `pictures`, and the usual consent file of `app`. An
    /// app that kept such records before gives the same `base`, so that no picture is lost.
    ///
    /// `None` when the identifier of the app has more than letters, digits and `-`, or when this
    /// computer has no folder for the consent file.
    pub fn new(base: &Path, app: AppId, pictures: PathBuf) -> Option<Self> {
        let name = app.as_str();
        let valid = name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let consent = ConsentFile::at_default_location(&app).filter(|_| valid)?;
        let records = base.join("generated").join(name);
        Some(Self {
            app,
            records,
            pictures,
            consent,
        })
    }
}

/// Who asked. An app gives [`Self::Automation`] for a script, a recorded action, a plug-in, a control
/// request, an assistant and injected input. A press through a screen reader is the person's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Actor {
    /// Direct input from the person, including a screen reader press.
    Person,
    /// Input that cannot authorize spending or answer an open question.
    Automation,
}

/// The visible rows and the count of records that could not be read.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct JobList {
    /// Newest first.
    pub jobs: Vec<Job>,
    /// How many records could not be read. They are left as they are.
    pub unreadable: usize,
}

/// The pictures one account asked for in one app, as they are on disk. Nothing here uses the network.
/// Clones share one state.
#[derive(Clone)]
pub struct Records {
    pub(super) disk: Arc<Disk>,
    agreement: Arc<Agreement>,
    /// The account's own pictures folder.
    pub(super) pictures: PathBuf,
}

impl fmt::Debug for Records {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Records").finish_non_exhaustive()
    }
}

impl Records {
    /// Opens the records of `account`, and deletes those of removed rows that did not change for 30 days.
    /// A record that [`Self::unfinished`] lists stays until its work is done, or until [`Self::erase`]
    /// deletes it. This call also deletes the parts of files that a crash left in the middle of a write,
    /// which can hold a description. When another window changes a record at this moment, or a file cannot be
    /// deleted, those parts stay until the next call.
    ///
    /// # Errors
    /// [`ErrorKind::Storage`] when the folder cannot be read. A folder that is not there yet is empty.
    pub fn open(folders: &Folders, account: &Account) -> Result<Self, Error> {
        Self::open_on(folders, account, None)
    }

    /// Like [`Self::open`], with another file system for a test.
    pub(super) fn open_on(
        folders: &Folders,
        account: &Account,
        fs: Option<FileSystem>,
    ) -> Result<Self, Error> {
        let key = hex(&Sha256::digest(account.id.as_bytes()));
        let key = key.get(..32).unwrap_or(&key);
        let agreement = Agreement::new(folders.consent.clone(), folders.app.clone(), key)?;
        let disk = Disk::open(&folders.records.join(key), &account.id, fs);
        disk.records()?;
        disk.delete_old();
        disk.delete_stopped_writes();
        let pictures = folders
            .pictures
            .join(pictures_folder(&account.username, key));
        Ok(Self {
            disk,
            agreement: Arc::new(agreement),
            pictures,
        })
    }

    /// The rows to show, newest first. Left out are the rows the person removed and the questions the
    /// person closed with [`Self::allow_new_try`].
    ///
    /// # Errors
    /// [`ErrorKind::Storage`] when the folder cannot be read.
    pub fn jobs(&self) -> Result<JobList, Error> {
        let listed = self.disk.records()?;
        let shown = |kept: &&Kept| !kept.record.removed && kept.record.stage != Stage::NewTry;
        let jobs = listed
            .kept
            .iter()
            .filter(shown)
            .map(|kept| self.disk.job(kept))
            .collect();
        Ok(JobList {
            jobs,
            unreadable: listed.unreadable,
        })
    }

    /// One picture, also when its row was removed. `None` when there is none, or when its question was
    /// closed.
    ///
    /// # Errors
    /// [`ErrorKind::Damaged`] for a record that cannot be used, and [`ErrorKind::Storage`].
    pub fn job(&self, id: &JobId) -> Result<Option<Job>, Error> {
        let kept = self
            .disk
            .record(id)?
            .filter(|kept| kept.record.stage != Stage::NewTry);
        Ok(kept.map(|kept| self.disk.job(&kept)))
    }

    /// The jobs with work left, newest first: those being made, not saved or not private, also when the
    /// row was removed, and those ArtCraft did not find. It needs no session, so an app can ask when it
    /// starts whether to open one. [`super::Generator::follow`] each job.
    ///
    /// A job that is [`super::JobState::Unsure`] is not listed, since it waits for the person.
    /// [`Self::jobs`] has it.
    ///
    /// While the system does not give the file of a record, it reads again for about half a second. A
    /// record that none of these tries could read is left out, and a later call can list it.
    ///
    /// # Errors
    /// [`ErrorKind::Storage`] when the folder cannot be read.
    pub fn unfinished(&self) -> Result<Vec<JobId>, Error> {
        let listed = self.disk.every_record()?;
        let left = listed
            .kept
            .into_iter()
            .filter(|kept| kept.record.has_work());
        Ok(left.map(|kept| kept.record.id).collect())
    }

    /// Takes the row off the list. The picture's file stays.
    ///
    /// # Errors
    /// [`ErrorKind::InvalidRequest`] while the picture is being made, while it is not known whether it
    /// was started, and while a finished one is not private yet. With [`super::Privacy::Failed`] the row
    /// can go, since the person has read that.
    /// After [`ErrorKind::Storage`], check [`Self::jobs`] to see if the row is still visible.
    pub fn remove(&self, id: &JobId) -> Result<(), Error> {
        let changed = self.disk.change(id, |record| {
            if record.has_to_stay() {
                let message = "this picture is not done yet, so its row stays";
                return Err(Error::new(ErrorKind::InvalidRequest, message));
            }
            record.removed = true;
            Ok(())
        });
        changed.and_then(check_saved)
    }

    /// Deletes the account's records with their descriptions, also those of removed rows and of questions
    /// that were closed, and the parts of files that a crash left in the middle of a write. The pictures and
    /// the saved agreement stay. No other window changes a record while files are deleted. One that still has
    /// an unsaved change of a deleted record writes it back only when the picture is not done by that change.
    /// A picture that is started during this call gets its record all the same, and that one stays.
    ///
    /// Without its record a picture that could not be saved cannot be downloaded again, one with
    /// [`super::Privacy::Failed`] cannot be marked private again, and one that ArtCraft did not find is not
    /// looked for again. [`Self::unfinished`] lists such jobs, so an app can tell the person before this
    /// call. A press that was stopped here is not listed, also when another window found its picture.
    ///
    /// Returns how many pictures were left out: those for which [`Self::remove`] is refused, those that a
    /// [`super::Generator`] of any window starts or works on at this moment, and records that cannot be
    /// used, as [`JobList::unreadable`] counts them. With 0 no file here holds a description from before
    /// the call. Another window can still write one back with an unsaved change, as above.
    ///
    /// # Errors
    /// [`ErrorKind::Storage`] when another window holds the records up, and then nothing is deleted. Also
    /// when a file cannot be read or deleted. The others are then deleted all the same, and another call
    /// tries the rest again.
    pub fn erase(&self) -> Result<usize, Error> {
        self.disk.erase()
    }

    /// The person no longer waits for this picture, so another one can start. It is still made, saved
    /// and marked private.
    ///
    /// # Errors
    /// [`ErrorKind::Gone`] when there is no such picture, and [`ErrorKind::Damaged`].
    /// After [`ErrorKind::Storage`], read the row again to see if waiting stopped.
    pub fn stop_waiting(&self, id: &JobId) -> Result<(), Error> {
        let changed = self.disk.change(id, |record| {
            record.waiting = false;
            Ok(())
        });
        changed.and_then(check_saved)
    }

    /// Closes the question of whether this picture was started so another picture can start.
    ///
    /// ArtCraft may have made the picture all the same. This module does not look for it again and does
    /// not mark it private, so other people may be able to see it. Tell the person that before the press.
    ///
    /// # Errors
    /// [`ErrorKind::InvalidRequest`] for [`Actor::Automation`], when there is no such question, and
    /// while the request is on its way.
    /// After [`ErrorKind::Storage`], read the row again to see if the question closed.
    pub fn allow_new_try(&self, id: &JobId, actor: Actor) -> Result<(), Error> {
        only_a_person(actor)?;
        self.answer(id, |record| {
            record.stage = Stage::NewTry;
            Ok(())
        })
        .and_then(check_saved)
    }

    /// Changes a record whose question is open.
    pub(super) fn answer(
        &self,
        id: &JobId,
        change: impl FnOnce(&mut Record) -> Result<(), Error>,
    ) -> Result<Kept, Error> {
        let _lock = self.disk.lock_job_soon(id)?;
        self.disk.change(id, |record| {
            if record.stage != Stage::Sending {
                let message = "there is no open question about this picture";
                return Err(Error::new(ErrorKind::InvalidRequest, message));
            }
            change(record)
        })
    }

    /// What one request with this description would send, for the shared consent prompt. It has the
    /// length of the description and not its text.
    pub fn disclosure(&self, description: &str) -> Disclosure {
        self.agreement.disclosure(description)
    }

    /// Whether the person agreed before, and that agreement is in force at `now`.
    pub fn is_allowed(&self, now: SystemTime) -> bool {
        !self.disk.is_forbidden() && self.agreement.is_given(now)
    }

    /// Saves the person's agreement from `now` on, in place of an earlier one.
    ///
    /// # Errors
    /// [`ErrorKind::InvalidRequest`] for [`Actor::Automation`] and for [`ConsentTerm::ThisTime`], which
    /// goes to [`super::Quote::approve`]. Neither changes the agreement. [`ErrorKind::Storage`] when it
    /// cannot be written. Then no saved agreement is in force until the app ends or saves another one.
    pub fn allow(&self, term: ConsentTerm, now: SystemTime, actor: Actor) -> Result<(), Error> {
        only_a_person(actor)?;
        if !term.remembers() {
            let message = "an agreement for one time is not saved";
            return Err(Error::new(ErrorKind::InvalidRequest, message));
        }
        self.disk
            .change_agreement(false, || self.agreement.save(term, now))
    }

    /// Takes the saved agreement back. An [`super::Approval`] with [`ConsentTerm::ThisTime`] does not
    /// rest on it, and is still good for its one press.
    ///
    /// # Errors
    /// [`ErrorKind::Storage`] when the file cannot be written. No saved agreement is in force all the
    /// same, until the app ends or saves another one.
    pub fn forbid(&self) -> Result<(), Error> {
        self.disk
            .change_agreement(true, || self.agreement.take_back())
    }

    /// The day this account last saw the notice about low credits, as the app wrote it.
    pub fn low_told(&self) -> Option<String> {
        let saved = read_saved(self.disk.small_file(ACCOUNT_FILE).ok()?).ok()?;
        saved.get("low_told")?.as_str().map(str::to_owned)
    }

    /// Keeps the day of the notice about low credits, such as `2026-12-24`.
    ///
    /// # Errors
    /// [`ErrorKind::Storage`] when it cannot be written.
    pub fn set_low_told(&self, day: &str) -> Result<(), Error> {
        self.disk.change_file(ACCOUNT_FILE, |bytes| {
            read_saved(bytes)?;
            let new = json!({ "version": ACCOUNT_VERSION, "low_told": day });
            Ok(format!("{new:#}\n"))
        })
    }
}

fn check_saved(kept: Kept) -> Result<(), Error> {
    if kept.unsaved {
        let message = "The change holds in this app until it ends and is not saved yet.";
        return Err(Error::new(ErrorKind::Storage, message));
    }
    Ok(())
}

/// A damaged file counts as an empty one. One that a later version wrote is left alone.
fn read_saved(bytes: Option<Vec<u8>>) -> Result<Value, Error> {
    let parsed = bytes.and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let saved: Value = parsed.unwrap_or_default();
    match saved.get("version").and_then(Value::as_u64) {
        Some(version) if version > ACCOUNT_VERSION => {
            let message = "a later version of this app wrote the file of this account";
            Err(Error::new(ErrorKind::Storage, message))
        }
        _ => Ok(saved),
    }
}

pub(super) fn only_a_person(actor: Actor) -> Result<(), Error> {
    match actor {
        Actor::Person => Ok(()),
        Actor::Automation => {
            let message = "only the person using the app can decide this";
            Err(Error::new(ErrorKind::InvalidRequest, message))
        }
    }
}

/// Whole Unix seconds.
pub(super) fn unix(time: SystemTime) -> i64 {
    let seconds = |time: std::time::Duration| i64::try_from(time.as_secs()).unwrap_or(i64::MAX);
    match time.duration_since(UNIX_EPOCH) {
        Ok(since) => seconds(since),
        Err(before) => -seconds(before.duration()),
    }
}

/// A name that works on every disk and tells two accounts apart.
fn pictures_folder(username: &str, key: &str) -> PathBuf {
    let plain = |c: &char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    let name: String = username.chars().filter(plain).take(LONGEST_NAME).collect();
    let short = key.get(..SHORT_KEY).unwrap_or(key);
    let name = if name.is_empty() {
        short.to_owned()
    } else {
        format!("{name}-{short}")
    };
    PathBuf::from(name)
}
