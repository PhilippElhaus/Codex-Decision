//! Keep one local failure for an explicit triage request from the thread's panel.
use super::*;
use std::borrow::Cow;

#[path = "failed_test/runner.rs"]
mod runner;

const FILE: &str = "failed-test.json";
const MAX_SOURCE: usize = 2_000_000;
const MAX_OUTPUT: usize = 24_000;
const MAX_RECORD: usize = 150_000;

fn result(body: &Value) -> Option<(bool, &str)> {
    if let Some(output) = body.as_str() {
        return (output.len() <= MAX_SOURCE)
            .then(|| runner::text_failed(output).map(|failed| (failed, output)))?;
    }
    if !known_command_result(body) || !body["session_id"].is_null() {
        return None;
    }
    let output = body["output"].as_str()?;
    Some((body["exit_code"].as_i64()? != 0, output))
}

fn excerpt(output: &str) -> Result<&str, String> {
    if output.len() <= MAX_OUTPUT && json_limit::within(output, MAX_OUTPUT + 2)? {
        return Ok(output);
    }
    // Keep exact, contiguous text. Give assertions priority over progress or
    // the final runner summary and preserve some context before the failure.
    let output = output.trim_end();
    let position = [
        "AssertionError",
        "assertion failed",
        "assertion `",
        "panicked at",
        "Traceback (most recent call last)",
        "--- FAIL:",
        "not ok ",
        "FAIL ",
    ]
    .iter()
    .find_map(|marker| output.find(marker));
    let mut limit = output.len().min(MAX_OUTPUT);
    loop {
        let last_start = output.len() - limit;
        let start = position
            .map(|pos| pos.saturating_sub(1024))
            .unwrap_or(last_start)
            .min(last_start);
        let start = output.ceil_char_boundary(start);
        let end = output.floor_char_boundary((start + limit).min(output.len()));
        let text = &output[start..end];
        // JSON escaping counts toward the provider's wire budget.
        if json_limit::within(text, MAX_OUTPUT + 2)? {
            return Ok(text);
        }
        limit /= 2;
    }
}

// Scope the command to its actual working directory. Keeping this digest in
// the first half of the ID lets a successful rerun clear only its own failure.
fn command_key(event: &Value, name: &str) -> Option<String> {
    let cwd = Path::new(event["cwd"].as_str()?);
    if !cwd.is_absolute() {
        return None;
    }
    let input = &event["tool_input"];
    let workdir = input.get("workdir").or_else(|| input.get("cwd"));
    let directory = match workdir {
        None | Some(Value::Null) => Cow::Borrowed(cwd),
        Some(value) => Cow::Owned(cwd.join(value.as_str()?)),
    };
    let mut hash = Sha256::new();
    hash.update(directory.to_str()?.as_bytes());
    hash.update([0]);
    hash.update(name.as_bytes());
    Some(format!("{:x}", hash.finalize())[..32].to_owned())
}

pub(super) fn capture(scoped: &Path, event: &Value) -> Result<(), String> {
    if !shell_tool(event["tool_name"].as_str().unwrap_or(""))
        || !event["agent_id"].is_null()
        || !event["agent_type"].is_null()
        || event["tool_target_is_remote"] == true
    {
        return Ok(());
    }
    let name = command(event).trim();
    if name.is_empty()
        || name.len() > 512
        || name.chars().any(char::is_control)
        || !runner::is_test_command(name)
        || !json_limit::within(&event["tool_input"], 4096)?
        || sensitive_input(event)
    {
        return Ok(());
    }
    let Some(key) = command_key(event, name) else {
        return Ok(());
    };
    let body = &event["tool_response"];
    let decoded = body.get("content").and_then(|_| decode_envelope(body));
    let Some((failed, output)) = result(decoded.as_ref().unwrap_or(body)) else {
        return Ok(());
    };
    let logs = scoped.join("logs");
    let path = logs.join(FILE);
    let new_record = if failed {
        if output.len() > MAX_SOURCE
            || output.trim().is_empty()
            || output.contains('\0')
            || sensitive_source(output)
            || sensitive_context(output)
        {
            return Ok(());
        }
        let digest = format!("{:x}", Sha256::digest(output.as_bytes()));
        let id = format!("{key}{}", &digest[..32]);
        let text = excerpt(output)?;
        Some(
            json!({"version":1,"id":id,"name":name,"output":text,"excerpt":text.len()!=output.len()}),
        )
    } else {
        if !path
            .try_exists()
            .map_err(|_| "failed test state unavailable")?
        {
            return Ok(());
        }
        None
    };
    ensure_dir(&logs)?;
    let _lock = lock_logs(&logs)?;
    let old = private_record::read(&path, MAX_RECORD)?
        .map(|bytes| strict_json::parse(&bytes).map_err(|_| "invalid failed test record"))
        .transpose()?;
    if let Some(record) = new_record {
        if old.as_ref() != Some(&record) {
            let bytes = serde_json::to_vec(&record).map_err(|_| "failed test encoding")?;
            write_private(&path, &bytes, true)?;
        }
    } else if old
        .as_ref()
        .and_then(|row| row["id"].as_str())
        .is_some_and(|id| id.starts_with(&key))
    {
        fs::remove_file(path).map_err(|_| "failed test cleanup")?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "failed_test/tests.rs"]
mod tests;
