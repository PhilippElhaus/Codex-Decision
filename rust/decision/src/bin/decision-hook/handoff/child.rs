//! Resolve a child's own turn to its spawning root turn using host metadata.
use super::*;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::Component;

const HEADER_LIMIT: u64 = 4 * 1024 * 1024;
const TAIL_LIMIT: u64 = 2 * 1024 * 1024;

pub(super) fn sessions() -> Option<PathBuf> {
    let home = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".codex")))?;
    home.is_absolute().then(|| home.join("sessions"))
}

fn transcript(sessions: &Path, path: &Path, agent: &str) -> Option<File> {
    let name = path.file_name()?.to_str()?;
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
        || !name.starts_with("rollout-")
        || !name.ends_with(&format!("-{agent}.jsonl"))
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return None;
    }
    let parent = path.parent()?;
    check_ancestors(sessions).ok()?;
    // Compare against the configured root (and its verbatim Windows spelling)
    // before performing even a filesystem stat on the supplied path.
    if !parent.starts_with(sessions) && !parent.starts_with(fs::canonicalize(sessions).ok()?) {
        return None;
    }
    check_ancestors(parent).ok()?;
    let file = codex_decision::open_read_nofollow(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || codex_decision::is_link(&metadata) {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid reads the effective user ID without arguments.
        if metadata.uid() != unsafe { libc::geteuid() }
            || metadata.nlink() != 1
            || metadata.mode() & 0o022 != 0
        {
            return None;
        }
    }
    #[cfg(windows)]
    codex_decision::windows::host_metadata(&file).ok()?;
    Some(file)
}

#[derive(Deserialize)]
struct Record<T> {
    #[serde(rename = "type")]
    kind: String,
    payload: T,
}

#[derive(Deserialize)]
struct Session {
    session_id: String,
    id: String,
    parent_thread_id: String,
    cwd: PathBuf,
    source: Source,
}

#[derive(Deserialize)]
struct Source {
    subagent: Subagent,
}

#[derive(Deserialize)]
struct Subagent {
    thread_spawn: ThreadSpawn,
}

#[derive(Deserialize)]
struct ThreadSpawn {
    parent_thread_id: String,
}

#[derive(Deserialize)]
struct HostEvent {
    #[serde(rename = "type")]
    kind: String,
    turn_id: String,
    root_turn_id: String,
}

pub(super) fn root_turn(sessions: &Path, event: &Value) -> Option<String> {
    let agent = evidence::identifier(event["agent_id"].as_str()?)?;
    let root = evidence::identifier(event["session_id"].as_str()?)?;
    let child_turn = evidence::identifier(event["turn_id"].as_str()?)?;
    let path = Path::new(event["transcript_path"].as_str()?);
    let mut file = transcript(sessions, path, agent)?;
    let mut header = Vec::new();
    BufReader::new((&mut file).take(HEADER_LIMIT))
        .read_until(b'\n', &mut header)
        .ok()?;
    if !header.ends_with(b"\n") || root == agent {
        return None;
    }
    // Unknown fields, including instructions and imported history, are ignored.
    let first: Record<Session> = serde_json::from_slice(&header).ok()?;
    if first.kind != "session_meta"
        || first.payload.id != agent
        || first.payload.session_id != root
        || first.payload.parent_thread_id != root
        || first.payload.source.subagent.thread_spawn.parent_thread_id != root
        || first.payload.cwd != Path::new(event["cwd"].as_str()?)
    {
        return None;
    }
    // The host persists the child's task_started before it invokes this hook.
    // A fork can contain many inherited starts. Only the exact child turn
    // identifies the active root turn. Read complete records near the end.
    let end = file.metadata().ok()?.len();
    let start = end.saturating_sub(TAIL_LIMIT).max(header.len() as u64);
    let offset = start.saturating_sub(1);
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = Vec::new();
    file.take(end.checked_sub(offset)?)
        .read_to_end(&mut bytes)
        .ok()?;
    let (_, rows) = bytes.split_at(bytes.iter().position(|byte| *byte == b'\n')? + 1);
    let rows = &rows[..rows.iter().rposition(|byte| *byte == b'\n')?];
    for row in rows.rsplit(|byte| *byte == b'\n') {
        let Ok(record) = serde_json::from_slice::<Record<HostEvent>>(row) else {
            continue;
        };
        if record.kind == "event_msg"
            && matches!(
                record.payload.kind.as_str(),
                "task_started" | "turn_started"
            )
            && record.payload.turn_id == child_turn
        {
            return evidence::identifier(&record.payload.root_turn_id).map(str::to_owned);
        }
    }
    None
}
