use super::*;

fn via_wsl() -> bridge::Bridges {
    bridge::Bridges {
        image: bridge::image_bridge("/home/synthetic", r"\\wsl.localhost\Fixture").unwrap(),
        marketplace: String::new(),
    }
}

fn with_helper() -> Fixture {
    let f = repacked();
    f.write(EXTRA, HELPER);
    f
}

fn wsl(f: &Fixture) -> Option<Spec> {
    discover(VERSION, &f.root, &f.backup, true)
}

fn apply_native(f: &Fixture) {
    let first = f.select().unwrap();
    assert!(!first.paths().contains(&IMAGE));
    lifecycle::apply(&repo(), &f.root, &f.backup, &first, &native()).unwrap();
    assert_eq!(exact(&f.root, EXTRA).unwrap(), HELPER.as_bytes());
    assert!(!f.backup.join(EXTRA).exists());
}

fn originals(path: &Path) -> Vec<Vec<u8>> {
    [HOST, INDEX, MODULE, "manifest.json"]
        .map(|p| exact(path, p).unwrap())
        .into()
}

#[test]
fn legacy_native_backup_without_an_image_observation_needs_a_full_restore_first() {
    let f = with_helper();
    apply_native(&f);
    let file = f.backup.join("manifest.json");
    let mut legacy = crate::read_json(&file, 32_000).unwrap();
    assert_eq!(
        legacy.as_object_mut().unwrap().remove("observedImage"),
        Some(json!(hash(HELPER.as_bytes())))
    );
    fs::write(&file, serde_json::to_vec_pretty(&legacy).unwrap()).unwrap();
    let original = originals(&f.backup);
    let pending = wsl(&f).unwrap();
    assert!(!pending.paths().contains(&IMAGE));
    lifecycle::restore(&f.root, &f.backup, &pending).unwrap();
    let next = wsl(&f).unwrap();
    assert!(next.paths().contains(&IMAGE));
    lifecycle::apply(&repo(), &f.root, &f.backup, &next, &via_wsl()).unwrap();
    let child = f.backup.join("image-bridge");
    let extended = originals(&child);
    fs::write(&file, serde_json::to_vec(&legacy).unwrap()).unwrap();
    assert!(
        f.select().is_none(),
        "replacement parent must not be adopted"
    );
    fs::write(&file, &original[3]).unwrap();
    lifecycle::restore(&f.root, &f.backup, &f.select().unwrap()).unwrap();
    assert_eq!(originals(&child), extended);
    assert_eq!(originals(&f.backup), original);
    assert_eq!(exact(&f.root, EXTRA).unwrap(), HELPER.as_bytes());
}

#[test]
fn restored_native_install_can_add_a_wsl_helper_and_restore_independently() {
    let f = with_helper();
    let before = lifecycle::originals(&f.root, &wsl(&f).unwrap()).unwrap();
    let child = f.backup.join("image-bridge");
    apply_native(&f);
    let primary = originals(&f.backup);
    let patched = exact(&f.root, HOST).unwrap();
    let state = |spec: &Spec| status::read(&repo(), &f.root, &f.backup, spec, &via_wsl());
    let first = wsl(&f).unwrap();
    assert_eq!(state(&first).unwrap_err(), "unverified Codex image helper");
    assert!(lifecycle::update(&repo(), &f.root, &f.backup, &first, &via_wsl()).is_err());
    assert!(!child.exists());
    assert_eq!(exact(&f.root, HOST).unwrap(), patched);
    lifecycle::restore(&f.root, &f.backup, &first).unwrap();
    let next = wsl(&f).unwrap();
    assert!(next.paths().contains(&IMAGE));
    assert_eq!(state(&next).unwrap(), "unpatched");
    assert!(!child.exists(), "status must not create a generation");
    lifecycle::apply(&repo(), &f.root, &f.backup, &next, &via_wsl()).unwrap();
    let second = originals(&child);
    assert_eq!(originals(&f.backup), primary);
    assert_eq!(exact(&child, EXTRA).unwrap(), HELPER.as_bytes());
    let image = fs::read_to_string(f.root.join(EXTRA)).unwrap();
    assert!(image.contains("wsl.localhost"));
    assert!(image.contains(HELPER.split_once("try").unwrap().1));
    assert_eq!(state(&wsl(&f).unwrap()).unwrap(), "ready");
    lifecycle::update(&repo(), &f.root, &f.backup, &wsl(&f).unwrap(), &via_wsl()).unwrap();
    assert_eq!(originals(&child), second);
    // Both backends must restore the same verified generation. A Switch
    // reactivation in an unrelated mapped module remains byte-exact.
    f.write(MENU, "// recent-tasks-search peer edit");
    lifecycle::restore(&f.root, &f.backup, &f.select().unwrap()).unwrap();
    assert_eq!(lifecycle::originals(&f.root, &next).unwrap(), before);
    assert_eq!(
        exact(&f.root, MENU).unwrap(),
        b"// recent-tasks-search peer edit"
    );
    assert_eq!(originals(&f.backup), primary);
    assert_eq!(originals(&child), second);
    assert_eq!(state(&wsl(&f).unwrap()).unwrap(), "unpatched");
    lifecycle::apply(&repo(), &f.root, &f.backup, &wsl(&f).unwrap(), &via_wsl()).unwrap();
    lifecycle::restore(&f.root, &f.backup, &wsl(&f).unwrap()).unwrap();
    assert_eq!(lifecycle::originals(&f.root, &next).unwrap(), before);
    assert_eq!(originals(&f.backup), primary);
}

