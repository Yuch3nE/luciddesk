use super::super::{OwnedFile, check_targets, extract, parse_build};
use super::*;
use std::fs::OpenOptions;
use std::io::{Seek, Write};
use std::os::windows::fs::OpenOptionsExt;
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows_sys::Win32::{
    Foundation::{ERROR_SHARING_VIOLATION, GENERIC_READ},
    Storage::FileSystem::DELETE,
};

fn old_build() -> Build {
    Build {
        version: "1.0.0".into(),
        architecture: "windows-x64".into(),
        portable: false,
        files: vec![],
        skill_version: None,
        complete_file_list: false,
        signals_ready: false,
    }
}

fn fixture(relative: &str, handle: File, existed: bool) -> StagedFile {
    StagedFile {
        relative: relative.to_owned(),
        size: handle.metadata().unwrap().len(),
        handle,
        existed,
    }
}

fn staged(work: &Path, paths: &[&str]) -> Vec<StagedFile> {
    paths
        .iter()
        .map(|relative| {
            fixture(
                relative,
                protected_file(&work.join("new").join(relative), false).unwrap(),
                work.parent().unwrap().join(relative).exists(),
            )
        })
        .collect()
}

#[test]
fn binary_verification_rejects_modified_truncated_or_extended_copies() {
    let mut source = tempfile::tempfile().unwrap();
    source.write_all(b"abc").unwrap();
    let source = fixture("updater.exe", source, false);
    for bytes in [b"abd".as_slice(), b"ab", b"abcd"] {
        let mut output = tempfile::tempfile().unwrap();
        output.write_all(bytes).unwrap();
        assert!(!source.matches(&output, &mut [0; 8]).unwrap());
    }
}

#[test]
fn binary_copy_rolls_back_an_incomplete_installation_through_the_held_handle() {
    let root = tempfile::tempdir().unwrap();
    let stage = root.path().join("new");
    fs::create_dir(&stage).unwrap();
    let name = "updater.exe";
    let target = root.path().join(name);
    fs::write(&target, b"original executable").unwrap();
    let previous = protected_file(&target, false).unwrap();
    move_protected(&previous, &root.path().join("backup.exe"), "backup").unwrap();
    let mut entry = Applied {
        relative: name,
        previous: Some(previous),
        installed: None,
    };
    let source = stage.join(name);
    fs::write(&source, b"incoming").unwrap();
    // The write-only source fails on its first read after the target is created.
    let unreadable = fixture(
        name,
        OpenOptions::new().write(true).open(&source).unwrap(),
        true,
    );
    assert!(
        entry
            .copy_image(&unreadable, &target, &mut [0; 256])
            .is_err()
    );
    let Some(Installed::Copied(handle)) = &mut entry.installed else {
        panic!("missing output handle")
    };
    handle.write_all(b"partial").unwrap();
    assert!(fs::read(&target).is_err());
    assert!(fs::write(&target, b"concurrent write").is_err());
    entry.restore(root.path(), &stage).unwrap();
    drop(entry);
    assert_eq!(fs::read(&target).unwrap(), b"original executable");
    assert_eq!(
        fs::read(stage.join("updater.exe.rollback")).unwrap(),
        b"partial"
    );
    assert_eq!(fs::read(&source).unwrap(), b"incoming");
}

#[test]
fn binary_copy_rewinds_source_and_does_not_overwrite_an_intervening_file() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("updater.exe");
    let mut source = tempfile::tempfile().unwrap();
    let content: Vec<u8> = (0u8..=250).cycle().take(90_001).collect();
    source.write_all(&content).unwrap();
    let source = fixture("updater.exe", source, false);
    let mut entry = Applied::new("updater.exe");
    let other = root.path().join("user.exe");
    fs::write(&other, b"user").unwrap();
    assert!(entry.copy_image(&source, &other, &mut [0; 4096]).is_err());
    assert!(entry.installed.is_none());
    assert_eq!(fs::read(&other).unwrap(), b"user");
    entry.copy_image(&source, &path, &mut [0; 4096]).unwrap();
    assert!(fs::read(&path).is_err());
    drop(entry);
    assert_eq!(fs::read(&path).unwrap(), content);
}

