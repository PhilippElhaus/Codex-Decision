//! A restored native layout may need one additional verified original when
//! Windows begins routing through WSL. Keep both receipts under one lock.
use super::*;

const IMAGE_GENERATION: &str = "image-bridge";

fn pristine(root: &Path, spec: &Spec) -> Option<bool> {
    for path in [CONTROL, SETTINGS, ICON] {
        let file = root.join(path);
        locking::reject_links(&file).ok()?;
        if file.try_exists().ok()? {
            return Some(false);
        }
    }
    Some(
        lifecycle::originals(root, spec)
            .ok()?
            .iter()
            .all(|(path, bytes)| hash(bytes) == spec.hash(path)),
    )
}

pub(in super::super) fn discover(
    version: &str,
    root: &Path,
    backup: &Path,
    image_bridge: bool,
) -> Option<Spec> {
    let primary = inspect(version, root, backup, image_bridge, None)?;
    if !backup.try_exists().ok()? || primary.hashes.contains_key(IMAGE) {
        return Some(primary);
    }
    let directory = backup.join(IMAGE_GENERATION);
    locking::reject_links(&directory).ok()?;
    // Keep restore available while the native patch is still present. Never
    // promote a partial restore or use a broken generation as a fresh one.
    if !directory.try_exists().ok()? && (!image_bridge || !pristine(root, &primary)?) {
        return Some(primary);
    }
    let receipt = hash(&exact(backup, "manifest.json").ok()?);
    let extended = inspect(version, root, &directory, true, Some(receipt))?;
    let original = primary.layout.as_ref()?;
    let next = extended.layout.as_ref()?;
    if next.image.is_none()
        || original.route != next.route
        || original.runtime != next.runtime
        || original.runtime_hash != next.runtime_hash
        || primary
            .hashes
            .iter()
            .any(|(path, digest)| extended.hashes.get(path) != Some(digest))
        || original
            .observed_image
            .as_ref()
            .is_some_and(|digest| digest != extended.hash(IMAGE))
    {
        return None;
    }
    Some(extended)
}

impl Spec {
    // Callers always supply the version directory. No location is taken
    // from a rollback record, even on restore after switching backends.
    pub(in super::super) fn rollback(&self, root: &Path, backup: &Path) -> Result<PathBuf, String> {
        let Some(layout) = &self.layout else {
            return Ok(backup.to_owned());
        };
        if hash(&exact(root, &layout.runtime)?) != layout.runtime_hash {
            return Err("unsupported Codex assets; revalidate the composer patch".into());
        }
        let directory = backup.join(IMAGE_GENERATION);
        locking::reject_links(&directory)?;
        if let Some(expected) = &layout.native_manifest {
            if hash(&exact(backup, "manifest.json")?) != *expected {
                return Err("rollback metadata changed".into());
            }
            return Ok(directory);
        }
        if directory.try_exists().map_err(|error| error.to_string())? {
            return Err("rollback metadata changed".into());
        }
        Ok(backup.to_owned())
    }
}
