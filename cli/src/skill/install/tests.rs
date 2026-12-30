use super::*;
use luciddesk_skill::MANIFEST;
use tempfile::tempdir;

fn run(parent: &Path, dry_run: bool) -> io::Result<Value> {
    install(&Options {
        parent,
        source: None,
        dry_run,
    })
}

fn change_version(root: &Path, version: &str) {
    let path = root.join(MANIFEST);
    let mut data: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    data["skill_version"] = json!(version);
    fs::write(path, serde_json::to_vec(&data).unwrap()).unwrap();
}

#[test]
fn offline_install_verifies_source_and_is_idempotent() {
    let dir = tempdir().unwrap();
    let parent = dir.path().join("Agent 技能");
    fs::create_dir(&parent).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills/luciddesk-control");
    let mut args = vec![
        "skill".into(),
        "install".into(),
        "--dest".into(),
        parent.clone().into_os_string(),
        "--source".into(),
        source.into(),
        "--json".into(),
        "--dry-run".into(),
    ];
    let preview = dispatch(&crate::Args::parse(&args).unwrap()).unwrap();
    assert!(preview.ok, "{preview:?}");
    assert_eq!(preview.data.unwrap()["action"], "install");
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
    args.pop();
    let result = dispatch(&crate::Args::parse(&args).unwrap()).unwrap().data.unwrap();
    assert_eq!(result["file_count"], FILES.len());
    assert_eq!(result["verified"], true);
    verify_bundled(&parent.join(NAME)).unwrap();
    assert_eq!(run(&parent, false).unwrap()["action"], "unchanged");
    assert!(run(&parent.join(NAME), false).is_err());
}

#[test]
fn upgrades_retire_only_old_managed_files_and_reject_downgrades() {
    let dir = tempdir().unwrap();
    let parent = dir.path();
    let root = parent.join(NAME);
    fs::write(parent.join("other"), "keep").unwrap();
    run(parent, false).unwrap();
    // The first versioned release did not ship workflows.md.
    change_version(&root, "1.0.0");
    let path = root.join(MANIFEST);
    let mut data: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let workflow = "references/workflows.md";
    data["files"]
        .as_object_mut()
        .unwrap()
        .remove(workflow)
        .unwrap();
    fs::remove_file(root.join(workflow)).unwrap();
    let old = "references/obsolete.md";
    data["files"][old] = data["files"]["SKILL.md"].clone();
    fs::copy(root.join("SKILL.md"), root.join(old)).unwrap();
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let preview = run(parent, true).unwrap();
    assert_eq!(preview["action"], "upgrade");
    assert_eq!(preview["previous_version"], "1.0.0");
    assert!(!root.join(workflow).exists());
    assert!(root.join(old).exists());
    assert_eq!(run(parent, false).unwrap()["action"], "upgrade");
    verify_bundled(&root).unwrap();
    assert!(root.join(workflow).is_file());
    assert_eq!(run(parent, false).unwrap()["action"], "unchanged");
    assert!(!root.join(old).exists());
    assert!(!parent.join(WORK).exists());
    change_version(&root, "999.0.0");
    assert!(
        run(parent, false)
            .unwrap_err()
            .to_string()
            .contains("downgrade")
    );
    assert_eq!(inspect(&root).unwrap().skill_version.to_string(), "999.0.0");
    assert_eq!(fs::read(parent.join("other")).unwrap(), b"keep");
}

#[test]
fn never_overwrites_unknown_or_damaged_installations() {
    for file in ["SKILL.md", "references/custom.md", MANIFEST, "local.txt"] {
        let dir = tempdir().unwrap();
        let root = dir.path().join(NAME);
        run(dir.path(), false).unwrap();
        change_version(&root, "0.1.0");
        fs::write(root.join(file), b"custom").unwrap();
        for dry in [true, false] {
            assert!(run(dir.path(), dry).is_err());
            assert_eq!(fs::read(root.join(file)).unwrap(), b"custom");
        }
        assert!(!dir.path().join(WORK).exists());
    }
    let dir = tempdir().unwrap();
    run(dir.path(), false).unwrap();
    let root = dir.path().join(NAME);
    fs::remove_file(root.join(MANIFEST)).unwrap();
    assert!(run(dir.path(), false).is_err());
    assert!(root.join("SKILL.md").exists());
    assert!(!root.join(MANIFEST).exists());
}

