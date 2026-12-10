//! Source-only composition tools. The engine validates, places and records edits.
use super::{SoundApp, Tool, Value, integer, json, offset, schema};

const EXAMPLE: &str = include_str!("../examples/windowlight.muz");
const REFERENCE: &str = include_str!("../docs/muz-profile.md");

pub(super) fn tools() -> [Tool; 5] {
    let source = json!({"type":"string","minLength":1,"maxLength":soundcraft_engine::cmd::MAX_MUZ_SOURCE_BYTES,
        "description":"Complete UTF-8 .muz source, not a path. Limit 64 KiB."});
    let clip = json!({"type":"integer","minimum":1,"description":"Clip ID returned by muz_apply or list_clips."});
    [
        Tool::new("muz_reference", "Read the built-in .muz score profile and a runnable two-track example before composing.", schema(&[], &[]), false),
        Tool::new("muz_check", "Lint a complete .muz score without editing. Returns tempo, meter and note counts/spans by voice, or a diagnostic.", schema(&[("source", source.clone())], &["source"]), false),
        Tool::new("muz_read", "Read the original .muz and voice. For a long score, pass next_offset as offset, with the returned revision, until next_offset is null.", schema(&[("clip", clip.clone()), ("offset", integer()), ("revision", integer())], &["clip"]), false),
        Tool::new("muz_inspect", "Review a source score OR any native/imported MIDI clip without playback. summary shows pitch-class statistics, score pages exact notes and Muz expressions, overview bins pitch contours/occupancy/onsets. Pass next as offset and the returned revision; no terminal or extra install is needed.",
            schema(&[("source",source.clone()),("clip",clip.clone()),("view",json!({"type":"string","enum":["summary","score","overview"]})),("offset",integer()),("limit",json!({"type":"integer","minimum":1,"maximum":256})),("revision",integer())], &[]), false),
        Tool::new("muz_apply", "Create one instrument track per score voice at at_tick (default 0), OR revise a single clip using its ID and fresh revision from muz_read. One native Undo step.",
            schema(&[("source", source), ("at_tick", integer()), ("clip", clip), ("revision", integer()), ("voice", json!({"type":"string","minLength":1,"maxLength":128}))], &["source"]), true),
    ].map(|tool| tool.section("Composition"))
}

pub(super) fn call(app: &mut SoundApp, name: &str, args: &Value) -> Option<Result<Value, String>> {
    Some(match name {
        "muz_reference" if args.as_object().is_some_and(serde_json::Map::is_empty) => Ok(json!({"profile":REFERENCE,"example":EXAMPLE})),
        "muz_reference" => Err("muz_reference takes no arguments".into()),
        "muz_check" => app.run("muz.check", args.clone()),
        "muz_inspect" => app.run("muz.inspect", args.clone()),
        "muz_read" => read_page(app, args),
        "muz_apply" => app.run("muz.apply", args.clone()),
        _ => return None,
    })
}

fn read_page(app: &mut SoundApp, args: &Value) -> Result<Value, String> {
    let mut query = args.clone();
    let fields = query.as_object_mut().ok_or("Expected an object")?;
    let offset = offset(args)?;
    fields.remove("offset");
    let revision = fields.remove("revision");
    let mut result = app.run("muz.read", query)?;
    if (offset != 0 || revision.is_some()) && revision.as_ref() != result.get("revision") {
        return Err("Session revision changed or missing. Read again from offset 0.".into());
    }
    page_source(&mut result, offset)?;
    Ok(result)
}

fn page_source(result: &mut Value, offset: usize) -> Result<(), String> {
    let source = result["source"].as_str().ok_or("Missing score source")?;
    if !source.is_char_boundary(offset) {
        return Err("Invalid score byte offset".into());
    }
    let len = source.len();
    // One source byte can take six bytes in JSON (for example, a control character).
    let end = source.floor_char_boundary(offset.saturating_add(8 * 1024).min(len));
    let page = source[offset..end].to_owned();
    result["source"] = page.into();
    result["offset"] = offset.into();
    result["source_bytes"] = len.into();
    result["next_offset"] = json!((end < len).then_some(end));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_ai_agents::wingman::Host;

    #[test]
    fn source_pages_round_trip_without_truncated_tool_receipts() {
        let source = "\u{0001}界\\\"".repeat(8192);
        let mut offset = 0;
        let mut assembled = String::new();
        loop {
            let mut result = json!({"source":source,"revision":9});
            page_source(&mut result, offset).unwrap();
            assert!(result.to_string().len() < 64 * 1024);
            assembled.push_str(result["source"].as_str().unwrap());
            let Some(next) = result["next_offset"].as_u64() else { break };
            offset = usize::try_from(next).unwrap();
        }
        assert_eq!(assembled, source);
        assert!(page_source(&mut json!({"source":"界"}), 1).is_err());
    }

    #[test]
    fn advertised_example_compiles_but_cannot_edit_during_recording() {
        let mut app = SoundApp::new(soundcraft_engine::Engine::default(), None, crate::Services::default());
        app.engine.transport.recording = true;
        let example = app.call("muz_reference", &json!({})).unwrap()["example"].as_str().unwrap().to_owned();
        let params = json!({"source":example});
        let revision = app.engine.revision;
        let checked = app.call("muz_check", &params).unwrap();
        assert_eq!(checked["tracks"].as_array().unwrap().len(), 2);
        assert!(app.call("muz_apply", &params).is_err());
        assert_eq!(app.engine.revision, revision);
    }
}
