use super::*;

#[test]
fn command_index_matches_the_advertised_host_contract() {
    let mut host = DesignApp::new(designcraft_engine::Session::new(), crate::Services::default());
    assert!(host.tools().iter().all(|tool| !tool.writes()), "Home has no edit target");
    host.run("file.new", json!({})).unwrap();
    let tools = host.tools();
    Tool::check_index(&tools, include_str!("../docs/wingman-commands.md"), true).unwrap();
    for (name, writes) in [("read_design_command", false), ("edit_design_command", true)] {
        assert_eq!(tools.iter().find(|tool| tool.name() == name).map(Tool::writes), Some(writes), "{name} access");
    }
}
