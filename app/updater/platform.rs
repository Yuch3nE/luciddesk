use crate::Result;
use std::{
    ffi::{OsStr, OsString},
    io,
    mem::size_of,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES,
    },
    System::Threading::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(Some(0)).collect()
}
fn handle(h: HANDLE) -> io::Result<OwnedHandle> {
    if h.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { OwnedHandle::from_raw_handle(h) })
    }
}
pub fn message(text: &str, flags: u32) -> i32 {
    use luciddesk_window::{MessageKind, confirm_message, show_message};
    let kind = if flags & MB_ICONERROR != 0 { MessageKind::Error } else { MessageKind::Information };
    if flags & MB_OKCANCEL != 0 {
        if confirm_message(0, "LucidDesk", text, kind) { IDOK } else { IDCANCEL }
    } else {
        show_message(0, "LucidDesk", text, kind);
        IDOK
    }
}

pub struct Original {
    process: OwnedHandle,
    pid: u32,
    pub exe: PathBuf,
}
impl Original {
    pub fn into_executable(self) -> PathBuf {
        self.exe
    }

    pub fn exited(&self, timeout_ms: u32) -> io::Result<bool> {
        match unsafe { WaitForSingleObject(self.process.as_raw_handle(), timeout_ms) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub fn open(pid: u32) -> Result<Self> {
        let process = handle(unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZATION_SYNCHRONIZE,
                0,
                pid,
            )
        })?;
        let mut path = vec![0; 32768];
        let mut len = path.len() as u32;
        if unsafe {
            QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut len)
        } == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        let exe = PathBuf::from(OsString::from_wide(&path[..len as usize]));
        if !exe
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("luciddesk.exe"))
        {
            return Err("Unexpected application process".into());
        }
        Ok(Self { process, pid, exe })
    }
    pub fn close(&self) -> Result<()> {
        unsafe {
            let process = self.process.as_raw_handle();
            match WaitForSingleObject(process, 0) {
                WAIT_OBJECT_0 => return Ok(()),
                WAIT_TIMEOUT => {}
                _ => return Err(io::Error::last_os_error().into()),
            }
            let hwnd = tray_window(self.pid);
            let timeout = if !hwnd.is_null() && PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0 {
                20_000
            } else {
                // The tray can be destroyed while its owner is already shutting down.
                2_000
            };
            match WaitForSingleObject(process, timeout) {
                WAIT_OBJECT_0 => Ok(()),
                WAIT_TIMEOUT => Err("LucidDesk could not be closed safely".into()),
                _ => Err(io::Error::last_os_error().into()),
            }
        }
    }
}

pub fn available_space(root: &Path) -> io::Result<u64> {
    let directory = wide(root.canonicalize()?);
    let mut bytes = 0;
    if unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            directory.as_ptr(), &raw mut bytes, null_mut(), null_mut(),
        )
    } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(bytes)
}

pub fn tray_responds(pid: u32) -> bool {
    let hwnd = tray_window(pid);
    !hwnd.is_null()
        && unsafe { SendMessageTimeoutW(hwnd, WM_NULL, 0, 0, SMTO_ABORTIFHUNG, 200, null_mut()) } != 0
}

