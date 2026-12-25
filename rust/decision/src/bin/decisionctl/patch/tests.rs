use super::bridge::{image_bridge, marketplace_bridge, Bridges};
use super::lifecycle::{apply, restore, update};
use super::*;
use std::io::Write;
use std::process::{Output, Stdio};

fn run_node(script: &str) -> Output {
    // Keep multiline JavaScript out of the platform shell's argument parser.
    let mut child = Command::new("node")
        .args(["--input-type=commonjs", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn pinned_patch_applies_updates_rejects_tampering_and_restores() {
    for version in profiles::VERSIONS {
        patch_cycle(Spec::production(version).unwrap().profile);
    }
}

fn patch_cycle(profile: profiles::Profile) {
    let bridges = fixture_bridges();
    let directory = tempfile::tempdir().unwrap();
    let root = directory
        .path()
        .join(format!("openai.chatgpt-{}", profile.version));
    let backup = directory.path().join("rollback");
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let host = exact(&repo, "vscode-control/patch-assets/host-bridge.jsfrag").unwrap();
    let (host_anchor, _) =
        profiles::host_fragment(as_text(&host).unwrap().to_owned(), profile).unwrap();
    let source = BTreeMap::from([
        (HOST, format!("prefix {host_anchor} suffix").into_bytes()),
        (
            INDEX,
            format!("<html>{}</html>", profile.index_anchor).into_bytes(),
        ),
        (
            IMAGE,
            format!("prefix {} suffix", profile.image_anchor).into_bytes(),
        ),
        (
            ROUTE,
            format!("prefix {} suffix", profile.route_anchor).into_bytes(),
        ),
    ]);
    let spec = Spec::new(
        source
            .iter()
            .map(|(path, bytes)| (*path, hash(bytes)))
            .collect(),
        profile,
    );
    for (path, bytes) in &source {
        let target = root.join(spec.physical(path));
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, bytes).unwrap();
    }
    apply(&repo, &root, &backup, &spec, &bridges).unwrap();
    let first = exact(&backup, "manifest.json").unwrap();
    assert!(as_text(&exact(&root, HOST).unwrap())
        .unwrap()
        .contains("codexDecision.bridge"));
    assert!(as_text(&exact(&root, spec.physical(ROUTE)).unwrap())
        .unwrap()
        .contains("codexDecisionSessionId"));
    assert_eq!(
        exact(&root, CONTROL).unwrap(),
        exact(&repo, "vscode-control/webview/decision-control.js").unwrap()
    );
    update(&repo, &root, &backup, &spec, &bridges).unwrap();
    assert_eq!(first, exact(&backup, "manifest.json").unwrap());
    let host = root.join(HOST);
    fs::write(&host, "tampered").unwrap();
    assert!(update(&repo, &root, &backup, &spec, &bridges).is_err());
    fs::write(
        &host,
        changed(&repo, &source, &spec, &bridges).unwrap()[HOST].as_slice(),
    )
    .unwrap();
    restore(&root, &backup, &spec).unwrap();
    for (path, bytes) in &source {
        assert_eq!(exact(&root, spec.physical(path)).unwrap(), *bytes);
    }
    for asset in [CONTROL, SETTINGS, ICON] {
        assert!(!root.join(asset).exists());
    }
}

#[test]
fn bridge_source_keeps_settings_actions_and_exact_router_route() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let host = as_text(&exact(&repo, "vscode-control/patch-assets/host-bridge.jsfrag").unwrap())
        .unwrap()
        .to_owned();
    let route = as_text(&exact(&repo, "vscode-control/patch-assets/route-bridge.jsfrag").unwrap())
        .unwrap()
        .to_owned();
    assert!(
        host.contains("settingsRead")
            && host.contains("settingsSave")
            && host.contains("settingsTest")
    );
    assert!(host.contains("relevancePolicy:u.relevancePolicy"));
    assert!(host.contains("provider:u.provider") && host.contains("\"openProvider\""));
    assert!(
        !host.contains("feature:u.feature") && !host.contains("searchRelevance:u.searchRelevance")
    );
    assert!(route.contains("hotkey-window") && route.contains("codexDecisionSessionId"));
    assert_eq!(host.matches("if(s.markMessageReceived()").count(), 1);
}

#[test]
fn bridge_fragments_publish_routes_and_validate_settings_messages() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let route = as_text(&exact(&repo, "vscode-control/patch-assets/route-bridge.jsfrag").unwrap())
        .unwrap()
        .to_owned();
    let host = as_text(&exact(&repo, "vscode-control/patch-assets/host-bridge.jsfrag").unwrap())
        .unwrap()
        .to_owned();
    for &version in profiles::VERSIONS {
        let fragment =
            profiles::route_fragment(route.clone(), Spec::production(version).unwrap().profile);
        for (pathname, kind, session) in [
            ("/local/thread-one", "local", Some("thread-one")),
            (
                "/hotkey-window/thread/thread-two",
                "local",
                Some("thread-two"),
            ),
            ("/remote/remote-task", "remote", None),
            ("/settings", "none", None),
        ] {
            let bindings = if version == VERSION {
                "let ZK={},TK={useContext:()=>({location:{pathname}})},WG=()=>{},_K=()=>true;"
            } else if version == "26.1111.21308" {
                "let AY={},iY={useContext:()=>({location:{pathname}})},xJ=()=>{},JJ=()=>true;"
            } else if version == "26.1117.31558" {
                "let rY={},AJ={useContext:()=>({location:{pathname}})},qq=()=>{},bJ=()=>true;"
            } else if matches!(
                version,
                "26.1215.22330" | "26.1215.41732" | "26.1215.61830" | "26.1218.51550"
            ) {
                "let th={},c={useContext:()=>({location:{pathname}})},R=()=>{},tg=()=>true;"
            } else if version == "26.1209.32027" {
                "let th={},u={useContext:()=>({location:{pathname}})},w=()=>{},tg=()=>true;"
            } else if version == "26.1123.101703" {
                "let dY={},RJ={useContext:()=>({location:{pathname}})},tJ=()=>{},OJ=()=>true;"
            } else if ["26.1021.22027", "26.51021.22027"].contains(&version) {
                "let ai={},K={useContext:()=>({location:{pathname}})},c=()=>{},Dt=()=>true;"
            } else if version == "26.1002.51308" {
                "let CK={},ZG={useContext:()=>({location:{pathname}})},hG=()=>{},HG=()=>true;"
            } else if version == "26.1007.21434" {
                "let wJ={},Qq={useContext:()=>({location:{pathname}})},gq=()=>{},Uq=()=>true;"
            } else if version == "26.930.21537" {
                "let TK={},$G={useContext:()=>({location:{pathname}})},vG=()=>{},GG=()=>true;"
            } else if ["26.930.51102", "26.930.61225"].contains(&version) {
                "let Fq={},lq={useContext:()=>({location:{pathname}})},OK=()=>{},tq=()=>true;"
            } else {
                "let DK={},tK={useContext:()=>({location:{pathname}})},bG=()=>{},qG=()=>true;"
            };
            let function = match version {
                VERSION => "vK",
                "26.930.21537" => "KG",
                "26.1002.51308" => "UG",
                "26.1007.21434" => "Wq",
                "26.1021.22027" | "26.51021.22027" => "W",
                "26.1111.21308" => "YJ",
                "26.1117.31558" => "xJ",
                "26.1123.101703" => "kJ",
                "26.1209.32027" | "26.1215.22330" | "26.1215.41732" | "26.1215.61830"
                | "26.1218.51550" => "ty",
                "26.930.51102" | "26.930.61225" => "nq",
                _ => "JG",
            };
            let script = format!("let window={{dispatchEvent:()=>{{}}}};let document={{documentElement:{{dataset:{{codexDecisionSessionId:'stale'}}}}}};let pathname={};{bindings}{fragment}{function}();process.stdout.write(JSON.stringify(document.documentElement.dataset));", json!(pathname));
            let output = run_node(&script);
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let result: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
                panic!("route for Codex {version} returned invalid JSON: {error}")
            });
            assert_eq!(result["codexDecisionRouteKind"], kind);
            assert_eq!(result["codexDecisionSessionId"].as_str(), session);
        }
    }
    for limit in [50, 0] {
        let message = json!({"type":"codex-decision","action":"settingsSave","key":"","provider":"typesafe",
                "mode":"replace","relevancePolicy":{"omit_min":95,"exact_max":5},
                "logLimitMb":limit,"neverDeleteLogs":false,"choiceGateEnabled":true,
                "viewId":"first-route","sourceId":"first-renderer","visible":true,
                "focused":false,"sessionId":"restored-thread","expectsLocalSession":true});
        let script = format!("let captured=[],handler=null,identities=0;let e={{onDidReceiveMessage(f){{handler=f;return {{}}}},postMessage(){{}}}},require=name=>{{if(name==='node:crypto')return {{randomUUID(){{identities++;return 'canonical-host-source'}}}};if(name==='vscode')return {{commands:{{executeCommand(_,payload){{captured.push(payload);return Promise.resolve({{}})}}}}}};throw Error('unexpected module: '+name)}},s={{markMessageReceived(){{}}}};{host}{{}} }});let message={message};handler(message);handler({{...message,viewId:'reloaded-route',sourceId:'new-renderer'}});setTimeout(()=>process.stdout.write(JSON.stringify({{captured,identities}})),0);");
        let output = run_node(&script);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            result["identities"], 1,
            "one host identity survives renderer reloads"
        );
        let captured = result["captured"].as_array().unwrap();
        if limit > 0 {
            assert_eq!(captured.len(), 2);
            for payload in captured {
                assert_eq!(payload["logLimitMb"], limit);
                assert_eq!(payload["relevancePolicy"]["omit_min"], 95);
                assert_eq!(payload["neverDeleteLogs"], false);
                assert_eq!(payload["mode"], "replace");
                assert_eq!(payload["provider"], "typesafe");
                assert_eq!(payload["sourceId"], "canonical-host-source");
                assert_eq!(payload["visible"], true);
                assert_eq!(payload["focused"], false);
                assert_eq!(payload["sessionId"], "restored-thread");
                assert_eq!(payload["expectsLocalSession"], true);
            }
            assert_eq!(captured[0]["viewId"], "first-route");
            assert_eq!(captured[1]["viewId"], "reloaded-route");
        } else {
            assert!(
                captured.is_empty(),
                "invalid storage limits never reach the extension"
            );
        }
    }
}

