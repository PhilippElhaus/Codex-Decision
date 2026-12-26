//! Apply a verified adaptive layout without rewriting upstream names.
use super::*;

fn host(
    source: &str,
    target: &shapes::Host,
    fragment: &str,
    marketplace: &str,
) -> Result<String, String> {
    let (setup, body) = fragment
        .split_once("let a=e.onDidReceiveMessage(u=>{")
        .ok_or("Decision host fragment changed")?;
    let body = body
        .trim_end()
        .strip_suffix(r#"if(s.markMessageReceived(),u.type==="chunked-message-ack")"#)
        .ok_or("Decision host guard changed")?;
    // Capture outer bindings first. The nested aliases cannot shadow either
    // input during initialization, even if the minifier chose e or u.
    let insert = format!("{{const codexDecisionView={},codexDecisionMessage={};{{const e=codexDecisionView,u=codexDecisionMessage;{body}{marketplace}}}}}",target.view,target.message);
    let mut result = source.to_owned();
    result.insert_str(target.body, &insert);
    result.insert_str(target.before, setup);
    Ok(result)
}

fn route(source: &str, target: std::ops::Range<usize>, fragment: &str) -> Result<String, String> {
    let (_, body) = fragment
        .trim_end()
        .split_once(",decisionPath=")
        .ok_or("Decision router fragment changed")?;
    let observe = format!(
        "((decisionLocation)=>{{let decisionPath={body})({})",
        &source[target.clone()]
    );
    let mut result = source.to_owned();
    result.replace_range(target, &observe);
    Ok(result)
}

fn image(source: &str, target: &shapes::Image, bridge: &str) -> String {
    // Rebind references in our own bridge. Quoted WSL paths remain byte-exact.
    let mut cursor = tokens::Tokens::new(bridge);
    let mut guard = String::new();
    let mut start = 0;
    while let Some(token) = cursor.next() {
        if token == "o" {
            guard.push_str(&bridge[start..cursor.end - 1]);
            guard.push_str(&target.variable);
            start = cursor.end;
        }
    }
    guard.push_str(&bridge[start..]);
    let mut result = source.to_owned();
    result.insert_str(target.insert, &guard);
    result
}

pub(in super::super) fn changed<'a>(
    repo: &Path,
    originals: &BTreeMap<&'static str, Vec<u8>>,
    spec: &'a Spec,
    bridges: &bridge::Bridges,
) -> Result<BTreeMap<&'a str, Vec<u8>>, String> {
    let Some(layout) = &spec.layout else {
        return bridge::changed(repo, originals, spec, bridges);
    };
    for &path in spec.paths() {
        if originals
            .get(path)
            .is_none_or(|bytes| hash(bytes) != spec.hash(path))
        {
            return Err(format!("Codex extension file changed: {path}"));
        }
    }
    let control = repo.join("vscode-control");
    let assets = if control.is_dir() {
        control.as_path()
    } else {
        repo
    };
    let mut files = BTreeMap::new();
    let fragment = exact(assets, "patch-assets/host-bridge.jsfrag")?;
    files.insert(
        HOST,
        host(
            as_text(&originals[HOST])?,
            &layout.host,
            as_text(&fragment)?,
            &bridges.marketplace,
        )?
        .into_bytes(),
    );
    let scripts=format!("<script src=\"./assets/decision-control.js\"></script>\n<script src=\"./assets/decision-settings.js\"></script>\n{}",layout.entry);
    files.insert(
        INDEX,
        replace_once(as_text(&originals[INDEX])?, &layout.entry, &scripts)?.into_bytes(),
    );
    let fragment = exact(assets, "patch-assets/route-bridge.jsfrag")?;
    files.insert(
        layout.route.as_str(),
        route(
            as_text(&originals[ROUTE])?,
            layout.location.clone(),
            as_text(&fragment)?,
        )?
        .into_bytes(),
    );
    if let Some(helper) = &layout.helper {
        files.insert(
            spec.physical(IMAGE),
            image(as_text(&originals[IMAGE])?, helper, &bridges.image).into_bytes(),
        );
    } else if !bridges.image.is_empty() {
        return Err("unverified Codex image helper".into());
    }
    files.insert(CONTROL, exact(assets, "webview/decision-control.js")?);
    files.insert(SETTINGS, exact(assets, "webview/decision-settings.js")?);
    files.insert(ICON, exact(assets, "icon.png")?);
    Ok(files)
}
