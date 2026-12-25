//! Native menu lifecycle checks; never select or invoke a file command.
mod edge;

use windows_sys::Win32::{
    Foundation::HWND,
    System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
    UI::WindowsAndMessaging::*,
};
use std::cell::Cell;

unsafe extern "system" fn cancel(hwnd: HWND, _: u32, timer: usize, _: u32) {
    unsafe {
        let mut visible = false;
        EnumThreadWindows(windows_sys::Win32::System::Threading::GetCurrentThreadId(),
            Some(find_popup), (&raw mut visible) as isize);
        if visible {
            KillTimer(hwnd, timer);
            EndMenu();
        }
    }
}

unsafe extern "system" fn find_popup(hwnd: HWND, data: isize) -> i32 {
    unsafe {
        if GetClassLongPtrW(hwnd, GCW_ATOM) == 32768 && IsWindowVisible(hwnd) != 0 {
            *(data as *mut bool) = true;
        }
    }
    1
}

thread_local! { static FRAME_STAYED_DARK: Cell<Option<bool>> = const { Cell::new(None) }; }

unsafe extern "system" fn repaint_dark_frame(hwnd: HWND, _: u32, timer: usize, _: u32) {
    unsafe extern "system" fn sample(popup: HWND, _: isize) -> i32 {
        use windows_sys::Win32::Graphics::{Dwm::DwmFlush, Gdi::{GetDC, GetPixel, GetUpdateRect, ReleaseDC}};
        unsafe {
            if GetClassLongPtrW(popup, GCW_ATOM) != 32768 || IsWindowVisible(popup) == 0 {
                return 1;
            }
            // A slow extension can consume the timer interval before the popup
            // is created. Wait for its first client paint before forcing a repaint.
            if GetUpdateRect(popup, std::ptr::null_mut(), 0) != 0 {
                return 1;
            }
            let mut bounds = windows_sys::Win32::Foundation::RECT::default();
            if GetWindowRect(popup, &raw mut bounds) == 0 { return 1; }
            let module = GetModuleHandleW(windows_sys::w!("uxtheme.dll"));
            let preferred: unsafe extern "system" fn(i32) -> i32 =
                std::mem::transmute(GetProcAddress(module, 135usize as *const u8).unwrap());
            let allow: Option<unsafe extern "system" fn(HWND, bool) -> bool> =
                std::mem::transmute(GetProcAddress(module, 133usize as *const u8));
            let flush: unsafe extern "system" fn() =
                std::mem::transmute(GetProcAddress(module, 136usize as *const u8).unwrap());
            // Simulate a Shell extension changing the light/dark preference
            // after the dark classic menu has already appeared.
            let previous = preferred(3);
            if let Some(allow) = allow { allow(popup, false); }
            flush();
            SendMessageW(popup, WM_NCPAINT, 1, 0);
            DwmFlush();
            let dc = GetDC(std::ptr::null_mut());
            let left_y = i32::midpoint(bounds.top, bounds.bottom) + 5;
            let top_x = bounds.right - 24;
            let dark = |color: u32| color != u32::MAX
                && [0, 8, 16].into_iter().all(|shift| ((color >> shift) & 255u32) < 128);
            let edge = if dc.is_null() { [u32::MAX; 10] } else {
                std::array::from_fn(|i| {
                    let i = i as i32;
                    if i < 5 { GetPixel(dc, bounds.left + i, left_y) }
                    else { GetPixel(dc, top_x, bounds.top + i - 5) }
                })
            };
            let stays_dark = edge.into_iter().all(dark);
            if !dc.is_null() { ReleaseDC(std::ptr::null_mut(), dc); }
            let kept_process_mode = preferred(previous) == 3;
            if let Some(allow) = allow { allow(popup, true); }
            flush();
            if !stays_dark || !kept_process_mode {
                eprintln!("classic edge={edge:06x?} process preference restored={kept_process_mode}");
            }
            FRAME_STAYED_DARK.set(Some(stays_dark && kept_process_mode));
        }
        0
    }
    unsafe {
        EnumThreadWindows(windows_sys::Win32::System::Threading::GetCurrentThreadId(), Some(sample), 0);
        if FRAME_STAYED_DARK.get().is_some() {
            KillTimer(hwnd, timer);
            EndMenu();
        }
    }
}

