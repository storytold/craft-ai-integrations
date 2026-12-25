#![allow(dead_code)]
#[path = "../../../api/ai-openai/tests/support/mod.rs"]
mod support;

use craft_ai_comfy_env::{DownloadConfig, Downloader, Phase, Progress, verify_file};
use craft_ai_core::{ErrorKind, SecretString};
use craft_ai_features::{Licence, ModelFile, Source};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use support::{Reply, Server, Step, http_bytes};

fn body() -> Vec<u8> {
    (0..2_621_440u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect()
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn model(bytes: &[u8], url: &str) -> ModelFile {
    ModelFile {
        folder: "sam3".into(),
        filename: "m.safetensors".into(),
        size_bytes: bytes.len() as u64,
        sha256: sha(bytes),
        source: Source::Url { url: url.into() },
        licence: Licence {
            name: "test".into(),
            url: None,
            accept_required: false,
            note: None,
        },
    }
}

fn downloader() -> Downloader {
    Downloader::new(DownloadConfig {
        allow_loopback: true,
        retry_delay: std::time::Duration::ZERO,
        auth_host: "127.0.0.1".into(),
        ..DownloadConfig::default()
    })
}

fn origin(s: &Server) -> String {
    s.url.trim_end_matches("/v1").to_owned()
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    v.sort();
    v
}

/// Serves `data`, honouring a `Range: bytes=N-` header when asked to.
fn range_server(data: Vec<u8>, honour_range: bool) -> Server {
    Server::start(
        move |r| match r.header("range").and_then(|v| v.strip_prefix("bytes=")) {
            Some(range) if honour_range => {
                let from: usize = range.trim_end_matches('-').parse().unwrap();
                let tail = &data[from..];
                let cr = format!("bytes {from}-{}/{}", data.len() - 1, data.len());
                http_bytes(206, &[("Content-Range", cr.as_str())], tail)
            }
            _ => http_bytes(200, &[], &data),
        },
    )
}

fn run(
    d: &Downloader,
    file: &ModelFile,
    dir: &Path,
    token: Option<&SecretString>,
    cancel: &AtomicBool,
) -> (
    Result<std::path::PathBuf, craft_ai_core::AiError>,
    Vec<Progress>,
) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let result = d.fetch(file, dir, token, cancel, &mut |p| {
        sink.lock().unwrap().push(p)
    });
    let progress = seen.lock().unwrap().clone();
    (result, progress)
}

#[test]
fn a_download_is_checked_and_lands_under_its_real_name() {
    let data = body();
    let server = range_server(data.clone(), true);
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let (result, progress) = run(
        &downloader(),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    );
    let path = result.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), data);
    assert_eq!(names(dir.path()), ["m.safetensors"]);
    // Progress only moves forward, reaches the total, then the check runs to the total too.
    let down: Vec<_> = progress
        .iter()
        .filter(|p| p.phase == Phase::Downloading)
        .collect();
    assert!(down.len() >= 2 && down.windows(2).all(|w| w[0].done < w[1].done));
    assert_eq!(down.last().unwrap().done, data.len() as u64);
    assert_eq!(progress.last().unwrap().phase, Phase::Verifying);
    assert_eq!(progress.last().unwrap().done, data.len() as u64);
}

#[test]
fn a_file_already_in_place_is_not_downloaded_again() {
    let data = body();
    let server = range_server(data.clone(), true);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("m.safetensors"), &data).unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    run(
        &downloader(),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    )
    .0
    .unwrap();
    assert_eq!(server.count(), 0);
}

#[test]
fn an_interrupted_download_resumes_from_its_part_file() {
    let data = body();
    let server = range_server(data.clone(), true);
    let dir = tempfile::tempdir().unwrap();
    let half = data.len() / 2;
    std::fs::write(dir.path().join("m.safetensors.part"), &data[..half]).unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let path = run(
        &downloader(),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    )
    .0
    .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), data);
    let requests = server.recorded();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].header("range"),
        Some(format!("bytes={half}-").as_str())
    );
}