#[test]
fn host_bridges_reply_to_the_bound_webview() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let bytes = exact(&repo, "vscode-control/patch-assets/host-bridge.jsfrag").unwrap();
    for (version, receiver) in [
        ("26.1117.31558", "t"),
        ("26.1123.101703", "t"),
        ("26.1209.32027", "r"),
        ("26.1215.22330", "r"),
        ("26.1215.41732", "r"),
        ("26.1215.61830", "r"),
        ("26.1218.51550", "r"),
    ] {
        let profile = Spec::production(version).unwrap().profile;
        let (_, host) =
            profiles::host_fragment(as_text(&bytes).unwrap().to_owned(), profile).unwrap();
        let script = format!(
            r#"
let parentMessages = 0, receive;
const {receiver} = {{ onDidReceiveMessage(fn) {{ receive = fn; }}, postMessage(reply) {{ replies.push(reply); }} }};
const s = {{ markMessageReceived() {{ parentMessages++; }} }};
const replies = [];
const originalRequire = require;
require = name => name === 'vscode' ? {{ commands: {{ executeCommand: () => ({{ enabled: true }}) }} }} : originalRequire(name);
{host} {{}} }});
receive({{ type: 'chunked-message-ack' }});
receive({{ type: 'codex-decision', action: 'status', id: 'request' }});
setImmediate(() => {{
  const assert = originalRequire('node:assert/strict');
  assert.equal(parentMessages, 1);
  assert.deepEqual(replies, [{{ type: 'codex-decision-reply', id: 'request', status: {{ enabled: true }} }}]);
}});
"#
        );
        let output = run_node(&script);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
