//! The client's own rules: the log, the limits and the last look.
use super::*;
use crate::account::session::SessionHeader;
use craft_ai_core::SecretString;
use log::{LevelFilter, Log, Metadata, Record};
use std::cell::Cell;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

thread_local! {
    /// The one target the log records at trace level for the test on this thread.
    static TRACED: Cell<Option<&'static str>> = const { Cell::new(None) };
}

struct OneTarget;

impl Log for OneTarget {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        TRACED.get() == Some(metadata.target())
    }

    fn log(&self, _: &Record<'_>) {}

    fn flush(&self) {}
}

struct Signed;

impl AccountSession for Signed {
    fn header(&self) -> Result<SessionHeader, Error> {
        SessionHeader::website(&SecretString::new("session"))
    }
}

#[test]
fn nothing_is_sent_while_the_log_records_network_data() {
    log::set_logger(&OneTarget).unwrap();
    log::set_max_level(LevelFilter::Trace);
    let service = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    service.set_nonblocking(true).unwrap();
    let address = format!("http://{}", service.local_addr().unwrap());
    let mut config = AccountConfig::new(&address);
    config.request_timeout = Duration::from_secs(1);
    config.generate_timeout = Duration::from_secs(1);
    config.made_picture_timeout = Duration::from_secs(1);
    let http = Http::new(&config);
    for target in [craft_http_log::RAW_TARGET, craft_http_log::ADDRESS_TARGET] {
        TRACED.set(Some(target));
        assert_eq!(
            http.get("/account", &Signed).err().unwrap().error.kind,
            ErrorKind::Internal,
            "{target}"
        );
        let paid = http
            .post_once("/paid", &Value::Null, &Signed, || Ok::<_, Error>(()))
            .unwrap();
        assert!(matches!(paid, Once::NotSent(error) if error.kind == ErrorKind::Internal));
        assert_eq!(
            http.picture(&format!("{address}/picture"), 1, &CancelToken::new())
                .unwrap_err()
                .kind,
            ErrorKind::Internal,
            "{target}"
        );
        assert!(
            matches!(service.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
        );
    }
    TRACED.set(None);
    log_is_safe().unwrap();
}

/// Gives bytes without end and cancels at the first read.
struct Endless<'a>(&'a CancelToken, usize);

impl Read for Endless<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.0.cancel();
        self.1 += buffer.len();
        Ok(buffer.len())
    }
}

#[test]
fn a_cancel_stops_a_download_between_two_pieces() {
    let cancel = CancelToken::new();
    let mut endless = Endless(&cancel, 0);
    let stopped = read_picture(&mut endless, 100 * PIECE, &cancel).unwrap_err();
    assert_eq!(stopped.kind, ErrorKind::Cancelled);
    assert!((endless.1 as u64) < 100 * PIECE);
}

/// Fails every read, as a connection does that brings nothing more until the time is up.
struct Stalled;

impl Read for Stalled {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::TimedOut.into())
    }
}

#[test]
fn a_download_may_be_as_long_as_the_limit_and_no_longer_also_when_it_stalls_there() {
    let (limit, cancel) = (PIECE + 10, CancelToken::new());
    let whole = |length| read_picture(std::io::repeat(7).take(length), limit, &cancel);
    assert_eq!(whole(limit).unwrap().len() as u64, limit);
    assert_eq!(whole(limit + 1).unwrap_err().kind, ErrorKind::TooLarge);
    let stalled = |length| {
        read_picture(
            std::io::repeat(7).take(length).chain(Stalled),
            limit,
            &cancel,
        )
    };
    assert_eq!(stalled(limit + 1).unwrap_err().kind, ErrorKind::TooLarge);
    assert_eq!(stalled(limit).unwrap_err().kind, ErrorKind::Network);
}

