//! One subscription for the shared static wallpaper, including search-only workspaces.
use crate::pane::{PaneApp, acrylic::refraction, wake, window::common};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
    rc::{Rc, Weak},
};
use windows_registry::{CURRENT_USER, Key, Value};
use windows_sys::Win32::{
    Foundation::{HANDLE, HWND, INVALID_HANDLE_VALUE},
    System::{
        Registry::{REG_NOTIFY_CHANGE_LAST_SET, RegNotifyChangeKeyValue},
        Threading::{CreateEventW, INFINITE, RegisterWaitForSingleObject, UnregisterWaitEx},
    },
    UI::WindowsAndMessaging::{
        KillTimer, PostMessageW, SetTimer, WM_APP, WM_DESTROY, WM_DISPLAYCHANGE, WM_SETTINGCHANGE,
        WM_THEMECHANGED, WM_TIMER,
    },
};

mod palette;
pub(in crate::pane) use palette::wallpaper_dark;

const CHANGED: u32 = WM_APP + 0x4c6;
const SETTLE: usize = 0x004c_5204;
const SETTLE_MS: u32 = 250;
const SPI_SETDESKWALLPAPER: usize = 0x14;
const WM_SYSCOLORCHANGE: u32 = 0x0015;
const DESKTOP: &str = r"Control Panel\Desktop";

// Only compare wallpaper values. Desktop also receives unrelated writes for
// accessibility, fonts, menu animation and other system preferences.
fn settings(key: &Key) -> Option<BTreeMap<String, Value>> {
    Some(
        key.values()
            .ok()?
            .filter(|(name, _)| {
                let name = name.to_ascii_lowercase();
                matches!(
                    name.as_str(),
                    "wallpaper" | "wallpaperstyle" | "tilewallpaper" | "transcodedimagecount"
                ) || name.starts_with("transcodedimagecache")
            })
            .collect(),
    )
}

struct Subscription {
    event: OwnedHandle,
    wait: HANDLE,
}

impl Subscription {
    fn new(hwnd: HWND, key: &Key) -> Option<Self> {
        // The callback never dereferences UI state. Drop fences it before
        // the event is closed or the supervisor HWND can be reused.
        unsafe extern "system" fn changed(hwnd: *mut std::ffi::c_void, _: u8) {
            unsafe {
                PostMessageW(hwnd, CHANGED, 0, 0);
            }
        }
        wake::protect_message_dispatch(hwnd as isize, CHANGED).ok()?;
        let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        if handle.is_null() {
            return None;
        }
        let event = unsafe { OwnedHandle::from_raw_handle(handle) };
        let mut wait = null_mut();
        if unsafe { RegisterWaitForSingleObject(&raw mut wait, handle, Some(changed), hwnd, INFINITE, 0) }
            == 0
        {
            return None;
        }
        let subscription = Self { event, wait };
        subscription.arm(key).then_some(subscription)
    }

    fn arm(&self, key: &Key) -> bool {
        unsafe {
            RegNotifyChangeKeyValue(
                key.as_raw(),
                0,
                REG_NOTIFY_CHANGE_LAST_SET,
                self.event.as_raw_handle(),
                1,
            ) == 0
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        unsafe {
            UnregisterWaitEx(self.wait, INVALID_HANDLE_VALUE);
        }
    }
}

pub(in crate::pane) fn listener(
    state: &Rc<RefCell<PaneApp>>,
) -> impl FnMut(HWND, u32, usize) -> bool + use<> {
    let weak = Rc::downgrade(state);
    let mut watch = None;
    move |hwnd, msg, wp| {
        let watch = watch.get_or_insert_with(|| {
            palette::attach(hwnd);
            Watch::with_key(hwnd, CURRENT_USER.open(DESKTOP).ok())
        });
        watch.message(hwnd, msg, wp, &weak)
    }
}

struct Watch {
    subscription: Option<Subscription>,
    key: Option<Key>,
    last: Option<BTreeMap<String, Value>>,
    pending: bool,
    force: bool,
}

impl Watch {
    fn with_key(hwnd: HWND, key: Option<Key>) -> Self {
        let subscription = key.as_ref().and_then(|key| Subscription::new(hwnd, key));
        let last = key.as_ref().and_then(settings);
        Self { subscription, key, last, pending: false, force: false }
    }

    fn message(&mut self, hwnd: HWND, msg: u32, wp: usize, state: &Weak<RefCell<PaneApp>>) -> bool {
        match msg {
            WM_DESTROY => {
                palette::detach(hwnd);
                self.subscription = None;
                return false;
            }
            WM_TIMER if wp == palette::TIMER => {
                // A change can arrive while the previous image is decoding.
                // Let the settled desktop decide whether that result is stale.
                if !self.pending
                    && let Some(state) = state.upgrade()
                    && let Ok(app) = state.try_borrow()
                {
                    palette::complete(hwnd, &app);
                }
                return true;
            }
            CHANGED => {
                // RegNotify is one-shot. Re-arm before reading so a rapid
                // second switch also extends the settling period.
                if let (Some(sub), Some(key)) = (&self.subscription, &self.key)
                    && !sub.arm(key)
                {
                    self.subscription = None;
                }
            }
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED => {
                // An explicit broadcast can replace the image at the same path.
                self.force |= matches!(msg, WM_DISPLAYCHANGE | WM_SYSCOLORCHANGE)
                    || (msg == WM_SETTINGCHANGE && wp == SPI_SETDESKWALLPAPER);
            }
            WM_TIMER if wp == SETTLE => {
                self.flush(hwnd, state);
                return true;
            }
            _ => return false,
        }
        // Explorer can broadcast before IDesktopWallpaper returns the new
        // image. Reset a single timer across both notification sources.
        self.pending = true;
        if unsafe { SetTimer(hwnd, SETTLE, SETTLE_MS, None) } == 0 {
            self.flush(hwnd, state);
        }
        msg == CHANGED
    }

