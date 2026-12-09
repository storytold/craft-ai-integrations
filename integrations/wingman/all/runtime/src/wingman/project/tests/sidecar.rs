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
