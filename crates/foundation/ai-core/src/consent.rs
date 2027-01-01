//! Consent: what leaves the machine, and whether the user agreed to it.
//!
//! Before a job goes to a remote connection the app shows a [`Disclosure`]: which inputs are
//! sent (by kind and size, never contents) and which parameter names ride along. Agreement is
//! recorded in a [`ConsentLedger`] per app, connection, destination and capability, for the kinds
//! of data it named, and optionally until a time. A configured connection never authorises an app
//! by itself: pointing a connection at a different host, asking for a different capability or
//! letting a timed agreement lapse all ask again. Each kind of data lapses on its own: renewing
//! text does not renew an image permission that has run out. Records saved before capabilities
//! were scoped cover nothing, so they ask once more.
//!
//! What a tool answered in a conversation ([`crate::chat`]) needs a yes that named it. The person
//! typed the prompt and saw it; what a tool read on the model's behalf they may never have seen,
//! so a yes to sending text does not cover it. Do not fold it into [`PayloadKind::Text`]: every
//! agreement already saved for text would then cover it without anyone being asked.
//!
//! The clock is the caller's (unix seconds). Local
//! disclosures never need consent, except two that are planned as remote: a connection that
//! sends a key over plain http (see [`Disclosure::locality_for`]), and a local workflow with
//! steps not known to stay local, which names those steps so an agreement must name them too.
//! The disclosure names exactly what this app sends, which is why consent stays in the app even
//! when the key came from the launcher.

use serde::{Deserialize, Serialize};

use crate::capability::CapabilityId;
use crate::connection::{Connection, Locality};
use crate::endpoint::Endpoint;
use crate::ids::{AppId, ConnectionId};
use crate::model::InputRole;
use crate::payload::PayloadKind;
use crate::request::Request;

/// One thing a request sends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisclosureItem {
    pub role: InputRole,
    pub kind: PayloadKind,
    pub bytes: Option<u64>,
}

/// What a request will send to a connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disclosure {
    pub app: AppId,
    pub connection: ConnectionId,
    /// What the request asks the connection to do. Consent is given per capability.
    pub capability: CapabilityId,
    pub locality: Locality,
    /// `scheme://host[:port]`, or the route name when there is no endpoint.
    pub destination: String,
    pub items: Vec<DisclosureItem>,
    /// Parameter names only, never values.
    pub param_names: Vec<String>,
    /// Steps of a local workflow that are not known to keep data on this computer (an add-on
    /// can send what it is given anywhere). Agreement names these exactly: a record agreed for
    /// other steps, or for none, does not cover them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unknown_steps: Vec<String>,
    /// The connection's saved key goes with the request, unencrypted, to an address on this
    /// computer (see [`Disclosure::sends_key_in_clear`]). Never the key itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub key_in_clear: bool,
}

impl Disclosure {
    /// Where a request on `connection` goes: `scheme://host[:port]` of its endpoint, or the route
    /// name when it has none. Consent and request history both record this value.
    pub fn destination_for(connection: &Connection) -> String {
        connection
            .endpoint
            .as_deref()
            .and_then(|e| Endpoint::parse(e).ok())
            .map(|e| e.fingerprint())
            .unwrap_or_else(|| connection.provider.clone())
    }

    /// Where a request on `connection` may end up. A key sent over plain http to an address on
    /// this computer goes to whichever program holds that port, and on a computer shared by
    /// several accounts that can be another person's program. Nothing here can tell whose it
    /// is, so such a request counts as leaving this computer and is asked about first. Over
    /// https, or with no key, the connection's own locality stands.
    pub fn locality_for(connection: &Connection) -> Locality {
        if Self::sends_key_in_clear(connection) {
            Locality::Remote
        } else {
            connection.locality
        }
    }

    /// Whether a request on `connection` sends its saved key over plain http, which only an
    /// address on this computer may use. Whichever program holds that port reads the key.
    pub fn sends_key_in_clear(connection: &Connection) -> bool {
        connection.auth.secret_ref().is_some()
            && connection
                .endpoint
                .as_deref()
                .and_then(|e| Endpoint::parse(e).ok())
                .is_some_and(|e| !e.https)
    }

    /// What `request` on `connection` would send for `app`, as the consent screen shows it.
    pub fn for_request(app: &AppId, connection: &Connection, request: &Request) -> Self {
        let destination = Self::destination_for(connection);
        Self {
            app: app.clone(),
            connection: connection.id.clone(),
            capability: request.capability.clone(),
            locality: Self::locality_for(connection),
            key_in_clear: Self::sends_key_in_clear(connection),
            destination,
            items: request
                .inputs
                .iter()
                .map(|i| DisclosureItem {
                    role: i.role.clone(),
                    kind: i.payload.kind(),
                    bytes: i.payload.size_hint(),
                })
                .collect(),
            param_names: request.params.keys().cloned().collect(),
            unknown_steps: Vec::new(),
        }
    }

