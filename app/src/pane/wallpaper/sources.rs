//! Only Explorer desktop hosts with a visible wallpaper player qualify.
//! WGC rejects child HWNDs. Never substitute the whole display.
use std::{
    cell::RefCell,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    rc::Rc,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        WindowsAndMessaging::{
            EVENT_OBJECT_LOCATIONCHANGE, EnumChildWindows, EnumWindows, GA_ROOT, GetAncestor,
            GetClassNameW, GetShellWindow, GetWindowRect, GetWindowThreadProcessId,
            IsWindowVisible, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT,
        },
    },
};

pub(super) struct Target {
    pub host: usize,
    pub bounds: RECT,
    player_hwnd: usize,
    player: RECT,
}

impl Target {
    fn covers(&self, x: i32, y: i32, w: u32, h: u32) -> bool {
        [self.bounds, self.player].iter().all(|r| {
            r.right > r.left
                && r.bottom > r.top
                && x >= r.left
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
    // A player may be shown before it is sized. Watch it now, but only
    // capture it when both rectangles cover the pane.
    (unsafe { IsWindowVisible(hwnd) != 0 && GetWindowRect(hwnd, &raw mut r) != 0 }).then_some(r)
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

#[derive(Default)]
struct Sources {
    hosts: Vec<usize>,
    targets: Vec<Rc<Target>>,
    // Listen only to the window threads of detected players and their hosts.
    // A global location hook would also receive every unrelated drag and caret move.
    bounds_hooks: Vec<(u32, HWINEVENTHOOK)>,
}

impl Sources {
    fn add(&mut self, target: Target) {
        for hwnd in [target.host, target.player_hwnd] {
            let thread = unsafe { GetWindowThreadProcessId(hwnd as HWND, std::ptr::null_mut()) };
            if thread == 0 || self.bounds_hooks.iter().any(|&(id, _)| id == thread) {
                continue;
            }
            let hook = unsafe {
                SetWinEventHook(
                    EVENT_OBJECT_LOCATIONCHANGE,
                    EVENT_OBJECT_LOCATIONCHANGE,
                    std::ptr::null_mut(),
                    Some(bounds_changed),
                    0,
                    thread,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            if !hook.is_null() {
                self.bounds_hooks.push((thread, hook));
            }
        }
        self.targets.push(Rc::new(target));
    }
}

impl Drop for Sources {
    fn drop(&mut self) {
        for &(_, hook) in &self.bounds_hooks {
            unsafe {
                UnhookWinEvent(hook);
            }
        }
    }
}

unsafe extern "system" fn bounds_changed(
    hook: HWINEVENTHOOK,
    _: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if object != OBJID_WINDOW || child != 0 {
        return;
    }
    let changed = SOURCES.with_borrow(|slot| {
        slot.as_ref().is_some_and(|sources| {
            sources.bounds_hooks.iter().any(|&(_, h)| h == hook)
                && sources.targets.iter().any(|target| {
                    target.host == hwnd as usize || target.player_hwnd == hwnd as usize
                })
        })
    });
    if changed {
        crate::pane::window::wallpaper_sources_changed();
    }
}

fn discover() -> Sources {
    let mut sources = Sources::default();
    let shell = unsafe { GetShellWindow() };
    if shell.is_null() {
        return sources;
    }
    let explorer = pid(shell);
    if explorer == 0 {
        return sources;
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
        sources.hosts.push(host as usize);
        for child in windows(host) {
            let id = pid(child);
            if id == 0 || id == explorer || id == std::process::id() {
                continue;
            }
            if let Some(player) = visible(child)
                && is_player(id)
            {
                sources.add(Target {
                    host: host as _,
                    bounds,
                    player_hwnd: child as usize,
                    player,
                });
            }
        }
    }
    sources
}

thread_local! {
    // An empty result is valid until the desktop or a player changes.
    static SOURCES: RefCell<Option<Sources>> = const { RefCell::new(None) };
}

pub(in crate::pane) fn invalidate() -> bool {
    // Release the hooks outside the thread-local borrow.
    SOURCES.with_borrow_mut(Option::take).is_some()
}

/// A `WinEvent` can arrive after a player has been destroyed or reparented.
/// Keep its old HWND as well as the hosts where a new player can appear.
pub(in crate::pane) fn source_window(hwnd: HWND) -> bool {
    SOURCES.with_borrow(|slot| {
        let Some(sources) = slot else { return false };
        if sources.hosts.contains(&(hwnd as usize))
            || sources
                .targets
                .iter()
                .any(|target| target.player_hwnd == hwnd as usize)
        {
            return true;
        }
        let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
        root != hwnd && sources.hosts.contains(&(root as usize)) && pid(hwnd) != pid(root)
    })
}

pub(super) fn find(x: i32, y: i32, w: u32, h: u32) -> Option<Rc<Target>> {
    // Enumeration and hook registration can call into Windows. Keep the
    // thread-local available to callbacks during discovery.
    if SOURCES.with_borrow(Option::is_none) {
        SOURCES.replace(Some(discover()));
    }
    SOURCES.with_borrow(|slot| {
        slot.as_ref()?
            .targets
            .iter()
            .find(|t| t.covers(x, y, w, h))
            .cloned()
    })
}

#[cfg(test)]
pub(in crate::pane) fn cache_test_source(host: HWND, player: Option<HWND>) {
    let mut sources = Sources::default();
    sources.hosts.push(host as usize);
    if let Some(hwnd) = player {
        let bounds = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        sources.add(Target {
            host: host as usize,
            bounds,
            player_hwnd: hwnd as usize,
            player: bounds,
        });
    }
    SOURCES.replace(Some(sources));
}

#[test]
fn moving_panes_reuse_both_empty_and_populated_source_lookups() {
    let host = 1 as HWND;
    let player = 2 as HWND;
    cache_test_source(host, None);
    for x in [0, 100, 200] {
        assert!(find(x, 0, 80, 40).is_none());
        assert!(source_window(host));
    }
    assert!(invalidate());
    assert!(!invalidate());

    cache_test_source(host, Some(player));
    let first = find(0, 0, 80, 40).unwrap();
    assert!(Rc::ptr_eq(&first, &find(200, 0, 80, 40).unwrap()));
    assert!(find(1900, 0, 80, 40).is_none());
    assert!(source_window(player));
    assert!(invalidate());
    assert!(!source_window(player));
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
        player_hwnd: 2,
        player: RECT { right: 0, ..bounds },
    };
    assert!(target.covers(-320, 40, 320, 240));
    assert!(!target.covers(-319, 40, 320, 240));
    assert!(!target.covers(-1921, 40, 320, 240));
    let zero_size = Target {
        player: RECT::default(),
        ..target
    };
    assert!(!zero_size.covers(0, 0, 320, 240));
}
