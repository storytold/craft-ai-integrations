//! Read the active PDF and submit edits through its permission, undo and view-refresh path.
mod actions;
mod comments;
mod page_text;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod parity;

use crate::{PdfCraftApp, comments::CommentTool};
use craft_ai_agents::wingman::{Host, Tool};
mod catalog;
use catalog::TOOLS;

use pdfcraft_engine::{Edit, NewAnnotation, NoteIcon, Shape};
use serde_json::{Value, json};

mod attachments;
pub(crate) use attachments::Attachments;

struct PdfHost<'a> {
    app: &'a mut PdfCraftApp,
    ctx: egui::Context,
}

impl PdfCraftApp {
    pub(crate) fn wingman_pane(&mut self, ui: &mut egui::Ui) {
        let mut chat = std::mem::take(&mut self.wingman);
        chat.sync_project(&mut PdfHost { app: self, ctx: ui.ctx().clone() });
        self.wingman = chat;
        if !self.show_wingman || self.full_screen_document() || self.hidden_interface().window_ui {
            if self.wingman_open {
                self.wingman.close();
                self.wingman_open = false;
            }
            return;
        }
        if !self.wingman_open {
            return;
        }
        let mut wingman = std::mem::take(&mut self.wingman);
        let fill = ui.visuals().panel_fill;
        let closed = craft_ai_agents::wingman::dock::right(ui, "wingman-pane", 1.0, fill, self.wingman_launcher, |ui| {
            self.wingman_attachment_bar(ui);
            let mut host = PdfHost { app: self, ctx: ui.ctx().clone() };
            wingman.show(ui, &mut host)
        });
        self.wingman = wingman;
        if closed {
            self.wingman_open = false;
        }
    }
}

