use super::*;
use std::{fs, path::PathBuf};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("wingman-project-{}", merge::new_id()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn project(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, b"native bytes").unwrap();
        path
    }
    fn sidecar(&self, name: &str) -> PathBuf {
        self.0.join(format!("{name}-wingman.json"))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn replacement_at_the_same_path_keeps_history_private_until_confirmed() {
    let fixture = Fixture::new();
    let path = fixture.project("shared.pdf");
    let mut host = Projects { current: "A".into(), sidecar: true, pane_open: true, path: Some(path.clone()), ..Default::default() };
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    pane.composer.text = "Private draft".into();
    pane.sync_project(&mut host);
    let saved = fs::read(fixture.sidecar("shared.pdf")).unwrap();
    assert!(serde_json::from_slice::<Value>(&saved).unwrap()["project_stamp"].is_string());
    let portable = super::super::sidecar::export(&pane.project_snapshot().unwrap()).unwrap();
    assert!(!portable.contains("project_stamp"));
    fs::write(&path, b"replaced doc").unwrap();
    host.current = "B".into();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.detached());
    assert!(pane.composer.text.is_empty());
    assert_eq!(fs::read(fixture.sidecar("shared.pdf")).unwrap(), saved);
    pane.project_binding.confirm_attachment();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_none());
    assert_eq!(pane.composer.text, "Private draft");
    let mut reopened = Wingman::<()>::default();
    reopened.sync_project(&mut host);
    assert_eq!(reopened.composer.text, "Private draft");
}

#[test]
fn retry_after_committed_delete_clears_only_legacy_chats() {
    let fixture = Fixture::new();
    let mut host = Projects { current: "A".into(), sidecar: true, pane_open: true, path: Some(fixture.project("shared.pdf")), ..Default::default() };
    let mut first = Wingman::<()>::default();
    first.sync_project(&mut host);
    first.composer.text = "Old private draft".into();
    first.sync_project(&mut host);
    host.data.insert("A".into(), first.project_snapshot().unwrap());
    host.failing = true;
    first.delete_project_chats();
    first.sync_project(&mut host);
    assert!(first.project_binding.failure.is_some());
    let mut second = Wingman::<()>::default();
    second.sync_project(&mut host);
    assert!(second.composer.text.is_empty());
    second.composer.text = "New work".into();
    second.sync_project(&mut host);
    let path = fixture.sidecar("shared.pdf");
    let saved = fs::read(&path).unwrap();
    assert_eq!(super::super::sidecar::decode(&saved).unwrap()["current"]["draft"], "New work");
    host.failing = false;
    first.retry_project_save();
    first.sync_project(&mut host);
    assert!(first.project_binding.failure.is_none());
    assert!(host.data["A"].is_null());
    assert_eq!(fs::read(path).unwrap(), saved);
}

#[test]
fn a_committed_merge_survives_repeated_legacy_cleanup_failures() {
    let fixture = Fixture::new();
    let mut host =
        Projects { current: "A".into(), sidecar: true, pane_open: true, path: Some(fixture.project("shared.fcproj")), ..Default::default() };
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    pane.composer.text = "Baseline".into();
    pane.sync_project(&mut host);
    let mut other = Wingman::<()>::default();
    other.sync_project(&mut host);
    host.data.insert("A".into(), pane.project_snapshot().unwrap());
    host.failing = true;
    pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    other.composer.text = "Other window".into();
    other.sync_project(&mut host);
    pane.composer.text = "Local draft".into();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_some());
    assert_eq!(pane.archives.len(), 1);
    let committed = pane.project_snapshot().unwrap();
    for _ in 0..3 {
        pane.retry_project_save();
        pane.sync_project(&mut host);
        assert!(pane.project_binding.failure.is_some());
        assert_eq!(pane.project_snapshot().unwrap(), committed);
    }
    host.failing = false;
    pane.retry_project_save();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_none());
    assert!(host.data["A"].is_null());
}

