//! Desktop view discovery and optional desktop manager identification.
#![allow(clippy::cast_possible_truncation)]
use std::{
    mem::size_of,
    ptr::{null, null_mut},
};
use windows::{Win32::Foundation::HANDLE, core::Owned};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        EnumWindows, FindWindowExW, GetClassNameW, GetShellWindow, GetWindowThreadProcessId,
    },
};

const DESKTOP_VIEW_UNAVAILABLE: &str = "Explorer desktop icon view is unavailable";

/// Finds the real desktop `ListView`; never creates or hides a replacement icon layer.
/// # Errors
/// Returns an error when the current Shell desktop cannot be found.
pub fn desktop_view() -> Result<isize, String> {
    let shell = unsafe { GetShellWindow() };
    let process = window_process(shell).ok_or(DESKTOP_VIEW_UNAVAILABLE)?;
    if let Some(view) = list_view_under(shell, process) {
        return Ok(view as isize);
    }
    let mut search = DesktopSearch { process, view: None };
    unsafe {
        EnumWindows(Some(find_view), (&raw mut search) as isize);
    }
    search.view.map(|view| view as isize).ok_or_else(|| DESKTOP_VIEW_UNAVAILABLE.into())
}

struct DesktopSearch {
    process: u32,
    view: Option<HWND>,
}

fn window_process(window: HWND) -> Option<u32> {
    let mut process = 0;
    let thread = unsafe { GetWindowThreadProcessId(window, &raw mut process) };
    (thread != 0 && process != 0).then_some(process)
}

unsafe extern "system" fn find_view(hwnd: HWND, lp: isize) -> i32 {
    let search = unsafe { &mut *(lp as *mut DesktopSearch) };
    if window_process(hwnd) == Some(search.process) {
        let mut class = [0u16; 16];
        let length = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
        if length > 0 && ["Progman", "WorkerW"].iter().any(|name| {
            class[..length as usize].iter().copied().eq(name.encode_utf16())
        }) {
            search.view = list_view_under(hwnd, search.process);
        }
    }
    i32::from(search.view.is_none())
}

fn list_view_under(hwnd: HWND, process: u32) -> Option<HWND> {
    let defview = unsafe {
        FindWindowExW(
            hwnd,
            null_mut(),
            windows_sys::w!("SHELLDLL_DefView"),
            null(),
        )
    };
    if window_process(defview) != Some(process) {
        return None;
    }
    let view = unsafe {
        FindWindowExW(defview, null_mut(), windows_sys::w!("SysListView32"), null())
    };
    (window_process(view) == Some(process)).then_some(view)
}

/// Confirm that Explorer no longer has any desktop component mapped, including
/// legacy pinned images loaded from a different installation or a renamed file.
/// # Errors
/// Returns an error if the desktop process or its module list cannot be inspected.
pub fn desktop_component_released() -> Result<bool, String> {
    let view = desktop_view()?;
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(view as HWND, &raw mut pid);
    }
    component_released_in(pid)
}

pub(crate) fn component_released_in(pid: u32) -> Result<bool, String> {
    find_module(pid, |name| is_component_module(name).then_some(())).map(|found| found.is_none())
}

/// Optional context for an actual desktop failure. A mapped module can
/// outlive its application and must never decide whether to connect.
#[must_use]
pub fn desktop_manager_hint() -> Option<&'static str> {
    let pid = window_process(unsafe { GetShellWindow() })?;
    find_module(pid, manager_name).ok().flatten()
}

fn manager_name(name: &str) -> Option<&'static str> {
    name.eq_ignore_ascii_case("desktopdock64.dll").then_some("Stardock Fences")
}

// Fences can arrange desktop icons while DefView reports manual mode, even
// with its zones disabled. A leftover setting alone must not affect Explorer.
// This is only a placement hint for the current process, never an attach gate.
pub(crate) fn fences_auto_arrange() -> bool {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    if unsafe { GetModuleHandleW(windows_sys::w!("DesktopDock64.dll")) }.is_null() {
        return false;
    }
    windows_registry::CURRENT_USER.open(r"Software\Stardock\Fences\Settings")
        .and_then(|key| key.get_u32("DesktopAutoArrange"))
        .ok() == Some(1)
}

