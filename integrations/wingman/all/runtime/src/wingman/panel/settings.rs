use super::{Labels, Mode, Ui, Wingman, option, picker, provider};

fn context_picker(ui: &mut Ui, l: impl Labels, agent: &mut provider::Agent) {
    let label = ui.label(l.tr("Context limit"));
    let auto = format!("{} · {}", l.tr(if agent.known_context().is_some() { "Automatic" } else { "Local estimate" }), agent.default_context());
    picker(ui,agent.context_choice.map_or_else(|| auto.clone(), |n| n.to_string()),|ui| {
            option(ui,&mut agent.context_choice, None, auto);
            for n in agent.context_choices() {
                option(ui,&mut agent.context_choice, Some(n), n.to_string());
            }
        }).labelled_by(label.id)
        .on_hover_text(l.tr("Token budget for conversation and reply. This changes when Wingman compacts history, not the model server's capacity. Set context_window in wingman.json for a persistent limit."));
}

impl<S: Default> Wingman<S> {
    pub(super) fn settings(&mut self, ui: &mut Ui, l: impl Labels, physical: bool) {
        let busy = self.turn.is_some() || self.discovery.is_some();
        ui.add_enabled_ui(!busy, |ui| {
            if !self.agents.is_empty() {
                let mut index = self.selected;
                let label = ui.label(l.tr("Agent"));
                picker(ui, &self.agents[index].name, |ui| {
                    for (i, a) in self.agents.iter().enumerate() {
                        option(ui, &mut index, i, &a.name).on_hover_text(format!("{} · {}", a.provider, a.model));
                    }
                })
                .labelled_by(label.id);
                if index != self.selected {
                    self.fresh();
                    self.selected = index;
                    self.mode = Mode::initial(self.agents.get(index));
                }
                if let Some(a) = self.agents.get_mut(self.selected) {
                    ui.weak(format!("{} · {}", a.model, a.endpoint));
                    if !a.is_loopback {
                        ui.label(l.tr("Remote provider: messages and attached document data are sent to this endpoint."));
                    }
                    let mut mode = self.mode;
                    let supports_tools = a.supports_tools;
                    let mut access = |ui: &mut Ui| {
                        let label = ui.label(l.tr("Access"));
                        if supports_tools {
                            let selected = l.tr(mode.label());
                            picker(ui, selected, |ui| {
                                for m in [Mode::Chat, Mode::Read, Mode::Edit, Mode::Mcp]
                                    .into_iter()
                                    .filter(|m| *m != Mode::Mcp || !cfg!(target_arch = "wasm32"))
                                {
                                    option(ui, &mut mode, m, l.tr(m.label()));
                                }
                            })
                            .labelled_by(label.id);
                        } else {
                            ui.weak(l.tr("Chat only")).on_hover_text(l.tr("Text only · explicitly attached context is available"));
                        }
                    };
                    if ui.available_width() >= 495.0 {
                        ui.columns(3, |col| {
                            access(&mut col[0]);
                            a.thinking.picker(&mut col[1], l);
                            context_picker(&mut col[2], l, a);
                        });
                    } else if ui.available_width() >= 310.0 {
                        ui.columns(2, |col| {
                            access(&mut col[0]);
                            a.thinking.picker(&mut col[1], l);
                        });
                        context_picker(ui, l, a);
                    } else {
                        access(ui);
                        a.thinking.picker(ui, l);
                        context_picker(ui, l, a);
                    }
                    if supports_tools {
                        self.change_mode(mode);
                        self.turn_controls(ui, l, physical);
                        #[cfg(not(target_arch = "wasm32"))]
                        if self.mode == Mode::Mcp {
                            self.mcp.ui(ui, l, physical && self.turn.is_none());
                        }
                    }
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(l.tr("Open JSON")).clicked() {
                    self.note = match self.edit_settings() {
                        Ok(()) if cfg!(target_arch = "wasm32") => String::new(),
                        Ok(()) => l.tr("Save the JSON, then choose Reload.").into(),
                        Err(e) => e,
                    };
                }
                if ui.button(l.tr("Reload")).clicked() {
                    self.reload();
                }
                if ui.add_enabled(!self.offline_fixture, egui::Button::new(l.tr("Find models"))).clicked() {
                    match provider::discover(ui.ctx().clone()) {
                        Ok(d) => {
                            self.discovery = Some(d);
                            self.note.clear();
                        }
                        Err(e) => self.note = e,
                    }
                }
            });
        });
        if self.discovery.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(l.tr("Finding models…"));
                if ui.button(l.tr("Cancel")).clicked() {
                    self.discovery = None;
                }
            });
        }
    }
}
