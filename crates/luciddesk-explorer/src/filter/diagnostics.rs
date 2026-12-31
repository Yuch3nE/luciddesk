//! Explorer filter status and recovery diagnostics for the desktop host.
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(super) enum Stage {
    Attach = 1, ShellWindows, DesktopDispatch, ServiceProvider, Browser, ActiveView,
    ViewWindow, ViewIdentity, FolderView, ObjectView, ObjectCount, FolderCount,
    CountMatch, OwnerProcess, Library, OwnerWatch, ListSubclass, ParentSubclass, Timer,
    Snapshot, Existence, Add, Remove, Position, VerifyAdd, VerifyRemove, Membership,
    Ready, LoadLibrary, Hook, PostAttach, Export, VerifyPosition,
}
const STAGE: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.Filter.Stage.v1");
// Optional coordinate exchange failures must not become membership errors.
const ORIGIN_ERROR: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.Filter.OriginError.v1");
const ORIGIN_SEQUENCE: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.Filter.OriginSequence.v1");

pub(super) fn origin_failure(hwnd: HWND, sequence: u32, code: u32) {
    unsafe {
        SetPropW(hwnd, ORIGIN_ERROR, code as usize as _);
        SetPropW(hwnd, ORIGIN_SEQUENCE, sequence as usize as _);
    }
}

pub(super) fn origin_error(hwnd: HWND, sequence: u32) -> Option<u32> {
    unsafe {
        let code = u32::try_from(GetPropW(hwnd, ORIGIN_ERROR) as usize).ok()?;
        (code != 0 && GetPropW(hwnd, ORIGIN_SEQUENCE) as usize == sequence as usize).then_some(code)
    }
}

pub(super) fn clear_origin_error(hwnd: HWND) {
    unsafe {
        RemovePropW(hwnd, ORIGIN_SEQUENCE);
        RemovePropW(hwnd, ORIGIN_ERROR);
    }
}
const CODE: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.Filter.StageError.v1");
const RECOVERY: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.Filter.Recovery.v1");
const RESTORE_CODE: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.Filter.RestoreError.v1");
const RESTORE_STAGE: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.Filter.RestoreStage.v1");
const REFRESH_CODE: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.Filter.RefreshError.v1");

