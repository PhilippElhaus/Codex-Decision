use super::*;
use std::cell::Cell;

fn payload(root: &Path, version: &str) {
    for file in FILES {
        let data = if *file == MANIFEST {
            json!({"name": PLUGIN, "version": version}).to_string()
        } else {
            format!("fixture {version} {file}")
        };
        storage::write(&root.join(file), data.as_bytes(), package_mode(file), true).unwrap();
    }
}

#[test]
fn preserves_registration_and_restores_evicted_versions() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let codex = home.join(".codex");
    let bundled = temp.path().join("payload");
    let marketplace = home.join(".local/share/codex-decision");
    let source = marketplace.join("plugins/codex-decision");
    let cache = codex.join("plugins/cache").join(MARKETPLACE).join(PLUGIN);
    let data = codex
        .join("plugins/data")
        .join(format!("{PLUGIN}-{MARKETPLACE}"));
    let registered = Cell::new(false);
    let current = Cell::new(None);
    let adds = Cell::new(0);
    let run = |args: &[&OsStr]| match args
        .iter()
        .map(|arg| arg.to_string_lossy())
        .collect::<Vec<_>>()
        .as_slice()
    {
        [action] if action == "list" => {
            let installed = current.get().map(|version| json!({"name": PLUGIN, "installed":true, "enabled":true,
                    "version":version, "marketplaceName":MARKETPLACE, "pluginId":format!("{PLUGIN}@{MARKETPLACE}"),
                    "source":{"source":"local", "path":source}}));
            Ok(json!({"installed": installed.into_iter().collect::<Vec<_>>()}))
        }
        [action, sub] if action == "marketplace" && sub == "list" => {
            let roots = if registered.get() {
                json!([{"name":MARKETPLACE,"root":marketplace}])
            } else {
                json!([])
            };
            Ok(json!({"marketplaces":roots}))
        }
        [action, sub, _] if action == "marketplace" && sub == "add" => {
            registered.set(true);
            Ok(json!({}))
        }
        [action, _] if action == "add" => {
            if let Some(old) = current.get() {
                fs::remove_dir_all(cache.join(old)).unwrap();
            }
            let version = if adds.get() == 0 { "1.0.0" } else { "1.0.1" };
            current.set(Some(version));
            adds.set(adds.get() + 1);
            payload(&cache.join(version), version);
            Ok(json!({}))
        }
        _ => panic!("unexpected Codex fixture command"),
    };
    payload(&bundled, "1.0.0");
    assert_eq!(
        install(&bundled, &home, &codex, None, "1.0.0", run).unwrap()["status"],
        "installed"
    );
    assert_eq!(
        install(&bundled, &home, &codex, Some(&data), "1.0.0", run).unwrap()["status"],
        "ready"
    );
    let extra = cache.join("1.0.0/active-thread.txt");
    storage::write(&extra, b"retained", 0o600, true).unwrap();
    payload(&bundled, "1.0.1");
    storage::write(&source.join("LICENSE"), b"stale source only", 0o644, true).unwrap();
    // A previous control can still be active while another window upgrades.
    let old_payload = temp.path().join("old-payload");
    payload(&old_payload, "1.0.0");
    assert!(install(&old_payload, &home, &codex, Some(&data), "1.0.1", run).is_err());
    let repaired = install(&old_payload, &home, &codex, Some(&data), "1.0.0", run).unwrap();
    assert_eq!(repaired["status"], "installed");
    assert!(repaired["cacheRollback"].is_null());
    assert_eq!(adds.get(), 1);
    payload(&source, "1.0.1");
    assert!(
        install(&old_payload, &home, &codex, Some(&data), "1.0.0", run)
            .unwrap_err()
            .contains("newer than this VSIX")
    );
    let updated = install(&bundled, &home, &codex, Some(&data), "1.0.1", run).unwrap();
    assert_eq!(updated["status"], "installed");
    assert!(updated["cacheRollback"].is_string());
    assert_eq!(fs::read(extra).unwrap(), b"retained");
    assert_eq!(adds.get(), 2);
}

#[test]
fn refuses_unknown_cache_before_reading_private_file() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    payload(&root.join("1.0.0"), "1.0.0");
    storage::write(
        &root.join("1.0.0/.env"),
        b"synthetic private fixture",
        0o600,
        true,
    )
    .unwrap();
    assert!(cache::snapshot(root, &root.join("backups"), &root.join("source")).is_err());
}

#[test]
fn recovers_evicted_threads_across_more_than_thirty_two_releases() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("cache");
    let backups = temp.path().join("rollbacks");
    for patch in 1..=34 {
        let version = format!("1.0.{patch}");
        let manifest = json!({"name": PLUGIN, "version": version});
        storage::write(
            &root.join(version).join(MANIFEST),
            manifest.to_string().as_bytes(),
            0o644,
            true,
        )
        .unwrap();
    }
    storage::set_mode(&root.join("1.0.1"), 0o755).unwrap();
    let (_, backup) = cache::snapshot(&root, &backups, &temp.path().join("source")).unwrap();
    let objects = || {
        fs::read_dir(backups.join("objects"))
            .unwrap()
            .map(|shard| fs::read_dir(shard.unwrap().path()).unwrap().count())
            .sum::<usize>()
    };
    assert_eq!(objects(), 34);
    cache::snapshot(&root, &backups, &temp.path().join("source")).unwrap();
    assert_eq!(
        objects(),
        34,
        "repeated refreshes reuse verified rollback objects"
    );
    let pending = temp.path().join("pending.json");
    cache::mark_pending(&pending, backup.as_deref().unwrap(), "1.0.35").unwrap();
    fs::remove_dir_all(&root).unwrap(); // Simulate Codex eviction and interruption before restore.
    assert!(cache::recover(&pending, &backups, &root, "1.0.34").is_err());
    assert!(pending.is_file());
    // A second interruption can occur while replaying the first receipt.
    let backup = backup.as_deref().unwrap();
    storage::write(
        &backup.join("restoring-1.0.1.json"),
        br#"[""]"#,
        0o600,
        true,
    )
    .unwrap();
    storage::mkdir(&root.join("1.0.1")).unwrap();
    let stage = root.with_file_name(format!(
        ".decision-restore-{}",
        backup.file_name().unwrap().to_str().unwrap()
    ));
    storage::write(&stage, b"partial file", 0o600, true).unwrap();
    cache::recover(&pending, &backups, &root, "1.0.35").unwrap();
    assert!(!stage.exists());
    #[cfg(unix)]
    assert_eq!(
        storage::mode(&fs::metadata(root.join("1.0.1")).unwrap()),
        0o755
    );
    assert!(!pending.exists());
    assert_eq!(fs::read_dir(root).unwrap().count(), 34);
}
