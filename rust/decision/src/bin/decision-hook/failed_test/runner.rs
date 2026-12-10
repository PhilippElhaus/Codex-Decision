use super::*;

// Accept one test command. A pipeline or shell list can report the status of
// a different command, even when it contains a test invocation.
pub(super) fn is_test_command(command: &str) -> bool {
    let Some(groups) = output_groups(command) else {
        return false;
    };
    if groups.len() != 1 || groups[0].len() != 1 {
        return false;
    }
    let Some(words) = command_words(command) else {
        return false;
    };
    let binary = basename(&words[0]);
    let binary = binary
        .strip_suffix(".exe")
        .or_else(|| binary.strip_suffix(".cmd"))
        .unwrap_or(binary);
    let action = subcommand(&words, binary);
    match binary {
        "cargo" | "go" | "dotnet" | "gradle" | "gradlew" | "mvn" | "mvnw" | "make" => {
            action == "test"
        }
        "npm" | "pnpm" | "yarn" => {
            let script = package_action(&words, binary);
            matches!(script, "test" | "tst" | "t") || script.starts_with("test:")
        }
        "npx" => matches!(action, "jest" | "vitest"),
        "jest" | "vitest" | "pytest" | "py.test" => true,
        "node" => action == "--test",
        "python" | "python3" | "py" => {
            let mut args = words[1..]
                .iter()
                .map(String::as_str)
                .skip_while(|word| matches!(*word, "-B" | "-u" | "-I" | "-3"));
            args.next() == Some("-m") && matches!(args.next(), Some("pytest" | "unittest"))
        }
        _ => false,
    }
}

fn reported_count(line: &str, labels: &[&str]) -> Option<u64> {
    let mut previous = "";
    for word in line.split_ascii_whitespace() {
        if labels.contains(&word.trim_end_matches([',', ';', ':'])) {
            if let Ok(count) = previous.parse() {
                return Some(count);
            }
        }
        previous = word;
    }
    None
}

// Unified exec's Bash PostToolUse supplies the original command and final
// output text, including when write_stdin delivered completion. That text
// has no trusted exit status; only recognize test-runner summary formats.
pub(super) fn text_failed(output: &str) -> Option<bool> {
    let mut passed = false;
    let mut unittest_ok = false;
    for line in output.lines().rev() {
        let stripped;
        let line = if line.contains('\x1b') {
            stripped = codex_decision::strip_ansi(line);
            stripped.trim()
        } else {
            line.trim()
        };
        if line == "OK" || line.starts_with("OK (skipped=") {
            unittest_ok = true;
        }
        if unittest_ok
            && line.starts_with("Ran ")
            && line.contains(" in ")
            && (line.contains(" tests in ") || line.contains(" test in "))
        {
            passed = true;
        }
        let outcome =
            if line.starts_with("test result: FAILED.") || line.starts_with("test result: ok.") {
                reported_count(line, &["failed"]).map(|n| n > 0)
            } else if let Some(count) = line
                .strip_prefix("ℹ fail ")
                .or_else(|| line.strip_prefix("# fail "))
            {
                count.parse::<u64>().ok().map(|n| n > 0)
            } else if line.starts_with("Test Suites:") || line.starts_with("Test Files ") {
                reported_count(line, &["failed"])
                    .map(|n| n > 0)
                    .or_else(|| reported_count(line, &["passed"]).map(|_| false))
            } else if line.starts_with("FAILED (")
                && line.ends_with(')')
                && (line.contains("failures=")
                    || line.contains("errors=")
                    || line.contains("unexpected successes="))
                || line.starts_with("FAIL\t")
                || line.starts_with("Failed!") && line.contains("- Failed:")
            {
                Some(true)
            } else if line.starts_with("ok\t")
                || line.starts_with("Passed!") && line.contains("- Failed:")
            {
                Some(false)
            } else if line.starts_with(|c: char| c.is_ascii_digit())
                && line.contains(" tests completed, ")
            {
                reported_count(line, &["failed"]).map(|n| n > 0)
            } else if let Some(summary) = line
                .strip_prefix("[ERROR] Tests run: ")
                .or_else(|| line.strip_prefix("[INFO] Tests run: "))
            {
                let count = |label: &str| {
                    summary
                        .split(", ")
                        .find_map(|field| field.strip_prefix(label))?
                        .split_whitespace()
                        .next()?
                        .parse::<u64>()
                        .ok()
                };
                count("Failures: ")
                    .zip(count("Errors: "))
                    .map(|(failures, errors)| failures > 0 || errors > 0)
            } else {
                // pytest (-q and normal) ends with a numeric summary and duration.
                let summary = line.trim_matches('=').trim();
                if summary.starts_with(|c: char| c.is_ascii_digit())
                    && summary.contains(" in ")
                    && summary.ends_with('s')
                {
                    reported_count(summary, &["failed", "error", "errors"])
                        .map(|n| n > 0)
                        .or_else(|| reported_count(summary, &["passed"]).map(|_| false))
                } else {
                    None
                }
            };
        if outcome == Some(true) {
            return Some(true);
        }
        passed |= outcome == Some(false);
    }
    passed.then_some(false)
}