#[test]
fn a_server_that_ignores_the_range_makes_it_start_again() {
    let data = body();
    let server = range_server(data.clone(), false);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("m.safetensors.part"), &data[..1000]).unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let path = run(
        &downloader(),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    )
    .0
    .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), data);
}

#[test]
fn a_connection_that_drops_midway_is_resumed_automatically() {
    let data = body();
    let hits = Arc::new(Mutex::new(0u32));
    let counter = Arc::clone(&hits);
    let served = data.clone();
    let server = Server::start(move |r| {
        let mut n = counter.lock().unwrap();
        *n += 1;
        let from: usize = r
            .header("range")
            .and_then(|v| v.strip_prefix("bytes="))
            .map_or(0, |v| v.trim_end_matches('-').parse().unwrap());
        let cr = format!("bytes {from}-{}/{}", served.len() - 1, served.len());
        let tail = &served[from..];
        if *n == 1 {
            // Promise everything, deliver 1 MiB, then the connection closes.
            let mut raw = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                tail.len()
            )
            .into_bytes();
            raw.extend_from_slice(&tail[..1024 * 1024]);
            Reply::Raw(raw)
        } else {
            http_bytes(206, &[("Content-Range", cr.as_str())], tail)
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let path = run(
        &downloader(),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    )
    .0
    .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), data);
    assert_eq!(*hits.lock().unwrap(), 2);
    assert_eq!(names(dir.path()), ["m.safetensors"]);
}

#[test]
fn a_connection_that_never_delivers_gives_up_and_keeps_nothing_misleading() {
    let data = body();
    let server = Server::start(move |_| {
        Reply::Raw(
            b"HTTP/1.1 200 OK\r\nContent-Length: 2621440\r\nConnection: close\r\n\r\n".to_vec(),
        )
    });
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let err = run(
        &downloader(),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    )
    .0
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Network);
    assert!(!dir.path().join("m.safetensors").exists());
}

/// A downloader that gives up on a source silent for `stall`, without trying again.
fn impatient(stall: Duration) -> Downloader {
    Downloader::new(DownloadConfig {
        allow_loopback: true,
        stall_timeout: stall,
        body_timeout: stall,
        max_resumes: 0,
        ..DownloadConfig::default()
    })
}

/// How long a silent stand-in source keeps its connection open: far longer than any limit here.
const SILENT_MS: u64 = 20_000;

/// A source that stops sending in the middle ends the download with an error that says so. What
/// arrived is kept, and the next try goes on from there.
#[test]
fn a_download_that_stops_moving_ends_and_can_go_on_later() {
    let data = vec![b'x'; 5000];
    let server =
        Server::start(|_| Reply::Sse(vec![Step::Send("x".repeat(2000)), Step::Wait(SILENT_MS)]));
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let never = AtomicBool::new(false);
    let slow = impatient(Duration::from_secs(1));
    let err = run(&slow, &file, dir.path(), None, &never).0.unwrap_err();
    assert_eq!(err.kind, ErrorKind::Network);
    assert!(err.message.contains("stopped moving"), "{}", err.message);
    assert_eq!(names(dir.path()), ["m.safetensors.part"]);

    let server = range_server(data.clone(), true);
    let file = model(&data, &format!("{}/m", origin(&server)));
    let path = run(&slow, &file, dir.path(), None, &never).0.unwrap();
    assert_eq!(std::fs::read(path).unwrap(), data);
    assert_eq!(server.recorded()[0].header("range"), Some("bytes=2000-"));
}

/// A source that takes the request and never answers ends the download too.
#[test]
fn a_source_that_never_answers_is_given_up_on() {
    let data = vec![b'x'; 5000];
    let answer = data.clone();
    let server = Server::start(move |_| {
        std::thread::sleep(Duration::from_millis(SILENT_MS));
        http_bytes(200, &[], &answer)
    });
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let d = impatient(Duration::from_secs(1));
    let err = run(&d, &file, dir.path(), None, &AtomicBool::new(false))
        .0
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Network);
    assert!(err.message.contains("did not answer"), "{}", err.message);
}

