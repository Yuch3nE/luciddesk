//! Reuse a few wallpaper decisions across duplicate notifications and slideshow
//! loops. Never retain a path, a decoded image, or the user's previous theme.
use super::{Monitor, RECT, Tone};
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    os::windows::{ffi::OsStringExt, io::AsRawHandle},
    sync::Mutex,
};
use windows::core::Result;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_BASIC_INFO, FILE_ID_INFO, FileBasicInfo, FileIdInfo, GetFileInformationByHandleEx,
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    volume: u64,
    id: [u8; 16],
    created: i64,
    written: i64,
    changed: i64,
}

fn stamp(path: &OsStr) -> Option<Stamp> {
    let file = File::open(path).ok()?;
    let mut id = FILE_ID_INFO::default();
    let mut times = FILE_BASIC_INFO::default();
    // Both queries refer to the same open file. ChangeTime also covers an
    // in-place rewrite whose writer restored the old LastWriteTime.
    unsafe {
        if GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&raw mut id).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        ) == 0
            || GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileBasicInfo,
                (&raw mut times).cast(),
                size_of::<FILE_BASIC_INFO>() as u32,
            ) == 0
        {
            return None;
        }
    }
    (id.FileId.Identifier != [0; 16] && times.ChangeTime != 0).then_some(Stamp {
        volume: id.VolumeSerialNumber,
        id: id.FileId.Identifier,
        created: times.CreationTime,
        written: times.LastWriteTime,
        changed: times.ChangeTime,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    file: Stamp,
    screen: RECT,
    bounds: RECT,
    placement: i32,
    background: u32,
}

pub(super) fn sample(
    path: &[u16],
    screen: RECT,
    monitor: &Monitor,
    background: u32,
    read: impl FnOnce() -> Result<Tone>,
) -> Result<Tone> {
    static RECENT: Mutex<[Option<(Key, Tone)>; 4]> = Mutex::new([None; 4]);
    let path = OsString::from_wide(path.strip_suffix(&[0]).unwrap_or(path));
    let Some(file) = stamp(&path) else {
        return read();
    };
    let key = Key {
        file,
        screen,
        bounds: monitor.bounds,
        placement: monitor.placement.0,
        background,
    };
    if let Some((_, tone)) = RECENT
        .lock()
        .unwrap()
        .iter()
        .flatten()
        .find(|(k, _)| *k == key)
    {
        return Ok(*tone);
    }
    let tone = read()?;
    // Files can be replaced while WIC is reading or retrying. Only remember
    // successful, stable observations. Do not hold the cache lock across I/O.
    if stamp(&path) == Some(file) {
        let mut entries = RECENT.lock().unwrap();
        entries.rotate_right(1);
        entries[0] = Some((key, tone));
    }
    Ok(tone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::acrylic::refraction::wallpaper::{DWPOS_FILL, DWPOS_FIT};
    use std::{cell::Cell, fs, os::windows::ffi::OsStrExt};

    #[test]
    fn cache_tracks_replacement_rewrites_and_display_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image");
        let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        fs::write(&path, b"aaa").unwrap();
        let screen = RECT {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        let monitor = Monitor {
            bounds: screen,
            placement: DWPOS_FILL,
            image: 0,
        };
        let hits = Cell::new(0);
        let read = || {
            hits.set(hits.get() + 1);
            Ok(Tone::color([0.5; 3]))
        };
        let check = || sample(&wide, screen, &monitor, 0, read).unwrap();
        let first = check();
        let second = check();
        assert!(first.is_dark(Some(true)));
        assert!(!second.is_dark(Some(false)));
        // Some file systems do not support stable IDs or change times.
        if stamp(path.as_os_str()).is_none() {
            assert_eq!(hits.get(), 2);
            return;
        }
        assert_eq!(hits.get(), 1);
        sample(&wide, screen, &monitor, 1, read).unwrap();
        sample(
            &wide,
            RECT {
                right: 1500,
                ..screen
            },
            &monitor,
            0,
            read,
        )
        .unwrap();
        sample(
            &wide,
            screen,
            &Monitor {
                placement: DWPOS_FIT,
                ..monitor
            },
            0,
            read,
        )
        .unwrap();
        check();
        assert_eq!(hits.get(), 4);

        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(25));
        fs::write(&path, b"bbb").unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        check();
        assert_eq!(hits.get(), 5);
        let next = dir.path().join("next");
        fs::write(&next, b"ccc").unwrap();
        fs::rename(next, &path).unwrap();
        check();
        check();
        assert_eq!(hits.get(), 6);
    }
}
