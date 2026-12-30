//! Downloads one model file into a ComfyUI models folder, safely and resumably.
//!
//! Invariants:
//! - The file is written as `<name>.part` and renamed into place only after its size and SHA-256
//!   match the recipe, so a half-finished or wrong file never has the real name.
//! - An interrupted transfer keeps its `.part` and the next call continues from it with a
//!   `Range` request. A server that ignores the range makes the download start again.
//! - A Hugging Face token is sent only to `auth_host`. A redirect to the storage host that
//!   actually serves the bytes gets no `Authorization` header.
//! - Every hop passes the shared link rules (https, no user-info, no internal addresses).
//! - The agent carries no proxy; a hop that is not loopback may use the environment's proxy,
//!   so an allowed loopback source never sends its requests (token included) to a proxy host.
//! - The transfer never writes more than the recipe's size.
//! - A source that sends nothing for `stall_timeout`, or nothing of the file for [`WITHOUT_DATA`]
//!   times that, ends the attempt. A file has no limit on its whole time, so a slow download that
//!   keeps moving goes on to its end.
//!
//! The link handling (redirects, host rules, token scoping) is in `transport`, and ending a transfer
//! that is canceled or stalled is in `watch`; this file holds the resumable `.part` handling and the
//! size and checksum checks.

use craft_ai_core::{AiError, ErrorKind, SecretString};
use craft_ai_features::ModelFile;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::verify::{hash_file, verify_file};

mod transport;
mod watch;

use watch::Watch;

/// How many times `stall_timeout` a source that keeps sending may go without data of the file. More
/// than once: an encrypted connection gives its data in pieces of up to 16 KiB, and a slow one may
/// need a while for a piece.
const WITHOUT_DATA: u32 = 5;

/// What the download is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Downloading,
    Verifying,
}

/// Bytes done out of the total for the current phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub phase: Phase,
    pub done: u64,
    pub total: u64,
}

/// Network behaviour of a [`Downloader`].
#[derive(Clone, Debug)]
pub struct DownloadConfig {
    /// Longest making a connection may take, for each redirect again. A cancel waits for a
    /// connection that is being made, and for a name lookup, which has no limit here.
    pub connect_timeout: Duration,
    /// Longest a source may take to answer a request, for each redirect again, and longest it may
    /// then send nothing before the transfer counts as interrupted. A source that keeps sending,
    /// but nothing of the file, has five times as long. A cancel of a file download waits for
    /// neither.
    pub stall_timeout: Duration,
    /// Longest a reply read whole into memory ([`Downloader::get_bytes`]) may take. A file
    /// download has no such limit.
    pub body_timeout: Duration,
    pub max_redirects: u8,
    /// Extra connections tried, continuing from the `.part`, after an interruption that made progress.
    pub max_resumes: u8,
    pub retry_delay: Duration,
    /// The only host that receives the token.
    pub auth_host: String,
    /// When set, every address fetched, redirects included, must be on one of these hosts
    /// (`host` exactly, or `.host` for its subdomains). `None` leaves hosts to the shared link
    /// rules alone, as recipes do.
    pub allowed_hosts: Option<Vec<String>>,
    /// Permit links to a loopback host. For tests.
    pub allow_loopback: bool,
}

impl Default for DownloadConfig {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(15),
            stall_timeout: Duration::from_secs(60),
            body_timeout: Duration::from_secs(30 * 60),
            max_redirects: 5,
            max_resumes: 5,
            retry_delay: Duration::from_secs(2),
            auth_host: "huggingface.co".to_owned(),
            allowed_hosts: None,
            allow_loopback: false,
        }
    }
}

/// Opens the part file without following a link at its name. A fresh start removes what was there
/// and creates the file exclusively, which never follows a link; a resume opens the existing file
/// with `O_NOFOLLOW` on Unix. Either way the handle must be a plain file with one name, so the
/// bytes cannot land in a file elsewhere.
fn open_part(part: &Path, append: bool) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    if append {
        options.append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW);
        // FILE_FLAG_OPEN_REPARSE_POINT: a link at the name is opened as itself (and then refused
        // below), not followed.
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, 0x0020_0000);
    } else {
        match std::fs::remove_file(part) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        options.write(true).create_new(true);
    }
    let file = options.open(part)?;
    let meta = file.metadata()?;
    #[cfg(unix)]
    let single = std::os::unix::fs::MetadataExt::nlink(&meta) == 1;
    // The link count of a file is not readable off Unix without a new dependency, so a hard link
    // to a part file is the one case not caught there (see `resumable`).
    #[cfg(not(unix))]
    let single = true;
    if !meta.is_file() || !single {
        return Err(std::io::Error::other(
            "the download file is not a plain file",
        ));
    }
    Ok(file)
}

