//! Independent read-only Explorer view probe for desktop CLI integration tests.
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Shell::{SHELLSTATEA, SHGetSetSettings, SSF_HIDEICONS},
        WindowsAndMessaging::{FindWindowExW, IsWindowVisible},
    },
};

fn icons_hidden(view: HWND) -> Result<bool, String> {
    const HIDE_DESKTOP_ICONS_BIT: i32 = 1 << 12;
    let mut state = SHELLSTATEA::default();
    unsafe { SHGetSetSettings(&raw mut state, SSF_HIDEICONS, 0) };
    if state._bitfield1 & HIDE_DESKTOP_ICONS_BIT != 0 {
        return Ok(true);
    }

    // Inspect the same Shell view as the snapshot, even if Explorer restarts.
    if !view.is_null() {
        for title in [windows_sys::w!("FolderView"), null()] {
            let list =
                unsafe { FindWindowExW(view, null_mut(), windows_sys::w!("SysListView32"), title) };
            if !list.is_null() {
                return Ok(unsafe { IsWindowVisible(list) } == 0);
            }
        }
    }
    Err("Explorer desktop icon view is unavailable".into())
}

fn main() -> Result<(), String> {
    let _sta = luciddesk_shell::ShellApartment::initialize_sta().map_err(|e| e.to_string())?;
    let snapshot = luciddesk_shell::native_desktop_snapshot().map_err(|error| error.to_string())?;
    if !snapshot.is_complete() {
        return Err("Explorer snapshot is incomplete".into());
    }
    let items:Vec<_>=snapshot.items.iter().map(|(entry,x,y)|serde_json::json!({
        "key":entry.identity.persistent_key(),"path":entry.identity.file_system_path(),"x":x,"y":y
    })).collect();
    let hidden = icons_hidden(snapshot.revision.view_window() as HWND)?;
    println!(
        "{}",
        serde_json::json!({"items": items, "icons_hidden": hidden})
    );
    Ok(())
}