#[test]
fn only_identical_documents_skip_replacement_even_when_a_later_file_fails() {
    for fail in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir_in(root.path()).unwrap();
        let stage = work.path().join("new");
        fs::create_dir(&stage).unwrap();
        let paths = ["README.md", "portable", "LICENSE", "updater.exe", "cli.md"];
        let data = vec![7; 70_000];
        let mut changed = data.clone();
        *changed.last_mut().unwrap() = 8;
        for name in paths {
            let bytes = if name == "portable" {
                &[][..]
            } else {
                &data[..]
            };
            fs::write(root.path().join(name), bytes).unwrap();
            fs::write(
                stage.join(name),
                if name == "LICENSE" { &changed } else { bytes },
            )
            .unwrap();
        }
        let mut files = staged(work.path(), &paths);
        let build = old_build();
        check_targets(root.path(), &mut files, &build).unwrap();
        let lock = fail.then(|| protected_file(&root.path().join("cli.md"), false).unwrap());
        let result = replace(root.path(), work.path(), &files, &build);
        drop(lock);
        drop(files);
        let backup = work.path().join(BACKUP_FILES);
        for name in ["README.md", "portable"] {
            assert!(!backup.join(name).exists());
            assert_eq!(
                fs::read(stage.join(name)).unwrap(),
                fs::read(root.path().join(name)).unwrap()
            );
        }
        let license = fs::read(root.path().join("LICENSE")).unwrap();
        if fail {
            assert!(matches!(result, Err(ApplyFailure::Restartable(_))));
            assert_eq!(license, data);
        } else {
            result.unwrap();
            assert_eq!(license, changed);
            assert_eq!(fs::read(backup.join("LICENSE")).unwrap(), data);
            assert_eq!(fs::read(backup.join("updater.exe")).unwrap(), data);
        }
    }
}

#[test]
fn retired_managed_files_follow_the_replacement_transaction() {
    const DIGEST: &str = "cba06b5736faf67e54b07b561eae94395e774c517a7d910a54369e1263ccfbd4";
    for fail in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir_in(root.path()).unwrap();
        fs::create_dir(root.path().join("plugins")).unwrap();
        fs::create_dir(work.path().join("new")).unwrap();
        let obsolete = root.path().join("plugins/obsolete.dll");
        let modified = root.path().join("plugins/modified.dll");
        let user = root.path().join("plugins/user.dll");
        fs::write(&obsolete, b"old").unwrap();
        fs::write(&modified, b"local replacement").unwrap();
        fs::write(&user, b"user plugin").unwrap();

        let target = root.path().join("updater.exe");
        fs::write(&target, b"old installer").unwrap();
        fs::write(work.path().join("new/updater.exe"), b"new installer").unwrap();
        let _lock = fail.then(|| {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&target)
                .unwrap()
        });
        let build = parse_build(
            &serde_json::to_vec(&serde_json::json!({
                "version": "1.0.0", "architecture": "windows-x64", "portable": false,
                "files": [
                    {"file": r"plugins\obsolete.dll", "sha256": DIGEST},
                    {"file": r"plugins\modified.dll", "sha256": DIGEST},
                ],
            }))
            .unwrap(),
        )
        .unwrap();
        let files = staged(work.path(), &["updater.exe"]);
        let outcome = replace(root.path(), work.path(), &files, &build);
        drop(files);
        if fail {
            assert!(matches!(outcome, Err(ApplyFailure::Restartable(_))));
            assert_eq!(fs::read(&obsolete).unwrap(), b"old");
            assert_eq!(fs::read(&target).unwrap(), b"old installer");
        } else {
            outcome.unwrap();
            assert!(!obsolete.exists());
            assert_eq!(fs::read(&target).unwrap(), b"new installer");
        }
        assert_eq!(fs::read(&modified).unwrap(), b"local replacement");
        assert_eq!(fs::read(&user).unwrap(), b"user plugin");
    }
}

#[test]
fn application_file_can_be_reopened_after_a_transient_sharing_conflict() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("luciddesk.exe");
    fs::write(&path, b"app").unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&path)
        .unwrap();
    assert_eq!(
        protected_file(&path, false).unwrap_err().raw_os_error(),
        Some(ERROR_SHARING_VIOLATION as i32)
    );
    let owner = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(100));
        drop(lock);
    });
    let reopened = retry_application_file("luciddesk.exe", || protected_file(&path, false));
    owner.join().unwrap();
    assert!(reopened.is_ok());
}

