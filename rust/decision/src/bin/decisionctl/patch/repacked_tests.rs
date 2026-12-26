use super::*;

#[path = "generation_tests.rs"]
mod generation_tests;
#[path = "loader_tests.rs"]
mod loader_tests;

const GRAPH: &str = "webview/assets/runtime-modern_95.mjs";
const MODULE: &str = "webview/assets/async/router-adapter_U7.mjs";
const EXTRA: &str = "webview/assets/async/422-8675aaafaa99.js";
const MENU: &str = "webview/assets/async/944-ead0beef.js";
const ENTRY: &str = r#"<!-- PROD_CSP_TAG_HERE --><body><div id = 'root'></div>
 <script crossorigin='anonymous' src="./assets/runtime-modern_95.mjs" type = 'module'></script>
 <script type="module" src="./assets/111.999999ffff.js" defer></script></body></html>"#;
const RUNTIME_SOURCE: &str = r#"const bundle = {};
function register(x) {
 const ids = x.__rspack_esm_ids, modules = x.__webpack_modules__;
 return {ids, modules};
}
const table = { '844' : 'async/router-adapter_U7.mjs', 422 : "async/422-8675aaafaa99.js", 944 : "async/944-ead0beef.js" };
bundle.u = (key) => table[key];
bundle.load = key => import("./" + bundle.u(key)).then(register);
export const load = bundle.load;"#;
const HANDLER: &str = r#"this.workerBusMessageHandler . registerWebview(u);
 const subscription = u.onDidReceiveMessage((e) => {
 if (meter.markMessageReceived(), e.type === 'chunked-message-ack') {
   const parsed = validator.safeParse(e);
   if (!parsed.success) return;
   this.chunkedMessageSender.acknowledge(u, parsed.data.transferId, parsed.data.sequence); return;
 }
 if (e.type === 'ready') nativeReady(e);
});"#;
const ROUTE_SOURCE: &str = r#"/*! upstream */
export const __rspack_esm_ids = [844]; export const __webpack_modules__ = { route() {
function inRouter () { return null != UI.useContext ( location$ ); }
function where () { return validate( inRouter(), 'useLocation() may be used only in the context of a <Router> component.' ),
    UI . useContext ( location$ ) . location; }
const warn = "You should call navigate() in a React.useEffect(), not when your component is first rendered.";
}}"#;
const HELPER: &str = r#"export const __rspack_esm_ids=[422];export const __webpack_modules__={ async image(){
 let local = files.normalize(input); if (local == null) return null;
 try { const reply = await api.fetchQuery(load({path:local, hostId:h, conversationId:c, environmentId:env}, extra));
 } catch { log("Failed to inline local image"); }
}}"#;

fn repacked() -> Fixture {
    let f = Fixture::new();
    f.write(HOST, HANDLER);
    f.write(INDEX, ENTRY);
    f.write(GRAPH, RUNTIME_SOURCE);
    f.write(MODULE, ROUTE_SOURCE);
    f.write(
        EXTRA,
        "export const __rspack_esm_ids=[422];export const __webpack_modules__={};",
    );
    // Keep the older runtime and route on disk. Neither belongs to the graph.
    f.write(MENU, "export const __rspack_esm_ids=[944];export const __webpack_modules__={}; // recent-tasks-search");
    f
}

#[test]
fn repacked_assets_keep_the_host_receiver_router_and_unrelated_peer_bytes() {
    for peer_first in [true, false] {
        let f = repacked();
        let peer = "// recent-tasks-search switch fixture";
        if peer_first {
            f.write(MENU, peer);
        }
        let spec = f.select().unwrap();
        assert_eq!(spec.physical(ROUTE), MODULE);
        let before = lifecycle::originals(&f.root, &spec).unwrap();
        lifecycle::apply(&repo(), &f.root, &f.backup, &spec, &native()).unwrap();
        if !peer_first {
            f.write(MENU, peer);
        }
        let read = |file: &str| fs::read_to_string(f.root.join(file)).unwrap();
        let patched = read(HOST);
        assert!(patched.contains("codexDecisionView=u,codexDecisionMessage=e;"));
        assert!(patched.contains(HANDLER.split_once("=> {").unwrap().1));
        assert!(read(MODULE).contains(")(UI . useContext ( location$ ) . location)"));
        assert!(read(INDEX).find("decision-control.js") < read(INDEX).find("runtime-modern"));
        assert_eq!(read(MENU), peer);
        lifecycle::update(&repo(), &f.root, &f.backup, &f.select().unwrap(), &native()).unwrap();
        assert_eq!(patched, read(HOST));
        // A replaced peer chunk remains independent in either restore order.
        if peer_first {
            f.write(MENU, "original menu");
        }
        lifecycle::restore(&f.root, &f.backup, &f.select().unwrap()).unwrap();
        assert_eq!(read(MENU), if peer_first { "original menu" } else { peer });
        assert_eq!(lifecycle::originals(&f.root, &spec).unwrap(), before);
    }
}

