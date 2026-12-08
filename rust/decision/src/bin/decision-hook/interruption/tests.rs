use super::*;
use std::cell::Cell;

fn event(name: &str, turn: &str) -> Value {
    json!({"hook_event_name":name,"session_id":"synthetic-session","turn_id":turn})
}

fn call(name: &str, id: &str, command: &str, result: Value) -> Value {
    json!({"hook_event_name":name,"session_id":"synthetic-session","turn_id":"turn-1",
        "tool_use_id":id,"tool_name":"Bash","tool_input":{"command":command},"tool_response":result})
}

fn submitted(text: &str) -> Value {
    let mut res = event("UserPromptSubmit", "turn-2");
    res["prompt"] = json!(text);
    res
}

fn observe(root: &Path, event: Value) {
    assert_eq!(
        handle(root, &event, |_| panic!("unexpected provider request")).unwrap(),
        json!({})
    );
}

#[test]
fn terminal_results_respect_the_separate_patch_and_shell_host_contracts() {
    let raw = "Success. Updated the following files:\nM src/example.rs\n";
    let formatted = format!("Exit code: 0\nWall time: 0.1 seconds\nOutput:\n{raw}");
    let counted = format!(
        "Exit code: 0\r\nWall time: 0 seconds\r\nTotal output lines: 20\r\nOutput:\r\n{raw}"
    );
    let typed = json!({"output":"private success text","exit_code":0,"wall_time_seconds":0.2,"chunk_id":"123"});
    let block = json!([{"type":"text","text":typed.to_string()}]);
    let cases = [
        ("apply_patch", json!(raw), true),
        ("apply_patch", json!(formatted), true),
        ("apply_patch", json!(counted), true),
        (
            "apply_patch",
            json!(formatted.replace("Exit code: 0", "Exit code: 1")),
            false,
        ),
        (
            "apply_patch",
            json!("Success. Updated the following files:\n"),
            false,
        ),
        ("Bash", json!(formatted), false),
        (
            "Bash",
            json!("https://example.invalid/releases/tag/v1"),
            false,
        ),
        ("Bash", typed.clone(), true),
        (
            "Bash",
            json!({"content":block,"structuredContent":typed,"isError":false}),
            true,
        ),
        (
            "Bash",
            json!({"content":block,"structuredContent":{"output":"different","exit_code":0}}),
            false,
        ),
        ("Bash", json!({"content":block}), false),
        (
            "Bash",
            json!({"exit_code":0,"isError":true,"output":"text"}),
            false,
        ),
    ];
    for (tool, result, confirmed) in cases {
        let temp = tempfile::tempdir().unwrap();
        let mut start = call("PreToolUse", "id", "git push", Value::Null);
        start["tool_name"] = json!(tool);
        let mut end = start.clone();
        end["hook_event_name"] = json!("PostToolUse");
        end["tool_response"] = result;
        observe(temp.path(), start);
        observe(temp.path(), end);
        observe(temp.path(), event("Interrupt", "turn-1"));
        let res = handle(temp.path(), &submitted("continue"), |_| {
            Ok("review_activity".into())
        })
        .unwrap();
        assert_eq!(res == json!({}), confirmed, "{tool}: {res}");
    }
}

#[test]
fn release_interruption_records_only_metadata_and_recommends_a_read_only_check_once() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    observe(
        root,
        call(
            "PreToolUse",
            "private-call-id",
            "gh release create private-tag",
            Value::Null,
        ),
    );
    observe(root, event("Interrupt", "turn-1"));
    let bytes = fs::read_to_string(root.join("interrupt-recovery/operations-v1.json")).unwrap();
    for private in ["private-call-id", "private-tag", "gh release", "turn-1"] {
        assert!(!bytes.contains(private));
    }
    let res = handle(root, &submitted("Please resume!"), |ops| {
        assert_eq!(ops, &[Operation::Release]);
        Ok("inspect_release".into())
    })
    .unwrap();
    assert!(res["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap()
        .contains("Read the release record"));
    assert!(res.get("decision").is_none());
    observe(root, submitted("Please resume!"));
}