#[test]
#[ignore = "opens and cancels native menus and changes test-process theme; run alone on an interactive desktop"]
fn native_menus_restore_process_theme_after_cancel_and_failure() {
    use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
    let _sta = crate::ShellApartment::initialize_sta().unwrap();
    // Also gates the version-sensitive ordinal on supported Windows builds.
    let Some(restore) = luciddesk_menu::apply_scoped_theme(std::ptr::null_mut()) else { return };
    unsafe {
        let previous_dpi = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let module = GetModuleHandleW(windows_sys::w!("uxtheme.dll"));
        let preferred: unsafe extern "system" fn(i32) -> i32 =
            std::mem::transmute(GetProcAddress(module, 135usize as *const u8).unwrap());
        let window = windows_window::Window::new("LucidDesk native menu theme regression")
            .size(480, 320).style(WS_OVERLAPPEDWINDOW)
            .on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0))
            .create().unwrap();
        let hwnd = window.hwnd().cast();
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        let owner = windows::Win32::Foundation::HWND(hwnd);
        let point = windows::Win32::Foundation::POINT { x: 250, y: 250 };
        let root = tempfile_root();
        std::fs::create_dir(&root).unwrap();
        let path = root.join("fixture.txt");
        std::fs::write(&path, b"owned native menu fixture").unwrap();
        let identity = |path| crate::ShellIdentity::FileSystem { path, volume_id: None, file_id: None };
        let system_dark = luciddesk_menu::apply_theme(hwnd).unwrap_or(false);
        let inspect_frame = if system_dark { repaint_dark_frame } else { cancel };
        for prior in [2, 3] {
            preferred(prior);
            FRAME_STAYED_DARK.set(None);
            assert_ne!(SetTimer(hwnd, 0x4c545443, 500, Some(inspect_frame)), 0);
            let result = crate::show_file_items_menu(owner, &[identity(path.clone())], point, "Open file location");
            KillTimer(hwnd, 0x4c545443);
            assert!(!result.unwrap(), "cancelling must not request rename");
            assert_eq!(preferred(prior), prior, "file popup must restore process preference");
            if system_dark {
                assert_eq!(FRAME_STAYED_DARK.take(), Some(true), "file popup must keep a dark edge when repainted");
            }

            // A parsing name without a filesystem identity cannot use the
            // Explorer site. Exercise the real fallback with the same fixture.
            let named = crate::ShellIdentity::Namespace {
                parsing_name: path.to_str().unwrap().to_owned(),
            };
            assert_ne!(SetTimer(hwnd, 0x4c545443, 500, Some(cancel)), 0);
            let result = crate::show_more_options(owner, &[named], point, "Open file location");
            KillTimer(hwnd, 0x4c545443);
            assert!(!result.unwrap(), "fallback cancellation must not request rename");
            assert_eq!(preferred(prior), prior, "fallback must restore process preference");

            assert_ne!(SetTimer(hwnd, 0x4c545443, 500, Some(inspect_frame)), 0);
            let result = crate::show_folder_menu(owner, &root, point);
            KillTimer(hwnd, 0x4c545443);
            assert!(matches!(result.unwrap(), crate::FolderMenuResult::Cancelled));
            assert_eq!(preferred(prior), prior, "folder popup must restore process preference");
            if system_dark {
                assert_eq!(FRAME_STAYED_DARK.take(), Some(true), "folder popup must keep a dark edge when repainted");
            }

            assert!(crate::show_file_items_menu(owner, &[identity(root.join("missing.txt"))], point, "Open file location").is_err());
            assert_eq!(preferred(prior), prior, "failed file menu creation must restore process preference");
            assert!(crate::show_folder_menu(owner, &root.join("missing"), point).is_err());
            assert_eq!(preferred(prior), prior, "failed folder menu creation must preserve process preference");
        }
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(root).unwrap();
        if !previous_dpi.is_null() { SetThreadDpiAwarenessContext(previous_dpi); }
    }
    drop(restore);
}

fn tempfile_root() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("luciddesk-native-menu-theme-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()))
}
