use super::*;

#[path = "repacked_tests.rs"]
mod repacked;

const VERSION: &str = "27.102.12345";
const RUNTIME: &str = "webview/assets/100.abcdeabcde.js";
const ROUTER: &str = "webview/assets/async/998821.cdefabcdef.js";
const IMAGE_FILE: &str = "webview/assets/async/386956.000000abcd.js";
const HOST_BODY: &str = r#"this.workerBusMessageHandler.registerWebview(r);let a=r.onDidReceiveMessage(l=>{if(s.markMessageReceived(),l.type==="chunked-message-ack"){let u=newParser.safeParse(l);if(!u.success)return;this.chunkedMessageSender.acknowledge(r,u.data.transferId,u.data.sequence);return}if(l.type==="ready")"#;
const HTML: &str = r#"<!-- PROD_CSP_TAG_HERE --><body><div id="root"></div><script type="module" src="./assets/111.999999ffff.js"></script><script type="module" src="./assets/100.abcdeabcde.js"></script></body></html>"#;
const MAP: &str = r#"var r={},install=m=>{var esm=m.__rspack_esm_ids,modules=m.__webpack_modules__;return modules};
r.u=e=>"async/"+e+"."+{998821:"cdefabcdef"}[e]+".js";r.load=t=>import("./"+r.u(t)).then(install)"#;

struct Fixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
    backup: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("host");
        let backup = temp.path().join("rollback");
        fs::create_dir_all(root.join("out")).unwrap();
        fs::create_dir_all(root.join("webview/assets/async")).unwrap();
        let f = Self {
            _temp: temp,
            root,
            backup,
        };
        let package = json!({"name":"chatgpt","publisher":"openai","version":VERSION,"main":"./out/extension.js"});
        f.write("package.json", &package.to_string());
        f.write(HOST, &format!("// unrelated update\n{HOST_BODY}"));
        f.write(INDEX, HTML);
        f.write("webview/assets/111.999999ffff.js", "export const entry=1;");
        f.write(RUNTIME, MAP);
        f.write(ROUTER, &Self::route("998821"));
        f
    }
    fn route(id: &str) -> String {
        format!("export const __rspack_esm_ids=[{id}];export const __webpack_modules__={{function tg(){{return null!=c.useContext(th)}}{}var tb=\"You should call navigate() in a React.useEffect(), not when your component is first rendered.\";{}", profiles::DECEMBER_15.route_anchor," ".repeat(91000))
    }
    fn write(&self, path: &str, data: &str) {
        fs::write(self.root.join(path), data).unwrap();
    }
    fn select(&self) -> Option<Spec> {
        discover(VERSION, &self.root, &self.backup, false)
    }
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn native() -> bridge::Bridges {
    bridge::Bridges {
        image: String::new(),
        marketplace: String::new(),
    }
}

#[test]
fn accepts_new_entry_hash_parser_and_router_id_then_recovers_and_restores() {
    let f = Fixture::new();
    let spec = f.select().unwrap();
    assert_eq!(spec.version(), VERSION);
    assert_eq!(spec.physical(ROUTE), ROUTER);
    assert!(!spec.paths().contains(&IMAGE));
    let before = lifecycle::originals(&f.root, &spec).unwrap();
    let status = || status::read(&repo(), &f.root, &f.backup, &f.select().unwrap(), &native());
    assert_eq!(status().unwrap(), "unpatched");
    lifecycle::apply(&repo(), &f.root, &f.backup, &spec, &native()).unwrap();
    assert_eq!(status().unwrap(), "ready");
    assert!(fs::read_to_string(f.root.join(INDEX))
        .unwrap()
        .contains("decision-settings.js\"></script>\n<script type=\"module\" src=\"./assets/111."));
    let manifest = exact(&f.backup, "manifest.json").unwrap();
    f.write(INDEX, HTML);
    fs::remove_file(f.root.join(CONTROL)).unwrap();
    assert_eq!(status().unwrap(), "outdated");
    lifecycle::update(&repo(), &f.root, &f.backup, &f.select().unwrap(), &native()).unwrap();
    assert_eq!(status().unwrap(), "ready");
    assert_eq!(exact(&f.backup, "manifest.json").unwrap(), manifest);
    lifecycle::restore(&f.root, &f.backup, &f.select().unwrap()).unwrap();
    assert_eq!(lifecycle::originals(&f.root, &spec).unwrap(), before);
    assert_eq!(status().unwrap(), "unpatched");
}

