//! Window visibility checks and opacity transitions shared by pane hosts.
use super::{animation::PANE_SHOW_DURATION, composition::Surface};
use luciddesk_window::controls::motion::ScalarMotion;
use std::time::Instant;
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};

const CLOSE: u32 = WM_APP + 198;
pub(super) const DESKTOP_HIDE: u32 = WM_APP + 203;
pub(super) const DESKTOP_SHOW: u32 = WM_APP + 204;
pub(super) const RECHECK_VISIBILITY: u32 = WM_APP + 206;
pub(super) const RESTORE: u32 = WM_APP + 196;
pub(super) const CLOSED: u32 = WM_APP + 197;
const TIMER: usize = 0x4c5056;
const CLOSE_STATE: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.CloseAnimation");

pub(super) fn drawable(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 }
}

pub(super) fn from_message(hwnd: HWND, msg: u32, wp: usize) -> Option<bool> {
    match msg {
        // WM_SHOWWINDOW can precede the visibility style change.
        WM_SHOWWINDOW => Some(wp != 0 && unsafe { IsIconic(hwnd) == 0 }),
        WM_SIZE if wp == SIZE_MINIMIZED as usize => Some(false),
        WM_WINDOWPOSCHANGED | WM_SIZE | RECHECK_VISIBILITY => Some(drawable(hwnd)),
        _ => None,
    }
}

pub(super) fn request_close(hwnd: HWND) -> bool {
    let phase = unsafe { GetPropW(hwnd, CLOSE_STATE) } as usize;
    if phase == 1 { return true; }
    if phase == 2 || !super::scrollbar::animations_enabled() || unsafe { IsWindowVisible(hwnd) } == 0 {
        return false;
    }
    unsafe {
        if SetPropW(hwnd, CLOSE_STATE, 1usize as _) == 0 { return false; }
        if PostMessageW(hwnd, CLOSE, 0, 0) == 0 {
            RemovePropW(hwnd, CLOSE_STATE);
            return false;
        }
        windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(hwnd, 0);
    }
    true
}

fn finish_close(hwnd: HWND) {
    unsafe {
        SetPropW(hwnd, CLOSE_STATE, 2usize as _);
        windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(hwnd, 1);
        PostMessageW(hwnd, CLOSED, 0, 0);
    }
}

#[derive(Default)]
pub(super) struct Transition {
    timer: super::frame_clock::FrameTimer<TIMER>,
    pending: bool,
    closing: bool,
    hiding: bool,
    from: f32,
    opacity: Option<f32>,
    track: Option<ScalarMotion>,
}

impl Transition {
    pub fn opacity(&self) -> f32 { self.opacity.unwrap_or(1.0) }

    /// Begin the usual entrance transition after a transparent surface has a frame.
    pub fn reveal_after_present(&mut self, hwnd: HWND, surface: &Surface, animated: bool) -> windows::core::Result<()> {
        self.from = 0.0;
        self.track = None;
        self.timer.stop(hwnd);
        self.pending = animated && self.timer.start(hwnd);
        let opacity = if self.pending { 0.0 } else { 1.0 };
        surface.opacity(opacity)?;
        self.opacity = Some(opacity);
        Ok(())
    }

    pub fn message(&mut self, hwnd: HWND, msg: u32, wp: usize, lp: isize,
        surface: Option<&Surface>, mut companion: impl FnMut(f32)) -> bool {
        let flags = if msg == WM_WINDOWPOSCHANGING {
            unsafe { (*(lp as *const WINDOWPOS)).flags }
        } else { 0 };
        if msg == RESTORE {
            unsafe { RemovePropW(hwnd, CLOSE_STATE); }
            self.closing = false;
            self.hiding = false;
            self.complete(hwnd, surface, &mut companion);
            return true;
        }
        if msg == WM_DESTROY || flags & SWP_HIDEWINDOW != 0 {
            self.pending = false;
            self.track = None;
            self.timer.stop(hwnd);
        }
        // Activation/z-order changes may repeat SHOWWINDOW for an already
        // visible HWND. Only a real hidden-to-visible transition starts a fade.
        let showing = flags & SWP_SHOWWINDOW != 0 && unsafe { IsWindowVisible(hwnd) } == 0;
        if matches!(msg, DESKTOP_HIDE | DESKTOP_SHOW) && self.closing { return true; }
        if msg == DESKTOP_HIDE && !super::desktop_toggle::hidden() { return true; }
        // Only request_close may initiate a close. Ignore unsolicited or stale
        // notifications rather than turning a broadcast into a persisted delete.
        if msg == CLOSE && (unsafe { GetPropW(hwnd, CLOSE_STATE) } as usize != 1 || self.closing) {
            return true;
        }
        if msg == CLOSE || msg == DESKTOP_HIDE || msg == DESKTOP_SHOW || (showing && !self.closing) {
            self.closing = msg == CLOSE;
            self.hiding = msg == DESKTOP_HIDE;
            self.from = if self.closing || self.hiding || msg == DESKTOP_SHOW { self.opacity() } else { 0.0 };
            self.track = None;
            self.pending = super::scrollbar::animations_enabled() && surface.is_some();
            if self.pending {
                self.opacity = Some(self.from);
                companion(self.from);
                self.pending = surface.unwrap().opacity(self.from).is_ok()
                    && self.timer.start(hwnd);
            }
            if !self.pending { self.complete(hwnd, surface, &mut companion); }
            return matches!(msg, CLOSE | DESKTOP_HIDE | DESKTOP_SHOW);
        }
        if !self.timer.tick(hwnd, msg, wp, lp) { return false; }
        if !self.pending && self.track.is_none() { return true; }
        if self.pending {
            self.pending = false;
            self.track = Some(ScalarMotion::settled(self.from));
        }
        let target = if self.closing || self.hiding { 0.0 } else { 1.0 };
        let (opacity, playing) = self.track.as_mut().map_or((target, false), |motion| {
            motion.retarget(target, Instant::now(), true, PANE_SHOW_DURATION)
        });
        self.opacity = Some(opacity);
        companion(opacity);
        let applied = surface.is_some_and(|surface| surface.opacity(opacity).is_ok());
        if !playing || !applied { self.complete(hwnd, surface, &mut companion); }
        true
    }