/// Whether a part file may be resumed: a plain file (not a link), and on Unix one with a single
/// name. The link count is not readable elsewhere without a new dependency, so there a hard link
/// joined to the part file is not detected; links of the other kind are.
fn resumable(meta: &std::fs::Metadata) -> bool {
    if !meta.file_type().is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::MetadataExt::nlink(meta) == 1
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Downloads recipe files.
pub struct Downloader {
    /// For replies read into memory. Each try at a file has an agent of its own (see [`Watch`]).
    agent: ureq::Agent,
    config: DownloadConfig,
}

/// Whether the finished file is compared with a checksum or its checksum is only read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Check {
    Expect,
    Observe,
}

enum Attempt {
    Done,
    /// The connection ended early; `moved` is whether any bytes arrived this time, `stalled`
    /// whether it ended because the source sent no more of the file in time.
    Interrupted {
        moved: bool,
        stalled: bool,
    },
}

impl Downloader {
    pub fn new(config: DownloadConfig) -> Self {
        let agent = Self::agent(&config);
        Self { agent, config }
    }

    fn agent(config: &DownloadConfig) -> ureq::Agent {
        ureq::Agent::with_parts(
            ureq::Agent::config_builder()
                .tls_config(craft_ai_http::tls_config())
                .proxy(craft_ai_http::loopback_proxy())
                .http_status_as_error(false)
                .max_redirects(0)
                .max_redirects_will_error(false)
                .timeout_connect(Some(config.connect_timeout))
                .timeout_recv_response(Some(config.stall_timeout))
                .timeout_per_read(Some(config.stall_timeout))
                .build(),
            ureq::unversioned::transport::DefaultConnector::new(),
            craft_ai_media::links::GuardedResolver::new(config.allow_loopback),
        )
    }

