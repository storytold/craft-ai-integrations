use super::{Completion, Mode, Tool, compact, composer, references, session};
use serde_json::{Value, json};

/// Shared host methods for editors with a tabbed session. The key is a
/// document identity, never its path, title, selection, or edit revision.
#[macro_export]
macro_rules! tabbed_project {
    (key: $key:ident $(.$member:tt)*, pane: $pane:ident $(.$field:ident)*) => {
        fn project_sidecar(&self) -> Option<$crate::project::SidecarTarget> {
            Some($crate::project::SidecarTarget { path: self.session.active()?.path.as_ref().map(Into::into), reset: false })
        }
        fn project_pane_open(&self) -> bool {
            self.$pane$(.$field)*
        }
        fn project_key(&self) -> Option<String> {
            self.session.active().map(|d| d.$key$(.$member)*.to_string())
        }
        fn load_project_conversations(&self, key: &str) -> Result<Option<serde_json::Value>, String> {
            self.session.project_conversations(key)
        }
        fn store_project_conversations(&mut self, key: &str, value: serde_json::Value) -> Result<(), String> {
            self.session.set_project_conversations(key, value)
        }
    };
}

/// The app owns its edit dispatcher, undo stack and current document. No filesystem or
/// desktop control is implicitly granted by implementing this interface.
pub trait Host<S: Default = ()>: Sized {
    fn app_name(&self) -> &'static str;
    /// Stable identity of an open project, independent of its name, selection or edit revision.
    fn project_key(&self) -> Option<String> {
        None
    }
    /// Only the editor supplies this path; model arguments never select a session file.
    fn project_sidecar(&self) -> Option<super::project::SidecarTarget> {
        None
    }
    fn project_pane_open(&self) -> bool {
        true
    }
    fn project_storage_notice(&self) -> &'static str {
        if cfg!(target_arch = "wasm32") {
            "Browser files do not grant access to adjacent files. Use Threads → Session JSON to export or import chats separately from the project."
        } else {
            "Chats are saved separately as <project filename>-wingman.json beside the project. Save an untitled project first. Share the session file only if you want to share its chats."
        }
    }
    /// Explicit privacy resets revoke recovery too; merely closing a project does not.
    fn project_conversations_revoked(&self, _key: &str) -> bool {
        false
    }
    fn load_project_conversations(&self, _key: &str) -> Result<Option<Value>, String> {
        Ok(None)
    }
    fn store_project_conversations(&mut self, _key: &str, _value: Value) -> Result<(), String> {
        Err("This document cannot store conversations.".into())
    }
    /// Include document identity, revision and selection so previously offered actions
    /// cannot silently land on a different target while awaiting a model or approval.
    fn target(&self) -> String;
    fn tools(&self) -> Vec<Tool>;
    fn call(&mut self, name: &str, args: &Value) -> Result<Value, String>;
    fn reference(&self, name: &str) -> Option<Value>;
    fn references(&self) -> &'static [&'static str];
    /// Additional host-specific context; the runtime still validates permission, offers and target identity.
    fn begin(&self, _state: &mut S) -> Result<(), String> {
        Ok(())
    }
    fn initial_scope(&self) -> (String, String) {
        let target = self.target();
        (target.clone(), target)
    }
    /// A cheap optional check while showing a physical confirmation. Native dispatch always
    /// repeats both target and editor-modal checks before granting any operation.
    fn approval_target_ready(&self, _state: &S, _target: &str, _name: &str, _external: bool) -> bool {
        true
    }
    fn matches_target(&self, _state: &S, target: &str) -> bool {
        self.target() == target
    }
    /// Rebind after a native call. A revision-only change need not invalidate a reviewed batch;
    /// a different destination always cancels its remaining calls.
    fn rebind(&self, _state: &mut S, target: &mut String, destination: &mut String) -> Result<bool, String> {
        let (next, next_destination) = self.initial_scope();
        let changed = *destination != next_destination;
        *target = next;
        *destination = next_destination;
        Ok(changed)
    }
    fn dispatch_ready(&self, _name: &str, _external: bool) -> Result<(), String> {
        Ok(())
    }
    fn physical_input(&self) -> bool {
        true
    }
    fn shortcuts_available(&self) -> bool {
        true
    }
    fn add_instructions(&self, _tools: bool, _system: &mut String) {}
    fn summary_guide(&self) -> &'static str {
        compact::GUIDE
    }
    fn help(&self) -> String {
        format!(
            "References: {}. Commands: /new, /clear, /compact, /settings, /licenses, /mode {}. Ctrl+O expands tool results; Ctrl+T shows reasoning.",
            self.references().iter().map(|r| format!("@{}", r.trim_start_matches('@'))).collect::<Vec<_>>().join(", "),
            Mode::OPTIONS
        )
    }
    fn attachments(&self, text: &str) -> Result<Vec<Value>, String> {
        session::mentions(text, self.references())
            .into_iter()
            .map(|r| {
                self.reference(r.trim_start_matches('@'))
                    .map(|data| json!({"reference":r,"data":data}))
                    .ok_or_else(|| format!("No live context for {r}."))
            })
            .collect()
    }
    fn mention_spans(&self, text: &str) -> Vec<std::ops::Range<usize>> {
        let mut spans = Vec::new();
        references::matching(text, self.references(), |r, _| spans.push(r));
        spans
    }
    fn completion(&self, text: &str, cursor: usize) -> Option<Completion> {
        composer::query(text, cursor, self.references())
    }
    fn candidates(&self, query: &Completion) -> Vec<String> {
        composer::choices(query, self.references())
    }
    fn hint(&self, _choice: &str) -> &str {
        ""
    }
    /// Optional dynamic, domain-specific catalog. Returning Some also delegates tab dispatch to the host.
    fn menu(&self, _state: &S, _mode: Mode) -> Option<Vec<Tool>> {
        None
    }
    fn issued(&self, _state: &mut S, _names: &std::collections::BTreeSet<String>) {}
    fn location(&self, _state: &S) -> Option<(&str, Option<&str>)> {
        None
    }
    fn external_section(&self, _state: &S, section: &str) -> bool {
        section == "External tools"
    }
    /// Returning None yields until the next UI tick without another provider round.
    fn poll_call(&mut self, _state: &mut S, name: &str, args: &Value, _mode: Mode, _approved_write: bool) -> Result<Option<Value>, String> {
        self.call(name, args).map(Some)
    }
    fn result_caption(&self, _state: &S, _name: &str, _data: &Value) -> Option<String> {
        None
    }
    fn wrap_result(&self, data: Value) -> Value {
        data
    }
    fn activity(&self, _state: &S) -> &str {
        "Working…"
    }
    fn selection_label(&self) -> Option<String> {
        None
    }
    fn review_note(&self, _name: &str) -> &str {
        ""
    }
    fn guide(&self, _ui: &mut egui::Ui, _l: impl crate::Labels) -> bool {
        false
    }
    /// Optional native syntax colors for host-specific source such as workbook formulas.
    fn highlight(&self, _ui: &egui::Ui, _language: &str, _source: &str, _font: &egui::FontId, _width: f32) -> Option<egui::text::LayoutJob> {
        None
    }
    fn code_colors(&self, ui: &egui::Ui) -> (egui::Color32, egui::Color32) {
        (ui.visuals().extreme_bg_color, ui.visuals().selection.stroke.color)
    }
    fn visual_description(&self, _ctx: &egui::Context, args: &Value) -> Result<String, String> {
        if session::asks_for_selection(self, args) {
            Ok("Selected content".into())
        } else if let Some(p) = args["page"].as_u64() {
            Ok(format!("Page {p}"))
        } else {
            Ok("Current document".into())
        }
    }
    /// Visuals are always individually approved and never retained in a replayable exchange.
    fn poll_visual(&mut self, _state: &mut S, _ctx: &egui::Context, args: &Value, model: &str) -> Result<Option<Preview>, String>
    where
        Self: Sized,
    {
        let (message, tokens, mut receipt) = session::document_preview(model, session::render_visual(self, args)?)?;
        if session::asks_for_selection(self, args) {
            receipt["scope"] = json!("selection");
            if let Some([x, y, width, height]) = self.visual_selection_bounds() {
                receipt["sourceRect"] = json!({"x":x,"y":y,"width":width,"height":height});
            }
        }
        Ok(Some(Preview { message, tokens, receipt }))
    }
    /// Provide a bounded render of the native editing surface, only after explicit consent.
    fn supports_visual(&self) -> bool {
        false
    }
    /// A page-aware host may render an explicitly approved one-based page without changing the view.
    fn visual_pages(&self) -> Option<usize> {
        None
    }
    fn visual_page_png(&self, page: usize) -> Result<Vec<u8>, String> {
        Err(format!("Cannot preview page {page} in this editor."))
    }
    fn visual_png(&self) -> Result<Vec<u8>, String> {
        Err("This editor has no visual snapshot.".into())
    }
    /// A selection preview contains only the selected content, including nonrectangular masks.
    fn supports_visual_selection(&self) -> bool {
        false
    }
    fn visual_defaults_to_selection(&self) -> bool {
        false
    }
    /// Source x, y, width and height in document pixels before thumbnail scaling.
    fn visual_selection_bounds(&self) -> Option<[i32; 4]> {
        None
    }
    fn visual_selection_png(&self) -> Result<Vec<u8>, String> {
        Err("This editor has no selection preview.".into())
    }
}

