use super::*;
use std::collections::BTreeSet;

#[test]
fn mixer_tools_address_the_named_track_even_when_a_different_track_is_selected() {
    use soundcraft_model::{ChannelFormat, TrackKind};
    let mut engine = soundcraft_engine::Engine::default();
    let session = engine.session_mut();
    let selected = session.add_track(TrackKind::Audio, ChannelFormat::Stereo, Some("selected"));
    let named = session.add_track(TrackKind::Audio, ChannelFormat::Stereo, Some("named"));
    session.edit.selected_tracks = vec![selected];
    let mut app = SoundApp::new(engine, None, crate::Services::default());
    let (mut target, mut destination) = app.initial_scope();
    let mixer = &app.engine.session().track(selected).unwrap().mixer;
    let (selected_pan, selected_volume) = (mixer.pan.clone(), mixer.volume_db);
    app.call("set_track_volume", &json!({"track":named,"db":-13.0})).unwrap();
    assert!(!app.rebind(&mut (), &mut target, &mut destination).unwrap());
    app.call("set_track_pan", &json!({"track":named,"pan":0.75,"channel":0})).unwrap();
    assert_eq!(app.engine.session().track(named).unwrap().mixer.volume_db, -13.0);
    assert_eq!(app.engine.session().track(named).unwrap().mixer.pan[0], 0.75);
    assert_eq!(app.engine.session().track(selected).unwrap().mixer.pan, selected_pan);
    assert_eq!(app.engine.session().track(selected).unwrap().mixer.volume_db, selected_volume);
}

#[test]
fn command_index_matches_the_advertised_host_contract() {
    let host = SoundApp::new(soundcraft_engine::demo::demo_engine(), None, crate::Services::default());
    let tools = host.tools();
    let names: BTreeSet<_> = tools.iter().map(Tool::name).collect();
    assert_eq!(tools.len(), names.len(), "duplicate Wingman tool");
    let index = include_str!("../docs/wingman-commands.md");
    let documented: BTreeSet<_> = index.lines().filter_map(|line| line.strip_prefix("| `")?.split_once("` |").map(|(name, _)| name)).collect();
    assert_eq!(names, documented, "update the command index with the editor contract");
    for (name, writes) in [
        ("session_info", false),
        ("write_midi_phrase", true),
        ("muz_reference", false),
        ("muz_check", false),
        ("muz_read", false),
        ("muz_apply", true),
    ] {
        assert_eq!(tools.iter().find(|tool| tool.name() == name).map(Tool::writes), Some(writes), "{name} access");
    }
}
