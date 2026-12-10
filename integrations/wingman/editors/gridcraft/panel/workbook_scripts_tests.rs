use super::*;

#[test]
fn streamed_script_identity_matches_the_same_visible_json_without_a_second_full_projection() {
    let steps = vec![json!({"command":"cell.set","params":{"sheet":"Sheet1","cell":"A1","input":"Δ","secret":"private"}})];
    let expected = Json::Array(steps.iter().map(script_step).collect());
    assert_eq!(
        craft_ai_agents::wingman::arguments::snapshot_revision(&VisibleSteps(&steps)).unwrap(),
        craft_ai_agents::wingman::arguments::snapshot_revision(&expected).unwrap()
    );
}

#[test]
fn dispatcher_continues_a_named_script_without_losing_its_identity() {
    let mut session = gridcraft_engine::Session::new();
    session.new_workbook();
    let text = "Δ".repeat(12_000);
    session
        .execute(
            "automate.newScript",
            json!({"name":"Fill","commands":[{"command":"cell.set","params":{"sheet":"Sheet1","cell":"A1","input":text}}]}),
        )
        .unwrap();
    let mut app = SheetApp::new(session, Default::default());
    let mut args = json!({"name":"Fill"});
    let mut chunks = String::new();
    loop {
        let page = super::execute(&mut app, "read_script", &args, false).unwrap();
        assert_eq!(page["name"], "Fill");
        chunks.push_str(page["items"][0]["argsJsonChunk"].as_str().unwrap());
        if page["continue"].is_null() {
            break;
        }
        args = page["continue"].clone();
        assert_eq!(args["name"], "Fill");
    }
    assert_eq!(serde_json::from_str::<Json>(&chunks).unwrap()["input"], text);
}

#[test]
fn saved_steps_keep_the_explicit_sheet_and_recheck_native_protection_when_run() {
    let mut session = gridcraft_engine::Session::new();
    session.new_workbook();
    session.execute("home.insertSheet", json!({"name":"Locked"})).unwrap();
    session.execute("review.protectSheet", json!({})).unwrap();
    let mut app = SheetApp::new(session, Default::default());
    let script = |sheet| json!({"name":"Fill","steps":[{"tool":"set_cell","args":{"sheet":sheet,"cell":"A1","input":"value"}}]});
    assert!(super::execute(&mut app, "save_script", &script("Sheet1"), true).is_ok());
    assert_eq!(app.run("automate.runScript", json!({"name":"Fill"})).unwrap()["ran"], 1);
    let read = super::execute(&mut app, "read_script", &json!({"name":"Fill"}), false).unwrap();
    assert_eq!(read["items"][0]["args"]["sheet"], "Sheet1");
    let mut blocked = script("Locked");
    blocked["name"] = json!("Blocked");
    super::execute(&mut app, "save_script", &blocked, true).unwrap();
    assert!(app.run("automate.runScript", json!({"name":"Blocked"})).is_err());
}

#[test]
fn saved_script_projects_border_style_and_pages_only_allowed_arguments() {
    let border = script_step_page(&json!({"command":"home.borders","params":{"sheet":"Sheet1","range":"B1","preset":"all","style":"dashed"}}), 0, 0);
    assert_eq!(border["args"]["lineStyle"], "dashed");
    let text = "Δ".repeat(20_000);
    let step = json!({"command":"cell.set","params":{"sheet":"Sheet1","cell":"A1","input":text,"secret":"sensitive"}});
    let mut read = String::new();
    let mut at = 0;
    loop {
        let page = script_step_page(&step, 3, at);
        assert!(page["parametersOmitted"].as_bool().unwrap());
        assert!(page.to_string().len() < MAX_RESULT);
        read.push_str(page["argsJsonChunk"].as_str().unwrap());
        let Some(next) = page["continue"]["argumentOffset"].as_u64() else { break };
        assert_eq!(page["continue"]["offset"], 3);
        at = next as usize;
    }
    let args: Json = serde_json::from_str(&read).unwrap();
    assert_eq!(args["input"], text);
    assert!(args.get("secret").is_none());
}

#[test]
fn a_script_continuation_never_mixes_revisions() {
    let mut script =
        json!({"commands":[{"command":"cell.set","params":{"sheet":"Sheet1","cell":"A1","input":"Δ".repeat(20_000),"secret":"private"}}]});
    let first = script_page(&script, &json!({})).unwrap();
    let next = &first["items"][0]["continue"];
    assert!(next["argumentOffset"].as_u64().unwrap() > 0);
    assert_eq!(first["nextOffset"], 0);
    assert!(script_page(&script, next).unwrap()["items"][0]["argsJsonChunk"].as_str().is_some());
    script["commands"][0]["params"]["secret"] = json!("changed private field");
    assert_eq!(script_page(&script, &json!({})).unwrap()["revision"], first["revision"]);
    script["commands"][0]["params"]["input"] = json!("short replacement");
    assert!(script_page(&script, next).is_err());
    assert!(script_page(&script, &json!({"offset":1})).is_err());
}
