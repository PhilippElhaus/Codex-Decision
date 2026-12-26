use super::*;

pub(super) fn originals(
    root: &Path,
    spec: &Spec,
) -> Result<BTreeMap<&'static str, Vec<u8>>, String> {
    spec.paths()
        .iter()
        .copied()
        .map(|path| exact(root, spec.physical(path)).map(|bytes| (path, bytes)))
        .collect()
}

pub(super) fn manifest(backup: &Path, spec: &Spec) -> Result<Value, String> {
    let value = crate::read_json(&backup.join("manifest.json"), 32_000)?;
    if value["version"] != spec.version()
        || value["original"] != spec.manifest_original()
        || !value["patched"].is_object()
        || (!value["originalImage"].is_null()
            && value["originalImage"] != json!(spec.hashes.get(IMAGE)))
        || (!value["originalRoute"].is_null() && value["originalRoute"] != spec.hash(ROUTE))
    {
        return Err("rollback metadata changed".into());
    }
    if let Some(layout) = &spec.layout {
        let patched = value["patched"].as_object().unwrap();
        let valid_hash = |v: &Value| {
            v.as_str()
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        };
        if value["layout"] != json!(layout)
            || value["originalRoute"] != spec.hash(ROUTE)
            || value["originalImage"] != json!(spec.hashes.get(IMAGE))
            || value
                .get("observedImage")
                .is_some_and(|digest| !valid_hash(digest))
            || !patched.values().all(valid_hash)
            || patched.len() != spec.paths().len() + 3
            || !spec
                .paths()
                .iter()
                .map(|path| spec.physical(path))
                .chain([CONTROL, SETTINGS, ICON])
                .all(|path| patched.contains_key(path))
        {
            return Err("rollback metadata changed".into());
        }
    }
    Ok(value)
}

// An interrupted refresh may have left a mixture of the recorded patch,
// verified originals and the exact result computed from those originals.
// A missing digest never grants ownership of an existing file.
pub(super) fn verified_state<'a>(
    root: &Path,
    metadata: &Value,
    spec: &'a Spec,
    wanted: Option<&BTreeMap<&str, Vec<u8>>>,
) -> Result<BTreeMap<&'a str, Vec<u8>>, String> {
    let owned = metadata["patched"]
        .as_object()
        .ok_or("invalid patched metadata")?;
    let originals: BTreeMap<_, _> = spec
        .paths()
        .iter()
        .map(|logical| (spec.physical(logical), spec.hash(logical)))
        .collect();
    let extras = [CONTROL, SETTINGS, ICON];
    if owned
        .keys()
        .any(|key| !originals.contains_key(key.as_str()) && !extras.contains(&key.as_str()))
    {
        return Err("unrecognized patch target".into());
    }
    let mut previous = BTreeMap::new();
    for path in originals.keys().copied().chain(extras) {
        let target = root.join(path);
        locking::reject_links(&target)?;
        if extras.contains(&path) && !target.try_exists().map_err(|error| error.to_string())? {
            continue;
        }
        let bytes = exact(root, path)?;
        let digest = hash(&bytes);
        let pristine = originals
            .get(path)
            .is_some_and(|expected| *expected == digest);
        let known = if let Some(value) = owned.get(path) {
            let expected = value.as_str().ok_or("invalid patched digest")?;
            if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("invalid patched digest".into());
            }
            expected == digest || wanted.and_then(|files| files.get(path)) == Some(&bytes)
        } else {
            false
        };
        if !pristine && !known {
            return Err(format!("patched file changed: {path}"));
        }
        previous.insert(path, bytes);
    }
    Ok(previous)
}

pub(super) fn validate_originals(backup: &Path, spec: &Spec) -> Result<(), String> {
    for path in [HOST, INDEX] {
        if hash(&exact(backup, spec.physical(path))?) != spec.hash(path) {
            return Err(format!("rollback file changed: {path}"));
        }
    }
    for &path in &spec.paths()[2..] {
        locking::reject_links(&backup.join(spec.physical(path)))?;
        if backup.join(spec.physical(path)).is_file()
            && hash(&exact(backup, spec.physical(path))?) != spec.hash(path)
        {
            return Err(format!("rollback file changed: {path}"));
        }
    }
    Ok(())
}

