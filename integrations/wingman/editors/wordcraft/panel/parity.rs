use super::*;
use std::collections::BTreeSet;

#[test]
fn long_body_blocks_have_lossless_character_continuations_and_bounded_pages() {
    let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), Default::default());
    let text = "aé🐢\t".repeat(1800);
    app.execute("text.insert", json!({"text":text,"raw":true})).unwrap();
    let page = block_page(&app.session.doc.body, 0, 12, None);
    assert_eq!(page["blocks"][0]["truncated"], true);
    let mut offset = 0;
    let mut read = String::new();
    loop {
        let part = block_slice(&app.session.doc.body[0], 0, offset);
        assert!(part.to_string().len() < 16 * 1024);
        read.push_str(part["text"].as_str().unwrap());
        let Some(next) = part["nextChar"].as_u64() else { break };
        assert!(next as usize > offset);
        offset = next as usize;
    }
    assert_eq!(read, text);
}

#[test]
fn ribbon_opens_a_writable_composer_and_sends_without_editing_the_document() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), Default::default());
    app.ui.language = "en".into();
    app.ui.show_wingman = true;
    app.wingman = craft_ai_agents::wingman::Wingman::offline_test_fixture();
    let before = app.target();
    let mut h = crate::test_harness::builder().with_size(egui::vec2(1024.0, 768.0)).build_ui_state(
        |ui, app: &mut WordApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    h.get_by_label("Wingman").click();
    h.run_steps(3);
    let canvas = h.state().canvas.canvas_rect().expect("the editor canvas stays visible");
    assert!(
        canvas.right() <= h.get_by_role_and_label(egui::accesskit::Role::MultilineTextInput, "Message").rect().left(),
        "the canvas cannot cover the dock"
    );
    h.get_by_role_and_label(egui::accesskit::Role::MultilineTextInput, "Message").click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::MultilineTextInput, "Message").type_text("/help");
    h.run_steps(2);
    assert_eq!(h.get_by_role_and_label(egui::accesskit::Role::MultilineTextInput, "Message").value().as_deref(), Some("/help"));
    h.get_by_label("Send").click();
    h.run_steps(3);
    assert_eq!(h.get_by_role_and_label(egui::accesskit::Role::MultilineTextInput, "Message").value().unwrap_or_default(), "");
    assert!(
        h.root()
            .children_recursive()
            .any(|node| { [node.accesskit_node().label(), node.value()].into_iter().flatten().any(|text| text.starts_with("References:")) }),
        "the transcript contains the local command's reply"
    );
    assert_eq!(h.state().target(), before, "typing into the dock never edits the document");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Close Wingman").click();
    h.run_steps(2);
    assert!(h.query_by_role_and_label(egui::accesskit::Role::MultilineTextInput, "Message").is_none());
}

#[test]
fn edits_rebind_to_the_same_document_but_not_another_open_document() {
    let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), Default::default());
    let (mut target, mut destination) = app.initial_scope();
    app.call("text_insert", &json!({"text":"first","raw":true})).unwrap();
    assert!(!app.matches_target(&(), &target), "a pending approval must not survive an external revision");
    assert!(!app.rebind(&mut (), &mut target, &mut destination).unwrap(), "our own edit may continue the batch");
    let other = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), Default::default());
    assert!(other.rebind(&mut (), &mut target, &mut destination).unwrap());
}

#[test]
fn word_occurrences_bound_the_literal_phrase_not_just_its_letters() {
    let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), Default::default());
    let text = "C++Builder a#tag other THE then C++ #tag c++";
    app.execute("text.insert", json!({"text":text,"raw":true})).unwrap();
    for (pointer, expected) in [("C++:1", "C++ #tag"), ("c++:2", "c++"), ("#tag:1", "#tag c++"), ("the:1", "THE")] {
        let (start, end) = app.occurrence(&json!({"pointer":pointer})).unwrap();
        assert_eq!(start.off, text.find(expected).unwrap(), "{pointer}");
        assert_eq!(end.off - start.off, pointer.split(':').next().unwrap().len());
    }
    assert!(app.occurrence(&json!({"pointer":"C++:2","matchCase":true})).is_err());
}

