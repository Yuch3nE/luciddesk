use crate::{
    ApplyFailure, ApplyResult, Result,
    distribution::{UPDATE_PENDING_MARKER, no_links},
};
use luciddesk_diagnostics::{Level, log};
use serde::Deserialize;
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION, GENERIC_READ, GENERIC_WRITE},
    Storage::FileSystem::{
        DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_RENAME_INFO,
        FILE_SHARE_READ, FileRenameInfo, MOVEFILE_WRITE_THROUGH, MoveFileExW,
        SetFileInformationByHandle,
    },
};

#[derive(Deserialize, PartialEq, Eq)]
pub struct Build {
    pub version: String,
    pub architecture: String,
    pub portable: bool,
    pub files: Vec<OwnedFile>,
}
#[derive(Deserialize, PartialEq, Eq)]
pub struct OwnedFile {
    pub file: String,
    sha256: Option<String>,
}
pub fn build(root: &Path) -> Result<Build> {
    let bytes = fs::read(root.join("build.json"))?;
    parse_build(&bytes)
}

fn parse_build(bytes: &[u8]) -> Result<Build> {
    let mut build: Build = serde_json::from_slice(bytes.trim_prefix(&[0xef, 0xbb, 0xbf]))?;
    for owned in &mut build.files {
        if owned.file.contains('\\') {
            owned.file = owned.file.replace('\\', "/");
        }
    }
    Ok(build)
}

pub struct StagedFile {
    pub relative: String,
    handle: File,
}

fn protected_file(path: &Path, create: bool) -> io::Result<File> {
    let file = OpenOptions::new()
        .write(true)
        .access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .create_new(create)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other(format!(
            "Invalid update file: {}",
            path.display()
        )));
    }
    Ok(file)
}

fn named_file(name: &str, suffix: &str) -> bool {
    name.strip_suffix(suffix).is_some_and(|stem| {
        !stem.is_empty()
            && stem
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            && !matches!(
                stem.to_ascii_uppercase().as_str(),
                "AUX" | "CON" | "PRN" | "NUL"
            )
            && !(stem.len() == 4
                && ["COM", "LPT"]
                    .iter()
                    .any(|s| stem[..3].eq_ignore_ascii_case(s))
                && stem.as_bytes()[3].is_ascii_digit())
    })
}

pub(crate) const REQUIRED_BINARIES: [&str; 4] = [
    "luciddesk.exe",
    "luciddesk-cli.exe",
    "updater.exe",
    "luciddesk_explorer.dll",
];

fn allowed(name: &str) -> bool {
    if REQUIRED_BINARIES.contains(&name) {
        return true;
    }
    matches!(
        name,
        "build.json"
            | "portable"
            | "LICENSE"
            | "protocol.schema.json"
            | "Refresh-App-Icon.ps1"
            | "README.md"
            | "cli.md"
            | "usage.md"
            | "usage.en.md"
            | "brand.md"
            | "installer.md"
            | "portable.md"
            | "CHANGELOG.md"
            | "CHANGELOG.en.md"
            | "PRIVACY.md"
            | "PRIVACY.en.md"
            | "skills/luciddesk-control/SKILL.md"
    ) || name
        .strip_prefix("plugins/")
        .is_some_and(|s| named_file(s, ".dll"))
        || name
            .strip_prefix("skills/luciddesk-control/references/")
            .is_some_and(|s| named_file(s, ".md"))
}

