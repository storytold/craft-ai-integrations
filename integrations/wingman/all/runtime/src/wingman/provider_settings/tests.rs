use super::build_catalog;

#[test]
fn offline_catalog_never_reads_account_credentials_and_aliases_have_distinct_identities() {
    let config = json!({"language_models":{"openai_compatible":{"fixture":{"api_url":"http://localhost:8000/v1","api_key_env":"PATH","available_models":[{"name":"demo"}]}}}});
    let fixture = super::fixture_catalog(config.clone());
    assert!(!fixture.declared[0].headers.contains_key(http::header::AUTHORIZATION));
    let mut duplicate = config;
    duplicate["wingman"] = json!({"agents":{"demo":{"provider":"fixture","model":"demo"}}});
    assert!(super::build_catalog_inner(serde_json::from_value(duplicate).unwrap(), false).err().unwrap().contains("occurs twice"));
}

#[test]
fn browser_remember_does_not_persist_opaque_headers_or_process_environments() {
    use super::contains_credentials;
    assert!(!contains_credentials(&serde_json::from_str(super::EXAMPLE).unwrap()));
    assert!(!contains_credentials(&json!({"provider":{"api_key_env":"LOCAL_API_KEY","custom_headers":{}}})));
    assert!(contains_credentials(&json!({"providers":[{"custom_headers":{"x-tenant":"test-value"}}]})));
    assert!(contains_credentials(&json!({"context_servers":{"local":{"env":{"TOKEN":"test-value"}}}})));
    assert!(contains_credentials(&json!({"provider":{"api_key":"test-value"}})));
}

#[test]
fn suffixes_are_only_trimmed_from_paths_and_credentials_partition_accounts() {
    for (raw, root) in [
        ("https://v1", "https://v1"),
        ("https://api", "https://api"),
        ("https://v1:8081/models/api/chat", "https://v1:8081/models"),
        ("https://[::1]:8000/v1/", "https://[::1]:8000"),
    ] {
        assert_eq!(super::base_url(raw, true).unwrap(), root);
    }
    assert_eq!(super::base_url("https://chat/completions", false).unwrap(), "https://chat/completions");
    let custom = std::collections::BTreeMap::new();
    let a = super::auth_snapshot(&custom, Some("account-a".into())).unwrap();
    let b = super::auth_snapshot(&custom, Some("account-b".into())).unwrap();
    assert_ne!(a.1, b.1);
    assert_eq!(a.1, super::auth_snapshot(&custom, Some("account-a".into())).unwrap().1);
    assert_ne!(a.1, super::auth_snapshot(&[("X-Tenant".into(), "other".into())].into(), Some("account-a".into())).unwrap().1);
}
use serde_json::json;

