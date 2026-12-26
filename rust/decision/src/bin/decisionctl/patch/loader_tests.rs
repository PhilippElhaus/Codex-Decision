use super::*;

#[test]
fn synthetic_import_loads_the_same_renamed_router_as_discovery() {
    let f = repacked();
    let spec = f.select().unwrap();
    assert_eq!(spec.physical(ROUTE), MODULE);
    // Execute only this test's own synthetic ESM graph. The product never
    // evaluates scripts from the installed extension.
    let script = r#"
        import { pathToFileURL } from 'node:url';
        import assert from 'node:assert/strict';
        const { load } = await import(pathToFileURL(process.argv[1]));
        const { ids, modules } = await load(844);
        assert.deepEqual(ids, [844]);
        assert.equal(typeof modules.route, 'function');
    "#;
    for patched in [false, true] {
        if patched {
            lifecycle::apply(&repo(), &f.root, &f.backup, &spec, &native()).unwrap();
        }
        let output = Command::new("node")
            .args(["--input-type=module", "-e", script])
            .arg(f.root.join(GRAPH))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "synthetic ESM load failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    lifecycle::restore(&f.root, &f.backup, &f.select().unwrap()).unwrap();
}

#[test]
fn runtime_changed_after_discovery_cannot_create_a_rollback_or_patch_an_inactive_router() {
    let f = repacked();
    let spec = f.select().unwrap();
    f.write(GRAPH, &RUNTIME_SOURCE.replace("table[key]", "other[key]"));
    assert!(lifecycle::apply(&repo(), &f.root, &f.backup, &spec, &native()).is_err());
    refused(&f);
    assert_eq!(exact(&f.root, MODULE).unwrap(), ROUTE_SOURCE.as_bytes());
}

fn refused(f: &Fixture) {
    let originals =
        [HOST, INDEX, GRAPH, MODULE, EXTRA, MENU, ROUTER].map(|p| exact(&f.root, p).unwrap());
    assert!(f.select().is_none());
    assert!(!f.backup.exists());
    for asset in [CONTROL, SETTINGS, ICON] {
        assert!(!f.root.join(asset).exists());
    }
    assert_eq!(
        originals,
        [HOST, INDEX, GRAPH, MODULE, EXTRA, MENU, ROUTER].map(|p| exact(&f.root, p).unwrap())
    );
}

#[test]
fn inactive_tables_and_unsupported_or_mismatched_imports_never_supply_a_route() {
    let f = repacked();
    for source in [
        RUNTIME_SOURCE.split_once("bundle.u").unwrap().0.to_owned(),
        RUNTIME_SOURCE.replace("table[key]", "unknown[key]"),
        RUNTIME_SOURCE.replace("table[key]", "select(key)"),
        RUNTIME_SOURCE.replace("table[key]", "table[other]"),
        RUNTIME_SOURCE.replace("table[key]", "table[key] || other[key]"),
        RUNTIME_SOURCE.replace("table[key]", "other[key]").replace(
            "bundle.u =",
            "const other={944:'async/944-ead0beef.js'}; bundle.u =",
        ),
        RUNTIME_SOURCE.replace("bundle.u(key)", "unrelated.u(key)"),
        RUNTIME_SOURCE.replace("bundle.u =", "stale.bundle.u ="),
        RUNTIME_SOURCE.replace("bundle.load", "bundle = other; bundle.load"),
        RUNTIME_SOURCE.replace("bundle.load", "bundle[key] = other; bundle.load"),
        RUNTIME_SOURCE.replace("key => import", "bundle => import"),
        RUNTIME_SOURCE.replace("x.__rspack_esm_ids", "y.x.__rspack_esm_ids"),
        RUNTIME_SOURCE.replace("const ids =", "x = other; const ids ="),
        RUNTIME_SOURCE.replace("bundle.u =", "if(false) bundle.u ="),
        RUNTIME_SOURCE
            .replace("bundle.u =", "function stale(){bundle.u =")
            .replace("bundle.load", "} bundle.load"),
        RUNTIME_SOURCE.replace("bundle.u(key)", "other[key]"),
        RUNTIME_SOURCE.replace("bundle.u(key)", "bundle.u(key) + '.missing'"),
        RUNTIME_SOURCE.replace("bundle.load", "bundle.u = x => table[x]; bundle.load"),
        RUNTIME_SOURCE.replace(
            "bundle.load",
            "bundle['u'] = x => 'async/new.js'; bundle.load",
        ),
        RUNTIME_SOURCE.replace("bundle.load", "table[844]='async/new.js'; bundle.load"),
        RUNTIME_SOURCE.replace("register);", "different);"),
        RUNTIME_SOURCE.replace("x.__webpack_modules__", "y.__webpack_modules__"),
        RUNTIME_SOURCE.replace("function register(x)", "function register(y)"),
        RUNTIME_SOURCE.replace("x.__rspack_esm_ids", "'x.__rspack_esm_ids'"),
        RUNTIME_SOURCE
            .replace("bundle.load", "/*bundle.load")
            .replace("register);", "register);*/"),
        format!("{RUNTIME_SOURCE} /* unterminated"),
        format!("{RUNTIME_SOURCE} {{"),
    ] {
        f.write(GRAPH, &source);
        refused(&f);
    }
}

#[test]
fn import_must_use_the_requested_chunk_and_the_same_loader_and_handler_bindings() {
    let f = repacked();
    for changed in [
        "(bundle, key) => import",
        "(key, bundle) => import",
        "(key, register) => import",
        "(other, key) => import",
        "other => import",
        "key => (bundle => import",
    ] {
        let mut source = RUNTIME_SOURCE.replace("key => import", changed);
        if changed.contains("(bundle =>") {
            source = source.replace("then(register);", "then(register))(other);");
        }
        f.write(GRAPH, &source);
        refused(&f);
    }
    for change in [
        "function(key, bundle) {return ",
        "function(key, register) {return ",
        "key => {}; {const requested = ",
        "key => {key = 422; return ",
        "key => {const keyAlias = 422; key = keyAlias; return ",
    ] {
        let source = RUNTIME_SOURCE
            .replace("key => import", &format!("{change}import"))
            .replace("then(register);", "then(register);};");
        f.write(GRAPH, &source);
        refused(&f);
    }
    for change in ["(key, queue) => {", "function(key, queue) {"] {
        let source = RUNTIME_SOURCE
            .replace("key => import", &format!("{change}queue.push(import"))
            .replace("then(register);", "then(register));};");
        f.write(GRAPH, &source);
        assert_eq!(f.select().unwrap().physical(ROUTE), MODULE);
    }
}

#[test]
fn overlapping_runtime_bad_maps_and_missing_active_files_are_refused() {
    let f = repacked();
    let other = "webview/assets/111.999999ffff.js";
    for runtime in [
        RUNTIME_SOURCE,
        "const ids=x.__rspack_esm_ids, modules=x.__webpack_modules__; broken.u = dynamic;",
    ] {
        f.write(other, runtime);
        refused(&f);
    }
    f.write(other, "export const entry=1;");
    for change in [
        "844:'async/other.js'",
        "'844':'async/router-adapter_U7.mjs'",
        "99:'async/router-adapter_U7.mjs'",
        "99:'async/Router-adapter_U7.mjs'",
        "99:'async/unknown.js'",
        "99:'async/../x.js'",
        "099:'async/new.js'",
        "99:getName()",
        "...rest",
        "99:'https://example.invalid/a.js'",
    ] {
        let source = RUNTIME_SOURCE.replace("'844' :", &format!("{change}, '844' :"));
        f.write(GRAPH, &source);
        refused(&f);
    }
    f.write(GRAPH, RUNTIME_SOURCE);
    fs::remove_file(f.root.join(EXTRA)).unwrap();
    assert!(f.select().is_none());
    assert!(!f.backup.exists());
}

#[test]
fn unrelated_tables_and_inactive_routers_do_not_override_the_exact_loader_mapping() {
    let f = repacked();
    let source = format!("const stale={{998821:'async/998821.cdefabcdef.js'}};{RUNTIME_SOURCE}");
    f.write(GRAPH, &source);
    assert_eq!(f.select().unwrap().physical(ROUTE), MODULE);
    let active = source.replace("table[key]", "stale[key]");
    f.write(GRAPH, &active);
    assert_eq!(f.select().unwrap().physical(ROUTE), ROUTER);
    let inactive = source.replace("table[key]", "other[key]").replace(
        "bundle.u =",
        "const other={422:'async/422-8675aaafaa99.js'}; bundle.u =",
    );
    f.write(GRAPH, &inactive);
    refused(&f);
}

#[test]
fn hash_resolution_obeys_the_exact_prefix_separator_extension_and_chunk_id() {
    let f = Fixture::new();
    for changed in [
        MAP.replace("async/", "other/"),
        MAP.replace("\".\"", "\"-\""),
        MAP.replace(".js\"", ".mjs\""),
        MAP.replace("[e]", "[t]"),
        MAP.replace("998821:", "900000:"),
        MAP.replace("cdefabcdef", "short"),
    ] {
        f.write(RUNTIME, &changed);
        assert!(f.select().is_none());
        assert!(!f.backup.exists());
    }
    let variant = MAP
        .replace("e=>\"async/\"", "function(e){ return 'async/'")
        .replace(".js\";", ".js\"; };")
        .replace(
            "var esm=m.__rspack_esm_ids,modules=m.__webpack_modules__",
            "const {__rspack_esm_ids:esm,__webpack_modules__:modules}=m",
        );
    f.write(RUNTIME, &variant);
    assert_eq!(f.select().unwrap().physical(ROUTE), ROUTER);
}

#[test]
fn a_large_json_prefix_cannot_conceal_another_router_before_or_after_installation() {
    let f = repacked();
    let prefix = format!("export const __rspack_esm_ids=[422];export const __webpack_modules__={{xY1a(m){{m.exports=JSON.parse('{}')}}",
        json!({"payload": "x".repeat(1_100_000)}));
    let mixed = format!(
        "{prefix},{}",
        ROUTE_SOURCE
            .split_once("__webpack_modules__ = {")
            .unwrap()
            .1
    );
    f.write(EXTRA, &mixed);
    refused(&f);
    let data = format!("{prefix}}};");
    f.write(EXTRA, &data);
    let spec = f.select().unwrap();
    lifecycle::apply(&repo(), &f.root, &f.backup, &spec, &native()).unwrap();
    let receipt = exact(&f.backup, "manifest.json").unwrap();
    let live = exact(&f.root, MODULE).unwrap();
    f.write(EXTRA, &mixed);
    assert!(f.select().is_none());
    assert_eq!(exact(&f.backup, "manifest.json").unwrap(), receipt);
    assert_eq!(exact(&f.root, MODULE).unwrap(), live);
    f.write(EXTRA, &data);
    lifecycle::restore(&f.root, &f.backup, &f.select().unwrap()).unwrap();
    assert_eq!(exact(&f.root, MODULE).unwrap(), ROUTE_SOURCE.as_bytes());
}
