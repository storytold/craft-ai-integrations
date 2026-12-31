//! Per-app consent: the gateway outlives the list it started with, so an app the person takes off
//! the list later is refused (storytold/craft-ai-integrations#208). `hub_changed_row_tests.rs`
//! covers an app that stays on the list with another row.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::hub_tests::{entry, hub, slow_conn, text};
use super::*;

/// The ids the list names now; tests take apps off it and put them back.
type Listed = Arc<Mutex<Vec<&'static str>>>;

fn list_from(listed: &Listed) -> Box<List> {
    let listed = listed.clone();
    let row = |id: &&str| entry(id, registry::known_name(id).unwrap());
    Box::new(move || Ok(Some(listed.lock().unwrap().iter().map(row).collect())))
}

fn says_not_offered(r: &Value) -> bool {
    r["isError"] == true
        && r["content"][0]["text"]
            .as_str()
            .is_some_and(|t| t.contains("no longer available"))
}

/// An app taken off the list is no longer listed, searched, described or called, and its
/// server is stopped; the other apps still answer, and putting it back starts it anew.
#[test]
fn an_app_taken_off_the_list_is_no_longer_offered() {
    let starts = Arc::new(AtomicUsize::new(0));
    let listed: Listed = Arc::new(Mutex::new(vec!["wordcraft"]));
    let h = hub(starts.clone()).with_list(list_from(&listed));
    let call = |name: &str, args: Value| tools::call(&h, name, &args).unwrap();
    let photo = json!({"app": "photocraft", "tool": "layer.new", "arguments": {}});
    // Each check gets PhotoCraft running with its tools known, then takes it off the list:
    // the first look at a removed app stops it and forgets its tools, so a check that came
    // after another would never see the known tools it must not use.
    let running_then_removed = || {
        listed.lock().unwrap().push("photocraft");
        assert_eq!(call(CALL_TOOL, photo.clone()).get("isError"), None);
        listed.lock().unwrap().retain(|id| *id != "photocraft");
    };

    running_then_removed();
    let found = text(&call(FIND_TOOLS, json!({"query": "blur"})));
    assert_eq!(
        found["tools"],
        json!([]),
        "its known tools are not searched: {found}"
    );
    assert!(found.get("unavailable").is_none(), "nor reported: {found}");

    running_then_removed();
    let described = call(
        DESCRIBE_TOOL,
        json!({"app": "photocraft", "tool": "filter.gaussian_blur"}),
    );
    assert!(says_not_offered(&described), "{described}");

    running_then_removed();
    let one = call(FIND_TOOLS, json!({"query": "blur", "app": "photocraft"}));
    assert!(says_not_offered(&one), "{one}");
    let apps = text(&call(LIST_APPS, json!({})));
    let ids: Vec<&str> = apps["apps"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["app"].as_str())
        .collect();
    assert_eq!(ids, ["wordcraft"], "{apps}");
    let before = starts.load(Ordering::SeqCst);
    let refused = call(CALL_TOOL, photo.clone());
    assert!(says_not_offered(&refused), "{refused}");
    assert_eq!(
        starts.load(Ordering::SeqCst),
        before,
        "it was not started again"
    );

    let word = json!({"app": "wordcraft", "tool": "doc.new", "arguments": {}});
    assert_eq!(call(CALL_TOOL, word).get("isError"), None);

    listed.lock().unwrap().push("photocraft");
    let before = starts.load(Ordering::SeqCst);
    assert_eq!(call(CALL_TOOL, photo).get("isError"), None);
    assert_eq!(
        starts.load(Ordering::SeqCst),
        before + 1,
        "its old server was stopped, so it is started anew"
    );
}

/// One slow PhotoCraft whose consent is `listed`, and the gate its calls wait at: `entered`
/// says a call arrived, `release` lets it finish, `calls` counts the calls that reached it.
struct Slow {
    hub: Arc<Hub>,
    entered: std::sync::mpsc::Receiver<()>,
    release: std::sync::mpsc::Sender<()>,
    calls: Arc<AtomicUsize>,
    /// How often the list was read.
    reads: Arc<AtomicUsize>,
}

fn slow(listed: &Listed) -> Slow {
    let (entered_tx, entered) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel();
    let release_rx = Arc::new(Mutex::new(release_rx));
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let reads = Arc::new(AtomicUsize::new(0));
    let (list, read) = (list_from(listed), reads.clone());
    let hub = Hub::with_connector(
        vec![entry("photocraft", "PhotoCraft")],
        vec![],
        Box::new(move |_| {
            Ok(slow_conn(
                entered_tx.clone(),
                release_rx.clone(),
                counted.clone(),
            ))
        }),
    )
    .with_list(Box::new(move || {
        let rows = list();
        read.fetch_add(1, Ordering::SeqCst);
        rows
    }));
    Slow {
        hub: Arc::new(hub),
        entered,
        release,
        calls,
        reads,
    }
}

