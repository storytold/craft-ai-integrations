//! Opaque project data survives readers that do not implement the feature that authored it.

use crate::{EngineError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use soundcraft_model::{MuzSource, Session};
use std::collections::BTreeMap;
use std::sync::Arc;

craft_ai_agents::wingman::bind!(soundcraft_engine_bundle);

const MAX_BYTES: usize = 32 * 1024 * 1024;

fn check_retained(value: &impl Serialize) -> Result<()> {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self
                .0
                .checked_add(bytes.len())
                .filter(|n| *n <= MAX_BYTES)
                .ok_or_else(|| std::io::Error::other("more than 32 MiB of retained data"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Counter(0), value).map_err(error)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ProjectData {
    pub(crate) extensions: BTreeMap<String, Arc<Value>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Root {
    extensions: BTreeMap<String, Value>,
    tracks: Vec<Track>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Track {
    playlists: Vec<Playlist>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Playlist {
    clips: Vec<Clip>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Clip {
    id: u64,
    muz_source: Option<Value>,
}

fn error(e: impl std::fmt::Display) -> EngineError {
    EngineError::Io(format!("project metadata: {e}"))
}

impl ProjectData {
    pub(crate) fn is_empty(&self) -> bool {
        self.extensions.is_empty()
    }

    pub(crate) fn read(text: &str) -> Result<Self> {
        // Only the retained fields allocate here; note arrays and media are skipped by serde.
        let root: Root = serde_json::from_str(text).map_err(error)?;
        let muz: Vec<_> = root
            .tracks
            .into_iter()
            .flat_map(|t| t.playlists)
            .flat_map(|p| p.clips)
            .filter_map(|c| c.muz_source.map(|source| (c.id, Arc::new(source))))
            .collect();
        let data = Self { extensions: root.extensions.into_iter().map(|(key, value)| (key, Arc::new(value))).collect() };
        check_retained(&(&data.extensions, &muz))?;
        data.check_extensions()?;
        Ok(data)
    }

    fn check_extensions(&self) -> Result<()> {
        let extensions = serde_json::to_vec(&[&self.extensions]).map_err(error)?;
        craft_ai_agents::wingman::project_data::check_json(&extensions).map_err(error)
    }

    pub(crate) fn check_clip_growth(&self, before: &Session, after: &Session) -> Result<()> {
        // Native paste, loop, split and duplicate allocate new IDs. In-place score
        // replacements go through check_muz_change before mutating the clip.
        if before.next_id == after.next_id {
            return Ok(());
        }
        let sources = after.tracks.iter().flat_map(|t| &t.playlists).flat_map(|p| &p.clips).filter_map(|c| c.muz_source.as_deref());
        // A JSON byte escapes to at most six bytes. Reserve space for the ID,
        // field names and delimiters; count exact bytes only near the boundary.
        let mut remaining = if self.extensions.is_empty() { MAX_BYTES - 8 } else { 0 };
        for source in sources {
            let upper = (source.voice.len() + source.source.len()).saturating_mul(6).saturating_add(64);
            let Some(left) = remaining.checked_sub(upper) else {
                return self.check_muz_change(after, None, &[]);
            };
            remaining = left;
        }
        Ok(())
    }

    pub(crate) fn check_muz_change(&self, session: &Session, replaced: Option<u64>, added: &[MuzSource]) -> Result<()> {
        let mut sources: Vec<_> = session
            .tracks
            .iter()
            .flat_map(|t| &t.playlists)
            .flat_map(|p| &p.clips)
            .filter(|c| Some(c.id.0) != replaced)
            .filter_map(|c| c.muz_source.as_deref().map(|source| (c.id.0, source)))
            .collect();
        // Future IDs use at most twenty decimal digits; reserve that full serialized width.
        // Pairs cost the same JSON bytes as quoted object keys, without synthetic-ID collisions.
        for source in added {
            sources.push((u64::MAX, source));
        }
        check_retained(&(&self.extensions, sources))?;
        self.check_extensions()
    }

    pub(crate) fn write(&self, session: &Session) -> Result<String> {
        self.write_with_limit(session, crate::io::session_limit())
    }

    fn write_with_limit(&self, session: &Session, limit: u64) -> Result<String> {
        self.check_muz_change(session, None, &[])?;
        let mut text = craft_scraft_format::write_session_named(session, "the session", limit).map_err(error)?;
        if self.extensions.is_empty() {
            return Ok(text);
        }
        let metadata = serde_json::to_string(&self.extensions).map_err(error)?;
        let suffix = ",\n\"extensions\":";
        let total = text.len().checked_add(suffix.len()).and_then(|n| n.checked_add(metadata.len())).ok_or_else(|| error("session size overflow"))?;
        craft_scraft_format::check_session_size("the session", total as u64, limit, true).map_err(error)?;
        if text.pop() != Some('}') {
            return Err(error("expected a session object"));
        }
        text.try_reserve_exact(suffix.len() + metadata.len() + 1).map_err(error)?;
        text.push_str(suffix);
        text.push_str(&metadata);
        text.push('}');
        craft_ai_agents::wingman::project_data::check_json(text.as_bytes()).map_err(error)?;
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn empty_metadata_still_uses_the_bounded_native_writer() {
        assert!(ProjectData::default().write_with_limit(&Session::default(), 16).is_err());
    }

    #[test]
    fn new_escaped_sources_and_existing_extensions_share_the_reopen_budget() {
        let mut data = ProjectData::default();
        data.extensions.insert("other".into(), Arc::new(Value::String("\0".repeat(MAX_BYTES / 8))));
        let sources = (0..32).map(|i| MuzSource { voice: i.to_string(), source: "\0".repeat(64 * 1024) }).collect::<Vec<_>>();
        assert!(data.check_muz_change(&Session::default(), None, &[]).is_ok());
        assert!(data.check_muz_change(&Session::default(), None, &sources).is_err());
    }

    #[test]
    fn deeply_nested_extensions_cannot_replace_readable_session_data() {
        let mut engine = crate::Engine::default();
        let original = json!({"draft":"Keep"});
        engine.set_project_extension("wingman", original.clone()).unwrap();
        engine.mark_clean();
        let before = engine.autosave_revision();
        let mut nested = Value::Null;
        for _ in 0..126 {
            nested = Value::Array(vec![nested]);
        }
        assert!(engine.set_project_extension("wingman", nested).is_err());
        assert_eq!(engine.project_extension("wingman"), Some(&original));
        assert_eq!(engine.autosave_revision(), before);
        assert!(!engine.is_dirty());
    }

    #[test]
    fn oversized_escaped_metadata_cannot_replace_a_saved_extension_or_dirty_the_session() {
        let mut engine = crate::Engine::default();
        let original = json!({"draft":"Keep this draft"});
        engine.set_project_extension("wingman", original.clone()).unwrap();
        engine.mark_clean();
        let revision = engine.autosave_revision();
        let escaped = Value::String("\0".repeat(MAX_BYTES / 4));
        assert!(engine.set_project_extension("wingman", escaped).is_err());
        assert_eq!(engine.project_extension("wingman"), Some(&original));
        assert_eq!(engine.autosave_revision(), revision);
        assert!(!engine.is_dirty() && !engine.can_undo());
    }

    #[test]
    fn an_unaware_session_writer_keeps_authored_source_and_opaque_extensions() {
        let mut value = serde_json::to_value(Session::default()).unwrap();
        let mut session = Session::default();
        let track = session.add_track(soundcraft_model::TrackKind::Instrument, soundcraft_model::ChannelFormat::Stereo, Some("Piano"));
        let id = session.alloc();
        session.track_mut(track).unwrap().playlist_mut().unwrap().clips.push(soundcraft_model::Clip::midi(
            soundcraft_model::ClipId(id),
            "Phrase",
            0,
            48_000,
            Default::default(),
        ));
        value["tracks"] = serde_json::to_value(&session.tracks).unwrap();
        let source = json!({"voice":"piano","source":"authored pattern"});
        value["tracks"][0]["playlists"][0]["clips"][0]["muz_source"] = source.clone();
        value["extensions"] = json!({"wingman":{"version":1,"threads":[]},"another-feature":{"keep":true}});
        let input = serde_json::to_string(&value).unwrap();
        let data = ProjectData::read(&input).unwrap();
        let unaware = Session::from_json(&input).unwrap();
        let output: Value = serde_json::from_str(&data.write(&unaware).unwrap()).unwrap();
        assert_eq!(output["tracks"][0]["playlists"][0]["clips"][0]["muz_source"], source);
        assert_eq!(output["extensions"], value["extensions"]);
        let mut removed = unaware;
        removed.tracks.clear();
        assert!(!data.write(&removed).unwrap().contains("authored pattern"));
    }

    #[test]
    fn looping_an_authored_clip_cannot_make_the_session_unsavable() {
        let mut session = Session::default();
        let track = session.add_track(soundcraft_model::TrackKind::Midi, soundcraft_model::ChannelFormat::Mono, None);
        let id = session.new_clip_id();
        let mut clip = soundcraft_model::Clip::midi(id, "Phrase", 0, 100, Default::default());
        clip.muz_source = Some(MuzSource { voice: "Piano".into(), source: "a".repeat(MuzSource::MAX_BYTES) }.into());
        crate::edit::place_clip(&mut session, track, clip);
        let mut engine = crate::Engine::new(session);
        let original = engine.session_arc();
        let error = engine.execute("clip.loop", &json!({"clip":id.0,"count":512})).unwrap_err();
        assert!(error.to_string().contains("32 MiB"), "{error}");
        assert!(Arc::ptr_eq(&original, &engine.session_arc()));
        assert!(!engine.can_undo());
        engine.execute("clip.loop", &json!({"clip":id.0,"count":2})).unwrap();
        let text = engine.project_data.write(engine.session()).unwrap();
        ProjectData::read(&text).unwrap();
    }

    #[test]
    fn typed_score_source_needs_no_persistent_shadow_or_native_bundle_rewrite() {
        let mut session = Session::default();
        let track = session.add_track(soundcraft_model::TrackKind::Instrument, soundcraft_model::ChannelFormat::Stereo, Some("Piano"));
        let mut clip = soundcraft_model::Clip::midi(soundcraft_model::ClipId(session.alloc()), "Phrase", 0, 48_000, Default::default());
        clip.muz_source = Some(MuzSource { voice: "Piano".into(), source: "authored score".into() }.into());
        session.track_mut(track).unwrap().playlist_mut().unwrap().clips.push(clip);
        let data = ProjectData::read(&session.to_json().unwrap()).unwrap();
        assert_eq!(data, ProjectData::default());
        let (bytes, fresh) = crate::io::session_bundle(&session).unwrap();
        assert_eq!(data.bundle(bytes.clone(), &fresh).unwrap(), bytes);
        let (text, _) = soundcraft_model::read_bundle(&bytes, soundcraft_model::DEFAULT_BUNDLE_LIMITS).unwrap();
        assert!(text.contains("authored score"));
    }

    #[test]
    fn bundle_round_trip_keeps_project_extensions_without_changing_undo_or_audio() {
        let mut engine = crate::Engine::default();
        let before = engine.autosave_revision();
        let content = engine.revision;
        let extension = json!({"version":1,"current":{"draft":"unfinished request"}});
        engine.set_project_extension("wingman", extension.clone()).unwrap();
        assert_ne!(engine.autosave_revision(), before);
        assert_eq!(engine.revision, content);
        let unchanged = engine.autosave_revision();
        engine.set_project_extension("wingman", extension.clone()).unwrap();
        assert_eq!(engine.autosave_revision(), unchanged);
        assert!(engine.is_dirty());
        assert!(!engine.can_undo());
        let (bytes, session) = crate::io::session_bundle(engine.session()).unwrap();
        let bytes = engine.project_data.bundle(bytes, &session).unwrap();
        let mut restored = crate::Engine::default();
        crate::io::open_session_bytes(&mut restored, "project.scraftz", &bytes).unwrap();
        assert_eq!(restored.project_extension("wingman"), Some(&extension));
        assert!(!restored.is_dirty());
        assert!(!restored.can_undo());
        restored.replace_session(Session::default());
        assert!(restored.project_extension("wingman").is_none());
    }
}
