//! Freeze standalone inputs before inspecting, comparing, exporting or restoring them.
use super::{HistoryError, records};
use crate::{WorkspaceStore, check_backup_space};
use std::{
    fs::File,
    path::{Path, PathBuf},
};

pub const STAGED_BACKUP: &str = "restore.db";

/// Check for an absolute path without embedded control characters or alternate streams.
///
/// # Errors
/// Returns `InvalidPath` for an unsupported path.
pub fn validate_backup_path(path: &Path) -> Result<(), HistoryError> {
    if !path.is_absolute() || path.to_string_lossy().contains(['\0', '\r', '\n'])
        || path.components().any(|part| matches!(part, std::path::Component::Normal(name) if name.to_string_lossy().contains(':')))
    {
        return Err(HistoryError::InvalidPath);
    }
    Ok(())
}

/// The live database and preferences are never valid snapshot inputs.
#[derive(Debug)]
pub struct BackupPaths {
    workspace: Option<PathBuf>,
    config: Option<PathBuf>,
}

impl BackupPaths {
    #[must_use]
    pub fn new(workspace: Option<PathBuf>, config: Option<PathBuf>) -> Self {
        Self { workspace, config }
    }

    fn reserved_name(path: &Path) -> bool {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_ascii_lowercase());
        name.as_deref().is_some_and(|name| {
            matches!(
                name,
                "workspace.db" | "workspace.db-wal" | "workspace.db-shm" | "config.toml"
            )
        })
    }

    fn live_path(&self, path: &Path, resolved: Option<&Path>) -> bool {
        [self.workspace.as_deref(), self.config.as_deref()]
            .into_iter()
            .flatten()
            .any(|live| {
                live == path
                    || resolved
                        .is_some_and(|target| live.canonicalize().ok().as_deref() == Some(target))
            })
    }

    #[must_use]
    pub fn reserved(&self, path: &Path) -> bool {
        if Self::reserved_name(path) {
            return true;
        }
        let resolved = path.canonicalize().ok();
        self.live_path(path, resolved.as_deref())
            || resolved.as_deref().is_some_and(Self::reserved_name)
    }

    /// Copy a standalone source into a temporary directory, retaining no open source handle.
    ///
    /// # Errors
    /// Reports invalid or live paths, non-standalone sources and copy failures.
    pub fn stage(&self, path: &Path) -> Result<tempfile::TempDir, HistoryError> {
        self.stage_with_source(path).map(|(temporary, _)| temporary)
    }

    /// Open a standalone source. On Windows the handle excludes writers and replacement.
    ///
    /// # Errors
    /// Reports invalid or live paths, non-standalone sources and open failures.
    pub fn open_source(&self, path: &Path) -> Result<File, HistoryError> {
        validate_backup_path(path)?;
        if Self::reserved_name(path) {
            return Err(HistoryError::ReservedPath);
        }
        let resolved = path.canonicalize()?;
        if Self::reserved_name(&resolved) || self.live_path(path, Some(&resolved)) {
            return Err(HistoryError::ReservedPath);
        }
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
            options.share_mode(FILE_SHARE_READ);
        }
        let input = options.open(&resolved)?;
        let metadata = input.metadata()?;
        let mut wal = resolved.into_os_string();
        wal.push("-wal");
        if !metadata.is_file() || Path::new(&wal).try_exists()? {
            return Err(HistoryError::NotStandalone);
        }
        Ok(input)
    }

    /// Keep the source handle alive until the caller finishes using the frozen copy.
    ///
    /// # Errors
    /// Reports invalid paths, size changes during copying, space errors and I/O failures.
    pub fn stage_with_source(
        &self,
        path: &Path,
    ) -> Result<(tempfile::TempDir, File), HistoryError> {
        use std::io::{BufReader, Read};
        let input = self.open_source(path)?;
        let expected = input.metadata()?.len();
        let temporary = tempfile::tempdir()?;
        check_backup_space(temporary.path(), expected)?;
        let mut output = std::fs::File::create(temporary.path().join(STAGED_BACKUP))?;
        let mut reader = BufReader::with_capacity(256 * 1024, (&input).take(expected));
        let copied = std::io::copy(&mut reader, &mut output)?;
        if copied != expected || input.metadata()?.len() != expected {
            return Err(HistoryError::NotStandalone);
        }
        Ok((temporary, input))
    }

    /// Compare only a fully validated, frozen backup against a captured snapshot.
    ///
    /// # Errors
    /// Reports staging, validation and database comparison failures.
    pub fn matches_snapshot(
        &self,
        path: &Path,
        snapshot: &WorkspaceStore,
    ) -> Result<bool, HistoryError> {
        let (staged, _source) = self.stage_with_source(path)?;
        let (backup, _) = WorkspaceStore::validate_backup(&staged.path().join(STAGED_BACKUP))?;
        Ok(backup.same_backup_content(snapshot)?)
    }

    /// Only skip automatic creation when the most recent record is restorable
    /// and equal. Any scan, staging or comparison failure requires a fresh copy.
    #[must_use]
    pub fn latest_matches(&self, directory: &Path, snapshot: &WorkspaceStore) -> bool {
        records(directory)
            .ok()
            .and_then(|rows| rows.into_iter().next())
            .is_some_and(|row| self.matches_snapshot(&row.path, snapshot).unwrap_or(false))
    }
}

/// Protect a held source from replacement through an alias or hard link.
///
/// # Errors
/// Returns `SourceIsDestination` for aliases, or an I/O error if identity cannot be checked.
#[cfg(windows)]
pub fn ensure_distinct_backup_destination(
    source_path: &Path,
    source: &File,
    destination: &Path,
) -> Result<(), HistoryError> {
    use std::{
        io,
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    };
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };

    fn identity(file: &File) -> io::Result<Option<(u32, u32, u32)>> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // Some virtual filesystems report a zero file index for every entry.
        Ok(
            (info.nFileIndexHigh != 0 || info.nFileIndexLow != 0).then_some((
                info.dwVolumeSerialNumber,
                info.nFileIndexHigh,
                info.nFileIndexLow,
            )),
        )
    }

    let destination_file = match std::fs::OpenOptions::new().access_mode(0).open(destination) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let same = match (identity(source)?, identity(&destination_file)?) {
        (Some(source_id), Some(destination_id)) => source_id == destination_id,
        _ => match (source_path.canonicalize(), destination.canonicalize()) {
            (Ok(source_canonical), Ok(destination_canonical)) => {
                source_canonical == destination_canonical
            }
            _ => false,
        },
    };
    if same {
        return Err(HistoryError::SourceIsDestination);
    }
    Ok(())
}
