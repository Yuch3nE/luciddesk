use crate::StoreError;
use std::{io, path::Path};

/// Check the volume that will actually receive a backup, staging file or restore.
/// Writes must still handle errors because this does not reserve any space.
/// # Errors
/// Reports a failed volume query or insufficient space for the requested copy.
pub fn check_backup_space(directory: &Path, required: u64) -> Result<(), StoreError> {
    let available = available_bytes(directory).map_err(|error| StoreError::InvalidData(
        format!("cannot check disk space for {} ({error})", directory.display())
    ))?;
    ensure_space(required, available)
}

fn ensure_space(required: u64, available: u64) -> Result<(), StoreError> {
    if available < required {
        return Err(StoreError::InsufficientBackupSpace { required, available });
    }
    Ok(())
}

#[cfg(windows)]
fn available_bytes(directory: &Path) -> io::Result<u64> {
    use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path: Vec<u16> = directory.canonicalize()?.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0;
    // SAFETY: path is NUL-terminated and available is writable for the duration of the call.
    if unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &raw mut available, null_mut(), null_mut()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(available)
}

#[cfg(unix)]
fn available_bytes(directory: &Path) -> io::Result<u64> {
    use std::{ffi::CString, mem::MaybeUninit, os::unix::ffi::OsStrExt};
    let path = CString::new(directory.as_os_str().as_bytes())?;
    let mut stats = MaybeUninit::uninit();
    // SAFETY: statvfs initializes the supplied buffer on success.
    if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let stats = unsafe { stats.assume_init() };
    Ok((stats.f_bavail as u64).saturating_mul(stats.f_frsize as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_is_checked_against_the_destination_without_a_file_size_limit() {
        let size = 5_u64 << 30;
        ensure_space(size, size).unwrap();
        assert!(matches!(ensure_space(size, size - 1), Err(StoreError::InsufficientBackupSpace { .. })));
        let dir = tempfile::tempdir().unwrap();
        check_backup_space(dir.path(), 1).unwrap();
        assert!(matches!(check_backup_space(dir.path(), u64::MAX), Err(StoreError::InsufficientBackupSpace { .. })));
        assert!(check_backup_space(&dir.path().join("missing"), 1).is_err());
    }
}