/// A slow download that keeps moving is never cut off, however long the whole takes: here longer
/// than the longest silence and than the limit on a reply read into memory.
#[test]
fn a_slow_download_that_keeps_moving_reaches_its_end() {
    let stall = Duration::from_secs(3);
    let pieces = 12;
    let server = Server::start(move |_| {
        let piece = || [Step::Wait(300), Step::Send("x".repeat(100))];
        Reply::Sse((0..pieces).flat_map(|_| piece()).collect())
    });
    let data = vec![b'x'; 100 * pieces];
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let start = Instant::now();
    let path = run(
        &impatient(stall),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    )
    .0
    .unwrap();
    assert!(start.elapsed() > stall);
    assert_eq!(std::fs::read(path).unwrap(), data);
    assert_eq!(server.count(), 1);
}

/// A source that sends 2000 bytes of the file in one chunk and then trailers, which are not part of
/// the file, until the other side hangs up or [`SILENT_MS`] have gone by. After a few trailers it
/// calls `among_trailers`. Its thread tells whether the other side hung up.
fn trailing_source(
    among_trailers: impl FnOnce() + Send + 'static,
) -> (String, std::thread::JoinHandle<bool>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/m", listener.local_addr().unwrap());
    let source = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            request.push(byte[0]);
        }
        let head = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n7d0\r\n";
        let start = format!("{head}{}\r\n0\r\n", "x".repeat(2000));
        stream.write_all(start.as_bytes()).unwrap();
        let mut among_trailers = Some(among_trailers);
        for sent in 0..SILENT_MS / 20 {
            if stream.write_all(b"X-More: 1\r\n").is_err() {
                return true;
            }
            if sent == 10 {
                among_trailers.take().unwrap()();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    });
    (url, source)
}

/// Bytes that are not part of the file do not keep a download going: a source that sends only those
/// ends it like a silent one, though later.
#[test]
fn a_source_that_sends_everything_but_the_file_is_given_up_on() {
    let data = vec![b'x'; 5000];
    let (url, source) = trailing_source(|| {});
    let dir = tempfile::tempdir().unwrap();
    let d = impatient(Duration::from_secs(1));
    let never = AtomicBool::new(false);
    let err = run(&d, &model(&data, &url), dir.path(), None, &never)
        .0
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Network);
    assert!(err.message.contains("stopped moving"), "{}", err.message);
    assert!(source.join().unwrap());
    let part = dir.path().join("m.safetensors.part");
    assert_eq!(std::fs::read(part).unwrap(), data[..2000]);
}

/// A cancel does not wait for a source that keeps the connection busy, nor for `stall_timeout`.
#[test]
fn cancel_ends_a_read_that_is_waiting_for_the_source() {
    let data = vec![b'x'; 5000];
    let cancel = Arc::new(AtomicBool::new(false));
    let during = Arc::clone(&cancel);
    let (url, source) = trailing_source(move || during.store(true, Ordering::Relaxed));
    let dir = tempfile::tempdir().unwrap();
    let patient = impatient(Duration::from_secs(600));
    let err = run(&patient, &model(&data, &url), dir.path(), None, &cancel)
        .0
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Cancelled);
    assert!(source.join().unwrap());
}

/// A reply read into memory ends with an error too when its source goes silent, long before the
/// limit on its whole time.
#[test]
fn a_reply_read_into_memory_that_stops_moving_ends() {
    let server = Server::start(|_| Reply::Sse(vec![Step::Send("x".into()), Step::Wait(SILENT_MS)]));
    let d = Downloader::new(DownloadConfig {
        allow_loopback: true,
        stall_timeout: Duration::from_secs(1),
        ..DownloadConfig::default()
    });
    let err = d
        .get_bytes(&format!("{}/m", origin(&server)), 100, None)
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Network);
}

