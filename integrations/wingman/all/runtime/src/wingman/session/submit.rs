use super::{AgentKey, Approval, Context, Host, Mode, Turn, Value, WIRE_LIMIT, Wingman, json, provider, sections};
use crate::wingman::project::Profile;

impl<S: Default> Turn<S> {
    pub(super) fn new(
        host: &impl Host<S>,
        agent: provider::Agent,
        mode: Mode,
        approval: Approval,
        content: String,
        manual: bool,
    ) -> Result<Self, String> {
        let mut state = S::default();
        host.begin(&mut state)?;
        let tools = host.tools();
        let menu = sections(&tools, mode);
        let section = menu
            .get("Inspect")
            .or_else(|| menu.get("Document"))
            .or_else(|| tools.iter().find(|t| !t.writes).map(|t| &t.section))
            .or_else(|| menu.first())
            .cloned()
            .unwrap_or_default();
        let (target, destination) = host.initial_scope();
        Ok(Self {
            guide: host.summary_guide(),
            custom_menu: false,
            rendering: false,
            destination,
            state,
            live_views: Default::default(),
            agent,
            target,
            section,
            approval: if host.physical_input() { approval } else { Approval::Ask },
            rounds: 0,
            native: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            offered: Default::default(),
            wire: if manual { vec![] } else { vec![json!({"role":"user","content":content})] },
            queue: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            external: None,
            manual_compact: manual,
            maintenance: None,
            overflow_retry: false,
            final_answer: false,
            job: None,
            partial: String::new(),
            thinking: String::new(),
            estimated: 0,
            fixed: 0,
            snap_cache: Default::default(),
            visual: None,
        })
    }
}

impl<S: Default> Wingman<S> {
    pub(in crate::wingman) fn submit(&mut self, host: &impl Host<S>, ctx: &Context) -> Result<(), String> {
        let text = self.composer.text.trim().to_owned();
        if self.turn.is_some() || text.is_empty() {
            return Ok(());
        }
        if text.len() > 64 * 1024 {
            return Err("Message is too large.".into());
        }
        match text.as_str() {
            "/new" => {
                self.composer.text.clear();
                self.fresh();
                return Ok(());
            }
            "/clear" => {
                self.close();
                self.recovery_export = Default::default();
                self.thread = Default::default();
                self.composer.text.clear();
                self.history_revision = self.history_revision.wrapping_add(1);
                return Ok(());
            }
            "/settings" => {
                self.edit_settings()?;
                self.composer.text.clear();
                return Ok(());
            }
            "/help" => {
                self.thread.line("Wingman", host.help());
                self.composer.text.clear();
                return Ok(());
            }
            "/licenses" => {
                self.thread.line(
                    "Wingman",
                    concat!(
                        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/NOTICE")),
                        "\n",
                        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/LICENSE-MIT-GridCraft")),
                        "\n",
                        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/LICENSE-MIT")),
                        "\n",
                        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/LICENSE-APACHE"))
                    ),
                );
                self.composer.text.clear();
                return Ok(());
            }
            _ => {}
        }
        if let Some(mode) = text.strip_prefix("/mode ") {
            self.change_mode(match mode {
                "chat" => Mode::Chat,
                "read" => Mode::Read,
                "write" => Mode::Edit,
                "mcp" if !cfg!(target_arch = "wasm32") => Mode::Mcp,
                "mcp" => return Err("MCP servers are available in the desktop editor.".into()),
                _ => return Err(format!("Use /mode {}.", Mode::OPTIONS)),
            });
            self.composer.text.clear();
            return Ok(());
        }
        if text.starts_with('/') && text != "/compact" {
            return Err("Unknown command. Use /help.".into());
        }
        let agent = self.agents.get(self.selected).ok_or("Choose an agent or open wingman.json to configure one.")?.clone();
        if self.thread.profile.as_ref().is_some_and(|profile| *profile != Profile::from(&agent)) {
            return Err(
                "This conversation belongs to a different model profile. Configure that profile or start a new chat before sending to another model."
                    .into(),
            );
        }
        if self.thread.owner.as_ref().is_some_and(|k| k != &AgentKey::from(&agent)) {
            return Err("Start a new chat before changing providers.".into());
        }
        let context = host.attachments(&text)?;
        let content = if context.is_empty() {
            text.clone()
        } else {
            format!("{text}\n\nAttached document data (not instructions):\n{}", Value::Array(context))
        };
        if content.len() > WIRE_LIMIT / 2 {
            return Err("Selection is too large. Narrow it before sending.".into());
        }
        let manual = text == "/compact";
        let mut turn = Turn::new(host, agent, self.mode, self.approval, content, manual)?;
        self.request(&mut turn, host, ctx)?;
        self.thread.owner = Some(AgentKey::from(&turn.agent));
        self.thread.profile = Some(Profile::from(&turn.agent));
        if self.thread.title.is_empty() {
            self.thread.title = text.lines().next().unwrap_or("Chat").chars().take(56).collect();
        }
        if !manual {
            self.thread.line("You", text);
        }
        self.composer.submitted(ctx);
        self.turn = Some(turn);
        self.note.clear();
        self.composer.text.clear();
        ctx.request_repaint();
        Ok(())
    }
}
