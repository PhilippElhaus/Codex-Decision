//! Dispatch advisory callbacks separately from filtering and its counters.
use super::*;

pub(super) fn dispatch(
    data: &Path,
    scoped: &Path,
    event: &Value,
    config: &Config,
) -> Result<Value, String> {
    let name = event["hook_event_name"].as_str().unwrap_or("");
    if matches!(name, "PreModelRequest" | "PostModelRequest" | "Stop") {
        return lifecycle::process(data, scoped, event, config);
    }
    let settings = assistance_runtime::hook_settings(data).unwrap_or(Value::Null);
    let recover = settings["interrupt_recovery"] == true;
    match name {
        "SessionStart" if event["source"] == "compact" && settings["compact_handoff"] == true => {
            handoff::brief(data, scoped, event, config)
        }
        "SubagentStart" if settings["worker_briefing"] == true => {
            handoff::brief(data, scoped, event, config)
        }
        "Interrupt" if recover => interruption::process(data, scoped, event, config),
        "UserPromptSubmit" => {
            // Prompt capture is local and returns no feedback. A resume prompt can
            // also ask Decision for a read-only check on an interrupted operation.
            let capture = lifecycle::process(data, scoped, event, config);
            if recover {
                return interruption::process(data, scoped, event, config);
            }
            if event["agent_id"].is_null() && event["agent_type"].is_null() {
                let _ = interruption::forget(scoped);
            }
            capture
        }
        "PreToolUse" => {
            if recover {
                let _ = interruption::process(data, scoped, event, config);
            }
            lifecycle::process(data, scoped, event, config)
        }
        "SessionStart" | "SubagentStart" | "Interrupt" => Ok(json!({})),
        _ => {
            ensure_dir(&data.join("sessions"))?;
            if name == "PostToolUse" {
                let _ = failed_test::capture(scoped, event);
            }
            if recover && name == "PostToolUse" {
                let _ = interruption::process(data, scoped, event, config);
            }
            let result = process_event(data, scoped, event, config);
            if name == "PostToolUse"
                && (settings["worker_briefing"] == true || settings["compact_handoff"] == true)
            {
                let _ = handoff::capture(scoped, event);
            }
            result
        }
    }
}
