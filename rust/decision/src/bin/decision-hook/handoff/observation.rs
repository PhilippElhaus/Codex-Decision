//! Select bounded, privacy-checked observations from supported shell results.
use super::*;

// Keep complete short lines with their original projected line number. Prefer
// diagnostics and the final status, then fill spare space with source matches.
fn excerpt(source: &str) -> Option<(Vec<usize>, String)> {
    let lines = source_lines(source);
    let usable: Vec<_> = lines
        .iter()
        .filter(|line| {
            !line.model_text.trim().is_empty()
                && line.model_text.len() <= 256
                && !line.model_text.chars().any(|c| c.is_control() && c != '\t')
                && !line.model_text.starts_with("Command result metadata:")
        })
        .collect();
    let mut selected: Vec<_> = usable
        .iter()
        .copied()
        .filter(|line| line.protected_reason.as_deref() == Some("diagnostic_or_completion"))
        .take(2)
        .collect();
    for line in usable.last().into_iter().chain(usable.iter()).copied() {
        if selected.len() >= 3 {
            break;
        }
        if !selected
            .iter()
            .any(|existing| existing.number == line.number)
        {
            selected.push(line);
        }
    }
    selected.sort_by_key(|line| line.number);
    (!selected.is_empty()).then(|| {
        let numbers = selected.iter().map(|line| line.number).collect();
        let text = selected
            .iter()
            .map(|line| format!("L{} {}", line.number, line.model_text))
            .collect::<Vec<_>>()
            .join("\n");
        (numbers, text)
    })
}

pub(super) fn observation(event: &Value) -> Option<Observation> {
    if event["hook_event_name"] != "PostToolUse"
        || !event["agent_id"].is_null()
        || !event["agent_type"].is_null()
    {
        return None;
    }
    let scope = scope(event)?;
    let turn = digest(identifier(event["turn_id"].as_str()?)?.as_bytes());
    let call = identifier(event["tool_use_id"].as_str()?)?;
    let tool = event["tool_name"].as_str()?;
    let kind = output_format(event)?;
    let cwd = Path::new(event["cwd"].as_str()?);
    for field in ["cwd", "workdir"] {
        if let Some(value) = event["tool_input"].get(field) {
            let directory = Path::new(value.as_str()?);
            if directory != cwd && directory != Path::new(".") {
                return None;
            }
        }
    }
    if !matches!(kind, "search_listing" | "test_build")
        || !shell_tool(tool)
        || !json_limit::within(&event["tool_input"], 4096).ok()?
        || sensitive_input(event)
    {
        return None;
    }
    let command = command(event);
    if command.is_empty()
        || command.len() > 384
        || sensitive_context(command)
        || command.chars().any(char::is_control)
    {
        return None;
    }
    let body = &event["tool_response"];
    if body.get("session_id").is_some() && body["exit_code"].as_i64().is_none() {
        return None;
    }
    let prepared = PreparedResponse::new(event);
    let source = prepared.source()?;
    if source.len() > MAX_SOURCE
        || physical_lines(source) > MAX_SOURCE_LINES
        || sensitive_source(source)
    {
        return None;
    }
    let exit_code = body["exit_code"].as_i64();
    let exit = exit_code
        .map(|exit| format!("; exit {exit}"))
        .unwrap_or_default();
    let (lines, excerpt) = excerpt(source)?;
    let text = format!("{kind}{exit}\n{command}\n{excerpt}");
    if sensitive_source(&text) || sensitive_context(&text) {
        return None;
    }
    let operation = digest(format!("{tool}\0{}", event["tool_input"]).as_bytes());
    let mut row = Observation {
        id: String::new(),
        scope,
        turn,
        operation,
        call: call.into(),
        original_digest: digest(source.as_bytes()),
        kind: kind.into(),
        exit_code,
        lines,
        text,
    };
    row.id = row.identity();
    Some(row)
}