pub fn extract(
    file: &mut File,
    stage: &Path,
    version: &str,
    portable: bool,
    canceled: &impl Fn() -> bool,
) -> Result<Vec<StagedFile>> {
    let mut zip = zip::ZipArchive::new(file)?;
    if zip.len() > 4096 {
        return Err("Oversized ZIP directory".into());
    }
    let mut files = Vec::new();
    let mut remaining = 1024u64 * 1024 * 1024;
    let mut prefix = None;
    let mut staged_build = None;
    let mut buffer = [0; 65536];
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        let name = entry.name()?.replace('\\', "/");
        if name.ends_with('/') {
            continue;
        }
        let (folder, rel) = name.split_once('/').ok_or("Invalid ZIP layout")?;
        if !folder.starts_with("LucidDesk-")
            || prefix.get_or_insert_with(|| folder.to_owned()) != folder
            || !allowed(rel)
            || entry.is_symlink()
            || entry.size() > remaining
        {
            return Err(format!("Invalid ZIP entry: {name}").into());
        }
        let path = stage.join(rel);
        no_links(&path)?;
        fs::create_dir_all(path.parent().unwrap())?;
        let mut out = protected_file(&path, true)?;
        let size = entry.size();
        let mut entry = entry.take(size + 1);
        let mut written = 0;
        loop {
            if canceled() { return Err("Update canceled".into()); }
            let count = entry.read(&mut buffer)?;
            if count == 0 { break; }
            out.write_all(&buffer[..count])?;
            written += count as u64;
        }
        if written != size {
            return Err("Incorrect ZIP entry size".into());
        }
        out.sync_all()?;
        if rel == "build.json" {
            if size > 2 * 1024 * 1024 {
                return Err("Oversized build manifest".into());
            }
            let mut bytes = Vec::new();
            out.rewind()?;
            out.read_to_end(&mut bytes)?;
            staged_build = Some(parse_build(&bytes)?);
        }
        remaining -= size;
        files.push(StagedFile {
            relative: rel.to_owned(),
            handle: out,
        });
    }
    for required in REQUIRED_BINARIES {
        if !files.iter().any(|file| file.relative == required) {
            return Err(format!("Missing {required}").into());
        }
    }
    let b = staged_build.ok_or("Missing build.json")?;
    if b.version != version
        || b.architecture != "windows-x64"
        || b.portable != portable
        || files.iter().any(|file| file.relative == "portable") != portable
    {
        return Err("ZIP does not match this installation".into());
    }
    Ok(files)
}

fn owns_target(rel: &str, build: &Build) -> bool {
    !rel.contains('/')
        || build
            .files
            .iter()
            .any(|file| file.file.eq_ignore_ascii_case(rel))
}

pub fn check_targets<'a>(
    root: &Path,
    files: impl IntoIterator<Item = &'a str>,
    build: &Build,
) -> Result<()> {
    for rel in files {
        let target = root.join(rel);
        no_links(&target)?;
        if !owns_target(rel, build) && target.try_exists()? {
            return Err(format!("Existing user file: {}", target.display()).into());
        }
    }
    Ok(())
}

fn wide_path(path: &Path) -> io::Result<Vec<u16>> {
    // Canonicalize the parent for Win32 long path support, even if the target is absent.
    let parent = path.parent().unwrap().canonicalize()?;
    Ok(parent
        .join(path.file_name().unwrap())
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect())
}

fn move_marker(from: &Path, to: &Path) -> io::Result<()> {
    let from = wide_path(from)?;
    let to = wide_path(to)?;
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn move_protected(file: &File, target: &Path, operation: &str) -> io::Result<()> {
    let start = Instant::now();
    no_links(target)?;
    let checked = Instant::now();
    let name = wide_path(target)?;
    let name_offset = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let size = (name_offset + name.len() * size_of::<u16>()).max(size_of::<FILE_RENAME_INFO>());
    let mut buffer = vec![0usize; size.div_ceil(size_of::<usize>())];
    let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // The zeroed flags forbid replacement. Win32 takes the byte count excluding the NUL.
    unsafe {
        (*info).FileNameLength = ((name.len() - 1) * size_of::<u16>()) as u32;
        let destination = buffer
            .as_mut_ptr()
            .cast::<u8>()
            .add(name_offset)
            .cast::<u16>();
        std::ptr::copy_nonoverlapping(name.as_ptr(), destination, name.len());
    }
    let renaming = Instant::now();
    let renamed = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileRenameInfo,
            info.cast(),
            size as u32,
        )
    };
    let error = (renamed == 0).then(io::Error::last_os_error);
    let finished = Instant::now();
    if (finished - start).as_millis() >= 250 {
        log(Level::Warn, "update.apply", &format!(
            "Slow file move for {} ({operation}): path check {} ms, path preparation {} ms, rename {} ms",
            target.file_name().unwrap().to_string_lossy(),
            (checked - start).as_millis(),
            (renaming - checked).as_millis(),
            (finished - renaming).as_millis(),
        ));
    }
    error.map_or(Ok(()), Err)
}

