//! Private, bounded current-turn scope shared by the opt-in advisory hooks.
use super::*;
const LIMIT: usize = 32_768;

fn state_path(logs: &Path) -> PathBuf {
    logs.join("requirements.json")
}

fn generation_path(logs: &Path) -> PathBuf {
    logs.join(".requirements-generation")
}

fn read_locked(logs: &Path) -> Result<Option<Value>, String> {
    let Some(bytes) = private_backup(&state_path(logs), LIMIT)? else {
        return Ok(None);
    };
    let state = strict_json::parse(&bytes).map_err(|_| "invalid requirement snapshot")?;
    let generation = private_backup(&generation_path(logs), 32)?;
    if state["version"] != 1
        || state["generation"]
            .as_str()
            .is_none_or(|s| s.len() != 32 || Some(s.as_bytes()) != generation.as_deref())
    {
        return Ok(None);
    }
    Ok(Some(state))
}

pub(super) fn capture(data: &Path, scoped: &Path, event: &Value) -> Result<Value, String> {
    if !root_event(event) {
        return Ok(json!({}));
    }
    let settings = assistance_runtime::hook_settings(data).unwrap_or(Value::Null);
    let patch = settings["patch_review"] == true;
    let completion = settings["requirements_review"] == true
        && matches!(
            settings["completion_verification"].as_str(),
            Some("observe" | "enforce")
        );
    let logs = scoped.join("logs");
    // Invalidate a previous prompt on steering even when both features were
    // switched off. Disabled sessions with no stored requirements stay idle.
    if !patch && !completion && !state_path(&logs).exists() {
        return Ok(json!({}));
    }
    ensure_dir(&logs)?;
    let _lock = lock_completion(&logs)?;
    let previous = read_locked(&logs);
    let generation = Uuid::new_v4().simple().to_string();
    if let Err(error) = write_private(&generation_path(&logs), generation.as_bytes(), true) {
        let _ = write_private(&state_path(&logs), b"{}", true);
        return Err(error);
    }
    let turn = turn_key(event);
    let prior = previous?.filter(|s| turn.as_deref().is_some_and(|key| s["turn"] == key));
    let prompt = event["prompt"].as_str().filter(|s| {
        s.len() <= 4096
            && !s.trim().is_empty()
            && !s.contains('\0')
            && !sensitive_context(s)
            && !sensitive_source(s)
    });
    let mut prompts = prior
        .as_ref()
        .and_then(|s| s["prompts"].as_array())
        .cloned()
        .unwrap_or_default();
    if let Some(prompt) = prompt {
        if prompts.last().and_then(Value::as_str) != Some(prompt) {
            prompts.push(json!(prompt));
        }
    }
    let blocked = turn.is_none()
        || (!patch && !completion)
        || prompt.is_none()
        || prior.as_ref().is_some_and(|s| s["blocked"] == true)
        || prompts.len() > 4
        || prompts
            .iter()
            .filter_map(Value::as_str)
            .map(str::len)
            .sum::<usize>()
            > 4096;
    if blocked {
        prompts.clear();
    }
    let state = json!({"version":1,"generation":generation,"turn":turn,"blocked":blocked,"prompts":prompts,
        "patch_review":patch && prior.as_ref().is_none_or(|s| s["patch_review"] == true),
        "requirements_review":completion && prior.as_ref().is_none_or(|s| s["requirements_review"] == true)});
    write_private(
        &state_path(&logs),
        &serde_json::to_vec(&state).unwrap(),
        true,
    )?;
    Ok(json!({}))
}

pub(super) fn load(scoped: &Path, turn: &str, purpose: &str) -> Result<Option<Value>, String> {
    let logs = scoped.join("logs");
    check_dir_if_exists(&logs)?;
    if !logs.is_dir() {
        return Ok(None);
    }
    let _lock = lock_completion(&logs)?;
    Ok(read_locked(&logs)?
        .filter(|s| s["turn"] == turn && s["blocked"] == false && s[purpose] == true))
}

