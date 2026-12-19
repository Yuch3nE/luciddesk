//! Read bounded Win32 version resources without launching the executable.
use std::{ffi::c_void, fmt::Write, os::windows::ffi::OsStrExt, path::Path, ptr};

windows_link::link!("version.dll" "system" fn GetFileVersionInfoSizeW(name: *const u16, handle: *mut u32) -> u32);
windows_link::link!("version.dll" "system" fn GetFileVersionInfoW(name: *const u16, handle: u32, size: u32, data: *mut c_void) -> i32);
windows_link::link!("version.dll" "system" fn VerQueryValueW(data: *const c_void, key: *const u16, value: *mut *mut c_void, size: *mut u32) -> i32);

pub(crate) struct FileVersion(Vec<u32>);

impl FileVersion {
    pub(crate) fn read(path: &Path) -> Option<Self> {
        let path: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), ptr::null_mut()) };
        if !(1..=4 * 1024 * 1024).contains(&size) {
            return None;
        }
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        if unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) } == 0 {
            return None;
        }
        Some(Self(data))
    }

    // VerQueryValueW reports bytes for the root and UTF-16 units for strings.
    fn query(&self, name: *const u16) -> Option<(usize, usize)> {
        let mut value = ptr::null_mut();
        let mut len = 0;
        if unsafe { VerQueryValueW(self.0.as_ptr().cast(), name, &raw mut value, &raw mut len) }
            == 0
            || value.is_null()
        {
            return None;
        }
        let offset = (value as usize).checked_sub(self.0.as_ptr() as usize)?;
        Some((offset, len as usize))
    }

    pub(crate) fn matches_string(&self, field: &str, expected: &str) -> bool {
        // app/assets/app.rc uses US English and Unicode for all builds.
        let name: Vec<_> = format!(r"\StringFileInfo\040904B0\{field}")
            .encode_utf16()
            .chain([0])
            .collect();
        let Some((offset, len)) = self.query(name.as_ptr()) else {
            return false;
        };
        if !offset.is_multiple_of(2) || len == 0 {
            return false;
        }
        // All u32 words are initialized and aligned for u16. Bound the view
        // to our allocation before using the offset supplied by Windows.
        let units =
            unsafe { std::slice::from_raw_parts(self.0.as_ptr().cast::<u16>(), self.0.len() * 2) };
        units
            .get(offset / 2..)
            .and_then(|tail| tail.get(..len))
            .is_some_and(|value| value.iter().copied().eq(expected.encode_utf16().chain([0])))
    }

    pub(crate) fn product_version(&self) -> Option<String> {
        let (offset, len) = self.query(windows_sys::w!("\\"))?;
        if !offset.is_multiple_of(4) || len < 24 {
            return None;
        }
        let words = self.0.get(offset / 4..)?.first_chunk::<6>()?;
        if words[0] != 0xfeef_04bd {
            return None;
        }
        let (hi, lo) = if words[4] | words[5] == 0 {
            (words[2], words[3])
        } else {
            (words[4], words[5])
        };
        if hi | lo == 0 {
            return None;
        }
        let mut version = format!("{}.{}.{}", hi >> 16, hi & 0xffff, lo >> 16);
        if lo & 0xffff != 0 {
            write!(version, ".{}", lo & 0xffff).ok()?;
        }
        Some(version)
    }
}

#[test]
fn shared_version_resource_supports_preview_and_startup_identity() {
    let version = FileVersion::read(&std::env::current_exe().unwrap()).unwrap();
    let expected = concat!(
        env!("CARGO_PKG_VERSION_MAJOR"),
        ".",
        env!("CARGO_PKG_VERSION_MINOR"),
        ".",
        env!("CARGO_PKG_VERSION_PATCH")
    );
    assert_eq!(version.product_version().as_deref(), Some(expected));
    assert!(version.matches_string("OriginalFilename", "luciddesk.exe"));
    assert!(!version.matches_string("OriginalFilename", "luciddesk"));
}