    fn complete(&mut self, hwnd: HWND, surface: Option<&Surface>, companion: &mut impl FnMut(f32)) {
        self.pending = false;
        self.track = None;
        self.timer.stop(hwnd);
        let opacity = if self.closing || self.hiding { 0.0 } else { 1.0 };
        self.opacity = Some(opacity);
        companion(opacity);
        if let Some(surface) = surface { let _ = surface.opacity(opacity); }
        if self.hiding {
            self.hiding = false;
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
                // The owner callback is busy during ShowWindow. Recheck actual
                // visibility after dispatch so a quick restore wins over a stale hide.
                PostMessageW(hwnd, RECHECK_VISIBILITY, 0, 0);
            }
        }
        if self.closing {
            // Keep the window recoverable if persistence rejects the close.
            self.closing = false;
            finish_close(hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restored_surface_applies_material_transparently_then_reveals_after_present() {
        let _sta = crate::pane::test_support::apartment();
        for animated in [false, true] {
            let window = windows_window::Window::new("Cold surface restore")
                .size(96, 64).style(WS_POPUP)
                .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP)
                .create().unwrap();
            let hwnd = windows::Win32::Foundation::HWND(window.hwnd().cast());
            let mut surface = Surface::new_pane_with_opacity(hwnd, 0.0).unwrap();
            surface.theme(hwnd, false);
            surface.material(hwnd, luciddesk_core::Backdrop::Solid { color: 0xffeeee, opacity: 1.0 }).unwrap();
            assert_eq!(surface.current_opacity(), 0.0);
            assert!(surface.present(96, 64, &[0; 96 * 64 * 4]).unwrap());
            let mut transition = Transition::default();
            transition.reveal_after_present(hwnd.0, &surface, animated).unwrap();
            assert_eq!(surface.current_opacity(), if animated { 0.0 } else { 1.0 });
            assert_eq!(transition.pending, animated);
        }
    }

    #[test]
    fn language_notification_and_unsolicited_close_preserve_visibility() {
        assert!(![CLOSE, CLOSED, RESTORE, DESKTOP_HIDE, DESKTOP_SHOW].contains(&crate::i18n::CHANGED));
        let window = windows_window::Window::new("Language visibility regression")
            .size(1, 1).style(WS_POPUP)
            .on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0))
            .create().unwrap();
        let hwnd = window.hwnd().cast();
        let mut transition = Transition::default();
        assert!(!transition.message(hwnd, crate::i18n::CHANGED, 0, 0, None,
            |_| panic!("language notification changed opacity")));
        assert!(transition.message(hwnd, CLOSE, 0, 0, None,
            |_| panic!("unsolicited close changed opacity")));
        assert_eq!(transition.opacity(), 1.0);
        assert!(!transition.closing);
        assert!(unsafe { GetPropW(hwnd, CLOSE_STATE) }.is_null());
    }

    #[test]
    fn repeated_show_and_move_preserve_visible_surface_opacity() {
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("Visibility regression")
            .size(96, 64).style(WS_POPUP)
            .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP)
            .create().unwrap();
        let hwnd = window.hwnd().cast();
        let surface = Surface::new_with_opacity(windows::Win32::Foundation::HWND(hwnd), 0.65).unwrap();
        let mut transition = Transition { opacity: Some(0.65), ..Default::default() };
        unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE); }
        for flags in [SWP_SHOWWINDOW, SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE, SWP_NOACTIVATE] {
            let mut position = WINDOWPOS { hwnd, flags, ..Default::default() };
            transition.message(hwnd, WM_WINDOWPOSCHANGING, 0,
                (&raw mut position) as isize, Some(&surface), |_| panic!("unexpected opacity change"));
            assert_eq!(transition.opacity(), 0.65);
            assert_eq!(surface.current_opacity(), 0.65);
            assert!(!transition.pending);
        }
        unsafe { ShowWindow(hwnd, SW_HIDE); }
        let mut position = WINDOWPOS { hwnd, flags: SWP_SHOWWINDOW, ..Default::default() };
        transition.message(hwnd, WM_WINDOWPOSCHANGING, 0,
            (&raw mut position) as isize, Some(&surface), |_| {});
        assert_eq!(transition.opacity(), if super::super::scrollbar::animations_enabled() { 0.0 } else { 1.0 });
        // Desktop restoration uses the same entrance transition.
        unsafe { SetPropW(hwnd, super::super::desktop_toggle::HIDDEN_WINDOW, 1usize as _); }
        transition.message(hwnd, WM_WINDOWPOSCHANGING, 0,
            (&raw mut position) as isize, Some(&surface), |_| {});
        let initial = if super::super::scrollbar::animations_enabled() { 0.0 } else { 1.0 };
        assert_eq!(transition.opacity(), initial);
        assert_eq!(surface.current_opacity(), initial);
        assert_eq!(transition.pending, initial == 0.0);
        assert!(transition.track.is_none());
        unsafe { RemovePropW(hwnd, super::super::desktop_toggle::HIDDEN_WINDOW); }
    }
}