#[test]
fn context_choice_reserves_output_and_cannot_expand_the_served_window() {
    let parse = |model| {
        build_catalog(
            serde_json::from_value(json!({"language_models":{"openai_compatible":{"desk":{
                "api_url":"http://localhost:8000/v1","available_models":[model]
            }}}}))
            .unwrap(),
        )
    };
    let mut catalog = parse(json!({"name":"local","context_window":8192,"max_output_tokens":1024})).unwrap();
    let a = &mut catalog.declared[0];
    a.reported_context = Some(6000);
    assert!(a.allows_context_choice(4096));
    assert!(!a.allows_context_choice(8192) && !a.allows_context_choice(1024));
    assert_eq!(a.context_choices().last(), Some(&6000));
    a.context_choice = Some(4096);
    assert_eq!(a.input_token_budget(), 4096 - 1024);
    a.reported_context = Some(3000);
    assert_eq!(a.input_token_budget(), 3000 - 1024);
    let full = parse(json!({"name":"local","context_window":262144,"max_output_tokens":52429})).unwrap();
    let full = &full.declared[0];
    assert_eq!(full.context_choices().last(), Some(&262144));
    assert_eq!((full.context_tokens(), full.input_token_budget()), (262144, 209715));
    assert!(parse(json!({"name":"local","max_tokens":2048,"max_output_tokens":2048})).is_err());
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn native_chat_posts_the_draft_and_delivers_the_stream_to_the_thread() {
    use crate::{Host, Tool, Wingman};
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        time::{Duration, Instant},
    };
    struct Document;
    impl Host for Document {
        fn app_name(&self) -> &'static str {
            "Editor"
        }
        fn target(&self) -> String {
            "test document".into()
        }
        fn reference(&self, _: &str) -> Option<serde_json::Value> {
            None
        }
        fn references(&self) -> &'static [&'static str] {
            &["document", "selection"]
        }
        fn tools(&self) -> Vec<Tool> {
            vec![]
        }
        fn call(&mut self, _: &str, _: &serde_json::Value) -> Result<serde_json::Value, String> {
            Err("No editing tools".into())
        }
    }
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let origin = format!("http://{}/v1", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let worker = std::thread::spawn(move || {
        let mut conn = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => std::thread::sleep(Duration::from_millis(2)),
                Err(e) => panic!("No chat request: {e}"),
            }
        };
        conn.set_nonblocking(false).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut reader = BufReader::new(&conn);
        let mut header = String::new();
        reader.read_line(&mut header).unwrap();
        assert!(header.starts_with("POST /v1/chat/completions "));
        let mut length = None;
        loop {
            header.clear();
            assert_ne!(reader.read_line(&mut header).unwrap(), 0);
            if header.trim().is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':')
                && name.eq_ignore_ascii_case("Content-Length")
            {
                length = value.trim().parse().ok();
            }
        }
        let mut body = vec![0; length.unwrap()];
        reader.read_exact(&mut body).unwrap();
        let msg: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(msg["messages"].as_array().unwrap().last().unwrap()["content"], "Hello editor");
        let sse = ": keepalive\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"Local reply\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
        // DONE completes the application stream even without a terminal HTTP body chunk.
        write!(
            conn,
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n{sse}\r\n",
            sse.len()
        )
        .unwrap();
    });
    let config = json!({"language_models":{"openai_compatible":{"fixture":{"api_url":origin,"api_key_env":"WINGMAN_TEST_UNUSED_KEY",
            "available_models":[{"name":"fixture","supports_tools":false}]}}}});
    let mut pane = Wingman { loaded: true, ..Wingman::default() };
    pane.catalog(build_catalog(serde_json::from_value(config).unwrap()).unwrap().declared);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut doc = Document;
    let mut frame = |pane: &mut Wingman, events| {
        let raw =
            egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960., 680.))), events, ..Default::default() };
        let mut output = ctx.run_ui(raw, |ui| {
            egui::Panel::right("wingman").default_size(330.).show(ui, |ui| assert!(!pane.show(ui, &mut doc)));
        });
        output.textures_delta.clear();
        output.platform_output.accesskit_update.and_then(|tree| {
            tree.nodes.into_iter().find_map(|(_, n)| {
                let b = n.bounds()?;
                (n.label() == Some("Send") && !n.is_disabled()).then(|| egui::pos2(((b.x0 + b.x1) / 2.) as f32, ((b.y0 + b.y1) / 2.) as f32))
            })
        })
    };
    frame(&mut pane, vec![]);
    assert!(pane.composer_focused(&ctx));
    frame(&mut pane, vec![egui::Event::Text("/help".into())]);
    // Let both the scroll area and its suggestions settle before a normal mouse click.
    let _ = frame(&mut pane, vec![]);
    let pos = frame(&mut pane, vec![]).expect("enabled Send button");
    let click = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    let down = frame(&mut pane, vec![egui::Event::PointerMoved(pos), click(true)]);
    let up = frame(&mut pane, vec![click(false)]);
    assert!(
        pane.composer.text.is_empty() && pane.thread.log.iter().any(|l| l.text.starts_with("References:")),
        "clicking Send must run /help; at {pos:?}, down {down:?}, up {up:?}, draft={}, note={}",
        pane.composer.text,
        pane.note
    );
    pane.focus_composer();
    frame(&mut pane, vec![]);
    let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    frame(&mut pane, vec![egui::Event::Text("@".into())]);
    frame(&mut pane, vec![key(egui::Key::ArrowDown, egui::Modifiers::NONE)]);
    assert!(pane.composer.selected_row.is_some_and(|row| ctx.memory(|m| m.has_focus(row))));
    frame(&mut pane, vec![key(egui::Key::Enter, egui::Modifiers::NONE)]);
    assert_eq!(pane.composer.text, "@selection ", "Enter on a suggestion accepts it without sending a request");
    assert!(pane.composer_focused(&ctx) && pane.turn.is_none());
    frame(
        &mut pane,
        vec![egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE }],
    );
    frame(&mut pane, vec![key(egui::Key::A, egui::Modifiers::COMMAND)]);
    frame(&mut pane, vec![egui::Event::Text("Hello editor".into())]);
    assert_eq!(pane.composer.text, "Hello editor");
    frame(&mut pane, vec![key(egui::Key::Enter, egui::Modifiers::NONE)]);
    assert!(pane.composer.text.is_empty(), "Enter must send the typed draft");
    while pane.turn.is_some() && Instant::now() < deadline {
        frame(&mut pane, vec![]);
        std::thread::sleep(Duration::from_millis(2));
    }
    worker.join().unwrap();
    assert!(pane.turn.is_none(), "turn did not complete");
    assert!(pane.thread.log.iter().any(|line| line.speaker == "Assistant" && line.text == "Local reply"), "{}", pane.note);
}

