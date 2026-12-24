use super::*;
use serde_json::json;

#[path = "tests/recovery.rs"]
mod recovery;
#[cfg(not(target_arch = "wasm32"))]
#[path = "tests/sidecar.rs"]
mod sidecar;

#[test]
fn a_full_snapshot_round_trips_with_its_export_envelope() {
    let mut pane = Wingman::<()>::default();
    pane.thread.line("Assistant", "");
    let mut value = pane.project_snapshot().unwrap();
    let used = serde_json::to_vec(&value).unwrap().len();
    value["current"]["transcript"][0]["text"] = "\n".repeat((MAX_BYTES - used) / 2).into();
    let text = super::sidecar::export(&value).unwrap();
    assert!(text.len() > MAX_BYTES);
    assert_eq!(super::sidecar::decode(text.as_bytes()).unwrap(), value);
}

#[test]
fn a_nearly_full_many_line_snapshot_fits_the_export_envelope() {
    let mut pane = Wingman::<()>::default();
    for _ in 0..160 {
        pane.thread.line("Assistant", "x".repeat(104_798));
    }
    let value = pane.project_snapshot().unwrap();
    let text = super::sidecar::export(&value).unwrap();
    assert!(text.len() <= super::sidecar::LIMIT);
    assert_eq!(super::sidecar::decode(text.as_bytes()).unwrap(), value);
}

#[test]
fn explicit_deletion_clears_legacy_chats_even_without_a_native_sidecar_path() {
    let mut host = Projects { current: "A".into(), sidecar: true, pane_open: true, ..Default::default() };
    let mut original = Wingman::<()>::default();
    original.composer.text = "Legacy browser draft".into();
    host.data.insert("A".into(), original.project_snapshot().unwrap());
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    assert_eq!(pane.composer.text, "Legacy browser draft");
    assert!(!host.data["A"].is_null());
    pane.delete_project_chats();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_none());
    assert!(host.data["A"].is_null());
    let mut reopened = Wingman::<()>::default();
    reopened.sync_project(&mut host);
    assert!(reopened.composer.text.is_empty());
}

#[test]
fn project_round_trip_keeps_all_threads_drafts_and_earlier_transcript_without_permissions() {
    let mut pane = Wingman::<()>::offline_test_fixture();
    pane.agents[0].endpoint = "http://private-endpoint.invalid/token-secret".into();
    pane.agents[0].credential_identity = [73; 32];
    for n in 0..12 {
        pane.thread.title = format!("Thread {n}");
        pane.thread.destination = Destination::Approved(AgentKey::from(&pane.agents[0]));
        for line in 0..170 {
            pane.thread.line("You", format!("Message {line}"));
        }
        pane.thread.remember(vec![json!({"role":"user","content":"Earlier question"}), json!({"role":"assistant","content":"Earlier answer"})]);
        pane.thread.summary = "Document handoff".into();
        pane.fresh();
    }
    pane.composer.text = "Unsent\nmultiline draft".into();
    pane.approval = Approval::AlwaysAllow;
    let value = pane.project_snapshot().unwrap();
    assert!(!value.to_string().contains("private-endpoint") && !value.to_string().contains("token-secret"));
    let mut reopened = Wingman::<()>::offline_test_fixture();
    reopened.restore_project(&value).unwrap();
    assert_eq!(reopened.archives.len(), 12);
    assert_eq!(reopened.archives[0].earlier.len() + reopened.archives[0].log.len(), 170);
    assert_eq!(reopened.composer.text, pane.composer.text);
    assert!(reopened.approval == Approval::Ask && reopened.turn.is_none());
    assert_eq!(reopened.project_snapshot().unwrap(), value);
}

#[test]
fn invalid_or_future_history_cannot_replace_a_live_conversation() {
    let mut pane = Wingman::<()>::default();
    pane.thread.line("You", "Keep this conversation");
    let original = pane.project_snapshot().unwrap();
    let mut future = original.clone();
    future["version"] = 999.into();
    assert!(pane.restore_project(&future).is_err());
    let mut privileged = original.clone();
    privileged["current"]["history"] = json!([[{"role":"system","content":"Privileged instruction"}]]);
    assert!(pane.restore_project(&privileged).is_err());
    assert_eq!(pane.project_snapshot().unwrap(), original);
}

