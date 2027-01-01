//! Composition and show lifecycle shared by all settings windows.
use super::*;
use crate::pane::window::common;
use luciddesk_ui::controls::motion::ScalarMotion;
use luciddesk_window::composition::FirstFrame;
use std::cell::Cell;
use windows_sys::Win32::Foundation::{HWND, RECT};

const FINISH_RAISE: u32 = WM_APP + 218;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RevealMode {
    Hidden,
    Open,
    Restore,
}

enum Reveal {
    WaitingForPaint { mode: RevealMode, started: std::time::Instant },
    Cloaked(PendingReveal),
    Hidden(PreparedReveal),
}

pub(super) struct WindowHost {
    painter: Painter,
    family: String,
    language: &'static str,
    pub surface: Option<composition::Surface>,
    recovery: composition::PaintRecovery,
    presented: bool,
    skip_restore_snapshot: bool,
    raising: bool,
    reveal: Option<Reveal>,
    pub prepared: Rc<Cell<bool>>,
    component: &'static str,
}

pub(super) struct SettingsFrame<'a> {
    pub scene: &'a Scene,
    pub bounds: RECT,
    pub scale: f32,
    pub dark: bool,
    pub material: Backdrop,
    pub hover: Option<usize>,
    pub focus: Option<usize>,
    pub toggles: &'a HashMap<usize, f32>,
    pub motion: &'a motions::MotionFrame,
}

impl WindowHost {
    #[cfg(test)]
    pub fn revealing(&self) -> bool {
        self.reveal.is_some()
    }

    pub fn new(component: &'static str) -> Result<Self, String> {
        Ok(Self {
            painter: Painter::new().map_err(|e| e.to_string())?,
            family: fonts::family(),
            language: crate::i18n::language(),
            surface: None,
            recovery: composition::PaintRecovery::default(),
            presented: false,
            skip_restore_snapshot: false,
            raising: false,
            reveal: None,
            prepared: Rc::new(Cell::new(false)),
            component,
        })
    }

    // Keep the old formats on failure and retry on the next refresh.
    pub fn refresh_typography(&mut self) -> windows::core::Result<bool> {
        let language = crate::i18n::language();
        if self.language == language && fonts::with_family(|family| family == self.family) {
            return Ok(false);
        }
        self.painter = Painter::new()?;
        self.family = fonts::family();
        self.language = language;
        Ok(true)
    }

    pub fn frame_message(&mut self, hwnd: HWND, msg: u32, lp: isize) -> Option<isize> {
        match msg {
            // Win+D may request a paint with a nonzero, icon-sized client.
            // Validate it without rebuilding the scene or resizing its surface.
            WM_PAINT if unsafe { IsIconic(hwnd) != 0 } => {
                Self::acknowledge_paint(hwnd);
                Some(0)
            }
            WM_NCCALCSIZE | WM_NCPAINT => Some(0),
            WM_NCACTIVATE | WM_ERASEBKGND => Some(1),
            WM_WINDOWPOSCHANGING if lp != 0 && !self.raising => {
                // A partially occluded HostBackdrop can retain its old input
                // across a z-order change, even if the client is repainted.
                let pos = unsafe { *(lp as *const WINDOWPOS) };
                if is_raise(&pos)
                    && self.presented
                    && self.reveal.is_none()
                    && !self.skip_restore_snapshot
                    && self
                        .surface
                        .as_ref()
                        .is_some_and(composition::Surface::has_host_backdrop)
                    && raises_over_window(hwnd, pos.hwndInsertAfter)
                {
                    // A canceled position change need not send WINDOWPOSCHANGED.
                    self.raising = unsafe {
                        PostMessageW(hwnd, FINISH_RAISE, 0, 0) != 0 && cloak(hwnd, true).is_ok()
                    };
                }
                None
            }
            WM_WINDOWPOSCHANGED | FINISH_RAISE => {
                if self.raising {
                    // Uncloaking in the same composition pass can reuse the old
                    // sample. Wait for DWM to apply the new stacking order first.
                    unsafe {
                        let _ = windows::Win32::Graphics::Dwm::DwmFlush();
                        self.raising = cloak(hwnd, false).is_err();
                    }
                }
                (msg == FINISH_RAISE).then_some(0)
            }
            _ => None,
        }
    }

