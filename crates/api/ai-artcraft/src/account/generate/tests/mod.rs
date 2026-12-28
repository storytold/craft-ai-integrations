//! What happens when a file cannot be written. The file system can be replaced inside this crate only.
use super::disk::{FileSystem, Kept, LOCK_WAITS, Listed, LockTime, NoLock, read_again};
use super::record::{Record, Stage};
use super::*;
use crate::account::{Account, AccountConfig, ArtCraftAccount, Clock, SessionHeader};
use craft_ai_core::{AppId, ConsentTerm, SecretString};
use craft_ai_native::ConsentFile;
use craft_atomic::{AtomicFs, NewFilePermissions, RealFs};
use server::{Recorded, Reply, Server};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

mod agreement;
mod erase;
mod press;
mod reads;
mod rest;
#[allow(dead_code)]
#[path = "../../../../tests/account/server.rs"]
mod server;
mod windows;

/// The consent file, in the folder of a test.
const CONSENT: &str = "consent/app";
const GENERATE: &str = "/v1/omni_gen/generate/image";
/// Another window has the change lock for most of one wait. Two of these leave half a wait, of which
/// the real locks take a part on a slow computer.
const FOR_MOST: Duration = Duration::from_millis(1500);
/// Another window has the change lock for longer than any wait.
const FOR_LONG: Duration = Duration::MAX;

/// A disk that can be full, or lose the changes of a folder.
#[derive(Default)]
struct Trouble {
    full: AtomicBool,
    forgets: AtomicBool,
    /// There is no way to flush a folder.
    unable: AtomicBool,
    /// The folders that were flushed.
    flushed: Mutex<Vec<PathBuf>>,
    /// For each record that was deleted, whether another window could have changed it at that moment.
    deleted_alone: Mutex<Vec<bool>>,
    /// Runs once, while the next file is written.
    during: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// Runs once, while the staging file of the next write is there.
    staged: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// No file can be deleted.
    keeps: AtomicBool,
}

struct Disk(Arc<Trouble>);

impl AtomicFs for Disk {
    fn create_new(&self, path: &Path, permissions: NewFilePermissions) -> io::Result<File> {
        let during = self.0.during.lock().unwrap().take();
        if let Some(during) = during {
            during();
        }
        if self.0.full.load(Ordering::SeqCst) {
            Err(io::ErrorKind::StorageFull.into())
        } else {
            RealFs.create_new(path, permissions)
        }
    }

    fn sync(&self, file: &File) -> io::Result<()> {
        let staged = self.0.staged.lock().unwrap().take();
        if let Some(staged) = staged {
            staged();
        }
        RealFs.sync(file)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        RealFs.rename(from, to)
    }

    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
        RealFs.hard_link(from, to)
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        if self.0.keeps.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        if path.extension().is_some_and(|ending| ending == "json") {
            let lock = File::create(path.with_file_name("change.lock"))?;
            self.0
                .deleted_alone
                .lock()
                .unwrap()
                .push(lock.try_lock().is_err());
        }
        RealFs.remove(path)
    }

    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        if self.0.forgets.load(Ordering::SeqCst) {
            return Err(io::Error::other("no flush"));
        }
        if self.0.unable.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        self.0.flushed.lock().unwrap().push(dir.to_owned());
        RealFs.sync_dir(dir)
    }

    fn set_permissions(&self, file: &File, permissions: fs::Permissions) -> io::Result<()> {
        RealFs.set_permissions(file, permissions)
    }

    #[cfg(unix)]
    fn set_group(&self, file: &File, gid: u32) -> io::Result<()> {
        RealFs.set_group(file, gid)
    }
}

/// What a clock runs once, after its time was asked for so many times.
type Later = (usize, Box<dyn FnOnce() + Send>);

/// Waits for nothing, and moves only when a test moves it.
#[derive(Default)]
struct Still {
    now: Mutex<Duration>,
    later: Mutex<Option<Later>>,
    date_offset: Mutex<Duration>,
}

impl Clock for Still {
    fn now(&self) -> Duration {
        let mut later = self.later.lock().unwrap();
        if let Some((left, _)) = later.as_mut().filter(|(left, _)| *left > 0) {
            *left -= 1;
        } else if let Some((_, during)) = later.take() {
            drop(later);
            during();
        }
        *self.now.lock().unwrap()
    }

    fn pause(&self, _: Duration, _: Option<&CancelToken>) {}

    fn date(&self) -> std::time::SystemTime {
        std::time::SystemTime::now() + *self.date_offset.lock().unwrap()
    }
}

struct Desk {
    server: Server,
    clock: Arc<Still>,
    trouble: Arc<Trouble>,
    folder: tempfile::TempDir,
    generator: Generator,
    records: Records,
}

fn folders(at: &Path) -> Folders {
    Folders {
        app: AppId::new("draw").unwrap(),
        records: at.join("records"),
        pictures: at.join("pictures"),
        consent: ConsentFile::new(at.join(CONSENT)),
    }
}

struct Signed;

impl AccountSession for Signed {
    fn header(&self) -> Result<SessionHeader, Error> {
        SessionHeader::website(&SecretString::new("session"))
    }
}

fn mira() -> Account {
    Account::new("user_1", "mira")
}