/// Cancel while the source is silent is reported as a cancel, not as a network failure.
#[test]
fn cancel_while_the_source_is_silent_is_a_cancel() {
    let data = vec![b'x'; 5000];
    let cancel = Arc::new(AtomicBool::new(false));
    let during = Arc::clone(&cancel);
    let server = Server::start(move |_| {
        during.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(SILENT_MS));
        Reply::Raw(Vec::new())
    });
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let d = impatient(Duration::from_secs(1));
    let err = run(&d, &file, dir.path(), None, &cancel).0.unwrap_err();
    assert_eq!(err.kind, ErrorKind::Cancelled);
}

#[test]
fn a_wrong_file_is_deleted_not_installed() {
    let data = body();
    let mut wrong = data.clone();
    wrong[100] ^= 0xFF;
    let server = range_server(wrong, true);
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let err = run(
        &downloader(),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    )
    .0
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Provider);
    assert!(err.message.contains("checksum"));
    assert!(names(dir.path()).is_empty(), "{:?}", names(dir.path()));
}

#[test]
fn cancelling_keeps_the_part_file_for_later() {
    let data = body();
    let server = range_server(data.clone(), true);
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let cancel = AtomicBool::new(false);
    let result = downloader().fetch(&file, dir.path(), None, &cancel, &mut |p| {
        if p.phase == Phase::Downloading {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(result.unwrap_err().kind, ErrorKind::Cancelled);
    assert_eq!(names(dir.path()), ["m.safetensors.part"]);
    // A later run finishes it.
    let path = run(
        &downloader(),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    )
    .0
    .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), data);
}

#[test]
fn the_token_goes_to_the_named_host_and_not_to_where_it_redirects() {
    let data = body();
    let storage = range_server(data.clone(), true);
    let storage_port = storage
        .url
        .split(':')
        .nth(2)
        .unwrap()
        .split('/')
        .next()
        .unwrap()
        .to_owned();
    // `localhost` and `127.0.0.1` are the same machine but different hosts to the rules.
    let target = format!("http://localhost:{storage_port}/blob");
    let front = Server::start(move |_| http_bytes(302, &[("Location", target.as_str())], b""));
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, &format!("{}/m", origin(&front)));
    let token = SecretString::new("hf_needle_token");
    run(
        &downloader(),
        &file,
        dir.path(),
        Some(&token),
        &AtomicBool::new(false),
    )
    .0
    .unwrap();
    assert_eq!(
        front.recorded()[0].header("authorization"),
        Some("Bearer hf_needle_token")
    );
    assert!(storage.recorded()[0].header("authorization").is_none());
}

#[test]
fn refusals_are_named_and_leave_no_files() {
    let data = body();
    for (status, kind) in [
        (401, ErrorKind::Auth),
        (403, ErrorKind::Auth),
        (404, ErrorKind::Provider),
        (500, ErrorKind::Provider),
    ] {
        let server = Server::start(move |_| http_bytes(status, &[], b"no"));
        let dir = tempfile::tempdir().unwrap();
        let file = model(&data, &format!("{}/m", origin(&server)));
        let err = run(
            &downloader(),
            &file,
            dir.path(),
            None,
            &AtomicBool::new(false),
        )
        .0
        .unwrap_err();
        assert_eq!(err.kind, kind, "{status}");
        assert!(names(dir.path()).is_empty(), "{status}");
    }
}

#[test]
fn a_source_of_the_wrong_size_is_refused_before_writing() {
    let data = body();
    let server = range_server(vec![0u8; data.len() + 10], true);
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let err = run(
        &downloader(),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    )
    .0
    .unwrap_err();
    assert!(err.message.contains("different file size"));
    assert!(names(dir.path()).is_empty() || names(dir.path()) == ["m.safetensors.part"]);
    assert!(!dir.path().join("m.safetensors").exists());
}

#[test]
fn internal_and_plain_http_sources_are_refused_by_default() {
    let data = body();
    let server = range_server(data.clone(), true);
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let strict = Downloader::new(DownloadConfig::default());
    let err = run(&strict, &file, dir.path(), None, &AtomicBool::new(false))
        .0
        .unwrap_err();
    assert!(err.message.contains("refused"));
    assert_eq!(server.count(), 0);
}

