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
        if value["layout"] != json!(layout)
            || value["originalRoute"] != spec.hash(ROUTE)
            || value["originalImage"] != json!(spec.hashes.get(IMAGE))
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

pub(super) fn validate_patched(
    root: &Path,
    metadata: &Value,
    spec: &Spec,
    allow_reinstalled: bool,
) -> Result<(), String> {
    for (path, expected) in metadata["patched"].as_object().unwrap() {
        if ![
            HOST,
            INDEX,
            spec.physical(IMAGE),
            spec.physical(ROUTE),
            CONTROL,
            SETTINGS,
            ICON,
        ]
        .contains(&path.as_str())
        {
            return Err(format!("patched file changed: {path}"));
        }
        let expected = expected.as_str().ok_or("invalid patched digest")?;
        // A host reinstall may replace reviewed upstream files or remove our
        // added assets. An unrecognized file or link still stops the repair.
        let target = root.join(path);
        locking::reject_links(&target)?;
        if allow_reinstalled
            && [CONTROL, SETTINGS, ICON].contains(&path.as_str())
            && !target.try_exists().map_err(|error| error.to_string())?
        {
            continue;
        }
        let actual = hash(&exact(root, path)?);
        if actual != expected
            && !(allow_reinstalled
                && spec
                    .paths()
                    .iter()
                    .any(|logical| spec.physical(logical) == path && spec.hash(logical) == actual))
        {
            return Err(format!("patched file changed: {path}"));
        }
    }
    for &path in spec.paths() {
        if metadata["patched"].get(spec.physical(path)).is_none()
            && hash(&exact(root, spec.physical(path))?) != spec.hash(path)
        {
            return Err(format!(
                "unmanaged Codex file changed: {}",
                spec.physical(path)
            ));
        }
    }
    Ok(())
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

fn write_files(root: &Path, files: &BTreeMap<&str, Vec<u8>>) -> Result<(), String> {
    for (path, bytes) in files {
        let target = root.join(path);
        fs::create_dir_all(target.parent().ok_or("invalid patch target")?)
            .map_err(|error| error.to_string())?;
        if [CONTROL, SETTINGS, ICON].contains(path) && !target.exists() && !target.is_symlink() {
            fs::write(target, bytes).map_err(|error| error.to_string())?;
        } else {
            write_exact(&target, bytes)?;
        }
    }
    Ok(())
}

fn rollback(root: &Path, original: &BTreeMap<&str, Vec<u8>>, assets: &[&str]) {
    for (path, bytes) in original {
        let _ = write_exact(&root.join(path), bytes);
    }
    for asset in assets {
        let _ = fs::remove_file(root.join(asset));
    }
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
            write_exact(&target, bytes)?;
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
    let exists = backup.exists();
    if exists {
        let _ = manifest(backup, spec)?;
        validate_originals(backup, spec)?;
    }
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
    }
    let mut bytes = serde_json::to_vec_pretty(&metadata).map_err(|error| error.to_string())?;
    bytes.push(b'\n');
    let result = write_files(root, &files).and_then(|_| {
        if exists {
            write_exact(&backup.join("manifest.json"), &bytes)
        } else {
            fs::write(backup.join("manifest.json"), &bytes).map_err(|error| error.to_string())
        }
    });
    if result.is_err() {
        let physical = original
            .into_iter()
            .map(|(path, bytes)| (spec.physical(path), bytes))
            .collect();
        rollback(root, &physical, &[CONTROL, SETTINGS, ICON]);
    }
    result
}

pub(super) fn update(
    repo: &Path,
    root: &Path,
    backup: &Path,
    spec: &Spec,
    bridges: &bridge::Bridges,
) -> Result<(), String> {
    let mut metadata = manifest(backup, spec)?;
    validate_patched(root, &metadata, spec, true)?;
    validate_originals(backup, spec)?;
    let old_manifest = exact(backup, "manifest.json")?;
    let original = saved_originals(root, backup, spec)?;
    let files = changed(repo, &original, spec, bridges)?;
    for asset in [CONTROL, SETTINGS, ICON] {
        if metadata["patched"].get(asset).is_none()
            && (root.join(asset).exists() || root.join(asset).is_symlink())
        {
            return Err(format!("Codex asset already exists: {asset}"));
        }
    }
    let new_assets: Vec<&str> = [CONTROL, SETTINGS, ICON]
        .into_iter()
        .filter(|asset| !root.join(asset).exists())
        .collect();
    let previous: BTreeMap<&str, Vec<u8>> = files
        .keys()
        .filter(|path| root.join(path).exists())
        .map(|path| exact(root, path).map(|bytes| (*path, bytes)))
        .collect::<Result<_, _>>()?;
    save_missing_originals(backup, spec, &original)?;
    for (path, bytes) in &files {
        metadata["patched"][*path] = json!(hash(bytes));
    }
    metadata["originalImage"] = json!(spec.hashes.get(IMAGE));
    metadata["originalRoute"] = json!(spec.hash(ROUTE));
    let mut new_manifest =
        serde_json::to_vec_pretty(&metadata).map_err(|error| error.to_string())?;
    new_manifest.push(b'\n');
    let result = write_files(root, &files)
        .and_then(|_| write_exact(&backup.join("manifest.json"), &new_manifest));
    if result.is_err() {
        for (path, bytes) in previous {
            let _ = write_exact(&root.join(path), &bytes);
        }
        for asset in new_assets {
            let _ = fs::remove_file(root.join(asset));
        }
        let _ = write_exact(&backup.join("manifest.json"), &old_manifest);
    }
    result
}

pub(super) fn restore(root: &Path, backup: &Path, spec: &Spec) -> Result<(), String> {
    let metadata = manifest(backup, spec)?;
    validate_patched(root, &metadata, spec, false)?;
    validate_originals(backup, spec)?;
    for &path in spec.paths() {
        if backup.join(spec.physical(path)).is_file() {
            write_exact(
                &root.join(spec.physical(path)),
                &exact(backup, spec.physical(path))?,
            )?;
        }
    }
    for asset in [CONTROL, SETTINGS, ICON] {
        if metadata["patched"].get(asset).is_some() {
            fs::remove_file(root.join(asset)).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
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
