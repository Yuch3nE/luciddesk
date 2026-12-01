//! Find desktop application binaries without relying on the current directory.
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    sync::OnceLock,
};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
use windows_sys::Win32::{
    Foundation::{ERROR_ACCESS_DENIED, ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE},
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
                if !is_product(&display_name.to_ascii_lowercase()) {
                    continue;
                }
                if let Ok(location) = key.get_string("InstallLocation")
                    && let Some(file) = in_directories(
                        [PathBuf::from(location.trim().trim_matches('"'))],
                        installed_paths,
                    )
                {
                    return Some(file);
                }
                if let Ok(icon) = key.get_string("DisplayIcon") {
                    let path = Path::new(display_icon_path(&icon));
                    if executable(path, names) {
                        return Some(path.to_path_buf());
                    }
                    if path
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
                        && let Some(directory) = path.parent()
                        && let Some(file) =
                            in_directories([directory.to_path_buf()], installed_paths)
                    {
                        return Some(file);
                    }
                }
            }
        }
    }
    None
}

fn display_icon_path(value: &str) -> &str {
    let value = value.trim();
    let file = value
        .rsplit_once(',')
        .filter(|(_, index)| index.trim().parse::<i32>().is_ok())
        .map_or(value, |(file, _)| file);
    file.trim().trim_matches('"')
}

fn session_of(pid: u32) -> Option<u32> {
    let mut session = 0;
    (unsafe { ProcessIdToSessionId(pid, &mut session) } != 0).then_some(session)
}

fn session_matches(pid: u32) -> Option<bool> {
    static CURRENT_SESSION: OnceLock<u32> = OnceLock::new();
    let current = CURRENT_SESSION.get().copied().or_else(|| {
        session_of(std::process::id()).map(|session| *CURRENT_SESSION.get_or_init(|| session))
    })?;
    Some(session_of(pid)? == current)
}

pub(super) fn same_session(pid: u32) -> bool {
    session_matches(pid) == Some(true)
}

fn process_name_matches(entry: &PROCESSENTRY32W, expected: &str) -> bool {
    let name = entry
        .szExeFile
        .split(|&unit| unit == 0)
        .next()
        .unwrap_or_default();
    if expected.is_ascii() {
        return name.len() == expected.len()
            && name.iter().zip(expected.bytes()).all(|(&unit, byte)| {
                u8::try_from(unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(&byte))
            });
    }
    String::from_utf16_lossy(name).eq_ignore_ascii_case(expected)
}

fn find_process<T>(
    mut evaluate: impl FnMut(&PROCESSENTRY32W) -> Option<T>,
) -> io::Result<Option<T>> {
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw.cast()) };
    let handle = snapshot.as_raw_handle().cast();
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut result = unsafe { Process32FirstW(handle, &mut entry) };
    while result != 0 {
        if let Some(found) = evaluate(&entry) {
            return Ok(Some(found));
        }
        result = unsafe { Process32NextW(handle, &mut entry) };
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
        Ok(None)
    } else {
        Err(error)
    }
}

pub(super) fn process_name_in_session(pid: u32, expected: &str) -> Option<bool> {
    let matches = find_process(|entry| {
        (entry.th32ProcessID == pid).then(|| process_name_matches(entry, expected))
    })
    .ok()?;
    match matches {
        Some(true) => session_matches(pid),
        _ => Some(false),
    }
}

pub(super) enum RunningProcess {
    Found(PathBuf, OwnedHandle),
    Missing,
    Unverified,
}

pub(super) fn running_executable(
    names: &[&str],
    mut accept: impl FnMut(&Path) -> bool,
) -> Option<PathBuf> {
    match find_running_executable(names, 0, None, |path, _| accept(path)) {
        RunningProcess::Found(path, _) => Some(path),
        RunningProcess::Missing | RunningProcess::Unverified => None,
    }
}

pub(super) fn running_process(
    name: &str,
    excluded_pid: Option<u32>,
    accept: impl FnMut(&Path, &OwnedHandle) -> bool,
) -> RunningProcess {
    find_running_executable(&[name], PROCESS_SYNCHRONIZE, excluded_pid, accept)
}

fn find_running_executable(
    names: &[&str],
    access: u32,
    excluded_pid: Option<u32>,
    mut accept: impl FnMut(&Path, &OwnedHandle) -> bool,
) -> RunningProcess {
    let mut image = Vec::new();
    let mut unverified = false;
    let found = find_process(|entry| {
        let pid = entry.th32ProcessID;
        if Some(pid) == excluded_pid {
            return None;
        }
        if !names
            .iter()
            .any(|expected| process_name_matches(entry, expected))
        {
            return None;
        }
        match session_matches(pid) {
            Some(true) => {}
            Some(false) => return None,
            None => {
                unverified = true;
                return None;
            }
        }
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | access, 0, pid) };
        if raw.is_null() {
            unverified |=
                io::Error::last_os_error().raw_os_error() == Some(ERROR_ACCESS_DENIED as i32);
            return None;
        }
        let process = unsafe { OwnedHandle::from_raw_handle(raw.cast()) };
        if image.is_empty() {
            image.resize(32768, 0u16);
        }
        let mut length = image.len() as u32;
        if unsafe {
            QueryFullProcessImageNameW(process.as_raw_handle(), 0, image.as_mut_ptr(), &mut length)
        } == 0
        {
            unverified |=
                io::Error::last_os_error().raw_os_error() == Some(ERROR_ACCESS_DENIED as i32);
            return None;
        }
        use std::os::windows::ffi::OsStringExt;
        let path = PathBuf::from(std::ffi::OsString::from_wide(&image[..length as usize]));
        let expected = path.file_name().is_some_and(|name| {
            names
                .iter()
                .any(|expected| name.eq_ignore_ascii_case(expected))
        });
        (expected && accept(&path, &process)).then_some((path, process))
    });
    match found {
        Ok(Some((path, process))) => RunningProcess::Found(path, process),
        Ok(None) if !unverified => RunningProcess::Missing,
        Ok(None) | Err(_) => RunningProcess::Unverified,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_snapshot_names_match_the_complete_executable_name() {
        let entry = |name: &str| {
            let mut entry = PROCESSENTRY32W::default();
            for (unit, value) in entry.szExeFile.iter_mut().zip(name.encode_utf16()) {
                *unit = value;
            }
            entry
        };
        let peek = entry("PowerToys.Peek.UI.exe");
        assert!(process_name_matches(&peek, "powertoys.peek.ui.EXE"));
        assert!(!process_name_matches(&peek, "PowerToys.Peek.UI"));
        assert!(!process_name_matches(&peek, "PowerToys.exe"));

        let unicode = entry("éxample.exe");
        assert!(process_name_matches(&unicode, "éxample.EXE"));
        assert!(!process_name_matches(&unicode, "Éxample.exe"));
        assert!(!process_name_matches(&unicode, "example.exe"));
    }

    #[test]
    fn display_icon_strips_only_the_optional_icon_index() {
        assert_eq!(
            display_icon_path(r#""C:\One, Two\Everything64.exe",-1"#),
            r"C:\One, Two\Everything64.exe"
        );
        assert_eq!(
            display_icon_path(r"C:\One, Two\Everything.exe"),
            r"C:\One, Two\Everything.exe"
        );
    }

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
