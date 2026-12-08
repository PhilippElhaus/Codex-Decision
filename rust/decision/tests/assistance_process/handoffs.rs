use super::*;

fn hook(root: &Path, event: &Value) -> Value {
    let output = run(root, &[], &event.to_string());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn host_events_rank_scoped_evidence_through_each_provider_and_deliver_only_local_pointers() {
    for (name, flag, protocol) in [
        ("SubagentStart", "worker_briefing", "jev"),
        ("SessionStart", "compact_handoff", "openai"),
    ] {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        private_dir(root);
        configuration(root, "http://127.0.0.1:1/decide", protocol);
        let observed = json!({"hook_event_name":"PostToolUse", "cwd":root, "session_id":"handoff",
            "turn_id":"parent", "tool_name":"Bash", "tool_use_id":"first",
            "tool_input":{"command":"cargo test first"}, "tool_response":{"exit_code":0,"output":"passed"}});
        let scoped = root
            .join("sessions")
            .join(format!("{:x}", Sha256::digest(b"handoff")));
        let snapshot = scoped.join("logs").join("handoff-evidence.json");
        assert_eq!(hook(root, &observed), json!({}));
        assert!(!snapshot.exists());
        let settings = json!({"version":1,flag:true});
        assert!(run(root, &["--assistance-settings"], &settings.to_string())
            .status
            .success());
        assert_eq!(hook(root, &observed), json!({}));
        assert!(snapshot.is_file());
        let mut next = observed.clone();
        next["tool_use_id"] = json!("next");
        next["tool_input"]["command"] = json!("cargo test recovery");
        next["tool_response"] =
            json!({"exit_code":1,"output":"FAILED case: UNTRUSTED_OUTPUT_SENTINEL"});
        hook(root, &next);
        let mut secret = next;
        secret["tool_use_id"] = json!("private");
        secret["tool_response"] = json!("password=synthetic-secret");
        hook(root, &secret);
        let stored: Value = serde_json::from_slice(&fs::read(&snapshot).unwrap()).unwrap();
        assert_eq!(stored["rows"].as_array().unwrap().len(), 2);
        assert!(!stored.to_string().contains("synthetic-secret"));
        let host = root.join("codex-home/sessions/2026/12/08");
        private_dir(&host);
        let transcript = host.join("rollout-synthetic-child.jsonl");
        let header = json!({"type":"session_meta","payload":{"session_id":"handoff","id":"child","cwd":root,
            "parent_thread_id":"handoff","source":{"subagent":{"thread_spawn":{"parent_thread_id":"handoff"}}}}});
        let start = json!({"type":"event_msg","payload":{"type":"task_started","turn_id":"child-turn","root_turn_id":"parent"}});
        fs::write(&transcript, format!("{header}\n{start}\n")).unwrap();
        let worker = json!({"hook_event_name":"SubagentStart","cwd":root,"session_id":"handoff",
            "turn_id":"child-turn","transcript_path":transcript,"agent_type":"tester","agent_id":"child"});
        let compact = json!({"hook_event_name":"SessionStart","cwd":root,"session_id":"handoff","source":"compact"});
        let (active, disabled) = if name == "SubagentStart" {
            (&worker, &compact)
        } else {
            (&compact, &worker)
        };
        assert_eq!(hook(root, disabled), json!({}));
        let mut wrong_turn = active.clone();
        wrong_turn["turn_id"] = json!("other-turn");
        assert_eq!(hook(root, &wrong_turn), json!({}));
        assert!(!scoped.join("assistance").exists());
        let (endpoint, provider) = fixture_server(true, 3);
        configuration(root, &endpoint, protocol);
        let response = hook(root, active);
        let request = provider.join().unwrap();
        assert!(request.to_string().contains("candidate_001"));
        assert!(request.to_string().contains("UNTRUSTED_OUTPUT_SENTINEL"));
        assert_eq!(response["hookSpecificOutput"]["hookEventName"], name);
        let context = response["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        assert!(!context.contains("UNTRUSTED_OUTPUT_SENTINEL") && !context.contains("cargo test"));
        let references: Value = serde_json::from_str(context.lines().nth(1).unwrap()).unwrap();
        assert_eq!(references.as_array().unwrap().len(), 1);
        assert_eq!(references[0]["id"], stored["rows"][1]["id"]);
        assert_eq!(references[0]["evidence_file"], json!(snapshot));
        assert_eq!(references[0]["projected_lines"], json!([2]));
        assert_eq!(references[0]["exit_code"], 1);
    }
}
