//! Accept repackaged Rspack builds by contract, then pin the actual bytes.
//! Never execute upstream JavaScript or use manifest paths as filesystem input.
use super::*;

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
}

fn host_matches(host: &str) -> bool {
    const REGISTER: &str = "this.workerBusMessageHandler.registerWebview(r);";
    const RECEIVE: &str = r#"let a=r.onDidReceiveMessage(l=>{if(s.markMessageReceived(),l.type==="chunked-message-ack")"#;
    const ACK: &str = r#".safeParse(l);if(!u.success)return;this.chunkedMessageSender.acknowledge(r,u.data.transferId,u.data.sequence);return}if(l.type==="ready")"#;
    let prefix = format!("{REGISTER}{RECEIVE}{{let u=");
    let Some((_, rest)) = host.split_once(&prefix) else {
        return false;
    };
    let Some((parser, _)) = rest.split_once(ACK) else {
        return false;
    };
    !host.contains("codexDecision")
        && !host.contains("codex-decision")
        && host.matches(RECEIVE).count() == 1
        && (1..=16).contains(&parser.len())
        && !parser.as_bytes()[0].is_ascii_digit()
        && parser
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_$".contains(&b))
}

fn router(text: &str) -> Option<profiles::Profile> {
    if text.contains("codexDecision") || text.contains("codex-decision") {
        return None;
    }
    let mut found = None;
    for (profile, react) in [(profiles::DECEMBER_15, "c"), (profiles::DECEMBER_9, "u")] {
        let context = format!("function tg(){{return null!={react}.useContext(th)}}{}var tb=\"You should call navigate() in a React.useEffect(), not when your component is first rendered.\";", profile.route_anchor);
        if text.contains(profile.route_anchor) {
            if found.is_some()
                || !text.contains(&context)
                || text.matches(profile.route_anchor).count() != 1
            {
                return None;
            }
            found = Some(profile);
        }
    }
    found
}

fn image_helper(text: &str) -> Option<&'static str> {
    let mut anchors = [
        profiles::DECEMBER_9,
        profiles::DECEMBER_15,
        profiles::DECEMBER_18,
    ]
    .into_iter()
    .map(|p| p.image_anchor)
    .filter(|anchor| text.contains(anchor));
    let anchor = anchors.next()?;
    (anchors.next().is_none()
        && text.matches(anchor).count() == 1
        && text
            .split_once(anchor)?
            .1
            .find("Failed to inline local image")
            .is_some_and(|offset| offset < 512))
    .then_some(anchor)
}

pub(super) fn discover(
    version: &str,
    root: &Path,
    backup: &Path,
    image_bridge: bool,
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
    if !host_matches(as_text(&host).ok()?) {
        return None;
    }
    let index = exact(source, INDEX).ok()?;
    let (entry, runtime) = rspack::scripts(as_text(&index).ok()?)?;
    locking::reject_links(&backup.join("manifest.json")).ok()?;
    let runtime_bytes = exact(root, &runtime).ok()?;
    let chunks = rspack::chunks(as_text(&runtime_bytes).ok()?)?;
    let mut hashes = BTreeMap::from([(HOST, hash(&host)), (INDEX, hash(&index))]);

    // A native host does not need the image helper. Keep an existing rollback
    // usable across a change of backend, including an explicit restore.
    let needs_image = if existing {
        let manifest = crate::read_json(&backup.join("manifest.json"), 32_000).ok()?;
        manifest["layout"]["image"].is_string()
    } else {
        image_bridge
    };
    let mut route = None;
    let mut image = None;
    for candidate in rspack::candidates(source, &chunks, needs_image)? {
        let bytes = exact(source, &candidate.path).ok()?;
        let text = as_text(&bytes).ok()?;
        if candidate.router {
            if let Some(profile) = router(text) {
                if !candidate.matches(text)
                    || route.replace((candidate.path.clone(), profile)).is_some()
                {
                    return None;
                }
                hashes.insert(ROUTE, hash(&bytes));
            }
        }
        if candidate.image {
            if let Some(anchor) = image_helper(text) {
                if !candidate.matches(text) || image.replace((candidate.path, anchor)).is_some() {
                    return None;
                }
                hashes.insert(IMAGE, hash(&bytes));
            }
        }
    }
    let (route, mut profile) = route?;
    let image = if needs_image {
        let (path, anchor) = image?;
        if path == route {
            return None;
        }
        profile.image_anchor = anchor;
        Some(path)
    } else {
        None
    };
    let layout = Layout {
        version: version.into(),
        entry,
        route,
        image,
        runtime,
        runtime_hash: hash(&runtime_bytes),
    };
    let spec = Spec {
        hashes,
        profile,
        layout: Some(layout),
    };
    if existing {
        lifecycle::manifest(backup, &spec).ok()?;
        lifecycle::validate_originals(backup, &spec).ok()?;
    }
    Some(spec)
}
