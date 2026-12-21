use super::*;

#[test]
fn enter_keeps_the_visible_candidate_across_a_revision_or_stays_unsent_if_removed() {
    #[derive(Clone, Copy)]
    struct English;
    impl crate::Labels for English {
        fn tr(self, key: &str) -> &str {
            key
        }
    }
    struct Document {
        revision: u64,
        names: Vec<String>,
    }
    impl Host for Document {
        fn app_name(&self) -> &'static str {
            "Fixture"
        }
        fn target(&self) -> String {
            self.revision.to_string()
        }
        fn tools(&self) -> Vec<crate::Tool> {
            Vec::new()
        }
        fn call(&mut self, _: &str, _: &serde_json::Value) -> Result<serde_json::Value, String> {
            panic!("completion never dispatches a tool")
        }
        fn reference(&self, _: &str) -> Option<serde_json::Value> {
            None
        }
        fn references(&self) -> &'static [&'static str] {
            &[]
        }
        fn completion(&self, text: &str, _: usize) -> Option<Completion> {
            Some(Completion { span: 0..text.len(), prefix: text.into(), context: Some((1, self.revision)) })
        }
        fn candidates(&self, _: &Completion) -> Vec<String> {
            self.names.clone()
        }
    }
    for (removed, edited, key) in [(false, false, Key::Enter), (true, false, Key::Enter), (false, true, Key::Enter), (false, true, Key::Tab)] {
        let ctx = egui::Context::default();
        let mut composer = Composer { text: "@read Sa".into(), ..Default::default() };
        let mut doc = Document { revision: 1, names: vec!["@read 'Sales North'!".into(), "@read 'Sales East'!".into()] };
        composer.request_focus();
        let frame = |composer: &mut Composer, doc: &Document, events| {
            let mut submitted = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640., 480.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    submitted = composer.show(ui, true, English, doc);
                },
            );
            output.textures_delta.clear();
            submitted
        };
        frame(&mut composer, &doc, vec![]);
        composer.picker.as_mut().unwrap().selected = 1;
        doc.revision += 1;
        if removed {
            doc.names.pop();
        }
        let mut events = Vec::new();
        if edited {
            events.push(egui::Event::Text(" ".into()));
        }
        events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
        let result = frame(&mut composer, &doc, events);
        assert!(result.is_none());
        assert_eq!(
            composer.text,
            if edited {
                "@read Sa "
            } else if removed {
                "@read Sa"
            } else {
                "@read 'Sales East'!"
            }
        );
    }
}

#[test]
fn completion_respects_prose_boundaries_and_existing_command_arguments() {
    let choices = ["documentary", "document"];
    for text in ["help+@doc", "user@doc", "\\@doc", "```rs\n@doc", "~~~\n@doc"] {
        assert!(completions(text, text.len(), &choices).is_none(), "{text}");
    }
    assert!(completions("`@doc", 5, &choices).is_some());
    assert!(completions("Say ` @doc `", 10, &choices).is_none());
    assert_eq!(completions("(@document", 10, &choices).unwrap().1, ["document", "documentary"]);
    let escaped = r"\` see @doc";
    assert!(completions(escaped, escaped.len(), &choices).is_some());
    let mut draft = String::from("/mode write");
    draft.replace_range(..completion_end(&draft, 3, true), "/mode read");
    assert_eq!(draft, "/mode read");
    let mut prose = String::from("See @documen later.");
    prose.replace_range(4..completion_end(&prose, 7, false), "@document");
    assert_eq!(prose, "See @document later.");
}