fn find_module<T>(pid: u32, identify: impl Fn(&str) -> Option<T>) -> Result<Option<T>, String> {
    use windows_sys::Win32::{
        Foundation::{
            ERROR_BAD_LENGTH, ERROR_NO_MORE_FILES, GetLastError, INVALID_HANDLE_VALUE,
        },
        System::{Diagnostics::ToolHelp::*, Threading::Sleep},
    };
    if pid == 0 {
        return Err("无法确定 Explorer 进程".into());
    }
    unsafe {
        let mut snapshot = INVALID_HANDLE_VALUE;
        for _ in 0..10 {
            snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid);
            if snapshot != INVALID_HANDLE_VALUE {
                break;
            }
            if GetLastError() != ERROR_BAD_LENGTH {
                break;
            }
            Sleep(10);
        }
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let snapshot = Owned::new(HANDLE(snapshot));
        let mut entry = MODULEENTRY32W {
            dwSize: size_of::<MODULEENTRY32W>() as u32,
            ..std::mem::zeroed()
        };
        let mut available = Module32FirstW(snapshot.0, &raw mut entry);
        while available != 0 {
            let end = entry
                .szModule
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(entry.szModule.len());
            let name = String::from_utf16_lossy(&entry.szModule[..end]);
            if let Some(found) = identify(&name) {
                return Ok(Some(found));
            }
            available = Module32NextW(snapshot.0, &raw mut entry);
        }
        let error = GetLastError();
        if error != ERROR_NO_MORE_FILES {
            return Err(format!("无法确认 Explorer 桌面组件已释放 ({error})"));
        }
        Ok(None)
    }
}

// Older installations may still have the previous DLL loaded in Explorer.
fn is_component_module(name: &str) -> bool {
    name.eq_ignore_ascii_case("luciddesk_explorer.dll")
        || name.eq_ignore_ascii_case("luciddesk_desktop.dll")
}

#[cfg(test)]
mod component_tests {
    use super::*;
    use crate::filter::{AttachError, FilterSession, OWNER};
    use windows_sys::Win32::UI::WindowsAndMessaging::{RemovePropW, SetPropW};
    use std::path::PathBuf;
    use windows::Win32::Foundation::HMODULE;
    use windows_sys::Win32::System::{
        LibraryLoader::LoadLibraryExW, Threading::GetCurrentProcessId,
    };

    #[test]
    fn a_known_desktop_manager_is_only_a_diagnostic_hint() {
        for name in ["DesktopDock64.dll", "DESKTOPDOCK64.DLL"] {
            assert_eq!(manager_name(name), Some("Stardock Fences"));
            assert!(!is_component_module(name));
        }
        assert_eq!(manager_name("third_party_shell_extension.dll"), None);
        assert_eq!(manager_name("luciddesk_explorer.dll"), None);
    }

    #[test]
    fn mapped_component_blocks_attach_before_any_hook_is_installed() {
        const DONT_RESOLVE_DLL_REFERENCES: u32 = 0x0000_0001;

        let directory = tempfile::tempdir().unwrap();
        let payload = PathBuf::from(std::env::var_os("SystemRoot").expect("Windows SystemRoot"))
            .join("System32")
            .join("version.dll");
        // Exercise both old component names and an unrelated manager without
        // running initialization code or modifying the real Explorer desktop.
        for name in ["luciddesk_explorer.dll", "luciddesk_desktop.dll", "DesktopDock64.dll"] {
            let dll = directory.path().join(name);
            std::fs::copy(&payload, &dll).unwrap();
            let path = windows_sys::wide(&dll);
            unsafe {
                let module =
                    LoadLibraryExW(path.as_ptr(), null_mut(), DONT_RESOLVE_DLL_REFERENCES);
                assert!(!module.is_null(), "{}", std::io::Error::last_os_error());
                let module = Owned::new(HMODULE(module));
                let manager = name == "DesktopDock64.dll";
                assert_eq!(component_released_in(GetCurrentProcessId()).unwrap(), manager);
                let window = windows_sys::Win32::UI::WindowsAndMessaging::CreateWindowExW(
                    0,
                    windows_sys::w!("STATIC"),
                    windows_sys::w!("component guard test"),
                    windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                );
                assert!(!window.is_null());
                let missing = directory.path().join("missing.dll");
                let try_attach = || FilterSession::connect_checked(window as isize, window as isize, &missing);
                assert_ne!(SetPropW(window, OWNER, window), 0);
                assert!(matches!(try_attach(), Err(AttachError::Occupied(_))));
                RemovePropW(window, OWNER);
                let result = try_attach();
                windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(window);
                let expected = if manager {
                    assert_eq!(find_module(GetCurrentProcessId(), manager_name).unwrap(), Some("Stardock Fences"));
                    // A manager alone cannot veto a real connection attempt.
                    "桌面组件路径解析失败"
                } else {
                    "旧桌面组件尚未释放"
                };
                assert!(matches!(result, Err(AttachError::Failed(message)) if message.contains(expected)));
                drop(module);
                assert!(component_released_in(GetCurrentProcessId()).unwrap());
            }
        }
    }

    #[test]
    fn invalid_process_is_an_error_not_a_safe_to_install_result() {
        assert!(component_released_in(0).is_err());
        assert!(component_released_in(u32::MAX).is_err());
    }
}
