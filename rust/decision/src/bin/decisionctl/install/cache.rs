//! Preserve versioned hook paths already recorded by Codex threads.
use super::*;
use std::fs::Metadata;

const INVALID: &str =
    "Decision cache contains unsafe or unknown installation state; preserve it before repair";
const CHANGED: &str =
    "An active Decision cache changed during installation; its rollback was retained";

#[path = "recovery.rs"]
mod recovery;
pub(super) use recovery::{clear_pending, mark_pending, recover};

#[derive(Default)]
struct Budget {
    entries: usize,
    bytes: u64,
}

#[derive(Default)]
struct Tree {
    directories: BTreeMap<PathBuf, u32>,
    files: BTreeMap<PathBuf, Metadata>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Version {
    directories: BTreeMap<PathBuf, u32>,
    files: BTreeMap<PathBuf, ([u8; 32], u32)>,
}

// Each receipt keeps its own directory and mode index. Identical immutable
// bytes share one verified object across releases and retained thread paths.
fn object_path(rollbacks: &Path, digest: &[u8; 32]) -> PathBuf {
    let key: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    rollbacks.join("objects").join(&key[..2]).join(&key[2..])
}

fn private_name(name: &OsStr) -> bool {
    let Some(name) = name.to_str().map(str::to_ascii_lowercase) else {
        return true;
    };
    matches!(
        name.as_str(),
        ".env" | "auth.json" | "id_rsa" | "id_ed25519"
    ) || [".env.", "credential", "token"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        || [".key", ".p12", ".pfx"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
}

fn tree(root: &Path, budget: &mut Budget) -> Result<Tree, String> {
    let mut result = Tree::default();
    if storage::info(root)?.is_none() {
        return Ok(result);
    }
    let mut pending = vec![(PathBuf::new(), 0)];
    while let Some((relative, depth)) = pending.pop() {
        let path = root.join(&relative);
        let info = storage::info(&path)?.ok_or(INVALID)?;
        budget.entries += 1;
        if budget.entries > 4096 || depth > 32 {
            return Err(INVALID.into());
        }
        if info.is_dir() {
            result
                .directories
                .insert(relative.clone(), storage::mode(&info));
            for entry in fs::read_dir(path).map_err(|_| INVALID)? {
                let name = entry.map_err(|_| INVALID)?.file_name();
                if private_name(&name) || pending.len() + budget.entries >= 4096 {
                    return Err(INVALID.into());
                }
                pending.push((relative.join(name), depth + 1));
            }
        } else if info.is_file() && depth > 0 {
            budget.bytes = budget.bytes.checked_add(info.len()).ok_or(INVALID)?;
            if info.len() > FILE_LIMIT || budget.bytes > 512 * 1024 * 1024 {
                return Err(INVALID.into());
            }
            result.files.insert(relative, info);
        } else {
            return Err(INVALID.into());
        }
    }
    Ok(result)
}

fn read(path: &Path, expected: &Metadata, limit: u64) -> Result<Vec<u8>, String> {
    let matches = |actual: Metadata| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if (
                actual.dev(),
                actual.ino(),
                actual.ctime(),
                actual.ctime_nsec(),
            ) != (
                expected.dev(),
                expected.ino(),
                expected.ctime(),
                expected.ctime_nsec(),
            ) {
                return false;
            }
        }
        actual.is_file()
            && actual.len() == expected.len()
            && actual.modified().ok() == expected.modified().ok()
            && storage::mode(&actual) == storage::mode(expected)
    };
    if !storage::info(path)?.is_some_and(matches) {
        return Err(CHANGED.into());
    }
    let data = storage::read(path, limit)?;
    if data.len() as u64 != expected.len() || !storage::info(path)?.is_some_and(matches) {
        return Err(CHANGED.into());
    }
    Ok(data)
}

fn inventories(root: &Path) -> Result<BTreeMap<String, Tree>, String> {
    let mut inventories = BTreeMap::new();
    if storage::info(root)?.is_none() {
        return Ok(inventories);
    }
    let mut total_entries = 0;
    for entry in fs::read_dir(root).map_err(|_| INVALID)? {
        let version = entry
            .map_err(|_| INVALID)?
            .file_name()
            .into_string()
            .map_err(|_| INVALID)?;
        parse_version(&version)?;
        let mut budget = Budget::default();
        let inventory = tree(&root.join(&version), &mut budget)?;
        total_entries += budget.entries;
        if total_entries > 131_072 {
            return Err(INVALID.into());
        }
        inventories.insert(version, inventory);
    }
    // Validate ownership of every version before reading any cached binary.
    for (version, inventory) in &inventories {
        let info = inventory.files.get(Path::new(MANIFEST)).ok_or(INVALID)?;
        let data = read(&root.join(version).join(MANIFEST), info, 128_000)?;
        let manifest = codex_decision::strict_json::parse(&data).map_err(|_| INVALID)?;
        if manifest["name"] != PLUGIN || manifest["version"] != *version {
            return Err(INVALID.into());
        }
    }
    Ok(inventories)
}

pub(super) fn snapshot(
    cache: &Path,
    root: &Path,
    source: &Path,
) -> Result<(BTreeMap<String, Version>, Option<PathBuf>), String> {
    let inventories = inventories(cache)?;
    let mut snapshots = BTreeMap::new();
    if inventories.is_empty() {
        return Ok((snapshots, None));
    }
    let receipt = root.join(uuid::Uuid::new_v4().to_string());
    for (version, inventory) in inventories {
        let mut saved = Version {
            directories: inventory.directories,
            ..Version::default()
        };
        for (path, info) in inventory.files {
            let data = read(&cache.join(&version).join(&path), &info, FILE_LIMIT)?;
            let digest: [u8; 32] = Sha256::digest(&data).into();
            let object = object_path(root, &digest);
            if storage::info(&object)?.is_some() {
                if storage::read(&object, FILE_LIMIT)? != data {
                    return Err(CHANGED.into());
                }
            } else if let Err(error) = storage::write(&object, &data, 0o600, false) {
                // Distinct CODEX_HOME instances can share this account's object store.
                if storage::info(&object)?.is_none() || storage::read(&object, FILE_LIMIT)? != data
                {
                    return Err(error);
                }
            }
            saved.files.insert(path, (digest, storage::mode(&info)));
        }
        snapshots.insert(version, saved);
    }
    let metadata =
        serde_json::to_vec(&json!({"format": "sha256", "cacheRoot": cache, "versions": snapshots}))
            .map_err(|_| INVALID)?;
    if metadata.len() as u64 > FILE_LIMIT {
        return Err(INVALID.into());
    }
    storage::write(&receipt.join("cache-state.json"), &metadata, 0o600, true)?;
    storage::write(
        &receipt.join("source.json"),
        json!({"source": source}).to_string().as_bytes(),
        0o600,
        true,
    )?;
    Ok((snapshots, Some(receipt)))
}

pub(super) fn restore(
    cache: &Path,
    snapshots: &BTreeMap<String, Version>,
    backup: Option<&Path>,
    installed: Option<&str>,
) -> Result<(), String> {
    let Some(backup) = backup else {
        return if snapshots.is_empty() {
            Ok(())
        } else {
            Err(INVALID.into())
        };
    };
    let receipt_id = backup.file_name().and_then(OsStr::to_str).ok_or(INVALID)?;
    let stage = cache.with_file_name(format!(".decision-restore-{receipt_id}"));
    // The receipt owns this unique staging file on the cache filesystem.
    // An interrupted write never appears inside a retained plugin version.
    if let Some(info) = storage::info(&stage)? {
        if !info.is_file() {
            return Err(CHANGED.into());
        }
        fs::remove_file(&stage).map_err(|_| CHANGED)?;
    }
    let managed: HashSet<PathBuf> = FILES.iter().map(PathBuf::from).collect();
    let managed_directories: HashSet<_> = managed
        .iter()
        .flat_map(|name| name.ancestors().skip(1))
        .collect();
    for (version, saved) in snapshots {
        let fresh = Some(version.as_str()) == installed;
        let keep_file = |path: &Path| !fresh || !managed.contains(path);
        let keep_directory = |path: &Path| !fresh || !managed_directories.contains(path);
        let root = cache.join(version);
        let present = tree(&root, &mut Budget::default())?;
        let created = recovery::missing_directories(
            backup,
            version,
            saved
                .directories
                .keys()
                .filter(|path| keep_directory(path) && !present.directories.contains_key(*path))
                .cloned(),
            saved,
        )?;
        for (relative, mode) in &present.directories {
            if keep_directory(relative)
                && (!fresh || saved.directories.contains_key(relative))
                && saved.directories.get(relative) != Some(mode)
                && !(created.contains(relative) && *mode == 0o700)
            {
                return Err(CHANGED.into());
            }
        }
        for (relative, info) in &present.files {
            if !keep_file(relative) || fresh && !saved.files.contains_key(relative) {
                continue;
            }
            let (digest, mode) = saved.files.get(relative).ok_or(CHANGED)?;
            if storage::mode(info) != *mode
                || <[u8; 32]>::from(Sha256::digest(read(
                    &root.join(relative),
                    info,
                    FILE_LIMIT,
                )?)) != *digest
            {
                return Err(CHANGED.into());
            }
        }
        for relative in saved.directories.keys() {
            if !keep_directory(relative) || present.directories.contains_key(relative) {
                continue;
            }
            let path = root.join(relative);
            storage::mkdir(&path)?;
        }
        for (relative, (digest, mode)) in &saved.files {
            if !keep_file(relative) || present.files.contains_key(relative) {
                continue;
            }
            let path = root.join(relative);
            let backup_file = object_path(backup.parent().ok_or(CHANGED)?, digest);
            let data = storage::read(&backup_file, FILE_LIMIT)?;
            if <[u8; 32]>::from(Sha256::digest(&data)) != *digest {
                return Err(CHANGED.into());
            }
            if let Err(error) = storage::write_staged(&path, &data, *mode, false, &stage) {
                let Some(info) = storage::info(&path)? else {
                    return Err(error);
                };
                if storage::mode(&info) != *mode || read(&path, &info, FILE_LIMIT)? != data {
                    return Err(CHANGED.into());
                }
            }
        }
        for (path, mode) in saved.directories.iter().rev() {
            if created.contains(path) && present.directories.get(path) != Some(mode) {
                storage::set_mode(&root.join(path), *mode)?;
            }
        }
    }
    Ok(())
}