/// A refusal of the last look stands for a cancel that came while the connection was opened.
#[test]
fn a_refusal_after_the_connection_is_opened_sends_nothing() {
    let service = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let config = AccountConfig::new(format!("http://{}", service.local_addr().unwrap()));
    let opened = Arc::new(Mutex::new(None));
    let seen = Arc::clone(&opened);
    let refuse = move || {
        // This line waits for the client's connection. A build that asks before it connects never
        // gets past this line.
        *seen.lock().unwrap() = service.accept().ok().map(|(connection, _)| connection);
        Err(Error::new(ErrorKind::Cancelled, "not any more"))
    };
    let answer = Http::new(&config).post_once("/paid", &Value::Null, &Signed, refuse);
    assert_eq!(
        answer.err().map(|refused| refused.kind),
        Some(ErrorKind::Cancelled)
    );
    let mut connection = opened
        .lock()
        .unwrap()
        .take()
        .expect("the connection was open when it was asked");
    let mut sent = Vec::new();
    connection.read_to_end(&mut sent).unwrap();
    assert!(sent.is_empty(), "{sent:?}");
}

#[test]
fn a_failed_target_tls_handshake_is_not_sent() {
    use std::io::{BufRead, BufReader, Write};

    for via_proxy in [false, true] {
        let service = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = service.local_addr().unwrap();
        let config = AccountConfig::new(format!("https://{address}"));
        let mut http = Http::new(&config);
        http.settings = Config::builder()
            .tls_config(craft_ai_http::tls_config())
            .proxy(via_proxy.then(|| ureq::Proxy::new(&format!("http://{address}")).unwrap()))
            .timeout_global(Some(Duration::from_secs(5)))
            .build();
        http.generate_timeout = Duration::from_secs(5);
        let server = std::thread::spawn(move || {
            let (socket, _) = service.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut connection = BufReader::new(socket);
            if via_proxy {
                let mut line = String::new();
                connection.read_line(&mut line).unwrap();
                assert!(line.starts_with("CONNECT "), "{line:?}");
                while line != "\r\n" {
                    line.clear();
                    assert_ne!(connection.read_line(&mut line).unwrap(), 0);
                }
                connection
                    .get_mut()
                    .write_all(b"HTTP/1.1 200 OK\r\n\r\n")
                    .unwrap();
            }
            let mut header = [0; 5];
            connection.read_exact(&mut header).unwrap();
            assert_eq!(header[0], 22);
            let len = usize::from(u16::from_be_bytes([header[3], header[4]]));
            connection.read_exact(&mut vec![0; len]).unwrap();
            connection
                .get_mut()
                .write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n")
                .unwrap();
        });
        let asked = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&asked);
        let answer = http.post_once("/paid", &Value::Null, &Signed, move || {
            seen.fetch_add(1, Ordering::Relaxed);
            Ok::<_, Error>(())
        });
        drop(TcpStream::connect(address));
        server.join().unwrap();
        assert!(matches!(answer, Ok(Once::NotSent(error)) if error.kind == ErrorKind::Network));
        assert_eq!(asked.load(Ordering::Relaxed), usize::from(via_proxy));
    }
}

#[test]
fn only_a_call_that_never_connected_counts_as_not_sent() {
    use std::io::{Error, ErrorKind};
    use std::net::ToSocketAddrs;
    // The system refuses a name this long without asking the network.
    let too_long = "a".repeat(300);
    let not_found = (too_long.as_str(), 443).to_socket_addrs().unwrap_err();
    for error in [not_found, Error::from(ErrorKind::ConnectionRefused)] {
        assert!(!may_have_arrived(&ureq::Error::Io(error)));
    }
    // An open connection can give each of these too.
    for kind in [
        ErrorKind::ConnectionReset,
        ErrorKind::NetworkDown,
        ErrorKind::NetworkUnreachable,
        ErrorKind::HostUnreachable,
        ErrorKind::InvalidData,
        ErrorKind::Other,
    ] {
        assert!(
            may_have_arrived(&ureq::Error::Io(Error::from(kind))),
            "{kind:?}"
        );
    }
    assert!(may_have_arrived(&ureq::Error::Timeout(Timeout::Global)));
    assert!(!may_have_arrived(&ureq::Error::Timeout(Timeout::Connect)));
}