#[test]
fn pending_deletion_is_not_lost_when_save_as_changes_the_destination() {
    let fixture = Fixture::new();
    let source = fixture.project("source.fcproj");
    let mut host = Projects { current: "A".into(), sidecar: true, pane_open: true, path: Some(source), ..Default::default() };
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    pane.composer.text = "Delete me".into();
    pane.sync_project(&mut host);
    let mut destination = Wingman::<()>::default();
    destination.composer.text = "Destination history".into();
    let saved = super::super::sidecar::export(&destination.project_snapshot().unwrap()).unwrap();
    fs::write(fixture.sidecar("destination.fcproj"), &saved).unwrap();
    let lock = fs::OpenOptions::new().read(true).write(true).open(fixture.0.join("source.fcproj-wingman.json.lock")).unwrap();
    lock.try_lock().unwrap();
    pane.delete_project_chats();
    pane.sync_project(&mut host);
    host.path = Some(fixture.project("destination.fcproj"));
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_some());
    assert!(pane.composer.text.is_empty() && pane.archives.is_empty() && !pane.thread.has_content());
    assert_eq!(fs::read(fixture.sidecar("destination.fcproj")).unwrap(), saved.as_bytes());
    drop(lock);
    pane.retry_project_save();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_none());
    assert!(super::super::sidecar::decode(&fs::read(fixture.sidecar("source.fcproj")).unwrap()).unwrap().is_null());
    assert_eq!(pane.composer.text, "Destination history");
}

#[test]
fn valid_sidecar_chats_remain_editable_when_embedded_metadata_is_unreadable() {
    for malformed in [false, true] {
        let fixture = Fixture::new();
        let mut original = Wingman::<()>::default();
        original.composer.text = "Saved chat".into();
        let saved = super::super::sidecar::export(&original.project_snapshot().unwrap()).unwrap();
        fs::write(fixture.sidecar("scene.fcproj"), saved).unwrap();
        let mut host = Projects {
            current: "A".into(),
            sidecar: true,
            pane_open: true,
            unreadable: !malformed,
            path: Some(fixture.project("scene.fcproj")),
            ..Default::default()
        };
        let legacy = json!({"version": 999, "keep": "unchanged"});
        host.data.insert("A".into(), legacy.clone());
        let mut pane = Wingman::<()>::default();
        pane.sync_project(&mut host);
        assert!(pane.project_binding.failure.is_none());
        assert_eq!(pane.composer.text, "Saved chat");
        assert!(pane.note.contains("left unchanged"));
        pane.composer.text.push('!');
        pane.sync_project(&mut host);
        assert!(pane.project_binding.failure.is_none());
        assert_eq!(host.data["A"], legacy);
        assert_eq!(host.writes, 0);
    }
}

#[test]
fn retrying_deletion_keeps_a_new_draft_without_restoring_deleted_chats() {
    let fixture = Fixture::new();
    let mut host =
        Projects { current: "A".into(), sidecar: true, pane_open: true, path: Some(fixture.project("scene.fcproj")), ..Default::default() };
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    pane.thread.line("You", "Delete this history");
    pane.sync_project(&mut host);
    pane.delete_project_chats();
    let lock = fs::OpenOptions::new().read(true).write(true).open(fixture.0.join("scene.fcproj-wingman.json.lock")).unwrap();
    lock.try_lock().unwrap();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_some());
    pane.composer.text = "New draft after deletion".into();
    drop(lock);
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_none());
    let saved = fs::read(fixture.sidecar("scene.fcproj")).unwrap();
    let value = super::super::sidecar::decode(&saved).unwrap();
    assert_eq!(value["current"]["draft"], "New draft after deletion");
    assert!(value["current"]["transcript"].as_array().unwrap().is_empty());
}

#[test]
fn oversized_legacy_migration_keeps_the_valid_sidecar_available() {
    let fixture = Fixture::new();
    let snapshot = |label: &str| {
        let mut pane = Wingman::<()>::default();
        for _ in 0..160 {
            pane.thread.line("Assistant", label.repeat(65_000));
        }
        pane.project_snapshot().unwrap()
    };
    let saved = snapshot("a");
    let legacy = snapshot("b");
    fs::write(fixture.sidecar("scene.fcproj"), super::super::sidecar::export(&saved).unwrap()).unwrap();
    let state = super::super::sidecar::State::open(super::super::SidecarTarget { path: Some(fixture.0.join("scene.fcproj")), reset: false }, || {
        Ok(Some(legacy))
    })
    .unwrap();
    assert_eq!(state.value, saved);
    assert!(state.legacy_warning.is_some());
    assert!(!state.migrate && state.initial.is_none());
}