impl Host for PdfHost<'_> {
    fn project_sidecar(&self) -> Option<craft_ai_agents::wingman::project::SidecarTarget> {
        let doc = self.app.session.get(self.app.active_ids()?.1)?;
        Some(craft_ai_agents::wingman::project::SidecarTarget { path: doc.path.as_ref().map(Into::into), reset: doc.project_conversations_reset() })
    }
    fn project_pane_open(&self) -> bool {
        self.app.wingman_open
    }
    fn project_key(&self) -> Option<String> {
        self.app.active_ids().and_then(|(_, id)| self.app.session.get(id)).map(|d| d.project_conversation_key())
    }
    fn load_project_conversations(&self, key: &str) -> Result<Option<Value>, String> {
        self.app.session.project_conversations(key)
    }
    fn project_conversations_revoked(&self, key: &str) -> bool {
        self.app.session.project_conversations_revoked(key)
    }
    fn store_project_conversations(&mut self, key: &str, value: Value) -> Result<(), String> {
        self.app.session.set_project_conversations(key, value)
    }
    fn app_name(&self) -> &'static str {
        "PdfCraft"
    }

    fn supports_visual(&self) -> bool {
        self.app.active_ids().and_then(|(_, id)| self.app.session.get(id)).is_some_and(|d| d.allows_copying())
    }

    fn visual_png(&self) -> Result<Vec<u8>, String> {
        let (i, _) = self.app.active_ids().ok_or("No PDF is active")?;
        self.visual_page_png(self.app.views[i].current() + 1)
    }
    fn visual_pages(&self) -> Option<usize> {
        let (_, id) = self.app.active_ids()?;
        Some(self.app.session.get(id)?.info.pages.len())
    }
    fn visual_page_png(&self, number: usize) -> Result<Vec<u8>, String> {
        let (_, id) = self.app.active_ids().ok_or("No PDF is active")?;
        let doc = self.app.session.get(id).ok_or("Document closed")?;
        doc.check_copying().map_err(|e| e.to_string())?;
        let page = number.checked_sub(1).ok_or("Pages start at 1")?;
        let info = doc.info.pages.get(page).ok_or("No current page")?;
        let size = f64::from(info.width.max(info.height));
        // The native exporter clamps at 18 DPI. Refuse oversized pages rather than silently
        // allocating an unbounded preview when that lower bound exceeds our pixel budget.
        if !size.is_finite() || !(0.0..=4096.0).contains(&size) || size == 0.0 {
            return Err("Page is too large to preview safely".into());
        }
        let mut exporter = pdfcraft_engine::export::Exporter::new(doc);
        for long_edge in [1920., 1440., 960., 720.] {
            let png = exporter.png(page, (72.0 * long_edge / size).clamp(18.0, 216.0))?;
            if png.len() <= 4 * 1024 * 1024 {
                return Ok(png);
            }
        }
        Err("Rendered scan exceeds the visual transfer limit".into())
    }
    fn initial_scope(&self) -> (String, String) {
        (
            self.target(),
            self.app
                .active_ids()
                .and_then(|(_, id)| self.app.session.get(id).map(|doc| format!("{}:{}", id.0, doc.project_content_generation())))
                .unwrap_or_default(),
        )
    }

    fn target(&self) -> String {
        let Some((i, id)) = self.app.active_ids() else { return String::new() };
        let Some(doc) = self.app.session.get(id) else { return String::new() };
        let view = &self.app.views[i];
        format!(
            "{}:{}:{}:{:?}:{:?}:{:?}:{}",
            id.0,
            doc.project_content_generation(),
            view.current(),
            view.selected.items,
            view.session.text.selection,
            view.session.comments.primary(),
            self.app.wingman_files.version()
        )
    }
    fn tools(&self) -> Vec<Tool> {
        if self.app.active_ids().is_none() {
            return Vec::new();
        }
        TOOLS.iter().map(|(a, description)| a.tool(description)).collect()
    }
    fn references(&self) -> &'static [&'static str] {
        &["document", "page", "selection", "attachment"]
    }
    fn reference(&self, name: &str) -> Option<Value> {
        let (i, id) = self.app.active_ids()?;
        let doc = self.app.session.get(id)?;
        let view = &self.app.views[i];
        let n = view.current();
        match name {
            "attachment" => Some(self.app.wingman_files.info(id)),
            "document" => Some(
                json!({"name":doc.name,"pages":doc.info.pages.len(),"currentPage":n+1,"copyAllowed":doc.allows_copying(),"assembleAllowed":doc.allows_assembly()}),
            ),
            "page" => doc.info.pages.get(n).map(|p| {
                let mut page = json!({"page":n+1,"width":p.width,"height":p.height,"crop":p.crop,"rotate":p.rotation});
                if doc.allows_copying() {
                    page["label"] = json!(p.label);
                }
                page
            }),
            "selection" if doc.allows_copying() => Some(json!({"pages":view.target_pages().into_iter().take(128).map(|n|n+1).collect::<Vec<_>>(),
                "annotation":view.session.comments.primary().map(|(p,i)|json!({"page":p+1,"index":i})),
                "text":view.selected_text().map(|t|t.chars().take(8192).collect::<String>())})),
            _ => None,
        }
    }
    fn call(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        self.dispatch(name, args)
    }
}
impl PdfHost<'_> {
    fn apply(&mut self, edit: Edit) -> Result<Value, String> {
        if self.app.apply_edit(&self.ctx, edit) {
            Ok(json!({"applied":true}))
        } else {
            Err("PDFCraft refused this edit. Check document permissions and the target.".into())
        }
    }
}
fn checked_box(v: &Value, bounds: [f64; 4]) -> Result<[f64; 4], String> {
    let [x, y, r, b] = serde_json::from_value::<[f64; 4]>(v.clone()).map_err(|_| "Expected four coordinates")?;
    if !(bounds[0] <= x && x < r && r <= bounds[2] && bounds[1] <= y && y < b && b <= bounds[3]) {
        return Err("Rectangle must have positive area and lie within the page".into());
    }
    Ok([x, y, r, b])
}