/// File names that could escape the destination folder are refused.
#[test]
fn file_names_that_could_escape_the_folder_are_refused() {
    let data = body();
    // A scripted local server, so a validator that is broken still cannot reach the internet.
    let server = range_server(data.clone(), true);
    let dir = tempfile::tempdir().unwrap();
    for name in [
        "../evil.safetensors",
        "a\\b.safetensors",
        "a/../b.safetensors",
        "a//b.safetensors",
        "/abs.safetensors",
        "a/b/c/d.safetensors",
        "a/.hidden",
        "a/b.",
        "a/b:c",
        ".hidden",
        "",
        "C:x",
    ] {
        let mut file = model(&data, &format!("{}/m", origin(&server)));
        file.filename = name.into();
        let err = run(
            &downloader(),
            &file,
            dir.path(),
            None,
            &AtomicBool::new(false),
        )
        .0
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidRequest, "{name}");
    }
    assert!(names(dir.path()).is_empty());
    assert_eq!(server.count(), 0, "a refused name must never be fetched");
}

#[test]
/// A bundle file lands in its own sub folder with no stray part file.
fn a_bundle_file_lands_in_its_own_sub_folder_with_no_stray_part_file() {
    let data = body();
    let server = range_server(data.clone(), true);
    let dir = tempfile::tempdir().unwrap();
    let mut file = model(&data, &format!("{}/m", origin(&server)));
    file.filename = "Bundle/m.safetensors".into();
    let path = run(
        &downloader(),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    )
    .0
    .unwrap();
    assert_eq!(path, dir.path().join("Bundle").join("m.safetensors"));
    assert_eq!(std::fs::read(&path).unwrap(), data);
    assert_eq!(names(dir.path()), ["Bundle"]);
    assert_eq!(names(&dir.path().join("Bundle")), ["m.safetensors"]);
}

/// Makes `link` a directory link to `target`. Fails where the machine does not allow links.
fn link_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return std::os::windows::fs::symlink_dir(target, link);
}

/// A bundle sub-folder that links outside the destination takes no download, no part file and no new folder.
#[test]
fn a_bundle_folder_that_links_outside_the_destination_is_refused() {
    let data = body();
    let server = range_server(data.clone(), true);
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    if link_dir(outside.path(), &dir.path().join("Bundle")).is_err() {
        eprintln!("skipped: this machine does not allow directory links");
        return;
    }
    let mut file = model(&data, &format!("{}/m", origin(&server)));
    file.filename = "Bundle/Deeper/m.safetensors".into();
    let cancel = AtomicBool::new(false);
    let err = downloader()
        .fetch(&file, dir.path(), None, &cancel, &mut |_| {})
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::InvalidRequest);
    assert!(names(outside.path()).is_empty(), "wrote through the link");
    assert_eq!(server.count(), 0, "nothing may be fetched for it");
}

#[test]
fn verify_catches_a_changed_or_truncated_file() {
    let data = body();
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, "https://example.com/m");
    let path = dir.path().join("m.safetensors");
    std::fs::write(&path, &data).unwrap();
    let cancel = AtomicBool::new(false);
    verify_file(&path, &file, &cancel, &mut |_| {}).unwrap();
    let mut bad = data.clone();
    bad[5] ^= 1;
    std::fs::write(&path, &bad).unwrap();
    assert!(verify_file(&path, &file, &cancel, &mut |_| {}).is_err());
    std::fs::write(&path, &data[..data.len() - 1]).unwrap();
    assert!(verify_file(&path, &file, &cancel, &mut |_| {}).is_err());
    assert!(verify_file(&dir.path().join("none"), &file, &cancel, &mut |_| {}).is_err());
}

