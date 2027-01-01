//! Discovery, publication and retention of workspace backup snapshots.
//! A filename alone never grants permission to prune a file. The embedded
//! ownership marker must also match its current filename.

mod source;
#[cfg(test)]
mod tests;
#[cfg(windows)]
pub use source::ensure_distinct_backup_destination;
pub use source::{BackupPaths, STAGED_BACKUP, validate_backup_path};

use crate::{StoreError, WorkspaceStore};
use std::{
    fmt, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Failures that a caller may want to report separately from database errors.
#[derive(Debug)]
pub enum HistoryError {
    InvalidPath,
    ReservedPath,
    NotStandalone,
    SourceIsDestination,
    Io(io::Error),
    Store(StoreError),
}

impl fmt::Display for HistoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath => f.write_str("Invalid backup path"),
            Self::ReservedPath => f.write_str("Backup path is reserved for live data"),
            Self::NotStandalone => f.write_str("Backup source is not a standalone database"),
            Self::SourceIsDestination => {
                f.write_str("Backup source and destination refer to the same file")
            }
            Self::Io(error) => error.fmt(f),
            Self::Store(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for HistoryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Store(error) => Some(error),
            _ => None,
        }
    }
}

impl From<StoreError> for HistoryError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<io::Error> for HistoryError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupKind {
    Automatic,
    Manual,
    BeforeRestore,
}

impl BackupKind {
    fn prefix(self) -> &'static str {
        match self {
            Self::Automatic => "auto",
            Self::Manual => "manual",
            Self::BeforeRestore => "before-restore",
        }
    }
}

/// An unlocalized record. Keep timestamps intact for stable sorting and let
/// the user interface choose how to format them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupRecord {
    pub path: PathBuf,
    pub modified: Option<SystemTime>,
    pub kind: BackupKind,
    pub bytes: u64,
}

/// Read newest first. Missing directories represent an empty history.
///
/// # Errors
/// Reports directory and entry metadata failures, except files removed during the scan.
pub fn records(directory: &Path) -> io::Result<Vec<BackupRecord>> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut result = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "db") {
            continue;
        }
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if !metadata.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let candidate = if name.starts_with("auto-") {
            BackupKind::Automatic
        } else if name.starts_with("before-restore-") {
            BackupKind::BeforeRestore
        } else {
            BackupKind::Manual
        };
        // Older files, renamed copies and unreadable manifests stay user-owned.
        let kind = if candidate != BackupKind::Manual
            && WorkspaceStore::is_managed_backup(&path).unwrap_or(false)
        {
            candidate
        } else {
            BackupKind::Manual
        };
        let modified = metadata.modified().ok();
        result.push(BackupRecord {
            path,
            modified,
            kind,
            bytes: metadata.len(),
        });
    }
    result.sort_by(|a, b| {
        b.modified
            .unwrap_or(SystemTime::UNIX_EPOCH)
            .cmp(&a.modified.unwrap_or(SystemTime::UNIX_EPOCH))
            .then_with(|| b.path.cmp(&a.path))
    });
    Ok(result)
}

/// Reserve a slot for the snapshot just published even when the system clock
/// moves backwards. A missing or unmanaged protected file prevents any pruning.
/// Returns the number of files that could not be removed.
///
/// # Errors
/// Reports an unreadable history before attempting to delete any entries.
pub fn prune(
    directory: &Path,
    kind: BackupKind,
    keep: usize,
    protected: &Path,
) -> io::Result<usize> {
    if kind == BackupKind::Manual {
        return Ok(0);
    }
    let history = records(directory)?;
    if !history
        .iter()
        .any(|r| r.kind == kind && r.path == protected)
    {
        return Ok(0);
    }
    let mut failed = 0;
    for record in history
        .into_iter()
        .filter(|r| r.kind == kind && r.path != protected)
        .skip(keep.saturating_sub(1))
    {
        if std::fs::remove_file(record.path).is_err() {
            failed += 1;
        }
    }
    Ok(failed)
}

/// A suggested backup filename with local wall-clock time on Windows.
#[cfg(windows)]
#[must_use]
pub fn snapshot_name(label: &str) -> String {
    let mut time = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    unsafe {
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&raw mut time);
    }
    format!(
        "{label}-{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}.db",
        time.wYear,
        time.wMonth,
        time.wDay,
        time.wHour,
        time.wMinute,
        time.wSecond,
        time.wMilliseconds
    )
}

#[cfg(not(windows))]
#[must_use]
pub fn snapshot_name(label: &str) -> String {
    unique_name(label)
}

fn unique_name(label: &str) -> String {
    format!(
        "{label}-{}.db",
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}

/// Publish a new snapshot with a managed marker only for automatic and rollback copies.
///
/// # Errors
/// Returns an error if the directory cannot be created or publication fails.
pub fn save_snapshot(
    store: &WorkspaceStore,
    directory: &Path,
    kind: BackupKind,
) -> Result<PathBuf, HistoryError> {
    let label = kind.prefix();
    std::fs::create_dir_all(directory)?;
    let mut path = directory.join(snapshot_name(label));
    // Publication also checks for collisions. Never overwrite an existing snapshot.
    if path.try_exists()? {
        path = directory.join(unique_name(label));
    }
    match kind {
        BackupKind::Manual => store.export_backup(&path)?,
        _ => store.export_managed_backup(&path)?,
    }
    Ok(path)
}