pub struct Preview {
    pub message: Value,
    pub tokens: usize,
    pub receipt: Value,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    #[test]
    fn tab_switch_saves_to_the_original_identity_even_for_identical_paths() {
        #[derive(Default)]
        struct Session {
            doc: (u64,),
            path: Option<String>,
            data: std::collections::BTreeMap<String, Value>,
        }
        impl Session {
            fn active(&self) -> Option<&Self> {
                (self.doc.0 != 0).then_some(self)
            }
            fn project_conversations(&self, key: &str) -> Result<Option<Value>, String> {
                Ok(self.data.get(key).cloned())
            }
            fn set_project_conversations(&mut self, key: &str, value: Value) -> Result<(), String> {
                self.data.insert(key.into(), value);
                Ok(())
            }
        }
        struct Pane {
            open: bool,
        }
        struct Editor {
            session: Session,
            pane: Pane,
        }
        impl Editor {
            crate::tabbed_project!(key: doc.0, pane: pane.open);
        }
        let mut app = Editor { session: Session::default(), pane: Pane { open: true } };
        assert!(app.project_pane_open() && app.project_sidecar().is_none());
        app.session.path = Some("shared.project".into());
        app.session.doc.0 = 1;
        let previous = app.project_key().unwrap();
        app.session.doc.0 = 2;
        app.store_project_conversations(&previous, json!("old draft")).unwrap();
        assert_eq!(app.load_project_conversations(&app.project_key().unwrap()).unwrap(), None);
        assert_eq!(app.load_project_conversations(&previous).unwrap(), Some(json!("old draft")));
    }
}
