use super::*;

const FEATURES: &[&str] = &[
    "requirements_review",
    "patch_review",
    "worker_briefing",
    "compact_handoff",
    "interrupt_recovery",
];

fn validate(value: &Value) -> Result<(), String> {
    let fields = value.as_object().ok_or("invalid assistance settings")?;
    if value["version"] != 1 || fields.len() < 2 {
        return Err("invalid assistance settings".into());
    }
    for (field, entry) in fields {
        let valid = match field.as_str() {
            "version" => true,
            "completion_verification" => {
                matches!(entry.as_str(), Some("off" | "observe" | "enforce"))
            }
            flag => FEATURES.contains(&flag) && entry.is_boolean(),
        };
        if !valid {
            return Err("invalid assistance settings".into());
        }
    }
    Ok(())
}

pub(in super::super) fn load(data_dir: &Path) -> Result<Value, String> {
    let Some(bytes) = private_backup(&data_dir.join("assistance.json"), 4096)? else {
        return Ok(json!({"version":1,"completion_verification":"off"}));
    };
    let value = strict_json::parse(&bytes).map_err(|_| "invalid assistance settings")?;
    validate(&value)?;
    if value.get("completion_verification").is_none() {
        return Err("missing completion verification mode".into());
    }
    Ok(value)
}

pub(in super::super) fn completion_mode(data_dir: &Path) -> Result<String, String> {
    Ok(load(data_dir)?["completion_verification"]
        .as_str()
        .unwrap()
        .into())
}

pub(in super::super) fn feature_enabled(data_dir: &Path, name: &str) -> bool {
    load(data_dir).is_ok_and(|settings| settings[name] == true)
}

pub(super) fn read_or_update(data_dir: &Path, changes: &Value) -> Result<Value, String> {
    if changes.as_object().is_some_and(|fields| fields.is_empty()) {
        return load(data_dir);
    }
    validate(changes)?;
    let _lock = lock_logs(data_dir)?;
    let mut current = load(data_dir)?;
    for (field, entry) in changes.as_object().unwrap() {
        current[field] = entry.clone();
    }
    write_private(
        &data_dir.join("assistance.json"),
        &serde_json::to_vec(&current).unwrap(),
        true,
    )?;
    Ok(current)
}
