//! Read native MIDI or an unapplied score using the same bounded page envelope.
use super::{Engine, Result, Value, bad, compile, fields, json, notes, track_clip};
use soundcraft_midi::Note;
use std::borrow::Cow;
mod overview;

const ID: &str = "muz.inspect";
struct Voice<'a> {
    name: String,
    notes: Cow<'a, [Note]>,
    span: i64,
}

pub(super) fn run(e: &mut Engine, p: &Value) -> Result<Value> {
    fields(ID, p, &["clip", "source", "view", "offset", "limit", "revision"])?;
    let number = |key, default| p.get(key).map_or(Ok(default), |v| v.as_u64().ok_or_else(|| bad(ID, format!("{key} must be a nonnegative integer"))));
    let offset = usize::try_from(number("offset", 0)?).map_err(|_| bad(ID, "offset is too large"))?;
    let limit = usize::try_from(number("limit", 64)?).ok().filter(|n| (1..=256).contains(n)).ok_or_else(|| bad(ID, "limit must be 1–256"))?;
    if (offset > 0 || p.get("revision").is_some()) && p["revision"].as_u64() != Some(e.revision) {
        return Err(bad(ID, "missing or stale session revision; inspect again from offset 0"));
    }
    if p.get("clip").is_some() == p.get("source").is_some() {
        return Err(bad(ID, "supply exactly one of clip and source"));
    }
    let voices = if p.get("source").is_some() {
        let (_, score) = compile(ID, p)?;
        score.tracks.iter().map(|voice| Voice { name: voice.name.clone(), notes: Cow::Owned(notes(voice)), span: voice.span }).collect::<Vec<_>>()
    } else {
        let id = super::clip_id(p, ID)?;
        let (_, clip) = track_clip(e.session(), id, ID)?;
        let soundcraft_model::ClipContent::Midi { sequence } = &clip.content else {
            return Err(bad(ID, "a MIDI clip is required"));
        };
        let session = e.session();
        let span = session
            .tempo
            .samples_to_ticks(clip.end(), session.sample_rate)
            .saturating_sub(session.tempo.samples_to_ticks(clip.start, session.sample_rate));
        vec![Voice { name: clip.name.chars().take(256).collect(), notes: Cow::Borrowed(&sequence.notes), span }]
    };
    let view = p.get("view").map_or(Ok("summary"), |v| v.as_str().ok_or_else(|| bad(ID, "view must be a string")))?;
    let mut rows = Vec::new();
    match view {
        "summary" => {
            for voice in &voices {
                let mut pitches = [0usize; 12];
                for note in voice.notes.iter() {
                    pitches[usize::from(note.pitch % 12)] += 1;
                }
                rows.push(json!({"voice":voice.name,"notes":voice.notes.len(),"span_ticks":voice.span,
                    "pitch_min":voice.notes.iter().map(|n|n.pitch).min(),"pitch_max":voice.notes.iter().map(|n|n.pitch).max(),"pitch_classes":pitches}));
            }
        }
        "score" => {
            let total = voices.iter().map(|v| v.notes.len()).sum::<usize>();
            for (voice, (index, note)) in
                voices.iter().flat_map(|v| v.notes.iter().enumerate().map(move |(i, n)| (v, (i, n)))).skip(offset).take(limit)
            {
                rows.push(json!({"voice":voice.name,"index":index,"start_tick":note.start,"duration_ticks":note.length,"pitch":note.pitch,"velocity":note.velocity,"channel":note.channel,"release_velocity":note.release_velocity,
                    "code":note_code(note)}));
            }
            return Ok(envelope(e.revision, view, rows, total, offset));
        }
        "overview" => {
            let (page, total) = overview::page(&voices, offset, limit);
            return Ok(envelope(e.revision, view, page, total, offset));
        }
        _ => return Err(bad(ID, "view must be summary, score, or overview")),
    }
    let total = rows.len();
    let rows = rows.into_iter().skip(offset).take(limit).collect();
    Ok(envelope(e.revision, view, rows, total, offset))
}

#[cfg(test)]
mod tests {
    #[test]
    fn midi_code_is_compilable_or_explicitly_absent_without_rounding_native_values() {
        let mut note = super::Note { start: 7, length: 13, pitch: 62, velocity: 91, channel: 9, release_velocity: 17 };
        let expression = super::note_code(&note).unwrap();
        let score = super::super::score::compile(&format!("song({{tracks:[track(\"v\",{expression},synth(\"bell\"))]}})")).unwrap();
        let event = &score.tracks[0].notes[0];
        assert_eq!((event.tick, event.duration, event.pitch, event.velocity), (7, 13, 62, 91));
        note.velocity = 0;
        assert!(super::note_code(&note).is_none());
        note.velocity = 91;
        note.start = -7;
        assert!(super::note_code(&note).is_none());
        note.start = super::super::score::MAX_TICKS;
        assert!(super::note_code(&note).is_none());
    }

    #[test]
    fn score_inspection_pages_exact_midi_expressions_without_an_edit_or_audio_device() {
        let mut engine = crate::Engine::default();
        let source = r#"song({tracks:[track("v",phrase("C4:q D4:q"),synth("bell"))]})"#;
        let first = engine.execute("muz.inspect", &serde_json::json!({"source":source,"view":"score","limit":1})).unwrap();
        assert_eq!(first["rows"][0]["pitch"], 60);
        assert_eq!(first["next"], 1);
        let second =
            engine.execute("muz.inspect", &serde_json::json!({"source":source,"view":"score","offset":1,"revision":engine.revision})).unwrap();
        assert_eq!(second["rows"][0]["pitch"], 62);
        assert!(second["next"].is_null());
        assert!(engine.session().tracks.is_empty() && !engine.can_undo());
    }
}

fn envelope(revision: u64, view: &str, rows: Vec<Value>, total: usize, offset: usize) -> Value {
    let mut size = 0;
    let rows = rows
        .into_iter()
        .take_while(|row| {
            size += row.to_string().len();
            size <= 48 * 1024
        })
        .collect::<Vec<_>>();
    let next = offset.saturating_add(rows.len());
    json!({"revision":revision,"view":view,"ppq":960,"rows":rows,"total":total,"next":(next<total).then_some(next),
        "code_scope":"Pitch, clip-local timing and positive velocity only; channel and release velocity remain in the native fields. Null code means the note lies outside the authoring profile."})
}

fn note_code(note: &Note) -> Option<String> {
    if note.start < 0
        || note.length <= 0
        || note.start.checked_add(note.length)? > super::score::MAX_TICKS
        || note.pitch > 127
        || !(1..=127).contains(&note.velocity)
    {
        return None;
    }
    Some(format!("note({}, {}b/960).at({}b/960).velocity({}/127)", note.pitch, note.length, note.start, note.velocity))
}