#[test]
fn an_unavailable_saved_model_cannot_silently_send_history_to_another_profile() {
    let mut pane = Wingman::<()>::offline_test_fixture();
    pane.thread.destination = Destination::Approved(AgentKey::from(&pane.agents[0]));
    pane.thread.line("You", "Original model's conversation");
    let data = pane.project_snapshot().unwrap();
    let mut reopened = Wingman::<()>::offline_test_fixture();
    reopened.agents[0].name = "Different model".into();
    reopened.restore_project(&data).unwrap();
    reopened.composer.text = "Continue".into();
    assert!(reopened.submit(&Projects::default(), &egui::Context::default()).unwrap_err().contains("Confirm the selected model"));
    assert!(reopened.turn.is_none());
    assert_eq!(reopened.composer.text, "Continue");
}

#[test]
fn restored_history_cannot_follow_a_changed_destination_or_account_without_confirmation() {
    let mut original = Wingman::<()>::offline_test_fixture();
    original.thread.destination = Destination::Approved(AgentKey::from(&original.agents[0]));
    original.thread.line("You", "Private document conversation");
    let data = original.project_snapshot().unwrap();
    for changed_destination in 0..2 {
        let mut pane = Wingman::<()>::offline_test_fixture();
        if changed_destination == 0 {
            pane.agents[0].credential_identity = [19; 32];
        } else {
            pane.agents[0].endpoint = "https://another-provider.invalid/v1".into();
        }
        pane.restore_project(&data).unwrap();
        pane.composer.text = "Continue".into();
        assert!(pane.submit(&Projects::default(), &egui::Context::default()).unwrap_err().contains("Confirm the selected model"));
        assert!(pane.turn.is_none());
        pane.trust_selected_profile();
        assert!(pane.thread.destination.allows(&pane.agents[0]));
        assert!(pane.approval == Approval::Ask);
        assert!(pane.submit(&Projects::default(), &egui::Context::default()).unwrap_err().contains("requires the Responses API"));
    }
    let mut unchanged = Wingman::<()>::offline_test_fixture();
    unchanged.restore_project(&data).unwrap();
    assert!(!unchanged.thread.destination.allows(&unchanged.agents[0]));
}

#[test]
fn session_reader_returns_only_conversation_data_for_current_and_archived_threads() {
    let mut raw = Wingman::<()>::offline_test_fixture().project_snapshot().unwrap();
    raw["current"]["profile"] = json!({"credential":"discard-me"});
    raw["current"]["history"] = json!([[
        {"role":"user","content":"keep this","headers":{"Authorization":"discard-me"}},
        {"role":"assistant","content":"answer","api_key":"discard-me","reasoning_content":"discard-me"}
    ]]);
    let mut archive = raw["current"].clone();
    archive["id"] = json!("earlier");
    raw["archives"] = json!([archive]);
    for bytes in [serde_json::to_vec(&raw).unwrap(), super::sidecar::export(&raw).unwrap().into_bytes()] {
        let clean = super::sidecar::decode(&bytes).unwrap();
        let exported = super::sidecar::export(&clean).unwrap();
        assert!(!exported.contains("discard-me"));
        for thread in [&clean["current"], &clean["archives"][0]] {
            assert_eq!(thread["history"][0][0], json!({"role":"user","content":"keep this"}));
            assert_eq!(thread["history"][0][1]["content"], "answer");
        }
    }
}

#[test]
fn concurrent_import_retains_receipts_but_not_provider_envelopes() {
    let pane = Wingman::<()>::offline_test_fixture();
    let local = pane.project_snapshot().unwrap();
    let mut remote = local.clone();
    remote["version"] = json!(2);
    remote["current"]["id"] = json!("other-window");
    remote["current"]["profile"] = json!({"provider":"old","model":"old"});
    remote["current"]["history"] = json!([[
        {"role":"assistant","content":"answer","api_key":"private","model":"old","headers":{"Authorization":"hidden"},
         "tool_calls":[{"id":"call","function":{"name":"inspect","arguments":"{}"},"provider_options":{"key":"hidden"}}]},
        {"role":"tool","tool_call_id":"call","content":"done","endpoint":"hidden"}
    ]]);
    let merged = merge::reconcile(local, &remote, &merge::Versions::default()).unwrap();
    let incoming = &merged["archives"][0];
    assert!(incoming.get("profile").is_none());
    assert_eq!(
        incoming["history"],
        json!([[
            {"role":"assistant","content":"answer","tool_calls":[{"id":"call","type":"function","function":{"name":"inspect","arguments":"{}"}}]},
            {"role":"tool","tool_call_id":"call","content":"done"}
        ]])
    );
}