#[test]
fn sidecar_windows_fork_a_concurrently_edited_draft_only_once() {
    let fixture = Fixture::new();
    let mut host =
        Projects { current: "A".into(), sidecar: true, pane_open: true, path: Some(fixture.project("shared.fcproj")), ..Default::default() };
    let mut a = Wingman::<()>::default();
    a.sync_project(&mut host);
    a.composer.text = "Baseline".into();
    a.sync_project(&mut host);
    let mut b = Wingman::<()>::default();
    b.sync_project(&mut host);
    a.composer.text = "Draft A".into();
    a.sync_project(&mut host);
    b.composer.text = "Draft B".into();
    b.sync_project(&mut host);
    assert!(b.project_binding.failure.is_none());
    let mut reopened = Wingman::<()>::default();
    reopened.sync_project(&mut host);
    assert_eq!(reopened.composer.text, "Draft B");
    assert_eq!(reopened.archives.len(), 1);
    assert_eq!(reopened.archives[0].draft, "Draft A");
    b.composer.text.push('!');
    b.sync_project(&mut host);
    reopened = Wingman::<()>::default();
    reopened.sync_project(&mut host);
    assert_eq!(reopened.composer.text, "Draft B!");
    assert_eq!(reopened.archives.len(), 1);
}

#[test]
fn lazy_sidecars_follow_save_as_without_adding_chats_to_the_project() {
    let fixture = Fixture::new();
    let first = fixture.project("scene.fcproj");
    let second = fixture.project("copy.fcproj");
    let mut saved = Wingman::<()>::default();
    saved.composer.text = "Existing draft".into();
    fs::write(fixture.sidecar("scene.fcproj"), super::super::sidecar::export(&saved.project_snapshot().unwrap()).unwrap()).unwrap();
    let mut host = Projects { current: "A".into(), sidecar: true, path: Some(first.clone()), ..Default::default() };
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    assert!(pane.composer.text.is_empty());
    host.pane_open = true;
    pane.sync_project(&mut host);
    assert_eq!(pane.composer.text, "Existing draft");
    pane.composer.text = "Saved draft".into();
    pane.sync_project(&mut host);
    let original = fs::read(fixture.sidecar("scene.fcproj")).unwrap();
    host.path = Some(second.clone());
    pane.sync_project(&mut host);
    assert_eq!(fs::read(fixture.sidecar("scene.fcproj")).unwrap(), original);
    assert_eq!(fs::read(&first).unwrap(), b"native bytes");
    assert_eq!(fs::read(&second).unwrap(), b"native bytes");
    assert_eq!(host.writes, 0);
    let mut reopened = Wingman::<()>::default();
    reopened.sync_project(&mut host);
    assert_eq!(reopened.composer.text, "Saved draft");
    assert!(reopened.approval == Approval::Ask && reopened.turn.is_none());
}

#[test]
fn untitled_tabs_retain_their_own_draft_until_the_first_project_save() {
    let fixture = Fixture::new();
    let mut host = Projects { current: "A".into(), sidecar: true, pane_open: true, ..Default::default() };
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    pane.composer.text = "Untitled A".into();
    host.current = "B".into();
    pane.sync_project(&mut host);
    pane.composer.text = "Untitled B".into();
    host.current = "A".into();
    host.path = Some(fixture.project("first.deckcraft"));
    pane.sync_project(&mut host);
    assert_eq!(pane.composer.text, "Untitled A");
    assert!(fixture.sidecar("first.deckcraft").is_file());
    assert_eq!(host.writes, 0);
}

#[test]
fn save_as_after_switching_tabs_keeps_known_chats_even_with_the_pane_closed() {
    for saved in [false, true] {
        let fixture = Fixture::new();
        let mut host = Projects {
            current: "A".into(),
            sidecar: true,
            pane_open: true,
            path: saved.then(|| fixture.project("original.fcproj")),
            ..Default::default()
        };
        let mut pane = Wingman::<()>::default();
        pane.sync_project(&mut host);
        pane.composer.text = "A's draft".into();
        pane.sync_project(&mut host);
        host.current = "B".into();
        host.path = None;
        host.pane_open = false;
        pane.sync_project(&mut host);
        host.current = "A".into();
        host.path = Some(fixture.project("saved-as.fcproj"));
        pane.sync_project(&mut host);
        assert!(pane.project_binding.failure.is_none());
        let value = super::super::sidecar::decode(&fs::read(fixture.sidecar("saved-as.fcproj")).unwrap()).unwrap();
        assert_eq!(value["current"]["draft"], "A's draft");
        assert_eq!(host.writes, 0);
    }
}

