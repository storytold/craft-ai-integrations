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
