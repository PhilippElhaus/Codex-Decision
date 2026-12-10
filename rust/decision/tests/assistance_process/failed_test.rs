use super::*;

#[test]
fn failed_test_offer_is_thread_local_click_only_and_respects_the_enable_switch() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    private_dir(root);
    let session = "failed-test-thread";
    let scoped = root
        .join("sessions")
        .join(format!("{:x}", Sha256::digest(session)));
    let receipt = scoped.join("logs/failed-test.json");
    let mut event = json!({"hook_event_name":"PostToolUse","session_id":session,"turn_id":"turn",
        "cwd":root,"tool_name":"Bash","tool_use_id":"original-exec-command",
        "tool_input":{"command":"node --test"},"tool_response":"assert.equal(1, 2)\n# tests 1\n# fail 1\n"});
    let invoke = |event: &Value| {
        let output = run(root, &[], &event.to_string());
        assert!(output.status.success());
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            json!({})
        );
    };
    invoke(&event);
    assert!(!receipt.exists());
    configuration(root, "http://127.0.0.1:1/unreachable", "openai");
    invoke(&event);
    let record: Value = serde_json::from_slice(&fs::read(&receipt).unwrap()).unwrap();
    assert_eq!(record["output"], event["tool_response"]);
    assert!(!root.join("logs/failed-test.json").exists());
    let health: Value =
        serde_json::from_slice(&fs::read(scoped.join("logs/hook-health.json")).unwrap()).unwrap();
    assert_eq!(health["api_requests"], 0);
    assert!(!scoped.join("assistance").exists());
    event["tool_input"] =
        json!({"command":"node --test other.js","environment":{"PASSWORD":"synthetic"}});
    event["tool_response"] = json!({"exit_code":1,"output":"separate failure"});
    invoke(&event);
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&receipt).unwrap()).unwrap(),
        record
    );
    event["session_id"] = json!("another-thread");
    event["tool_input"] = json!({"command":"node --test"});
    invoke(&event);
    let other = root
        .join("sessions")
        .join(format!("{:x}", Sha256::digest(b"another-thread")));
    assert!(other.join("logs/failed-test.json").exists());
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&receipt).unwrap()).unwrap(),
        record
    );
}