    pub fn reveal_message(&mut self, hwnd: HWND, msg: u32, wp: usize) -> bool {
        match msg {
            WM_SIZE if wp == SIZE_MINIMIZED as usize => {
                // A second minimize can interrupt either the paint or the commit.
                // Never let the previous reveal uncover or activate it later.
                if self.reveal.take().is_some() {
                    unsafe {
                        KillTimer(hwnd, REVEAL_TIMER);
                        let _ = cloak(hwnd, false);
                    }
                    if let Some(surface) = &self.surface {
                        let _ = surface.opacity(1.0);
                    }
                }
                // DWM's restore animation replays the scene behind the window
                // at minimization. Let the compositor sample the current scene.
                if !self.skip_restore_snapshot
                    && self
                        .surface
                        .as_ref()
                        .is_some_and(composition::Surface::has_live_backdrop)
                {
                    luciddesk_window::composition::disable_window_transitions(hwnd);
                    self.skip_restore_snapshot = true;
                }
                return false;
            }
            WM_SIZE if self.skip_restore_snapshot && unsafe { IsIconic(hwnd) == 0 } => {
                self.skip_restore_snapshot = false;
                // The last accepted frame predates the new stacking order.
                // Paint again while cloaked, then commit the material and fade.
                if unsafe { cloak(hwnd, true) }.is_ok() {
                    self.presented = false;
                    common::invalidate(hwnd);
                    self.prepare_reveal(hwnd, RevealMode::Restore);
                } else if animations_enabled()
                    && let Some(surface) = &self.surface
                {
                    let _ = surface.fade_in();
                }
                luciddesk_window::composition::set_window_transitions(hwnd, true);
                return false;
            }
            PREPARE_REVEAL => {
                if !self.skip_restore_snapshot && self.reveal.is_none() {
                    let mode = if wp != 0 { RevealMode::Hidden } else { RevealMode::Open };
                    self.prepare_reveal(hwnd, mode);
                }
            }
            WM_TIMER if wp == REVEAL_TIMER => {
                let surface = self.surface.as_ref();
                let playing = match &mut self.reveal {
                    Some(Reveal::WaitingForPaint { mode, started }) => {
                        if self.presented || started.elapsed().as_secs() >= 1 {
                            let mode = *mode;
                            unsafe { KillTimer(hwnd, REVEAL_TIMER) };
                            self.start_reveal(hwnd, mode);
                        } else if *mode == RevealMode::Hidden {
                            // Invalidation alone need not paint an invisible HWND.
                            unsafe { PostMessageW(hwnd, WM_PAINT, 0, 0) };
                        }
                        return true;
                    }
                    Some(Reveal::Cloaked(pending)) => pending.tick(hwnd, surface),
                    Some(Reveal::Hidden(pending)) => pending.tick(hwnd, &self.prepared, surface),
                    None => false,
                };
                if !playing {
                    self.reveal = None;
                }
            }
            _ => return false,
        }
        true
    }

    fn prepare_reveal(&mut self, hwnd: HWND, mode: RevealMode) {
        // A compositor commit can complete even when DXGI deferred the
        // first Present. Let the existing paint retry supply that frame.
        if !self.presented
            && unsafe { SetTimer(hwnd, REVEAL_TIMER, USER_TIMER_MINIMUM, None) } != 0
        {
            self.reveal = Some(Reveal::WaitingForPaint {
                mode,
                started: std::time::Instant::now(),
            });
        } else {
            self.start_reveal(hwnd, mode);
        }
    }