#[test]
fn repacked_cross_boundary_image_helper_preserves_route_fields_and_paths() {
    let f = repacked();
    assert!(discover(VERSION, &f.root, &f.backup, true).is_none());
    f.write(EXTRA, HELPER);
    let native_spec = f.select().unwrap();
    assert!(!native_spec.paths().contains(&IMAGE));
    let spec = discover(VERSION, &f.root, &f.backup, true).unwrap();
    let bridges = bridge::Bridges {
        image: bridge::image_bridge("/home/o.test", r"\\wsl.localhost\Ubuntu").unwrap(),
        marketplace: "/* marketplace */".into(),
    };
    lifecycle::apply(&repo(), &f.root, &f.backup, &spec, &bridges).unwrap();
    let result = fs::read_to_string(f.root.join(EXTRA)).unwrap();
    assert!(result.contains(r#"if(local.startsWith("/home/o.test/plugins/codex-decision/")"#));
    assert!(result.contains(HELPER.split_once("try").unwrap().1));
    lifecycle::restore(&f.root, &f.backup, &f.select().unwrap()).unwrap();
    assert_eq!(fs::read_to_string(f.root.join(EXTRA)).unwrap(), HELPER);
    let other = repacked();
    for changed in [
        HELPER.replace("environmentId", "otherId"),
        HELPER.replace("let local", "const local"),
    ] {
        other.write(EXTRA, &changed);
        assert!(discover(VERSION, &other.root, &other.backup, true).is_none());
        assert!(other.select().is_some());
        assert_eq!(exact(&other.root, EXTRA).unwrap(), changed.as_bytes());
        assert!(!other.backup.exists());
    }
}

#[test]
fn ambiguous_graph_and_changed_semantics_preserve_native_assets() {
    let f = repacked();
    let other_script = "webview/assets/111.999999ffff.js";
    for (file, value) in [
        (other_script, RUNTIME_SOURCE.to_owned()),
        (
            INDEX,
            ENTRY.replace("runtime-modern_95", "../runtime-modern_95"),
        ),
        (
            INDEX,
            ENTRY.replace("type = 'module'", "type='module' src='assets/other.js'"),
        ),
        (
            INDEX,
            ENTRY.replace("./assets/111", "https://example.test/111"),
        ),
        (GRAPH, RUNTIME_SOURCE.replace("844", "845")),
        (GRAPH, RUNTIME_SOURCE.replace("async/router", "../router")),
        (GRAPH, format!("/* {RUNTIME_SOURCE} */")),
        (HOST, HANDLER.replace("safeParse(e)", "safeParse(u)")),
        (HOST, HANDLER.replace("acknowledge(u", "acknowledge(e")),
        (
            HOST,
            HANDLER.replace("parsed.data.sequence", "parsed.data.seq"),
        ),
        (HOST, format!("/*{HANDLER}*/")),
        (HOST, format!("{HANDLER}{HANDLER}")),
        (MODULE, ROUTE_SOURCE.replace("inRouter(),", "different(),")),
        (MODULE, ROUTE_SOURCE.replace(" . location;", " . history;")),
        (MODULE, format!("{ROUTE_SOURCE} // recent-tasks-search")),
        (MODULE, format!("{ROUTE_SOURCE}{ROUTE_SOURCE}")),
    ] {
        let original = exact(&f.root, file).unwrap();
        f.write(file, &value);
        assert!(f.select().is_none(), "unexpected match for {file}: {value}");
        assert_eq!(exact(&f.root, file).unwrap(), value.as_bytes());
        assert!(!f.backup.exists() && !f.root.join(CONTROL).exists());
        fs::write(f.root.join(file), original).unwrap();
    }
}

#[test]
fn partial_refresh_and_partial_restore_can_resume_without_losing_the_original() {
    let f = repacked();
    let spec = f.select().unwrap();
    let before = lifecycle::originals(&f.root, &spec).unwrap();
    lifecycle::apply(&repo(), &f.root, &f.backup, &spec, &native()).unwrap();
    let upgrade = bridge::Bridges {
        marketplace: "/* updated policy */".into(),
        image: String::new(),
    };
    let new_files = changed(&repo(), &before, &spec, &upgrade).unwrap();
    // Simulate interruption after changing the host but before manifest commit.
    fs::write(f.root.join(HOST), &new_files[HOST]).unwrap();
    let state = || status::read(&repo(), &f.root, &f.backup, &f.select().unwrap(), &upgrade);
    assert_eq!(state().unwrap(), "outdated");
    lifecycle::update(&repo(), &f.root, &f.backup, &f.select().unwrap(), &upgrade).unwrap();
    assert_eq!(state().unwrap(), "ready");
    fs::write(f.root.join(HOST), &before[HOST]).unwrap();
    fs::remove_file(f.root.join(CONTROL)).unwrap();
    assert_eq!(state().unwrap(), "outdated");
    lifecycle::restore(&f.root, &f.backup, &f.select().unwrap()).unwrap();
    assert_eq!(state().unwrap(), "unpatched");
    assert_eq!(lifecycle::originals(&f.root, &spec).unwrap(), before);
}

#[test]
fn stopped_first_apply_retains_a_verified_manifest_for_recovery() {
    let f = repacked();
    let spec = f.select().unwrap();
    let before = lifecycle::originals(&f.root, &spec).unwrap();
    let obstacle = format!("{SETTINGS}.decision-temporary");
    f.write(&obstacle, "other operation");
    assert!(lifecycle::apply(&repo(), &f.root, &f.backup, &spec, &native()).is_err());
    assert_eq!(lifecycle::originals(&f.root, &spec).unwrap(), before);
    assert_eq!(exact(&f.root, &obstacle).unwrap(), b"other operation");
    assert!(!f.root.join(CONTROL).exists());
    lifecycle::manifest(&f.backup, &spec).unwrap();
    fs::remove_file(f.root.join(&obstacle)).unwrap();
    // A hard stop after only one completed write has the same receipt.
    let intended = changed(&repo(), &before, &spec, &native()).unwrap();
    fs::write(f.root.join(HOST), &intended[HOST]).unwrap();
    assert_eq!(
        status::read(&repo(), &f.root, &f.backup, &f.select().unwrap(), &native()).unwrap(),
        "outdated"
    );
    lifecycle::update(&repo(), &f.root, &f.backup, &f.select().unwrap(), &native()).unwrap();
    lifecycle::restore(&f.root, &f.backup, &f.select().unwrap()).unwrap();
    assert_eq!(lifecycle::originals(&f.root, &spec).unwrap(), before);
}

#[test]
fn generated_javascript_preserves_native_receivers_context_and_routing() {
    use std::{io::Write, process::Stdio};
    let f = repacked();
    f.write(EXTRA, HELPER);
    let spec = discover(VERSION, &f.root, &f.backup, true).unwrap();
    let bridges = bridge::Bridges {
        image: bridge::image_bridge("/home/o.test", r"\\wsl.localhost\Ubuntu").unwrap(),
        marketplace: String::new(),
    };
    let files = changed(
        &repo(),
        &lifecycle::originals(&f.root, &spec).unwrap(),
        &spec,
        &bridges,
    )
    .unwrap();
    let data = json!({"host":as_text(&files[HOST]).unwrap(),"route":as_text(&files[MODULE]).unwrap(),
        "image":as_text(&files[EXTRA]).unwrap()});
    let mut child = Command::new("node")
        .arg(repo().join("tests/support/adaptive-bridge.cjs"))
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(data.to_string().as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn conflicting_peer_edits_stop_update_and_restore_before_any_write() {
    let f = repacked();
    let spec = f.select().unwrap();
    lifecycle::apply(&repo(), &f.root, &f.backup, &spec, &native()).unwrap();
    let host = exact(&f.root, HOST).unwrap();
    let backup = exact(&f.backup, MODULE).unwrap();
    f.write(MODULE, "independent edit");
    assert!(lifecycle::update(&repo(), &f.root, &f.backup, &spec, &native()).is_err());
    assert!(lifecycle::restore(&f.root, &f.backup, &spec).is_err());
    assert_eq!(exact(&f.root, HOST).unwrap(), host);
    assert_eq!(exact(&f.root, MODULE).unwrap(), b"independent edit");
    assert_eq!(exact(&f.backup, MODULE).unwrap(), backup);
}