#[test]
fn verify_refuses_a_wrong_sized_file_without_reading_it() {
    let data = body();
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, "https://example.com/m");
    let path = dir.path().join("m.safetensors");
    let mut longer = data.clone();
    longer.extend_from_slice(b"extra");
    std::fs::write(&path, &longer).unwrap();
    let mut calls = 0;
    assert!(verify_file(&path, &file, &AtomicBool::new(false), &mut |_| calls += 1).is_err());
    assert_eq!(calls, 0, "a file of the wrong size is not worth hashing");
}

#[test]
fn verify_can_be_cancelled() {
    let data = body();
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, "https://example.com/m");
    let path = dir.path().join("m.safetensors");
    std::fs::write(&path, &data).unwrap();
    let cancel = AtomicBool::new(false);
    let err = verify_file(&path, &file, &cancel, &mut |_| {
        cancel.store(true, Ordering::Relaxed)
    })
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Cancelled);
}

#[test]
fn a_part_file_bigger_than_the_model_is_thrown_away_and_the_download_starts_again() {
    let data = body();
    let server = range_server(data.clone(), true);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("m.safetensors.part"),
        vec![9u8; data.len() + 10],
    )
    .unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let path = run(
        &downloader(),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    )
    .0
    .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), data);
    assert!(
        server.recorded()[0].header("range").is_none(),
        "no range from a part file that cannot be right"
    );
}

#[test]
#[cfg(unix)]
fn a_part_file_in_a_read_only_folder_is_named_and_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let data = body();
    let server = range_server(data.clone(), true);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("m.safetensors.part"),
        vec![9u8; data.len() + 10],
    )
    .unwrap();
    // A folder without write permission refuses deletion on Unix - except for a root
    // process, which bypasses permission bits. Probe with a separate folder and skip
    // where the premise does not hold, rather than fail there. The folder is restored
    // afterwards so the temporary folder cleans up.
    let probe_dir = tempfile::tempdir().unwrap();
    std::fs::write(probe_dir.path().join("probe"), b"x").unwrap();
    std::fs::set_permissions(probe_dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
    let read_only_refuses_deletion = std::fs::remove_file(probe_dir.path().join("probe")).is_err();
    std::fs::set_permissions(probe_dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    if !read_only_refuses_deletion {
        eprintln!("skipped: this process deletes from a read-only folder");
        return;
    }
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
    unclearable_part_check(&data, dir.path(), &server);
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// A stale part bigger than the recipe that cannot be deleted either must be reported
/// by name: the alternative is another attempt on unchanged state, which recursed
/// until the stack gave out and took the whole process down with it.
///
/// The removal failure is injected with a read-only folder, so this runs on Unix
/// only; nothing in std makes remove_file fail on Windows any more (a read-only
/// attribute, an open handle and a range lock are all bypassed by its POSIX-semantics
/// delete), so the rule is pinned there by the mutation case instead.
fn unclearable_part_check(data: &[u8], dir: &Path, server: &Server) {
    let file = model(data, &format!("{}/m", origin(server)));
    let (result, _) = run(&downloader(), &file, dir, None, &AtomicBool::new(false));
    let err = result.unwrap_err();
    assert!(err.message.contains("could not clear"), "{}", err.message);
    assert_eq!(names(dir), ["m.safetensors.part"]);
}

#[test]
fn a_server_that_resumes_at_the_wrong_place_is_refused_by_name() {
    let data = body();
    let served = data.clone();
    let server = Server::start(move |r| {
        let from: usize = r
            .header("range")
            .and_then(|v| v.strip_prefix("bytes="))
            .map_or(0, |v| v.trim_end_matches('-').parse().unwrap());
        // Claims to continue at 0 whatever was asked for.
        let cr = format!("bytes 0-{}/{}", served.len() - 1, served.len());
        http_bytes(206, &[("Content-Range", cr.as_str())], &served[from..])
    });
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("m.safetensors.part"), &data[..1000]).unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let err = run(
        &downloader(),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    )
    .0
    .unwrap_err();
    assert!(err.message.contains("wrong place"), "{}", err.message);
}

#[test]
fn a_source_that_keeps_sending_past_the_expected_size_is_stopped() {
    let data = body();
    let mut longer = data.clone();
    longer.extend_from_slice(&[1u8; 5000]);
    // No Content-Length, so only the running count can notice.
    let server = Server::start(move |_| {
        let mut raw = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
        raw.extend_from_slice(&longer);
        Reply::Raw(raw)
    });
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let err = run(
        &downloader(),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    )
    .0
    .unwrap_err();
    assert!(
        err.message.contains("more than the expected size"),
        "{}",
        err.message
    );
    assert!(!dir.path().join("m.safetensors").exists());
}

#[test]
fn a_source_that_redirects_forever_is_given_up_on() {
    let server = Server::start(|_| http_bytes(302, &[("Location", "/again")], b""));
    let dir = tempfile::tempdir().unwrap();
    let data = body();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let err = run(
        &downloader(),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    )
    .0
    .unwrap_err();
    assert!(
        err.message.contains("redirects too often"),
        "{}",
        err.message
    );
    assert_eq!(
        server.count(),
        6,
        "the first request and five redirects, no more"
    );
}

/// A source that only ever answers "range not satisfiable" uses up the resume budget and stops,
/// even with the largest budget there is, and a cancelled fetch asks nothing at all.
#[test]
fn endless_range_refusals_stop_at_the_resume_budget() {
    let data = body();
    let server = Server::start(|_| http_bytes(416, &[], b""));
    let dir = tempfile::tempdir().unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let d = Downloader::new(DownloadConfig {
        allow_loopback: true,
        retry_delay: std::time::Duration::ZERO,
        max_resumes: u8::MAX,
        ..DownloadConfig::default()
    });
    let err = run(&d, &file, dir.path(), None, &AtomicBool::new(false))
        .0
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Network);
    assert_eq!(server.count(), 1 + usize::from(u8::MAX));

    let before = server.count();
    let err = run(&d, &file, dir.path(), None, &AtomicBool::new(true))
        .0
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Cancelled);
    assert_eq!(server.count(), before);
}

