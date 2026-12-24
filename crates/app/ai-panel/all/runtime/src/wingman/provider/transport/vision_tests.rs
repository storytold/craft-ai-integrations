use super::*;

#[test]
fn credentials_only_follow_the_configured_origin() {
    for base in ["https://provider.example:443", "http://localhost:11434", "http://127.0.0.2:8080", "http://[::1]"] {
        assert!(header_destination(base, &format!("{base}/v1/models")).is_ok());
    }
    for (base, next) in [
        ("http://provider.example", "http://provider.example/v1/models"),
        ("http://localhost", "http://provider.example/v1/models"),
        ("https://provider.example", "https://other.example/v1/models"),
        ("http://localhost:9090", "http://localhost:8080/models"),
    ] {
        assert!(header_destination(base, next).is_err());
    }
}

#[test]
fn unlabelled_event_stream_accepts_a_bom_but_never_json() {
    assert_eq!(unlabelled_sse(b"\xef\xbb\xbfdata: {}\n\n", &mut 0), Some(true));
    assert_eq!(unlabelled_sse(b"\n: keepalive\n\ndata: {}\n\n", &mut 0), Some(true));
    assert_eq!(unlabelled_sse(b"\xef\xbb\xbf{\"data\":1}", &mut 0), Some(false));
    let mut scanned = 0;
    assert_eq!(unlabelled_sse(b"\xef\xbb", &mut scanned), None);
    assert_eq!(unlabelled_sse(b"\xef\xbb\xbf \n", &mut scanned), None);
    assert_eq!(scanned, 5);
    assert_eq!(unlabelled_sse(b"\xef\xbb\xbf \n \tdat", &mut scanned), None);
    assert_eq!(scanned, 7);
    assert_eq!(unlabelled_sse(b"\xef\xbb\xbf \n \tdata: {}", &mut scanned), Some(true));
    for prefix in ["id\n", "event\r\n", "retry\n", "data\n"] {
        assert_eq!(unlabelled_sse(prefix.as_bytes(), &mut 0), Some(true));
    }
    assert_eq!(unlabelled_sse(b"id", &mut 0), None);
    assert_eq!(unlabelled_sse(b"identity", &mut 0), Some(false));
}

#[test]
fn malformed_nonempty_discovery_is_not_an_empty_catalog() {
    assert!(discovery::parse_listing(&json!({"data":[{"id":null}]}), false).is_err());
    assert!(discovery::parse_listing(&json!({"models":[{"name":42}]}), true).is_err());
    assert!(discovery::parse_listing(&json!({"data":[]}), false).unwrap().is_empty());
    assert_eq!(discovery::parse_listing(&json!({"data":[{}, {"id":"local"}]}), false).unwrap().len(), 1);
}

#[test]
fn discovery_only_models_report_an_unusable_served_window() {
    let mut catalog = settings::fixture_catalog(
        json!({"language_models":{"openai_compatible":{"local":{"api_url":"http://localhost:8000/v1","auto_discover":true}}}}),
    );
    let mut issues = Vec::new();
    reconcile_listing(
        &catalog.hosts[0],
        Ok(vec![("tiny".into(), Some(1))]),
        &ListingCache::new(),
        &mut ListingCache::new(),
        &mut catalog.declared,
        &mut issues,
    );
    assert!(issues.iter().any(|issue| issue.contains("no room")));
}

