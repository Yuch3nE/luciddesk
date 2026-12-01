//! Find desktop application binaries without relying on the current directory.
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    System::{
        Diagnostics::ToolHelp::*,
        RemoteDesktop::ProcessIdToSessionId,
        Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            QueryFullProcessImageNameW,
        },
    },
};

pub(super) fn display_path(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\")
}

pub(super) fn executable(path: &Path, names: &[&str]) -> bool {
    path.is_absolute()
        && path.file_name().is_some_and(|name| {
            names
                .iter()
                .any(|expected| name.eq_ignore_ascii_case(expected))
        })
        && path.is_file()
}

pub(super) fn in_directories(
    directories: impl IntoIterator<Item = PathBuf>,
    relative_paths: &[&str],
) -> Option<PathBuf> {
    directories
        .into_iter()
        .filter(|dir| dir.is_absolute())
        .find_map(|dir| {
            relative_paths
                .iter()
                .map(|name| dir.join(name))
                .find(|file| file.is_file())
        })
}

pub(super) fn registered(
    names: &[&str],
    installed_paths: &[&str],
    is_product: impl Fn(&str) -> bool,
) -> Option<PathBuf> {
    for root in [CURRENT_USER, LOCAL_MACHINE] {
        for is_32_bit in [false, true] {
            let mut options = root.options();
            if is_32_bit {
                options.wow64_32();
            } else {
                options.wow64_64();
            }
            options.read();
            for name in names {
                let path = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{name}");
                if let Ok(value) = options.open(&path).and_then(|key| key.get_string("")) {
                    let file = PathBuf::from(value.trim().trim_matches('"'));
                    if executable(&file, names) {
                        return Some(file);
                    }
                }
            }
            let uninstall_path = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
            let Ok(uninstall) = options.open(uninstall_path) else {
                continue;
            };
            let Ok(keys) = uninstall.keys() else {
                continue;
            };
            for name in keys {
                let Ok(key) = options.open(format!(r"{uninstall_path}\{name}")) else {
                    continue;
                };
                let Ok(display_name) = key.get_string("DisplayName") else {
                    continue;
                };
                if is_product(&display_name.to_ascii_lowercase())
                    && let Ok(location) = key.get_string("InstallLocation")
                    && let Some(file) = in_directories(
                        [PathBuf::from(location.trim().trim_matches('"'))],
                        installed_paths,
                    )
                {
                    return Some(file);
                }
            }
        }
    }
    None
}

pub(super) fn same_session(pid: u32) -> bool {
    let mut current = 0;
    let mut candidate = 0;
    unsafe {
        ProcessIdToSessionId(std::process::id(), &mut current) != 0
            && ProcessIdToSessionId(pid, &mut candidate) != 0
            && current == candidate
    }
}

pub(super) fn running_executable(
    names: &[&str],
    accept: impl FnMut(&Path) -> bool,
) -> Option<PathBuf> {
    find_running_executable(names, 0, accept).map(|(path, _)| path)
}

pub(super) fn running_process(
    name: &str,
    accept: impl FnMut(&Path) -> bool,
) -> Option<OwnedHandle> {
    find_running_executable(&[name], PROCESS_SYNCHRONIZE, accept).map(|(_, process)| process)
}

fn find_running_executable(
    names: &[&str],
    access: u32,
    mut accept: impl FnMut(&Path) -> bool,
) -> Option<(PathBuf, OwnedHandle)> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return None;
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.cast()) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut result = unsafe { Process32FirstW(snapshot.as_raw_handle().cast(), &mut entry) };
    let mut image = Vec::new();
    while result != 0 {
        let end = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
        if names
            .iter()
            .any(|expected| name.eq_ignore_ascii_case(expected))
            && same_session(entry.th32ProcessID)
        {
            let process = unsafe {
                OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | access,
                    0,
                    entry.th32ProcessID,
                )
            };
            if !process.is_null() {
                let process = unsafe { OwnedHandle::from_raw_handle(process.cast()) };
                if image.is_empty() {
                    image.resize(32768, 0u16);
                }
                let mut length = image.len() as u32;
                let ok = unsafe {
                    QueryFullProcessImageNameW(
                        process.as_raw_handle().cast(),
                        0,
                        image.as_mut_ptr(),
                        &mut length,
                    )
                };
                if ok != 0 {
                    use std::os::windows::ffi::OsStringExt;
                    let path =
                        PathBuf::from(std::ffi::OsString::from_wide(&image[..length as usize]));
                    if path.file_name().is_some_and(|name| {
                        names
                            .iter()
                            .any(|expected| name.eq_ignore_ascii_case(expected))
                    }) && accept(&path)
                    {
                        return Some((path, process));
                    }
                }
            }
        }
        result = unsafe { Process32NextW(snapshot.as_raw_handle().cast(), &mut entry) };
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_path_uses_windows_separators() {
        let path = Path::new(r"C:\Users\Example\Programs/QuickLook\QuickLook.exe");
        assert_eq!(
            display_path(path),
            r"C:\Users\Example\Programs\QuickLook\QuickLook.exe"
        );
        assert!(path.to_string_lossy().contains('/'));
    }
}