#[test]
fn save_as_preserves_both_sessions_and_uses_the_destinations_baseline() {
    for same_id in [false, true] {
        let fixture = Fixture::new();
        let mut host =
            Projects { current: "A".into(), sidecar: true, pane_open: true, path: Some(fixture.project("source.fcproj")), ..Default::default() };
        let mut pane = Wingman::<()>::default();
        pane.sync_project(&mut host);
        pane.composer.text = "Source draft".into();
        pane.sync_project(&mut host);
        let original = fs::read(fixture.sidecar("source.fcproj")).unwrap();
        let mut destination = if same_id { pane.project_snapshot().unwrap() } else { Wingman::<()>::default().project_snapshot().unwrap() };
        destination["current"]["draft"] = "Destination draft".into();
        fs::write(fixture.sidecar("destination.fcproj"), super::super::sidecar::export(&destination).unwrap()).unwrap();
        host.path = Some(fixture.project("destination.fcproj"));
        pane.sync_project(&mut host);
        assert!(pane.project_binding.failure.is_none(), "{:?}", pane.project_binding.failure);
        assert_eq!(fs::read(fixture.sidecar("source.fcproj")).unwrap(), original);
        let mut reopened = Wingman::<()>::default();
        reopened.sync_project(&mut host);
        assert_eq!(reopened.composer.text, "Source draft");
        assert_eq!(reopened.archives.len(), 1);
        assert_eq!(reopened.archives[0].draft, "Destination draft");
        pane.composer.text.push('!');
        pane.sync_project(&mut host);
        assert!(pane.project_binding.failure.is_none());
        assert_eq!(pane.archives.len(), 1);
    }
}

#[test]
fn save_as_follows_an_existing_sidecar_without_ever_opening_the_pane() {
    let fixture = Fixture::new();
    let mut source = Wingman::<()>::default();
    source.composer.text = "Not opened this time".into();
    let text = super::super::sidecar::export(&source.project_snapshot().unwrap()).unwrap();
    fs::write(fixture.sidecar("source.fcproj"), text.as_bytes()).unwrap();
    let mut host = Projects { current: "A".into(), sidecar: true, path: Some(fixture.project("source.fcproj")), ..Default::default() };
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    pane.sync_project(&mut host);
    assert!(pane.composer.text.is_empty());
    host.path = Some(fixture.project("copy.fcproj"));
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_none());
    assert_eq!(fs::read(fixture.sidecar("source.fcproj")).unwrap(), text.as_bytes());
    host.pane_open = true;
    let mut reopened = Wingman::<()>::default();
    reopened.sync_project(&mut host);
    assert_eq!(reopened.composer.text, "Not opened this time");
    assert_eq!(host.writes, 0);
}

#[test]
fn migration_checks_the_session_lock_even_when_the_payload_is_unchanged() {
    let fixture = Fixture::new();
    let mut original = Wingman::<()>::default();
    original.composer.text = "Identical saved history".into();
    let value = original.project_snapshot().unwrap();
    fs::write(fixture.sidecar("locked.fcproj"), super::super::sidecar::export(&value).unwrap()).unwrap();
    let lock = fs::OpenOptions::new().read(true).write(true).create_new(true).open(fixture.0.join("locked.fcproj-wingman.json.lock")).unwrap();
    lock.try_lock().unwrap();
    let mut host =
        Projects { current: "A".into(), sidecar: true, pane_open: true, path: Some(fixture.project("locked.fcproj")), ..Default::default() };
    host.data.insert("A".into(), value.clone());
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_some());
    assert_eq!(host.data["A"], value);
    assert_eq!(host.writes, 0);
    drop(lock);
    pane.retry_project_save();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_none());
    assert!(host.data["A"].is_null());
    assert_eq!(super::super::sidecar::decode(&fs::read(fixture.sidecar("locked.fcproj")).unwrap()).unwrap(), value);
}

#[test]
fn migration_keeps_both_histories_but_does_not_resurrect_an_explicitly_cleared_session() {
    for cleared in [false, true] {
        let fixture = Fixture::new();
        let mut embedded = Wingman::<()>::default();
        embedded.composer.text = "Embedded draft".into();
        let mut saved = Wingman::<()>::default();
        saved.composer.text = "Sidecar draft".into();
        let value = if cleared { Value::Null } else { saved.project_snapshot().unwrap() };
        fs::write(fixture.sidecar("legacy.fcproj"), super::super::sidecar::export(&value).unwrap()).unwrap();
        let mut host =
            Projects { current: "A".into(), sidecar: true, pane_open: true, path: Some(fixture.project("legacy.fcproj")), ..Default::default() };
        host.data.insert("A".into(), embedded.project_snapshot().unwrap());
        let mut pane = Wingman::<()>::default();
        pane.sync_project(&mut host);
        assert!(pane.project_binding.failure.is_none());
        assert!(host.data["A"].is_null());
        let mut reopened = Wingman::<()>::default();
        reopened.sync_project(&mut host);
        if cleared {
            assert!(reopened.composer.text.is_empty() && reopened.archives.is_empty());
        } else {
            assert_eq!(reopened.composer.text, "Sidecar draft");
            assert_eq!(reopened.archives[0].draft, "Embedded draft");
        }
    }
}

