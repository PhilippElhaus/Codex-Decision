//! Inspect the exact installed patch without changing host or rollback files.
use super::*;

pub(super) fn read(
    repo: &Path,
    root: &Path,
    backup: &Path,
    spec: &Spec,
    bridges: &bridge::Bridges,
) -> Result<&'static str, String> {
    let directory = spec.rollback(root, backup)?;
    let backup = directory.as_path();
    let pristine = lifecycle::originals(root, spec)?
        .iter()
        .all(|(path, bytes)| hash(bytes) == spec.hash(path));
    if pristine {
        if backup.exists() {
            lifecycle::manifest(backup, spec)?;
            lifecycle::validate_originals(backup, spec)?;
        }
        let leftover = [CONTROL, SETTINGS, ICON]
            .into_iter()
            .find(|asset| root.join(asset).exists() || root.join(asset).is_symlink());
        match leftover {
            None => return Ok("unpatched"),
            Some(asset) if !backup.exists() => {
                return Err(format!("Codex asset already exists: {asset}"))
            }
            Some(_) => (),
        }
    }
    let metadata = lifecycle::manifest(backup, spec)?;
    lifecycle::validate_originals(backup, spec)?;
    let original = lifecycle::saved_originals(root, backup, spec)?;
    let wanted = changed(repo, &original, spec, bridges)?;
    let installed = lifecycle::verified_state(root, &metadata, spec, Some(&wanted))?;
    let current = wanted.iter().all(|(path, bytes)| {
        installed.get(path) == Some(bytes) && metadata["patched"][*path] == hash(bytes)
    });
    Ok(if current { "ready" } else { "outdated" })
}
