//! Bounded reads and user-facing commands against the open WordCraft document.
#[cfg(all(test, not(target_arch = "wasm32")))]
mod parity;

use crate::WordApp;
use craft_ai_agents::regex;
use craft_ai_agents::wingman::{Host, Tool, commands::Action};
mod catalog;
use catalog::{COMMANDS, custom_description};

use serde_json::{Value, json};
use wordcraft_doc::{Block, Blocks};

mod writing;
pub(crate) use writing::Writing;

impl WordApp {
    pub(crate) fn sync_wingman_project(&mut self) {
        let mut chat = std::mem::take(&mut self.wingman);
        chat.sync_project(self);
        self.wingman = chat;
    }
    pub(crate) fn wingman_tile(&mut self, ui: &mut egui::Ui, band: egui::Rect, compact: bool) {
        craft_ai_agents::wingman::dock::centered_tile(ui, band, &mut self.wingman_open, &mut self.wingman, tl!("Wingman").as_ref(), compact);
    }

    pub(crate) fn wingman_pane(&mut self, ui: &mut egui::Ui) {
        if !self.ui.show_wingman || !self.wingman_open {
            return;
        }
        let mut wingman = std::mem::take(&mut self.wingman);
        let launcher = craft_ai_agents::wingman::dock::ribbon_id(ui);
        let fill = ui.visuals().panel_fill;
        if craft_ai_agents::wingman::dock::right(ui, "wingman-pane", 160.0, fill, launcher, |ui| {
            self.attachment_row(ui);
            wingman.show(ui, self)
        }) {
            self.wingman_open = false;
        }
        self.wingman = wingman;
    }
}

/// Find the first matching paragraph in a body block, including tables nested in cells.
fn excerpt(block: &Block, query: &regex::Regex, path: &mut Vec<usize>) -> Option<Value> {
    match block {
        Block::Para(p) => {
            let text = p.plain_text();
            let hit = query.find(&text)?;
            let from = text.ceil_char_boundary(hit.start().saturating_sub(120));
            let to = text.floor_char_boundary((hit.end() + 240).min(from + 2048).min(text.len()));
            Some(json!({"block":path[0],"path":path,"excerpt":&text[from..to]}))
        }
        Block::Table(t) => {
            for (r, row) in t.rows.iter().enumerate() {
                for (c, cell) in row.cells.iter().enumerate() {
                    for (b, child) in cell.blocks.iter().enumerate() {
                        path.extend([r, c, b]);
                        if let Some(found) = excerpt(child, query, path) {
                            return Some(found);
                        }
                        path.truncate(path.len() - 3);
                    }
                }
            }
            None
        }
    }
}

fn block_page(blocks: &Blocks, start: usize, count: usize, query: Option<&regex::Regex>) -> Value {
    let mut found = Vec::new();
    let mut bytes = 0;
    let mut next = start.min(blocks.len());
    for (i, b) in blocks.iter().enumerate().skip(start).take(256) {
        let before = found.len();
        next = i + 1;
        if let Some(query) = query {
            if let Some(hit) = excerpt(b, query, &mut vec![i]) {
                found.push(hit)
            }
        } else {
            found.push(block_slice(b, i, 0));
        }
        if let Some(item) = found.last().filter(|_| found.len() > before) {
            let cost = item.to_string().len();
            if bytes + cost > 24 * 1024 && found.len() > 1 {
                found.pop();
                next = i;
                break;
            }
            bytes += cost;
        }
        if found.len() >= count {
            break;
        }
    }
    json!({"blocks":found,"next":(next<blocks.len()).then_some(next),"total":blocks.len()})
}

fn block_slice(block: &Block, index: usize, offset: usize) -> Value {
    fn append(text: &str, out: &mut String, skip: &mut usize) -> bool {
        for ch in text.chars() {
            if *skip > 0 {
                *skip -= 1;
                continue;
            }
            if out.len() + ch.len_utf8() > 2048 {
                return false;
            }
            out.push(ch);
        }
        true
    }
    fn walk(block: &Block, out: &mut String, skip: &mut usize) -> bool {
        match block {
            Block::Para(p) => append(&p.plain_text(), out, skip),
            Block::Table(table) => {
                for row in &table.rows {
                    for cell in &row.cells {
                        for child in &cell.blocks {
                            if !walk(child, out, skip) || !append(" ", out, skip) {
                                return false;
                            }
                        }
                        if !append("\t", out, skip) {
                            return false;
                        }
                    }
                    if !append("\n", out, skip) {
                        return false;
                    }
                }
                true
            }
        }
    }
    let mut text = String::new();
    let mut skip = offset;
    let complete = walk(block, &mut text, &mut skip);
    let next = (!complete).then_some(offset + text.chars().count());
    json!({"block":index,"kind":if block.as_para().is_some(){"paragraph"}else{"table"},"text":text,"truncated":!complete,
        "nextChar":next,"continue":next.map(|n|json!({"tool":"document_readBlockText","arguments":{"start":index,"charOffset":n}}))})
}

