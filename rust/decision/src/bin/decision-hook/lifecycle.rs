//! Model observations and completion review stay separate from output filtering.
use super::*;

#[path = "lifecycle/evidence.rs"]
mod evidence;
#[path = "lifecycle/requirements.rs"]
mod requirements;

fn root_event(event: &Value) -> bool {
    event["agent_id"].is_null() && event["agent_type"].is_null()
}

fn turn_key(event: &Value) -> Option<String> {
    let turn = event["turn_id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256)?;
    let agent = event["agent_id"].as_str().unwrap_or("");
    if agent.len() > 256 {
        return None;
    }
    Some(format!(
        "{:x}",
        Sha256::digest(format!("{turn}\0{agent}").as_bytes())
    ))
}

fn emit(scoped: &Path, event: &Value, config: &Config, mut row: Value) {
    row["turn_key"] = json!(turn_key(event));
    row["mode"] = json!(config.mode);
    usage::observation(scoped, row, config.never_delete_logs);
}

pub(super) fn capture_output(
    data_dir: &Path,
    scoped: &Path,
    event: &Value,
) -> Option<&'static str> {
    if event["hook_event_name"] != "PostToolUse" {
        return None;
    }
    if !root_event(event) {
        return Some("subagent");
    }
    Some(match assistance_runtime::completion_mode(data_dir) {
        Ok(mode) if mode == "off" => "off",
        Ok(_) => evidence::capture(scoped, event).unwrap_or("unavailable"),
        Err(_) => "unavailable",
    })
}

pub(super) fn output(
    scoped: &Path,
    event: &Value,
    config: &Config,
    result: &Result<Value, String>,
    capture: Option<&'static str>,
) {
    let Some(capture) = capture else {
        return;
    };
    let prepared = PreparedResponse::new(event);
    emit(
        scoped,
        event,
        config,
        json!({"event":"tool_output","source_bytes":prepared.source().map(str::len),
        "prepared_replacement":result.as_ref().ok().is_some_and(|v|v["continue"]==false),
        "outcome":if result.is_ok(){"completed"}else{"failed"},"delivery":"unverified",
        "completion_capture":capture}),
    );
}

pub(super) fn process(
    data_dir: &Path,
    scoped: &Path,
    event: &Value,
    config: &Config,
) -> Result<Value, String> {
    match event["hook_event_name"].as_str() {
        Some("UserPromptSubmit") => return requirements::capture(data_dir, scoped, event),
        Some("PreToolUse") => return requirements::review_patch(data_dir, scoped, event, config),
        Some("PreModelRequest") => emit(
            scoped,
            event,
            config,
            json!({"event":"model_request_start"}),
        ),
        Some("PostModelRequest") => {
            if !matches!(
                event["status"].as_str(),
                Some("completed" | "failed" | "cancelled")
            ) {
                return Ok(json!({}));
            }
            let mut reported = event["token_usage"].clone();
            if reported.get("cached_input_tokens").is_some() {
                reported["input_tokens_details"] =
                    json!({"cached_tokens":reported["cached_input_tokens"]});
            }
            emit(
                scoped,
                event,
                config,
                json!({"event":"model_request","status":event["status"],
                "usage":codex_decision::assistance::usage(Some(&reported)),"delivery":"unverified"}),
            );
        }
        Some("Stop") => return review(data_dir, scoped, event, config),
        _ => {}
    }
    Ok(json!({}))
}

