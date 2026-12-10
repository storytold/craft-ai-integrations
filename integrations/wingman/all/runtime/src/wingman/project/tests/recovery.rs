use super::*;

#[test]
fn switching_only_the_active_saved_thread_is_not_an_unchanged_baseline() {
    let mut pane = Wingman::<()>::offline_test_fixture();
    pane.thread.line("You", "First");
    pane.fresh();
    pane.thread.line("You", "Second");
    let local = pane.project_snapshot().unwrap();
    let base = merge::versions(&local).unwrap();
    for edited in [false, true] {
        let mut remote = merge::read(&local).unwrap();
        std::mem::swap(&mut remote.current, &mut remote.archives[0]);
        if edited {
            remote.current.draft = "Updated after selecting".into();
        }
        let remote = serde_json::to_value(remote).unwrap();
        assert!(merge::reconcile(local.clone(), &remote, &base).unwrap_err().contains("selected a different"));
    }
}

#[test]
fn failed_empty_clear_is_parked_and_cannot_turn_into_delete_all() {
    let mut host = Projects { current: "A".into(), ..Default::default() };
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    pane.thread.line("You", "Original");
    pane.sync_project(&mut host);
    host.failing = true;
    pane.thread = Default::default();
    pane.history_revision = pane.history_revision.wrapping_add(1);
    pane.sync_project(&mut host);
    host.current = "B".into();
    pane.sync_project(&mut host);
    assert!(pane.unsaved_projects.contains_key("A"));
    let mut newer = Wingman::<()>::default();
    newer.thread.line("You", "A newer independent chat");
    let saved = newer.project_snapshot().unwrap();
    host.data.insert("A".into(), saved.clone());
    host.failing = false;
    host.current = "A".into();
    pane.sync_project(&mut host);
    assert_eq!(host.data["A"], saved);
    assert!(pane.project_binding.failure.is_some());
}

#[test]
fn returning_to_repaired_metadata_keeps_the_parked_draft_and_remote_threads() {
    let mut saved = Wingman::<()>::default();
    saved.thread.line("You", "Saved remote history");
    let mut host = Projects { current: "A".into(), unreadable: true, ..Default::default() };
    host.data.insert("A".into(), saved.project_snapshot().unwrap());
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    pane.composer.text = "Keep my local draft".into();
    host.current = "B".into();
    pane.sync_project(&mut host);
    host.unreadable = false;
    host.current = "A".into();
    pane.sync_project(&mut host);
    assert_eq!(host.data["A"]["current"]["draft"], "Keep my local draft");
    assert_eq!(host.data["A"]["archives"][0]["transcript"][0]["text"], "Saved remote history");
    assert!(pane.project_binding.failure.is_none());
}

#[test]
fn restored_transcript_uses_the_live_byte_budget_not_just_the_line_count() {
    let mut pane = Wingman::<()>::default();
    for _ in 0..3 {
        pane.thread.line("You", "x".repeat(300 * 1024));
    }
    let value = pane.project_snapshot().unwrap();
    let mut restored = Wingman::<()>::default();
    restored.restore_project(&value).unwrap();
    assert_eq!(restored.thread.log.len(), 1);
    assert_eq!(restored.thread.earlier.len(), 2);
}

#[test]
fn a_restored_unbound_draft_gets_the_configured_initial_mode_when_catalog_arrives() {
    let mut pane = Wingman::<()>::default();
    pane.composer.text = "A draft before configuration".into();
    let value = pane.project_snapshot().unwrap();
    let mut restored = Wingman::<()>::default();
    restored.restore_project(&value).unwrap();
    let mut agent = crate::wingman::provider::fixture_agent();
    agent.default_profile = Some("minimal".into());
    restored.catalog(vec![agent]);
    assert!(restored.mode == crate::wingman::Mode::Chat);
    assert_eq!(restored.composer.text, "A draft before configuration");
}