    /// The distinct kinds of data this request sends.
    pub fn kinds(&self) -> Vec<PayloadKind> {
        let mut kinds: Vec<PayloadKind> = self.items.iter().map(|i| i.kind).collect();
        kinds.sort();
        kinds.dedup();
        kinds
    }

    /// Whether what a tool answered goes too. Such a request needs a yes that named it.
    pub fn sends_tool_results(&self) -> bool {
        self.items.iter().any(|i| i.role == InputRole::ToolResult)
    }
}

/// One saved agreement: the kinds of data and workflow steps it covers, all lapsing together.
/// Agreeing to a kind again moves it out of records for the same step set with a different expiry,
/// so renewing one kind or step set never changes another's agreement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsentRecord {
    pub app: AppId,
    pub connection: ConnectionId,
    /// The destination agreed to. A different destination needs fresh consent.
    pub destination: String,
    /// The capability agreed to. A record from before consent was scoped to a capability has
    /// none and covers nothing, so the person is asked once more.
    #[serde(default)]
    pub capability: Option<CapabilityId>,
    pub kinds: Vec<PayloadKind>,
    /// Unix seconds. The agreement holds while the clock is before this; `None` holds until
    /// revoked.
    #[serde(default)]
    pub expires_at: Option<u64>,
    /// The workflow steps agreed to, by name (see [`Disclosure::unknown_steps`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unknown_steps: Vec<String>,
    /// Whether the person was told that tool results go too (see
    /// [`Disclosure::sends_tool_results`]). A record saved before this was asked says no.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tool_results: bool,
}

impl ConsentRecord {
    /// Same app, connection, destination and capability, and every unknown step the disclosure
    /// names, and its tool results, were agreed to. A record with no capability (from before consent was scoped to one)
    /// matches nothing.
    fn covers(&self, d: &Disclosure) -> bool {
        self.app == d.app
            && self.connection == d.connection
            && self.destination == d.destination
            && self.capability.as_ref() == Some(&d.capability)
            && d.unknown_steps
                .iter()
                .all(|s| self.unknown_steps.contains(s))
            && (self.tool_results || !d.sends_tool_results())
    }

    /// The same agreement as `d` would make: same app, connection, destination, capability,
    /// exactly the same step set, regardless of order or duplicate names, and tool results in both
    /// or neither. A new grant changes only such a record; widening another would authorise kinds
    /// never agreed for those steps or results.
    fn same_scope(&self, d: &Disclosure) -> bool {
        self.covers(d)
            && self.tool_results == d.sends_tool_results()
            && self
                .unknown_steps
                .iter()
                .all(|s| d.unknown_steps.contains(s))
    }
}

/// An app's saved agreements.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsentLedger {
    #[serde(default)]
    pub records: Vec<ConsentRecord>,
}

impl ConsentLedger {
    /// True when the user must be asked before this disclosure is sent. `now` is unix seconds;
    /// the model crate has no clock, so the caller supplies it. An agreement covers one app, one
    /// connection, one destination and one capability, for the kinds of data it named, and for
    /// tool results only if it named them, until it lapses.
    pub fn needs_consent(&self, d: &Disclosure, now: u64) -> bool {
        if d.locality == Locality::Local {
            return false;
        }
        d.kinds().iter().any(|k| {
            !self
                .records
                .iter()
                .any(|r| r.covers(d) && r.expires_at.is_none_or(|t| now < t) && r.kinds.contains(k))
        })
    }

    /// Records agreement that holds until revoked.
    pub fn grant(&mut self, d: &Disclosure) {
        self.record(d, None);
    }

    /// Like [`grant`](Self::grant), but the agreement lapses at `expires_at` (unix seconds).
    pub fn grant_until(&mut self, d: &Disclosure, expires_at: u64) {
        self.record(d, Some(expires_at));
    }

    /// Records the kinds in `d` with the given expiry for the same app, connection, destination,
    /// capability, exact workflow-step set and use of tool results. The latest agreement sets the
    /// expiry of the kinds it names; every other agreement keeps its own.
    fn record(&mut self, d: &Disclosure, expires_at: Option<u64>) {
        let kinds = d.kinds();
        for r in self
            .records
            .iter_mut()
            .filter(|r| r.same_scope(d) && r.expires_at != expires_at)
        {
            r.kinds.retain(|k| !kinds.contains(k));
        }
        self.records.retain(|r| !r.kinds.is_empty());
        if let Some(r) = self
            .records
            .iter_mut()
            .find(|r| r.same_scope(d) && r.expires_at == expires_at)
        {
            for k in kinds {
                if !r.kinds.contains(&k) {
                    r.kinds.push(k);
                }
            }
            r.kinds.sort();
            r.expires_at = expires_at;
        } else {
            self.records.push(ConsentRecord {
                app: d.app.clone(),
                connection: d.connection.clone(),
                destination: d.destination.clone(),
                capability: Some(d.capability.clone()),
                kinds,
                expires_at,
                unknown_steps: d.unknown_steps.clone(),
                tool_results: d.sends_tool_results(),
            });
        }
    }