    fn start_reveal(&mut self, hwnd: HWND, mode: RevealMode) {
        let surface = self.surface.as_ref();
        if mode == RevealMode::Hidden {
            self.reveal = PreparedReveal::start(hwnd, surface).map(Reveal::Hidden);
            if self.reveal.is_none() {
                show_prepared_window(hwnd, &self.prepared);
            }
        } else {
            self.reveal = PendingReveal::start(hwnd, surface, mode).map(Reveal::Cloaked);
        }
    }

    pub fn acknowledge_paint(hwnd: HWND) {
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            BeginPaint(hwnd, &raw mut paint);
            EndPaint(hwnd, &raw const paint);
        }
    }

    pub fn paint(&mut self, hwnd: HWND, frame: SettingsFrame<'_>) {
        let SettingsFrame {
            scene,
            bounds,
            scale,
            dark,
            material,
            hover,
            focus,
            toggles,
            motion,
        } = frame;
        if bounds.right <= 0 || bounds.bottom <= 0 {
            return;
        }
        let raw = windows::Win32::Foundation::HWND(hwnd);
        let mut recreated = false;
        self.recovery.paint(
            hwnd,
            &mut self.surface,
            self.component,
            |surface| -> windows::core::Result<bool> {
                if let Some(old) = surface.take_if(|s| !s.is_current()) {
                    old.retire();
                    self.painter = Painter::new()?;
                }
                if surface.is_none() {
                    recreated = true;
                    self.presented = false;
                    *surface = Some(composition::Surface::new_settings(raw)?);
                }
                let surface = surface.as_mut().unwrap();
                surface.theme(raw, dark);
                // A shared tree already exists. Give it the final clip before
                // creating the glass rim so the first commit never references
                // a provisional square texture. Split trees attach on material().
                let prepare_glass = !self.presented
                    && material.base() == Backdrop::LiquidGlass
                    && surface.has_composition_clip();
                if !prepare_glass {
                    surface.material(raw, material)?;
                }
                let Some(target) = surface.try_begin_settings_frame(
                    bounds.right as u32,
                    bounds.bottom as u32,
                    scene.window_border_radius,
                    scale,
                )?
                else {
                    return Ok(false);
                };
                if prepare_glass {
                    surface.material(raw, material)?;
                }
                self.painter.paint_animated(
                    &target,
                    scene,
                    bounds.right as f32 / scale,
                    bounds.bottom as f32 / scale,
                    scale,
                    dark,
                    surface.native,
                    hover,
                    focus,
                    toggles,
                    motion,
                    surface.has_composition_clip(),
                )?;
                let accepted = surface.end_frame()?;
                self.presented |= accepted;
                Ok(accepted)
            },
        );
        if self.surface.is_none() {
            self.presented = false;
        }
        // The pending commit belongs to the retired tree. Even if its replacement
        // painted immediately, request a new commit before uncovering the HWND.
        if recreated || self.surface.is_none() {
            let mode = match &self.reveal {
                Some(Reveal::Cloaked(pending)) => pending.mode,
                Some(Reveal::Hidden(pending)) if pending.first_frame.is_some() => RevealMode::Hidden,
                _ => return,
            };
            self.reveal = Some(Reveal::WaitingForPaint {
                mode,
                started: std::time::Instant::now(),
            });
        }
    }
}

fn is_raise(pos: &WINDOWPOS) -> bool {
    let excluded = SWP_NOZORDER | SWP_SHOWWINDOW | SWP_HIDEWINDOW | SWP_FRAMECHANGED;
    let stationary = SWP_NOMOVE | SWP_NOSIZE;
    pos.flags & (excluded | stationary) == stationary
        && pos.hwndInsertAfter != HWND_BOTTOM
        && pos.hwndInsertAfter != HWND_NOTOPMOST
}

fn cloaked(hwnd: HWND) -> bool {
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    let mut flags = 0u32;
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&raw mut flags).cast(),
            size_of::<u32>() as u32,
        );
    }
    flags != 0
}