fn tray_window(pid: u32) -> HWND {
    // Keep the same current and legacy tray classes as the EXE and MSI installers.
    for class in [windows_sys::w!("LucidDesk.HiddenWindow"), windows_sys::w!("windows-window.Window")] {
        let mut hwnd = null_mut();
        loop {
            hwnd = unsafe { FindWindowExW(null_mut(), hwnd, class, windows_sys::w!("LucidDesk Tray")) };
            if hwnd.is_null() { break; }
            let mut owner = 0;
            if unsafe { GetWindowThreadProcessId(hwnd, &raw mut owner) } != 0 && owner == pid {
                return hwnd;
            }
        }
    }
    null_mut()
}
pub fn gate(name: &str) -> Result<OwnedHandle> {
    unsafe {
        let raw = CreateMutexW(null(), 0, wide(name).as_ptr());
        let existing = GetLastError() == ERROR_ALREADY_EXISTS;
        let mutex = handle(raw)?;
        if existing {
            return Err("Another LucidDesk instance or update is active".into());
        }
        Ok(mutex)
    }
}
pub fn installation_gate(directory: &Path) -> io::Result<OwnedHandle> {
    let name = crate::distribution::update_gate_name(directory)?;
    let mut descriptor = null_mut();
    // Allow other signed-in users to observe this installation's update gate.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            windows_sys::w!("D:(A;;0x00100000;;;AU)"),
            1,
            &raw mut descriptor,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let (raw, error) = unsafe {
        let handle = CreateMutexExW(
            &raw const attributes,
            name.as_ptr(),
            0,
            SYNCHRONIZATION_SYNCHRONIZE,
        );
        let error = GetLastError();
        LocalFree(descriptor);
        (handle, error)
    };
    if raw.is_null() {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    if error == ERROR_ALREADY_EXISTS {
        return Err(io::Error::other(
            "An update is already applying to this installation",
        ));
    }
    Ok(handle)
}

pub fn setup(path: &Path, root: &Path, scope: &str) -> Result<()> {
    let mut args = OsString::from(format!("{scope} /SILENT /NORESTART /SP- /DIR=\""));
    args.push(root);
    args.push("\"");
    let args = wide(args);
    let exe = wide(path);
    // ShellExecute honors the installer's elevation requirements for all-users installs.
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpFile: exe.as_ptr(),
        lpParameters: args.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..unsafe { std::mem::zeroed() }
    };
    unsafe {
        if ShellExecuteExW(&mut info) == 0 {
            return Err(io::Error::last_os_error().into());
        }
        let process = handle(info.hProcess)?;
        let mut code = 0;
        // A slow installer still owns its files. Report progress without
        // killing it or restarting the app while changes are in flight.
        let started = std::time::Instant::now();
        loop {
            match WaitForSingleObject(process.as_raw_handle(), 60_000) {
                WAIT_OBJECT_0 => break,
                WAIT_TIMEOUT => luciddesk_diagnostics::log(
                    luciddesk_diagnostics::Level::Warn,
                    "update.setup",
                    &format!("Waiting for installer after {} s", started.elapsed().as_secs()),
                ),
                _ => return Err(io::Error::last_os_error().into()),
            }
        }
        if GetExitCodeProcess(process.as_raw_handle(), &mut code) == 0 {
            return Err(io::Error::last_os_error().into());
        }
        if code != 0 {
            return Err(format!("Installer exited with code {code}").into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_current_and_legacy_trays_only_in_the_requested_process() {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        let instance = unsafe { GetModuleHandleW(null()) };
        for class in [windows_sys::w!("LucidDesk.HiddenWindow"), windows_sys::w!("windows-window.Window")] {
            let definition = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            };
            unsafe {
                assert_ne!(RegisterClassW(&definition), 0);
                let window = CreateWindowExW(
                    0, class, windows_sys::w!("LucidDesk Tray"), WS_POPUP,
                    0, 0, 1, 1, null_mut(), null_mut(), instance, null(),
                );
                assert!(!window.is_null());
                let found = tray_window(std::process::id());
                let unrelated = tray_window(0);
                DestroyWindow(window);
                UnregisterClassW(class, instance);
                assert_eq!(found, window);
                assert!(unrelated.is_null());
            }
        }
    }

    #[test]
    fn an_application_that_exits_before_close_is_already_closed() {
        use std::os::windows::io::AsHandle;
        let mut child = std::process::Command::new("cmd.exe").args(["/D", "/C", "exit /B 0"]).spawn().unwrap();
        let original = Original {
            process: child.as_handle().try_clone_to_owned().unwrap(),
            pid: child.id(),
            exe: PathBuf::new(),
        };
        child.wait().unwrap();
        original.close().unwrap();
    }

    #[test]
    fn installation_gate_excludes_other_updaters_of_the_same_directory() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let gate = installation_gate(first.path()).unwrap();
        let alias = first.path().join(".");
        assert!(installation_gate(&alias).is_err());
        let _other_gate = installation_gate(second.path()).unwrap();
        drop(gate);
        assert!(installation_gate(first.path()).is_ok());
    }
}