/// Starts a call to PhotoCraft's `layer.new` on another thread.
fn start_call(h: &Arc<Hub>) -> std::thread::JoinHandle<Result<Value, String>> {
    let h = h.clone();
    std::thread::spawn(move || {
        h.call_tool(
            "photocraft",
            "layer.new",
            json!({}),
            Duration::from_secs(20),
        )
    })
}

/// Whether PhotoCraft's server runs, asked while the list names it.
fn started(h: &Hub, listed: &Listed) -> Value {
    listed.lock().unwrap().push("photocraft");
    h.list_apps().unwrap()["apps"][0]["started"].clone()
}

/// A call that was running when its app was taken off the list finishes, then the app's
/// server is stopped.
#[test]
fn a_running_call_finishes_then_its_app_is_stopped() {
    let listed: Listed = Arc::new(Mutex::new(vec!["photocraft"]));
    let s = slow(&listed);
    let a = start_call(&s.hub);
    s.entered.recv_timeout(Duration::from_secs(5)).unwrap();
    listed.lock().unwrap().clear();
    s.release.send(()).unwrap();
    assert!(a.join().unwrap().is_ok(), "the running call finishes");
    assert_eq!(
        started(&s.hub, &listed),
        false,
        "then its server is stopped"
    );
}

/// The tools of an app taken off the list during a call are still known while the call holds it,
/// and are not given out any more. Apart from the test above: asking stops the app too.
#[test]
fn a_busy_app_taken_off_the_list_is_not_described() {
    let listed: Listed = Arc::new(Mutex::new(vec!["photocraft"]));
    let s = slow(&listed);
    let a = start_call(&s.hub);
    s.entered.recv_timeout(Duration::from_secs(5)).unwrap();
    listed.lock().unwrap().clear();
    let described = s.hub.describe_tool("photocraft", "layer.new");
    s.release.send(()).unwrap();
    assert!(a.join().unwrap().is_ok(), "the running call finishes");
    let e = described.unwrap_err();
    assert!(e.contains("no longer available"), "{e}");
}

/// A call that waited for the app while it was taken off the list never reaches it.
#[test]
fn a_call_waiting_for_an_app_taken_off_the_list_never_reaches_it() {
    let listed: Listed = Arc::new(Mutex::new(vec!["photocraft"]));
    let s = slow(&listed);
    let a = start_call(&s.hub);
    s.entered.recv_timeout(Duration::from_secs(5)).unwrap();
    // A waits in its call and reads nothing, so the next read is B passing its first check. All
    // that is left for B then is to wait for the app A holds.
    let before = s.reads.load(Ordering::SeqCst);
    let b = start_call(&s.hub);
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while s.reads.load(Ordering::SeqCst) == before {
        assert!(std::time::Instant::now() < deadline, "B never asked");
        std::thread::yield_now();
    }
    listed.lock().unwrap().clear();
    s.release.send(()).unwrap();
    assert!(a.join().unwrap().is_ok());
    let b = b.join().unwrap().unwrap_err();
    assert!(b.contains("no longer available"), "{b}");
    assert_eq!(s.calls.load(Ordering::SeqCst), 1, "B never reached the app");
}

/// Whether app `i`'s server runs (its connection is held by nobody else).
fn running(h: &Hub, i: usize) -> bool {
    lock(&h.slots[i].conn).is_some()
}

/// Listing the apps, or searching all of them, stops the idle server of an app taken off the
/// list, not only a call to that app (storytold/craft-ai-integrations#209 review).
#[test]
fn discovery_stops_the_server_of_an_app_taken_off_the_list() {
    let listed: Listed = Arc::new(Mutex::new(vec!["photocraft", "wordcraft"]));
    let h = hub(Arc::new(AtomicUsize::new(0))).with_list(list_from(&listed));
    let photo = json!({"app": "photocraft", "tool": "layer.new", "arguments": {}});
    for discover in [
        |h: &Hub| drop(h.list_apps().unwrap()),
        |h: &Hub| drop(h.find_tools("blur", None, 10)),
    ] {
        listed.lock().unwrap().push("photocraft");
        assert_eq!(
            tools::call(&h, CALL_TOOL, &photo).unwrap().get("isError"),
            None
        );
        assert!(running(&h, 0));
        listed.lock().unwrap().retain(|id| *id != "photocraft");
        discover(&h);
        assert!(!running(&h, 0), "its server is stopped");
    }
}