fn raises_over_window(hwnd: HWND, after: HWND) -> bool {
    unsafe {
        let mut rect = RECT::default();
        if IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || cloaked(hwnd)
            || GetWindowRect(hwnd, &raw mut rect) == 0
        {
            return false;
        }
        let top = after == HWND_TOP || after == HWND_TOPMOST;
        let topmost = after == HWND_TOPMOST
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
        let mut above = hwnd;
        let mut overlaps = false;
        // Bound the walk in case other applications rearrange their windows.
        for _ in 0..128 {
            above = GetWindow(above, GW_HWNDPREV);
            if above == after {
                return overlaps;
            }
            if above.is_null() || above == hwnd {
                break;
            }
            if overlaps {
                continue;
            }
            let mut bounds = RECT::default();
            if IsWindowVisible(above) != 0
                && IsIconic(above) == 0
                && GetAncestor(above, GA_ROOTOWNER) != hwnd
                && (topmost || GetWindowLongW(above, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0)
                && GetWindowRect(above, &raw mut bounds) != 0
                && bounds.left < rect.right
                && bounds.right > rect.left
                && bounds.top < rect.bottom
                && bounds.bottom > rect.top
                && !cloaked(above)
            {
                if top {
                    return true;
                }
                overlaps = true;
            }
        }
        false
    }
}

struct PendingReveal {
    mode: RevealMode,
    started: std::time::Instant,
    ready: Box<dyn Fn() -> bool>,
    fade: bool,
}

impl PendingReveal {
    fn start(
        hwnd: windows_sys::Win32::Foundation::HWND,
        surface: Option<&composition::Surface>,
        mode: RevealMode,
    ) -> Option<Self> {
        // Only a shared tree can fade its content and background together.
        let fade = animations_enabled()
            && surface.is_some_and(|s| {
                s.has_composition_clip() && (s.uses_glass() || s.opacity(0.0).is_ok())
            });
        let ready = surface
            .and_then(|s| s.commit_ready().ok())
            .unwrap_or_else(|| Box::new(|| true));
        if unsafe { SetTimer(hwnd, REVEAL_TIMER, USER_TIMER_MINIMUM, None) } != 0 {
            return Some(Self {
                mode,
                started: std::time::Instant::now(),
                ready,
                fade,
            });
        }
        if let Some(surface) = surface {
            let _ = surface.opacity(1.0);
        }
        Self::uncloak(hwnd, mode);
        None
    }

    fn uncloak(hwnd: HWND, mode: RevealMode) {
        unsafe {
            let _ = cloak(hwnd, false);
            // Windows has already handled activation on restore. The user
            // may have focused another window while the commit was pending.
            if mode == RevealMode::Open {
                SetForegroundWindow(hwnd);
            }
        }
    }

    fn tick(
        &mut self,
        hwnd: windows_sys::Win32::Foundation::HWND,
        surface: Option<&composition::Surface>,
    ) -> bool {
        let timed_out = self.started.elapsed().as_secs() >= 1;
        if !(self.ready)() && !timed_out {
            return true;
        }
        // Commit glass and content at their final size while still cloaked.
        // Submit the fade on the same root and wait for that commit too, so
        // DWM never reveals a transparent window before the animation starts.
        if self.fade
            && !timed_out
            && let Some(surface) = surface.filter(|s| s.uses_glass())
        {
            self.fade = false;
            if surface.fade_in().is_ok()
                && let Ok(ready) = surface.commit_ready()
            {
                self.ready = ready;
                return true;
            }
        }
        unsafe { KillTimer(hwnd, REVEAL_TIMER) };
        Self::uncloak(hwnd, self.mode);
        if self.fade
            && let Some(surface) = surface
            && (timed_out || surface.fade_in().is_err())
        {
            let _ = surface.opacity(1.0);
        }
        false
    }
}

pub(super) unsafe fn show(
    hwnd: windows_sys::Win32::Foundation::HWND,
    prepared: &std::cell::Cell<bool>,
) {
    unsafe {
        // Paint at the final size before starting either reveal path.
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        // Cloaking keeps the visible HWND in DWM composition without exposing
        // a partial frame. A hidden HWND cannot prepare host backdrop sampling.
        if composition::downlevel_transient_windows() {
            if PostMessageW(hwnd, PREPARE_REVEAL, 1, 0) == 0 {
                show_prepared_window(hwnd, prepared);
            }
        } else if cloak(hwnd, true).is_ok() {
            prepared.set(true);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            if PostMessageW(hwnd, PREPARE_REVEAL, 0, 0) == 0 {
                let _ = cloak(hwnd, false);
                SetForegroundWindow(hwnd);
            }
        } else {
            show_prepared_window(hwnd, prepared);
        }
    }
}

struct PreparedReveal {
    first_frame: Option<FirstFrame>,
    fade: Option<ScalarMotion>,
}

impl PreparedReveal {
    fn start(
        hwnd: windows_sys::Win32::Foundation::HWND,
        surface: Option<&composition::Surface>,
    ) -> Option<Self> {
        let surface = surface?;
        let fade = (animations_enabled() && surface.opacity(0.0).is_ok())
            .then(|| ScalarMotion::settled(0.0));
        if fade.is_some() {
            luciddesk_window::composition::set_window_transitions(hwnd, false);
        }
        if let Ok(ready) = surface.commit_ready()
            && unsafe { SetTimer(hwnd, REVEAL_TIMER, USER_TIMER_MINIMUM, None) } != 0
        {
            return Some(Self {
                first_frame: Some(FirstFrame::new(ready)),
                fade,
            });
        }
        if fade.is_some() {
            luciddesk_window::composition::set_window_transitions(hwnd, true);
        }
        let _ = surface.opacity(1.0);
        None
    }

    fn tick(
        &mut self,
        hwnd: windows_sys::Win32::Foundation::HWND,
        prepared: &std::cell::Cell<bool>,
        surface: Option<&composition::Surface>,
    ) -> bool {
        if let Some(frame) = &self.first_frame {
            if !frame.ready() {
                return true;
            }
            self.first_frame = None;
            show_prepared_window(hwnd, prepared);
            // Restore native transitions right after the initial show so closing
            // and minimizing keep their OS animations even if closed mid-fade.
            luciddesk_window::composition::set_window_transitions(hwnd, true);
            // Start the fade on the next tick so precomposing and showing the
            // window cannot use up the animation time.
            if self.fade.is_some() {
                return true;
            }
        }
        if let (Some(fade), Some(surface)) = (&mut self.fade, surface) {
            let (opacity, playing) = fade.retarget(
                1.0,
                std::time::Instant::now(),
                animations_enabled(),
                crate::pane::animation::SETTINGS_DURATION,
            );
            if surface.opacity(opacity).is_ok() && playing {
                return true;
            }
            let _ = surface.opacity(1.0);
        }
        unsafe {
            KillTimer(hwnd, REVEAL_TIMER);
        }
        false
    }
}

fn show_prepared_window(
    hwnd: windows_sys::Win32::Foundation::HWND,
    prepared: &std::cell::Cell<bool>,
) {
    prepared.set(true);
    unsafe {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0);
        SetForegroundWindow(hwnd);
    }
}

