//! Decode, flatten and encode on a local worker, with native async image APIs when policy blocks workers.
use super::{Attachment, FontId, OUTPUT_BYTES, Prim, SIDE, Source, TextRaster, chart_scene, reader};
use std::{cell::RefCell, rc::Rc};
use web_sys::{
    js_sys::{Array, Function, Uint8Array},
    wasm_bindgen::{JsCast, JsValue, closure::Closure, prelude::wasm_bindgen},
};

#[wasm_bindgen(wasm_bindgen = web_sys::wasm_bindgen, js_sys = web_sys::js_sys, inline_js = r#"
async function thumbnail([w,h,input], side, maxBytes, live) {
    const canvas = (w,h) => {
        if (typeof OffscreenCanvas !== 'undefined') return new OffscreenCanvas(w,h);
        const c = document.createElement('canvas'); c.width = w; c.height = h; return c;
    };
    function check() { if (!live()) throw Error('Visual cancelled.'); }
    const ratio = Math.min(1, side / Math.max(w,h));
    let c = canvas(Math.max(1,Math.round(w*ratio)),Math.max(1,Math.round(h*ratio)));
    const g = c.getContext('2d', {alpha:false});
    if (!g) throw Error('Browser canvas unavailable for this preview.');
    const svg = typeof input === 'string';
    if (!svg && input[0] === 255 && input[1] === 216) {
        // Image elements apply EXIF rotation even when ImageBitmap is asked not to.
        // Strip only the preview's EXIF segment so both paths use stored pixel coordinates.
        const parts = [input.subarray(0,2)];
        let at = 2, changed = false;
        while (at + 3 < input.length && input[at] === 255) {
            const start = at;
            while (input[at] === 255) at++;
            const marker = input[at++];
            if (marker === 218 || marker === 217) { at = start; break; }
            if (marker === 1 || marker >= 208 && marker <= 215) {
                parts.push(input.subarray(start,at)); continue;
            }
            if (at + 2 > input.length) throw Error('Invalid JPEG preview segment.');
            const size = input[at] * 256 + input[at+1], end = at + size;
            if (size < 2 || end > input.length) throw Error('Invalid JPEG preview segment.');
            const exif = marker === 225 && size >= 8 && [69,120,105,102,0,0].every((v,i) => input[at+2+i] === v);
            if (exif) changed = true; else parts.push(input.subarray(start,end));
            at = end;
        }
        if (changed) {
            parts.push(input.subarray(at));
            const clean = new Uint8Array(parts.reduce((n,p) => n+p.length,0));
            let end = 0; for (const p of parts) { clean.set(p,end); end += p.length; }
            input = clean;
        }
    }
    const blob = new Blob([input], {type:svg ? 'image/svg+xml' : input[0] === 137 ? 'image/png' : 'image/jpeg'});
    let bitmap, url;
    try {
        if (typeof createImageBitmap === 'function') {
            try { bitmap = await createImageBitmap(blob, {imageOrientation:'none'}); }
            catch(e) { if (!svg && typeof Image === 'undefined') throw e; }
        }
        // Several engines decode SVG through the document image loader, not the bitmap API.
        if (!bitmap) {
            if (typeof Image === 'undefined') return null;
            bitmap = new Image(); url = URL.createObjectURL(blob); bitmap.src = url; await bitmap.decode();
        }
        check();
        // Canvas samples premultiplied colors. Opaque white removes invisible RGB before export.
        g.fillStyle = 'white'; g.fillRect(0,0,c.width,c.height);
        g.drawImage(bitmap,0,0,c.width,c.height);
    } finally { bitmap?.close?.(); if (url) URL.revokeObjectURL(url); }
    for (;;) {
        check();
        const blob = c.convertToBlob ? await c.convertToBlob({type:'image/png'}) :
            await new Promise((resolve,reject) => c.toBlob(b => b ? resolve(b) : reject(Error('PNG encoding failed.')), 'image/png'));
        check();
        if (blob.size <= maxBytes) return [new Uint8Array(await blob.arrayBuffer()),c.width,c.height];
        if (Math.max(c.width,c.height) <= 256) throw Error('Visual exceeds the encoded image limit.');
        const small = canvas(Math.max(1,c.width>>1),Math.max(1,c.height>>1));
        const ctx = small.getContext('2d',{alpha:false}); ctx.drawImage(c,0,0,small.width,small.height);
        c = small;
    }
}

function workerMain(draw) {
    self.onmessage = async ({data:[payload,side,max]}) => {
        try {
            const result = await draw(payload,side,max,()=>true);
            if (result) self.postMessage(result,[result[0].buffer]); else self.postMessage('fallback');
        }
        catch (e) { self.postMessage(String(e)); }
    };
    self.postMessage(typeof OffscreenCanvas !== 'undefined' && typeof createImageBitmap === 'function' ? 'ready' : 'fallback');
}