#[test]
fn incomplete_restores_and_tampered_helpers_cannot_start_a_new_generation() {
    let f = with_helper();
    apply_native(&f);
    let parent = originals(&f.backup);
    let child = f.backup.join("image-bridge");
    for (i, path) in [HOST, INDEX, MODULE].into_iter().enumerate() {
        fs::write(f.root.join(path), &parent[i]).unwrap();
    }
    // Owned extras remain after an interrupted restore.
    let partial = wsl(&f).unwrap();
    assert!(!partial.paths().contains(&IMAGE));
    assert!(lifecycle::apply(&repo(), &f.root, &f.backup, &partial, &via_wsl()).is_err());
    lifecycle::restore(&f.root, &f.backup, &partial).unwrap();
    for changed in [
        "missing helper".to_owned(),
        HELPER.replace("path:local", "path:other"),
        format!("// different valid module\n{HELPER}"),
    ] {
        f.write(EXTRA, &changed);
        assert!(wsl(&f).is_none());
        assert_eq!(exact(&f.root, EXTRA).unwrap(), changed.as_bytes());
        assert!(f.select().is_some(), "native still needs no helper");
    }
    fs::remove_file(f.root.join(EXTRA)).unwrap();
    assert!(wsl(&f).is_none());
    f.write(EXTRA, HELPER);
    let fresh = wsl(&f).unwrap();
    f.write(EXTRA, &format!("// raced\n{HELPER}"));
    assert!(lifecycle::apply(&repo(), &f.root, &f.backup, &fresh, &via_wsl()).is_err());
    assert!(!child.exists());
    assert!(!f.root.join(CONTROL).exists());
    assert_eq!(originals(&f.backup), parent);
    f.write(EXTRA, HELPER);
    fs::create_dir(&child).unwrap();
    fs::write(child.join("manifest.json"), b"{}").unwrap();
    assert!(wsl(&f).is_none());
    assert!(f.select().is_none());
    assert_eq!(originals(&f.backup), parent);
}

#[test]
fn second_generation_recovers_interruption_but_never_overwrites_a_conflicting_helper() {
    let f = with_helper();
    apply_native(&f);
    let parent = originals(&f.backup);
    lifecycle::restore(&f.root, &f.backup, &wsl(&f).unwrap()).unwrap();
    let child = f.backup.join("image-bridge");
    let spec = wsl(&f).unwrap();
    let collision = format!("{SETTINGS}.decision-temporary");
    f.write(&collision, "peer");
    assert!(lifecycle::apply(&repo(), &f.root, &f.backup, &spec, &via_wsl()).is_err());
    assert_eq!(exact(&f.root, &collision).unwrap(), b"peer");
    fs::remove_file(f.root.join(collision)).unwrap();
    let receipt = originals(&child);
    assert_eq!(exact(&child, EXTRA).unwrap(), HELPER.as_bytes());
    let files = changed(
        &repo(),
        &lifecycle::originals(&f.root, &spec).unwrap(),
        &spec,
        &via_wsl(),
    )
    .unwrap();
    fs::write(f.root.join(EXTRA), &files[EXTRA]).unwrap();
    lifecycle::update(&repo(), &f.root, &f.backup, &wsl(&f).unwrap(), &via_wsl()).unwrap();
    let host = exact(&f.root, HOST).unwrap();
    f.write(EXTRA, "unrelated edit");
    assert!(lifecycle::restore(&f.root, &f.backup, &wsl(&f).unwrap()).is_err());
    assert_eq!(exact(&f.root, HOST).unwrap(), host);
    assert_eq!(exact(&f.root, EXTRA).unwrap(), b"unrelated edit");
    fs::write(f.root.join(EXTRA), &files[EXTRA]).unwrap();
    fs::write(child.join(EXTRA), "different original").unwrap();
    assert!(wsl(&f).is_none());
    assert!(f.select().is_none());
    fs::write(child.join(EXTRA), HELPER).unwrap();
    lifecycle::restore(&f.root, &f.backup, &wsl(&f).unwrap()).unwrap();
    assert_eq!(originals(&f.backup), parent);
    assert_eq!(originals(&child), receipt);
}