#[test]
fn damaged_source_and_interrupted_install_block_writes() {
    let dir = tempdir().unwrap();
    let source = tempdir().unwrap();
    run(source.path(), false).unwrap();
    let source = source.path().join(NAME);
    fs::remove_file(source.join("references/cli-launch.md")).unwrap();
    assert!(
        install(&Options {
            parent: dir.path(),
            source: Some(&source),
            dry_run: false
        })
        .is_err()
    );
    let previous = dir.path().join(WORK).join("previous");
    fs::create_dir_all(&previous).unwrap();
    fs::write(previous.join("keep"), "old").unwrap();
    assert!(run(dir.path(), false).is_err());
    assert_eq!(fs::read(previous.join("keep")).unwrap(), b"old");
    assert!(!dir.path().join(NAME).exists());
}

#[test]
fn failed_final_verification_restores_old_copy() {
    let dir = tempdir().unwrap();
    let parent = dir.path();
    run(parent, false).unwrap();
    let root = parent.join(NAME);
    change_version(&root, "0.1.0");
    let old = inspect(&root).unwrap();
    let work = parent.join(WORK);
    fs::create_dir(&work).unwrap();
    let outcome = publish(&root, &work, Some(&old), |path| {
        verify_bundled(path)?;
        Err(io::Error::other("injected verification error"))
    });
    assert!(outcome.unwrap_err().to_string().contains("injected"));
    assert_eq!(inspect(&root).unwrap(), old);
    assert!(work.join("failed").exists());
}

#[test]
fn blocked_rollback_retains_previous_and_stops_further_installs() {
    let dir = tempdir().unwrap();
    let parent = dir.path();
    run(parent, false).unwrap();
    let root = parent.join(NAME);
    change_version(&root, "0.1.0");
    let old = inspect(&root).unwrap();
    let work = parent.join(WORK);
    fs::create_dir(&work).unwrap();
    let result = publish(&root, &work, Some(&old), |_| {
        fs::create_dir(work.join("failed"))?;
        fs::write(work.join("failed/keep"), b"occupied")?;
        Err(io::Error::other("injected verification error"))
    });
    let message = result.unwrap_err().to_string();
    assert!(
        message.contains("could not restore") && message.contains("injected"),
        "{message}"
    );
    assert_eq!(inspect(&work.join("previous")).unwrap(), old);
    assert_eq!(fs::read(work.join("failed/keep")).unwrap(), b"occupied");
    assert!(run(parent, false).is_err());
}

#[test]
fn concurrent_local_edit_before_the_switch_is_restored() {
    let dir = tempdir().unwrap();
    let root = dir.path().join(NAME);
    run(dir.path(), false).unwrap();
    let old = inspect(&root).unwrap();
    fs::write(root.join("SKILL.md"), "last-minute edit").unwrap();
    let work = dir.path().join(WORK);
    fs::create_dir(&work).unwrap();
    assert!(publish(&root, &work, Some(&old), verify_bundled).is_err());
    assert_eq!(
        fs::read(root.join("SKILL.md")).unwrap(),
        b"last-minute edit"
    );
}

#[test]
fn ambiguous_install_options_are_rejected() {
    for args in [
        "",
        "--dest",
        "--dest --dry-run",
        "--dest a --dest b",
        "--dry-run --dry-run --dest a",
        "--force --dest a",
    ] {
        let raw: Vec<_> = format!("skill install {args}").split_whitespace().map(std::ffi::OsString::from).collect();
        assert!(
            crate::Args::parse(&raw).and_then(|args| parse(&args)).is_err(),
            "{args}"
        );
    }
}
#[test]
fn cleanup_failure_reports_verified_upgrade_and_keeps_remaining_files() {
    let dir = tempdir().unwrap();
    let parent = dir.path();
    run(parent, false).unwrap();
    let root = parent.join(NAME);
    change_version(&root, "0.1.0");
    let data = install_with_cleanup(
        &Options {
            parent,
            source: None,
            dry_run: false,
        },
        |backup, _| {
            fs::remove_file(backup.join("SKILL.md"))?;
            Err(io::Error::other("blocked old file"))
        },
    )
    .unwrap();
    assert_eq!(data["action"], "upgrade");
    assert_eq!(data["verified"], true);
    assert_eq!(data["cleanup_pending"], true);
    assert_eq!(data["cleanup_error"], "blocked old file");
    let work = parent.canonicalize().unwrap().join(WORK);
    assert_eq!(data["work_directory"], json!(work));
    assert!(work.join("previous").join(MANIFEST).exists());
    verify_bundled(&root).unwrap();
    assert!(run(parent, true).is_err());
}
