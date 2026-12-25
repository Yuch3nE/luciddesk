//! Diagnostic-only DLL. No address patches or private function hooks.
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, IServiceProvider};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::*;
use windows::core::Interface;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
#[path = "desktop_filter_transaction.rs"]
mod transaction;

static BUSY: AtomicBool = AtomicBool::new(false);
const LOG: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/desktop-filter-inprocess.log"
);

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DesktopFilterProbeHook(code: i32, wp: usize, lp: isize) -> isize {
    if code >= 0 && wp == PM_REMOVE as usize && lp != 0 {
        let message = unsafe { &*(lp as *const MSG) };
        if message.message
            == unsafe { RegisterWindowMessageW(windows_sys::w!("LucidDesk.DesktopFilterProbe.v1")) }
            && message.wParam == 0x4c504650
            && !BUSY.swap(true, Ordering::SeqCst)
        {
            if (3..=5).contains(&message.lParam) || (7..=8).contains(&message.lParam) {
                unsafe {
                    windows_sys::Win32::UI::Shell::SetWindowSubclass(message.hwnd, Some(menu_work), 0x4c504d57, 0);
                    PostMessageW(message.hwnd, RegisterWindowMessageW(windows_sys::w!("LucidDesk.MenuProbe.Work.v1")), 0, message.lParam);
                }
                return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) };
            }
            let result = std::panic::catch_unwind(|| inspect(message.lParam));
            let mut report = match result {
                Ok(Ok(report)) => report,
                Ok(Err(error)) => format!("error={error:?}\n"),
                Err(_) => "panic caught\n".into(),
            };
            report.push_str("\nDONE\n");
            let _ = std::fs::write(LOG, report);
            BUSY.store(false, Ordering::SeqCst);
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) }
}

unsafe extern "system" fn menu_work(hwnd: windows_sys::Win32::Foundation::HWND, msg: u32, wp: usize, lp: isize, _: usize, _: usize) -> isize {
    unsafe {
        if msg == RegisterWindowMessageW(windows_sys::w!("LucidDesk.MenuProbe.Work.v1")) {
            windows_sys::Win32::UI::Shell::RemoveWindowSubclass(hwnd, Some(menu_work), 0x4c504d57);
            let result = std::panic::catch_unwind(|| inspect(lp));
            let mut report = match result {
                Ok(Ok(report)) => report,
                Ok(Err(error)) => format!("error={error:?}\n"),
                Err(_) => "panic caught\n".into(),
            };
            report.push_str("\nDONE\n");
            let _ = std::fs::write(LOG, report);
            BUSY.store(false, Ordering::SeqCst);
            return 0;
        }
        windows_sys::Win32::UI::Shell::DefSubclassProc(hwnd,msg,wp,lp)
    }
}

fn inspect(command: isize) -> windows::core::Result<String> {
    unsafe {
        let mut log = String::new();
        let shell: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        let mut desktop_hwnd = 0;
        let dispatch = shell.FindWindowSW(
            &VARIANT::from(CSIDL_DESKTOP.cast_signed()),
            &VARIANT::default(),
            SWC_DESKTOP,
            &raw mut desktop_hwnd,
            SWFO_NEEDDISPATCH,
        )?;
        let provider: IServiceProvider = dispatch.cast()?;
        let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser)?;
        let view = browser.QueryActiveShellView()?;
        let folder: IFolderView2 = view.cast()?;
        let _ = writeln!(
            log,
            "inprocess_pid={} thread={}",
            windows_sys::Win32::System::Threading::GetCurrentProcessId(),
            windows_sys::Win32::System::Threading::GetCurrentThreadId()
        );
        let _ = writeln!(log, "shell_count={}", folder.ItemCount(SVGIO_ALLVIEW)?);
        let _ = writeln!(
            log,
            "desktop_folder_IResultsFolder={:?}",
            folder.GetFolder::<IResultsFolder>().map(|_| ())
        );
        let _ = writeln!(
            log,
            "legacy_count={:?}",
            view.cast::<IShellFolderView>().and_then(|legacy| legacy.GetObjectCount())
        );
        let _ = writeln!(
            log,
            "view_IShellFolderView={:?}",
            view.cast::<IShellFolderView>().map(|_| ())
        );
        let _ = writeln!(
            log,
            "view_IFolderFilterSite={:?}",
            view.cast::<IFolderFilterSite>().map(|_| ())
        );
        let _ = writeln!(
            log,
            "browser_IFolderFilterSite={:?}",
            browser.cast::<IFolderFilterSite>().map(|_| ())
        );
        if command == 1 || command == 2 {
            if let Err(error) = transaction::run(&view, &folder, command == 2, &mut log) {
                let _ = writeln!(log, "transaction_error={error:?}");
            }
        }
        Ok(log)
    }
}
