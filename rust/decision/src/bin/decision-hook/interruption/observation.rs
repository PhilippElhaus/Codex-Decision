use super::*;

// Keep only well-defined tool forms. Never persist arguments, output, resource
// names, paths, prompts, or destination URLs.
pub(super) fn operation(event: &Value) -> Option<Operation> {
    let tool = event["tool_name"].as_str()?;
    if matches!(tool, "apply_patch" | "functions.apply_patch") {
        return Some(Operation::FileEdit);
    }
    if !shell_tool(tool) {
        return None;
    }
    let commands = output_commands(command(event), 0)?;
    let [words] = commands.as_slice() else {
        return None;
    };
    let executable = basename(&words[0]);
    match (executable, subcommand(words, executable)) {
        ("git", "push") => Some(Operation::RemotePush),
        (
            "git",
            "commit" | "merge" | "rebase" | "cherry-pick" | "revert" | "reset" | "checkout"
            | "switch" | "restore" | "add",
        ) => Some(Operation::LocalGit),
        ("gh", "release")
            if words.get(2).is_some_and(|word| {
                matches!(word.as_str(), "create" | "edit" | "upload" | "delete")
            }) =>
        {
            Some(Operation::Release)
        }
        ("systemctl", "start" | "stop" | "restart" | "reload") => Some(Operation::Service),
        _ => None,
    }
}

fn confirmed(operation: Operation, result: &Value) -> bool {
    if operation == Operation::FileEdit {
        return result.as_str().is_some_and(successful_patch);
    }
    // A yielded process, nonzero exit, or unrecognized envelope leaves
    // potential partial effects. A string printed by a process is not status.
    let decoded = if result.get("structuredContent").is_some() {
        decode_envelope(result)
    } else {
        None
    };
    let result = decoded.as_ref().unwrap_or(result);
    known_command_result(result)
        && result["exit_code"].as_i64() == Some(0)
        && result["session_id"].is_null()
}

// A direct patch includes Codex's execution header. A patch intercepted
// through exec can return just its summary. Shell stdout has no such contract.
fn successful_patch(text: &str) -> bool {
    const SUMMARY: &str = "Success. Updated the following files:";
    let mut lines = text.lines();
    let header = lines.next();
    if header != Some(SUMMARY) {
        if header != Some("Exit code: 0") {
            return false;
        }
        let duration = lines
            .next()
            .and_then(|line| line.strip_prefix("Wall time: "))
            .and_then(|value| value.strip_suffix(" seconds"))
            .and_then(|value| value.parse::<f64>().ok());
        if !duration.is_some_and(|value| value.is_finite() && value >= 0.0) {
            return false;
        }
        let mut output = lines.next();
        if output
            .and_then(|line| line.strip_prefix("Total output lines: "))
            .is_some_and(|count| count.parse::<u64>().is_ok())
        {
            output = lines.next();
        }
        if output != Some("Output:") || lines.next() != Some(SUMMARY) {
            return false;
        }
    }
    lines.next().is_some_and(|line| {
        ["A ", "M ", "D "].iter().any(|prefix| {
            line.strip_prefix(prefix)
                .is_some_and(|path| !path.is_empty())
        })
    })
}

pub(super) fn record(
    state: &mut Ledger,
    key: String,
    name: &str,
    operation: Option<Operation>,
    event: &Value,
) -> bool {
    if state.await_prompt {
        return false;
    }
    // Late callbacks can update the previous interrupted turn. They may never
    // replace a newer active turn. A new prompt establishes the transition.
    let turn = if state.previous.as_ref().is_some_and(|turn| turn.key == key) {
        state.previous.as_mut().unwrap()
    } else {
        let turn = state.active.get_or_insert_with(|| Turn::new(key.clone()));
        if turn.key != key {
            return false;
        }
        turn
    };
    if name == "Interrupt" {
        let changed = !turn.interrupted;
        turn.interrupted = true;
        return changed;
    }
    let Some(operation) = operation else {
        return false;
    };
    let completed = name == "PostToolUse" && confirmed(operation, &event["tool_response"]);
    if let Some(key) = fingerprint(event, "tool_use_id") {
        if let Some(call) = turn.calls.iter_mut().find(|call| call.key == key) {
            if call.operation == operation {
                let changed = completed && !call.completed;
                call.completed |= completed;
                return changed;
            }
        } else if turn.calls.len() < CALL_LIMIT {
            // A terminal result can acquire the lock before its originating
            // start callback. A completed entry prevents a delayed reopening.
            turn.calls.push(Call {
                key,
                operation,
                completed,
            });
            return true;
        }
    }
    let changed = !turn.incomplete;
    turn.incomplete = true;
    changed
}