fn review(data_dir: &Path, scoped: &Path, event: &Value, config: &Config) -> Result<Value, String> {
    if !root_event(event) {
        return Ok(json!({}));
    }
    let mode = assistance_runtime::completion_mode(data_dir)?;
    if mode == "off" || event["stop_hook_active"] != false {
        return Ok(json!({}));
    }
    let Some(turn) = turn_key(event) else {
        return Ok(json!({}));
    };
    let Some(message) = event["last_assistant_message"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 8192)
    else {
        return Ok(json!({}));
    };
    let scope = if assistance_runtime::feature_enabled(data_dir, "requirements_review") {
        requirements::load(scoped, &turn, "requirements_review")
            .ok()
            .flatten()
    } else {
        None
    };
    let no_observations = || {
        if scope.is_some() {
            json!({"systemMessage":"Decision could not verify the current turn’s requested deliverables because no eligible observations were available."})
        } else {
            json!({})
        }
    };
    let snapshot = match evidence::load(scoped, &turn) {
        Ok(Some(snapshot)) => snapshot,
        result => {
            emit(
                scoped,
                event,
                config,
                json!({"event":"completion_review",
                "outcome":if result.is_ok(){"missing_evidence"}else{"evidence_unavailable"},
                "evidence_coverage":"unknown", "continued":false}),
            );
            return Ok(no_observations());
        }
    };
    if snapshot["continued"] == true {
        return Ok(json!({}));
    }
    let coverage = if snapshot["incomplete"] == false {
        "observed_window"
    } else {
        "incomplete"
    };
    if snapshot["evidence"].as_array().is_none_or(Vec::is_empty) {
        emit(
            scoped,
            event,
            config,
            json!({"event":"completion_review","outcome":"missing_evidence",
            "evidence_coverage":coverage, "continued":false}),
        );
        return Ok(no_observations());
    }
    let claims: Vec<_> = codex_decision::assistance::statement_ranges(message, 16)
        .into_iter()
        .map(|(start, end)| &message[start..end])
        .collect();
    let mut input = json!({"workflow":"review_report","session_id":event["session_id"],
        "claims":claims,"evidence":snapshot["evidence"]});
    if let Some(scope) = &scope {
        input["requirement_scope"] = scope["prompts"].clone();
    }
    let reviewed = match assistance_runtime::judge_with_config(data_dir, &input, config) {
        Ok(result) => result,
        Err(_) => {
            emit(
                scoped,
                event,
                config,
                json!({"event":"completion_review","outcome":"unavailable",
                    "evidence_coverage":coverage, "continued":false}),
            );
            return Ok(json!({}));
        }
    };
    if scope
        .as_ref()
        .is_some_and(|s| !requirements::current(scoped, s))
    {
        return Ok(json!({}));
    }
    if assistance_runtime::completion_mode(data_dir).as_deref() != Ok(mode.as_str())
        || scope.is_some() && !assistance_runtime::feature_enabled(data_dir, "requirements_review")
        || evidence::load(scoped, &turn)?.as_ref() != Some(&snapshot)
    {
        return Ok(json!({}));
    }
    // A tool result can arrive during the request. A stale snapshot cannot
    // continue a turn. The private marker also bounds repeated Stop callbacks.
    let disposition = if mode != "enforce" || reviewed["continuation_recommended"] != true {
        "not_requested"
    } else if snapshot["incomplete"] != false {
        "incomplete_evidence"
    } else {
        match evidence::mark_continued_with_scope(scoped, &turn, &snapshot, scope.as_ref()) {
            Ok(true) => "requested",
            Ok(false) => "evidence_changed",
            Err(_) => "state_unavailable",
        }
    };
    let continuation = disposition == "requested";
    let issues: Vec<_> = reviewed["claims"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, row)| row["verdict"] != "supported")
        .map(|(i, row)| {
            let source = row["observation"]
                .as_u64()
                .map(|n| format!(" (observation {n})"))
                .unwrap_or_default();
            format!(
                "#{} “{}” {}{source}",
                i + 1,
                requirements::excerpt(&row["claim"]),
                row["verdict"].as_str().unwrap_or("unverified")
            )
        })
        .collect();
    let missing = requirements::requirement_labels(&reviewed, "unverified");
    let needs_review = !issues.is_empty() || !missing.is_empty();
    emit(
        scoped,
        event,
        config,
        json!({"event":"completion_review","outcome":"reviewed",
        "evidence_coverage":coverage,"continuation_status":disposition,
        "needs_review":needs_review,"claim_count":claims.len(),
        "requirement_count":reviewed["requirements"].as_array().map(Vec::len),
        "continued":continuation,"usage":reviewed["usage"]}),
    );
    let mut notes = Vec::new();
    if !issues.is_empty() {
        notes.push(format!(
            "Completion claims requiring review — {}.",
            issues.join(", ")
        ));
    }
    if !missing.is_empty() {
        notes.push(format!(
            "Requested work with insufficient evidence — {missing}."
        ));
    }
    let mut output = if notes.is_empty() {
        json!({})
    } else {
        json!({"systemMessage":notes.join(" ")})
    };
    if continuation {
        let contradictions: Vec<String> = reviewed["claims"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|(_, r)| r["verdict"] == "contradicted")
            .map(|(i, r)| format!("claim {} versus observation {}", i + 1, r["observation"]))
            .collect();
        output["decision"] = json!("block");
        output["reason"] = json!(format!("Decision found a contradiction: {}. Recheck those observations and correct the report.",contradictions.join(", ")));
    }
    Ok(output)
}

#[cfg(test)]
#[path = "lifecycle/tests.rs"]
mod tests;
