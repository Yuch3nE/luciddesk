//! Project-generated raw Win32 bindings.
#![no_std]
mod bindings;

pub use bindings::Windows::*;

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
