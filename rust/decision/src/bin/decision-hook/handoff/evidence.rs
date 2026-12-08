use super::*;
use serde::Serialize;
#[path = "file.rs"]
mod file;

#[path = "observation.rs"]
mod observation;
use observation::observation;

const FILE: &str = "handoff-evidence.json";
const MAX_ROWS: usize = 12;
const MAX_STATE: usize = 32_768;
const MAX_SOURCE: usize = 256 * 1024;
const MAX_TEXT: usize = 1_536;

#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Observation {
    pub(super) id: String,
    scope: String,
    turn: String,
    operation: String,
    call: String,
    original_digest: String,
    pub(super) kind: String,
    pub(super) exit_code: Option<i64>,
    pub(super) lines: Vec<usize>,
    pub(super) text: String,
}

fn digest(value: &[u8]) -> String {
    format!("{:x}", Sha256::digest(value))
}

pub(super) fn identifier(value: &str) -> Option<&str> {
    (!value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)))
    .then_some(value)
}

pub(super) fn scope(event: &Value) -> Option<String> {
    let session = identifier(event["session_id"].as_str()?)?;
    let cwd = event["cwd"].as_str()?;
    (Path::new(cwd).is_absolute() && cwd.len() <= 4096 && !cwd.contains('\0'))
        .then(|| digest(format!("{session}\0{cwd}").as_bytes()))
}

impl Observation {
    fn identity(&self) -> String {
        digest(
            format!(
                "{}\0{}\0{}\0{}\0{}\0{}\0{:?}\0{:?}\0{}",
                self.scope,
                self.turn,
                self.operation,
                self.call,
                self.original_digest,
                self.kind,
                self.exit_code,
                self.lines,
                self.text
            )
            .as_bytes(),
        )
    }

    fn valid(&self) -> bool {
        [
            &self.scope,
            &self.turn,
            &self.operation,
            &self.original_digest,
        ]
        .iter()
        .all(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            && identifier(&self.call).is_some()
            && matches!(self.kind.as_str(), "search_listing" | "test_build")
            && (1..=3).contains(&self.lines.len())
            && self
                .lines
                .iter()
                .all(|n| (1..=MAX_SOURCE_LINES).contains(n))
            && self.lines.windows(2).all(|pair| pair[0] < pair[1])
            && self.text.len() <= MAX_TEXT
            && !sensitive_source(&self.text)
            && !sensitive_context(&self.text)
            && self.id == self.identity()
    }
}

fn read(logs: &Path) -> Result<Vec<Observation>, String> {
    let Some(bytes) = file::read(&logs.join(FILE), MAX_STATE)? else {
        return Ok(Vec::new());
    };
    let state = strict_json::parse(&bytes).map_err(|_| "invalid handoff state")?;
    if state["version"] != 1
        || state["rows"]
            .as_array()
            .is_none_or(|rows| rows.len() > MAX_ROWS)
    {
        return Err("invalid handoff state".into());
    }
    let rows: Vec<Observation> =
        serde_json::from_value(state["rows"].clone()).map_err(|_| "invalid handoff rows")?;
    if rows.iter().all(Observation::valid) {
        Ok(rows)
    } else {
        Err("invalid handoff observation".into())
    }
}

pub(super) fn path(scoped: &Path) -> PathBuf {
    scoped.join("logs").join(FILE)
}

pub(super) fn latest(
    scoped: &Path,
    scope: &str,
    turn_id: Option<&str>,
) -> Result<Vec<Observation>, String> {
    let mut rows = read(&scoped.join("logs"))?;
    rows.retain(|row| row.scope == scope);
    rows.reverse();
    let turn = turn_id
        .map(|turn| digest(turn.as_bytes()))
        .or_else(|| rows.first().map(|row| row.turn.clone()));
    if let Some(turn) = turn {
        rows.retain(|row| row.turn == turn);
    }
    let mut operations = std::collections::HashSet::new();
    rows.retain(|row| operations.insert(row.operation.clone()));
    Ok(rows)
}

pub(crate) fn capture(scoped: &Path, event: &Value) -> Result<(), String> {
    let Some(row) = observation(event) else {
        return Ok(());
    };
    let logs = scoped.join("logs");
    ensure_dir(&logs)?;
    let _lock = lock_logs(&logs)?;
    let mut rows = read(&logs)?;
    // An identical retry is a no-op, including after a later command finished.
    if rows.iter().any(|other| other.id == row.id) {
        return Ok(());
    }
    rows.retain(|other| !(row.scope == other.scope && row.call == other.call));
    rows.push(row);
    if rows.len() > MAX_ROWS {
        rows.remove(0);
    }
    loop {
        let bytes = serde_json::to_vec(&json!({"version":1,"rows":rows}))
            .map_err(|_| "handoff encoding")?;
        if bytes.len() <= MAX_STATE {
            return write_private(&logs.join(FILE), &bytes, true);
        }
        rows.remove(0);
    }
}

pub(super) fn original(data_dir: &Path, event: &Value, row: &Observation) -> Option<PathBuf> {
    let path = output_path(
        data_dir,
        &json!({"session_id":event["session_id"],"tool_use_id":row.call}),
    )
    .ok()?;
    let bytes = file::read(&path, MAX_SOURCE).ok()??;
    (digest(&bytes) == row.original_digest).then_some(path)
}
