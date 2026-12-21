#[test]
fn denied_synthetic_and_stale_confirmations_never_dispatch_or_replay_edits() {
    use super::*;
    struct Doc {
        revision: u64,
        physical: bool,
        writes: usize,
    }
    impl Host for Doc {
        fn app_name(&self) -> &'static str {
            "test"
        }
        fn target(&self) -> String {
            self.revision.to_string()
        }
        fn physical_input(&self) -> bool {
            self.physical
        }
        fn references(&self) -> &'static [&'static str] {
            &[]
        }
        fn reference(&self, _: &str) -> Option<Value> {
            None
        }
        fn tools(&self) -> Vec<Tool> {
            vec![Tool::new("edit", "", json!({}), true)]
        }
        fn call(&mut self, _: &str, _: &Value) -> Result<Value, String> {
            self.writes += 1;
            Ok(json!({"ok":true}))
        }
    }
    let a = provider::fixture_agent();
    let ctx = Context::default();
    for stale in [false, true] {
        let mut doc = Doc { revision: 1, physical: false, writes: 0 };
        let mut pane = Wingman { mode: Mode::Edit, approval: Approval::AlwaysAllow, ..Default::default() };
        let mut t = Turn::new(&doc, a.clone(), pane.mode, pane.approval, "edit".into(), false).unwrap();
        for id in ["a", "b"] {
            let mut call = ToolCall::default();
            call.id = id.into();
            call.name = "edit".into();
            call.arguments = "{}".into();
            t.queue.push_back(call);
        }
        t.wire.push(json!({"role":"assistant","tool_calls":[{"id":"a"},{"id":"b"}]}));
        t.native.insert("edit".into(), true);
        pane.turn = Some(t);
        pane.decide(&mut doc, true, &ctx); // Physical user did not consent.
        assert!(pane.pending().is_some() && doc.writes == 0);
        doc.physical = true;
        if stale {
            doc.revision += 1;
        }
        pane.decide(&mut doc, stale, &ctx); // Declined or stale: both must end the batch.
        assert!(pane.turn.is_none() && doc.writes == 0);
        let batch = pane.thread.history.back().unwrap();
        assert_eq!(batch[2]["tool_call_id"], "a");
        assert_eq!(batch[3]["tool_call_id"], "b");
        assert!(batch[2]["content"].as_str().unwrap().contains("Not applied"));
    }
}

#[test]
fn selected_image_requests_never_fall_back_to_the_whole_document() {
    use super::{Host, Tool, Value, json, render_visual};
    struct Canvas(bool);
    impl Host for Canvas {
        fn app_name(&self) -> &'static str {
            "canvas"
        }
        fn target(&self) -> String {
            String::new()
        }
        fn tools(&self) -> Vec<Tool> {
            vec![]
        }
        fn call(&mut self, _: &str, _: &Value) -> Result<Value, String> {
            unreachable!()
        }
        fn references(&self) -> &'static [&'static str] {
            &[]
        }
        fn reference(&self, _: &str) -> Option<Value> {
            None
        }
        fn supports_visual_selection(&self) -> bool {
            self.0
        }
        fn visual_selection_png(&self) -> Result<Vec<u8>, String> {
            Ok(vec![1])
        }
        fn visual_png(&self) -> Result<Vec<u8>, String> {
            panic!("selection request disclosed canvas")
        }
    }
    let selected = json!({"scope":"selection"});
    assert!(render_visual(&Canvas(true), &selected).is_ok());
    assert!(render_visual(&Canvas(false), &selected).is_err());
    assert!(render_visual(&Canvas(true), &json!({"page":1,"scope":"selection"})).is_err());
}

#[test]
fn quoted_multibyte_previews_fit_the_serialized_receipt_limit() {
    let text = super::receipt(Ok(serde_json::json!({"text": "\\\"界".repeat(24*1024)})));
    assert!(text.len() <= 64 * 1024);
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["truncated"], true);
    assert!(v["preview"].as_str().unwrap().ends_with(['界', '\\', '"']));
}