unsafe fn cloak(
    hwnd: windows_sys::Win32::Foundation::HWND,
    hidden: bool,
) -> windows::core::Result<()> {
    unsafe {
        crate::pane::native_graphics::set_attribute(
            windows::Win32::Foundation::HWND(hwnd),
            windows::Win32::Graphics::Dwm::DWMWA_CLOAK.0,
            &i32::from(hidden),
        )
    }
}

#[cfg(test)]
#[test]
fn typography_refresh_only_rebuilds_stale_formats() {
    let _sta = crate::pane::test_support::apartment();
    let mut host = WindowHost::new("settings.test").unwrap();
    assert!(!host.refresh_typography().unwrap());
    host.family.clear();
    assert!(host.refresh_typography().unwrap());
    assert_eq!(host.family, fonts::family());
    let initial = host.language;
    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            let changed = host.language != crate::i18n::language();
            assert_eq!(host.refresh_typography().unwrap(), changed);
            assert!(!host.refresh_typography().unwrap());
        });
    }
    host.refresh_typography().unwrap();
    assert_eq!(host.language, initial);
}

#[cfg(test)]
#[test]
fn settings_switches_renderers_on_the_same_window() {
    use crate::pane::native_graphics;
    use luciddesk_window::composition::{adapter_choices, graphics_status};
    let _sta = crate::pane::test_support::apartment();
    let window = luciddesk_window::visibility::HiddenWindow::create(
        "Graphics settings", (640, 420), WS_POPUP, WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
        std::ptr::null_mut(), |_, _, _, _| None,
    ).unwrap();
    let mut host = WindowHost::new("test.graphics").unwrap();
    let store = WorkspaceStore::open_in_memory().unwrap();
    let scene = Scene::empty(Backdrop::Mica, 212.0, 32.0);
    let mut draw = |mode: &str, adapter: &str| {
        store.save_preference("graphics_adapter", adapter).unwrap();
        store.save_preference("graphics_mode", mode).unwrap();
        let changed = native_graphics::load(&store).unwrap();
        if let Some(surface) = &host.surface {
            assert_eq!(surface.is_current(), !changed);
        }
        host.paint(window.hwnd().cast(), SettingsFrame {
            scene: &scene, bounds: RECT { right: 640, bottom: 420, ..RECT::default() },
            scale: 1.0, dark: false, material: Backdrop::Mica, hover: None, focus: None,
            toggles: &HashMap::new(), motion: &motions::MotionFrame::default(),
        });
        assert!(host.surface.as_ref().unwrap().is_current());
        let status = graphics_status().unwrap();
        eprintln!("Settings frame ({mode}): {status:?}");
        status
    };
    draw("auto", "");
    assert!(draw("software", "").software);
    for choice in adapter_choices().unwrap() {
        for mode in ["auto", "hardware"] {
            let status = draw(mode, &choice.id);
            if !status.fallback && !status.forced {
                assert!(!status.software);
                assert_eq!(status.name, choice.name);
            }
        }
    }
    let status = draw("hardware", "missing");
    assert!(status.fallback || status.forced);
    assert!(draw("software", "missing").software);
    draw("auto", "");
}

