use super::*;

#[test]
fn a_prompt_while_recovery_is_off_discards_the_prior_interrupted_operation() {
    let root = tempfile::tempdir().unwrap();
    private_dir(root.path());
    configuration(root.path(), "http://127.0.0.1:1/decide", "openai");
    let setting = |enabled| {
        let value = json!({"version":1,"interrupt_recovery":enabled});
        assert!(
            run(root.path(), &["--assistance-settings"], &value.to_string())
                .status
                .success()
        );
    };
    let send = |kind, turn| {
        let event = json!({"session_id":"fixture","turn_id":turn,"hook_event_name":kind,"tool_use_id":"old-call",
            "tool_name":"Bash","tool_input":{"command":"gh release create v1"},"prompt":"resume"});
        let output = run(root.path(), &[], &event.to_string());
        assert!(output.status.success());
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            json!({})
        );
    };
    setting(true);
    send("PreToolUse", "first");
    send("Interrupt", "first");
    setting(false);
    send("UserPromptSubmit", "second");
    setting(true);
    send("PreToolUse", "first");
    send("Interrupt", "first");
    send("UserPromptSubmit", "third");
}

#[test]
fn opting_out_while_the_resume_request_is_in_flight_withholds_the_advice() {
    let root = tempfile::tempdir().unwrap();
    private_dir(root.path());
    let directory = root.path().to_owned();
    let (endpoint, provider) = fixture_server_during(true, 0, move || {
        assert!(run(
            &directory,
            &["--assistance-settings"],
            r#"{"version":1,"interrupt_recovery":false}"#
        )
        .status
        .success());
    });
    configuration(root.path(), &endpoint, "openai");
    assert!(run(
        root.path(),
        &["--assistance-settings"],
        r#"{"version":1,"interrupt_recovery":true}"#
    )
    .status
    .success());
    let mut event = json!({"session_id":"fixture","turn_id":"turn-1","hook_event_name":"PreToolUse","tool_use_id":"id",
        "tool_name":"Bash","tool_input":{"command":"gh release create v1"}});
    for kind in ["PreToolUse", "Interrupt", "UserPromptSubmit"] {
        event["hook_event_name"] = json!(kind);
        if kind == "UserPromptSubmit" {
            event["turn_id"] = json!("turn-2");
            event["prompt"] = json!("resume");
        }
        let output = run(root.path(), &[], &event.to_string());
        assert!(output.status.success());
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            json!({})
        );
    }
    provider.join().unwrap();
}

#[test]
fn interrupted_release_uses_a_private_choice_only_on_explicit_resume() {
    let root = tempfile::tempdir().unwrap();
    private_dir(root.path());
    let (endpoint, provider) = server();
    configuration(root.path(), &endpoint, "openai");
    let session = "interruption-fixture";
    let send = |mut event: Value| {
        event["session_id"] = json!(session);
        let output = run(root.path(), &[], &event.to_string());
        assert!(output.status.success());
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let pre = json!({"turn_id":"private-turn","hook_event_name":"PreToolUse","tool_use_id":"private-call",
        "tool_name":"Bash","tool_input":{"command":"gh release create private-tag"}});
    let interrupt = json!({"turn_id":"private-turn","hook_event_name":"Interrupt"});
    let resume = json!({"turn_id":"next-turn","hook_event_name":"UserPromptSubmit","prompt":"please resume"});
    let scope = root
        .path()
        .join("sessions")
        .join(format!("{:x}", Sha256::digest(session.as_bytes())));
    assert_eq!(send(pre.clone()), json!({}));
    assert_eq!(send(interrupt.clone()), json!({}));
    assert!(!scope.join("interrupt-recovery").exists());
    assert!(run(
        root.path(),
        &["--assistance-settings"],
        r#"{"version":1,"interrupt_recovery":true}"#
    )
    .status
    .success());

    assert_eq!(send(pre), json!({}));
    assert_eq!(send(interrupt), json!({}));
    assert!(!provider.is_finished());
    let answer = send(resume.clone());
    let context = answer["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(context.contains("Read the release record"));
    assert_eq!(send(resume), json!({}));
    let request = provider.join().unwrap();
    assert_eq!(
        request["input"][0]["content"][1]["data"],
        json!({"unconfirmed_operations":["release"]})
    );
    let wire = request.to_string();
    for private in [
        session,
        "please resume",
        "private-tag",
        "private-turn",
        "private-call",
        "gh release",
    ] {
        assert!(!wire.contains(private));
    }
}