    pub fn revoke(&mut self, app: &AppId, connection: &ConnectionId) {
        self.records
            .retain(|r| !(&r.app == app && &r.connection == connection));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capability::CapabilityId;
    use crate::connection::fixtures::{local, remote};
    use crate::payload::Payload;

    fn app() -> AppId {
        AppId::new("photocraft").unwrap()
    }

    fn req() -> Request {
        Request::new(CapabilityId::parse("image.inpaint").unwrap())
            .with_input(
                InputRole::Source,
                Payload::inline("image/png", vec![0; 10]).unwrap(),
            )
            .with_input(InputRole::Prompt, Payload::text("a cat"))
            .with_param("seed", 7.into())
    }

    #[test]
    fn disclosure_lists_kinds_sizes_and_param_names_not_contents() {
        let d = Disclosure::for_request(&app(), &remote("a"), &req());
        assert_eq!(d.destination, "https://api.example.com");
        assert_eq!(d.kinds(), vec![PayloadKind::Text, PayloadKind::Image]);
        assert_eq!(d.items.first().and_then(|i| i.bytes), Some(10));
        assert_eq!(d.param_names, vec!["seed".to_string()]);
        let json = serde_json::to_string(&d).unwrap();
        assert!(!json.contains("a cat"));
    }

    #[test]
    fn local_connections_never_ask() {
        let d = Disclosure::for_request(&app(), &local("a"), &req());
        assert!(!ConsentLedger::default().needs_consent(&d, 0));
    }

    #[test]
    fn remote_asks_until_granted_then_stops() {
        let d = Disclosure::for_request(&app(), &remote("a"), &req());
        let mut ledger = ConsentLedger::default();
        assert!(ledger.needs_consent(&d, 0));
        ledger.grant(&d);
        assert!(!ledger.needs_consent(&d, 0));
    }

    #[test]
    fn a_new_kind_of_data_asks_again() {
        let mut ledger = ConsentLedger::default();
        ledger.grant(&Disclosure::for_request(&app(), &remote("a"), &req()));
        let with_video = req().with_input(
            InputRole::Context,
            Payload::handle("file:///v.mp4", "video/mp4", Some(5)).unwrap(),
        );
        let d = Disclosure::for_request(&app(), &remote("a"), &with_video);
        assert!(ledger.needs_consent(&d, 0));
        ledger.grant(&d);
        assert!(!ledger.needs_consent(&d, 0));
        assert_eq!(ledger.records.len(), 1);
    }

    #[test]
    fn changing_the_host_invalidates_consent() {
        let mut ledger = ConsentLedger::default();
        ledger.grant(&Disclosure::for_request(&app(), &remote("a"), &req()));
        let mut moved = remote("a");
        moved.endpoint = Some("https://other.example.org".into());
        assert!(ledger.needs_consent(&Disclosure::for_request(&app(), &moved, &req()), 0));
    }

    #[test]
    fn consent_is_per_app_and_revocable() {
        let mut ledger = ConsentLedger::default();
        let d = Disclosure::for_request(&app(), &remote("a"), &req());
        ledger.grant(&d);
        let other =
            Disclosure::for_request(&AppId::new("wordcraft").unwrap(), &remote("a"), &req());
        assert!(ledger.needs_consent(&other, 0));
        ledger.revoke(&app(), &remote("a").id);
        assert!(ledger.needs_consent(&d, 0));
    }

    fn upscale_req() -> Request {
        Request::new(CapabilityId::parse("image.upscale").unwrap()).with_input(
            InputRole::Source,
            Payload::inline("image/png", vec![0; 10]).unwrap(),
        )
    }

    fn disclosure_for(r: &Request) -> Disclosure {
        Disclosure::for_request(&app(), &remote("a"), r)
    }

    #[test]
    fn disclosure_names_the_capability() {
        assert_eq!(
            disclosure_for(&req()).capability,
            CapabilityId::parse("image.inpaint").unwrap()
        );
    }

    #[test]
    fn consent_for_one_capability_does_not_cover_another() {
        let mut ledger = ConsentLedger::default();
        ledger.grant(&disclosure_for(&req()));
        let other = disclosure_for(&upscale_req());
        assert!(ledger.needs_consent(&other, 0));
        ledger.grant(&other);
        assert!(!ledger.needs_consent(&other, 0));
        assert!(!ledger.needs_consent(&disclosure_for(&req()), 0));
        assert_eq!(ledger.records.len(), 2);
    }

    #[test]
    fn a_timed_agreement_lapses_at_its_expiry() {
        let d = disclosure_for(&req());
        let mut ledger = ConsentLedger::default();
        ledger.grant_until(&d, 1_000);
        assert!(!ledger.needs_consent(&d, 0));
        assert!(!ledger.needs_consent(&d, 999));
        assert!(ledger.needs_consent(&d, 1_000));
        assert!(ledger.needs_consent(&d, 5_000));
    }

    #[test]
    fn an_open_agreement_never_lapses() {
        let d = disclosure_for(&req());
        let mut ledger = ConsentLedger::default();
        ledger.grant(&d);
        assert!(!ledger.needs_consent(&d, u64::MAX));
    }

    #[test]
    fn agreeing_again_after_it_lapsed_renews_it() {
        let d = disclosure_for(&req());
        let mut ledger = ConsentLedger::default();
        ledger.grant_until(&d, 1_000);
        assert!(ledger.needs_consent(&d, 2_000));
        ledger.grant_until(&d, 3_000);
        assert!(!ledger.needs_consent(&d, 2_000));
        assert!(ledger.needs_consent(&d, 3_000));
        assert_eq!(ledger.records.len(), 1);
    }

    #[test]
    fn the_latest_agreement_sets_the_expiry_for_that_capability() {
        let d = disclosure_for(&req());
        let mut ledger = ConsentLedger::default();
        ledger.grant(&d);
        ledger.grant_until(&d, 1_000);
        assert!(ledger.needs_consent(&d, 1_000));
        ledger.grant(&d);
        assert!(!ledger.needs_consent(&d, u64::MAX));
    }

    #[test]
    fn a_timed_agreement_for_one_capability_leaves_another_open() {
        let mut ledger = ConsentLedger::default();
        ledger.grant(&disclosure_for(&req()));
        ledger.grant_until(&disclosure_for(&upscale_req()), 1_000);
        assert!(!ledger.needs_consent(&disclosure_for(&req()), 5_000));
        assert!(ledger.needs_consent(&disclosure_for(&upscale_req()), 5_000));
    }

    fn text_only_req() -> Request {
        Request::new(CapabilityId::parse("image.inpaint").unwrap())
            .with_input(InputRole::Prompt, Payload::text("a cat"))
    }

    #[test]
    fn renewing_text_does_not_renew_an_expired_image_permission() {
        let mut ledger = ConsentLedger::default();
        ledger.grant_until(&disclosure_for(&req()), 1_000);
        let text = disclosure_for(&text_only_req());
        assert!(ledger.needs_consent(&text, 2_000));
        ledger.grant_until(&text, 5_000);
        assert!(!ledger.needs_consent(&text, 2_000));
        assert!(
            ledger.needs_consent(&disclosure_for(&req()), 2_000),
            "image consent lapsed at 1000 and was not renewed"
        );
    }

    #[test]
    fn renewing_one_kind_leaves_the_others_on_their_own_expiry() {
        let mut ledger = ConsentLedger::default();
        ledger.grant_until(&disclosure_for(&req()), 1_000);
        ledger.grant(&disclosure_for(&text_only_req()));
        let both = disclosure_for(&req());
        assert!(!ledger.needs_consent(&both, 999));
        assert!(ledger.needs_consent(&both, 1_000));
        assert!(!ledger.needs_consent(&disclosure_for(&text_only_req()), u64::MAX));
    }

    #[test]
    fn a_record_from_before_scoping_loads_but_covers_nothing() {
        let old = r#"{"records":[{"app":"photocraft","connection":"a","destination":"https://api.example.com","kinds":["text","image"]}]}"#;
        let ledger: ConsentLedger = serde_json::from_str(old).unwrap();
        assert_eq!(ledger.records.len(), 1);
        assert_eq!(ledger.records[0].capability, None);
        assert_eq!(ledger.records[0].expires_at, None);
        assert!(ledger.needs_consent(&disclosure_for(&req()), 0));
    }

    #[test]
    fn the_capability_and_expiry_survive_a_save() {
        let mut ledger = ConsentLedger::default();
        ledger.grant_until(&disclosure_for(&req()), 1_000);
        let back: ConsentLedger =
            serde_json::from_str(&serde_json::to_string(&ledger).unwrap()).unwrap();
        assert_eq!(back, ledger);
        assert_eq!(back.records[0].expires_at, Some(1_000));
    }
}