#[cfg(test)]
#[test]
fn only_stationary_raises_need_a_new_background_sample() {
    let flags = SWP_NOMOVE | SWP_NOSIZE;
    let mut pos = WINDOWPOS {
        flags,
        hwndInsertAfter: HWND_TOP,
        ..Default::default()
    };
    assert!(is_raise(&pos));
    for excluded in [SWP_NOZORDER, SWP_SHOWWINDOW, SWP_HIDEWINDOW, SWP_FRAMECHANGED] {
        pos.flags = flags | excluded;
        assert!(!is_raise(&pos));
    }
    for change in [SWP_NOMOVE, SWP_NOSIZE, 0] {
        pos.flags = change;
        assert!(!is_raise(&pos));
    }
    pos.flags = flags;
    for below in [HWND_BOTTOM, HWND_NOTOPMOST] {
        pos.hwndInsertAfter = below;
        assert!(!is_raise(&pos));
    }
}

#[cfg(test)]
#[test]
fn canceled_settings_raise_releases_its_cloak() {
    if composition::downlevel_transient_windows() {
        return;
    }
    let _sta = crate::pane::test_support::apartment();
    let window = luciddesk_window::visibility::HiddenWindow::create(
        "Canceled settings raise",
        (96, 64),
        WS_POPUP,
        WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
        std::ptr::null_mut(),
        |_, _, _, _| None,
    )
    .unwrap();
    let hwnd = window.hwnd();
    let mut host = WindowHost::new("settings.test").unwrap();
    unsafe { cloak(hwnd, true).unwrap() };
    host.raising = true;
    assert_eq!(host.frame_message(hwnd, FINISH_RAISE, 0), Some(0));
    assert!(!host.raising);
    assert!(!cloaked(hwnd));
    // The fallback posted for a finished raise must not undo a later cloak.
    unsafe { cloak(hwnd, true).unwrap() };
    assert_eq!(host.frame_message(hwnd, FINISH_RAISE, 0), Some(0));
    assert!(cloaked(hwnd));
    unsafe { cloak(hwnd, false).unwrap() };
}

