//! Replace ZIP payloads under protected handles and roll back in reverse order.
use super::{Build, StagedFile, allowed, protected_file, update_options};
use crate::{
    ApplyFailure, ApplyResult, Result,
    distribution::{UPDATE_PENDING_MARKER, no_links},
    log_apply, sharing_conflict,
};
use luciddesk_diagnostics::{Level, log};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Seek},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_RENAME_INFO, FileRenameInfo, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    SetFileInformationByHandle,
};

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
    let size_bytes = u32::try_from(size).map_err(|_| io::Error::other("Update path too long"))?;
    let name_bytes = u32::try_from((name.len() - 1) * size_of::<u16>())
        .map_err(|_| io::Error::other("Update path too long"))?;
    let mut buffer = vec![0usize; size.div_ceil(size_of::<usize>())];
    let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // The zeroed flags forbid replacement. Win32 takes the byte count excluding the NUL.
    unsafe {
        (*info).FileNameLength = name_bytes;
        let destination = (&raw mut (*info).FileName).cast::<u16>();
        std::ptr::copy_nonoverlapping(name.as_ptr(), destination, name.len());
    }
    let renaming = Instant::now();
    let renamed = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileRenameInfo,
            info.cast(),
            size_bytes,
        )
    };
    let error = (renamed == 0).then(io::Error::last_os_error);
    let finished = Instant::now();
    if (finished - start).as_millis() >= 250 {
        log(
            Level::Warn,
            "update.apply",
            &format!(
                "Slow file move for {} ({operation}): path check {} ms, path preparation {} ms, rename {} ms",
                target.file_name().unwrap().to_string_lossy(),
                (checked - start).as_millis(),
                (renaming - checked).as_millis(),
                (finished - renaming).as_millis(),
            ),
        );
    }
    error.map_or(Ok(()), Err)
}

enum Installed<'a> {
    Kept(File),
    Moved(&'a File),
    Copied(File),
}

impl Installed<'_> {
    fn handle(&self) -> &File {
        match self {
            Self::Moved(file) => file,
            Self::Kept(file) | Self::Copied(file) => file,
        }
    }
}

impl StagedFile {
    // Compare through protected handles. Extraction already checked the source length.
    fn matches(&self, mut other: &File, buffer: &mut [u8]) -> io::Result<bool> {
        if other.metadata()?.len() != self.size {
            return Ok(false);
        }
        let mut source = &self.handle;
        source.rewind()?;
        other.rewind()?;
        assert!(buffer.len() >= 2);
        let (left, right) = buffer.split_at_mut(buffer.len() / 2);
        let mut remaining = usize::try_from(self.size).map_err(io::Error::other)?;
        while remaining > 0 {
            let n = remaining.min(left.len());
            source.read_exact(&mut left[..n])?;
            other.read_exact(&mut right[..n])?;
            if left[..n] != right[..n] {
                return Ok(false);
            }
            remaining -= n;
        }
        Ok(true)
    }
}

struct Applied<'a> {
    relative: &'a str,
    previous: Option<File>,
    installed: Option<Installed<'a>>,
}

impl<'a> Applied<'a> {
    fn new(relative: &'a str) -> Self {
        Self {
            relative,
            previous: None,
            installed: None,
        }
    }

    fn backup(&mut self, file: File, backup: &Path, operation: &str) -> io::Result<()> {
        let saved = backup.join(self.relative);
        if self.relative.contains('/') {
            fs::create_dir_all(saved.parent().unwrap())?;
        }
        retry_application_file(self.relative, || move_protected(&file, &saved, operation))?;
        // Record the move even when the subsequent flush fails.
        self.previous.insert(file).sync_all()
    }

    fn copy_image(
        &mut self,
        file: &StagedFile,
        target: &Path,
        buffer: &mut [u8],
    ) -> io::Result<()> {
        let start = Instant::now();
        let mut source = &file.handle;
        source.rewind()?;
        no_links(target)?;
        // Never open an existing path for writing. Keep the new file exclusive
        // and record its handle before writing so partial copies can roll back.
        let output = retry_application_file(self.relative, || {
            update_options().share_mode(0).create_new(true).open(target)
        })?;
        let mut out = self.installed.insert(Installed::Copied(output)).handle();
        let opened = Instant::now();
        if io::copy(&mut source, &mut out)? != file.size {
            return Err(io::Error::other("Incomplete binary copy"));
        }
        let written = Instant::now();
        out.sync_all()?;
        let synced = Instant::now();
        if !file.matches(out, buffer)? {
            return Err(io::Error::other("Installed binary mismatch"));
        }
        log_apply(&format!(
            "Verified copy of {}: create {} ms, write {} ms, flush {} ms, compare {} ms",
            self.relative,
            (opened - start).as_millis(),
            (written - opened).as_millis(),
            (synced - written).as_millis(),
            synced.elapsed().as_millis(),
        ));
        Ok(())
    }