#[test]
fn inspecting_styles_preserves_the_typing_group_and_applying_a_style_is_undoable() {
    let mut host = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), Default::default());
    let blank = host.session.doc.plain_text(wordcraft_doc::StoryRef::Body);
    host.execute("text.insert", json!({"text":"A"})).unwrap();
    let before = host.call("format_state", &json!({})).unwrap();
    assert_eq!(host.call("review_wordCount", &json!({})).unwrap()["words"], 1);
    assert!(host.call("styles_list", &json!({})).unwrap().as_array().unwrap().iter().any(|s| s["name"] == "Heading 1"));
    host.execute("text.insert", json!({"text":"B"})).unwrap();
    host.call("styles_apply", &json!({"style":"Heading 1"})).unwrap();
    assert_eq!(host.call("format_state", &json!({})).unwrap()["styleName"], "Heading 1");
    host.execute("edit.undo", json!({})).unwrap();
    assert_eq!(host.call("format_state", &json!({})).unwrap()["style"], before["style"]);
    assert!(host.session.doc.plain_text(wordcraft_doc::StoryRef::Body).contains("AB"));
    host.execute("edit.undo", json!({})).unwrap();
    assert_eq!(host.session.doc.plain_text(wordcraft_doc::StoryRef::Body), blank);
}

#[test]
fn table_preview_separators_fit_the_same_byte_budget_as_cell_text() {
    for size in [3, 40] {
        let block = Block::Table(wordcraft_doc::table::Table::new(size, size, 120.));
        let expected = format!("{}\n", " \t".repeat(size)).repeat(size);
        let mut text = String::new();
        let mut offset = 0;
        loop {
            let part = block_slice(&block, 0, offset);
            let preview = part["text"].as_str().unwrap();
            assert!(preview.len() <= 2048);
            text.push_str(preview);
            let Some(next) = part["nextChar"].as_u64() else { break };
            assert_eq!(next as usize, offset + preview.chars().count());
            offset = next as usize;
        }
        assert_eq!(text, expected);
        if size == 3 {
            for offset in 0..=expected.len() {
                assert_eq!(block_slice(&block, 0, offset)["text"], expected[offset..]);
            }
        }
    }
}

#[test]
fn deleting_resolved_comments_requires_an_explicit_scope_and_is_undoable() {
    let mut app = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), Default::default());
    let resolved = app.call("review_newComment", &json!({"text":"closed"})).unwrap()["id"].clone();
    let open = app.call("review_newComment", &json!({"text":"pending"})).unwrap()["id"].clone();
    app.call("review_resolveComment", &json!({"id":resolved, "value":true})).unwrap();
    for ambiguous in [json!({}), json!({"id":open, "all":true})] {
        assert!(app.call("review_deleteComment", &ambiguous).is_err());
    }
    let deleted = app.call("review_deleteComment", &json!({"resolved":true})).unwrap();
    assert_eq!(deleted["deleted"], json!([resolved]));
    assert_eq!(app.call("document_comments", &json!({})).unwrap()["comments"][0]["id"], open);
    app.execute("edit.undo", json!({})).unwrap();
    assert_eq!(app.call("document_comments", &json!({})).unwrap()["total"], 2);
}

#[test]
fn command_index_matches_the_advertised_host_contract() {
    let host = WordApp::new(wordcraft_engine::Session::new(wordcraft_doc::Document::new()), Default::default());
    let tools = host.tools();
    let names: BTreeSet<_> = tools.iter().map(Tool::name).collect();
    assert_eq!(tools.len(), names.len(), "duplicate Wingman tool");
    let index = include_str!("../docs/wingman-commands.md");
    let documented: BTreeSet<_> = index.lines().filter_map(|line| line.strip_prefix("| `")?.split_once("` |").map(|(name, _)| name)).collect();
    assert_eq!(names, documented, "update the command index with the editor contract");
    for tool in &tools {
        let access = if tool.writes() { "Edit" } else { "Read" };
        let entry = format!("| `{}` | {access}", tool.name());
        assert!(
            index.lines().any(|line| line.strip_prefix(&entry).is_some_and(|tail| tail.starts_with(" |") || tail.starts_with(" · "))),
            "wrong access for {}",
            tool.name()
        );
    }
    for (name, writes) in [("document_wordOccurrence", false), ("text_insertAtWord", true)] {
        assert_eq!(tools.iter().find(|tool| tool.name() == name).map(Tool::writes), Some(writes), "{name} access");
    }
}