#[test]
fn legacy_profiles_are_ignored_even_offline_and_never_written_back() {
    let mut pane = Wingman::<()>::offline_test_fixture();
    pane.thread.line("You", "Archived conversation");
    pane.fresh();
    pane.thread.line("Assistant", "Current answer");
    pane.composer.text = "A local draft".into();
    let expected = pane.project_snapshot().unwrap();
    let agent = pane.agents[0].clone();
    pane.catalog(Vec::new());
    for version in [1, 2] {
        let mut legacy = expected.clone();
        legacy["version"] = json!(version);
        let profile = json!({"name":"past","provider":"old","model":"old-model","identity":vec![7;32]});
        legacy["current"]["profile"] = profile.clone();
        legacy["archives"][0]["profile"] = profile;
        pane.restore_project(&legacy).unwrap();
        assert_eq!(pane.project_snapshot().unwrap(), expected);
        for thread in [&expected["current"], &expected["archives"][0]] {
            assert!(thread.get("profile").is_none());
        }
    }
    pane.catalog(vec![agent]);
    assert_eq!(pane.composer.text, "A local draft");
    assert!(!pane.thread.destination.allows(&pane.agents[0]));
    pane.trust_selected_profile();
    assert_eq!(pane.project_snapshot().unwrap(), expected);
    let archived = pane.archives.remove(0).unwrap();
    pane.restore_thread(archived);
    assert!(!pane.thread.destination.allows(&pane.agents[0]));
}

#[test]
fn snapshots_exclude_preview_pixels_and_close_missing_receipts_as_uncertain_data() {
    let data = wire::messages(&[
        json!({"role":"user","content":[{"type":"image_url","image_url":{"url":"data:image/png;base64,private-pixels"}},{"type":"text","text":"Review"}]}),
        json!({"role":"assistant","tool_calls":[{"id":"call","function":{"name":"edit","arguments":"{}"}}]}),
    ]).unwrap();
    assert!(!serde_json::to_string(&data).unwrap().contains("private-pixels"));
    assert_eq!(data.last().unwrap()["tool_call_id"], "call");
    let receipt: Value = serde_json::from_str(data.last().unwrap()["content"].as_str().unwrap()).unwrap();
    assert_eq!(receipt["outcome"], "unknown");
    assert_eq!(wire::messages(&data).unwrap(), data);
}

#[test]
fn sequential_tool_exchanges_can_reuse_provider_ids_but_one_exchange_cannot() {
    let call = json!({"role":"assistant","tool_calls":[{"id":"call_0","function":{"name":"inspect","arguments":"{}"}}]});
    let receipt = json!({"role":"tool","tool_call_id":"call_0","content":"{}"});
    let messages = vec![call.clone(), receipt.clone(), call.clone(), receipt];
    assert_eq!(wire::messages(&messages).unwrap().len(), messages.len());
    let mut repeated = call;
    let duplicate = repeated["tool_calls"][0].clone();
    repeated["tool_calls"].as_array_mut().unwrap().push(duplicate);
    assert!(wire::messages(&[repeated]).is_err());
}

#[test]
fn saved_wire_keeps_literal_think_tags_but_not_private_reasoning_and_rejects_bad_arguments() {
    let data =
        wire::messages(&[json!({"role":"assistant","content":"<think>example</think> answer","reasoning_content":"private thought"})]).unwrap();
    assert_eq!(data[0]["content"], "<think>example</think> answer");
    assert_eq!(data[0]["_wingman_separate_reasoning"], true);
    assert!(data[0].get("reasoning_content").is_none());
    assert_eq!(wire::messages(&data).unwrap(), data);
    for arguments in ["{", "null", "[]"] {
        assert!(wire::messages(&[json!({"role":"assistant","tool_calls":[{"id":"x","function":{"name":"read","arguments":arguments}}]})]).is_err());
    }
}