#[cfg(unix)]
fn wsl_bridges_rewrite_only_owned_paths() {
    let bridges = fixture_bridges();
    let image = bridges.image;
    let home = "/home/fixture";
    for (incoming, should_rewrite) in [
        (
            format!("{home}/plugins/codex-decision/assets/icon.png"),
            true,
        ),
        (
            format!("{home}/.codex/plugins/cache/personal/codex-chime/1/assets/icon.png"),
            true,
        ),
        (
            format!("{home}/.codex/plugins/cache/codex-decision-integrated/codex-decision/1/assets/icon.png"),
            true,
        ),
        (
            format!("{home}/.local/share/codex-decision/plugins/codex-decision/assets/icon.png"),
            true,
        ),
        (
            format!("{home}/.codex/plugins/cache/codex-decision-integrated/unrelated/1/assets/icon.png"),
            false,
        ),
        ("/tmp/other.png".to_owned(), false),
    ] {
        let script = format!("let o={};{image}process.stdout.write(o);", json!(incoming));
        let output = run_node(&script);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result = String::from_utf8(output.stdout).unwrap();
        assert_eq!(result != incoming, should_rewrite);
    }
    let fragment = bridges.marketplace;
    assert!(!fragment.is_empty());
    let windows = r"\\wsl.localhost\Fixture\home\fixture\.agents\plugins\marketplace.json";
    for (name, should_rewrite) in [
        ("codex-decision", true),
        ("codex-chime", true),
        ("unrelated", false),
    ] {
        let message = json!({"type":"mcp-request","request":{"method":"plugin/read",
                "params":{"marketplacePath":windows,"pluginName":name}}});
        let script = format!(
            "let u={message};{fragment}process.stdout.write(u.request.params.marketplacePath);"
        );
        let output = run_node(&script);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result = String::from_utf8(output.stdout).unwrap();
        assert_eq!(result != windows, should_rewrite);
    }
}

