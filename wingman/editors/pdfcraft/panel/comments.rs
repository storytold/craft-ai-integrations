use serde_json::{Value, json};

pub(super) fn page(doc: &pdfcraft_engine::Document, page: usize, start: usize, args: &Value) -> Result<Value, String> {
    doc.check_copying().map_err(|e| e.to_string())?;
    let annotations = doc.info.annotations.iter().filter(|a| a.page == page);
    let count = annotations.clone().count();
    let offset = args["startChar"].as_u64().unwrap_or(0) as usize;
    let mut items = Vec::new();
    let mut bytes = 0;
    let mut next = None;
    for (position, a) in annotations.enumerate().skip(start).take(32) {
        let text = a.contents.as_deref().unwrap_or_default();
        let skip = if position == start { offset } else { 0 };
        let chunk: String = text.chars().skip(skip).take(2048).collect();
        let end = skip + chunk.chars().count();
        let more = text.chars().count() > end;
        let row = json!({"index":a.index,"kind":a.subtype.chars().take(128).collect::<String>(),"author":a.author.as_deref().map(|s|s.chars().take(256).collect::<String>()),"rect":a.rect,"contents":chunk,"startChar":skip,"truncated":more});
        let size = row.to_string().len();
        let candidate = if more {
            Some(json!({"page":page+1,"start":position,"startChar":end}))
        } else {
            (position + 1 < count).then(|| json!({"page":page+1,"start":position+1}))
        };
        let envelope = json!({"page":page+1,"comments":[],"continue":&candidate});
        if !craft_ai_agents::wingman::arguments::page_fits(&envelope, bytes + size, items.len() + 1, 48 * 1024) {
            if items.is_empty() {
                return Err("This comment exceeds the page byte limit".into());
            }
            break;
        }
        items.push(row);
        bytes += size;
        next = candidate;
        if more {
            break;
        }
    }
    Ok(json!({"page":page+1,"comments":items,"continue":next}))
}
