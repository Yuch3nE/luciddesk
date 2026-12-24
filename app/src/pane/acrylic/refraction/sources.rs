//! Only Explorer desktop hosts with a visible wallpaper player qualify.
//! WGC rejects child HWNDs. Never substitute the whole display.
use std::{
    cell::RefCell,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
    UI::WindowsAndMessaging::*,
};

#[derive(Clone, Copy)]
pub(super) struct Target {
    pub host: usize,
    pub bounds: RECT,
    player: RECT,
}

impl Target {
    fn covers(self, x: i32, y: i32, w: u32, h: u32) -> bool {
        [self.bounds, self.player].iter().all(|r| {
            x >= r.left
                && y >= r.top
                && x.saturating_add_unsigned(w) <= r.right
                && y.saturating_add_unsigned(h) <= r.bottom
        })
    }
}

fn known_player(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let name = path.rsplit('\\').next().unwrap_or_default();
    // Lively bundles generic players as plugins. Never match standalone players by name.
    path.ends_with(r"\plugins\mpv\mpv.exe")
        || path.ends_with(r"\plugins\vlc\vlc.exe")
        || matches!(
            name,
            "wallpaper32.exe"
                | "wallpaper64.exe"
                | "lively.player.cefsharp.exe"
                | "lively.player.webview2.exe"
                | "lively.player.vlc.exe"
                | "lively.player.wmf.exe"
                | "lively.playercefsharp.exe"
                | "lively.playerwebview2.exe"
                | "lively.playermpv.exe"
                | "lively.playerwmf.exe"
                | "lively.playervlc.exe"
                | "lively.playerwebview.exe"
        )
}

fn pid(hwnd: HWND) -> u32 {
    let mut id = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &raw mut id);
    }
    id
}

fn is_player(id: u32) -> bool {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id) };
    if process.is_null() {
        return false;
    }
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    (unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, buf.as_mut_ptr(), &raw mut len) != 0
    }) && known_player(&String::from_utf16_lossy(&buf[..len as usize]))
}

fn visible(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    (unsafe { IsWindowVisible(hwnd) != 0 && GetWindowRect(hwnd, &raw mut r) != 0 }
        && r.right > r.left
        && r.bottom > r.top)
        .then_some(r)
}

fn windows(parent: HWND) -> Vec<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, ptr: isize) -> i32 {
        unsafe {
            (*(ptr as *mut Vec<HWND>)).push(hwnd);
        }
        1
    }
    let mut list = Vec::new();
    let ptr = &raw mut list as isize;
    unsafe {
        if parent.is_null() {
            EnumWindows(Some(collect), ptr);
        } else {
            EnumChildWindows(parent, Some(collect), ptr);
        }
    }
    list
}

fn discover() -> Vec<Target> {
    let mut targets = Vec::new();
    let shell = unsafe { GetShellWindow() };
    if shell.is_null() {
        return targets;
    }
    let explorer = pid(shell);
    if explorer == 0 {
        return targets;
    }
    for host in windows(std::ptr::null_mut()) {
        if pid(host) != explorer {
            continue;
        }
        let Some(bounds) = visible(host) else {
            continue;
        };
        let mut class = [0; 64];
        let len = unsafe { GetClassNameW(host, class.as_mut_ptr(), 64) } as usize;
        if !matches!(
            String::from_utf16_lossy(&class[..len]).as_str(),
            "Progman" | "WorkerW"
        ) {
            continue;
        }
        for child in windows(host) {
            let id = pid(child);
            if id == 0 || id == explorer || id == std::process::id() {
                continue;
            }
            if let Some(player) = visible(child)
                && is_player(id)
            {
                targets.push(Target {
                    host: host as _,
                    bounds,
                    player,
                });
            }
        }
    }
    targets
}

thread_local! {
    static TARGETS: RefCell<Option<(Instant, Vec<Target>)>> = const { RefCell::new(None) };
    #[cfg(test)]
    static PREVIEW: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

pub(super) fn invalidate() {
    TARGETS.with_borrow_mut(|slot| *slot = None);
}

pub(super) fn enabled() -> bool {
    #[cfg(test)]
    if PREVIEW.get().is_some() {
        return true;
    }
    crate::pane::interface_flags::LIVE_REFRACTION.get()
}

#[cfg(test)]
pub(in crate::pane) fn preview_live(host: usize) {
    PREVIEW.set((host != 0).then_some(host));
}

pub(super) fn find(x: i32, y: i32, w: u32, h: u32) -> Option<Target> {
    #[cfg(test)]
    if let Some(host) = PREVIEW.get() {
        let bounds = visible(host as _)?;
        return Some(Target {
            host,
            bounds,
            player: bounds,
        })
        .filter(|t| t.covers(x, y, w, h));
    }
    TARGETS.with_borrow_mut(|slot| {
        if slot
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(1))
        {
            *slot = Some((Instant::now(), discover()));
        }
        slot.as_ref()?
            .1
            .iter()
            .copied()
            .find(|t| t.covers(x, y, w, h))
    })
}

#[test]
fn source_requires_known_renderer_and_full_coverage() {
    assert!(known_player(r"C:\Apps\Wallpaper64.EXE"));
    assert!(known_player("Lively.PlayerWebView2.exe"));
    assert!(known_player("Lively.Player.WebView2.exe"));
    assert!(known_player(r"C:\Lively\plugins\mpv\mpv.exe"));
    assert!(!known_player("mpv.exe"));
    assert!(!known_player(r"C:\VLC\vlc.exe"));
    assert!(!known_player("fake-wallpaper32.exe"));
    let bounds = RECT {
        left: -1920,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    let target = Target {
        host: 1,
        bounds,
        player: RECT { right: 0, ..bounds },
    };
    assert!(target.covers(-320, 40, 320, 240));
    assert!(!target.covers(-319, 40, 320, 240));
    assert!(!target.covers(-1921, 40, 320, 240));
}