#[test]
fn legacy_chats_migrate_only_after_the_sidecar_is_written() {
    let fixture = Fixture::new();
    let mut original = Wingman::<()>::default();
    original.composer.text = "Embedded legacy draft".into();
    let value = original.project_snapshot().unwrap();
    let mut host =
        Projects { current: "A".into(), sidecar: true, pane_open: true, path: Some(fixture.0.join("missing/project.fcproj")), ..Default::default() };
    host.data.insert("A".into(), value.clone());
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_some());
    assert_eq!(host.data["A"], value);
    assert_eq!(host.writes, 0);
    host.path = Some(fixture.project("old.fcproj"));
    pane.retry_project_save();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_none());
    assert!(host.data["A"].is_null());
    let mut reopened = Wingman::<()>::default();
    reopened.sync_project(&mut host);
    assert_eq!(reopened.composer.text, "Embedded legacy draft");
}

#[test]
fn confirmed_delete_can_clear_an_unreadable_sidecar_without_reimporting_it() {
    let fixture = Fixture::new();
    let mut host =
        Projects { current: "A".into(), sidecar: true, pane_open: true, path: Some(fixture.project("clear.fcproj")), ..Default::default() };
    fs::write(fixture.sidecar("clear.fcproj"), b"unreadable").unwrap();
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_some());
    pane.delete_project_chats();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_none());
    assert!(super::super::sidecar::decode(&fs::read(fixture.sidecar("clear.fcproj")).unwrap()).unwrap().is_null());
}

#[test]
fn deleting_sidecar_only_chats_does_not_require_native_document_write_permission() {
    let fixture = Fixture::new();
    let mut host = Projects {
        current: "A".into(),
        sidecar: true,
        pane_open: true,
        failing: true,
        path: Some(fixture.project("signed.pdf")),
        ..Default::default()
    };
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    pane.composer.text = "Sidecar only".into();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_none());
    pane.delete_project_chats();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_none());
    assert!(super::super::sidecar::decode(&fs::read(fixture.sidecar("signed.pdf")).unwrap()).unwrap().is_null());
    assert_eq!(host.writes, 0);
}

#[test]
fn save_as_can_rescue_a_local_draft_without_overwriting_an_unreadable_original() {
    let fixture = Fixture::new();
    let mut host =
        Projects { current: "A".into(), sidecar: true, pane_open: true, path: Some(fixture.project("original.fcproj")), ..Default::default() };
    fs::write(fixture.sidecar("original.fcproj"), b"unreadable").unwrap();
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    pane.composer.text = "Rescued draft".into();
    host.path = Some(fixture.project("rescued.fcproj"));
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_none());
    assert_eq!(fs::read(fixture.sidecar("original.fcproj")).unwrap(), b"unreadable");
    let saved = super::super::sidecar::decode(&fs::read(fixture.sidecar("rescued.fcproj")).unwrap()).unwrap();
    assert_eq!(saved["current"]["draft"], "Rescued draft");
}

#[test]
fn malformed_sessions_remain_intact_and_privacy_reset_does_not_repeat_on_tab_switch() {
    let fixture = Fixture::new();
    let mut host = Projects { current: "A".into(), sidecar: true, pane_open: true, path: Some(fixture.project("page.pdf")), ..Default::default() };
    fs::write(fixture.sidecar("page.pdf"), b"not JSON").unwrap();
    let mut pane = Wingman::<()>::default();
    pane.sync_project(&mut host);
    pane.composer.text = "Do not overwrite".into();
    pane.sync_project(&mut host);
    assert!(pane.project_binding.failure.is_some());
    assert_eq!(fs::read(fixture.sidecar("page.pdf")).unwrap(), b"not JSON");
    host.revoked.insert("A".into());
    host.current = "A:reset".into();
    host.reset = true;
    host.pane_open = false;
    pane.sync_project(&mut host);
    assert!(super::super::sidecar::decode(&fs::read(fixture.sidecar("page.pdf")).unwrap()).unwrap().is_null());
    host.pane_open = true;
    pane.sync_project(&mut host);
    assert!(pane.composer.text.is_empty());
    pane.composer.text = "New public draft".into();
    pane.sync_project(&mut host);
    host.current = "B".into();
    host.reset = false;
    host.path = None;
    pane.sync_project(&mut host);
    host.current = "A:reset".into();
    host.reset = true;
    host.path = Some(fixture.0.join("page.pdf"));
    pane.sync_project(&mut host);
    assert_eq!(pane.composer.text, "New public draft");
}