impl Host for WordApp {
    fn project_sidecar(&self) -> Option<craft_ai_agents::wingman::project::SidecarTarget> {
        self.has_document().then(|| craft_ai_agents::wingman::project::SidecarTarget { path: self.session.path.clone(), reset: false })
    }
    fn project_pane_open(&self) -> bool {
        self.wingman_open
    }
    fn project_key(&self) -> Option<String> {
        self.has_document().then(|| self.session.document_id().to_string())
    }
    fn load_project_conversations(&self, key: &str) -> Result<Option<Value>, String> {
        self.session.project_conversations(key)
    }
    fn store_project_conversations(&mut self, key: &str, value: Value) -> Result<(), String> {
        self.session.set_project_conversations(key, value)
    }
    fn app_name(&self) -> &'static str {
        "WordCraft"
    }

    fn supports_visual(&self) -> bool {
        self.has_document()
    }

    fn visual_png(&self) -> Result<Vec<u8>, String> {
        if !self.has_document() {
            return Err("No document is active".into());
        }
        let layout = self.session.export_layout();
        let (first, _) = self.session.current_pages(&layout);
        let page = layout.pages.get(first).ok_or("No rendered page for the selection")?;
        let size = page.w.max(page.h);
        if !size.is_finite() || size <= 0.0 {
            return Err("Invalid page dimensions".into());
        }
        let img = wordcraft_render::render_page(&self.session.doc, page, (1024.0 / size).min(2.0), &Default::default());
        Ok(img.to_png())
    }

    fn initial_scope(&self) -> (String, String) {
        (self.target(), self.session.document_id().to_string())
    }

    fn target(&self) -> String {
        format!(
            "{}:{}:{:?}:{:?}:{:?}:{:?}:{:?}:{}",
            self.session.document_id(),
            self.session.project_content_revision(),
            self.session.sel,
            self.session.also_selected,
            self.session.member,
            self.session.cell_range(),
            self.session.column,
            self.picture_token()
        )
    }

    fn tools(&self) -> Vec<Tool> {
        COMMANDS
            .iter()
            .filter_map(|a| {
                if let Some(desc) = custom_description(a.id) {
                    return Some(a.tool(desc));
                }
                let cmd = self.session.registry.get(a.id)?;
                Some(a.tool(&format!("{}. {}", cmd.label, cmd.params)))
            })
            .collect()
    }

    fn reference(&self, name: &str) -> Option<Value> {
        if !self.has_document() {
            return None;
        }
        match name {
            "attachment" => Some(self.image_info()),
            "document" | "editor" => {
                Some(json!({"title":self.title_stem(),"blocks":self.session.doc.body.len(),"comments": self.session.doc.comments.len()}))
            }
            "selection" => {
                let text = self.session.selected_text();
                let chars = text.chars().count();
                Some(json!({"range":self.session.sel,"text":text.chars().take(8192).collect::<String>(),"characters":chars,"truncated":chars>8192,
                    "more":"Narrow the selection or use document_readBlocks and document_readBlockText for complete text."}))
            }
            _ => None,
        }
    }

    fn references(&self) -> &'static [&'static str] {
        &["document", "editor", "selection", "attachment"]
    }

    fn call(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        if !self.has_document() || self.ui.backstage || !self.dialog_host.is_empty() {
            return Err("Return to the document editor first".into());
        }
        let a = Action::find(COMMANDS, name)?;
        a.validate(args)?;
        let start = usize::try_from(args["start"].as_u64().unwrap_or(0)).map_err(|_| "Block index exceeds this platform's range")?;
        match a.id {
            "review.wordCount" => Ok(wordcraft_engine::cmd::review::word_count_snapshot(&mut self.session)),
            "format.state" => Ok(wordcraft_engine::cmd::format::state(&self.session)),
            "styles.list" => Ok(wordcraft_engine::cmd::para::style_list(&self.session)),
            "picture.useAttachment" => self.use_word_picture(args),
            "document.wordOccurrence" => {
                let (start, end) = self.occurrence(args)?;
                Ok(json!({"start":start,"end":end}))
            }
            "text.insertAtWord" => {
                let (start, end) = self.occurrence(args)?;
                let at = match args["side"].as_str() {
                    Some("after") => end,
                    Some("before") => start,
                    _ => return Err("Use before or after.".into()),
                };
                self.session.close_typing();
                let r = self.execute(
                    "text.insertAtPosition",
                    json!({"at":at,"text":args["text"],"paragraphs":args["paragraphs"].as_bool().unwrap_or(false),"raw":true}),
                );
                self.session.close_typing();
                r
            }
            "document.readBlocks" => Ok(block_page(&self.session.doc.body, start, args["limit"].as_u64().unwrap_or(12).clamp(1, 32) as usize, None)),
            "document.readBlockText" => {
                let block = self.session.doc.body.get(start).ok_or("No such body block")?;
                let offset =
                    usize::try_from(args["charOffset"].as_u64().unwrap_or(0)).map_err(|_| "Character offset exceeds this platform's range")?;
                Ok(block_slice(block, start, offset))
            }
            "document.searchBody" => {
                let q = args["text"].as_str().unwrap_or("");
                if q.is_empty() {
                    return Err("Supply nonempty search text".into());
                }
                let pattern = regex::RegexBuilder::new(&regex::escape(q)).case_insensitive(true).build().map_err(|e| e.to_string())?;
                Ok(block_page(&self.session.doc.body, start, 32, Some(&pattern)))
            }
            "document.comments" => {
                let comments = &self.session.doc.comments;
                let offset = args["charOffset"].as_u64().unwrap_or(0) as usize;
                let mut rows = Vec::new();
                let mut bytes = 0;
                let mut next = None;
                for (index, (id, c)) in comments.iter().enumerate().skip(start).take(32) {
                    let text = self.session.doc.plain_text(wordcraft_doc::StoryRef::Part(c.part));
                    let skip = if index == start { offset } else { 0 };
                    let chunk: String = text.chars().skip(skip).take(2048).collect();
                    let end = skip + chunk.chars().count();
                    let more = text.chars().count() > end;
                    let row = json!({"id":id,"author":c.author.chars().take(256).collect::<String>(),"resolved":c.resolved,"text":chunk,"charOffset":skip,"truncated":more});
                    let size = row.to_string().len();
                    let candidate = if more {
                        Some(json!({"start":index,"charOffset":end}))
                    } else {
                        (index + 1 < comments.len()).then(|| json!({"start":index+1}))
                    };
                    let envelope = json!({"comments":[],"total":comments.len(),"continue":&candidate});
                    if !craft_ai_agents::wingman::arguments::page_fits(&envelope, bytes + size, rows.len() + 1, 48 * 1024) {
                        if rows.is_empty() {
                            return Err("This comment exceeds the page byte limit".into());
                        }
                        break;
                    }
                    rows.push(row);
                    bytes += size;
                    next = candidate;
                    if more {
                        break;
                    }
                }
                Ok(json!({"comments":rows,"total":comments.len(),"continue":next}))
            }
            _ => {
                if a.id == "review.deleteComment" {
                    let scopes = [args["id"].is_u64(), args["resolved"] == true, args["all"] == true];
                    if scopes.into_iter().filter(|v| *v).count() != 1 {
                        return Err("Choose one comment id, resolved:true, or all:true.".into());
                    }
                }
                if a.id == "design.pageColor" && args["color"].as_str().and_then(wordcraft_doc::props::Rgb::parse).is_none() {
                    return Err("Use an RGB hex color".into());
                }
                if a.id == "insert.table" && (!matches!(args["rows"].as_u64(), Some(1..=100)) || !matches!(args["cols"].as_u64(), Some(1..=63))) {
                    return Err("Use 1–100 rows and 1–63 columns".into());
                }
                let mut params = args.clone();
                if matches!(a.id, "edit.find" | "edit.replaceAll") {
                    for key in ["regex", "wildcards", "special", "wholeWord", "matchPrefix", "matchSuffix", "ignorePunct", "ignoreSpace"] {
                        params[key] = false.into();
                    }
                }
                if !a.writes() {
                    return self.execute(a.id, params);
                }
                // An agent edit has its own undo group; inspecting must not split the user's typing.
                self.session.close_typing();
                let answer = self.execute(a.id, params);
                self.session.close_typing();
                answer
            }
        }
    }
}