fn fixture_bridges() -> Bridges {
    let marketplace = Path::new("/home/fixture/.agents/plugins/marketplace.json");
    Bridges {
        image: image_bridge("/home/fixture", r"\\wsl.localhost\Fixture\").unwrap(),
        marketplace: marketplace_bridge(
            marketplace,
            br#"{"plugins":[{"name":"codex-decision"},{"name":"codex-chime"},{"name":"unrelated"}]}"#,
            r"\\wsl.localhost\Fixture\home\fixture\.agents\plugins\marketplace.json",
            Some("Fixture"),
        ),
    }
}

#[test]
fn invalid_bridge_paths_never_expand_rewrites() {
    assert!(image_bridge("/home/fixture", r"C:\").is_err());
    assert!(marketplace_bridge(
        Path::new("relative.json"),
        br#"{"plugins":[{"name":"codex-decision"}]}"#,
        r"C:\marketplace.json",
        None
    )
    .is_empty());
    assert!(marketplace_bridge(
        Path::new("/fixture.json"),
        br#"{"plugins":[{"name":"unrelated"}]}"#,
        r"C:\marketplace.json",
        None
    )
    .is_empty());
}

#[test]
#[cfg(unix)]
fn marketplace_alias_accepts_standard_dotted_wsl_distribution_names() {
    let fragment = marketplace_bridge(
        Path::new("/home/fixture/.agents/plugins/marketplace.json"),
        br#"{"plugins":[{"name":"codex-decision"}]}"#,
        r"C:\marketplace.json",
        Some("Ubuntu-24.04"),
    );
    let message = json!({"type":"mcp-request","request":{"method":"plugin/read",
        "params":{"marketplacePath":r"\\wsl.localhost\Ubuntu-24.04\home\fixture\.agents\plugins\marketplace.json",
        "pluginName":"codex-decision"}}});
    let script = format!(
        "let u={message};{fragment}process.stdout.write(u.request.params.marketplacePath);"
    );
    let output = run_node(&script);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "/home/fixture/.agents/plugins/marketplace.json"
    );
}