    fn restore(&self, root: &Path, stage: &Path) -> io::Result<()> {
        if let Some(installed) = &self.installed {
            let file = installed.handle();
            let target = match installed {
                Installed::Kept(_) => return Ok(()),
                Installed::Moved(_) => stage.join(self.relative),
                Installed::Copied(_) => stage.join(format!("{}.rollback", self.relative)),
            };
            // This file is discarded. A failed flush (e.g. disk full) must
            // never prevent us from putting the original executable back.
            move_protected(file, &target, "rollback new")?;
        }
        if let Some(previous) = &self.previous {
            move_protected(previous, &root.join(self.relative), "restore backup")?;
            previous.sync_all()?;
        }
        Ok(())
    }
}

fn retry_application_file<T>(
    relative: &str,
    mut operation: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    if relative != "luciddesk.exe" {
        return operation();
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match operation() {
            Err(e) if sharing_conflict(&e) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            result => return result,
        }
    }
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
    move_marker(
        &work.join(UPDATE_PENDING_MARKER),
        &work.join("backup-completed"),
    )
}

fn open_previous(target: &Path, rel: &str) -> Result<Option<File>> {
    match retry_application_file(rel, || protected_file(target, false)) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Could not open {}: {error}", target.display()).into()),
    }
}

fn retire_obsolete<'a>(
    root: &Path,
    backup: &Path,
    files: &[StagedFile],
    build: &'a Build,
    applied: &mut Vec<Applied<'a>>,
    buffer: &mut [u8],
) -> Result<()> {
    let incoming: HashSet<_> = files
        .iter()
        .map(|file| file.relative.to_ascii_lowercase())
        .collect();
    for owned in &build.files {
        let rel = owned.file.as_str();
        let Some(digest) = owned.sha256.as_deref() else {
            continue;
        };
        if !allowed(rel) || incoming.contains(&rel.to_ascii_lowercase()) {
            continue;
        }
        let target = root.join(rel);
        if no_links(&target).is_err() || !target.is_file() {
            continue;
        }
        if let Some(previous) = open_previous(&target, rel)?
            && crate::release::matches_digest(&previous, digest, buffer, &|| false)?
        {
            applied
                .push_mut(Applied::new(rel))
                .backup(previous, backup, "retire")?;
        }
    }
    Ok(())
}

pub fn replace(root: &Path, work: &Path, files: &[StagedFile], build: &Build) -> ApplyResult {
    let backup = work.join(BACKUP_FILES);
    let stage = work.join("new");
    begin_replacement(work).map_err(|error| ApplyFailure::Restartable(error.into()))?;
    let mut applied = Vec::with_capacity(files.len());
    let mut install = || -> Result<()> {
        let mut buffer = vec![0; 64 * 1024];
        retire_obsolete(root, &backup, files, build, &mut applied, &mut buffer)?;
        for file in files {
            let rel = &file.relative;
            let binary = file.is_binary();
            let preparing = Instant::now();
            if binary {
                log_apply(&format!("Preparing backup of {rel}"));
            }
            let target = root.join(rel);
            no_links(&target)?;
            let entry = applied.push_mut(Applied::new(rel));
            // Only preflight-approved paths may be replaced. Keep identical documents
            // locked through finalization without moving or flushing either copy.
            if file.existed
                && let Some(previous) = open_previous(&target, rel)?
            {
                if !binary && file.matches(&previous, &mut buffer)? {
                    entry.installed = Some(Installed::Kept(previous));
                    continue;
                }
                entry.backup(previous, &backup, "backup")?;
            } else if rel.contains('/') {
                fs::create_dir_all(target.parent().unwrap())?;
            }
            if binary {
                // Renaming a staged EXE or DLL into place can stall on Windows 10.
                log_apply(&format!(
                    "Installing {rel} by copy, backup took {} ms",
                    preparing.elapsed().as_millis()
                ));
                entry
                    .copy_image(file, &target, &mut buffer)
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
    log_apply("Finalizing ZIP recovery marker");
    if let Err(error) = finish_replacement(work) {
        return Err(ApplyFailure::RecoveryRequired(
            format!(
                "Could not finalize the update: {error}. Recovery folder: {}",
                work.display()
            )
            .into(),
        ));
    }
    log_apply("ZIP recovery marker retired");
    result.map_err(ApplyFailure::Restartable)
}

#[cfg(test)]
#[path = "transaction_tests.rs"]
mod failure_tests;
