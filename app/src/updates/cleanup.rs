//! Only workspaces explicitly released by the updater after a successful
//! restart are disposable. A completed replacement alone is not sufficient.
use super::distribution::{UPDATE_PENDING_MARKER, UPDATE_WORK_PREFIX, no_links};
use std::{fs, io, path::Path};

pub(super) const READY: &str = "cleanup-ready";
pub(super) const TOKEN: &[u8] = b"LucidDesk ZIP cleanup v1";

fn if_present(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

pub(super) fn remove(work: &Path) -> io::Result<()> {
    if !work
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with(UPDATE_WORK_PREFIX))
    {
        return Ok(());
    }
    let marker = work.join(READY);
    if !marker.try_exists()? || work.join(UPDATE_PENDING_MARKER).try_exists()? {
        return Ok(());
    }
    no_links(&marker)?;
    if fs::metadata(&marker)?.len() != TOKEN.len() as u64 || fs::read(&marker)? != TOKEN {
        return Ok(());
    }
    // Leave the marker until all payloads are gone, including after a partial cleanup.
    for name in ["new", "backup-files"] {
        let dir = work.join(name);
        no_links(&dir)?;
        if_present(fs::remove_dir_all(dir))?;
    }
    for name in ["update.zip", "backup-completed"] {
        if_present(fs::remove_file(work.join(name)))?;
    }
    fs::remove_file(marker)?;
    fs::remove_dir(work)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn cleanup_requires_explicit_release_and_survives_a_locked_payload() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join(format!("{UPDATE_WORK_PREFIX}test"));
        let backup = path.join("backup-files");
        fs::create_dir_all(&backup).unwrap();
        let file = backup.join("old.exe");
        fs::write(&file, b"old").unwrap();
        fs::write(path.join("backup-completed"), []).unwrap();
        remove(&path).unwrap();
        assert!(file.exists());
        fs::write(path.join(READY), TOKEN).unwrap();
        fs::write(path.join(UPDATE_PENDING_MARKER), []).unwrap();
        remove(&path).unwrap();
        assert!(file.exists());
        fs::remove_file(path.join(UPDATE_PENDING_MARKER)).unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&file)
            .unwrap();
        assert!(remove(&path).is_err());
        assert!(path.join(READY).exists());
        drop(lock);
        remove(&path).unwrap();
        assert!(!path.exists());
    }
}
