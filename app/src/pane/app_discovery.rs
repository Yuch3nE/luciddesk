//! Inspect running application processes in the current Windows session.
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::PathBuf,
    sync::OnceLock,
};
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

pub(super) fn running_process(
    name: &str,
    mut accept: impl FnMut(&OwnedHandle) -> bool,
) -> RunningProcess {
    let mut image = Vec::new();
    let mut unverified = false;
    let found = find_process(|entry| {
        let pid = entry.th32ProcessID;
        if !process_name_matches(entry, name) {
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
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid) };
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
        let expected = path.file_name().is_some_and(|file| file.eq_ignore_ascii_case(name));
        (expected && accept(&process)).then_some((path, process))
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

}