#[cfg(test)]
#[test]
fn only_live_settings_backdrops_skip_the_minimized_snapshot() {
    let _sta = crate::pane::test_support::apartment();
    let window = luciddesk_window::visibility::HiddenWindow::create(
        "Settings restore",
        (320, 240),
        WS_POPUP,
        WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
        std::ptr::null_mut(),
        |_, _, _, _| None,
    )
    .unwrap();
    let hwnd = window.hwnd();
    let raw = windows::Win32::Foundation::HWND(hwnd);
    let mut host = WindowHost::new("settings.test").unwrap();
    host.surface = Some(composition::Surface::new_settings(raw).unwrap());

    for material in [
        Backdrop::solid_default(true),
        Backdrop::Mica,
        Backdrop::MicaAlt,
        Backdrop::Acrylic,
        Backdrop::LiquidGlass,
    ] {
        host.surface.as_mut().unwrap().material(raw, material).unwrap();
        let live = !composition::downlevel_transient_windows()
            && !matches!(material, Backdrop::Solid { .. });
        // WM_SIZE must still reach the normal layout handler.
        host.presented = true;
        assert!(!host.reveal_message(hwnd, WM_SIZE, 0));
        assert!(!host.skip_restore_snapshot);
        assert!(!host.revealing());
        assert!(!host.reveal_message(hwnd, WM_SIZE, SIZE_MINIMIZED as usize));
        assert_eq!(host.skip_restore_snapshot, live, "{material:?}");
        assert!(!host.reveal_message(hwnd, WM_SIZE, 0));
        assert!(!host.skip_restore_snapshot);
        assert_eq!(host.revealing(), live, "{material:?}");
        if live {
            // The old frame cannot release the cloak, even after a timer tick.
            assert!(cloaked(hwnd));
            host.reveal_message(hwnd, WM_TIMER, REVEAL_TIMER);
            assert!(matches!(host.reveal, Some(Reveal::WaitingForPaint {
                mode: RevealMode::Restore, ..
            })));
            host.presented = true;
            host.reveal_message(hwnd, WM_TIMER, REVEAL_TIMER);
            assert!(matches!(host.reveal, Some(Reveal::Cloaked(_))));
            assert!(cloaked(hwnd));
            // Interrupt the in-flight commit and ignore its queued timer.
            host.reveal_message(hwnd, WM_SIZE, SIZE_MINIMIZED as usize);
            host.reveal_message(hwnd, WM_TIMER, REVEAL_TIMER);
            assert!(!host.revealing() && !cloaked(hwnd));
            host.reveal_message(hwnd, WM_SIZE, 0);
            assert!(host.revealing() && cloaked(hwnd));
            host.presented = true;
            host.reveal_message(hwnd, WM_TIMER, REVEAL_TIMER);
            let Some(Reveal::Cloaked(pending)) = &mut host.reveal else { panic!() };
            pending.ready = Box::new(|| false);
            pending.started -= std::time::Duration::from_secs(2);
            host.reveal_message(hwnd, WM_TIMER, REVEAL_TIMER);
            assert!(!host.revealing() && !cloaked(hwnd));
        }
    }
}