fn answer(request: &Recorded) -> Reply {
    let body = match request.path.as_str() {
        "/v1/session" => r#"{"success":true,"logged_in":true,"user":{"user_token":"user_1","username":"mira"}}"#.to_owned(),
        path if path.starts_with("/v1/omni_gen/models/image") => {
            let model = r#"{"model":"nano_banana_3","aspect_ratio_options":["square"],"resolution_options":["one_k"]}"#;
            format!(r#"{{"success":true,"models":[{model}]}}"#)
        }
        "/v1/omni_gen/cost/image" => r#"{"success":true,"cost_in_credits":5}"#.to_owned(),
        "/v1/credits/namespace/artcraft" => {
            r#"{"success":true,"free_credits":0,"monthly_credits":0,"banked_credits":512,"sum_total_credits":512}"#.to_owned()
        }
        GENERATE => r#"{"success":true,"inference_job_token":"job_1"}"#.to_owned(),
        "/v1/jobs/job/job_1" => {
            let address = format!("http://{}/picture", request.header("host").unwrap());
            let result = format!(r#"{{"entity_type":"media_file","entity_token":"m_1","media_links":{{"cdn_url":"{address}"}}}}"#);
            format!(r#"{{"success":true,"state":{{"status":{{"status":"complete_success"}},"maybe_result":{result}}}}}"#)
        }
        "/picture" => return Reply::Raw([b"HTTP/1.1 200 OK\r\nContent-Length: 29\r\n\r\n".as_slice(), PNG].concat()),
        _ => r#"{"success":true}"#.to_owned(),
    };
    Reply::Json(200, body)
}

/// The start of a picture with one pixel.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0";

impl Desk {
    /// `during` runs when the paid request arrives.
    fn new(during: impl Fn(&Trouble) + Send + Sync + 'static) -> Self {
        let trouble = Arc::new(Trouble::default());
        let at_the_server = Arc::clone(&trouble);
        Self::with_answers(trouble, move |request| {
            if request.path == GENERATE {
                during(&at_the_server);
            }
            answer(request)
        })
    }

    fn with_answers(
        trouble: Arc<Trouble>,
        respond: impl Fn(&Recorded) -> Reply + Send + Sync + 'static,
    ) -> Self {
        let server = Server::start(respond);
        let folder = tempfile::tempdir().unwrap();
        let disk: FileSystem = Arc::new(Disk(Arc::clone(&trouble)));
        let records = Records::open_on(&folders(folder.path()), &mira(), Some(disk)).unwrap();
        let mut config = AccountConfig::new(server.url.as_str());
        let clock = Arc::new(Still::default());
        config.clock = clock.clone();
        let generator = ArtCraftAccount::new(config)
            .unwrap()
            .generator(Arc::new(Signed), &records);
        Self {
            server,
            clock,
            trouble,
            folder,
            generator,
            records,
        }
    }

    fn quote(&self) -> Quote {
        let settings = Settings {
            model: ModelId::new("nano_banana_3"),
            shape: Shape::Square,
            size: Size::OneK,
        };
        self.generator
            .quote(&settings, &CancelToken::new())
            .unwrap()
    }

    fn approval(&self) -> Approval {
        self.quote()
            .approve("A red fox", Some(ConsentTerm::ThisTime), Actor::Person)
            .unwrap()
    }

    fn press(&self) -> Result<Submitted, NotSent> {
        self.generator.submit(self.approval(), &CancelToken::new())
    }

    fn started(&self) -> Job {
        match self.press().unwrap() {
            Submitted::Started(job) => job,
            other => panic!("{other:?}"),
        }
    }

    /// A picture that is saved and private.
    fn ready(&self) -> Job {
        let done = self.advance(&self.started()).job;
        assert!(
            matches!(done.state, JobState::Ready { .. }) && done.private == Privacy::Private,
            "{done:?}"
        );
        done
    }

    /// A press that is stopped while another window has the change lock. Returns the record that stays.
    fn stopped_while_the_lock_is_held(&self) -> PathBuf {
        let (approval, cancel) = (self.approval(), CancelToken::new());
        let stop = cancel.clone();
        *self.trouble.during.lock().unwrap() = Some(Box::new(move || stop.cancel()));
        *self.records.disk.change_held.lock().unwrap() = vec![FOR_LONG; 2];
        assert_eq!(
            self.generator.submit(approval, &cancel).unwrap_err(),
            NotSent::Cancelled
        );
        let mut left = self.files("json");
        assert_eq!(
            left.len(),
            1,
            "the file stays while the other window has the lock"
        );
        left.remove(0)
    }

    fn paid(&self) -> usize {
        self.server
            .recorded()
            .iter()
            .filter(|request| request.path == GENERATE)
            .count()
    }

    fn advance(&self, job: &Job) -> Advanced {
        self.generator
            .advance(&job.id, &CancelToken::new())
            .unwrap()
    }

    fn files(&self, ending: &str) -> Vec<PathBuf> {
        files(self.folder.path(), ending)
    }

    /// What another process reads from the same files.
    fn after_a_restart(&self) -> Vec<Job> {
        let copy = tempfile::tempdir().unwrap();
        for file in self.files("json") {
            let to = copy
                .path()
                .join(file.strip_prefix(self.folder.path()).unwrap());
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::copy(&file, to).unwrap();
        }
        Records::open(&folders(copy.path()), &mira())
            .unwrap()
            .jobs()
            .unwrap()
            .jobs
    }
}

fn files(dir: &Path, ending: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
    {
        if entry.is_dir() {
            found.extend(files(&entry, ending));
        } else if entry.extension().is_some_and(|theirs| theirs == ending) {
            found.push(entry);
        }
    }
    found
}
