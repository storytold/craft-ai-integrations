//! The person's consent, asked again for as long as the gateway runs.
//!
//! The launcher's app list is the consent, and the gateway outlives any one version of it: a
//! client keeps it running for days. So the list is read again before an app is listed, searched,
//! started or called, and an app is used only from the row the list holds *now*. A server that was
//! started from another row (the app was taken off, or its command, arguments or name changed) is
//! stopped, so an old program is neither kept nor started again
//! (storytold/craft-ai-integrations#208).
//!
//! One read answers for the switch, the app and its row together. Asking them apart would read the
//! file several times and could mix two versions of it in one answer.

use std::sync::Arc;

use serde_json::Value;

use super::registry::AppEntry;
use super::{Hub, SWITCHED_OFF, Slot, lock};

/// Reads the launcher's app list as it is now: `Ok(None)` while agents are turned off
/// ([`super::registry::current`]).
pub type List = dyn Fn() -> Result<Option<Vec<AppEntry>>, String> + Send + Sync;

/// The rows the list holds now, or what an agent is told when there is no list to go by.
pub(super) type Rows = Result<Vec<AppEntry>, String>;

/// An app's tools, shared with whoever reads them.
type ToolRows = Arc<Vec<Value>>;

/// `app`'s row in `rows`, or what an agent is told when it has none.
pub(super) fn row(rows: &Rows, app: &AppEntry) -> Result<AppEntry, String> {
    let rows = rows.as_ref().map_err(Clone::clone)?;
    rows.iter()
        .find(|r| r.id == app.id)
        .cloned()
        .ok_or_else(|| {
            format!(
                "{} is no longer available to AI agents: the ArtCraft Launcher's list does not name it any more",
                app.name
            )
        })
}

/// What an agent is told when an app's row changed between its start and the call.
pub(super) fn changed(name: &str) -> String {
    format!("{name} was changed in the ArtCraft Launcher's list while it started; try again")
}

/// What an agent that only looks is told while a changed app's old program finishes a call.
fn busy_with_old(name: &str) -> String {
    format!(
        "{name} was changed in the ArtCraft Launcher's list and still finishes a call from before; try again when that call has ended"
    )
}

impl Slot {
    /// Whether the app's server was started from another row than `now` (`None`: the list does
    /// not offer the app). An app that was not started has nothing to stop.
    pub(super) fn outdated(&self, now: Option<&AppEntry>) -> bool {
        lock(&self.row)
            .as_ref()
            .is_some_and(|started| Some(started) != now)
    }

    /// The tools read from the server that was started from `row`. A changed app that is busy
    /// keeps its old server until the call ends, and that server's tools are not the new one's.
    pub(super) fn tools_of(&self, row: &AppEntry) -> Option<ToolRows> {
        // Held while the row is compared: `close` forgets the tools before the row, so known
        // tools always come from the row that is stored with them.
        let tools = lock(&self.tools);
        tools
            .as_ref()
            .filter(|_| !self.outdated(Some(row)))
            .map(Arc::clone)
    }
}

impl Hub {
    /// Read the list. No list (agents are turned off) and a list that can't be read both offer
    /// nothing, and each says which it is.
    pub(super) fn rows(&self) -> Rows {
        match (self.list)() {
            Ok(Some(rows)) => Ok(rows),
            Ok(None) => Err(SWITCHED_OFF.into()),
            Err(e) => Err(format!(
                "no Craft app is available to AI agents: the ArtCraft Launcher's app list can't be read ({e})"
            )),
        }
    }

    /// Read the list and stop every app server it does not stand behind any more, at once or when
    /// whoever holds it lets go ([`Slot::stop_soon`]), without waiting. Every request to the
    /// gateway comes through here, so whatever it asks for, no such server outlives it.
    pub(super) fn settle(&self) -> Rows {
        let rows = self.rows();
        for (app, slot) in self.apps.iter().zip(&self.slots) {
            if slot.outdated(row(&rows, app).ok().as_ref()) {
                slot.stop_soon();
            }
        }
        rows
    }

    /// `Err` while a call holds the server that was started from another row than `row`. Looking
    /// at the tools never waits for a call, and the old ones are not the answer.
    pub(super) fn not_busy_with_old(&self, i: usize, row: &AppEntry) -> Result<(), String> {
        let old = self.slots.get(i).is_some_and(|s| s.outdated(Some(row)));
        if old {
            Err(busy_with_old(&row.name))
        } else {
            Ok(())
        }
    }

    /// Whether the server in `slot` still runs from the row the list holds now.
    pub(super) fn stands(&self, app: &AppEntry, slot: &Slot) -> bool {
        !slot.outdated(row(&self.rows(), app).ok().as_ref())
    }

    /// `Err` while the person has turned agents off, or the list can't be read. Every app server
    /// this gateway started is stopped then ([`Self::settle`]), and so is the server of an app that
    /// was taken off the list or changed in it, without this answer waiting.
    pub fn check_switch(&self) -> Result<(), String> {
        self.settle().map(|_| ())
    }
}
