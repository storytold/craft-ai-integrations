//! The browser has no settings directory or process environment. Keep credentials in
//! this tab; only an explicit user action may save provider settings on this origin.
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::OsString;

use super::{Config, EXAMPLE, SETTINGS_LIMIT, build_catalog, contains_credentials, decode_config};
use crate::Labels;

#[derive(Default)]
struct State {
    app: String,
    revision: u64,
    text: Option<String>,
    tokens: BTreeMap<(String, String), String>,
}

thread_local! { static STATE: RefCell<State> = RefCell::default(); }

pub(in crate::wingman) fn set_browser_app(name: &str) {
    STATE.with_borrow_mut(|s| {
        if s.app != name {
            *s = State { app: name.to_owned(), revision: s.revision.wrapping_add(1), ..State::default() };
        }
    });
}
pub(in crate::wingman) fn revision() -> u64 {
    STATE.with_borrow(|s| s.revision)
}
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}
fn storage_key() -> String {
    STATE.with_borrow(|s| format!("craft.wingman.v1.{}.providers", s.app))
}
fn saved() -> Option<String> {
    storage()?.get_item(&storage_key()).ok().flatten()
}
pub(super) fn current() -> Option<String> {
    STATE.with_borrow(|s| s.text.clone()).or_else(saved)
}
pub(super) fn credential(name: &str, endpoint: &str) -> Option<OsString> {
    STATE.with_borrow(|s| s.tokens.get(&(name.to_owned(), endpoint.to_owned())).map(OsString::from))
}

pub(in crate::wingman) struct BrowserSettings {
    text: String,
    remember: bool,
    was_saved: bool,
    provider: String,
    token: String,
    forget: bool,
    error: String,
}
impl BrowserSettings {
    pub(in crate::wingman) fn open() -> Self {
        let was_saved = saved().is_some();
        Self {
            text: current().unwrap_or_else(|| EXAMPLE.to_owned()),
            remember: was_saved,
            was_saved,
            provider: String::new(),
            token: String::new(),
            forget: false,
            error: String::new(),
        }
    }

    fn apply(&self) -> Result<(), String> {
        let catalog = build_catalog(decode_config::<Config>(self.text.as_bytes())?)?;
        let providers: BTreeMap<_, _> = catalog.hosts.into_iter().map(|h| (h.template.provider, h.template.endpoint)).collect();
        let change_key = if self.forget || !self.token.is_empty() {
            let name = if providers.contains_key(&self.provider) { self.provider.as_str() } else { self.provider.trim() };
            let name = if name.is_empty() && providers.len() == 1 { providers.first_key_value().unwrap().0 } else { name };
            let endpoint = providers.get(name).ok_or("Enter the configured provider name for this tab key.")?;
            if !self.forget {
                http::HeaderValue::from_str(&format!("Bearer {}", self.token)).map_err(|_| "Invalid API key.")?;
            }
            Some((name.to_owned(), endpoint.to_owned()))
        } else {
            None
        };

        let storage = storage();
        if self.remember {
            // A desktop JSON can contain MCP environments and opaque header values.
            // Use it for the session, but never persist it as ordinary preferences.
            let raw: serde_json::Value = decode_config(self.text.as_bytes())?;
            if contains_credentials(&raw) {
                return Err("Custom headers or server credentials are present. Uncheck Remember to use this JSON only in this tab.".into());
            }
            storage
                .ok_or("Browser storage is unavailable. Uncheck Remember to use settings in this tab.")?
                .set_item(&storage_key(), &self.text)
                .map_err(|_| "Cannot save settings in browser storage.")?;
        } else if let Some(store) = storage {
            store.remove_item(&storage_key()).map_err(|_| "Cannot remove saved provider settings on this device.")?;
        } else if self.was_saved {
            return Err("Cannot remove saved provider settings on this device.".into());
        }
        STATE.with_borrow_mut(|s| {
            s.revision = s.revision.wrapping_add(1);
            s.text = Some(self.text.clone());
            s.tokens.retain(|(name, url), _| providers.get(name) == Some(url));
            if let Some(key) = change_key {
                if self.forget {
                    s.tokens.remove(&key);
                } else {
                    s.tokens.insert(key, self.token.clone());
                }
            }
        });
        Ok(())
    }

    /// None means still editing; false discards the draft, true reloads the catalog.
    pub(in crate::wingman) fn show(&mut self, ui: &mut egui::Ui, l: impl Labels) -> Option<bool> {
        ui.heading(l.tr("Provider settings"));
        ui.label(l.tr("Use a browser-accessible endpoint that allows this editor's origin (CORS). Saving settings does not contact it."));
        ui.add(
            egui::TextEdit::multiline(&mut self.text).code_editor().desired_width(f32::INFINITY).desired_rows(14).char_limit(SETTINGS_LIMIT as usize),
        );
        ui.checkbox(&mut self.remember, l.tr("Remember provider settings on this device"));
        ui.collapsing(l.tr("API key for this tab"), |ui| {
            ui.weak(l.tr("The key is never saved with the JSON. It applies only to this provider and endpoint."));
            ui.add(egui::TextEdit::singleline(&mut self.provider).hint_text(l.tr("Provider name (optional for one provider)")));
            ui.add(egui::TextEdit::singleline(&mut self.token).password(true).char_limit(8192).hint_text(l.tr("Bearer token")));
            ui.checkbox(&mut self.forget, l.tr("Forget this provider's tab key"));
        });
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        ui.horizontal(|ui| {
            if ui.button(l.tr("Save and reload")).clicked() {
                match self.apply() {
                    Ok(()) => return Some(true),
                    Err(e) => self.error = e,
                }
            }
            ui.button(l.tr("Cancel")).clicked().then_some(false)
        })
        .inner
    }
}
