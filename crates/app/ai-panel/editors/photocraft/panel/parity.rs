use super::*;

#[test]
fn command_index_matches_the_advertised_host_contract() {
    let host = PhotocraftApp::new(photocraft_engine::Session::new(), crate::Services::default());
    let tools = host.tools();
    Tool::check_index(&tools, include_str!("../docs/wingman-commands.md"), true).unwrap();
    for (name, writes) in [("read_photo_command", false), ("edit_photo_command", true)] {
        assert_eq!(tools.iter().find(|tool| tool.name() == name).map(Tool::writes), Some(writes), "{name} access");
    }
}