const OBJECT_COUNT: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.Filter.ObjectCount.v1");
const FOLDER_COUNT: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.Filter.FolderCount.v1");
pub(super) fn counts(hwnd: HWND, objects: u32, items: i32) {
    // Offset by one so a valid zero count is distinguishable from no sample.
    unsafe {
        SetPropW(hwnd, OBJECT_COUNT, (u64::from(objects) + 1) as usize as _);
        SetPropW(hwnd, FOLDER_COUNT, (i64::from(items) + 1) as usize as _);
    }
}
pub(super) fn stage(hwnd: HWND, value: Stage) {
    unsafe { SetPropW(hwnd, STAGE, value as usize as _); }
}
pub(super) fn failure(hwnd: HWND, value: Stage, code: windows::core::HRESULT) {
    stage(hwnd, value);
    attach_failure(hwnd, code);
}
pub(super) fn attach_failure(hwnd: HWND, code: windows::core::HRESULT) {
    unsafe { SetPropW(hwnd, CODE, code.0 as u32 as usize as _); }
}
pub(super) fn recovery(hwnd: HWND, status: usize, restore: Option<windows::core::HRESULT>, refresh: Option<windows::core::HRESULT>) {
    unsafe {
        SetPropW(hwnd, RECOVERY, status as _);
        if let Some(code) = restore { SetPropW(hwnd, RESTORE_CODE, code.0 as u32 as usize as _); }
        if let Some(code) = refresh { SetPropW(hwnd, REFRESH_CODE, code.0 as u32 as usize as _); }
    }
}
pub(super) fn restore_failure(hwnd: HWND, value: Stage, code: windows::core::HRESULT) {
    unsafe {
        SetPropW(hwnd, RESTORE_STAGE, value as usize as _);
        SetPropW(hwnd, RESTORE_CODE, code.0 as u32 as usize as _);
    }
}
pub(super) fn reset(hwnd: HWND) {
    clear_origin_error(hwnd);
    unsafe { for name in [STAGE, CODE, RECOVERY, RESTORE_CODE, RESTORE_STAGE, REFRESH_CODE, OBJECT_COUNT, FOLDER_COUNT] { RemovePropW(hwnd, name); } }
}
fn stage_name(id: usize) -> &'static str {
    // Unknown/new DLL stage IDs remain visible as numbers in summary().
    match id {
        1 => "Attach", 2 => "CoCreateInstance(ShellWindows)", 3 => "FindWindowSW",
        4 => "QueryInterface(IServiceProvider)", 5 => "QueryService(IShellBrowser)",
        6 => "QueryActiveShellView", 7 => "GetWindow", 8 => "ViewIdentity",
        9 => "QueryInterface(IFolderView2)", 10 => "QueryInterface(IShellFolderView)",
        11 => "GetObjectCount", 12 => "ItemCount", 13 => "CountMatch",
        14 => "OpenProcess", 15 => "LibraryLease", 16 => "OwnerWatch",
        17 => "SetWindowSubclass(List)", 18 => "SetWindowSubclass(Parent)", 19 => "SetTimer",
        20 => "Snapshot", 21 => "GetFileAttributesW", 22 => "AddObject", 23 => "RemoveObject",
        24 => "SelectAndPositionItems", 25 => "VerifyAdd", 26 => "VerifyRemove", 27 => "Membership",
        28 => "Ready", 29 => "LoadLibraryExW", 30 => "SetWindowsHookExW", 31 => "PostMessageW(Attach)", 32 => "GetProcAddress",
        33 => "VerifyPosition",
        _ => "Unknown",
    }
}
pub(super) fn summary(hwnd: HWND) -> String {
    let build = windows_version::OsVersion::current().build;
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &raw mut pid);
        let id = GetPropW(hwnd, STAGE) as usize;
        let status = match GetPropW(hwnd, RECOVERY) as usize { 1 => "pending", 2 => "verified", _ => "none" };
        let object_count = (GetPropW(hwnd, OBJECT_COUNT) as usize).checked_sub(1);
        let folder_count = (GetPropW(hwnd, FOLDER_COUNT) as usize).checked_sub(1);
        format!("object_count={object_count:?}, folder_count={folder_count:?}, stage={}({id}), HRESULT=0x{:08x}, build={build}, explorer_pid={pid}, view=0x{:x}, recovery={status}, restore_stage={}, restore=0x{:08x}, refresh=0x{:08x}",
            stage_name(id), GetPropW(hwnd, CODE) as usize as u32, hwnd as usize,
            stage_name(GetPropW(hwnd, RESTORE_STAGE) as usize),
            GetPropW(hwnd, RESTORE_CODE) as usize as u32, GetPropW(hwnd, REFRESH_CODE) as usize as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_and_recovery_errors_are_reported_together_until_reset() {
        unsafe {
            let hwnd = CreateWindowExW(0, windows_sys::w!("STATIC"), windows_sys::w!("filter diagnostic test"), WS_POPUP,
                0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
            assert!(!hwnd.is_null());
            counts(hwnd, 0, 2);
            assert!(summary(hwnd).contains("object_count=Some(0), folder_count=Some(2)"));
            failure(hwnd, Stage::ObjectView, windows::Win32::Foundation::E_NOINTERFACE);
            restore_failure(hwnd, Stage::Add, windows::Win32::Foundation::E_ACCESSDENIED);
            recovery(hwnd, 1, None, Some(windows::Win32::Foundation::E_FAIL));
            let report = summary(hwnd);
            assert!(report.contains("QueryInterface(IShellFolderView)"));
            assert!(report.contains("HRESULT=0x80004002"));
            assert!(report.contains("recovery=pending"));
            assert!(report.contains("restore_stage=AddObject"));
            assert!(report.contains("restore=0x80070005"));
            assert!(report.contains("refresh=0x80004005"));
            recovery(hwnd, 2, None, None);
            assert!(summary(hwnd).contains("recovery=verified"));
            reset(hwnd);
            assert!(summary(hwnd).contains("object_count=None, folder_count=None"));
            assert!(summary(hwnd).contains("HRESULT=0x00000000"));
            assert!(summary(hwnd).contains("recovery=none"));
            DestroyWindow(hwnd);
        }
    }
}
