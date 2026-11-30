//! Strict command fields and complete, UTF-8-consistent stream chunks.
use super::*;

pub(super) fn streams(object: &serde_json::Map<String, Value>) -> Option<(&str, &str)> {
    // Require every field by name and the exact field count to exclude extras.
    if object.len() == 6 {
        object.get("exit_code")?.as_i64()?;
        object.get("duration_ms")?.as_u64()?;
        object.get("writable_layer_bytes")?.as_u64()?;
        if object.get("output_truncated")? != false {
            return None;
        }
        return Some((
            object.get("stdout")?.as_str()?,
            object.get("stderr")?.as_str()?,
        ));
    }
    // Lab-Control's process reader includes total runtime when known. Older
    // observations omit it. The reader caps recorded runtimes at seven days.
    match (object.len(), object.get("process_duration_ms")) {
        (10, None) | (11, Some(Value::Null)) => {}
        (11, Some(ms)) if ms.as_u64().is_some_and(|ms| ms <= 604_800_000) => {}
        _ => return None,
    }
    Uuid::parse_str(object.get("session_id")?.as_str()?).ok()?;
    Uuid::parse_str(object.get("process_id")?.as_str()?).ok()?;
    object.get("duration_ms")?.as_u64()?;
    if object.get("outcome_reason")?.as_str()?.len() > 256 {
        return None;
    }
    // The installed reader uses -1 while running/unknown, clamps completed
    // exits to 0..255, and derives terminal from that single observed state.
    let running = object.get("running")?.as_bool()?;
    let exit = object.get("exit_code")?.as_i64()?;
    let terminal = object.get("terminal")?.as_bool()?;
    let timed_out = object.get("wait_timed_out")?.as_bool()?;
    if !(-1..=255).contains(&exit)
        || running && exit != -1
        || terminal != (!running && exit >= 0)
        || terminal && timed_out
    {
        return None;
    }
    Some((chunk(object.get("stdout")?)?, chunk(object.get("stderr")?)?))
}

fn chunk(value: &Value) -> Option<&str> {
    let object = value.as_object()?;
    if object.len() != 7
        || ["truncated_at_start", "has_more", "reset"]
            .iter()
            .any(|key| object.get(*key).and_then(Value::as_bool) != Some(false))
    {
        return None;
    }
    let read = object.get("bytes_read")?.as_u64()?;
    let next = object.get("next_offset")?.as_u64()?;
    let total = object.get("total_bytes")?.as_u64()?;
    let text = object.get("text")?.as_str()?;
    (read == text.len() as u64 && read <= next && next == total).then_some(text)
}