pub(super) fn saved_originals(
    root: &Path,
    backup: &Path,
    spec: &Spec,
) -> Result<BTreeMap<&'static str, Vec<u8>>, String> {
    spec.paths()
        .iter()
        .copied()
        .map(|path| {
            let source = if backup.join(spec.physical(path)).is_file() {
                backup
            } else {
                root
            };
            exact(source, spec.physical(path)).map(|bytes| (path, bytes))
        })
        .collect()
}

// Check the observed bytes again at each write. On a failure undo only
// completed writes that still contain our own result, never a peer edit.
fn transition(
    root: &Path,
    before: &BTreeMap<&str, Vec<u8>>,
    after: &BTreeMap<&str, Vec<u8>>,
    finish: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let mut completed = Vec::new();
    let result = (|| {
        for (&path, bytes) in after {
            let previous = before.get(path);
            if previous == Some(bytes) {
                continue;
            }
            write_checked(&root.join(path), bytes, previous.map(Vec::as_slice))?;
            completed.push(path);
        }
        for (&path, bytes) in before {
            if after.contains_key(path) {
                continue;
            }
            if ![CONTROL, SETTINGS, ICON].contains(&path) || exact(root, path)? != *bytes {
                return Err(format!("patched file changed: {path}"));
            }
            fs::remove_file(root.join(path)).map_err(|error| error.to_string())?;
            completed.push(path);
        }
        finish()
    })();
    if result.is_err() {
        for path in completed.into_iter().rev() {
            if let Some(previous) = before.get(path) {
                let _ = write_checked(
                    &root.join(path),
                    previous,
                    after.get(path).map(Vec::as_slice),
                );
            } else if exact(root, path).ok().as_ref() == after.get(path) {
                let _ = fs::remove_file(root.join(path));
            }
        }
    }
    result
}

// Older manifests backed up only the host and index. Before modifying an
// additional asset, save its already-verified original in the same rollback.
fn save_missing_originals(
    backup: &Path,
    spec: &Spec,
    original: &BTreeMap<&'static str, Vec<u8>>,
) -> Result<(), String> {
    for (path, bytes) in original {
        let target = backup.join(spec.physical(path));
        locking::reject_links(&target)?;
        if !target.is_file() {
            fs::create_dir_all(target.parent().unwrap()).map_err(|error| error.to_string())?;
            write_checked(&target, bytes, None)?;
        }
    }
    Ok(())
}

pub(super) fn apply(
    repo: &Path,
    root: &Path,
    backup: &Path,
    spec: &Spec,
    bridges: &bridge::Bridges,
) -> Result<(), String> {
    let directory = spec.rollback(root, backup)?;
    let backup = directory.as_path();
    let exists = backup.exists();
    let previous_manifest = if exists {
        manifest(backup, spec)?;
        validate_originals(backup, spec)?;
        Some(exact(backup, "manifest.json")?)
    } else {
        None
    };
    for asset in [CONTROL, SETTINGS, ICON] {
        if root.join(asset).exists() || root.join(asset).is_symlink() {
            return Err(format!("Codex asset already exists: {asset}"));
        }
    }
    let original = originals(root, spec)?;
    let files = changed(repo, &original, spec, bridges)?;
    if !exists {
        fs::create_dir(backup).map_err(|error| error.to_string())?;
    }
    save_missing_originals(backup, spec, &original)?;
    let patched: BTreeMap<&str, String> = files
        .iter()
        .map(|(path, bytes)| (*path, hash(bytes)))
        .collect();
    let mut metadata = json!({"version":spec.version(),"original":spec.manifest_original(),
        "originalImage":spec.hashes.get(IMAGE),"originalRoute":spec.hash(ROUTE),"patched":patched});
    if let Some(layout) = &spec.layout {
        metadata["layout"] = json!(layout);
        if let Some(digest) = &layout.observed_image {
            metadata["observedImage"] = json!(digest);
        }
    }
    let mut bytes = serde_json::to_vec_pretty(&metadata).map_err(|error| error.to_string())?;
    bytes.push(b'\n');
    // Persist verified originals and the expected result before touching
    // the installation, so even a stopped first apply is recoverable.
    write_checked(
        &backup.join("manifest.json"),
        &bytes,
        previous_manifest.as_deref(),
    )?;
    let previous = original
        .into_iter()
        .map(|(path, bytes)| (spec.physical(path), bytes))
        .collect();
    transition(root, &previous, &files, || Ok(()))
}

