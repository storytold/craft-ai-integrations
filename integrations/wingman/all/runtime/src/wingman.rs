pub mod compact;
mod composer;
mod context_meter;
mod display;
mod equation;
#[cfg(test)]
mod host_tests;
mod math;
pub mod math_preview;
#[cfg(not(target_arch = "wasm32"))]
pub mod mcp;
pub mod mermaid;
pub mod message_math;
mod message_view;
mod panel;
pub mod project;
pub use composer::{Completion, Composer};
pub use display::dock_owns_focus;
pub mod pixels;
pub mod provider;
mod references;
pub use references::{markdown_code_ranges, reference_tokens};
mod session;
pub mod snap;
mod transcript;

mod suggestions;
pub use provider::set_config_dir;
use provider::{Agent, ToolCall};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
pub use suggestions::Suggestions;
pub use transcript::{assistant_parts, message_parts};

/// The app owns its edit dispatcher, undo stack and current document. No filesystem or
/// desktop control is implicitly granted by implementing this interface.
pub trait Host<S: Default = ()>: Sized {
    fn app_name(&self) -> &'static str;
    /// Stable identity of an open project, independent of its name, selection or edit revision.
    fn project_key(&self) -> Option<String> {
        None
    }
    fn project_storage_notice(&self) -> &'static str {
        "Save in this editor's native project format to retain conversations. Sharing the project also shares its chats."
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

#[derive(Clone)]
pub struct Tool {
    name: String,
    description: String,
    parameters: Value,
    writes: bool,
    section: String,
}
impl Tool {
    pub fn new(name: &str, description: &str, parameters: Value, writes: bool) -> Self {
        Self { name: name.into(), description: description.into(), parameters, writes, section: if writes { "Edit" } else { "Inspect" }.into() }
    }
    pub fn section(mut self, name: &str) -> Self {
        self.section = name.into();
        self
    }
    /// Provider-facing function identifier.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Whether this tool requires edit access to the document.
    pub fn writes(&self) -> bool {
        self.writes
    }
    fn schema(&self) -> Value {
        json!({"type":"function","function":{"name":self.name,"description":self.description,"parameters":self.parameters}})
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    Chat,
    #[default]
    Read,
    Edit,
    Mcp,
}

impl Mode {
    #[cfg(not(target_arch = "wasm32"))]
    const OPTIONS: &str = "chat|read|write|mcp";
    #[cfg(target_arch = "wasm32")]
    const OPTIONS: &str = "chat|read|write";
    pub fn writes(self) -> bool {
        matches!(self, Self::Edit | Self::Mcp)
    }
    fn initial(agent: Option<&Agent>) -> Self {
        match agent.and_then(|a| a.default_profile.as_deref()) {
            Some("write") => Self::Edit,
            Some("write_mcp") if !cfg!(target_arch = "wasm32") => Self::Mcp,
            Some("minimal") => Self::Chat,
            _ => Self::Read,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Chat => "Chat only",
            Self::Read => "Read only",
            Self::Edit => "Read / write",
            Self::Mcp => "Read / write / MCP",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ToolRounds(Option<usize>);

impl Default for ToolRounds {
    fn default() -> Self {
        Self(Some(12))
    }
}

impl ToolRounds {
    fn final_request(self, completed: usize) -> bool {
        self.0.is_some_and(|limit| completed >= limit.saturating_sub(1))
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Approval {
    #[default]
    Ask,
    AlwaysAllow,
}

impl Approval {
    fn choose(&mut self, next: Self, pending: Option<&mut Self>) {
        *self = next;
        // An in-flight turn can lose standing consent, never acquire or regain it.
        if next == Self::Ask
            && let Some(turn) = pending
        {
            *turn = Self::Ask;
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Ask => "Ask every time",
            Self::AlwaysAllow => "Always allow",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct AgentKey(String, String, String, String, [u8; 32]);
impl From<&Agent> for AgentKey {
    fn from(a: &Agent) -> Self {
        Self(a.name.clone(), a.provider.clone(), a.model.clone(), a.endpoint.clone(), a.credential_identity)
    }
}

#[derive(Default)]
struct Thread {
    id: std::cell::OnceCell<String>,
    revision: u64,
    retained_tokens: std::cell::OnceCell<usize>,
    summary: String,
    history: VecDeque<Vec<Value>>,
    log: VecDeque<Line>,
    earlier: VecDeque<Line>,
    title: String,
    draft: String,
    owner: Option<AgentKey>,
    profile: Option<project::Profile>,
}
struct Line {
    view: message_view::MessageView,
    speaker: &'static str,
    text: String,
    references: Option<Vec<std::ops::Range<usize>>>,
    detail: Option<ToolDetail>,
}

struct ToolDetail {
    text: String,
    expanded: Option<bool>,
    call_id: Option<String>,
}

impl Thread {
    fn has_content(&self) -> bool {
        !self.log.is_empty() || !self.earlier.is_empty() || !self.history.is_empty() || !self.summary.is_empty() || !self.draft.is_empty()
    }
    fn line(&mut self, speaker: &'static str, text: impl Into<String>) {
        self.line_with_view(speaker, text.into(), Default::default());
    }

    fn line_with_view(&mut self, speaker: &'static str, text: String, view: message_view::MessageView) {
        let references = None;
        self.record(Line { view, speaker, text, references, detail: None });
    }

    fn tool(&mut self, speaker: &'static str, caption: impl Into<String>, details: String, call_id: Option<&str>) {
        self.record(Line {
            view: Default::default(),
            speaker,
            text: caption.into(),
            references: None,
            detail: Some(ToolDetail { text: details, expanded: None, call_id: call_id.map(str::to_owned) }),
        });
    }

    fn record(&mut self, line: Line) {
        self.revision = self.revision.wrapping_add(1);
        self.log.push_back(line);
        while self.log.len() > 160
            || (self.log.len() > 1
                && self
                    .log
                    .iter()
                    .map(|l| {
                        l.text.len()
                            + l.references.as_ref().map_or(0, |s| size_of_val(s.as_slice()))
                            + l.detail.as_ref().map_or(0, |d| d.text.len() + d.call_id.as_ref().map_or(0, String::len))
                    })
                    .sum::<usize>()
                    > 512 * 1024)
        {
            if let Some(line) = self.log.pop_front() {
                self.earlier.push_back(line);
            }
        }
    }
}

struct Turn<S> {
    state: S,
    guide: &'static str,
    custom_menu: bool,
    rendering: bool,
    destination: String,
    live_views: message_view::ReplyViews,
    agent: Agent,
    target: String,
    section: String,
    approval: Approval,
    rounds: usize,
    native: BTreeMap<String, bool>,
    #[cfg(not(target_arch = "wasm32"))]
    offered: mcp::Offered,
    wire: Vec<Value>,
    queue: VecDeque<ToolCall>,
    #[cfg(not(target_arch = "wasm32"))]
    external: Option<mcp::Pending>,
    manual_compact: bool,
    maintenance: Option<compact::Work>,
    overflow_retry: bool,
    final_answer: bool,
    job: Option<provider::Job>,
    partial: String,
    thinking: String,
    estimated: usize,
    fixed: usize,
    snap_cache: std::sync::Arc<std::sync::Mutex<snap::Cache>>,
    visual: Option<PendingVisual>,
}

struct PendingVisual {
    message: Value,
    tokens: usize,
    id: String,
    attached_receipt: String,
}

impl PendingVisual {
    fn mark_attached(&self, wire: &mut [Value]) -> bool {
        if let Some(tool) = wire.iter_mut().rev().find(|m| m["role"] == "tool" && m["tool_call_id"] == self.id.as_str()) {
            tool["content"] = Value::String(self.attached_receipt.clone());
            return true;
        }
        false
    }

    fn confirm(self, wire: &mut Vec<Value>, thread: &mut Thread) {
        if !self.mark_attached(wire) {
            wire.push(json!({"role":"user","content":format!("Approved preview delivery confirmed: {}", self.attached_receipt)}));
        }
        if let Some(detail) = thread.log.iter_mut().rev().filter_map(|l| l.detail.as_mut()).find(|d| d.call_id.as_deref() == Some(&self.id)) {
            detail.text = self.attached_receipt;
        }
    }
}

impl<S> Turn<S> {
    fn external_label(&self, name: &str) -> Option<(&str, &str)> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.offered.get(name).map(|e| e.parts())
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = name;
            None
        }
    }
    fn awaiting_external(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.external.is_some()
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }
}

#[derive(Default)]
pub struct Wingman<S: Default = ()> {
    loaded: bool,
    offline_fixture: bool,
    project_loaded: bool,
    project_binding: project::Binding,
    unsaved_projects: BTreeMap<String, project::Recovery>,
    history_revision: u64,
    #[cfg(target_arch = "wasm32")]
    settings_revision: u64,
    mode: Mode,
    approval: Approval,
    tool_rounds: ToolRounds,
    agents: Vec<Agent>,
    selected: usize,
    discovery: Option<provider::Discovery>,
    #[cfg(not(target_arch = "wasm32"))]
    mcp: mcp::Hub,
    #[cfg(target_arch = "wasm32")]
    config_editor: Option<provider::BrowserSettings>,
    thread: Thread,
    archives: VecDeque<Thread>,
    turn: Option<Turn<S>>,
    composer: Composer,
    guide_filter: String,
    note: String,
    show_tools: bool,
    show_thinking: bool,
}

impl<S: Default> Wingman<S> {
    /// Hosts that dispatch editor shortcuts before painting must leave the draft's keys alone.
    pub fn composer_focused(&self, ctx: &egui::Context) -> bool {
        self.composer.focused(ctx)
    }
    pub fn transcript_preferences(&self) -> (bool, bool) {
        (self.show_tools, self.show_thinking)
    }
    pub fn composer(&self) -> &Composer {
        &self.composer
    }
    pub fn focus_composer(&mut self) {
        self.composer.request_focus();
    }

    /// Close transports and release one-turn permissions without undoing completed user edits.
    pub fn close(&mut self) {
        self.composer.reset_focus();
        self.stop();
        self.approval = Approval::Ask;
        self.discovery = None;
        #[cfg(not(target_arch = "wasm32"))]
        self.mcp.disconnect();
        #[cfg(target_arch = "wasm32")]
        {
            self.config_editor = None;
        }
    }
    fn stop(&mut self) {
        if let Some(turn) = self.turn.take() {
            self.recover(turn, "Not applied: the turn was stopped.");
            self.thread.line("Wingman", "Stopped. Previously applied edits remain in the document.");
        }
    }
    fn recover(&mut self, turn: Turn<S>, reason: &str) {
        #[cfg(target_arch = "wasm32")]
        let external = None;
        #[cfg(not(target_arch = "wasm32"))]
        let external = turn.external.map(|mut e| {
            let outcome = e.poll();
            if !matches!(&outcome, Some(Ok(_))) {
                self.approval = Approval::Ask;
            }
            interrupted_external(&e.id, outcome)
        });
        if let Some(wire) = interrupted_history(turn.wire, external, turn.queue, reason) {
            self.thread.remember(wire);
        }
        self.thread.assistant_line("Assistant (partial)", &turn.thinking, &turn.partial, false, turn.live_views);
    }
    fn fresh(&mut self) {
        self.history_revision = self.history_revision.wrapping_add(1);
        self.close();
        self.thread.draft = std::mem::take(&mut self.composer.text);
        if self.thread.has_content() {
            if self.thread.title.is_empty() {
                self.thread.title = self.thread.draft.trim().lines().next().unwrap_or("Draft").chars().take(56).collect();
            }
            self.thread.owner = self.thread.owner.take().or_else(|| self.agents.get(self.selected).map(AgentKey::from));
            if self.thread.profile.is_none() {
                self.thread.profile =
                    self.agents.iter().find(|a| self.thread.owner.as_ref() == Some(&AgentKey::from(*a))).map(project::Profile::from);
            }
            self.archives.push_front(std::mem::take(&mut self.thread));
        }
        self.thread = Thread::default();
        self.composer = Composer::default();
        self.composer.request_focus();
        self.note.clear();
    }
    fn restore_thread(&mut self, mut thread: Thread) {
        self.fresh();
        self.composer.text = std::mem::take(&mut thread.draft);
        self.bind_saved_profile(&mut thread);
        self.thread = thread;
    }
    fn catalog(&mut self, agents: Vec<Agent>) {
        let old = self.agents.get(self.selected).map(AgentKey::from);
        let i = old.as_ref().and_then(|k| agents.iter().position(|a| AgentKey::from(a) == *k)).unwrap_or(0);
        if old != agents.get(i).map(AgentKey::from) && !(old.is_none() && self.project_loaded) {
            self.fresh();
            self.mode = Mode::initial(agents.get(i));
        }
        self.agents = agents;
        self.selected = i;
        if old.is_none() && self.project_loaded {
            let mut thread = std::mem::take(&mut self.thread);
            self.bind_saved_profile(&mut thread);
            self.thread = thread;
            for thread in &mut self.archives {
                thread.owner =
                    thread.profile.as_ref().and_then(|p| self.agents.iter().find(|a| project::Profile::from(*a) == *p)).map(AgentKey::from);
            }
        }
    }
    fn ensure_catalog(&mut self) {
        if self.offline_fixture {
            return;
        }
        #[cfg(target_arch = "wasm32")]
        if self.settings_revision != provider::settings_revision() {
            self.loaded = false;
        }
        if !self.loaded {
            self.reload();
        }
    }
    fn reload(&mut self) {
        if self.offline_fixture {
            return;
        }
        self.close();
        #[cfg(not(target_arch = "wasm32"))]
        self.mcp.reload();
        self.loaded = true;
        #[cfg(target_arch = "wasm32")]
        {
            self.settings_revision = provider::settings_revision();
        }
        match provider::load() {
            Ok(list) => {
                self.catalog(list);
                self.note.clear();
            }
            Err(e) => {
                self.catalog(vec![]);
                self.note = e;
            }
        }
    }
    fn change_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.close();
            self.mode = mode;
        }
    }
}
// This is bookkeeping only. Never dispatch calls when closing the exchange: the next
// user message needs the original receipts, not another attempt to perform those edits.
fn interrupted_history(mut wire: Vec<Value>, external: Option<Value>, queue: VecDeque<ToolCall>, reason: &str) -> Option<Vec<Value>> {
    wire.extend(external);
    for call in queue {
        wire.push(json!({"role":"tool","tool_call_id":call.id,"content":reason}));
    }
    // No accepted provider response yet: don't replay the unfulfilled user request.
    (wire.len() > 1).then_some(wire)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn uncertain_external(error: String) -> Value {
    json!({"outcome":"unknown","error":error,"message":"The call was already dispatched. Verify the external state before repeating it."})
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn interrupted_external(id: &str, outcome: Option<Result<Value, String>>) -> Value {
    let data = match outcome {
        Some(Ok(receipt)) => receipt,
        Some(Err(e)) => uncertain_external(e),
        None => json!({"outcome":"unknown","message":"External call dispatched; no receipt before interruption. Verify before repeating."}),
    };
    json!({"role":"tool","tool_call_id":id,"content":data.to_string()})
}
