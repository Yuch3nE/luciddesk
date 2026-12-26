//! Read-only access to the Shell's command store and extension registrations.
//! Callers only receive owned keys. Predefined roots must never be closed.
use std::ffi::c_void;
use windows::core::{HSTRING, PCWSTR, PWSTR};

type RawKey = *mut c_void;

const HKEY_CLASSES_ROOT: RawKey = 0x8000_0000usize as RawKey;
const HKEY_CURRENT_USER: RawKey = 0x8000_0001usize as RawKey;
const HKEY_LOCAL_MACHINE: RawKey = 0x8000_0002usize as RawKey;
const KEY_READ: u32 = 0x0002_0019;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const REG_DWORD: u32 = 4;
const ERROR_SUCCESS: u32 = 0;

windows_core::link!("advapi32.dll" "system" fn RegOpenKeyExW(
    hkey: RawKey,
    subkey: PCWSTR,
    options: u32,
    sam: u32,
    result: *mut RawKey,
) -> u32);
windows_core::link!("advapi32.dll" "system" fn RegEnumKeyExW(
    hkey: RawKey,
    index: u32,
    name: PWSTR,
    name_len: *mut u32,
    reserved: *mut u32,
    class: PWSTR,
    class_len: *mut u32,
    last_write: *mut c_void,
) -> u32);
windows_core::link!("advapi32.dll" "system" fn RegEnumValueW(
    hkey: RawKey,
    index: u32,
    value_name: PWSTR,
    value_name_len: *mut u32,
    reserved: *mut u32,
    ty: *mut u32,
    data: *mut u8,
    data_len: *mut u32,
) -> u32);
windows_core::link!("advapi32.dll" "system" fn RegQueryValueExW(
    hkey: RawKey,
    value_name: PCWSTR,
    reserved: *mut u32,
    ty: *mut u32,
    data: *mut u8,
    data_len: *mut u32,
) -> u32);
windows_core::link!("advapi32.dll" "system" fn RegCloseKey(hkey: RawKey) -> u32);

pub(super) struct Key(RawKey);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn decode_string(buf: &[u16], bytes: u32) -> String {
    let count = (bytes as usize / size_of::<u16>()).min(buf.len());
    let end = buf[..count].iter().position(|&u| u == 0).unwrap_or(count);
    String::from_utf16_lossy(&buf[..end])
}

impl Key {
    pub(super) fn classes(path: &str) -> Option<Self> {
        Self::open(HKEY_CLASSES_ROOT, path)
    }

    pub(super) fn machine(path: &str) -> Option<Self> {
        Self::open(HKEY_LOCAL_MACHINE, path)
    }

    pub(super) fn user(path: &str) -> Option<Self> {
        Self::open(HKEY_CURRENT_USER, path)
    }

    pub(super) fn subkey(&self, path: &str) -> Option<Self> {
        Self::open(self.0, path)
    }

    fn open(root: RawKey, subkey: &str) -> Option<Self> {
        let wide = HSTRING::from(subkey);
        let mut handle = std::ptr::null_mut();
        let status =
            unsafe { RegOpenKeyExW(root, PCWSTR(wide.as_ptr()), 0, KEY_READ, &raw mut handle) };
        (status == ERROR_SUCCESS && !handle.is_null()).then(|| Self(handle))
    }

    pub(super) fn subkeys(&self) -> Vec<String> {
        let mut names = Vec::new();
        let mut index = 0u32;
        let mut buf = [0u16; 512];
        loop {
            let mut len = buf.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    PWSTR(buf.as_mut_ptr()),
                    &raw mut len,
                    std::ptr::null_mut(),
                    PWSTR::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if status != ERROR_SUCCESS {
                break;
            }
            names.push(String::from_utf16_lossy(&buf[..len as usize]));
            index += 1;
        }
        names
    }

    pub(super) fn string(&self, value_name: &str) -> Option<String> {
        let wide = HSTRING::from(value_name);
        let mut ty = 0u32;
        let mut bytes = 0u32;
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                PCWSTR(wide.as_ptr()),
                std::ptr::null_mut(),
                &raw mut ty,
                std::ptr::null_mut(),
                &raw mut bytes,
            )
        };
        if status != ERROR_SUCCESS || (ty != REG_SZ && ty != REG_EXPAND_SZ) || bytes < 2 {
            return None;
        }
        let mut buf = vec![0u16; (bytes as usize).div_ceil(2)];
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                PCWSTR(wide.as_ptr()),
                std::ptr::null_mut(),
                &raw mut ty,
                buf.as_mut_ptr().cast(),
                &raw mut bytes,
            )
        };
        (status == ERROR_SUCCESS && matches!(ty, REG_SZ | REG_EXPAND_SZ))
            .then(|| decode_string(&buf, bytes))
    }

    pub(super) fn dword(&self, value_name: &str) -> Option<u32> {
        let wide = HSTRING::from(value_name);
        let mut ty = 0u32;
        let mut val = 0u32;
        let mut bytes = size_of::<u32>() as u32;
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                PCWSTR(wide.as_ptr()),
                std::ptr::null_mut(),
                &raw mut ty,
                (&raw mut val).cast(),
                &raw mut bytes,
            )
        };
        (status == ERROR_SUCCESS && ty == REG_DWORD && bytes == size_of::<u32>() as u32)
            .then_some(val)
    }

    pub(super) fn string_values(&self) -> Vec<String> {
        let mut values = Vec::new();
        let mut index = 0u32;
        let mut name_buf = [0u16; 256];
        let mut data_buf = [0u16; 512];
        loop {
            let mut name_len = name_buf.len() as u32;
            let mut ty = 0u32;
            let mut data_bytes = (data_buf.len() * size_of::<u16>()) as u32;
            let status = unsafe {
                RegEnumValueW(
                    self.0,
                    index,
                    PWSTR(name_buf.as_mut_ptr()),
                    &raw mut name_len,
                    std::ptr::null_mut(),
                    &raw mut ty,
                    data_buf.as_mut_ptr().cast(),
                    &raw mut data_bytes,
                )
            };
            if status != ERROR_SUCCESS {
                break;
            }
            if (ty == REG_SZ || ty == REG_EXPAND_SZ) && data_bytes >= 2 {
                let value = decode_string(&data_buf, data_bytes);
                if !value.is_empty() {
                    values.push(value);
                }
            }
            index += 1;
        }
        values
    }
}