#[test]
fn confirmation_order_including_a_late_terminal_result_never_reopens_a_call() {
    let started = call("PreToolUse", "id", "git push", Value::Null);
    let finished = call(
        "PostToolUse",
        "id",
        "git push",
        json!({"output":"ok","exit_code":0}),
    );
    for (first, second) in [
        (started.clone(), finished.clone()),
        (finished.clone(), started.clone()),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        observe(root, first);
        observe(root, event("Interrupt", "turn-1"));
        observe(root, second);
        observe(root, submitted("continue"));
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    observe(root, started);
    observe(root, event("Interrupt", "turn-1"));
    assert_eq!(
        handle(root, &submitted("continue"), |_| {
            observe(root, finished);
            Ok("inspect_remote_ref".into())
        })
        .unwrap(),
        json!({})
    );
}

#[test]
fn partial_failure_or_a_yielded_command_keeps_its_effects_unconfirmed() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for (id, command, response) in [
        ("A", "git push", json!({"exit_code":1,"output":"partial"})),
        (
            "B",
            "systemctl restart synthetic",
            json!({"session_id":162,"exit_code":null}),
        ),
        (
            "C",
            "gh release upload tag",
            json!("Process exited with code 0"),
        ),
    ] {
        observe(root, call("PreToolUse", id, command, Value::Null));
        observe(root, call("PostToolUse", id, command, response));
    }
    observe(root, event("Interrupt", "turn-1"));
    let res = handle(root, &submitted("resume"), |ops| {
        assert_eq!(ops.len(), 3);
        Ok("malicious freeform text".into())
    })
    .unwrap()
    .to_string();
    assert!(res.contains("Review the recorded tool activity"));
    assert!(!res.contains("malicious"));
}

#[test]
fn bounded_overflow_or_missing_identity_yields_only_a_local_review() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for n in 0..=CALL_LIMIT {
        observe(
            root,
            call("PreToolUse", &n.to_string(), "git commit", Value::Null),
        );
    }
    let mut missing = call("PreToolUse", "id", "git push", Value::Null);
    missing["tool_use_id"] = Value::Null;
    observe(root, missing);
    observe(root, event("Interrupt", "turn-1"));
    let res = handle(root, &submitted("continue"), |_| {
        panic!("incomplete evidence reached provider")
    })
    .unwrap();
    assert!(res
        .to_string()
        .contains("Review the recorded tool activity"));
    assert!(
        fs::metadata(root.join("interrupt-recovery/operations-v1.json"))
            .unwrap()
            .len()
            < 16_384
    );
}

#[test]
fn unrelated_prompts_subagents_and_unrecognized_operations_do_not_trigger_recovery() {
    for prompt in [
        "new task",
        "do not resume",
        "continue? and publish",
        "resume this unrelated deployment",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        observe(root, call("PreToolUse", "id", "git push", Value::Null));
        observe(root, event("Interrupt", "turn-1"));
        observe(root, submitted(prompt));
        let mut later = submitted("resume");
        later["turn_id"] = json!("turn-3");
        observe(root, later);
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut child = call("PreToolUse", "id", "git push", Value::Null);
    child["agent_id"] = json!("worker");
    observe(root, child);
    observe(
        root,
        call("PreToolUse", "id", "gh release view tag", Value::Null),
    );
    observe(root, event("Interrupt", "turn-1"));
    observe(root, submitted("resume"));
}

#[test]
fn provider_failure_returns_only_the_local_verification_advice() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    observe(root, call("PreToolUse", "id", "git push", Value::Null));
    observe(root, event("Interrupt", "turn-1"));
    let called = Cell::new(0);
    let result = handle(root, &submitted("resume"), |_| {
        called.set(called.get() + 1);
        Err("private error".into())
    })
    .unwrap();
    assert_eq!(called.get(), 1);
    assert!(result
        .to_string()
        .contains("Review the recorded tool activity"));
    assert!(!result.to_string().contains("private error"));
}

#[test]
fn same_turn_steering_cancels_an_outstanding_resume_suggestion() {
    let temp = tempfile::tempdir().unwrap();
    observe(
        temp.path(),
        call("PreToolUse", "id", "git push", Value::Null),
    );
    observe(temp.path(), event("Interrupt", "turn-1"));
    let feedback = handle(temp.path(), &submitted("resume"), |_| {
        observe(temp.path(), submitted("start something different"));
        Ok("inspect_remote_ref".into())
    })
    .unwrap();
    assert_eq!(feedback, json!({}));
}
