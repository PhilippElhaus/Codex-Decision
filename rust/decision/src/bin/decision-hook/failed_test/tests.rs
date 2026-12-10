use super::*;

#[test]
fn captured_evidence_fits_both_wire_formats_after_json_escaping() {
    use codex_decision::provider::Provider;
    let output = format!(
        "AssertionError: expected 38\n{}",
        "\x1b\n\"\\".repeat(6_000)
    );
    let text = excerpt(&output).unwrap();
    assert!(text.contains("AssertionError: expected 38"));
    assert!(text.len() < output.len() && output.contains(text));
    let input =
        json!({"workflow":"triage_failure","failure":{"name":"\\".repeat(512),"output":text}});
    for (model, protocol) in [
        ("gpt-6-luna", Provider::OpenAi),
        ("decision/default", Provider::TypeSafe),
    ] {
        codex_decision::assistance::prepare(&input, model, protocol).unwrap();
    }
}

#[test]
fn recognizes_direct_test_commands_and_completed_runner_summaries() {
    for cmd in [
        "cargo test --locked",
        "go test ./...",
        "dotnet test",
        "npm.cmd test",
        "pnpm --dir app run test:unit",
        "node --test example.cjs",
        "python3 -B -m unittest",
        "python -m pytest",
        "pytest -q",
        "py -3 -m pytest",
        "npx vitest run",
        "jest",
        "make test",
    ] {
        assert!(runner::is_test_command(cmd), "{cmd}");
    }
    for cmd in [
        "cargo build",
        "npm run lint",
        "git status",
        "echo 'cargo test'",
        "node file.js --test",
        "python file.py -m pytest",
        "cargo test | head",
        "cargo test && false",
        "pytest; false",
    ] {
        assert!(!runner::is_test_command(cmd), "{cmd}");
    }
    for output in [
        "test result: FAILED. 0 passed; 1 failed; 0 ignored",
        "ℹ fail 2",
        "# fail 1",
        "FAILED (failures=1)",
        "== 1 failed, 4 passed in 1.0s ==",
        "1 error in 0.1s",
        "Test Suites: 1 failed, 2 passed, 3 total",
        "Test Files  1 failed | 2 passed (3)",
        "FAIL\texample/pkg\t0.01s",
        "Failed!  - Failed: 1, Passed: 0",
        "4 tests completed, 1 failed",
        "[ERROR] Tests run: 3, Failures: 0, Errors: 1, Skipped: 0, Time elapsed: 0.1 s",
    ] {
        assert_eq!(runner::text_failed(output), Some(true), "{output}");
    }
    for output in [
        "test result: ok. 1 passed; 0 failed",
        "ℹ fail 0",
        "==== 2 passed in 0.5s ====",
        "Ran 3 tests in 0.1s\n\nOK",
        "ok\texample/pkg\t0.01s",
    ] {
        assert_eq!(runner::text_failed(output), Some(false), "{output}");
    }
    for output in [
        "error: connection failed",
        "FAIL",
        "not ok",
        "user mentioned: 1 failed",
        "still running",
        "tests say: test result: FAILED. 0 passed; 1 failed",
    ] {
        assert_eq!(runner::text_failed(output), None, "{output}");
    }
}

#[test]
fn session_offer_preserves_exact_evidence_supersedes_and_clears_on_matching_pass() {
    let root = tempfile::tempdir().unwrap();
    let scoped = root.path().join("session");
    ensure_dir(&scoped).unwrap();
    let path = scoped.join("logs").join(FILE);
    let mut event = json!({"tool_name":"Bash","tool_input":{"command":"cargo test"},
        "tool_response":{"exit_code":1,"output":"assertion failed λ\r\n"},"cwd":root.path()});
    let read = || strict_json::parse(&fs::read(&path).unwrap()).unwrap();
    capture(&scoped, &event).unwrap();
    let first = read();
    assert_eq!(first["output"], "assertion failed λ\r\n");
    assert_eq!(first["id"].as_str().unwrap().len(), 64);
    assert_eq!(first["excerpt"], false);
    capture(&scoped, &event).unwrap();
    assert_eq!(read(), first);
    let mut huge = "log ł\n".repeat(10_000);
    huge.push_str("AssertionError: expected 38\n");
    huge.push_str(&"after\n".repeat(7000));
    huge.push_str("test result: FAILED. 0 passed; 1 failed\n");
    event["tool_response"] = json!(huge);
    capture(&scoped, &event).unwrap();
    let second = read();
    let excerpt = second["output"].as_str().unwrap();
    assert!(excerpt.len() <= MAX_OUTPUT && excerpt.contains("AssertionError: expected 38"));
    assert!(huge.contains(excerpt));
    assert_eq!(second["excerpt"], true);
    assert_ne!(second["id"], first["id"]);
    for body in [
        json!({"exit_code":null,"session_id":1,"output":"# fail 1"}),
        json!({"exit_code":1,"output":"password=synthetic\nassertion failed"}),
        json!(format!("password=synthetic\n{huge}")),
        json!("cargo error but no terminal test summary"),
    ] {
        event["tool_response"] = body;
        capture(&scoped, &event).unwrap();
        assert_eq!(read(), second);
    }
    event["tool_response"] = json!({"exit_code":0,"output":""});
    event["tool_input"]["workdir"] = json!(root.path().join("another"));
    capture(&scoped, &event).unwrap();
    assert_eq!(read(), second);
    event["tool_input"]
        .as_object_mut()
        .unwrap()
        .remove("workdir");
    capture(&scoped, &event).unwrap();
    assert!(!path.exists());
}