pub(super) fn matches_locked(logs: &Path, scope: &Value) -> Result<bool, String> {
    Ok(read_locked(logs)?.as_ref() == Some(scope))
}

pub(super) fn current(scoped: &Path, scope: &Value) -> bool {
    let logs = scoped.join("logs");
    lock_completion(&logs)
        .and_then(|_lock| matches_locked(&logs, scope))
        .unwrap_or(false)
}

pub(super) fn review_patch(
    data: &Path,
    scoped: &Path,
    event: &Value,
    config: &Config,
) -> Result<Value, String> {
    if !root_event(event)
        || !assistance_runtime::feature_enabled(data, "patch_review")
        || !matches!(
            event["tool_name"].as_str(),
            Some("apply_patch" | "functions.apply_patch")
        )
    {
        return Ok(json!({}));
    }
    let Some(turn) = turn_key(event) else {
        return Ok(json!({}));
    };
    let Some(patch) = event
        .pointer("/tool_input/command")
        .and_then(Value::as_str)
        .filter(|s| {
            s.len() <= 16_384
                && s.trim().lines().next().map(str::trim) == Some("*** Begin Patch")
                && s.trim().lines().last().map(str::trim) == Some("*** End Patch")
                && s.lines().any(|line| {
                    ["*** Update File: ", "*** Add File: ", "*** Delete File: "]
                        .iter()
                        .any(|prefix| line.starts_with(prefix))
                })
                && !sensitive_context(s)
                && !sensitive_source(s)
        })
    else {
        return Ok(json!({}));
    };
    let Some(scope) = load(scoped, &turn, "patch_review")? else {
        return Ok(json!({}));
    };
    let input = json!({"workflow":"review_patch","session_id":event["session_id"],
        "requirement_scope":scope["prompts"],"patch":patch});
    let reviewed = assistance_runtime::judge_with_config(data, &input, config)?;
    if !current(scoped, &scope) || !assistance_runtime::feature_enabled(data, "patch_review") {
        return Ok(json!({}));
    }
    let conflicts = requirement_refs(&reviewed, "conflict");
    if conflicts.is_empty() {
        return Ok(json!({}));
    }
    let note = format!("Decision observed a possible conflict between the proposed patch and {conflicts}. Recheck the requested scope.");
    let detail = requirement_labels(&reviewed, "conflict");
    Ok(
        json!({"systemMessage":format!("Proposed patch may conflict with {detail}."),
        "hookSpecificOutput":{"hookEventName":"PreToolUse","additionalContext":note}}),
    )
}

/// References are numeric and locally assigned. Provider and tool text never
/// become newly injected developer instructions.
pub(super) fn requirement_refs(result: &Value, status: &str) -> String {
    result["requirements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["status"] == status)
        .map(|r| {
            format!(
                "hunk {} (patch lines {}–{}) against prompt {} bytes {}–{}",
                r["hunk"],
                r["start_line"],
                r["end_line"],
                r["prompt"],
                r["start_byte"],
                r["end_byte"]
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn excerpt(text: &Value) -> String {
    let value = text.as_str().unwrap_or("").trim();
    let mut chars = value.chars().flat_map(char::escape_debug);
    let mut label: String = chars.by_ref().take(100).collect();
    if chars.next().is_some() {
        label.push('…');
    }
    label
}

pub(super) fn requirement_labels(result: &Value, status: &str) -> String {
    result["requirements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["status"] == status)
        .map(|r| {
            let requirement = format!(
                "R{} “{}” (prompt {} bytes {}–{})",
                r["id"],
                excerpt(&r["text"]),
                r["prompt"],
                r["start_byte"],
                r["end_byte"]
            );
            if let Some(h) = r["hunk"].as_u64() {
                format!(
                    "hunk {h} in {} (patch lines {}–{}) against {requirement}",
                    excerpt(&r["file"]),
                    r["start_line"],
                    r["end_line"]
                )
            } else {
                requirement
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}
