use super::session::{mentions, sections};
use super::*;

#[test]
fn references_are_explicit_and_unique() {
    let choices = ["selection", "document"];
    let text = "Ask user@document.com about `@selection`, not @documentary. Compare @document with @selection and @document.";
    assert_eq!(mentions(text, &choices), ["document", "selection"]);
    let literal = "help+@document.test user!@document.test @@document \\@document\n~~~txt\n@document\n~~~\n(`@document`) [@selection]";
    assert_eq!(mentions(literal, &choices), ["selection"]);
    assert_eq!(mentions("A lone ` still permits @selection; ``ignore @document``.", &choices), ["selection"]);
}
#[test]
fn inspection_cannot_reveal_write_only_sections() {
    let tools = [Tool::new("inspect", "", json!({}), false).section("Document"), Tool::new("rename", "", json!({}), true).section("Edit")];
    assert_eq!(sections(&tools, Mode::Read).into_iter().collect::<Vec<_>>(), ["Document"]);
    assert_eq!(sections(&tools, Mode::Edit).into_iter().collect::<Vec<_>>(), ["Document", "Edit"]);
    assert_eq!(sections(&tools, Mode::Mcp).into_iter().collect::<Vec<_>>(), ["Document", "Edit", "External tools"]);
}
#[test]
fn stopping_records_denied_calls_without_running_them() {
    let mut queue = VecDeque::new();
    let mut call = ToolCall::default();
    call.id = "pending".into();
    queue.push_back(call);
    let history = interrupted_history(
        vec![json!({"role":"user","content":"cut"}), json!({"role":"assistant","tool_calls":[{"id":"pending"}]})],
        None,
        queue,
        "Not applied.",
    )
    .unwrap();
    assert_eq!(history[2], json!({"role":"tool","tool_call_id":"pending","content":"Not applied."}));
}

#[test]
fn stopping_a_mixed_batch_preserves_receipts_without_retrying() {
    let user = json!({"role":"user","content":"apply the changes"});
    let calls = ["edited", "external", "waiting"].map(|id| json!({"type":"function","id":id,"function":{"name":"tool","arguments":"{}"}}));
    let assistant = json!({"role":"assistant","tool_calls":calls});
    let applied = json!({"role":"tool","tool_call_id":"edited","content":"original receipt"});
    let mut queued = ToolCall::default();
    queued.id = "waiting".into();
    let wire = interrupted_history(
        vec![user.clone(), assistant.clone(), applied.clone()],
        Some(interrupted_external("external", None)),
        VecDeque::from([queued]),
        "Not applied: stopped.",
    )
    .unwrap();
    assert_eq!(wire[..3], [user.clone(), assistant, applied]);
    assert_eq!(wire[3]["tool_call_id"], "external");
    assert_eq!(serde_json::from_str::<Value>(wire[3]["content"].as_str().unwrap()).unwrap()["outcome"], "unknown");
    assert_eq!(wire[4], json!({"role":"tool","tool_call_id":"waiting","content":"Not applied: stopped."}));
    assert_eq!(wire.len(), 5);
    assert!(interrupted_history(vec![user], None, VecDeque::new(), "Stopped.").is_none());
    let receipt = json!({"content":[{"type":"text","text":"complete"}]});
    assert_eq!(interrupted_external("external", Some(Ok(receipt.clone())))["content"], receipt.to_string());
}

#[test]
fn draft_only_thread_survives_a_round_trip() {
    let mut pane = Wingman::<()>::default();
    pane.composer.text = "unsent\n".into();
    pane.restore_thread(Thread { title: "Other".into(), ..Default::default() });
    assert!(pane.composer.text.is_empty());
    let draft = pane.archives.pop_front().unwrap();
    assert_eq!(draft.title, "unsent");
    pane.restore_thread(draft);
    assert_eq!(pane.composer.text, "unsent\n");
}

#[test]
fn unconfirmed_image_does_not_claim_attachment_in_retained_history() {
    let image = PendingVisual { id: "last".into(), message: Value::Null, tokens: 0, attached_receipt: "attached".into() };
    let mut history = vec![json!({"role":"tool","tool_call_id":"last","content":"only prepared"})];
    let mut outbound = history.clone();
    image.mark_attached(&mut outbound);
    assert_eq!(outbound[0]["content"], "attached");
    assert_eq!(history[0]["content"], "only prepared");
    image.mark_attached(&mut history);
    assert_eq!(history, outbound);
    let mut thread = Thread::default();
    thread.tool("Tool", "inspect_visual", "only prepared".into(), Some("last"));
    image.confirm(&mut history, &mut thread);
    assert_eq!(thread.log.back().unwrap().detail.as_ref().unwrap().text, "attached");
    let compacted = PendingVisual { id: "gone".into(), message: Value::Null, tokens: 0, attached_receipt: "confirmed after compaction".into() };
    compacted.confirm(&mut history, &mut thread);
    assert_eq!(history[0], outbound[0]);
    assert!(history[1]["content"].as_str().unwrap().contains("confirmed after compaction"));
    assert!(history.iter().all(|m| !m.to_string().contains("image_url")));
}

#[test]
fn offline_fixture_keeps_its_own_catalog_after_reload() {
    let mut pane = Wingman::<()>::offline_test_fixture();
    let initial = AgentKey::from(&pane.agents[0]);
    pane.loaded = false;
    pane.ensure_catalog();
    pane.reload();
    assert!(AgentKey::from(&pane.agents[0]) == initial);
}

#[test]
fn changing_access_or_leaving_a_thread_revokes_standing_consent() {
    let mut pane = Wingman::<()> { mode: Mode::Edit, approval: Approval::AlwaysAllow, tool_rounds: ToolRounds(None), ..Default::default() };
    pane.change_mode(Mode::Mcp);
    assert!(pane.approval == Approval::Ask, "workbook consent cannot carry into external tools");
    pane.approval = Approval::AlwaysAllow;
    pane.fresh();
    assert!(pane.approval == Approval::Ask);
    pane.approval = Approval::AlwaysAllow;
    pane.close();
    assert!(pane.approval == Approval::Ask);
    assert!(!pane.tool_rounds.final_request(usize::MAX), "Unlimited has no count-based cutoff");
    let finite = ToolRounds(Some(4));
    assert!(!finite.final_request(2));
    assert!(finite.final_request(3), "the fourth request must be able to answer from the receipts");
}

#[test]
fn revoking_and_reenabling_consent_does_not_reauthorize_in_flight_edits() {
    let mut preference = Approval::AlwaysAllow;
    let mut current_turn = preference;
    preference.choose(Approval::Ask, Some(&mut current_turn));
    preference.choose(Approval::AlwaysAllow, Some(&mut current_turn));
    assert!(current_turn == Approval::Ask && preference == Approval::AlwaysAllow);
}

#[test]
fn standing_edit_consent_never_covers_a_new_visual() {
    for (tool, rendering, write, review) in
        [("set_cell", false, true, false), ("inspect_visual", false, false, true), ("inspect_visual", true, false, false)]
    {
        assert_eq!(Wingman::<()>::review(tool, rendering, Approval::AlwaysAllow, Some(write), false), review);
    }
}