    fn flush(&mut self, hwnd: HWND, state: &Weak<RefCell<PaneApp>>) {
        unsafe {
            KillTimer(hwnd, SETTLE);
        }
        if !std::mem::take(&mut self.pending) {
            return;
        }
        let current = self.key.as_ref().and_then(settings);
        let changed = std::mem::take(&mut self.force) || current.is_none() || current != self.last;
        self.last = current;
        if !changed {
            return;
        }
        let Some(state) = state.upgrade() else { return };
        let Ok(app) = state.try_borrow() else {
            // A modal loop can dispatch WM_TIMER while a pane is being edited.
            self.force = true;
            self.pending = true;
            unsafe {
                SetTimer(hwnd, SETTLE, 25, None);
            }
            return;
        };
        refraction::desktop_changed();
        palette::desktop_changed(&app);
        for view in &app.views {
            common::invalidate(view.window.hwnd().cast());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::{create_view, test_support, tests::test_state};
    use luciddesk_core::{Panel, PanelId, RectDip};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Graphics::Gdi::{GetUpdateRect, ValidateRect};
    use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, SendMessageW};

    fn assert_repaints(state: &RefCell<PaneApp>, expected: bool) {
        let app = state.borrow();
        assert!(!app.views.is_empty());
        for view in &app.views {
            let hwnd = view.window.hwnd().cast();
            unsafe {
                assert_eq!(GetUpdateRect(hwnd, null_mut(), 0) != 0, expected, "{:?}", view.id);
                ValidateRect(hwnd, std::ptr::null());
            }
        }
    }

    #[test]
    fn supervisor_refreshes_all_panes_once_even_if_a_modal_loop_intervenes() {
        let _sta = test_support::apartment();
        let folder = tempfile::tempdir().unwrap();
        let state = Rc::new(RefCell::new(test_state()));
        let ids = [1, 2, 3].map(PanelId::new);
        {
            let mut app = state.borrow_mut();
            app.workspace.panel_mut(ids[1]).unwrap().set_folder(Some(folder.path().into()));
            let mut search = Panel::new(ids[2], "Search", RectDip::default());
            search.set_search(true);
            app.workspace.add_panel(search).unwrap();
        }
        for id in ids {
            create_view(&state, id).unwrap();
        }
        let runtime = super::super::supervisor(&state).unwrap();
        let hwnd = runtime.hwnd().cast();
        unsafe {
            SendMessageW(hwnd, WM_SETTINGCHANGE, SPI_SETDESKWALLPAPER, 0);
            SendMessageW(hwnd, WM_SETTINGCHANGE, 0, 0);
            for view in &state.borrow().views {
                ValidateRect(view.window.hwnd().cast(), std::ptr::null());
            }
            let hold = state.borrow_mut();
            SendMessageW(hwnd, WM_TIMER, SETTLE, 0);
            drop(hold);
            assert_repaints(&state, false);
            SendMessageW(hwnd, WM_TIMER, SETTLE, 0);
            assert_repaints(&state, true);
            SendMessageW(hwnd, WM_TIMER, SETTLE, 0);
            assert_repaints(&state, false);
        }
    }

    #[test]
    fn search_alone_follows_registry_changes_without_wallpaper_broadcasts() {
        struct TestKey(String);
        impl Drop for TestKey {
            fn drop(&mut self) {
                CURRENT_USER.remove_tree(&self.0).unwrap();
            }
        }
        let _sta = test_support::apartment();
        let path = TestKey(format!(r"Software\LucidDesk.Tests\Wallpaper-{}", std::process::id()));
        let writer = CURRENT_USER.create(&path.0).unwrap();
        writer.set_string("WallPaper", "red.jpg").unwrap();
        let state = Rc::new(RefCell::new(test_state()));
        let id = PanelId::new(1);
        state.borrow_mut().workspace.panel_mut(id).unwrap().set_search(true);
        create_view(&state, id).unwrap();
        let weak = Rc::downgrade(&state);
        let host = windows_window::Window::new("Wallpaper notifications").create().unwrap();
        let hwnd = host.hwnd().cast();
        let mut watch = Watch::with_key(hwnd, Some(CURRENT_USER.open(&path.0).unwrap()));
        assert!(watch.subscription.is_some());
        let search = state.borrow().views[0].window.hwnd().cast();
        let wait = |watch: &mut Watch| {
            let deadline = Instant::now() + Duration::from_secs(3);
            let mut msg = MSG::default();
            while unsafe { PeekMessageW(&raw mut msg, hwnd, CHANGED, CHANGED, PM_REMOVE) } == 0 {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(watch.message(hwnd, msg.message, msg.wParam, &weak));
        };
        writer.set_string("MenuShowDelay", "20").unwrap();
        wait(&mut watch);
        assert_eq!(watch.last, settings(&writer));
        // PeekMessage can deliver unrelated sent messages during startup.
        unsafe {
            ValidateRect(search, std::ptr::null());
        }
        watch.message(hwnd, WM_TIMER, SETTLE, &weak);
        assert_repaints(&state, false);
        for name in ["green.jpg", "blue.jpg"] {
            writer.set_string("WallPaper", name).unwrap();
            wait(&mut watch);
        }
        assert_ne!(watch.last, settings(&writer));
        unsafe {
            ValidateRect(search, std::ptr::null());
        }
        watch.message(hwnd, WM_TIMER, SETTLE, &weak);
        assert_eq!(watch.last, settings(&writer));
        assert_repaints(&state, true);
        watch.message(hwnd, WM_TIMER, SETTLE, &weak);
        assert_repaints(&state, false);
    }
}
