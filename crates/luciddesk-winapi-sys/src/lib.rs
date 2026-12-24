//! Project-generated raw Win32 bindings.
#![no_std]
mod bindings;

pub use bindings::Windows::*;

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