#[test]
fn locked_file_restores_prior_replacements_and_removes_new_files() {
    let root = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir_in(root.path()).unwrap();
    fs::create_dir(work.path().join("new")).unwrap();
    for name in ["updater.exe", "luciddesk.exe", "luciddesk_explorer.dll"] {
        fs::write(root.path().join(name), b"old").unwrap();
        fs::write(work.path().join("new").join(name), b"new").unwrap();
    }
    fs::write(work.path().join("new/README.md"), b"new").unwrap();
    let _locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(root.path().join("luciddesk_explorer.dll"))
        .unwrap();
    let paths = [
        "updater.exe",
        "README.md",
        "luciddesk.exe",
        "luciddesk_explorer.dll",
    ];
    let files = staged(work.path(), &paths);
    assert!(matches!(
        replace(root.path(), work.path(), &files, &old_build()),
        Err(ApplyFailure::Restartable(_))
    ));
    drop(files);
    for name in ["updater.exe", "luciddesk.exe", "luciddesk_explorer.dll"] {
        assert_eq!(fs::read(root.path().join(name)).unwrap(), b"old");
    }
    assert!(!root.path().join("README.md").exists());
}

#[test]
fn custom_plugins_are_protected_and_owned_plugins_are_updatable() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("plugins")).unwrap();
    fs::write(root.path().join("plugins/custom.dll"), b"user").unwrap();
    let mut files = [fixture(
        "plugins/custom.dll",
        tempfile::tempfile().unwrap(),
        false,
    )];
    assert!(check_targets(root.path(), &mut files, &old_build()).is_err());
    let build = parse_build(br#"{"version":"1.0.0","architecture":"windows-x64","portable":false,"files":[{"file":"Plugins\\CUSTOM.dll"}]}"#).unwrap();
    check_targets(root.path(), &mut files, &build).unwrap();
    assert!(files[0].existed);
}

#[test]
fn file_created_after_preflight_is_never_overwritten() {
    let root = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir_in(root.path()).unwrap();
    let stage = work.path().join("new");
    fs::create_dir_all(stage.join("plugins")).unwrap();
    fs::create_dir(root.path().join("plugins")).unwrap();
    let paths = ["updater.exe", "plugins/new.dll"];
    for rel in paths {
        fs::write(stage.join(rel), b"release").unwrap();
    }
    let updater = root.path().join(paths[0]);
    fs::write(&updater, b"old updater").unwrap();
    let build = old_build();
    let mut files = staged(work.path(), &paths);
    check_targets(root.path(), &mut files, &build).unwrap();
    let user_file = root.path().join(paths[1]);
    fs::write(&user_file, b"user").unwrap();
    assert!(matches!(
        replace(root.path(), work.path(), &files, &build),
        Err(ApplyFailure::Restartable(_))
    ));
    assert_eq!(fs::read(&user_file).unwrap(), b"user");
    assert_eq!(fs::read(&updater).unwrap(), b"old updater");
}

#[test]
fn top_level_file_created_after_preflight_is_preserved() {
    let root = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir_in(root.path()).unwrap();
    let name = "README.md";
    fs::create_dir(work.path().join("new")).unwrap();
    fs::write(work.path().join("new").join(name), b"incoming").unwrap();
    let mut files = staged(work.path(), &[name]);
    let mut build = old_build();
    check_targets(root.path(), &mut files, &build).unwrap();
    let user = root.path().join(name);
    fs::write(&user, b"user").unwrap();
    assert!(matches!(
        replace(root.path(), work.path(), &files, &build),
        Err(ApplyFailure::Restartable(_))
    ));
    assert_eq!(fs::read(&user).unwrap(), b"user");
    // A legacy manifest omitted manuals. A complete one must claim them explicitly.
    check_targets(root.path(), &mut files, &build).unwrap();
    assert!(files[0].existed);
    build.complete_file_list = true;
    assert!(check_targets(root.path(), &mut files, &build).is_err());
    build.files.push(OwnedFile {
        file: name.into(),
        sha256: None,
    });
    check_targets(root.path(), &mut files, &build).unwrap();
    assert!(files[0].existed);
}

#[test]
fn rollback_restores_original_even_when_discarded_binary_cannot_flush() {
    let root = tempfile::tempdir().unwrap();
    let stage = root.path().join("new");
    fs::create_dir(&stage).unwrap();
    let backup = root.path().join("old");
    let target = root.path().join("luciddesk.exe");
    fs::write(&backup, b"old").unwrap();
    fs::write(&target, b"partial").unwrap();
    // The handle allows a move but lacks write access for FlushFileBuffers.
    let partial = OpenOptions::new()
        .read(true)
        .access_mode(GENERIC_READ | DELETE)
        .share_mode(0)
        .open(&target)
        .unwrap();
    assert!(partial.sync_all().is_err());
    let entry = Applied {
        relative: "luciddesk.exe",
        previous: Some(protected_file(&backup, false).unwrap()),
        installed: Some(Installed::Copied(partial)),
    };
    entry.restore(root.path(), &stage).unwrap();
    drop(entry);
    assert_eq!(fs::read(&target).unwrap(), b"old");
}