    /// Makes sure `file` exists in `dest_dir`. An existing file of the right size is accepted
    /// without being read; use [`verify_file`] to hash it. Returns the final path.
    pub fn fetch(
        &self,
        file: &ModelFile,
        dest_dir: &Path,
        token: Option<&SecretString>,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<PathBuf, AiError> {
        self.fetch_checked(file, dest_dir, token, cancel, progress, Check::Expect)
            .map(|(path, _)| path)
    }

    /// Like [`fetch`](Self::fetch) for a source that publishes no checksum: `file.sha256` is
    /// ignored, the size is still enforced, and the SHA-256 of what arrived is returned. That
    /// digest is *observed*, not verified against anyone; the caller must say so and ask first.
    pub fn fetch_unverified(
        &self,
        file: &ModelFile,
        dest_dir: &Path,
        token: Option<&SecretString>,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<(PathBuf, String), AiError> {
        self.fetch_checked(file, dest_dir, token, cancel, progress, Check::Observe)
    }

    /// Downloads one file into `dest_dir`, resuming a part file, and checks it according to `check`.
    fn fetch_checked(
        &self,
        file: &ModelFile,
        dest_dir: &Path,
        token: Option<&SecretString>,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(Progress),
        check: Check,
    ) -> Result<(PathBuf, String), AiError> {
        let Some(relative) = safe_relative(&file.filename) else {
            return Err(AiError::invalid("the model file name is not a plain name"));
        };
        let target = dest_dir.join(&relative);
        let parent = target.parent().unwrap_or(dest_dir);
        make_parent_inside(dest_dir, parent)?;
        if check == Check::Expect
            && std::fs::metadata(&target).is_ok_and(|m| m.is_file() && m.len() == file.size_bytes)
        {
            return Ok((target, file.sha256.to_ascii_lowercase()));
        }
        let leaf = target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&file.filename);
        let part = parent.join(format!("{leaf}.part"));
        let mut resumes = 0u8;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(AiError::new(ErrorKind::Cancelled, "download cancelled"));
            }
            let outcome = self.attempt(file, &part, token, cancel, progress);
            // Canceled while waiting for the source: the person's cancel is the answer, not the
            // failure it ended in.
            if cancel.load(Ordering::Relaxed) && !matches!(outcome, Ok(Attempt::Done)) {
                return Err(AiError::new(ErrorKind::Cancelled, "download cancelled"));
            }
            match outcome? {
                Attempt::Done => break,
                Attempt::Interrupted { moved, stalled } => {
                    // The budget is checked before it is spent, so the count never passes
                    // `max_resumes` and cannot wrap, even at 255.
                    if !moved || resumes >= self.config.max_resumes {
                        return Err(AiError::new(
                            ErrorKind::Network,
                            if stalled {
                                "the download stopped moving; run it again to continue"
                            } else {
                                "the download was interrupted; run it again to continue"
                            },
                        ));
                    }
                    resumes += 1;
                    std::thread::sleep(self.config.retry_delay);
                }
            }
        }
        let checked = match check {
            Check::Expect => verify_file(&part, file, cancel, progress)
                .map(|()| file.sha256.to_ascii_lowercase()),
            Check::Observe => hash_file(&part, cancel, progress).and_then(|(size, digest)| {
                if size == file.size_bytes {
                    Ok(digest)
                } else {
                    Err(AiError::new(
                        ErrorKind::Provider,
                        "the model file does not have the size it should have",
                    ))
                }
            }),
        };
        let digest = match checked {
            Ok(digest) => digest,
            Err(error) => {
                if error.kind != ErrorKind::Cancelled {
                    let _ = std::fs::remove_file(&part);
                }
                return Err(error);
            }
        };
        // `rename` replaces an existing file in one step (on Windows too), so a failure here
        // leaves the old file where it was instead of deleting it first.
        std::fs::rename(&part, &target).map_err(|_| {
            AiError::new(
                ErrorKind::Internal,
                "could not move the finished file into place",
            )
        })?;
        Ok((target, digest))
    }

    fn attempt(
        &self,
        file: &ModelFile,
        part: &Path,
        token: Option<&SecretString>,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Attempt, AiError> {
        // Anything at the part name that is not a plain file with a single name (a link someone
        // planted, or a file a hard link joins to one elsewhere) is removed, never followed: only
        // the entry goes, not what it points at. A resume would otherwise append the response to
        // a file elsewhere, or fail on every retry because the open refuses a second name.
        let mut have = match std::fs::symlink_metadata(part) {
            Ok(meta) if resumable(&meta) => meta.len(),
            Ok(_) => {
                std::fs::remove_file(part).map_err(|_| {
                    AiError::new(
                        ErrorKind::Internal,
                        "could not clear what is in the way of the download file",
                    )
                })?;
                0
            }
            Err(_) => 0,
        };
        if have > file.size_bytes {
            // A part bigger than the promised file can only be cleared, never resumed;
            // and a part that cannot be cleared either must fail, not start over on
            // unchanged state, which recursed until the stack gave out and took the
            // whole process down with it.
            std::fs::remove_file(part).map_err(|_| {
                AiError::new(
                    ErrorKind::Internal,
                    "could not clear the oversized unfinished download; delete the .part file manually or check the model folder",
                )
            })?;
            have = 0;
        }
        if have == file.size_bytes {
            return Ok(Attempt::Done);
        }
        let agent = Self::agent(&self.config);
        let without_data = self.config.stall_timeout.saturating_mul(WITHOUT_DATA);
        Watch::over(agent, without_data, cancel, |watch| {
            self.transfer(watch, file, part, have, token, progress)
        })
    }

    /// Asks for the file from byte `have` on, and adds the answer to the part file.
    fn transfer(
        &self,
        watch: &Watch<'_>,
        file: &ModelFile,
        part: &Path,
        have: u64,
        token: Option<&SecretString>,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Attempt, AiError> {
        let from = (have > 0).then(|| format!("bytes={have}-"));
        let response = self.open(watch.agent(), &file.source.url(), from, token, None)?;
        let status = response.status().as_u16();
        let append = match status {
            206 => {
                let starts = response
                    .headers()
                    .get("content-range")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("bytes "))
                    .and_then(|v| v.split('-').next())
                    .and_then(|v| v.parse::<u64>().ok());
                if starts != Some(have) {
                    return Err(AiError::new(
                        ErrorKind::Provider,
                        "the server resumed at the wrong place",
                    ));
                }
                true
            }
            200 => false,
            416 => {
                let _ = std::fs::remove_file(part);
                return Ok(Attempt::Interrupted {
                    moved: true,
                    stalled: false,
                });
            }
            401 | 403 => {
                return Err(AiError::new(
                    ErrorKind::Auth,
                    "the source refused the download; the licence may need accepting or a token is needed",
                ));
            }
            404 => {
                return Err(AiError::new(
                    ErrorKind::Provider,
                    "the model file is no longer at its source",
                ));
            }
            other => {
                return Err(AiError::new(
                    ErrorKind::Provider,
                    format!("the source answered {other}"),
                ));
            }
        };
        let length = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        let expected_body = if append {
            file.size_bytes - have
        } else {
            file.size_bytes
        };
        if length.is_some_and(|l| l != expected_body) {
            return Err(AiError::new(
                ErrorKind::Provider,
                "the source reports a different file size than expected",
            ));
        }
        let start = if append { have } else { 0 };
        let mut out = open_part(part, append)
            .map_err(|_| AiError::new(ErrorKind::Internal, "could not open the download file"))?;
        Self::copy(watch, response, &mut out, start, file.size_bytes, progress)
    }

    /// Streams the response body into the part file, reporting progress and honouring cancel.
    fn copy(
        watch: &Watch<'_>,
        response: ureq::http::Response<ureq::Body>,
        out: &mut std::fs::File,
        start: u64,
        total: u64,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Attempt, AiError> {
        let mut body = response.into_body().into_reader().take(total - start + 1);
        let mut buffer = vec![0u8; 64 * 1024];
        let mut done = start;
        let mut reported = start;
        let mut moved = false;
        loop {
            if watch.canceled() {
                return Err(AiError::new(ErrorKind::Cancelled, "download cancelled"));
            }
            let n = match watch.read(&mut body, &mut buffer) {
                Ok(n) => n,
                Err(error) => {
                    let silent = matches!(ureq::Error::from(error), ureq::Error::Timeout(_));
                    return Ok(Attempt::Interrupted {
                        moved,
                        stalled: silent || watch.stalled(),
                    });
                }
            };
            if n == 0 {
                break;
            }
            out.write_all(buffer.get(..n).unwrap_or_default())
                .map_err(|_| {
                    AiError::new(
                        ErrorKind::Internal,
                        "could not write the model file (is the disk full?)",
                    )
                })?;
            moved = true;
            done += n as u64;
            if done > total {
                return Err(AiError::new(
                    ErrorKind::Provider,
                    "the source sent more than the expected size",
                ));
            }
            if done - reported >= 1024 * 1024 || done == total {
                reported = done;
                progress(Progress {
                    phase: Phase::Downloading,
                    done,
                    total,
                });
            }
        }
        out.flush()
            .and_then(|()| out.sync_all())
            .map_err(|_| AiError::new(ErrorKind::Internal, "could not save the model file"))?;
        Ok(if done == total {
            Attempt::Done
        } else {
            // A connection that was shut can also look like the end of the file.
            Attempt::Interrupted {
                moved,
                stalled: watch.stalled(),
            }
        })
    }
}

/// Creates `parent` one folder at a time under `dest_dir`, and refuses as soon as a folder, with its
/// links resolved, is outside `dest_dir`. Checking before the next folder is made means a bundle
/// sub-folder that links elsewhere takes no new folder, no part file and no rename.
///
/// This is a check, not a lock: someone who can write to `dest_dir` while a download runs could swap a
/// folder for a link afterwards. They could equally replace the model file itself, so it adds no reach.
fn make_parent_inside(dest_dir: &Path, parent: &Path) -> Result<(), AiError> {
    let inside = |_| AiError::new(ErrorKind::Internal, "could not create the model folder");
    std::fs::create_dir_all(dest_dir).map_err(inside)?;
    let root = std::fs::canonicalize(dest_dir).map_err(inside)?;
    let mut current = dest_dir.to_path_buf();
    for part in parent
        .strip_prefix(dest_dir)
        .unwrap_or(Path::new(""))
        .components()
    {
        current.push(part);
        if !current.exists() {
            std::fs::create_dir(&current).map_err(inside)?;
        }
        let actual = std::fs::canonicalize(&current).map_err(inside)?;
        if !actual.starts_with(&root) {
            return Err(AiError::invalid(
                "the model folder is outside the destination",
            ));
        }
    }
    Ok(())
}

/// A model file name as a relative path: one to three plain names joined by `/`, so a bundle can
/// keep its files together in one folder (`Florence-2-large/model.safetensors`). A name that is
/// empty, starts with a dot, or holds a backslash, colon or control character is refused, which
/// rules out `..`, absolute paths and drive letters.
pub fn safe_relative(name: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = name.split('/').collect();
    if parts.len() > 3 {
        return None;
    }
    let plain = |part: &&str| {
        !part.is_empty()
            && !part.starts_with('.')
            && !part.ends_with(['.', ' '])
            && !part.contains(['\\', ':'])
            && !part.chars().any(char::is_control)
    };
    parts
        .iter()
        .all(plain)
        .then(|| parts.iter().collect::<PathBuf>())
}
