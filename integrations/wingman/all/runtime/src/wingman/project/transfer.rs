use super::super::Wingman;
use crate::Labels;

impl<S: Default> Wingman<S> {
    pub(in crate::wingman) fn session_json_ui(&mut self, ui: &mut egui::Ui, l: impl Labels) {
        ui.menu_button(l.tr("Session JSON…"), |ui| {
            if ui.button(l.tr("Copy session JSON")).clicked() {
                match self.project_snapshot().and_then(|v| super::sidecar::export(&v)) {
                    Ok(text) => ui.ctx().copy_text(text),
                    Err(error) => self.note = error,
                }
            }
            #[cfg(target_arch = "wasm32")]
            if ui.button(l.tr("Download session JSON")).clicked()
                && let Err(error) = self.project_snapshot().and_then(|v| download(&v))
            {
                self.note = error;
            }
            ui.label(l.tr("Paste session JSON to import. This replaces the pane's chats, not the project. No action or approval is restored."));
            let label = ui.label(l.tr("Session JSON"));
            ui.add(egui::TextEdit::multiline(&mut self.session_import).char_limit(super::sidecar::LIMIT).desired_rows(4)).labelled_by(label.id);
            if ui
                .add_enabled(self.turn.is_none() && !self.session_import.trim().is_empty(), egui::Button::new(l.tr("Replace chats from JSON")))
                .clicked()
            {
                let imported = (|| {
                    let value = super::sidecar::decode(self.session_import.as_bytes())?;
                    self.restore_project(&value)
                })();
                match imported {
                    Ok(()) => {
                        self.session_import.clear();
                        self.retry_project_save();
                        ui.close();
                    }
                    Err(error) => self.note = error,
                }
            }
        });
    }
}

#[cfg(target_arch = "wasm32")]
fn download(value: &serde_json::Value) -> Result<(), String> {
    use wasm_bindgen::JsCast as _;
    let error = || "The browser could not download the session JSON.".to_owned();
    let text = super::sidecar::export(value)?;
    let parts = js_sys::Array::new();
    parts.push(&wasm_bindgen::JsValue::from_str(&text));
    let blob = web_sys::Blob::new_with_str_sequence(&parts).map_err(|_| error())?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(|_| error())?;
    let result = (|| {
        let window = web_sys::window().ok_or("No browser window is available.")?;
        let document = window.document().ok_or("No browser document is available.")?;
        let link = document.create_element("a").map_err(|_| error())?.dyn_into::<web_sys::HtmlAnchorElement>().map_err(|_| error())?;
        link.set_href(&url);
        link.set_download(&format!("wingmansession-{}.json", super::merge::new_id()));
        link.click();
        let cleanup_url = url.clone();
        let cleanup = wasm_bindgen::closure::Closure::once_into_js(move || {
            let _ = web_sys::Url::revoke_object_url(&cleanup_url);
        });
        window.set_timeout_with_callback_and_timeout_and_arguments_0(cleanup.unchecked_ref(), 1000).map_err(|_| error())?;
        Ok(())
    })();
    if result.is_err() {
        let _ = web_sys::Url::revoke_object_url(&url);
    }
    result
}