#[test]
fn busy_backup_directory_does_not_block_finalization() {
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
    let root = tempfile::tempdir().unwrap();
    let work = tempfile::Builder::new()
        .prefix(crate::distribution::UPDATE_WORK_PREFIX)
        .tempdir_in(root.path())
        .unwrap();
    let work = work.path();
    begin_replacement(work).unwrap();
    assert!(work.join(UPDATE_PENDING_MARKER).is_file());
    assert_eq!(
        crate::distribution::interrupted_update(root.path())
            .unwrap()
            .as_deref(),
        Some(work)
    );

    let backup = work.join(BACKUP_FILES);
    let old = backup.join("luciddesk.exe");
    fs::write(&old, b"previous executable").unwrap();
    let _lock = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .share_mode(FILE_SHARE_READ)
        .open(&backup)
        .unwrap();
    assert!(move_marker(&backup, &work.join("backup-completed")).is_err());
    finish_replacement(work).unwrap();
    assert!(work.join("backup-completed").is_file());
    assert!(
        crate::distribution::interrupted_update(root.path())
            .unwrap()
            .is_none()
    );
    assert_eq!(fs::read(old).unwrap(), b"previous executable");
}

#[test]
fn failed_finalization_requires_recovery_and_keeps_the_backup() {
    let root = tempfile::tempdir().unwrap();
    let work = tempfile::Builder::new()
        .prefix(crate::distribution::UPDATE_WORK_PREFIX)
        .tempdir_in(root.path())
        .unwrap();
    fs::create_dir(work.path().join("new")).unwrap();
    fs::create_dir(work.path().join("backup-completed")).unwrap();
    fs::write(root.path().join("updater.exe"), b"old").unwrap();
    fs::write(work.path().join("new/updater.exe"), b"new").unwrap();
    let files = staged(work.path(), &["updater.exe"]);

    assert!(matches!(
        replace(root.path(), work.path(), &files, &old_build()),
        Err(ApplyFailure::RecoveryRequired(_))
    ));
    assert_eq!(
        crate::distribution::interrupted_update(root.path())
            .unwrap()
            .as_deref(),
        Some(work.path())
    );
    assert_eq!(
        fs::read(work.path().join(BACKUP_FILES).join("updater.exe")).unwrap(),
        b"old"
    );
}

#[test]
fn rollback_moves_the_open_file_and_keeps_an_external_replacement() {
    let root = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir_in(root.path()).unwrap();
    let stage = work.path().join("new");
    fs::create_dir(&stage).unwrap();
    let target = root.path().join("updater.exe");
    let backup = work.path().join("backup.exe");
    fs::write(&target, b"old").unwrap();
    fs::write(stage.join("updater.exe"), b"update").unwrap();
    let files = staged(work.path(), &["updater.exe"]);
    let previous = protected_file(&target, false).unwrap();
    move_protected(&previous, &backup, "backup").unwrap();
    move_protected(&files[0].handle, &target, "install").unwrap();

    let external = root.path().join("external.exe");
    fs::write(&external, b"user").unwrap();
    assert!(fs::rename(&external, &target).is_err());
    let mut entry = Applied {
        relative: &files[0].relative,
        previous: Some(previous),
        installed: Some(Installed::Moved(&files[0].handle)),
    };
    move_protected(&files[0].handle, &stage.join("updater.exe"), "rollback new").unwrap();
    entry.installed = None;
    fs::rename(&external, &target).unwrap();
    assert!(entry.restore(root.path(), &stage).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"user");
    assert_eq!(fs::read(&backup).unwrap(), b"old");
}

#[test]
fn extraction_rejects_traversal_duplicate_targets_and_missing_binaries() {
    for entries in [
        vec!["LucidDesk-test/../outside"],
        vec!["LucidDesk-test/data/workspace.db"],
        vec!["LucidDesk-test/updater.exe", "LucidDesk-test/UPDATER.exe"],
        vec![
            "LucidDesk-test/updater.exe",
            "LucidDesk-other/luciddesk.exe",
        ],
        vec!["LucidDesk-test/updater.exe"],
    ] {
        let root = tempfile::tempdir().unwrap();
        let mut file = tempfile::tempfile().unwrap();
        let mut zip = zip::ZipWriter::new(&mut file);
        for name in entries {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"fake").unwrap();
        }
        zip.finish().unwrap();
        file.rewind().unwrap();
        assert!(
            extract(
                &mut file,
                &root.path().join("new"),
                "99.0.1",
                false,
                &|| false
            )
            .is_err()
        );
        assert!(!root.path().join("outside").exists());
    }
}