enum Installed<'a> {
    Moved(&'a File),
    Copied(File),
}

impl Installed<'_> {
    fn handle(&self) -> &File {
        match self {
            Self::Moved(file) => file,
            Self::Copied(file) => file,
        }
    }
}

// Use the protected handles throughout so verification never reopens a path.
fn verify_copy(mut source: &File, mut output: &File, expected: u64) -> io::Result<()> {
    if output.metadata()?.len() != expected {
        return Err(io::Error::other("Unexpected installed binary size"));
    }
    output.rewind()?;
    source.rewind()?;
    let mut original = vec![0u8; 32 * 1024];
    let mut installed = vec![0u8; 32 * 1024];
    loop {
        let n = source.read(&mut original)?;
        if n == 0 {
            return Ok(());
        }
        output.read_exact(&mut installed[..n])?;
        if original[..n] != installed[..n] {
            return Err(io::Error::other("Installed binary mismatch"));
        }
    }
}

struct Applied<'a> {
    relative: &'a str,
    previous: Option<File>,
    installed: Option<Installed<'a>>,
}

impl Applied<'_> {
    fn copy_image(&mut self, mut source: &File, target: &Path) -> io::Result<()> {
        let start = Instant::now();
        source.rewind()?;
        let expected = source.metadata()?.len();
        no_links(target)?;
        // Never open an existing path for writing. Keep the new file exclusive
        // and record its handle before writing so partial copies can roll back.
        let output = retry_application_file(self.relative, || {
            OpenOptions::new()
                .write(true)
                .access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .create_new(true)
                .open(target)
        })?;
        let mut out = self.installed.insert(Installed::Copied(output)).handle();
        let opened = Instant::now();
        if io::copy(&mut source, &mut out)? != expected {
            return Err(io::Error::other("Incomplete binary copy"));
        }
        let written = Instant::now();
        out.sync_all()?;
        let synced = Instant::now();
        verify_copy(source, out, expected)?;
        log(
            Level::Info,
            "update.apply",
            &format!(
                "Verified copy of {}: create {} ms, write {} ms, flush {} ms, compare {} ms",
                self.relative,
                (opened - start).as_millis(),
                (written - opened).as_millis(),
                (synced - written).as_millis(),
                synced.elapsed().as_millis(),
            ),
        );
        Ok(())
    }

    fn restore(&self, root: &Path, stage: &Path) -> io::Result<()> {
        if let Some(installed) = &self.installed {
            let file = installed.handle();
            let target = match installed {
                Installed::Moved(_) => stage.join(self.relative),
                Installed::Copied(_) => stage.join(format!("{}.rollback", self.relative)),
            };
            move_protected(file, &target, "rollback new")?;
            file.sync_all()?;
        }
        if let Some(previous) = &self.previous {
            move_protected(previous, &root.join(self.relative), "restore backup")?;
            previous.sync_all()?;
        }
        Ok(())
    }
}