/// A link planted at the part-file name is replaced, never written through: the file it points at
/// is left as it was and the download still lands correctly.
#[cfg(unix)]
#[test]
fn a_link_at_the_part_name_is_not_followed() {
    let data = body();
    let server = range_server(data.clone(), true);
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let victim = outside.path().join("victim");
    for victim_len in [6, 100] {
        std::fs::write(&victim, vec![b'v'; victim_len]).unwrap();
        let part = dir.path().join("m.safetensors.part");
        let _ = std::fs::remove_file(&part);
        std::os::unix::fs::symlink(&victim, &part).unwrap();
        let _ = std::fs::remove_file(dir.path().join("m.safetensors"));
        let file = model(&data, &format!("{}/m", origin(&server)));
        let path = run(
            &downloader(),
            &file,
            dir.path(),
            None,
            &AtomicBool::new(false),
        )
        .0
        .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), data);
        assert_eq!(std::fs::read(&victim).unwrap(), vec![b'v'; victim_len]);
    }
}

/// A part file a hard link joins to another file cannot be resumed: the response would be
/// appended to that file. It is cleared instead, so the download finishes rather than failing on
/// every retry.
#[cfg(unix)]
#[test]
fn a_hard_linked_part_file_is_cleared_instead_of_resumed() {
    let data = body();
    let server = range_server(data.clone(), true);
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let victim = outside.path().join("victim");
    std::fs::write(&victim, &data[..100]).unwrap();
    std::fs::hard_link(&victim, dir.path().join("m.safetensors.part")).unwrap();
    let file = model(&data, &format!("{}/m", origin(&server)));
    let path = run(
        &downloader(),
        &file,
        dir.path(),
        None,
        &AtomicBool::new(false),
    )
    .0
    .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), data);
    assert_eq!(std::fs::read(&victim).unwrap(), &data[..100]);
    assert!(
        server.recorded()[0].header("range").is_none(),
        "no resume through a hard link"
    );
}
