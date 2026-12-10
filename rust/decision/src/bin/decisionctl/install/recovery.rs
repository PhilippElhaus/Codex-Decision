//! Resume restoration of recorded thread paths if Codex or the control exited mid-refresh.
use super::*;
use std::path::Component;

// Record directories absent from the live cache before creating them. If
// restoration itself is interrupted, only these directories can legitimately
// retain the installer's private staging mode.
pub(super) fn missing_directories(
    backup: &Path,
    version: &str,
    missing: impl Iterator<Item = PathBuf>,
    saved: &Version,
) -> Result<HashSet<PathBuf>, String> {
    let journal = backup.join(format!("restoring-{version}.json"));
    let mut created: HashSet<PathBuf> = if storage::info(&journal)?.is_some() {
        serde_json::from_slice(&storage::read(&journal, FILE_LIMIT)?).map_err(|_| INVALID)?
    } else {
        HashSet::new()
    };
    if created
        .iter()
        .any(|path| !saved.directories.contains_key(path))
    {
        return Err(INVALID.into());
    }
    let old_count = created.len();
    created.extend(missing);
    if old_count != created.len() {
        let bytes = serde_json::to_vec(&created).map_err(|_| INVALID)?;
        storage::write(&journal, &bytes, 0o600, true)?;
    }
    Ok(created)
}

pub(in super::super) fn mark_pending(
    path: &Path,
    backup: &Path,
    target: &str,
) -> Result<(), String> {
    let receipt = json!({"backup": backup.file_name().and_then(OsStr::to_str).ok_or(INVALID)?, "target": target});
    storage::write(path, receipt.to_string().as_bytes(), 0o600, false)
}

pub(in super::super) fn clear_pending(path: &Path) -> Result<(), String> {
    fs::remove_file(storage::safe(path)?)
        .map_err(|_| "Decision installation receipt cleanup failed".into())
}

pub(in super::super) fn recover(
    pending: &Path,
    rollbacks: &Path,
    cache: &Path,
    version: &str,
) -> Result<(), String> {
    if storage::info(pending)?.is_none() {
        return Ok(());
    }
    let receipt = storage::json_file(pending)?;
    let id =
        uuid::Uuid::parse_str(receipt["backup"].as_str().ok_or(INVALID)?).map_err(|_| INVALID)?;
    let target = receipt["target"].as_str().ok_or(INVALID)?;
    if parse_version(target)? > parse_version(version)? {
        return Err("Installed Decision hook is newer than this VSIX".into());
    }
    let backup = rollbacks.join(id.to_string());
    let bytes = storage::read(&backup.join("cache-state.json"), FILE_LIMIT)?;
    #[derive(serde::Deserialize)]
    struct Index {
        format: String,
        #[serde(rename = "cacheRoot")]
        cache_root: PathBuf,
        versions: BTreeMap<String, Version>,
    }
    let index: Index = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    if index.format != "sha256" || !same_path(&index.cache_root, cache) {
        return Err(INVALID.into());
    }
    for (name, snapshot) in &index.versions {
        parse_version(name)?;
        let valid = |path: &Path| {
            path.components()
                .all(|part| matches!(part, Component::Normal(name) if !private_name(name)))
        };
        if snapshot
            .directories
            .iter()
            .any(|(path, mode)| !valid(path) || *mode > 0o777)
            || snapshot.files.iter().any(|(path, (_, mode))| {
                path.as_os_str().is_empty() || !valid(path) || *mode > 0o777
            })
        {
            return Err(INVALID.into());
        }
        let (digest, _) = snapshot.files.get(Path::new(MANIFEST)).ok_or(INVALID)?;
        let bytes = storage::read(&object_path(rollbacks, digest), 128_000)?;
        if <[u8; 32]>::from(Sha256::digest(&bytes)) != *digest {
            return Err(CHANGED.into());
        }
        let manifest = codex_decision::strict_json::parse(&bytes).map_err(|_| INVALID)?;
        if manifest["version"] != *name || manifest["name"] != PLUGIN {
            return Err(INVALID.into());
        }
    }
    restore(cache, &index.versions, Some(&backup), Some(target))?;
    clear_pending(pending)
}
