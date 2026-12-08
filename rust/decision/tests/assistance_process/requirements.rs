use super::*;

fn invoke(data: &Path, event: Value) -> Value {
    let result = run(data, &[], &event.to_string());
    assert!(result.status.success());
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn unmet_deliverables_and_patch_conflicts_are_observations_only() {
    let root = tempfile::tempdir().unwrap();
    private_dir(root.path());
    let (endpoint, patch_provider) = review_server(false);
    configuration(root.path(), &endpoint, "openai");
    let settings = run(
        root.path(),
        &["--assistance-settings"],
        r#"{"version":1,"completion_verification":"enforce","requirements_review":true,"patch_review":true}"#,
    );
    assert!(settings.status.success());
    let prompt = json!({"hook_event_name":"UserPromptSubmit","session_id":"scope-thread","turn_id":"turn",
        "prompt":"Retain file A. Verify Windows and WSL."});
    assert_eq!(invoke(root.path(), prompt), json!({}));
    let patch = json!({"hook_event_name":"PreToolUse","session_id":"scope-thread","turn_id":"turn",
        "tool_name":"apply_patch","tool_input":{"command":"\n*** Begin Patch\n*** Environment ID: staging\n*** Update File: B\n@@\n-old\n+new\n@@ another\n-old2\n+new2\n*** Delete File: A\n*** End Patch\n\n"}});
    let response = invoke(root.path(), patch);
    assert!(response["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap()
        .contains("prompt 1 bytes"));
    assert!(response["hookSpecificOutput"]
        .get("permissionDecision")
        .is_none());
    assert!(response.get("decision").is_none());
    let user_notice = response["systemMessage"].as_str().unwrap();
    assert!(user_notice.contains("hunk 3 in A (patch lines 11–11)"));
    assert!(!user_notice.contains("in B") && !user_notice.contains("Verify Windows"));
    assert!(response["systemMessage"]
        .as_str()
        .unwrap()
        .contains("Retain file A"));
    let wire = patch_provider.join().unwrap();
    let hunks = &wire["input"][0]["content"][1]["data"]["requirement_scope"]["hunks"];
    assert_eq!(hunks.as_array().unwrap().len(), 3);
    assert_eq!(hunks[1]["file"], "B");
    assert_eq!(hunks[1]["start_line"], 8);
    assert!(hunks
        .as_array()
        .unwrap()
        .iter()
        .all(|h| h["environment_id"] == "staging"));
    assert_eq!(hunks[2]["body"], "*** Delete File: A\n");
    assert_eq!(
        wire["input"][0]["content"][1]["data"]["requirement_scope"]["prompts"][0],
        "Retain file A. Verify Windows and WSL."
    );

    let (endpoint, stop_provider) = review_server(false);
    configuration(root.path(), &endpoint, "jev");
    invoke(
        root.path(),
        json!({"hook_event_name":"PostToolUse","session_id":"scope-thread","turn_id":"turn",
        "tool_name":"Bash","tool_input":{"command":"cargo test"},"tool_response":"Windows tests passed."}),
    );
    // Child callbacks can share the root session, and even its turn ID. Neither
    // child prompts nor child observations may replace the root's snapshots.
    for (field, identity, turn) in [
        ("agent_id", "worker", "child-turn"),
        ("agent_type", "reviewer", "turn"),
    ] {
        for mut child in [
            json!({"hook_event_name":"UserPromptSubmit","prompt":"Child assignment"}),
            json!({"hook_event_name":"PreToolUse","tool_name":"apply_patch","tool_input":{"command":"*** Begin Patch\n*** Delete File: A\n*** End Patch"}}),
            json!({"hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"cargo test"},"tool_response":"Child-only observation"}),
            json!({"hook_event_name":"Stop","stop_hook_active":false,"last_assistant_message":"Child finished."}),
        ] {
            child[field] = json!(identity);
            child["session_id"] = json!("scope-thread");
            child["turn_id"] = json!(turn);
            assert_eq!(invoke(root.path(), child), json!({}));
        }
    }
    let stop = invoke(
        root.path(),
        json!({"hook_event_name":"Stop","session_id":"scope-thread","turn_id":"turn","stop_hook_active":false,
        "last_assistant_message":"Windows passed. File A remains."}),
    );
    assert!(stop.get("decision").is_none());
    assert!(stop["systemMessage"]
        .as_str()
        .unwrap()
        .contains("insufficient evidence"));
    let wire = stop_provider.join().unwrap();
    assert_eq!(wire["state"]["claims"].as_array().unwrap().len(), 2);
    assert!(wire["questions"].get("claim_source_001").is_some());
    assert_eq!(
        wire["state"]["requirement_scope"]["prompts"],
        json!(["Retain file A. Verify Windows and WSL."])
    );
    let evidence = wire["state"]["evidence"].as_array().unwrap();
    assert_eq!(evidence.len(), 1);
    assert!(evidence[0]["content"]
        .as_str()
        .unwrap()
        .contains("Windows tests passed."));
}
