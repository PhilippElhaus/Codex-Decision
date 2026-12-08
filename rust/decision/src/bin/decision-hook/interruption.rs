//! Track observed operations locally. A resume can request one advisory check.
use super::*;
use codex_decision::assistance::recovery::Operation;
use serde::{Deserialize, Serialize};

#[path = "interruption/observation.rs"]
mod observation;
#[cfg(test)]
#[path = "interruption/tests.rs"]
mod tests;

const CALL_LIMIT: usize = 32;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    active: Option<Turn>,
    previous: Option<Turn>,
    #[serde(default)]
    await_prompt: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Turn {
    key: String,
    interrupted: bool,
    incomplete: bool,
    calls: Vec<Call>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Call {
    key: String,
    operation: Operation,
    completed: bool,
}

impl Turn {
    fn new(key: String) -> Self {
        Self {
            key,
            interrupted: false,
            incomplete: false,
            calls: Vec::new(),
        }
    }

    fn pending(&self) -> Vec<Operation> {
        let mut operations: Vec<_> = self
            .calls
            .iter()
            .filter(|call| !call.completed)
            .map(|call| call.operation)
            .collect();
        operations.sort_unstable();
        operations.dedup();
        operations
    }
}

fn fingerprint(event: &Value, field: &str) -> Option<String> {
    let value = event[field]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 256)?;
    Some(format!("{:x}", Sha256::digest(value.as_bytes())))
}

fn ledger(directory: &Path) -> Result<Ledger, String> {
    let Some(bytes) = private_backup(&directory.join("operations-v1.json"), 16_384)? else {
        return Ok(Ledger::default());
    };
    let state: Ledger =
        serde_json::from_value(strict_json::parse(&bytes).map_err(|_| "invalid recovery ledger")?)
            .map_err(|_| "invalid recovery ledger")?;
    if [&state.active, &state.previous]
        .into_iter()
        .flatten()
        .any(|turn| {
            turn.key.len() != 64
                || turn.calls.len() > CALL_LIMIT
                || turn.calls.iter().any(|call| call.key.len() != 64)
        })
    {
        return Err("invalid recovery ledger".into());
    }
    Ok(state)
}

fn persist(directory: &Path, state: &Ledger) -> Result<(), String> {
    let bytes = serde_json::to_vec(state).map_err(|_| "recovery state encoding")?;
    write_private(&directory.join("operations-v1.json"), &bytes, true)
}

pub(super) fn forget(scoped: &Path) -> Result<(), String> {
    let directory = scoped.join("interrupt-recovery");
    check_dir_if_exists(&directory)?;
    if !directory.is_dir() {
        return Ok(());
    }
    let _lock = lock_interruption(&directory)?;
    let reset = Ledger {
        await_prompt: true,
        ..Ledger::default()
    };
    if ledger(&directory)? != reset {
        persist(&directory, &reset)?;
    }
    Ok(())
}

fn explicit_resume(event: &Value) -> bool {
    let Some(text) = event["prompt"].as_str().filter(|text| text.len() <= 128) else {
        return false;
    };
    let text = text
        .trim()
        .trim_end_matches(['.', '!', '?'])
        .trim_end()
        .to_ascii_lowercase();
    matches!(
        text.strip_prefix("please ").unwrap_or(&text),
        "resume"
            | "continue"
            | "continue the task"
            | "resume the task"
            | "resume the interrupted turn"
            | "resume where you left off"
            | "pick up where you left off"
    )
}

pub(super) fn process(
    data: &Path,
    scoped: &Path,
    event: &Value,
    config: &Config,
) -> Result<Value, String> {
    let feedback = handle(scoped, event, |operations| {
        if !assistance_runtime::feature_enabled(data, "interrupt_recovery") {
            return Err("interruption recovery disabled".into());
        }
        let input = json!({"workflow":"resume_verification","session_id":event["session_id"],"operations":operations});
        let result = assistance_runtime::judge_with_config(data, &input, config)?;
        result["verification"]
            .as_str()
            .map(str::to_owned)
            .ok_or("invalid recovery choice".into())
    })?;
    if feedback.get("hookSpecificOutput").is_some()
        && !assistance_runtime::feature_enabled(data, "interrupt_recovery")
    {
        return Ok(json!({}));
    }
    Ok(feedback)
}

fn handle(
    scoped: &Path,
    event: &Value,
    choose: impl FnOnce(&[Operation]) -> Result<String, String>,
) -> Result<Value, String> {
    let Some(key) = fingerprint(event, "turn_id") else {
        return Ok(json!({}));
    };
    if !event["agent_id"].is_null() || !event["agent_type"].is_null() {
        return Ok(json!({}));
    }
    let name = event["hook_event_name"].as_str().unwrap_or("");
    let operation = match name {
        "PreToolUse" | "PostToolUse" => {
            let Some(value) = observation::operation(event) else {
                return Ok(json!({}));
            };
            Some(value)
        }
        "Interrupt" | "UserPromptSubmit" => None,
        _ => return Ok(json!({})),
    };
    let directory = scoped.join("interrupt-recovery");
    ensure_dir(&directory)?;
    let previous = {
        let _lock = lock_interruption(&directory)?;
        let mut state = ledger(&directory)?;
        if name != "UserPromptSubmit" {
            if observation::record(&mut state, key, name, operation, event) {
                persist(&directory, &state)?;
            }
            return Ok(json!({}));
        }
        if state.active.as_ref().is_some_and(|turn| turn.key == key) {
            // Prompt steering within the same turn can supersede an explicit
            // resume while a Choice request is still in flight.
            if !explicit_resume(event) && state.previous.take().is_some() {
                persist(&directory, &state)?;
            }
            return Ok(json!({}));
        }
        if state.previous.as_ref().is_some_and(|turn| turn.key == key) {
            return Ok(json!({}));
        }
        let previous = state
            .active
            .take()
            .filter(|turn| turn.interrupted && explicit_resume(event));
        state.previous = previous.clone();
        state.active = Some(Turn::new(key.clone()));
        state.await_prompt = false;
        persist(&directory, &state)?;
        previous
    };

    let Some(previous) = previous else {
        return Ok(json!({}));
    };
    let pending = previous.pending();
    if pending.is_empty() && !previous.incomplete {
        return Ok(json!({}));
    }
    // No filesystem lock is held during the provider request. Late terminal
    // results can arrive before, during, or after the interruption.
    let choice = if pending.is_empty() || previous.incomplete {
        None
    } else {
        choose(&pending).ok()
    };
    let _lock = lock_interruption(&directory)?;
    let current = ledger(&directory)?;
    if current.active.as_ref().is_none_or(|turn| turn.key != key) {
        return Ok(json!({}));
    }
    let Some(latest) = current.previous.filter(|turn| turn.key == previous.key) else {
        return Ok(json!({}));
    };
    let remaining = latest.pending();
    if remaining.is_empty() && !latest.incomplete {
        return Ok(json!({}));
    }
    let specific = (latest == previous && !latest.incomplete)
        .then(|| {
            remaining
                .iter()
                .map(|operation| operation.verification())
                .find(|(id, _)| Some(*id) == choice.as_deref())
        })
        .flatten();
    let check = specific.map_or("Review the recorded tool activity and verify the affected state before repeating an operation.", |(_, text)| text);
    Ok(
        json!({"hookSpecificOutput":{"hookEventName":"UserPromptSubmit","additionalContext":
        format!("Decision recorded an interrupted turn with unconfirmed operations or incomplete observations. {check}")}}),
    )
}