export function startWingmanPreview(prepare, done, side, max) {
    let active = true, worker, url, timer, sent = false, payload;
    function stopWorker() { if (worker) worker.terminate(); worker = null; if (url) URL.revokeObjectURL(url); url = null; }
    function cancel() { active = false; clearTimeout(timer); stopWorker(); }
    function finish(v) {
        if (!active) return;
        cancel();
        if (typeof v === 'string') done(v,new Uint8Array(),0,0); else done(null,...v);
    }
    async function fallback() {
        stopWorker();
        try { finish(await thumbnail(payload,side,max,()=>active)); } catch (e) { finish(String(e)); }
    }
    timer = setTimeout(() => {
        try {
            payload = prepare();
            if (typeof payload === 'string') { finish(payload); return; }
            const code = '('+workerMain.toString()+')('+thumbnail.toString()+')';
            url = URL.createObjectURL(new Blob([code], {type:'text/javascript'}));
            worker = new Worker(url);
            worker.onmessage = e => {
                if (!active) return;
                if (e.data === 'fallback' && (!sent || typeof payload[2] === 'string')) { fallback(); return; }
                if (!sent && e.data === 'ready') {
                    try {
                        const transfer = typeof payload[2] === 'string' ? [] : [payload[2].buffer];
                        worker.postMessage([payload,side,max],transfer); sent = true;
                    } catch (err) { finish(String(err)); }
                } else finish(e.data);
            };
            worker.onerror = e => {
                e.preventDefault(); if (!active) return;
                if (!sent) fallback(); else finish(e.message || 'Browser visual worker stopped.');
            };
            worker.onmessageerror = () => finish('Browser could not read the visual worker result.');
        } catch (e) { if (payload) fallback(); else finish(String(e)); }
    },0);
    return cancel;
}
"#)]
extern "C" {
    #[wasm_bindgen(catch, js_name = startWingmanPreview)]
    fn launch(prepare: &Function, done: &Function, side: u32, byte_limit: usize) -> Result<Function, JsValue>;
}

fn prepare(source: Source, labels: &mut Vec<String>) -> Result<Array, String> {
    let picture = |bytes: &[u8]| {
        let (_, w, h) = reader(bytes)?;
        Ok(Array::of3(&w.into(), &h.into(), &Uint8Array::from(bytes)))
    };
    match source {
        Source::Picture(bytes) => picture(&bytes),
        Source::Cell(pic) => picture(&pic.data),
        Source::Chart(wb, sheet, id) => {
            let chart = wb.sheet(sheet).and_then(|s| s.charts.iter().find(|c| c.id == id)).ok_or("Chart disappeared.")?;
            let (w, h, prims) = chart_scene(&wb, sheet, chart)?;
            let mut fonts = None;
            for prim in &prims {
                if let Prim::Text { text, size, x, y, .. } = prim
                    && !text.is_ascii()
                    && fonts.get_or_insert_with(TextRaster::new).measure(text, FontId::proportional(*size), f32::INFINITY).is_none()
                {
                    if labels.len() >= 32 || text.len() > 512 {
                        return Err("Chart labels cannot be represented within the preview bounds.".into());
                    }
                    labels.push(format!("({x:.0},{y:.0}) {text}"));
                }
            }
            let scene = gridcraft_engine::wingman_chart_svg(&prims, w, h).ok_or("Chart exceeds the native SVG export budget.")?;
            Ok(Array::of3(&w.into(), &h.into(), &scene.into()))
        }
    }
}

pub(super) struct Job {
    cancel: Function,
    _prepare: Closure<dyn FnMut() -> JsValue>,
    _done: Closure<dyn FnMut(JsValue, Uint8Array, u32, u32)>,
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = self.cancel.call0(&JsValue::UNDEFINED);
    }
}

pub(super) fn start(source: Source, label: String, finish: impl FnOnce(Result<Attachment, String>) + 'static) -> Result<Job, String> {
    let labels = Rc::new(RefCell::new(Vec::new()));
    let prepared_labels = labels.clone();
    let prepare = Closure::once(move || prepare(source, &mut prepared_labels.borrow_mut()).map_or_else(JsValue::from, JsValue::from));
    let done = Closure::once(move |error: JsValue, png: Uint8Array, width: u32, height: u32| {
        finish(if let Some(e) = error.as_string() {
            Err(e)
        } else if width == 0 || height == 0 || width.max(height) > SIDE || png.length() == 0 || png.length() as usize > OUTPUT_BYTES {
            Err("Invalid browser visual result.".into())
        } else {
            Ok(Attachment { label, png: png.to_vec(), width, height, fallback_labels: labels.take() })
        });
    });
    let cancel = launch(prepare.as_ref().unchecked_ref(), done.as_ref().unchecked_ref(), SIDE, OUTPUT_BYTES)
        .map_err(|_| "The browser could not start the visual renderer.")?;
    Ok(Job { cancel, _prepare: prepare, _done: done })
}