#[test]
fn refuses_other_extensions_invalid_paths_partial_and_ambiguous_bundles() {
    let f = Fixture::new();
    for (path, bad) in [
        ("package.json", "{}".into()),
        (HOST, format!("{HOST_BODY}{HOST_BODY}")),
        (HOST, HOST_BODY.replace("acknowledge", "reject")),
        (HOST, format!("codexDecisionSourceId;{HOST_BODY}")),
        (INDEX, HTML.replace("100.", "../100.")),
        (INDEX, HTML.replace("111.", "100.")),
        (INDEX, HTML.replace("<!-- PROD_CSP_TAG_HERE -->", "")),
        (RUNTIME, MAP.replace("cdefabcdef", "1234567890")),
        (RUNTIME, format!("{MAP},{MAP}")),
        (ROUTER, Fixture::route("1234")),
        (
            ROUTER,
            Fixture::route("998821").replace("null!=c", "null!=z"),
        ),
        (
            ROUTER,
            format!(
                "{}{}",
                Fixture::route("998821"),
                profiles::DECEMBER_15.route_anchor
            ),
        ),
    ] {
        let original = exact(&f.root, path).unwrap();
        f.write(path, &bad);
        assert!(f.select().is_none(), "unexpected match for {path}");
        fs::write(f.root.join(path), original).unwrap();
    }
    f.write(
        "webview/assets/async/253394.1234567890.js",
        &Fixture::route("253394"),
    );
    f.write(
        RUNTIME,
        &MAP.replace("{998821:", r#"{253394:"1234567890",998821:"#),
    );
    assert!(f.select().is_none());
    assert!(!f.backup.exists() && !f.root.join(CONTROL).exists());
}

#[test]
fn rejects_changes_after_discovery_and_never_relearns_tampered_files() {
    let f = Fixture::new();
    let spec = f.select().unwrap();
    f.write(HOST, HOST_BODY);
    assert!(lifecycle::apply(&repo(), &f.root, &f.backup, &spec, &native()).is_err());
    assert!(!f.backup.exists());
    lifecycle::apply(&repo(), &f.root, &f.backup, &f.select().unwrap(), &native()).unwrap();
    f.write(HOST, &format!("new preamble;{HOST_BODY}"));
    assert!(
        lifecycle::update(&repo(), &f.root, &f.backup, &f.select().unwrap(), &native()).is_err()
    );
    f.write(RUNTIME, &format!("{MAP};"));
    assert!(f.select().is_none());
    f.write(RUNTIME, MAP);
    let mut metadata = lifecycle::manifest(&f.backup, &f.select().unwrap()).unwrap();
    metadata["patched"].as_object_mut().unwrap().remove(ROUTER);
    let manifest = f.backup.join("manifest.json");
    let original = fs::read(&manifest).unwrap();
    fs::write(&manifest, metadata.to_string()).unwrap();
    assert!(f.select().is_none());
    fs::write(&manifest, original).unwrap();
    fs::write(f.backup.join(HOST), format!("changed;{HOST_BODY}")).unwrap();
    assert!(f.select().is_none());
}

#[test]
fn only_cross_boundary_image_conversion_needs_a_verified_helper() {
    let f = Fixture::new();
    assert!(discover(VERSION, &f.root, &f.backup, true).is_none());
    f.write(
        RUNTIME,
        &MAP.replace("{998821:", r#"{386956:"000000abcd",998821:"#),
    );
    let image=format!("export const __rspack_esm_ids=[386956];export const __webpack_modules__={{{}Failed to inline local image{}",profiles::DECEMBER_18.image_anchor," ".repeat(512));
    f.write(IMAGE_FILE, &image);
    let spec = discover(VERSION, &f.root, &f.backup, true).unwrap();
    let bridges = bridge::Bridges {
        image: "convert();".into(),
        marketplace: String::new(),
    };
    lifecycle::apply(&repo(), &f.root, &f.backup, &spec, &bridges).unwrap();
    assert!(fs::read_to_string(f.root.join(IMAGE_FILE))
        .unwrap()
        .contains("convert();try{"));
    lifecycle::restore(&f.root, &f.backup, &f.select().unwrap()).unwrap();
    assert_eq!(fs::read_to_string(f.root.join(IMAGE_FILE)).unwrap(), image);
}

#[test]
fn image_discovery_skips_large_json_modules_before_budgeting() {
    let f = Fixture::new();
    let mut entries = String::new();
    let json = json!({"value":"x".repeat(4_000_000)});
    for id in 100..126 {
        let path = format!("webview/assets/async/{id}.1234567890.js");
        entries.push_str(&format!("{id}:\"1234567890\","));
        f.write(&path, &format!("export const __rspack_esm_ids=[{id}];export const __webpack_modules__={{xY1a(e){{e.exports=JSON.parse('{json}')}}}};"));
    }
    let runtime = MAP.replace("{998821:", &format!("{{{entries}998821:"));
    f.write(RUNTIME, &runtime);
    let files = rspack::candidates(&f.root, &rspack::chunks(&runtime).unwrap()).unwrap();
    assert_eq!(files.len(), 27);
    let sample = files
        .iter()
        .find(|f| f.path.ends_with("/100.1234567890.js"))
        .unwrap();
    assert!(sample.data_only(&fs::read_to_string(f.root.join(&sample.path)).unwrap()));
    assert_eq!(f.select().unwrap().physical(ROUTE), ROUTER);
}
