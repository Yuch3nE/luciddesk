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
    // Require the bundled directory for names shared with other applications.
    const BUNDLED: &[&str] = &[
        r"\plugins\mpv\mpv.exe",
        r"\plugins\vlc\vlc.exe",
        r"\autowall\mpv\mpv.exe",
        r"\autowall\tools\webview.exe",
        r"\mirrorstar wallpaper\mpv\mpv.exe",
        r"\n0vadesktop\dpplayer.exe",
        r"\dynwp\birdplayer.exe",
        r"\rainwallpaper\videocore.exe",
        r"\rainwallpaper\webcore.exe",
        r"\deskscapes\dshost.exe",
        r"\deskscapes8\dshost.exe",
    ];

    let path = path.to_ascii_lowercase();
    let name = path.rsplit('\\').next().unwrap_or_default();
    BUNDLED.iter().any(|suffix| path.ends_with(suffix))
        || matches!(
            name,
            "wallpaper32.exe"
                | "wallpaper64.exe"
                | "webwallpaper32.exe"
                | "webwallpaper64.exe"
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
                | "kwallpaperplayer.exe"
                | "upupooplayer.exe"
                | "upupoo-wallpaper-controller.exe"
                | "ffwallpaper.exe"
                | "hyvideodesktop.exe"
                | "aura wallpaper service.exe"
                | "360huabao.exe"
                | "qmdesktopanimation.exe"
                | "razeraxon.player.exe"
                | "wallpaperalive.exe"
                | "wallpaperplay.exe"
                | "awesomewallpaper.exe"
                | "mlwapp.exe"
                | "mirrorstar-wallpaper.exe"
                | "screenplaywallpaper.exe"
                | "sucrose.live.aurora.exe"
                | "sucrose.live.cefsharp.exe"
                | "sucrose.live.mpvplayer.exe"
                | "sucrose.live.nebula.exe"
                | "sucrose.live.vexana.exe"
                | "sucrose.live.vlcplayer.exe"
                | "sucrose.live.webview.exe"
                | "sucrose.live.xavier.exe"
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
fn known_wallpaper_players_match_exact_names_and_bundled_paths() {
    for path in [
        r"C:\Apps\Wallpaper64.EXE",
        r"D:\wallpaper_engine\bin\webwallpaper32.exe",
        "webwallpaper64.exe",
        "Lively.PlayerWebView2.exe",
        "Lively.Player.WebView2.exe",
        r"C:\Lively\plugins\mpv\mpv.exe",
        r"C:\Lively\Plugins\VLC\vlc.exe",
        r"D:\元气桌面\KWallpaperPlayer.exe",
        r"D:\小鸟壁纸\DynWp\BirdPlayer.EXE",
        "UPUPOOPlayer.exe",
        "upupoo-wallpaper-controller.exe",
        "FFWallpaper.exe",
        "HYVideoDesktop.exe",
        r"C:\Program Files\ASUS\Aura Wallpaper Service\Aura Wallpaper Service.exe",
        "360huabao.exe",
        r"C:\Program Files\Tencent\QQMusic\QMDesktopAnimation.exe",
        r"D:\Steam\steamapps\common\N0vaDesktop\DPPlayer.exe",
        "RazerAxon.Player.exe",
        "WallpaperAlive.exe",
        "WallpaperPlay.exe",
        "AwesomeWallpaper.exe",
        "MLWapp.exe",
        "mirrorstar-wallpaper.exe",
        r"C:\Apps\MirrorStar Wallpaper\mpv\mpv.exe",
        r"D:\工具\AutoWall\mpv\mpv.exe",
        r"D:\工具\AutoWall\tools\WebView.exe",
        "ScreenPlayWallpaper.exe",
        "Sucrose.Live.MpvPlayer.exe",
        "Sucrose.Live.WebView.exe",
        r"D:\Steam\steamapps\common\RainWallpaper\VideoCore.exe",
        r"D:\RainWallpaper\webcore.exe",
        r"C:\Stardock\DeskScapes\DSHost.exe",
        r"C:\Stardock\DeskScapes8\DSHost.exe",
    ] {
        assert!(known_player(path), "{path}");
    }
}

#[test]
fn standalone_players_and_wallpaper_utilities_are_not_sources() {
    for path in [
        "mpv.exe",
        r"C:\VLC\vlc.exe",
        "player.exe",
        "wallpaper.exe",
        "fake-wallpaper32.exe",
        "webwallpaper64.exe.bak",
        "msedgewebview2.exe",
        "KWallpaperUI.exe",
        r"C:\BirdWallpaper\Utils\BirdPreview.exe",
        r"C:\OtherDynWp\BirdPlayer.exe",
        "upupoo-update.exe",
        r"C:\Program Files\ASUS\Aura Wallpaper Service\AuraWallpaperService.exe",
        "ArmouryCrate.exe",
        "LightingService.exe",
        "360huabaosetup.exe",
        "QQMusic.exe",
        "DesktopDynamicLyric.exe",
        "N0vaDesktopServices.exe",
        r"C:\Other\DPPlayer.exe",
        "RazerAxon.exe",
        "RazerAxon.Reporter.exe",
        "WallpaperAliveMenu.exe",
        "mirrorstar-ui.exe",
        "AutoWall.exe",
        r"D:\OtherAutoWall\mpv\mpv.exe",
        r"D:\Other\tools\webview.exe",
        r"D:\Other\mpv\mpv.exe",
        "ScreenPlayWidget.exe",
        "Sucrose.Launcher.exe",
        "Sucrose.Live.Unknown.exe",
        r"C:\OtherRainWallpaper\videocore.exe",
        r"C:\RainWallpaper\tools\webcore.exe",
        r"C:\Other\DSHost.exe",
    ] {
        assert!(!known_player(path), "{path}");
    }
}

#[test]
fn source_requires_full_coverage() {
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
