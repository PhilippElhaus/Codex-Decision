//! Index complete apply_patch operations without opening any referenced path.
use super::*;

fn header(line: &str) -> Option<(&'static str, &str)> {
    [
        ("update", "*** Update File: "),
        ("add", "*** Add File: "),
        ("delete", "*** Delete File: "),
    ]
    .into_iter()
    .find_map(|(kind, prefix)| line.strip_prefix(prefix).map(|name| (kind, name)))
}

pub(super) fn hunks(input: &Value) -> Result<Vec<Value>, String> {
    let patch = text(input, "patch", 16_384)?;
    let lines: Vec<_> = patch.split_inclusive('\n').collect();
    let line = |i: usize| lines[i].trim_end_matches(['\r', '\n']);
    let first = lines.iter().position(|s| !s.trim().is_empty()).unwrap();
    let last = lines.iter().rposition(|s| !s.trim().is_empty()).unwrap();
    if last < first + 2
        || line(first).trim() != "*** Begin Patch"
        || line(last).trim() != "*** End Patch"
    {
        return Err("invalid patch envelope".into());
    }
    let mut result = Vec::new();
    let mut index = first + 1;
    let environment = line(index)
        .trim()
        .strip_prefix("*** Environment ID:")
        .map(str::trim);
    if let Some(id) = environment {
        if id.is_empty() || id.len() > 256 || id.chars().any(char::is_control) || index + 1 == last
        {
            return Err("invalid patch environment".into());
        }
        index += 1;
    }
    while index < last {
        let (kind, file) = header(line(index))
            .filter(|(_, file)| !file.trim().is_empty() && !file.chars().any(char::is_control))
            .ok_or("invalid patch file header")?;
        let mut start = index;
        index += 1;
        let mut changed = kind == "add" || kind == "delete";
        let mut destination = None;
        if kind == "update" && line(index).starts_with("*** Move to: ") {
            let target = &line(index)["*** Move to: ".len()..];
            if target.trim().is_empty() || target.chars().any(char::is_control) {
                return Err("invalid patch destination".into());
            }
            destination = Some(target);
            changed = true;
            index += 1;
        }
        let mut append = |first: usize, end: usize| -> Result<(), String> {
            if result.len() >= 12 {
                return Err("patch hunk budget".into());
            }
            let mut hunk = json!({"operation":kind,"file":file,"destination":destination,
                "start_line":first+1,"end_line":end,"body":lines[first..end].concat()});
            if let Some(id) = environment {
                hunk["environment_id"] = json!(id);
            }
            result.push(hunk);
            Ok(())
        };
        while index < last && header(line(index)).is_none() {
            let current = line(index);
            if kind == "update" && (current == "@@" || current.starts_with("@@ ")) {
                if changed {
                    append(start, index)?;
                    start = index;
                    changed = false;
                }
            } else if kind == "update" && current == "*** End of File" {
                if index + 1 < last && header(line(index + 1)).is_none() {
                    return Err("invalid patch boundary".into());
                }
            } else if current.starts_with('+') && kind != "delete"
                || kind == "update" && current.starts_with('-')
            {
                changed = true;
            } else if kind != "update" || !current.is_empty() && !current.starts_with(' ') {
                return Err("invalid patch content".into());
            }
            index += 1;
        }
        if !changed {
            return Err("empty update hunk".into());
        }
        append(start, index)?;
    }
    Ok(result)
}
