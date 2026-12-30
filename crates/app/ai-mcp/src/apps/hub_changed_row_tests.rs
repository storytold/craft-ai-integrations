//! An app whose row changes in the launcher's list while the gateway runs is used from the new row
//! only: the program the old row named is stopped and never started again
//! (storytold/craft-ai-integrations#208).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::child::tests::fake;
use super::hub_tests::entry;
use super::*;

/// The launcher's list and what the gateway did with it. The apps are fakes with one tool,
/// `where`, that answers with the command its app was started from.
#[derive(Clone)]
struct Launcher {
    rows: Arc<Mutex<Result<Vec<AppEntry>, String>>>,
    /// The commands started, in order.
    starts: Arc<Mutex<Vec<PathBuf>>>,
    /// Commands to put in PhotoCraft's row while its next tool lists are read.
    during_start: Arc<Mutex<Vec<&'static str>>>,
}

impl Launcher {
    fn new() -> Self {
        let rows = vec![
            entry("photocraft", "PhotoCraft"),
            entry("wordcraft", "WordCraft"),
        ];
        Launcher {
            rows: Arc::new(Mutex::new(Ok(rows))),
            starts: Arc::default(),
            during_start: Arc::default(),
        }
    }

    /// Changes PhotoCraft's row, as the launcher does when it moves the app.
    fn move_photocraft(&self, command: &str) {
        self.rows.lock().unwrap().as_mut().unwrap()[0].command = PathBuf::from(command);
    }

    fn hub(&self) -> Hub {
        let (me, list) = (self.clone(), self.rows.clone());
        let rows = list.lock().unwrap().clone().unwrap();
        let connect = move |app: &AppEntry| {
            me.starts.lock().unwrap().push(app.command.clone());
            let (me, command) = (me.clone(), app.command.clone());
            Ok(fake(move |m, req| {
                let r = match m {
                    "tools/list" => {
                        if let Some(next) = me.during_start.lock().unwrap().pop() {
                            me.move_photocraft(next);
                        }
                        json!({"tools": [{"name": "where"}]})
                    }
                    "tools/call" => json!({"content": [{"type": "text", "text": command}]}),
                    _ => return None,
                };
                Some(vec![
                    json!({"jsonrpc": "2.0", "id": req["id"], "result": r}).to_string(),
                ])
            }))
        };
        Hub::with_connector(rows, vec![], Box::new(connect))
            .with_list(Box::new(move || list.lock().unwrap().clone().map(Some)))
    }

    fn starts(&self) -> Vec<PathBuf> {
        self.starts.lock().unwrap().clone()
    }
}

fn ask(h: &Hub, app: &str) -> Result<Value, String> {
    h.call_tool(app, "where", json!({}), Duration::from_secs(5))
        .map(|r| r["content"][0]["text"].clone())
}

/// A server started from the old row is stopped, and the next call runs the new program.
#[test]
fn an_app_whose_command_changes_runs_the_new_program() {
    let l = Launcher::new();
    let h = l.hub();
    assert_eq!(ask(&h, "photocraft").unwrap(), "/fake");
    l.move_photocraft("/moved");
    assert_eq!(ask(&h, "photocraft").unwrap(), "/moved");
    assert_eq!(ask(&h, "photocraft").unwrap(), "/moved");
    assert_eq!(l.starts(), ["/fake", "/moved"].map(PathBuf::from));
}

/// A call that waited for the app while its row changed runs the new program too: it asks the
/// list again once the connection is its own.
#[test]
fn a_call_that_waited_while_the_command_changed_runs_the_new_program() {
    let l = Launcher::new();
    let h = l.hub();
    ask(&h, "photocraft").unwrap();
    l.move_photocraft("/moved");
    // Past the first check, as a queued call is.
    h.with_conn(0, |_, _| Ok(())).unwrap();
    assert_eq!(l.starts(), ["/fake", "/moved"].map(PathBuf::from));
}

/// An app that changes while it starts is not called: the program that started is the old one.
#[test]
fn an_app_that_changes_while_it_starts_is_not_called() {
    let l = Launcher::new();
    let h = l.hub();
    l.during_start.lock().unwrap().push("/moved");
    let e = ask(&h, "photocraft").unwrap_err();
    assert!(e.contains("try again"), "{e}");
    assert!(lock(&h.slots[0].conn).is_none(), "the old one is stopped");
    assert_eq!(ask(&h, "photocraft").unwrap(), "/moved");
}

/// A request about one app stops the idle server of another whose row changed or that was taken
/// off the list, so none is left running for as long as the agent uses the gateway.
#[test]
fn a_request_about_another_app_stops_an_outdated_server() {
    let l = Launcher::new();
    let h = l.hub();
    let describe = json!({"app": "wordcraft", "tool": "where"});
    let changes: [fn(&Launcher); 2] = [
        |l| l.move_photocraft("/moved"),
        |l| drop(l.rows.lock().unwrap().as_mut().unwrap().remove(0)),
    ];
    for change in changes {
        ask(&h, "photocraft").unwrap();
        assert!(lock(&h.slots[0].conn).is_some());
        change(&l);
        let r = tools::call(&h, DESCRIBE_TOOL, &describe).unwrap();
        assert_eq!(r.get("isError"), None, "{r}");
        assert!(lock(&h.slots[0].conn).is_none(), "its server is stopped");
        assert!(lock(&h.slots[1].conn).is_some(), "the other one is not");
    }
}

/// A list that can't be read offers nothing, and says so: the app was not taken off it, and
/// agents were not turned off.
#[test]
fn a_list_that_cant_be_read_is_not_reported_as_a_removed_app() {
    let l = Launcher::new();
    let h = l.hub();
    ask(&h, "photocraft").unwrap();
    *l.rows.lock().unwrap() = Err("broken".into());
    for e in [
        ask(&h, "photocraft").unwrap_err(),
        h.with_conn(0, |_, _| Ok(())).unwrap_err(),
        h.check_switch().unwrap_err(),
    ] {
        assert!(e.contains("can't be read (broken)"), "{e}");
    }
    assert!(lock(&h.slots[0].conn).is_none(), "its server is stopped");
    let apps = tools::call(&h, LIST_APPS, &json!({})).unwrap();
    assert_eq!(apps["isError"], true, "an error, not an empty list");
}
