use super::*;
use craft_ai_agents::wingman::attachments::Slot;
use pdfcraft_engine::DocId;
use std::sync::{Arc, mpsc};
type Loaded = Result<(DocId, Attached), String>;
const LIMIT: u64 = 64 * 1024 * 1024;
struct Attached {
    name: String,
    bytes: Arc<Vec<u8>>,
    pages: Option<usize>,
}
#[derive(Default)]
pub(crate) struct Attachments {
    file: Slot<DocId, Attached>,
    reading: Option<(DocId, mpsc::Receiver<Loaded>)>,
    picker_generation: u64,
}
impl Attachments {
    pub(super) fn version(&self) -> u64 {
        self.file.revision()
    }
    fn next_picker(&mut self) -> u64 {
        self.picker_generation = self.picker_generation.wrapping_add(1);
        self.picker_generation
    }
    pub(super) fn info(&self, id: DocId) -> Value {
        self.file
            .get(id)
            .map(|a| json!({"name":a.name,"bytes":a.bytes.len(),"pages":a.pages,"type":if a.pages.is_some(){"pdf"}else{"image"}}))
            .unwrap_or(Value::Null)
    }
    pub(super) fn source(&self, id: DocId, pdf: bool) -> Result<(&str, Arc<Vec<u8>>, Option<usize>), String> {
        let a = self.file.get(id).filter(|a| a.pages.is_some() == pdf).ok_or("Attach the matching file to this PDF first.")?;
        Ok((&a.name, a.bytes.clone(), a.pages))
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn read(path: &std::path::Path, id: DocId) -> Loaded {
        let bytes = craft_ai_agents::wingman::attachments::read_selected(
            path,
            LIMIT,
            "Choose a regular PDF or image up to 64 MiB.",
            "Attachment exceeds 64 MiB.",
        )?;
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        Self::from_bytes(name, bytes, id)
    }
    fn from_bytes(name: String, bytes: Vec<u8>, id: DocId) -> Loaded {
        if bytes.len() as u64 > LIMIT {
            return Err("Attachment exceeds 64 MiB.".into());
        }
        let bytes = Arc::new(bytes);
        let pages = match pdfcraft_engine::source_kind(&name, &bytes) {
            Some(pdfcraft_engine::SourceKind::Pdf) => Some(
                pdfcraft_engine::source_page_count(&bytes, None).filter(|n| *n > 0).ok_or("Cannot open this PDF; unlock it first if encrypted.")?,
            ),
            Some(pdfcraft_engine::SourceKind::Image) => None,
            _ => return Err("Choose a PDF or a supported image file.".into()),
        };
        Ok((id, Attached { name, bytes, pages }))
    }
}
impl PdfCraftApp {
    pub(super) fn wingman_attachment_bar(&mut self, ui: &mut egui::Ui) {
        let Some((_, id)) = self.active_ids() else {
            return;
        };
        self.wingman_files.file.follow(id);
        if self.wingman_files.reading.as_ref().is_some_and(|(owner, _)| *owner != id) {
            self.wingman_files.reading = None;
        }
        if let Some((_, rx)) = &self.wingman_files.reading {
            let result = match rx.try_recv() {
                Ok(v) => Some(v),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Err("Attachment reader stopped.".into())),
            };
            if let Some(result) = result {
                self.wingman_files.reading = None;
                match result {
                    Ok((owner, attachment)) if owner == id => self.wingman_files.file.replace(id, attachment),
                    Ok(_) => {}
                    Err(e) => self.notify(e),
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(self.wingman_files.reading.is_none(), egui::Button::new(tl!("Attach PDF or image…"))).clicked() {
                let mut extensions = vec!["pdf"];
                extensions.extend(pdfcraft_engine::IMAGE_EXTENSIONS);
                let request = craft::host::PickRequest::open("wingman.attachment").filter(tl!("PDF or image"), &extensions);
                let generation = self.wingman_files.next_picker();
                self.pick_file(request, self.pick_target(Some(id)), move |app, _ctx, picked| {
                    use craft::host::Picked;
                    if app.wingman_files.picker_generation != generation || app.active_ids().map(|(_, owner)| owner) != Some(id) {
                        return;
                    }
                    let path = match picked {
                        Picked::Contents(files) => {
                            if let Some((name, bytes)) = files.into_iter().next() {
                                match Attachments::from_bytes(name, bytes, id) {
                                    Ok((owner, attachment)) => app.wingman_files.file.replace(owner, attachment),
                                    Err(error) => app.notify(error),
                                }
                            }
                            return;
                        }
                        Picked::Paths(paths) => paths.into_iter().next(),
                        Picked::Failed(error) | Picked::Unavailable(error) => {
                            app.notify(error);
                            return;
                        }
                        _ => return,
                    };
                    let Some(path) = path else { return };
                    #[cfg(target_arch = "wasm32")]
                    {
                        let _ = path;
                        app.notify("The browser picker did not return file contents.");
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let (tx, rx) = mpsc::channel();
                        let ctx = _ctx.clone();
                        let viewport = ctx.viewport_id();
                        match std::thread::Builder::new().name("wingman-attachment".into()).spawn(move || {
                            let _ = tx.send(Attachments::read(&path, id));
                            ctx.request_repaint_of(viewport);
                        }) {
                            Ok(_) => app.wingman_files.reading = Some((id, rx)),
                            Err(e) => app.notify(e.to_string()),
                        }
                    }
                });
            }
            if let Some(a) = self.wingman_files.file.get(id) {
                ui.label(&a.name);
                if ui.button(tl!("Remove attachment")).clicked() {
                    self.wingman_files.next_picker();
                    self.wingman_files.reading = None;
                    self.wingman_files.file.remove();
                }
            }
            if self.wingman_files.reading.is_some() {
                ui.spinner();
            }
        });
    }
}