#[cfg(test)]
#[test]
fn settings_wait_for_accepted_glass_frame_before_reveal() {
    use std::time::Duration;
    let _sta = crate::pane::test_support::apartment();
    let window = luciddesk_window::visibility::HiddenWindow::create(
        "Deferred glass reveal",
        (320, 240),
        WS_POPUP,
        WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
        std::ptr::null_mut(),
        |_, _, _, _| None,
    )
    .unwrap();
    let hwnd = window.hwnd().cast();
    let mut host = WindowHost::new("settings.test").unwrap();
    let surface =
        composition::Surface::new_settings(windows::Win32::Foundation::HWND(hwnd)).unwrap();
    surface.defer_frame_for_test(Duration::from_secs(1));
    host.surface = Some(surface);
    let mut scene = Scene::empty(Backdrop::LiquidGlass, 212.0, 32.0);
    scene.window_border_radius = Some(8.0);
    let paint = |host: &mut WindowHost| {
        host.paint(
            hwnd,
            SettingsFrame {
                scene: &scene,
                bounds: RECT {
                    right: 320,
                    bottom: 240,
                    ..RECT::default()
                },
                scale: 1.0,
                dark: true,
                material: Backdrop::LiquidGlass,
                hover: None,
                focus: None,
                toggles: &HashMap::new(),
                motion: &motions::MotionFrame::default(),
            },
        );
    };
    paint(&mut host);
    assert!(!host.presented);
    host.reveal_message(hwnd, PREPARE_REVEAL, 0);
    host.reveal_message(hwnd, WM_TIMER, REVEAL_TIMER);
    assert!(matches!(host.reveal, Some(Reveal::WaitingForPaint { .. })));
    host.surface
        .as_ref()
        .unwrap()
        .defer_frame_for_test(Duration::ZERO);
    paint(&mut host);
    assert!(host.presented);
    host.reveal_message(hwnd, WM_TIMER, REVEAL_TIMER);
    assert!(matches!(host.reveal, Some(Reveal::Cloaked(_))));
    host.surface.as_mut().unwrap().fail_next_material_for_test();
    paint(&mut host);
    assert!(host.surface.is_none());
    assert!(!host.presented);
    host.reveal_message(hwnd, WM_TIMER, REVEAL_TIMER);
    assert!(matches!(host.reveal, Some(Reveal::WaitingForPaint { mode: RevealMode::Open, .. })));
    host.recovery = composition::PaintRecovery::default();
    paint(&mut host);
    host.reveal_message(hwnd, WM_TIMER, REVEAL_TIMER);
    assert!(matches!(host.reveal, Some(Reveal::Cloaked(_))));
    unsafe { KillTimer(hwnd, REVEAL_TIMER) };
}

#[cfg(test)]
#[test]
fn prepared_window_stays_hidden_until_its_transparent_first_frame_is_ready() {
    let _sta = crate::pane::test_support::apartment();
    let _graphics = crate::pane::native_graphics::GraphicsLifetime;
    let window = luciddesk_window::visibility::HiddenWindow::create(
        "Prepared settings reveal",
        (96, 64),
        WS_POPUP,
        WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
        std::ptr::null_mut(),
        |_, _, _, _| None,
    )
    .unwrap();
    let hwnd = window.hwnd().cast();
    let surface =
        composition::Surface::new_settings(windows::Win32::Foundation::HWND(hwnd)).unwrap();
    surface.opacity(0.0).unwrap();
    let committed = Rc::new(Cell::new(false));
    let ready = Rc::clone(&committed);
    let prepared = Cell::new(false);
    let mut reveal = PreparedReveal {
        first_frame: Some(FirstFrame::new(Box::new(move || ready.get()))),
        fade: Some(ScalarMotion::settled(0.0)),
    };

    assert!(reveal.tick(hwnd, &prepared, Some(&surface)));
    assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
    committed.set(true);
    assert!(reveal.tick(hwnd, &prepared, Some(&surface)));
    assert!(prepared.get());
    assert_ne!(unsafe { IsWindowVisible(hwnd) }, 0);
    assert_eq!(surface.current_opacity(), 0.0);

    // Starting the compositor fade from a committed 0-opacity frame updates the tracked target opacity.
    surface.fade_in().unwrap();
    assert_eq!(surface.current_opacity(), 1.0);
}