pub(super) fn update(
    repo: &Path,
    root: &Path,
    backup: &Path,
    spec: &Spec,
    bridges: &bridge::Bridges,
) -> Result<(), String> {
    let directory = spec.rollback(root, backup)?;
    let backup = directory.as_path();
    let mut metadata = manifest(backup, spec)?;
    validate_originals(backup, spec)?;
    let old_manifest = exact(backup, "manifest.json")?;
    let original = saved_originals(root, backup, spec)?;
    let files = changed(repo, &original, spec, bridges)?;
    let previous = verified_state(root, &metadata, spec, Some(&files))?;
    save_missing_originals(backup, spec, &original)?;
    for (path, bytes) in &files {
        metadata["patched"][*path] = json!(hash(bytes));
    }
    metadata["originalImage"] = json!(spec.hashes.get(IMAGE));
    metadata["originalRoute"] = json!(spec.hash(ROUTE));
    let mut new_manifest =
        serde_json::to_vec_pretty(&metadata).map_err(|error| error.to_string())?;
    new_manifest.push(b'\n');
    transition(root, &previous, &files, || {
        if new_manifest == old_manifest {
            return Ok(());
        }
        write_checked(
            &backup.join("manifest.json"),
            &new_manifest,
            Some(&old_manifest),
        )
    })
}

pub(super) fn restore(root: &Path, backup: &Path, spec: &Spec) -> Result<(), String> {
    let directory = spec.rollback(root, backup)?;
    let backup = directory.as_path();
    let metadata = manifest(backup, spec)?;
    validate_originals(backup, spec)?;
    let previous = verified_state(root, &metadata, spec, None)?;
    let mut files = BTreeMap::new();
    for (logical, bytes) in saved_originals(root, backup, spec)? {
        if hash(&bytes) != spec.hash(logical) {
            return Err(format!("rollback file changed: {logical}"));
        }
        files.insert(spec.physical(logical), bytes);
    }
    transition(root, &previous, &files, || Ok(()))
}

pub fn run(action: &str, repo: &Path, extension: &Path, backup: &Path) -> Result<(), String> {
    locking::paths(repo, extension, backup)?;
    let package = crate::read_json(&extension.join("package.json"), 1_000_000)?;
    let version = package["version"]
        .as_str()
        .ok_or("Codex extension version missing")?;
    if !["apply", "update", "restore", "status"].contains(&action) {
        return Err("unknown patch action".into());
    }
    let _lock = locking::acquire(backup)?;
    let spec = compatibility::installed(version, extension, backup)?;
    if action == "status" {
        let state = status::read(repo, extension, backup, &spec, &bridge::bridges(repo)?)?;
        println!("{}", json!({"status":state,"version":version}));
        return Ok(());
    }
    match action {
        "apply" => apply(repo, extension, backup, &spec, &bridge::bridges(repo)?),
        "update" => update(repo, extension, backup, &spec, &bridge::bridges(repo)?),
        "restore" => restore(extension, backup, &spec),
        _ => Err("unknown patch action".into()),
    }?;
    println!("{action}: {version} composer control ready");
    Ok(())
}