fn retry_application_file<T>(relative: &str, mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    if relative != "luciddesk.exe" { return operation(); }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let result = operation();
        if std::time::Instant::now() >= deadline
            || !result.as_ref().is_err_and(|error| {
                error.raw_os_error().is_some_and(|code| {
                    matches!(code as u32, ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
                })
            })
        {
            return result;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

fn matches_digest(mut file: &File, expected: &str) -> io::Result<bool> {
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buffer = [0; 65536];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 { break; }
        digest.update(&buffer[..read]);
    }
    let actual: String = digest.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(actual.eq_ignore_ascii_case(expected))
}

const BACKUP_FILES: &str = "backup-files";

fn begin_replacement(work: &Path) -> io::Result<()> {
    // Publish the same path that older clients check, but never rename a tree
    // containing recently loaded binaries to mark the transaction complete.
    fs::create_dir(work.join(BACKUP_FILES))?;
    let pending = work.join("backup-preparing");
    File::create_new(&pending)?.sync_all()?;
    move_marker(&pending, &work.join(UPDATE_PENDING_MARKER))
}

fn finish_replacement(work: &Path) -> io::Result<()> {
    move_marker(&work.join(UPDATE_PENDING_MARKER), &work.join("backup-completed"))
}

fn backup_target(target: &Path, backup: &Path, rel: &str, build: &Build) -> Result<Option<File>> {
    if !owns_target(rel, build) {
        return Ok(None);
    }
    let previous = match retry_application_file(rel, || protected_file(target, false)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Could not open {}: {error}", target.display()).into()),
    };
    let saved = backup.join(rel);
    fs::create_dir_all(saved.parent().unwrap())?;
    retry_application_file(rel, || move_protected(&previous, &saved, "backup"))?;
    // The caller records the handle for rollback before flushing the backup.
    Ok(Some(previous))
}

pub fn replace(root: &Path, work: &Path, files: &[StagedFile], build: &Build) -> ApplyResult {
    let backup = work.join(BACKUP_FILES);
    let stage = work.join("new");
    begin_replacement(work).map_err(|error| ApplyFailure::Restartable(error.into()))?;
    let mut applied = Vec::new();
    let mut install = || -> Result<()> {
        let incoming: HashSet<_> = files.iter().map(|file| file.relative.to_ascii_lowercase()).collect();
        for owned in &build.files {
            let rel = owned.file.as_str();
            let Some(digest) = owned.sha256.as_deref() else { continue; };
            if !allowed(rel) || incoming.contains(&rel.to_ascii_lowercase()) { continue; }
            let target = root.join(rel);
            if no_links(&target).is_err() || !target.is_file() { continue; }
            let previous = match protected_file(&target, false) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            if !matches_digest(&previous, digest)? { continue; }
            let saved = backup.join(rel);
            fs::create_dir_all(saved.parent().unwrap())?;
            move_protected(&previous, &saved, "retire")?;
            applied.push(Applied { relative: rel, previous: Some(previous), installed: None });
            applied.last().unwrap().previous.as_ref().unwrap().sync_all()?;
        }
        for file in files {
            let rel = &file.relative;
            let binary = rel.rsplit_once('.').is_some_and(|(_, ext)| {
                ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("dll")
            });
            let preparing = Instant::now();
            if binary {
                log(Level::Info, "update.apply", &format!("Preparing backup of {rel}"));
            }
            let target = root.join(rel);
            no_links(&target)?;
            fs::create_dir_all(target.parent().unwrap())?;
            applied.push(Applied {
                relative: rel,
                previous: backup_target(&target, &backup, rel, build)?,
                installed: None,
            });
            let entry = applied.last_mut().unwrap();
            if let Some(previous) = &entry.previous {
                previous.sync_all()?;
            }
            if binary {
                // Renaming a staged EXE or DLL into place can stall on Windows 10.
                log(
                    Level::Info,
                    "update.apply",
                    &format!("Installing {rel} by copy, backup took {} ms", preparing.elapsed().as_millis()),
                );
                entry.copy_image(&file.handle, &target)
                    .map_err(|error| format!("Could not copy {}: {error}", target.display()))?;
                continue;
            }
            move_protected(&file.handle, &target, "install")
                .map_err(|error| format!("Could not update {}: {error}", target.display()))?;
            entry.installed = Some(Installed::Moved(&file.handle));
            file.handle.sync_all()?;
        }
        Ok(())
    };
    let result = install();
    if let Err(error) = &result {
        let mut recovery_error = None;
        for entry in applied.iter().rev() {
            if let Err(recovery) = entry.restore(root, &stage) {
                recovery_error.get_or_insert(recovery);
            }
        }
        if let Some(recovery) = recovery_error {
            return Err(ApplyFailure::RecoveryRequired(
                format!(
                    "{error}. Rollback failed: {recovery}. Recovery folder: {}",
                    work.display()
                )
                .into(),
            ));
        }
    }
    // Keep the copied binaries and their backups protected until the marker is retired.
    log(Level::Info, "update.apply", "Finalizing ZIP recovery marker");
    if let Err(error) = finish_replacement(work) {
        return Err(ApplyFailure::RecoveryRequired(
            format!(
                "Could not finalize the update: {error}. Recovery folder: {}",
                work.display()
            )
            .into(),
        ));
    }
    log(Level::Info, "update.apply", "ZIP recovery marker retired");
    result.map_err(ApplyFailure::Restartable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Seek, Write};
    #[test]
    fn zip_upgrades_protect_the_staged_payload_and_preserve_data() {
        for portable in [true, false] {
            let root = tempfile::tempdir().unwrap();
            let work = tempfile::Builder::new()
                .prefix(crate::distribution::UPDATE_WORK_PREFIX)
                .tempdir_in(root.path())
                .unwrap();
            let stage = work.path().join("new");
            let mut file = tempfile::tempfile().unwrap();
            let mut zip = zip::ZipWriter::new(&mut file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for name in [
                "luciddesk.exe",
                "updater.exe",
                "luciddesk_explorer.dll",
                "luciddesk-cli.exe",
                "build.json",
                "portable",
            ] {
                if name == "portable" && !portable {
                    continue;
                }
                zip.start_file(format!("LucidDesk-99.0.1/{name}"), options)
                    .unwrap();
                if name == "build.json" {
                    serde_json::to_writer(&mut zip,&serde_json::json!({"version":"99.0.1","architecture":"windows-x64","portable":portable,"files":[]})).unwrap();
                } else {
                    zip.write_all(b"new").unwrap();
                }
            }
            zip.finish().unwrap();
            file.rewind().unwrap();
            let paths = extract(&mut file, &stage, "99.0.1", portable, &|| false).unwrap();
            fs::create_dir(root.path().join("data")).unwrap();
            fs::write(root.path().join("data/workspace.db"), b"layout").unwrap();
            let updater = root.path().join("updater.exe");
            fs::write(&updater, b"old").unwrap();
            let build = build(&stage).unwrap();
            assert!(fs::write(stage.join("updater.exe"), b"changed").is_err());
            assert!(fs::rename(stage.join("updater.exe"), stage.join("renamed.exe")).is_err());
            replace(root.path(), work.path(), &paths, &build).unwrap();
            drop(paths);
            assert!(
                crate::distribution::interrupted_update(root.path())
                    .unwrap()
                    .is_none()
            );
            for name in REQUIRED_BINARIES {
                assert_eq!(fs::read(root.path().join(name)).unwrap(), b"new");
                assert_eq!(fs::read(stage.join(name)).unwrap(), b"new");
            }
            assert!(!stage.join("build.json").exists());
            assert_eq!(root.path().join("portable").exists(), portable);
            assert_eq!(
                fs::read(root.path().join("data/workspace.db")).unwrap(),
                b"layout"
            );
        }
    }
    #[test]
    fn refuses_non_distribution_paths() {
        for name in [
            "../luciddesk.exe",
            "data/workspace.db",
            "plugins/../../outside.dll",
            "plugins/con.dll",
            "plugins/COM1.dll",
            "plugins/foo.dll:stream",
        ] {
            assert!(!allowed(name));
        }
    }
}

#[cfg(test)]
mod failure_tests {
    use super::*;
    use std::io::{Seek, Write};
    use std::os::windows::fs::OpenOptionsExt;

    fn old_build() -> Build {
        Build {
            version: "1.0.0".into(),
            architecture: "windows-x64".into(),
            portable: false,
            files: vec![],
        }
    }

    fn staged(work: &Path, paths: &[&str]) -> Vec<StagedFile> {
        paths
            .iter()
            .map(|relative| StagedFile {
                relative: (*relative).to_owned(),
                handle: protected_file(&work.join("new").join(relative), false).unwrap(),
            })
            .collect()
    }

    #[test]
    fn binary_verification_rejects_modified_truncated_or_extended_copies() {
        let mut source = tempfile::tempfile().unwrap();
        source.write_all(b"abc").unwrap();
        for bytes in [b"abd".as_slice(), b"ab", b"abcd"] {
            let mut output = tempfile::tempfile().unwrap();
            output.write_all(bytes).unwrap();
            assert!(verify_copy(&source, &output, 3).is_err());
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
        let mut entry = Applied { relative: name, previous: Some(previous), installed: None };
        let source = stage.join(name);
        fs::write(&source, b"incoming").unwrap();
        // The write-only source fails on its first read after the target is created.
        let unreadable = OpenOptions::new().write(true).open(&source).unwrap();
        assert!(entry.copy_image(&unreadable, &target).is_err());
        let Some(Installed::Copied(handle)) = &mut entry.installed else {
            panic!("missing output handle")
        };
        handle.write_all(b"partial").unwrap();
        assert!(fs::read(&target).is_err());
        assert!(fs::write(&target, b"concurrent write").is_err());
        entry.restore(root.path(), &stage).unwrap();
        drop(entry);
        assert_eq!(fs::read(&target).unwrap(), b"original executable");
        assert_eq!(fs::read(stage.join("updater.exe.rollback")).unwrap(), b"partial");
        assert_eq!(fs::read(&source).unwrap(), b"incoming");
    }

    #[test]
    fn binary_copy_rewinds_source_and_does_not_overwrite_an_intervening_file() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("updater.exe");
        let mut source = tempfile::tempfile().unwrap();
        let content: Vec<u8> = (0u8..=250).cycle().take(90_001).collect();
        source.write_all(&content).unwrap();
        let mut entry = Applied { relative: "updater.exe", previous: None, installed: None };
        let other = root.path().join("user.exe");
        fs::write(&other, b"user").unwrap();
        assert!(entry.copy_image(&source, &other).is_err());
        assert!(entry.installed.is_none());
        assert_eq!(fs::read(&other).unwrap(), b"user");
        entry.copy_image(&source, &path).unwrap();
        assert!(fs::read(&path).is_err());
        drop(entry);
        assert_eq!(fs::read(&path).unwrap(), content);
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
            let _lock = fail.then(|| fs::OpenOptions::new().read(true).share_mode(1).open(&target).unwrap());
            let build = parse_build(&serde_json::to_vec(&serde_json::json!({
                "version": "1.0.0", "architecture": "windows-x64", "portable": false,
                "files": [
                    {"file": r"plugins\obsolete.dll", "sha256": DIGEST},
                    {"file": r"plugins\modified.dll", "sha256": DIGEST},
                ],
            })).unwrap()).unwrap();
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
        let lock = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&path).unwrap();
        assert_eq!(protected_file(&path, false).unwrap_err().raw_os_error(), Some(ERROR_SHARING_VIOLATION as i32));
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
        let paths = ["plugins/custom.dll"];
        assert!(check_targets(root.path(), paths, &old_build()).is_err());
        let build = parse_build(br#"{"version":"1.0.0","architecture":"windows-x64","portable":false,"files":[{"file":"plugins\\custom.dll"}]}"#).unwrap();
        assert!(check_targets(root.path(), paths, &build).is_ok());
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
        check_targets(root.path(), paths, &build).unwrap();
        let user_file = root.path().join(paths[1]);
        fs::write(&user_file, b"user").unwrap();

        let files = staged(work.path(), &paths);
        assert!(matches!(
            replace(root.path(), work.path(), &files, &build),
            Err(ApplyFailure::Restartable(_))
        ));
        assert_eq!(fs::read(&user_file).unwrap(), b"user");
        assert_eq!(fs::read(&updater).unwrap(), b"old updater");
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
        assert_eq!(crate::distribution::interrupted_update(root.path()).unwrap().as_deref(), Some(work));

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
        assert!(crate::distribution::interrupted_update(root.path()).unwrap().is_none());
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
            assert!(extract(&mut file, &root.path().join("new"), "99.0.1", false, &|| false).is_err());
            assert!(!root.path().join("outside").exists());
        }
    }
}