#[test]
fn external_agent_settings_are_not_discoverable_models_or_mcp_servers() {
    let mut config = json!({"agent_servers":{"external":{"type":"custom","command":"acp-example"}},
                                "context_servers":{"tools":{"url":"https://example.org/mcp"}}});
    let parsed = |v| build_catalog(serde_json::from_value(v).unwrap());
    assert!(parsed(config.clone()).err().is_some_and(|e| e.contains("ACP") && e.contains("language_models")));
    config["language_models"] = json!({"ollama":{}});
    let catalog = parsed(config).unwrap();
    assert!(catalog.declared.is_empty());
    assert_eq!(catalog.hosts.len(), 1);
    assert!(catalog.hosts[0].discover);
}

#[test]
fn unannotated_and_discovery_only_models_leave_effort_to_the_server_until_chosen() {
    let catalog = build_catalog(
        serde_json::from_value(json!({
            "language_models":{"openai_compatible":{"local":{"api_url":"http://localhost:8080/v1","available_models":[{"name":"configured"}]}}},
            "wingman":{"agents":{"Maximum":{"provider":"local","model":"configured","effort":"max"}}}
        }))
        .unwrap(),
    )
    .unwrap();
    let request = |a: &super::Agent| super::super::transport::payload(a, Vec::new(), Vec::new()).unwrap();
    let model = catalog.declared.iter().find(|a| a.name == "configured").unwrap();
    let mut discovered = catalog.hosts[0].template.clone();
    discovered.model = "discovered".into();
    for mut a in [model.clone(), discovered] {
        assert!(request(&a).get("reasoning_effort").is_none());
        for (chosen, sent) in [("med", "medium"), ("Extra-High", "xhigh"), ("max", "max"), ("none", "none")] {
            a.thinking.preference(a.protocol, None, Some(chosen)).unwrap();
            assert_eq!(request(&a)["reasoning_effort"], sent);
        }
        a.thinking.preference(a.protocol, None, Some("default")).unwrap();
        assert!(request(&a).get("reasoning_effort").is_none());
    }
    assert_eq!(request(catalog.declared.iter().find(|a| a.name == "Maximum").unwrap())["reasoning_effort"], "max");
}

#[test]
fn model_ref_and_alias_preferences_reach_separate_requests_for_the_same_model() {
    let catalog = build_catalog(
        serde_json::from_value(json!({
            "language_models": {"openai_compatible": {"desk": {
                "api_url":"http://localhost:8000/v1",
                "available_models":[{"name":"demo","reasoning_effort_levels":"none,low,high"}]
            }}},
            "agent":{"default_model":{"provider":"desk","model":"demo","effort":"low","enable_thinking":true}},
            "wingman":{"agents":{
                "Deliberate":{"provider":"desk","model":"demo","effort":"high"},
                "Fast":{"provider":"desk","model":"demo","enable_thinking":false}
            }}
        }))
        .unwrap(),
    )
    .unwrap();
    let effort = |name: &str| {
        let a = catalog.declared.iter().find(|a| a.name == name).unwrap();
        super::super::transport::payload(a, Vec::new(), Vec::new()).unwrap()["reasoning_effort"].clone()
    };
    assert_eq!(effort("demo"), "low");
    assert_eq!(effort("Deliberate"), "high");
    assert_eq!(effort("Fast"), "none");
}

#[test]
fn protocol_changes_rebind_live_and_saved_destination_identity() {
    use super::super::super::{AgentKey, project::Profile};
    let pane = super::super::super::Wingman::<()>::offline_test_fixture();
    let mut agent = pane.agents[0].clone();
    let live = AgentKey::from(&agent);
    let saved = Profile::from(&agent);
    let old_route = agent.chat_url();
    agent.protocol = super::Protocol::Ollama;
    assert_ne!(agent.chat_url(), old_route);
    assert!(AgentKey::from(&agent) != live);
    assert_ne!(Profile::from(&agent), saved);
}