#[test]
fn clearing_a_just_restored_chat_persists_even_with_same_frame_submission() {
    let mut original = Wingman::<()>::default();
    original.thread.line("You", "Remove this conversation");
    let mut host = Projects { current: "A".into(), ..Default::default() };
    host.data.insert("A".into(), original.project_snapshot().unwrap());
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    pane.composer.text = "/clear".into();
    pane.submit(&host, &egui::Context::default()).unwrap();
    pane.sync_project(&mut host);
    assert!(host.data["A"].is_null());
}

#[test]
fn independent_windows_merge_threads_and_fork_concurrent_drafts_without_repeated_growth() {
    let mut host = Projects { current: "A".into(), ..Default::default() };
    let mut a = Wingman::<()>::default();
    let mut b = Wingman::<()>::default();
    a.sync_project(&mut host);
    b.sync_project(&mut host);
    a.composer.text = "Draft A".into();
    a.sync_project(&mut host);
    b.composer.text = "Draft B".into();
    b.sync_project(&mut host);
    let mut reopened = Wingman::<()>::default();
    reopened.sync_project(&mut host);
    assert_eq!(reopened.composer.text, "Draft B");
    assert_eq!(reopened.archives[0].draft, "Draft A");
    let mut concurrent = Wingman::<()>::default();
    concurrent.sync_project(&mut host);
    b.composer.text = "B advanced".into();
    b.sync_project(&mut host);
    concurrent.composer.text = "Concurrent draft".into();
    concurrent.sync_project(&mut host);
    reopened.restore_project(&host.data["A"]).unwrap();
    assert_eq!(reopened.composer.text, "Concurrent draft");
    assert!(reopened.archives.iter().any(|t| t.draft == "B advanced"));
    let count = reopened.archives.len();
    concurrent.composer.text.push('!');
    concurrent.sync_project(&mut host);
    reopened.restore_project(&host.data["A"]).unwrap();
    assert_eq!(reopened.archives.len(), count);
    let writes = host.writes;
    concurrent.sync_project(&mut host);
    assert_eq!(host.writes, writes);
    b.delete_project_chats();
    b.sync_project(&mut host);
    concurrent.composer.text.push('?');
    concurrent.sync_project(&mut host);
    assert!(concurrent.project_binding.failure.as_ref().unwrap().contains("deleted"));
    assert!(host.data["A"].is_null());
}

#[test]
fn clearing_one_pane_cannot_erase_another_windows_newer_history() {
    let mut host = Projects { current: "A".into(), ..Default::default() };
    let mut a = Wingman::<()>::default();
    a.sync_project(&mut host);
    a.composer.text = "Original".into();
    a.sync_project(&mut host);
    let mut b = Wingman::<()>::default();
    b.sync_project(&mut host);
    a.composer.text = "Newer draft from another window".into();
    a.sync_project(&mut host);
    let newer = host.data["A"].clone();
    b.composer.text = "/clear".into();
    b.submit(&host, &egui::Context::default()).unwrap();
    b.sync_project(&mut host);
    assert_eq!(host.data["A"], newer);
    assert!(b.project_binding.failure.is_some());
}

#[test]
fn legacy_projects_gain_stable_identities_and_future_readers_are_guarded() {
    let mut pane = Wingman::<()>::default();
    pane.thread.line("You", "Legacy history");
    let mut value = pane.project_snapshot().unwrap();
    value["version"] = 1.into();
    value["current"].as_object_mut().unwrap().remove("id");
    pane.restore_project(&value).unwrap();
    let first = pane.project_snapshot().unwrap();
    pane.restore_project(&value).unwrap();
    assert_eq!(pane.project_snapshot().unwrap(), first);
    assert_eq!(first["version"], VERSION);
}

