//! Accept repackaged Rspack builds by contract, then pin the actual bytes.
//! Never execute upstream JavaScript or use manifest paths as filesystem input.
use super::*;

#[path = "entry.rs"]
mod entry;
#[path = "generation.rs"]
mod generation;
pub(super) use generation::discover;
#[path = "shapes.rs"]
mod shapes;
#[path = "tokens.rs"]
mod tokens;
#[path = "adaptive_bridge.rs"]
mod transform;
pub(super) use transform::changed;

#[path = "rspack.rs"]
mod rspack;
#[cfg(test)]
#[path = "adaptive_tests.rs"]
mod tests;

#[derive(Clone, serde::Serialize)]
pub(super) struct Layout {
    pub(super) version: String,
    pub(super) entry: String,
    pub(super) route: String,
    pub(super) image: Option<String>,
    runtime: String,
    runtime_hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    native_manifest: Option<String>,
    // These are always derived from the checked originals. Only the pinned
    // file identities are serialized, preserving the existing rollback schema.
    #[serde(skip)]
    host: shapes::Host,
    #[serde(skip)]
    location: std::ops::Range<usize>,
    #[serde(skip)]
    helper: Option<shapes::Image>,
    #[serde(skip)]
    pub(super) observed_image: Option<String>,
}

fn inspect(
    version: &str,
    root: &Path,
    backup: &Path,
    image_bridge: bool,
    native_manifest: Option<String>,
) -> Option<Spec> {
    locking::reject_links(&root.join("package.json")).ok()?;
    let package = crate::read_json(&root.join("package.json"), 1_000_000).ok()?;
    if package["publisher"] != "openai"
        || package["name"] != "chatgpt"
        || package["main"] != "./out/extension.js"
        || package["version"] != version
        || version.split('.').count() != 3
        || !version
            .split('.')
            .all(|n| (1..=9).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let existing = backup.try_exists().ok()?;
    let source = if existing { backup } else { root };
    let host = exact(source, HOST).ok()?;
    let handler = shapes::host(as_text(&host).ok()?)?;
    let index = exact(source, INDEX).ok()?;
    let (entry, runtime, runtime_bytes) = entry::scripts(as_text(&index).ok()?, root)?;
    locking::reject_links(&backup.join("manifest.json")).ok()?;
    let chunks = rspack::chunks(as_text(&runtime_bytes).ok()?)?;
    let mut hashes = BTreeMap::from([(HOST, hash(&host)), (INDEX, hash(&index))]);

    // Reconstruct the original layout across a change of backend. A transition
    // to WSL without a saved helper must restore before discovering a new one.
    let saved = if existing {
        Some(crate::read_json(&backup.join("manifest.json"), 32_000).ok()?)
    } else {
        None
    };
    let needs_image = saved
        .as_ref()
        .map_or(image_bridge, |m| m["layout"]["image"].is_string());
    let mut route = None;
    let mut image = None;
    let mut observed_image = saved
        .as_ref()
        .and_then(|m| m["observedImage"].as_str())
        .map(str::to_owned);
    // Enumerate the complete active graph even on recheck. The rollback
    // contains only owned originals and cannot prove that a new second
    // router has not appeared in another mapped chunk.
    let (mut total, mut code, mut count) =
        (512 * 1024 * 1024usize, 256 * 1024 * 1024usize, 4096usize);
    for candidate in rspack::candidates(root, &chunks)? {
        let owned = saved.as_ref().is_some_and(|m| {
            ["route", "image"]
                .iter()
                .any(|key| m["layout"][key].as_str() == Some(&candidate.path))
        });
        let bytes = exact(if owned { backup } else { root }, &candidate.path).ok()?;
        let text = as_text(&bytes).ok()?;
        // Charge and inspect the same bytes. In particular a large chunk
        // must never be classified by one read and patched from another.
        total = total.checked_sub(bytes.len())?;
        if candidate.data_only(text) {
            continue;
        }
        code = code.checked_sub(bytes.len())?;
        count = count.checked_sub(1)?;
        if text.contains("__rspack_esm_ids") && !candidate.matches(text) {
            return None;
        }
        let router = text.contains(shapes::LOCATION);
        // Native installs do not own or require an image helper. Remember
        // an observed helper's digest for a later backend change, without
        // adding the file to the native restore set.
        if !existing
            && !needs_image
            && text.contains(shapes::IMAGE_ERROR)
            && candidate.matches(text)
            && shapes::image(text).is_some()
        {
            observed_image = Some(hash(&bytes));
        }
        let helper = needs_image && text.contains(shapes::IMAGE_ERROR);
        if !router && !helper {
            continue;
        }
        // Never patch a peer's menu, even if a future bundler co-locates it.
        if !candidate.matches(text)
            || text.contains("recent-tasks-search")
            || text.contains("open-recent-tasks-menu")
            || (router && helper)
        {
            return None;
        }
        if router {
            if route
                .replace((candidate.path, shapes::router(text)?))
                .is_some()
            {
                return None;
            }
            hashes.insert(ROUTE, hash(&bytes));
        } else {
            if image
                .replace((candidate.path, shapes::image(text)?))
                .is_some()
            {
                return None;
            }
            hashes.insert(IMAGE, hash(&bytes));
        }
    }
    let (route, location) = route?;
    let (image, helper) = if needs_image {
        let (path, helper) = image?;
        (Some(path), Some(helper))
    } else {
        (None, None)
    };
    let layout = Layout {
        version: version.into(),
        entry,
        route,
        image,
        runtime,
        runtime_hash: hash(&runtime_bytes),
        native_manifest,
        observed_image,
        host: handler,
        location,
        helper,
    };
    let spec = Spec {
        hashes,
        profile: profiles::DECEMBER_15,
        layout: Some(layout),
    };
    if existing {
        lifecycle::manifest(backup, &spec).ok()?;
        lifecycle::validate_originals(backup, &spec).ok()?;
    }
    Some(spec)
}
