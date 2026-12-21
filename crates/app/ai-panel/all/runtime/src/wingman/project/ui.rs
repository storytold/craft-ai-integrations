use super::super::Wingman;
use super::{Project, SavedThread, VERSION, recovery, wire};
use crate::Labels;

impl<S: Default> Wingman<S> {
    pub(in crate::wingman) fn project_recovery_ui(&mut self, ui: &mut egui::Ui, l: impl Labels) {
        let mut export = std::mem::take(&mut self.recovery_export);
        if let Some(error) = &self.project_binding.failure {
            ui.colored_label(ui.visuals().error_fg_color, l.tr("Chat history is not saved:"));
            ui.label(error);
            ui.horizontal_wrapped(|ui| {
                if self.project_binding.detached() && self.turn.is_none() {
                    ui.menu_button(l.tr("Attach existing chats…"), |ui| {
                        ui.label(l.tr("Use the history beside this file and merge any new chats in this pane?"));
                        if ui.button(l.tr("Attach to this project")).clicked() {
                            self.project_binding.confirm_attachment();
                            ui.close();
                        }
                    });
                }
                if self.project_binding.can_retry() && ui.button(l.tr("Retry saving chats")).clicked() {
                    self.retry_project_save();
                }
                if ui.button(l.tr("Copy unsaved chats as JSON")).clicked() {
                    match self.project_snapshot().and_then(|v| serde_json::to_string_pretty(&v).map_err(|e| e.to_string())) {
                        Ok(text) => ui.ctx().copy_text(text),
                        Err(error) => self.note = error,
                    }
                }
                if let Some(result) = recovery::menu(
                    ui,
                    &l,
                    &mut export,
                    self.archives.len() + 1,
                    |index| if index == 0 { l.tr("Current thread").to_owned() } else { format!("{}: {}", index, self.archives[index - 1].title) },
                    |index| {
                        let thread = if index == 0 { &self.thread } else { &self.archives[index - 1] };
                        format!("{}:{}", self.project_binding.key().unwrap_or_default(), thread.id.get_or_init(super::merge::new_id))
                    },
                    |index| {
                        if index == 0 {
                            self.capture_current()
                        } else {
                            let thread = &self.archives[index - 1];
                            SavedThread::capture_recovery(thread, &thread.draft)
                        }
                    },
                ) {
                    match result {
                        Ok(text) => ui.ctx().copy_text(text),
                        Err(error) => self.note = error,
                    }
                }
                ui.menu_button(l.tr("Reload saved chats…"), |ui| {
                    ui.label(l.tr("Discard unsaved changes and reload this project's saved conversations? Copy them first if needed."));
                    if ui.button(l.tr("Discard unsaved changes and reload")).clicked() {
                        export = Default::default();
                        self.close();
                        self.thread = Default::default();
                        self.archives.clear();
                        self.composer = Default::default();
                        self.project_binding = Default::default();
                        ui.close();
                    }
                });
            });
        }
        if !self.unsaved_projects.is_empty() {
            let mut discard = None;
            ui.menu_button(l.tr("Unsaved chats from other projects…"), |ui| {
                ui.label(
                    l.tr("These chats are retained in this window. Return to their original project to retry saving, or copy them before closing."),
                );
                for (key, recovery) in &self.unsaved_projects {
                    ui.push_id(key, |ui| {
                        ui.label(if recovery.thread.title.is_empty() { l.tr("Untitled conversation") } else { &recovery.thread.title });
                        ui.horizontal(|ui| {
                            if ui.button(l.tr("Copy chats as JSON")).clicked() {
                                let snapshot = (|| {
                                    let project = Project {
                                        version: VERSION,
                                        current: SavedThread::capture(&recovery.thread, &recovery.composer.text)?,
                                        archives: recovery
                                            .archives
                                            .iter()
                                            .map(|t| SavedThread::capture(t, &t.draft))
                                            .collect::<Result<_, String>>()?,
                                    };
                                    let value = serde_json::to_value(project).map_err(|e| e.to_string())?;
                                    wire::check_size(&value)?;
                                    serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
                                })();
                                match snapshot {
                                    Ok(text) => ui.ctx().copy_text(text),
                                    Err(error) => self.note = error,
                                }
                            }
                            if let Some(result) = recovery::menu(
                                ui,
                                &l,
                                &mut export,
                                recovery.archives.len() + 1,
                                |index| {
                                    if index == 0 {
                                        l.tr("Current thread").to_owned()
                                    } else {
                                        format!("{}: {}", index, recovery.archives[index - 1].title)
                                    }
                                },
                                |index| {
                                    let thread = if index == 0 { &recovery.thread } else { &recovery.archives[index - 1] };
                                    format!("{key}:{}", thread.id.get_or_init(super::merge::new_id))
                                },
                                |index| {
                                    if index == 0 {
                                        SavedThread::capture_recovery(&recovery.thread, &recovery.composer.text)
                                    } else {
                                        let thread = &recovery.archives[index - 1];
                                        SavedThread::capture_recovery(thread, &thread.draft)
                                    }
                                },
                            ) {
                                match result {
                                    Ok(text) => ui.ctx().copy_text(text),
                                    Err(error) => self.note = error,
                                }
                            }
                            ui.menu_button(l.tr("Discard…"), |ui| {
                                ui.label(l.tr("Permanently discard these unsaved chats from this window?"));
                                if ui.button(l.tr("Discard unsaved chats")).clicked() {
                                    discard = Some(key.clone());
                                    ui.close();
                                }
                            });
                        });
                    });
                }
            });
            if let Some(key) = discard {
                self.unsaved_projects.remove(&key);
                export = Default::default();
            }
        }
        self.recovery_export = export;
    }
}
