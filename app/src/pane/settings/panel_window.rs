//! Transient per-panel settings window. Closes as soon as it loses focus.
use super::*;
use crate::pane::window::common;
use luciddesk_core::{IconDisplay, IconSize, PaneOptions, PanelTabStyle, PanelText};
use std::ffi::c_void;
use windows_sys::Win32::{
    Foundation::POINT,
    UI::{
        Controls::WM_MOUSELEAVE,
        Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
        WindowsAndMessaging::{
            DestroyWindow, GetCursorPos, GetSystemMetrics, HTCAPTION, HTCLIENT, HWND_TOPMOST,
            IsIconic, IsWindowVisible, KillTimer, SWP_SHOWWINDOW, SetForegroundWindow,
            SetTimer, SetWindowPos, SystemParametersInfoW, USER_TIMER_MINIMUM, WA_INACTIVE,
            WM_ACTIVATE, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
            WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCACTIVATE,
            WM_NCCALCSIZE, WM_NCHITTEST, WM_NCPAINT, WM_PAINT, WM_TIMER, WS_EX_NOREDIRECTIONBITMAP,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
};
use std::time::{Duration, Instant};

const MOTION_TIMER: usize = 1;
const SCROLL_DURATION: Duration = Duration::from_millis(240);

const WIDTH: i32 = 760;
const HEIGHT: i32 = 620;
const SIDEBAR: f32 = 188.0;
const CONTENT_LEFT: f32 = 212.0;
const RADIUS: f32 = 12.0;
const TABS: [(&str, &str); 3] = [
    ("ui-panel-layout", "\u{e80c}"),
    ("ui-view", "\u{e8fd}"),
    ("ui-theme-materials", "\u{e790}"),
];

thread_local! {
    static PANEL_WINDOW: RefCell<Option<crate::window_visibility::HiddenWindow>> = const { RefCell::new(None) };
}

pub(in crate::pane) fn show(state: &Rc<RefCell<PaneApp>>, target: PanelId) -> Result<(), String> {
    let (owner, title) = {
        let app = state.borrow();
        let panel = app
            .workspace
            .panel(target)
            .ok_or_else(|| "panel not found".to_string())?;
        let owner = app
            .views
            .iter()
            .find(|view| view.id == target || view.model.borrow().active_tab == target)
            .or_else(|| app.views.first())
            .map(|view| view.window.hwnd().cast())
            .unwrap_or(std::ptr::null_mut());
        let title = format!(
            "{} - {}",
            crate::i18n::text("ui-panel-settings"),
            panel.title()
        );
        (owner, title)
    };
    let previous = PANEL_WINDOW.with(|slot| slot.borrow_mut().take());
    drop(previous);

    let weak = Rc::downgrade(state);
    let painter = Painter::new().map_err(|e| e.to_string())?;
    let mut surface: Option<composition::Surface> = None;
    let mut recovery = composition::PaintRecovery::default();
    let mut hover: Option<usize> = None;
    let mut pressed: Option<usize> = None;
    let mut tab = 0usize;
    let mut scroll = 0.0f32;
    let mut scroll_target = 0.0f32;
    let mut scroll_motion = ToggleMotion::settled(0.0, Instant::now());
    let mut scroll_max = 0.0f32;
    let mut scroll_drag: Option<f32> = None;
    let mut scroll_hover: Option<usize> = None;
    let mut toggle_motion = std::collections::HashMap::<usize, ToggleMotion>::new();
    let mut toggle_positions = std::collections::HashMap::<usize, f32>::new();
    let mut interface_motion = motions::InterfaceMotion::default();
    let mut motion_timer_running = false;

    let window = crate::window_visibility::HiddenWindow::create(
        &title,
        (WIDTH, HEIGHT),
        WS_POPUP,
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP,
        owner,
        move |hwnd, msg, wp, lp| {
            if msg == WM_NCCALCSIZE || msg == WM_NCPAINT {
                return Some(0);
            }
            if matches!(msg, WM_NCACTIVATE | WM_ERASEBKGND) {
                return Some(1);
            }
            match msg {
                WM_ACTIVATE => {
                    if wp & 0xffff == WA_INACTIVE as usize {
                        unsafe { DestroyWindow(hwnd) };
                    }
                    return Some(0);
                }
                WM_CLOSE => {
                    unsafe { DestroyWindow(hwnd) };
                    return Some(0);
                }
                WM_DESTROY => return Some(0),
                WM_TIMER if wp == MOTION_TIMER => {
                    let visible = motion_timer_running && unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 };
                    if visible {
                        common::invalidate(hwnd);
                    } else if motion_timer_running {
                        motion_timer_running = false;
                        unsafe { KillTimer(hwnd, MOTION_TIMER); }
                    }
                    return Some(0);
                }
                WM_KEYDOWN if wp == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE as usize => {
                    unsafe { DestroyWindow(hwnd) };
                    return Some(0);
                }
                WM_NCHITTEST => {
                    let mut point = common::point(lp);
                    unsafe { windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &raw mut point); }
                    let scale = common::scale(hwnd);
                    let (x, y) = (point.x as f32 / scale, point.y as f32 / scale);
                    let caption = y < 12.0 || x < SIDEBAR && y < 100.0;
                    return Some(if caption { HTCAPTION } else { HTCLIENT } as isize);
                }
                _ => {}
            }
            let Some(state) = weak.upgrade() else {
                return Some(0);
            };
            let scale = common::scale(hwnd);
            let bounds = common::client(hwnd);
            let (w, h) = (bounds.right as f32 / scale, bounds.bottom as f32 / scale);
            match msg {
                WM_PAINT => {
                    let now = Instant::now();
                    let enabled = scrollbar::animations_enabled();
                    let value = scroll_motion.retarget_with_duration(
                        scroll_target, now, !cfg!(test) && enabled, SCROLL_DURATION,
                    );
                    let scroll_playing = (value - scroll_target).abs() > 0.01;
                    let visual = if scroll_playing { value } else { scroll_target };
                    if (visual - scroll).abs() > 0.001 {
                        scroll = visual;
                    }
                    let (scene, dark) = {
                        let app = state.borrow();
                        (
                            build_scene(&app, target, w, h, tab, &mut scroll),
                            scene_dark(&app, target),
                        )
                    };
                    if let Some(scene) = scene {
                        scroll_max = scene.scroll_max;
                        toggle_positions.clear();
                        let mut animating = scroll_playing && (scroll - scroll_target).abs() > 0.01;
                        for (i, control) in scene.controls.iter().enumerate().filter(|(_, c)| c.is_toggle()) {
                            let to = if control.selected { 1.0 } else { 0.0 };
                            let motion = toggle_motion.entry(i).or_insert_with(|| ToggleMotion::settled(to, now));
                            let value = motion.retarget(to, now, enabled);
                            animating |= (value - to).abs() > 0.0001;
                            toggle_positions.insert(i, value);
                        }
                        let (motion, playing) = interface_motion.frame(&scene, motions::MotionInput {
                            hover,
                            pressed,
                            scrollbar: scroll_drag.is_some().then_some(0).or(scroll_hover),
                            now,
                            enabled,
                        });
                        animating |= playing;
                        let should_tick = animating
                            && unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 };
                        unsafe {
                            if should_tick != motion_timer_running {
                                motion_timer_running = should_tick
                                    && SetTimer(hwnd, MOTION_TIMER, USER_TIMER_MINIMUM, None) != 0;
                                if !motion_timer_running { KillTimer(hwnd, MOTION_TIMER); }
                            }
                        }
                        unsafe {
                            let mut ps = windows_sys::Win32::Graphics::Gdi::PAINTSTRUCT::default();
                            windows_sys::Win32::Graphics::Gdi::BeginPaint(hwnd, &raw mut ps);
                            windows_sys::Win32::Graphics::Gdi::EndPaint(hwnd, &raw const ps);
                        }
                        if bounds.right > 0 && bounds.bottom > 0 {
                            let _ = recovery.paint(hwnd, &mut surface, "pane.panel-settings", |surface| -> windows::core::Result<bool> {
                                if surface.is_none() {
                                    *surface = Some(composition::Surface::new_settings(windows::Win32::Foundation::HWND(hwnd))?);
                                }
                                let surface = surface.as_mut().unwrap();
                                surface.theme(windows::Win32::Foundation::HWND(hwnd), dark);
                                surface.material(windows::Win32::Foundation::HWND(hwnd), scene.material)?;
                                let Some(target) = surface.try_begin_settings_frame(
                                    bounds.right as u32,
                                    bounds.bottom as u32,
                                    scene.window_border_radius,
                                    scale,
                                )? else { return Ok(false); };
                                painter.paint_animated(
                                    &target,
                                    &scene,
                                    w,
                                    h,
                                    scale,
                                    dark,
                                    surface.native,
                                    hover,
                                    None,
                                    &toggle_positions,
                                    &motion,
                                    surface.has_composition_clip(),
                                )?;
                                surface.end_frame()?;
                                Ok(true)
                            });
                        }
                    }
                }
                WM_MOUSEWHEEL => {
                    let delta = ((wp >> 16) as u16 as i16) as f32 / 120.0;
                    scroll_target = (scroll_target - delta * 64.0).clamp(0.0, scroll_max);
                    if !scrollbar::animations_enabled() {
                        scroll = scroll_target;
                        scroll_motion = ToggleMotion::settled(scroll_target, Instant::now());
                    }
                    hover = None;
                    pressed = None;
                    scroll_hover = None;
                    common::invalidate(hwnd);
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSELEAVE | WM_CAPTURECHANGED => {
                    if msg == WM_CAPTURECHANGED {
                        scroll_drag = None;
                        pressed = None;
                        return Some(0);
                    }
                    if msg == WM_MOUSELEAVE {
                        hover = None;
                        pressed = None;
                        scroll_hover = None;
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    let point = common::point(lp);
                    let x = point.x as f32 / scale;
                    let y = point.y as f32 / scale;
                    if msg == WM_MOUSEMOVE {
                        unsafe {
                            let mut tracking = windows_sys::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<windows_sys::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT>() as u32,
                                dwFlags: windows_sys::Win32::UI::Input::KeyboardAndMouse::TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            windows_sys::Win32::UI::Input::KeyboardAndMouse::TrackMouseEvent(&raw mut tracking);
                        }
                    }
                    let scene = {
                        let app = state.borrow();
                        build_scene(&app, target, w, h, tab, &mut scroll)
                    };
                    let Some(scene) = scene else { return Some(0); };
                    scroll_max = scene.scroll_max;
                    scroll_hover = motions::scrollbar_at(&scene, x, y);
                    if msg == WM_LBUTTONDOWN
                        && scroll_drag.is_none()
                        && let (Some(bar), Some(viewport)) = (scene.scrollbar(), scene.viewport)
                        && x >= viewport.right - luciddesk_window::controls::Scrollbar::GUTTER
                        && contains(&viewport, x, y)
                    {
                        scroll_drag = Some(bar.grab(y));
                        unsafe { SetCapture(hwnd) };
                        hover = None;
                        pressed = None;
                        return Some(0);
                    }
                    if let Some(grab) = scroll_drag {
                        if let Some(bar) = scene.scrollbar() {
                            scroll = bar.drag_to(y, grab);
                        }
                        scroll_target = scroll;
                        scroll_motion = ToggleMotion::settled(scroll, Instant::now());
                        if msg == WM_LBUTTONUP {
                            scroll_drag = None;
                            unsafe { ReleaseCapture() };
                        }
                        hover = None;
                        pressed = None;
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    let hit = scene.controls.iter().position(|c| c.enabled && scene.accepts_pointer(c, x, y));
                    if msg == WM_MOUSEMOVE {
                        if let Some(index) = pressed
                            && let Some(control) = scene.controls.get(index)
                            && is_slider(&control.action)
                        {
                            apply_slider(&state, target, &control.action, controls::slider_fraction(control.bounds, x));
                        }
                        if hit != hover || pressed.is_some() {
                            hover = hit;
                            common::invalidate(hwnd);
                        }
                    } else if msg == WM_LBUTTONDOWN {
                        hover = hit;
                        pressed = hit;
                        unsafe {
                            windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(hwnd);
                            if hit.is_some() { SetCapture(hwnd); }
                        }
                        if let Some(control) = hit.and_then(|index| scene.controls.get(index))
                            && is_slider(&control.action)
                        {
                            apply_slider(&state, target, &control.action, controls::slider_fraction(control.bounds, x));
                        }
                        common::invalidate(hwnd);
                    } else if msg == WM_LBUTTONUP {
                        let released = pressed.take();
                        unsafe { ReleaseCapture() };
                        if released == hit
                            && let Some(control) = hit.and_then(|index| scene.controls.get(index))
                        {
                            match control.action.clone() {
                                Action::Page(page) if page < TABS.len() => {
                                    tab = page;
                                    scroll = 0.0;
                                    scroll_target = 0.0;
                                    scroll_motion = ToggleMotion::settled(0.0, Instant::now());
                                    hover = None;
                                }
                                action if !is_slider(&action) => {
                                    if let Action::Change(event) = action {
                                        let _ = events::handle(&state, target, event);
                                    }
                                    hover = None;
                                }
                                _ => {}
                            }
                        }
                        common::invalidate(hwnd);
                    }
                }
                _ => {}
            }
            None
        },
    )
    .map_err(|e| e.to_string())?;
    let hwnd = window.hwnd();
    PANEL_WINDOW.with(|slot| *slot.borrow_mut() = Some(window));

    let scale = common::scale(hwnd);
    let (x, y) = placement(scale);
    unsafe {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            (WIDTH as f32 * scale).round() as i32,
            (HEIGHT as f32 * scale).round() as i32,
            SWP_SHOWWINDOW,
        );
        SetForegroundWindow(hwnd);
        windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(hwnd);
        common::invalidate(hwnd);
    }
    Ok(())
}

fn is_slider(action: &Action) -> bool {
    matches!(
        action,
        Action::Radius(_) | Action::GridSize(_) | Action::Strength(_) | Action::Opacity(_)
    )
}

fn apply_slider(state: &Rc<RefCell<PaneApp>>, target: PanelId, action: &Action, fraction: f32) {
    let event = {
        let app = state.borrow();
        let Some(panel) = app.workspace.panel(target) else {
            return;
        };
        let options = panel
            .pane_options()
            .unwrap_or_else(|| app.workspace.pane_options());
        match action {
            Action::Radius(_) => Some(Event::PanelOptions(
                target,
                PaneOptions {
                    corner_radius: (fraction * PaneOptions::MAX_CORNER_RADIUS).round(),
                    ..options
                },
            )),
            Action::GridSize(_) => Some(Event::PanelOptions(
                target,
                PaneOptions {
                    grid_scale: (PaneOptions::GRID_SCALE_RANGE.0
                        + fraction
                            * (PaneOptions::GRID_SCALE_RANGE.1 - PaneOptions::GRID_SCALE_RANGE.0))
                        .round(),
                    ..options
                },
            )),
            Action::Strength(_) => {
                let backdrop = panel.backdrop();
                backdrop.strength().map(|_| {
                    Event::PanelMaterial(
                        target,
                        backdrop.with_strength((fraction * 100.0).round() as u8),
                    )
                })
            }
            Action::Opacity(_) => match panel.backdrop() {
                Backdrop::Solid { color, .. } => Some(Event::PanelMaterial(
                    target,
                    Backdrop::Solid {
                        color,
                        opacity: (fraction * 100.0).round() / 100.0,
                    },
                )),
                _ => None,
            },
            _ => None,
        }
    };
    if let Some(event) = event {
        let _ = events::handle(state, target, event);
    }
}

fn scene_dark(app: &PaneApp, target: PanelId) -> bool {
    let panel = app.workspace.panel(target);
    let theme = panel
        .map(|p| p.theme())
        .filter(|theme| !matches!(theme, PanelTheme::System))
        .or_else(|| app.workspace.appearance().map(|a| a.0))
        .unwrap_or(PanelTheme::System);
    theme::is_dark(theme)
}

fn build_scene(
    app: &PaneApp,
    target: PanelId,
    width: f32,
    height: f32,
    tab: usize,
    scroll: &mut f32,
) -> Option<Scene> {
    let panel = app.workspace.panel(target)?;
    let dark = scene_dark(app, target);
    let material = app
        .workspace
        .appearance()
        .map(|a| appearance::settings_backdrop(a.1, dark))
        .unwrap_or(Backdrop::Mica);
    let mut s = Scene::empty(material, CONTENT_LEFT, 20.0);
    s.window_border_radius = Some(RADIUS);
    s.text(
        Rect::from_xywh(16.0, 18.0, SIDEBAR - 24.0, 32.0),
        crate::i18n::text("ui-panel-settings"),
        3,
    );
    s.text(
        Rect::from_xywh(16.0, 52.0, SIDEBAR - 24.0, 36.0),
        panel.title(),
        6,
    );
    let item_height = 36.0;
    let mut nav_y = 104.0;
    for (index, (label, icon)) in TABS.iter().enumerate() {
        s.control(
            ControlKind::Navigation(icon),
            Rect::from_xywh(8.0, nav_y, SIDEBAR, item_height),
            crate::i18n::text(label),
            Action::Page(index),
            index == tab,
        );
        nav_y += item_height + 4.0;
    }
    nav_y += 8.0;
    s.control(
        ControlKind::Navigation("\u{e777}"),
        Rect::from_xywh(8.0, nav_y, SIDEBAR, item_height),
        crate::i18n::text("ui-reset-panel-settings"),
        Action::Change(Event::PanelResetSettings(target)),
        false,
    );

    let mut form = SettingsForm::continuation_with_margin(&mut s, width, 22.0, Tokens::MARGIN);
    let options = panel
        .pane_options()
        .unwrap_or_else(|| app.workspace.pane_options());
    match tab {
        1 => view_tab(&mut form, app, panel, target),
        2 => appearance_tab(&mut form, panel, target, dark),
        _ => layout_tab(&mut form, panel, target, options),
    }
    s.navigation_viewport = Some(Rect::from_xywh(0.0, 104.0, SIDEBAR, (height - 104.0 - 12.0).max(0.0)));
    let mut navigation_offset = 0.0;
    s.scroll_navigation(&mut navigation_offset);
    let mut offset = *scroll;
    s.scroll_to(width, height, &mut offset);
    *scroll = offset;
    Some(s)
}

fn layout_tab(form: &mut SettingsForm<'_>, panel: &Panel, target: PanelId, options: PaneOptions) {
    form.section(crate::i18n::text("ui-panel-layout"));
    form.group(|form| {
        form.slider(
            crate::i18n::text("ui-corner-radius"),
            crate::i18n::text("ui-adjust-corner-rounding-for-panels-and-tabs"),
            Slider::linear(options.corner_radius, PaneOptions::MAX_CORNER_RADIUS),
            &format!("{:.1}", options.corner_radius),
            Action::Radius(options.corner_radius),
        );
        form.toggle(
            crate::i18n::text("ui-show-border"),
            crate::i18n::text("ui-separate-panels-from-the-desktop-with-a-thin-border"),
            options.border,
            Action::Change(Event::PanelOptions(
                target,
                PaneOptions {
                    border: !options.border,
                    ..options
                },
            )),
        );
        form.toggle(
            crate::i18n::text("ui-edge-snapping"),
            crate::i18n::text("ui-snap-to-nearby-panels-and-screen-edges-when-moving"),
            options.snap,
            Action::Change(Event::PanelOptions(
                target,
                PaneOptions {
                    snap: !options.snap,
                    ..options
                },
            )),
        );
    });
    form.section(crate::i18n::text("ui-folding"));
    form.group(|form| {
        let hover = interface_flags::panel_auto_hide_hover(panel.auto_hide_hover());
        form.toggle(
            crate::i18n::text("ui-hover-restore"),
            crate::i18n::text("ui-hover-restore-description"),
            hover,
            Action::Change(Event::PanelAutoHideHover(target, Some(!hover))),
        );
    });
    form.section(crate::i18n::text("ui-tabs"));
    form.group(|form| {
        let style = interface_flags::panel_tab_style(panel.tab_style());
        form.choices(
            crate::i18n::text("ui-tab-style"),
            crate::i18n::text("ui-tab-style-description"),
            vec![
                (
                    crate::i18n::text("ui-tab-style-tab"),
                    Action::Change(Event::PanelTabStyle(target, Some(PanelTabStyle::Tab))),
                    style == interface_flags::TabStyle::Tab,
                ),
                (
                    crate::i18n::text("ui-tab-style-button"),
                    Action::Change(Event::PanelTabStyle(target, Some(PanelTabStyle::Button))),
                    style == interface_flags::TabStyle::Button,
                ),
            ],
        );
        let left = panel
            .tab_left_aligned()
            .unwrap_or_else(|| interface_flags::TAB_LEFT_ALIGNED.get());
        form.choices(
            crate::i18n::text("ui-tab-alignment"),
            crate::i18n::text("ui-tab-alignment-description"),
            vec![
                (
                    crate::i18n::text("ui-tab-alignment-fill"),
                    Action::Change(Event::PanelTabLeftAligned(target, Some(false))),
                    !left,
                ),
                (
                    crate::i18n::text("ui-tab-alignment-left"),
                    Action::Change(Event::PanelTabLeftAligned(target, Some(true))),
                    left,
                ),
            ],
        );
        let divider = panel
            .header_divider()
            .unwrap_or_else(|| interface_flags::HEADER_DIVIDER.get());
        form.toggle(
            crate::i18n::text("ui-header-divider"),
            crate::i18n::text("ui-show-a-thin-line-between-the-header-and-content"),
            divider,
            Action::Change(Event::PanelHeaderDivider(target, Some(!divider))),
        );
    });
    form.section(crate::i18n::text("ui-text-icons"));
    form.group(|form| {
        form.choices(
            crate::i18n::text("ui-panel-text"),
            crate::i18n::text("ui-automatic-mode-selects-text-brightness-for-the-background"),
            [
                (crate::i18n::text("ui-automatic"), PanelText::Auto),
                (crate::i18n::text("ui-light-text"), PanelText::Light),
                (crate::i18n::text("ui-dark-text"), PanelText::Dark),
            ]
            .into_iter()
            .map(|(label, text)| {
                (
                    label,
                    Action::Change(Event::PanelOptions(target, PaneOptions { text, ..options })),
                    options.text == text,
                )
            })
            .collect(),
        );
        form.toggle(
            crate::i18n::text("ui-text-contrast-backing"),
            crate::i18n::text("ui-improve-text-readability-disable-to-preserve-full-transparency"),
            options.text_protection,
            Action::Change(Event::PanelOptions(
                target,
                PaneOptions {
                    text_protection: !options.text_protection,
                    ..options
                },
            )),
        );
        form.slider(
            crate::i18n::text("ui-icon-grid-scale"),
            crate::i18n::text("ui-adjust-icon-size-and-spacing-together"),
            Slider::linear(options.grid_scale, PaneOptions::GRID_SCALE_RANGE.1),
            &format!("{}%", options.grid_scale.round() as i32),
            Action::GridSize(options.grid_scale),
        );
    });
}

fn view_tab(form: &mut SettingsForm<'_>, app: &PaneApp, panel: &Panel, target: PanelId) {
    let display = panel.icon_display();
    form.section(crate::i18n::text("ui-view"));
    form.group(|form| {
        form.choices(
            crate::i18n::text("ui-view"),
            "",
            vec![
                (
                    crate::i18n::text("ui-icons"),
                    Action::Change(Event::SetViewMode(ViewMode::Icons {
                        icon_only: display.icon_only,
                    })),
                    !panel.list_view(),
                ),
                (
                    crate::i18n::text("ui-list"),
                    Action::Change(Event::SetViewMode(ViewMode::List)),
                    panel.list_view(),
                ),
            ],
        );
        form.toggle(
            crate::i18n::text("icon-only-title"),
            crate::i18n::text("icon-only-description"),
            display.icon_only,
            Action::Change(Event::SetPanelIconDisplay(
                target,
                IconDisplay {
                    icon_only: !display.icon_only,
                    size: display.size,
                },
            )),
        );
        form.choices(
            crate::i18n::text("icon-size-title"),
            crate::i18n::text("icon-size-description"),
            [
                (crate::i18n::text("icon-size-small"), IconSize::Small),
                (crate::i18n::text("icon-size-medium"), IconSize::Medium),
                (crate::i18n::text("icon-size-large"), IconSize::Large),
            ]
            .into_iter()
            .map(|(label, size)| {
                (
                    label,
                    Action::Change(Event::SetPanelIconDisplay(
                        target,
                        IconDisplay {
                            icon_only: display.icon_only,
                            size,
                        },
                    )),
                    display.size == size,
                )
            })
            .collect(),
        );
        if panel.supports_tabs() {
            form.toggle(
                crate::i18n::text("ui-fixed-grid"),
                crate::i18n::text("ui-fixed-grid-description"),
                panel.fixed_grid(),
                Action::Change(Event::ToggleFixedGrid),
            );
            form.toggle(
                crate::i18n::text("ui-free-layout"),
                crate::i18n::text("ui-free-layout-description"),
                panel.free_layout(),
                Action::Change(Event::ToggleGridAlignment),
            );
        }
    });
    form.section(crate::i18n::text("ui-sort-by"));
    form.group(|form| {
        let folder = panel.folder().is_some();
        let current = if folder {
            app.store
                .folder_preferences(target)
                .ok()
                .map(|p| p.sort_column)
        } else {
            None
        };
        let choices = crate::pane::columns::ORDER
            .into_iter()
            .map(|column| {
                let index = crate::pane::columns::index(column);
                let event = if folder {
                    Event::SortFolder(index)
                } else {
                    Event::SortPaneColumn(target, index)
                };
                (
                    crate::pane::columns::label(column),
                    Action::Change(event),
                    current == Some(index),
                )
            })
            .collect();
        form.choices(crate::i18n::text("ui-sort-by"), "", choices);
    });
}

fn appearance_tab(form: &mut SettingsForm<'_>, panel: &Panel, target: PanelId, dark: bool) {
    let backdrop = panel.backdrop();
    form.section(crate::i18n::text("ui-theme-materials"));
    form.group(|form| {
        form.choices(
            crate::i18n::text("ui-app-theme"),
            "",
            [
                (crate::i18n::text("ui-system-default"), PanelTheme::System),
                (crate::i18n::text("ui-light"), PanelTheme::Light),
                (crate::i18n::text("ui-dark"), PanelTheme::Dark),
            ]
            .into_iter()
            .map(|(label, theme)| {
                (
                    label,
                    Action::Change(Event::PanelTheme(target, theme)),
                    panel.theme() == theme,
                )
            })
            .collect(),
        );
        let base = backdrop.base();
        let solid = match backdrop {
            Backdrop::Solid { .. } => backdrop,
            _ => Backdrop::solid_default(dark),
        };
        form.choices(
            crate::i18n::text("ui-window-material"),
            "",
            vec![
                (
                    "Mica",
                    Action::Change(Event::PanelMaterial(target, Backdrop::Mica)),
                    base == Backdrop::Mica,
                ),
                (
                    "Mica Alt",
                    Action::Change(Event::PanelMaterial(target, Backdrop::MicaAlt)),
                    base == Backdrop::MicaAlt,
                ),
                (
                    crate::i18n::text("ui-acrylic"),
                    Action::Change(Event::PanelMaterial(target, Backdrop::Acrylic)),
                    base == Backdrop::Acrylic,
                ),
                (
                    crate::i18n::text("ui-solid-color"),
                    Action::Change(Event::PanelMaterial(target, solid)),
                    matches!(base, Backdrop::Solid { .. }),
                ),
            ],
        );
        if let Some(value) = backdrop.strength() {
            let label = if value == 50 {
                crate::i18n::text("ui-default").to_string()
            } else {
                format!("{:+}", i16::from(value) - 50)
            };
            form.slider(
                crate::i18n::text("ui-effect-strength"),
                crate::i18n::text("ui-from-transparent-to-dense-the-center-is-the-default"),
                Slider::centered(f32::from(value), 100.0),
                &label,
                Action::Strength(value),
            );
        }
        if let Backdrop::Solid { opacity, .. } = backdrop {
            let value = (opacity * 100.0).round() as u8;
            form.slider(
                crate::i18n::text("ui-panel-opacity"),
                crate::i18n::text("ui-lower-values-make-the-background-more-transparent"),
                Slider::linear(f32::from(value), 100.0),
                &format!("{value}%"),
                Action::Opacity(value),
            );
        }
        form.toggle(
            crate::i18n::text("ui-panel-background"),
            crate::i18n::text("ui-panel-background-description"),
            panel.show_background(),
            Action::Change(Event::PanelShowBackground(target, !panel.show_background())),
        );
    });
}

fn placement(scale: f32) -> (i32, i32) {
    let mut cursor = POINT::default();
    let mut work = windows_sys::Win32::Foundation::RECT::default();
    unsafe {
        GetCursorPos(&raw mut cursor);
        if SystemParametersInfoW(0x0030, 0, &raw mut work as *mut c_void, 0) == 0 {
            work = windows_sys::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: GetSystemMetrics(0),
                bottom: GetSystemMetrics(1),
            };
        }
    }
    let w = (WIDTH as f32 * scale).round() as i32;
    let h = (HEIGHT as f32 * scale).round() as i32;
    let mut x = cursor.x + 12;
    let mut y = cursor.y + 12;
    if x + w > work.right {
        x = cursor.x - w - 12;
    }
    if y + h > work.bottom {
        y = cursor.y - h - 12;
    }
    x = x.clamp(work.left, (work.right - w).max(work.left));
    y = y.clamp(work.top, (work.bottom - h).max(work.top));
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tab_builds_navigation_and_panel_controls() {
        let _apartment = crate::pane::test_support::apartment();
        let app = crate::pane::tests::test_state();
        let target = app.workspace.panels()[0].id();
        for tab in 0..TABS.len() {
            let mut scroll = 0.0;
            let scene = build_scene(&app, target, WIDTH as f32, HEIGHT as f32, tab, &mut scroll)
                .expect("panel settings scene");
            assert!(scene.viewport.is_some());
            assert!(scene.controls.iter().any(|c| matches!(c.action, Action::Page(i) if i == tab && c.selected)));
            assert!(scene.controls.iter().any(|c| !matches!(c.kind, ControlKind::Navigation(_))));
        }
    }
}
