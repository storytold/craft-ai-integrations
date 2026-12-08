use super::*;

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