#[test]
fn discovery_reuses_only_matching_listings_and_keeps_declared_model_policy() {
    let configured = |url: &str| {
        settings::fixture_catalog(json!({
            "language_models":{"ollama":{"api_url":url,"context_window":8192,
                "available_models":[{"name":"toolsmith","supports_tools":false,"max_output_tokens":4096}]}}
        }))
    };
    let offer = |mut c: settings::Catalog, reply, previous: &ListingCache| {
        let mut issues = vec![];
        let mut cache = ListingCache::new();
        reconcile_listing(&c.hosts[0], reply, previous, &mut cache, &mut c.declared, &mut issues);
        (c.declared, cache, issues)
    };
    let local = "http://localhost:11434";
    let (first, cache, notes) = offer(
        configured(local),
        Ok(vec![
            ("toolsmith:latest".into(), Some(4096)),
            ("toolsmith".into(), None),
            ("toolsmith".into(), Some(8192)),
            ("toolsmith:q4".into(), None),
        ]),
        &ListingCache::new(),
    );
    assert_eq!(first.len(), 2);
    assert!(!first[0].supports_tools);
    assert_eq!(first[0].model, "toolsmith");
    assert!(first[0].input_token_budget() > 0);
    assert!(first[0].output_limit().unwrap() < 4096 && !notes.is_empty());
    let wire = payload(&first[0], vec![], vec![]).unwrap();
    assert_eq!(wire["options"]["num_predict"], first[0].output_limit().unwrap());
    assert_eq!(wire["options"]["num_ctx"], 4096);
    let transient = || Err("timeout".into());
    let (retained, _, _) = offer(configured(local), transient(), &cache);
    assert_eq!(retained[1].model, "toolsmith:q4");
    let mut switched = configured(local);
    switched.hosts[0].template.credential_identity[0] ^= 1;
    assert_eq!(offer(switched, transient(), &cache).0.len(), 1);
    assert_eq!(offer(configured("http://localhost:11435"), transient(), &cache).0.len(), 1);
    let (fresh, _, _) = offer(configured(local), Ok(vec![("toolsmith".into(), Some(8192))]), &cache);
    assert_eq!(fresh.len(), 1);
    assert_eq!(fresh[0].output_limit(), Some(4096));
}

#[test]
fn discovery_keeps_ollama_identity_when_the_server_changes_alias_order() {
    let bare = ("registry:5000/team/toolsmith".to_owned(), Some(8192));
    let tagged = (format!("{}:latest", bare.0), Some(4096));
    for listed in [vec![tagged.clone(), bare.clone()], vec![bare.clone(), tagged.clone()], vec![tagged.clone()]] {
        let mut catalog = settings::fixture_catalog(json!({"language_models":{"ollama":{"api_url":"http://localhost:11434"}}}));
        reconcile_listing(&catalog.hosts[0], Ok(listed), &ListingCache::new(), &mut ListingCache::new(), &mut catalog.declared, &mut vec![]);
        let [agent] = catalog.declared.as_slice() else { panic!("expected one discovered model") };
        assert_eq!(agent.name, bare.0);
        assert_eq!(agent.model, bare.0);
        assert_eq!(agent.reported_context, Some(4096));
    }
    assert_eq!(merge_alias_limits(Protocol::Completions, vec![tagged.clone(), bare.clone()]), vec![tagged, bare]);
}

#[test]
fn discovery_uses_the_loaded_slot_not_architecture_or_output_size() {
    assert_eq!(served_context(&json!({"id":"local","meta":{"n_ctx":262144,"n_ctx_train":1048576},"max_output_tokens":8192})), Some(262144));
    assert_eq!(served_context(&json!({"max_model_len":128000,"meta":{"n_ctx":64000}})), Some(64000));
    assert_eq!(served_context(&json!({"meta":{"n_ctx":0,"n_ctx_train":262144},"max_output_tokens":8192})), None);
}

#[test]
fn native_vision_keeps_tool_receipts_and_places_pixels_only_on_the_user_message() {
    let mut messages = [
        json!({"role":"assistant","tool_calls":[{"id":"c","function":{"name":"inspect_visual","arguments":"{}"}}]}),
        json!({"role":"tool","tool_call_id":"c","content":"prepared"}),
        json!({"role":"user","content":[{"type":"text","text":"The selected chart"},
                {"type":"image_url","image_url":{"url":"data:image/png;base64,AA=="}}]}),
    ];
    native_history(&mut messages).unwrap();
    assert_eq!(messages[1], json!({"role":"tool","tool_name":"inspect_visual","content":"prepared"}));
    assert_eq!(messages[2], json!({"role":"user","content":"The selected chart","images":["AA=="]}));
    let mut linked = [json!({"role":"user","content":[{"type":"image_url","image_url":{"url":"https://external.invalid/picture.png"}}]})];
    assert!(native_history(&mut linked).is_err());
}
