//! Project-generated raw Win32 bindings.
#![cfg_attr(not(feature = "std"), no_std)]
mod bindings;

pub use bindings::Windows::*;

/// Append a UTF-16 terminator without a lossy conversion of native Windows paths.
/// Use `w!` for literals. Embedded NULs are preserved.
#[cfg(all(windows, feature = "std"))]
#[must_use]
pub fn wide(value: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    value.as_ref().encode_wide().chain([0]).collect()
}

/// NUL-terminated path for Win32 filesystem calls that support extended paths.
/// Keep short paths and existing device or verbatim paths untouched. Never pass
/// the resulting buffer to Shell parsers or use it as a stored identity.
#[cfg(all(windows, feature = "std"))]
#[must_use]
pub fn wide_file_path(path: impl AsRef<std::path::Path>) -> Vec<u16> {
    use std::path::{Component, Prefix};

    let path = path.as_ref();
    let raw = wide(path);
    if raw.len() <= 260 || !path.is_absolute() {
        return raw;
    }
    let Some(Component::Prefix(prefix)) = path.components().next() else { return raw };
    let (skip, marker) = match prefix.kind() {
        Prefix::Disk(_) => (0, r"\\?\"),
        Prefix::UNC(..) => (2, r"\\?\UNC\"),
        _ => return raw,
    };
    // Verbatim paths disable slash and dot normalization. Resolve those
    // syntactically first, without opening the directory or following links.
    let Ok(absolute) = std::path::absolute(path) else { return raw };
    let mut units = wide(absolute);
    units.splice(..skip, marker.encode_utf16());
    units
}

impl Win32::Graphics::Gdi::BITMAPINFO {
    /// Uncompressed 32-bit DIB with the first scanline at the top.
    /// Pass positive pixel dimensions. The caller owns the pixel buffer and its alpha policy.
    #[must_use]
    pub fn top_down_rgb32(width: i32, height: i32) -> Self {
        use Win32::Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER};

        Self {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

pub mod core {
    pub use crate::w;

    pub type BOOL = i32;
    pub type HRESULT = i32;
    pub type NTSTATUS = i32;
    pub type PCSTR = *const u8;
    pub type PCWSTR = *const u16;
    pub type PSTR = *mut u8;
    pub type PWSTR = *mut u16;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct GUID {
        pub data1: u32,
        pub data2: u16,
        pub data3: u16,
        pub data4: [u8; 8],
    }
}

#[doc(hidden)]
pub use windows_strings as __strings;

#[macro_export]
macro_rules! w {
    ($literal:literal) => {
        $crate::__strings::w!($literal).as_ptr()
    };
}

#[macro_export]
macro_rules! s {
    ($literal:literal) => {
        $crate::__strings::s!($literal).as_ptr()
    };
}

impl core::GUID {
    pub const fn from_u128(uuid: u128) -> Self {
        Self {
            data1: (uuid >> 96) as u32,
            data2: (uuid >> 80) as u16,
            data3: (uuid >> 64) as u16,
            data4: (uuid as u64).to_be_bytes(),
        }
    }
}

#[cfg(all(test, windows, feature = "std"))]
mod tests {
    use super::wide;
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};

    #[test]
    fn wide_preserves_text_and_native_code_units() {
        assert_eq!(wide(""), [0]);
        assert_eq!(wide("盘📂"), [0x76d8, 0xd83d, 0xdcc2, 0]);
        assert_eq!(wide("A\0B"), [65, 0, 66, 0]);
        let path = PathBuf::from(OsString::from_wide(&[0xd800, 97]));
        assert_eq!(wide(path), [0xd800, 97, 0]);
    }
    #[test]
    fn long_file_paths_preserve_native_units_and_prefixes() {
        let long = "z/".repeat(134);
        for (start, prefix) in [(r"C:/", r"\\?\C:\"), (r"\\host\share\", r"\\?\UNC\host\share\")] {
            let mut path = OsString::from(format!("{start}{long}sub/../*.png"));
            let expected = format!("{prefix}{}*.png", long.replace('/', r"\"));
            assert_eq!(super::wide_file_path(&path), wide(&expected));
            assert_eq!(super::wide_file_path(&expected), wide(&expected));
            path.push(OsString::from_wide(&[0xd800]));
            let mut native = wide(expected);
            native.insert(native.len() - 1, 0xd800);
            assert_eq!(super::wide_file_path(path), native);
        }
        let short = format!(r"C:\{}", "文".repeat(256));
        assert_eq!(super::wide_file_path(&short), wide(&short));
        assert_eq!(super::wide_file_path(format!("{short}a")), wide(format!(r"\\?\{short}a")));
    }
}
