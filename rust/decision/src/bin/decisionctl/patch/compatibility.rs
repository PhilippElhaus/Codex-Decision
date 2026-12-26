//! Select reviewed assets even when a distribution changes its package version.
use super::*;

#[cfg(test)]
#[path = "compatibility_tests.rs"]
mod tests;

// Native hosts do not touch the image helper. Keep previously recorded
// ownership for status and restore, even after switching backends.
fn reviewed(mut spec: Spec, image_bridge: bool, previous: Option<&Value>) -> Spec {
    let saved = previous.is_some_and(|metadata| {
        metadata["originalImage"].is_string()
            || metadata["patched"].get(spec.physical(IMAGE)).is_some()
    });
    if !image_bridge && !saved {
        spec.hashes.remove(IMAGE);
    }
    spec
}

pub(super) fn installed(version: &str, root: &Path, backup: &Path) -> Result<Spec, String> {
    let image_bridge = bridge::needs_image_bridge();
    let previous = if backup.try_exists().map_err(|error| error.to_string())? {
        let file = backup.join("manifest.json");
        locking::reject_links(&file)?;
        Some(crate::read_json(&file, 32_000)?)
    } else {
        None
    };
    let select = |spec| reviewed(spec, image_bridge, previous.as_ref());
    if let Ok(spec) = Spec::production(version) {
        return Ok(select(spec));
    }
    // Never infer compatibility from a version prefix or insertion point alone.
    matching(
        root,
        backup,
        profiles::VERSIONS
            .iter()
            .filter_map(|version| Spec::production(version).ok())
            .map(select),
    )
    .or_else(|| adaptive::discover(version, root, backup, image_bridge))
    .ok_or_else(|| "unsupported Codex assets; revalidate the composer patch".into())
}

fn matching(root: &Path, backup: &Path, candidates: impl Iterator<Item = Spec>) -> Option<Spec> {
    let source = if backup.exists() { backup } else { root };
    let host_hash = hash(&exact(source, HOST).ok()?);
    candidates
        .filter(|spec| spec.hash(HOST) == host_hash)
        .find(|spec| {
            if backup.exists()
                && (lifecycle::manifest(backup, spec).is_err()
                    || lifecycle::validate_originals(backup, spec).is_err())
            {
                return false;
            }
            lifecycle::saved_originals(root, backup, spec).is_ok_and(|originals| {
                originals
                    .iter()
                    .all(|(path, bytes)| hash(bytes) == spec.hash(path))
            })
        })
}
