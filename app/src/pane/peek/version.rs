//! Read the running provider's numeric product version on the settings worker.
use super::{Provider, RUNNER_PEEK, app_discovery, process_is_running};
use std::{
    cell::RefCell, ffi::c_void, os::windows::{ffi::OsStrExt, io::OwnedHandle}, path::Path, ptr,
};

windows_link::link!("version.dll" "system" fn GetFileVersionInfoSizeW(name: *const u16, handle: *mut u32) -> u32);
windows_link::link!("version.dll" "system" fn GetFileVersionInfoW(name: *const u16, handle: u32, size: u32, data: *mut c_void) -> i32);
windows_link::link!("version.dll" "system" fn VerQueryValueW(data: *const c_void, key: *const u16, value: *mut *mut c_void, size: *mut u32) -> i32);

pub(super) fn running(provider: Provider) -> Option<String> {
    thread_local! {
        static QUICKLOOK: RefCell<Option<(OwnedHandle, String)>> = const { RefCell::new(None) };
    }
    match provider {
        // The availability check already validated the listener and runner on this thread.
        Provider::Peek => RUNNER_PEEK.with_borrow_mut(|cached| {
            let runner = cached.as_mut()?;
            if runner.version.is_none() {
                runner.version = product_version(&runner.path);
            }
            runner.version.clone()
        }),
        Provider::QuickLook => QUICKLOOK.with_borrow_mut(|cached| {
            if let Some((process, version)) = cached.as_ref()
                && process_is_running(process)
            {
                return Some(version.clone());
            }
            *cached = None;
            let app_discovery::RunningProcess::Found(path, process) =
                app_discovery::running_process("QuickLook.exe", process_is_running)
            else {
                return None;
            };
            let version = product_version(&path)?;
            *cached = Some((process, version.clone()));
            Some(version)
        }),
    }
}

fn product_version(path: &Path) -> Option<String> {
    let path: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), ptr::null_mut()) };
    if !(1..=4 * 1024 * 1024).contains(&size) {
        return None;
    }
    let mut data = vec![0u32; (size as usize).div_ceil(4)];
    let mut root = ptr::null_mut();
    let mut len = 0;
    unsafe {
        if GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0
            || VerQueryValueW(
                data.as_ptr().cast(),
                windows_sys::w!("\\"),
                &mut root,
                &mut len,
            ) == 0
            || root.is_null()
            || len < 24
        {
            return None;
        }
    }
    // The root is a VS_FIXEDFILEINFO in the version buffer. Its first six
    // DWORDs include the signature, file version and product version.
    let offset = (root as usize).checked_sub(data.as_ptr() as usize)?;
    if offset % 4 != 0 {
        return None;
    }
    let words = data.get(offset / 4..)?.first_chunk::<6>()?;
    if words[0] != 0xfeef04bd {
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
        version.push_str(&format!(".{}", lo & 0xffff));
    }
    Some(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires QuickLook in this Windows session; does not open a preview"]
    fn live_quicklook_status() {
        assert_eq!(
            super::super::provider_availability(Provider::QuickLook),
            super::super::Availability::Ready
        );
        let version = running(Provider::QuickLook).unwrap();
        eprintln!("Watching via QuickLook {version}");
    }
}