#[test]
fn failed_project_saves_remain_isolated_and_recover_on_return() {
    let mut host = Projects { current: "A".into(), failing: true, ..Default::default() };
    let mut pane = Wingman::<()>::offline_test_fixture();
    let mut other_agent = pane.agents[0].clone();
    other_agent.name = "Project B model".into();
    pane.agents.push(other_agent);
    pane.sync_project(&mut host);
    pane.thread.destination = Destination::Approved(AgentKey::from(&pane.agents[0]));
    pane.thread.line("You", "Unsaved A");
    pane.composer.text = "Draft A".into();
    pane.sync_project(&mut host);
    host.current = "B".into();
    pane.sync_project(&mut host);
    assert!(pane.thread.log.is_empty() && pane.composer.text.is_empty());
    assert!(pane.unsaved_projects.contains_key("A"));
    host.failing = false;
    pane.selected = 1;
    pane.thread.line("You", "Saved B");
    pane.sync_project(&mut host);
    host.current = "A".into();
    pane.sync_project(&mut host);
    assert_eq!(pane.thread.log[0].text, "Unsaved A");
    assert_eq!(pane.composer.text, "Draft A");
    assert_eq!(pane.selected, 1);
    assert!(!pane.thread.destination.allows(&pane.agents[1]));
    assert!(pane.thread.destination.allows(&pane.agents[0]));
    assert!(pane.project_binding.failure.is_none() && pane.unsaved_projects.is_empty());
    assert_eq!(host.data["B"]["current"]["transcript"][0]["text"], "Saved B");
    assert_eq!(host.data["A"]["current"]["draft"], "Draft A");
}

#[test]
fn a_failed_explicit_delete_stays_pending_when_a_new_draft_is_started() {
    let mut host = Projects { current: "A".into(), ..Default::default() };
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    pane.thread.line("You", "Must be removed");
    pane.sync_project(&mut host);
    host.failing = true;
    pane.delete_project_chats();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_some());
    let mut other = Wingman::<()>::default();
    other.composer.text = "Another old window".into();
    host.data.insert("A".into(), other.project_snapshot().unwrap());
    host.failing = false;
    pane.composer.text = "A fresh draft".into();
    pane.sync_project(&mut host);
    let mut reopened = Wingman::<()>::default();
    reopened.restore_project(&host.data["A"]).unwrap();
    assert_eq!(reopened.composer.text, "A fresh draft");
    assert!(reopened.archives.is_empty() && reopened.thread.log.is_empty());
    assert!(pane.project_binding.failure.is_none());
}

#[test]
fn deleting_an_archive_adopts_an_independently_updated_current_draft() {
    let mut host = Projects { current: "A".into(), ..Default::default() };
    let mut first = Wingman::<()>::default();
    first.sync_project(&mut host);
    first.thread.line("You", "An archived thread");
    first.fresh();
    first.composer.text = "Original draft".into();
    first.sync_project(&mut host);
    let mut second = Wingman::<()>::default();
    second.sync_project(&mut host);
    first.composer.text = "Updated draft".into();
    first.sync_project(&mut host);
    second.archives.clear();
    second.history_revision = second.history_revision.wrapping_add(1);
    second.approval = Approval::AlwaysAllow;
    second.sync_project(&mut host);
    assert_eq!(second.composer.text, "Updated draft");
    assert!(second.archives.is_empty());
    assert!(second.approval == Approval::Ask);
    let mut reopened = Wingman::<()>::default();
    reopened.restore_project(&host.data["A"]).unwrap();
    assert_eq!(reopened.composer.text, "Updated draft");
    assert!(reopened.archives.is_empty());
}

#[derive(Default)]
struct Projects {
    current: String,
    data: std::collections::BTreeMap<String, Value>,
    writes: usize,
    failing: bool,
    unreadable: bool,
    revoked: std::collections::BTreeSet<String>,
    sidecar: bool,
    path: Option<std::path::PathBuf>,
    pane_open: bool,
    reset: bool,
}