/// An app taken off the list while its tool list is read, and whose list then fails, has its
/// server stopped all the same (storytold/craft-ai-integrations#209 review).
#[test]
fn an_app_whose_tool_list_fails_after_it_is_taken_off_the_list_is_stopped() {
    let listed: Listed = Arc::new(Mutex::new(vec!["photocraft"]));
    let during = listed.clone();
    let h = Hub::with_connector(
        vec![entry("photocraft", "PhotoCraft")],
        vec![],
        Box::new(move |_| {
            let during = during.clone();
            Ok(super::child::tests::fake(move |m, req| {
                (m == "tools/list").then(|| {
                    during.lock().unwrap().clear();
                    vec![
                        json!({"jsonrpc": "2.0", "id": req["id"],
                        "error": {"code": -32000, "message": "busy"}})
                        .to_string(),
                    ]
                })
            }))
        }),
    )
    .with_list(list_from(&listed));
    let r = h.call_tool("photocraft", "layer.new", json!({}), Duration::from_secs(5));
    assert!(r.is_err(), "{r:?}");
    assert!(!running(&h, 0), "its server is stopped");
}

/// An app taken off the list while something holds its connection for a moment is stopped as
/// soon as that holder lets go (storytold/craft-ai-integrations#209 review).
#[test]
fn a_held_app_taken_off_the_list_is_stopped_when_it_is_let_go() {
    let listed: Listed = Arc::new(Mutex::new(vec!["photocraft", "wordcraft"]));
    let h = hub(Arc::new(AtomicUsize::new(0))).with_list(list_from(&listed));
    h.find_tools("blur", Some("photocraft"), 10).unwrap();
    let held = h.hold(0, false, |conn| {
        listed.lock().unwrap().retain(|id| *id != "photocraft");
        assert!(h.index("photocraft").is_err());
        conn.is_some()
    });
    assert_eq!(held, Some(true), "still running while it was held");
    assert!(
        !running(&h, 0),
        "its server is stopped once the holder let go"
    );
}

/// An app taken off the list while it starts or lists its tools is not called: the call is
/// refused before it reaches the app (storytold/craft-ai-integrations#209 review).
#[test]
fn an_app_taken_off_the_list_while_it_starts_is_not_called() {
    let listed: Listed = Arc::new(Mutex::new(vec!["photocraft"]));
    let during = listed.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let h = Hub::with_connector(
        vec![entry("photocraft", "PhotoCraft")],
        vec![],
        Box::new(move |_| {
            let (during, counted) = (during.clone(), counted.clone());
            Ok(super::child::tests::fake(move |m, req| {
                let r = match m {
                    "tools/list" => {
                        during.lock().unwrap().clear();
                        json!({"tools": [{"name": "layer.new"}]})
                    }
                    "tools/call" => {
                        counted.fetch_add(1, Ordering::SeqCst);
                        json!({"content": []})
                    }
                    _ => return None,
                };
                Some(vec![
                    json!({"jsonrpc": "2.0", "id": req["id"], "result": r}).to_string(),
                ])
            }))
        }),
    )
    .with_list(list_from(&listed));
    let r = h.with_conn(0, |conn, _| {
        conn.call_tool("layer.new", json!({}), Duration::from_secs(5))
    });
    let e = r.unwrap_err();
    assert!(e.contains("no longer available"), "{e}");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "the call never reached the app"
    );
    assert!(!running(&h, 0), "its server is stopped");
}

/// A call refused because agents are off or the app was taken off the list does not start the
/// app's server first (storytold/craft-ai-integrations#209 review).
#[test]
fn a_refused_call_does_not_start_the_app() {
    use std::sync::atomic::AtomicBool;
    let starts = Arc::new(AtomicUsize::new(0));
    let listed: Listed = Arc::new(Mutex::new(vec![]));
    let on = Arc::new(AtomicBool::new(true));
    let switch = on.clone();
    let h = hub(starts.clone())
        .with_list(list_from(&listed))
        .with_switch(Box::new(move || switch.load(Ordering::SeqCst)));
    let e = h.with_conn(0, |_, _| Ok(())).unwrap_err();
    assert!(e.contains("no longer available"), "{e}");
    listed.lock().unwrap().push("photocraft");
    on.store(false, Ordering::SeqCst);
    let e = h.with_conn(0, |_, _| Ok(())).unwrap_err();
    assert!(e.contains("turned off"), "{e}");
    assert_eq!(starts.load(Ordering::SeqCst), 0, "nothing was started");
}
