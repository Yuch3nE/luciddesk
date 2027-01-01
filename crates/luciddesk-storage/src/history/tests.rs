use super::*;
use std::{fs, time::Duration};

fn snapshot(root: &Path) -> WorkspaceStore {
    let live = WorkspaceStore::open(&root.join("workspace.db")).unwrap();
    live.capture_backup().unwrap().finish().unwrap()
}

#[test]
fn scan_is_stable_and_does_not_claim_user_owned_files() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("backups");
    assert_eq!(records(&directory).unwrap(), Vec::<BackupRecord>::new());
    fs::create_dir(&directory).unwrap();
    let stamp = SystemTime::now() - Duration::from_secs(60);
    for name in [
        "auto-001.db",
        "before-restore-001.db",
        "skip.txt",
        "older.db",
    ] {
        let file = fs::File::create(directory.join(name)).unwrap();
        file.set_modified(if name == "older.db" {
            stamp - Duration::from_secs(5)
        } else {
            stamp
        })
        .unwrap();
    }
    fs::create_dir(directory.join("auto-directory.db")).unwrap();
    let rows = records(&directory).unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows[0].path.ends_with("before-restore-001.db"));
    assert!(rows[1].path.ends_with("auto-001.db"));
    assert!(rows[2].path.ends_with("older.db"));
    assert!(rows.into_iter().all(|row| row.kind == BackupKind::Manual));
    assert!(records(&directory.join("skip.txt")).is_err());
}

#[test]
fn pruning_reserves_the_new_snapshot_and_never_crosses_kinds() {
    let root = tempfile::tempdir().unwrap();
    let store = snapshot(root.path());
    let dir = root.path().join("backups");
    let first = save_snapshot(&store, &dir, BackupKind::Automatic).unwrap();
    let manual = save_snapshot(&store, &dir, BackupKind::Manual).unwrap();
    let rollback = save_snapshot(&store, &dir, BackupKind::BeforeRestore).unwrap();
    let copy = dir.join("auto-renamed.db");
    fs::copy(&first, &copy).unwrap();
    let last = save_snapshot(&store, &dir, BackupKind::Automatic).unwrap();
    fs::File::options()
        .write(true)
        .open(&first)
        .unwrap()
        .set_modified(SystemTime::now() + Duration::from_secs(600))
        .unwrap();
    for protected in [&copy, &manual, &rollback, &dir.join("missing.db")] {
        assert_eq!(prune(&dir, BackupKind::Automatic, 1, protected).unwrap(), 0);
        assert!(first.exists() && last.exists());
    }
    assert_eq!(prune(&dir, BackupKind::Automatic, 0, &last).unwrap(), 0);
    assert!(!first.exists());
    assert_eq!(prune(&dir, BackupKind::Manual, 0, &manual).unwrap(), 0);
    for kept in [manual, rollback, last, copy] {
        assert!(kept.exists());
    }
}

#[test]
fn deduplication_requires_the_newest_file_to_be_a_matching_standalone_backup() {
    let root = tempfile::tempdir().unwrap();
    let snapshot = snapshot(root.path());
    let paths = BackupPaths::new(None, None);
    let dir = root.path().join("backups");
    assert!(!paths.latest_matches(&dir, &snapshot));
    let previous = save_snapshot(&snapshot, &dir, BackupKind::Automatic).unwrap();
    assert!(paths.latest_matches(&dir, &snapshot));
    let wal = previous.with_extension("db-wal");
    fs::write(&wal, b"wal").unwrap();
    assert!(!paths.latest_matches(&dir, &snapshot));
    fs::remove_file(wal).unwrap();
    let invalid = dir.join("invalid.db");
    let file = fs::File::create(&invalid).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(120))
        .unwrap();
    drop(file);
    assert!(!paths.latest_matches(&dir, &snapshot));
    fs::remove_file(invalid).unwrap();
    assert!(paths.latest_matches(&dir, &snapshot));
    snapshot.save_preference("new_setting", "changed").unwrap();
    assert!(!paths.latest_matches(&dir, &snapshot));
}

#[test]
fn freezing_rejects_relative_paths_and_live_data_and_keeps_an_isolated_copy() {
    let root = tempfile::tempdir().unwrap();
    let live = root.path().join("live.db");
    let candidate = root.path().join("user.db");
    fs::write(&live, b"live").unwrap();
    fs::write(&candidate, b"original").unwrap();
    let paths = BackupPaths::new(Some(live.clone()), None);
    assert!(matches!(
        paths.stage(Path::new("relative.db")),
        Err(HistoryError::InvalidPath)
    ));
    for path in [
        live,
        root.path().join("CONFIG.TOML"),
        root.path().join("workspace.db-shm"),
    ] {
        assert!(matches!(
            paths.stage(&path),
            Err(HistoryError::ReservedPath)
        ));
    }
    let staged = paths.stage(&candidate).unwrap();
    fs::write(&candidate, b"replacement").unwrap();
    assert_eq!(
        fs::read(staged.path().join(STAGED_BACKUP)).unwrap(),
        b"original"
    );
}