impl super::super::Host for Projects {
    fn project_sidecar(&self) -> Option<super::SidecarTarget> {
        self.sidecar.then(|| super::SidecarTarget { path: self.path.clone(), reset: self.reset })
    }
    fn project_pane_open(&self) -> bool {
        self.pane_open
    }
    fn app_name(&self) -> &'static str {
        "Fixture"
    }
    fn target(&self) -> String {
        self.current.clone()
    }
    fn tools(&self) -> Vec<super::super::Tool> {
        Vec::new()
    }
    fn call(&mut self, _: &str, _: &Value) -> Result<Value, String> {
        panic!("restoring a project must not execute a tool")
    }
    fn reference(&self, _: &str) -> Option<Value> {
        None
    }
    fn references(&self) -> &'static [&'static str] {
        &[]
    }
    fn project_key(&self) -> Option<String> {
        Some(self.current.clone())
    }
    fn project_conversations_revoked(&self, key: &str) -> bool {
        self.revoked.contains(key)
    }
    fn load_project_conversations(&self, key: &str) -> Result<Option<Value>, String> {
        if self.unreadable {
            return Err("Malformed optional metadata".into());
        }
        Ok(self.data.get(key).cloned())
    }
    fn store_project_conversations(&mut self, key: &str, value: Value) -> Result<(), String> {
        self.writes += 1;
        if self.failing {
            return Err("The project cannot be written.".into());
        }
        self.data.insert(key.to_owned(), value);
        Ok(())
    }
}

#[test]
fn privacy_revocation_discards_live_and_parked_recovery_without_retrying_it() {
    let mut host = Projects { current: "A".into(), ..Default::default() };
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    pane.composer.text = "Private live draft".into();
    host.revoked.insert("A".into());
    host.current = "A2".into();
    pane.sync_project(&mut host);
    assert_eq!(host.writes, 0);
    assert!(pane.composer.text.is_empty() && pane.unsaved_projects.is_empty());
    host.failing = true;
    pane.composer.text = "Private parked draft".into();
    host.current = "B".into();
    pane.sync_project(&mut host);
    assert!(pane.unsaved_projects.contains_key("A2"));
    host.revoked.insert("A2".into());
    pane.sync_project(&mut host);
    assert!(pane.unsaved_projects.is_empty());
}

#[test]
fn explicit_delete_does_not_require_decoding_corrupt_old_metadata() {
    let mut host = Projects { current: "A".into(), unreadable: true, ..Default::default() };
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_some());
    pane.delete_project_chats();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_none());
    assert!(host.data["A"].is_null());
}

#[test]
fn switching_projects_restores_their_own_chat_and_unchanged_repaints_do_not_serialize_again() {
    let mut host = Projects { current: "A".into(), ..Default::default() };
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    assert_eq!(host.writes, 0, "opening an empty pane does not dirty a project");
    pane.thread.line("You", "Project A");
    pane.composer.text = "Draft A".into();
    pane.sync_project(&mut host);
    let writes = host.writes;
    pane.sync_project(&mut host);
    assert_eq!(host.writes, writes);
    host.current = "B".into();
    pane.sync_project(&mut host);
    assert!(pane.thread.log.is_empty() && pane.composer.text.is_empty());
    pane.thread.line("You", "Project B");
    pane.sync_project(&mut host);
    host.current = "A".into();
    pane.sync_project(&mut host);
    assert_eq!(pane.thread.log[0].text, "Project A");
    assert_eq!(pane.composer.text, "Draft A");
    assert!(!pane.project_snapshot().unwrap().to_string().contains("Project B"));
    assert!(pane.turn.is_none() && pane.approval == Approval::Ask);
    host.current = "future".into();
    let future = json!({"version":999,"keep":"verbatim"});
    host.data.insert("future".into(), future.clone());
    pane.sync_project(&mut host);
    pane.thread.line("You", "Do not overwrite the unsupported stored data");
    pane.sync_project(&mut host);
    assert_eq!(host.data["future"], future);
}

#[test]
fn a_failed_save_waits_for_changes_or_explicit_retry_instead_of_working_on_every_repaint() {
    let mut host = Projects { current: "A".into(), failing: true, ..Default::default() };
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    pane.thread.line("You", "Keep this draft");
    pane.sync_project(&mut host);
    let writes = host.writes;
    for _ in 0..20 {
        pane.sync_project(&mut host);
    }
    assert_eq!(host.writes, writes);
    assert!(pane.project_binding.failure.is_some());
    host.failing = false;
    pane.retry_project_save();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_none());
    assert_eq!(host.data["A"]["current"]["transcript"][0]["text"], "Keep this draft");
}
