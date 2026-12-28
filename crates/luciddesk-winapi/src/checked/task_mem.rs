//! The Shell allocates both PIDLs and display names with the COM task allocator.
use crate::{
    Win32::{
        Foundation::{E_POINTER, E_UNEXPECTED},
        System::Com::CoTaskMemFree,
        UI::Shell::{
            Common::ITEMIDLIST, ILGetSize, IShellItem, SHGetIDListFromObject, SHParseDisplayName,
        },
    },
    core::{Error, HSTRING, PWSTR, Result},
};
use std::{ffi::OsStr, ptr::NonNull};

#[derive(Debug)]
pub struct Pidl(NonNull<ITEMIDLIST>);

impl Pidl {
    /// # Errors
    /// Rejects a null result.
    ///
    /// # Safety
    /// A non-null PIDL must be valid for `ILGetSize` and owned by the caller.
    /// Its allocation must be releasable with `CoTaskMemFree`.
    pub unsafe fn new(value: *mut ITEMIDLIST) -> Result<Self> {
        NonNull::new(value)
            .map(Self)
            .ok_or_else(|| Error::new(E_POINTER, "Shell returned a null PIDL"))
    }

    /// # Errors
    /// Propagates Shell lookup failures and rejects null results.
    pub fn from_item(item: &IShellItem) -> Result<Self> {
        unsafe { Self::new(SHGetIDListFromObject(item)?) }
    }

    /// # Errors
    /// Propagates the result of parsing a filesystem path or Shell display name.
    pub fn parse(name: &OsStr) -> Result<Self> {
        let mut pidl = std::ptr::null_mut();
        unsafe {
            SHParseDisplayName(&HSTRING::from(name), None, &raw mut pidl, 0, None)?;
            Self::new(pidl)
        }
    }

    #[must_use]
    pub const fn as_ptr(&self) -> *const ITEMIDLIST {
        self.0.as_ptr()
    }

    /// # Errors
    /// Rejects a PIDL without space for its terminator.
    pub fn as_bytes(&self) -> Result<&[u8]> {
        let len = unsafe { ILGetSize(Some(self.as_ptr())) } as usize;
        if !(size_of::<u16>()..=isize::MAX as usize).contains(&len) {
            return Err(Error::new(
                E_UNEXPECTED,
                "Shell returned an invalid PIDL size",
            ));
        }
        Ok(unsafe { std::slice::from_raw_parts(self.as_ptr().cast(), len) })
    }
}

impl Drop for Pidl {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.as_ptr().cast())) };
    }
}

pub struct TaskMemWide(PWSTR);

impl TaskMemWide {
    /// # Errors
    /// Rejects a null result.
    ///
    /// # Safety
    /// A non-null pointer must be an owned NUL-terminated string allocated by COM.
    pub unsafe fn new(value: PWSTR) -> Result<Self> {
        if value.is_null() {
            return Err(Error::new(E_POINTER, "Shell returned a null string"));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_wide(&self) -> &[u16] {
        unsafe { self.0.as_wide() }
    }

    /// # Errors
    /// Rejects null pointers and invalid UTF-16.
    ///
    /// # Safety
    /// The caller must transfer ownership as required by [`Self::new`].
    pub unsafe fn take_string(value: PWSTR) -> Result<String> {
        let value = unsafe { Self::new(value)? };
        Ok(String::from_utf16(value.as_wide())?)
    }
}

impl Drop for TaskMemWide {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.0.cast())) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Array;

    #[test]
    fn shell_strings_distinguish_missing_empty_and_invalid_utf16() {
        // WinRT arrays use the same COM task allocator as Shell strings.
        let allocate = |units: &[u16]| PWSTR(Array::<u16>::from_slice(units).into_abi().0);
        unsafe {
            let missing = TaskMemWide::take_string(PWSTR::null()).unwrap_err();
            assert_eq!(missing.code(), E_POINTER);
            assert_eq!(TaskMemWide::take_string(allocate(&[0])).unwrap(), "");
            let path = TaskMemWide::new(allocate(&[0xd800, 0])).unwrap();
            assert_eq!(path.as_wide(), &[0xd800]);
            assert!(TaskMemWide::take_string(allocate(&[0xd800, 0])).is_err());
        }
    }
}
