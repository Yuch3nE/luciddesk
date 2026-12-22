//! Modeless per-panel settings using the main settings window frame and controls.
use super::*;
use crate::pane::window::common;
use luciddesk_core::{IconDisplay, IconSize, PaneOptions, PanelTabStyle, PanelText};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    UI::{
        Controls::WM_MOUSELEAVE,
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
    },
};
use std::time::{Duration, Instant};

const MOTION_TIMER: usize = 1;
const SCROLL_DURATION: Duration = Duration::from_millis(240);

const WIDTH: i32 = 900;
const HEIGHT: i32 = DEFAULT_HEIGHT;
const TABS: [(&str, &str); 3] = [
    ("ui-panel-layout", "\u{f0e2}"),
    ("ui-view", "\u{e8fd}"),
    ("ui-theme-materials", "\u{e790}"),
];

fn window_title(panel: &Panel) -> String {
    format!("{} - {}", crate::i18n::text("ui-panel-settings"), panel.title())
}

pub(in crate::pane) fn show(state: &Rc<RefCell<PaneApp>>, target: PanelId) -> Result<(), String> {
    let (existing, title) = {
        let app = state.borrow();
        let panel = app
            .workspace
            .panel(target)
            .ok_or_else(|| "panel not found".to_string())?;
        let existing = app.panel_settings.as_ref()
            .filter(|(id, _)| *id == target)
            .map(|(_, window)| window.hwnd());
        (existing, window_title(panel))
    };
    if let Some(hwnd) = existing {
        unsafe {
            if IsIconic(hwnd) != 0 { ShowWindow(hwnd, SW_RESTORE); }
            SetForegroundWindow(hwnd);
            common::invalidate(hwnd);
        }
        return Ok(());
    }
    let previous = state.borrow_mut().panel_settings.take();
    if let Some((_, window)) = previous {
        unsafe { SendMessageW(window.hwnd(), WM_CLOSE, 0, 0); }
    }

    let weak = Rc::downgrade(state);
    let painter = Painter::new().map_err(|e| e.to_string())?;
    let mut surface: Option<composition::Surface> = None;
    let mut recovery = composition::PaintRecovery::default();
    let mut hover: Option<usize> = None;
    let mut pressed: Option<usize> = None;
    let mut preview: Option<Event> = None;
    let reset_pending = Rc::new(std::cell::Cell::new(false));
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
    let mut native_title = title.clone();

    let window = crate::window_visibility::HiddenWindow::create(
        &title,
        (WIDTH, HEIGHT),
        WS_OVERLAPPEDWINDOW,
        WS_EX_APPWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE,
        std::ptr::null_mut(),
        move |hwnd, msg, wp, lp| {
            if msg == WM_NCCALCSIZE || msg == WM_NCPAINT {
                return Some(0);
            }
            if matches!(msg, WM_NCACTIVATE | WM_ERASEBKGND) {
                return Some(1);
            }
            if msg == WM_CLOSE || (msg == WM_KEYDOWN && wp == VK_ESCAPE as usize) {
                if let Some(state) = weak.upgrade() {
                    let Ok(mut app) = state.try_borrow_mut() else {
                        unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0); }
                        return Some(0);
                    };
                    if preview.take().is_some() { show_preview(&app, target, None); }
                    if app.panel_settings.as_ref().is_some_and(|(_, win)| win.hwnd() == hwnd) {
                        let window = app.panel_settings.take();
                        drop(app);
                        drop(window);
                    }
                }
                return Some(0);
            }
            match msg {
                WM_ACTIVATE | WM_SIZE => {
                    hover = None;
                    scroll_hover = None;
                    if msg == WM_ACTIVATE && wp & 0xffff == WA_INACTIVE as usize {
                        pressed = None;
                        scroll_drag = None;
                        if preview.take().is_some() && let Some(state) = weak.upgrade() {
                            show_preview(&state.borrow(), target, None);
                        }
                    }
                    common::invalidate(hwnd);
                    return Some(0);
                }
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
                _ => {}
            }
            let state = weak.upgrade()?;
            let scale = common::scale(hwnd);
            let bounds = common::client(hwnd);
            let (w, h) = (bounds.right as f32 / scale, bounds.bottom as f32 / scale);
            let maximized = unsafe { IsZoomed(hwnd) } != 0;
            match msg {
                WM_PAINT => {
                    if bounds.right <= 0 || bounds.bottom <= 0 { return None; }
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
                        let app = state.try_borrow().ok()?;
                        (
                            build_scene(&app, target, (w, h), maximized, tab, &mut scroll, preview.as_ref()),
                            scene_dark(&app, target),
                        )
                    };
                    if let Some(scene) = scene {
                        // Renames and language changes also affect the taskbar and Alt+Tab.
                        if let Some((_, title, _)) = scene.text.iter().find(|(_, _, style)| *style == Tokens::CAPTION_TEXT)
                            && title != &native_title
                        {
                            native_title.clone_from(title);
                            let text: Vec<u16> = title.encode_utf16().chain([0]).collect();
                            unsafe { SetWindowTextW(hwnd, text.as_ptr()); }
                        }
                        scroll_max = scene.scroll_max;
                        if scroll_target > scroll_max {
                            scroll_target = scroll_max;
                            scroll_motion = ToggleMotion::settled(scroll, now);
                        }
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
                    } else {
                        unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0); }
                    }
                    return Some(0);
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
                        if preview.take().is_some() {
                            show_preview(&state.borrow(), target, None);
                            common::invalidate(hwnd);
                        }
                        return Some(0);
                    }
                    if msg == WM_MOUSELEAVE {
                        hover = None;
                        if preview.is_none() { pressed = None; }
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
                        build_scene(&app, target, (w, h), maximized, tab, &mut scroll, preview.as_ref())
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
                            preview = preview_slider(&state.borrow(), target, &control.action, controls::slider_fraction(control.bounds, x));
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
                            preview = preview_slider(&state.borrow(), target, &control.action, controls::slider_fraction(control.bounds, x));
                        }
                        common::invalidate(hwnd);
                    } else if msg == WM_LBUTTONUP {
                        let released = pressed.take();
                        let pending = preview.take();
                        unsafe { ReleaseCapture() };
                        if let Some(event) = pending {
                            dispatch(&state, target, event);
                            show_preview(&state.borrow(), target, None);
                        } else if released == hit
                            && let Some(control) = hit.and_then(|index| scene.controls.get(index))
                        {
                            match control.action.clone() {
                                Action::Window(command) => window_command(hwnd, command),
                                Action::Page(page) if page < TABS.len() => {
                                    tab = page;
                                    scroll = 0.0;
                                    scroll_target = 0.0;
                                    scroll_motion = ToggleMotion::settled(0.0, Instant::now());
                                    hover = None;
                                }
                                Action::Change(Event::PanelResetSettings(id)) => {
                                    hover = None;
                                    if !reset_pending.get() {
                                        let pending = Rc::clone(&reset_pending);
                                        let owner = Rc::downgrade(&state);
                                        // Run the modal message loop after releasing the window handler.
                                        reset_pending.set(window::defer_action(move || {
                                            if let Some(state) = owner.upgrade() {
                                                confirm_reset(&state, hwnd, id);
                                            }
                                            pending.set(false);
                                        }));
                                    }
                                }
                                Action::Change(event) => {
                                    dispatch(&state, target, event);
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
    install_settings_frame(hwnd)?;
    state.borrow_mut().panel_settings = Some((target, window));

    let bounds = placement(common::scale(hwnd));
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            bounds.left,
            bounds.top,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        ShowWindow(hwnd, SW_SHOW);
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

fn confirm_reset(state: &Rc<RefCell<PaneApp>>, hwnd: HWND, target: PanelId) {
    let current = |app: &PaneApp| {
        app.panel_settings.as_ref().is_some_and(|(id, window)| *id == target && window.hwnd() == hwnd)
            && app.workspace.panel(target).is_some()
    };
    let body = {
        let app = state.borrow();
        if !current(&app) { return; }
        let panel = app.workspace.panel(target).unwrap();
        theme::set_message_appearance(panel.theme(), panel.backdrop());
        crate::i18n::format("ui-reset-panel-confirm", &[("panel", panel.title().to_owned())])
    };
    if crate::error_report::confirm_action(
        hwnd as isize,
        crate::i18n::text("ui-reset-panel-settings"),
        &body,
        crate::i18n::text("ui-reset"),
    ) && current(&state.borrow()) {
        dispatch(state, target, Event::PanelResetSettings(target));
        common::invalidate(hwnd);
    }
}

fn dispatch(state: &Rc<RefCell<PaneApp>>, target: PanelId, event: Event) {
    if let Err(error) = events::handle(state, target, event) {
        window::defer_error(0, "pane.panel-settings", error);
    }
}

// Only the live view previews a drag. An unrelated save must not persist it.
fn show_preview(app: &PaneApp, target: PanelId, event: Option<&Event>) {
    for view in &app.views {
        let mut model = view.model.borrow_mut();
        if model.active_tab != target { continue; }
        match event {
            Some(Event::PanelOptions(_, options)) => {
                let old = model.options;
                model.apply_options(*options, old, model::GridScroll::PreserveHorizontal);
            }
            Some(Event::PanelMaterial(_, backdrop)) => {
                model.backdrop = *backdrop;
                model.material_preview = Some(*backdrop);
            }
            _ => tabs::sync_panel(&app.workspace, target, &mut model),
        }
        drop(model);
        common::invalidate(view.window.hwnd().cast());
    }
}

fn preview_slider(app: &PaneApp, target: PanelId, action: &Action, fraction: f32) -> Option<Event> {
    let panel = app.workspace.panel(target)?;
    let options = app.workspace.panel_options(target);
    let event = match action {
        Action::Radius(_) => Event::PanelOptions(target, PaneOptions {
            corner_radius: (fraction * PaneOptions::MAX_CORNER_RADIUS).round(),
            ..options
        }),
        Action::GridSize(_) => Event::PanelOptions(target, PaneOptions {
            grid_scale: grid_slider_value(fraction),
            ..options
        }),
        Action::Strength(_) => {
            let backdrop = panel.backdrop();
            backdrop.strength()?;
            Event::PanelMaterial(target, backdrop.with_strength((fraction * 100.0).round() as u8))
        }
        Action::Opacity(_) => {
            let Backdrop::Solid { color, .. } = panel.backdrop() else { return None; };
            Event::PanelMaterial(target, Backdrop::Solid {
                color,
                opacity: (fraction * 100.0).round() / 100.0,
            })
        }
        _ => return None,
    };
    show_preview(app, target, Some(&event));
    Some(event)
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
    (width, height): (f32, f32),
    maximized: bool,
    tab: usize,
    scroll: &mut f32,
    preview: Option<&Event>,
) -> Option<Scene> {
    let panel = app.workspace.panel(target)?;
    let dark = scene_dark(app, target);
    let material = app
        .workspace
        .appearance()
        .map(|a| appearance::settings_backdrop(a.1, dark))
        .unwrap_or(Backdrop::Mica);
    let pages = TABS.map(|(key, icon)| (crate::i18n::text(key), icon));
    let reset = crate::i18n::text("ui-reset-panel-settings");
    let content_x = Tokens::navigation_width(
        pages.iter().map(|&(label, _)| (label, None)).chain(std::iter::once((reset, None))),
    );
    let mut s = Scene::empty(material, content_x, TITLE_HEIGHT);
    let nav_width = content_x - Tokens::NAV_RIGHT_GAP - Tokens::NAV_LEFT;
    let nav_top = Tokens::GAP;
    let mut nav_y = nav_top;
    for (index, &(label, icon)) in pages.iter().enumerate() {
        s.control(
            ControlKind::Navigation(icon),
            Rect::from_xywh(Tokens::NAV_LEFT, nav_y, nav_width, NavigationItem::HEIGHT),
            label,
            Action::Page(index),
            index == tab,
        );
        nav_y += NavigationItem::HEIGHT + 2.0;
    }
    // Reserve the last row of the sidebar independently of the page's scroll offset.
    let reset_y = (height - TITLE_HEIGHT - NavigationItem::HEIGHT - 2.0 * Tokens::GAP)
        .max(nav_y + 2.0 * Tokens::GAP);
    s.navigation_divider = Some(Rect::from_xywh(
        Tokens::NAV_LEFT + Tokens::GAP, reset_y - Tokens::GAP,
        nav_width - 2.0 * Tokens::GAP, 1.0,
    ));
    s.control(
        ControlKind::Navigation("\u{e777}"),
        Rect::from_xywh(Tokens::NAV_LEFT, reset_y, nav_width, NavigationItem::HEIGHT),
        reset,
        Action::Change(Event::PanelResetSettings(target)),
        false,
    );
    s.navigation_viewport = Some(Rect::from_xywh(
        Tokens::NAV_LEFT, nav_top, content_x - Tokens::MARGIN - Tokens::NAV_LEFT,
        (height - TITLE_HEIGHT - nav_top - Tokens::GAP).max(0.0),
    ));
    s.page_title(width, pages[tab].0);
    let mut form = SettingsForm::new(&mut s, width, "");
    let options = match preview {
        Some(Event::PanelOptions(_, options)) => *options,
        _ => app.workspace.panel_options(target),
    };
    let backdrop = match preview {
        Some(Event::PanelMaterial(_, backdrop)) => *backdrop,
        _ => panel.backdrop(),
    };
    match tab {
        1 => view_tab(&mut form, app, panel, target),
        2 => appearance_tab(&mut form, panel, target, dark, backdrop),
        _ => layout_tab(&mut form, panel, target, options),
    }
    let mut s = with_named_titlebar(s, width, maximized, &window_title(panel), Tokens::NAV_LEADING);
    s.scroll_to(width, height, scroll);
    let mut navigation_offset = 0.0;
    s.scroll_navigation(&mut navigation_offset);
    Some(s)
}

fn layout_tab(form: &mut SettingsForm<'_>, panel: &Panel, target: PanelId, options: PaneOptions) {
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
            Slider::centered(grid_slider_position(options.grid_scale), 1.0),
            &format!("{}%", options.grid_scale.round() as i32),
            Action::GridSize(options.grid_scale),
        );
    });
}

fn view_tab(form: &mut SettingsForm<'_>, app: &PaneApp, panel: &Panel, target: PanelId) {
    let display = panel.icon_display();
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

fn appearance_tab(form: &mut SettingsForm<'_>, panel: &Panel, target: PanelId, dark: bool, backdrop: Backdrop) {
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

fn placement(fallback_scale: f32) -> RECT {
    let mut cursor = POINT::default();
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        GetCursorPos(&raw mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(monitor, &raw mut info) == 0 {
            info.rcWork = RECT {
                left: 0, top: 0, right: GetSystemMetrics(0), bottom: GetSystemMetrics(1),
            };
        }
        let (mut dx, mut dy) = (0, 0);
        let scale = if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut dx, &raw mut dy) >= 0 && dx > 0 {
            dx as f32 / 96.0
        } else {
            fallback_scale
        };
        fit_to_monitor(cursor, info.rcWork, scale)
    }
}

fn fit_to_monitor(cursor: POINT, work: RECT, scale: f32) -> RECT {
    let w = ((WIDTH as f32 * scale).round() as i32).min(work.right - work.left);
    let h = ((HEIGHT as f32 * scale).round() as i32).min(work.bottom - work.top);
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
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_fit_scaled_work_areas_on_either_side_of_primary() {
        let left = RECT { left: -1280, top: -100, right: 0, bottom: 580 };
        let r = fit_to_monitor(POINT { x: -10, y: 540 }, left, 1.25);
        assert!(r.left >= left.left && r.right <= left.right);
        assert_eq!((r.right - r.left, r.top, r.bottom), (1125, -100, 580));
        let right = RECT { left: 1920, top: 0, right: 4480, bottom: 1400 };
        let r = fit_to_monitor(POINT { x: 2000, y: 200 }, right, 1.5);
        assert_eq!((r.left, r.top, r.right - r.left, r.bottom - r.top), (2012, 212, 1350, 900));
    }

    #[test]
    fn grid_thumb_round_trips_and_does_not_create_an_override_on_click() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        for value in [50.0, 75.0, 100.0, 125.0, 200.0] {
            state.borrow_mut().workspace.set_pane_options(PaneOptions {
                grid_scale: value, ..PaneOptions::DEFAULT
            });
            let scene = build_scene(&state.borrow(), id, (800.0, 560.0), false, 0, &mut 0.0, None).unwrap();
            let control = scene.controls.iter().find(|c| matches!(c.action, Action::GridSize(_))).unwrap();
            let ControlKind::Slider(slider) = control.kind else { panic!() };
            let b = control.bounds;
            let inset = controls::Style::SLIDER_INSET;
            let x = b.left + inset + (b.right - b.left - 2.0 * inset) * slider.value / slider.max;
            let event = preview_slider(&state.borrow(), id, &control.action, controls::slider_fraction(b, x)).unwrap();
            events::handle(&state, id, event).unwrap();
            assert_eq!(state.borrow().workspace.panel(id).unwrap().pane_options(), None);
        }
    }

    #[test]
    fn slider_changes_only_the_view_until_release_and_can_be_cancelled() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        create_view(&state, id).unwrap();
        save(&mut state.borrow_mut()).unwrap();
        let action = Action::GridSize(100.0);
        {
            let s = state.borrow();
            let before = s.workspace.clone();
            for position in [0.25, 0.5, 0.75, 1.0] {
                preview_slider(&s, id, &action, position).unwrap();
                assert_eq!(s.views[0].model.borrow().options.grid_scale, grid_slider_value(position));
            }
            assert_eq!(s.workspace, before);
            assert_eq!(s.store.load_workspace().unwrap().panel(id).unwrap().pane_options(), None);
            show_preview(&s, id, None);
            assert_eq!(s.views[0].model.borrow().options, before.panel_options(id));
        }
        let event = preview_slider(&state.borrow(), id, &action, 1.0).unwrap();
        events::handle(&state, id, event).unwrap();
        let loaded = state.borrow().store.load_workspace().unwrap();
        assert_eq!(loaded.panel_options(id).grid_scale, 200.0);
    }

    #[test]
    fn caption_and_page_titles_stay_separate_at_all_scroll_positions() {
        let _sta = crate::pane::test_support::apartment();
        let app = crate::pane::tests::test_state();
        let panel = &app.workspace.panels()[0];
        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                for (tab, (key, _)) in TABS.iter().enumerate() {
                    for maximized in [false, true] {
                        for mut scroll in [0.0, f32::MAX] {
                            let scene = build_scene(&app, panel.id(), (800.0, 560.0), maximized, tab, &mut scroll, None).unwrap();
                            assert_eq!(scene.window_border_radius, frame_radius(maximized));
                            assert_eq!(scene.viewport.unwrap().top, TITLE_HEIGHT);
                            assert!(scene.caption_icon.is_some());
                            let (_, title, _) = scene.text.iter().find(|(_, _, style)| *style == Tokens::CAPTION_TEXT).unwrap();
                            assert_eq!(title, &window_title(panel));
                            assert!(scene.text.iter().any(|(_, text, style)| *style == 3 && text == crate::i18n::text(key)));
                            let commands = scene.controls.iter().filter_map(|c| {
                                let Action::Window(command) = c.action else { return None; };
                                let x = (c.bounds.left + c.bounds.right) * 0.5;
                                let y = TITLE_HEIGHT * 0.5;
                                assert_eq!(c.bounds.top, 0.0);
                                assert_eq!(frame_hit(x, y, 800.0, 560.0, maximized), HTCLIENT);
                                let hit = scene.controls.iter().find(|item| scene.accepts_pointer(item, x, y)).unwrap();
                                assert!(std::ptr::eq(c, hit));
                                Some(command)
                            }).collect::<Vec<_>>();
                            assert_eq!(commands, [SC_MINIMIZE, if maximized { SC_RESTORE } else { SC_MAXIMIZE }, SC_CLOSE]);
                        }
                    }
                }
            });
        }
    }

    #[test]
    fn reset_is_pinned_below_the_navigation_in_every_tab() {
        let _sta = crate::pane::test_support::apartment();
        let app = crate::pane::tests::test_state();
        let target = PanelId::new(1);
        for (width, height, maximized) in [(800.0, 560.0, false), (1440.0, 900.0, true)] {
            for tab in 0..TABS.len() {
                for mut offset in [0.0, f32::MAX] {
                    let scene = build_scene(&app, target, (width, height), maximized, tab, &mut offset, None).unwrap();
                    let divider = scene.navigation_divider.unwrap();
                    let button = scene.controls.iter().find(|c| {
                        matches!(c.action, Action::Change(Event::PanelResetSettings(id)) if id == target)
                    }).unwrap();
                    assert!(matches!(button.kind, ControlKind::Navigation("\u{e777}")));
                    assert_eq!(height - button.bounds.bottom, 2.0 * Tokens::GAP);
                    assert_eq!(button.bounds.left, Tokens::NAV_LEFT);
                    assert_eq!(button.bounds.top - divider.top, Tokens::GAP);
                    assert!(scene.controls.iter().filter(|c| matches!(c.action, Action::Page(_)))
                        .all(|c| c.bounds.bottom < divider.top));
                    assert!(scene.accepts_pointer(button, button.bounds.left + 5.0, button.bounds.bottom - 5.0));
                    assert_eq!(scene.navigation_max, 0.0);
                }
            }
        }
    }

    #[test]
    fn reset_click_requires_confirmation_and_only_changes_the_target_panel() {
        use std::cell::Cell;
        use std::ptr::null_mut;
        thread_local! {
            static ANSWER: Cell<(HWND, i32)> = const { Cell::new((null_mut(), 0)) };
        }
        unsafe extern "system" fn answer(_: HWND, _: u32, timer: usize, _: u32) {
            let (owner, choice) = ANSWER.get();
            unsafe {
                let dialog = GetLastActivePopup(owner);
                if dialog != owner && !GetDlgItem(dialog, choice).is_null() {
                    KillTimer(null_mut(), timer);
                    PostMessageW(dialog, WM_COMMAND, choice as usize, 0);
                    ANSWER.set((owner, 0));
                }
            }
        }

        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        let other = PanelId::new(2);
        let custom = PaneOptions { grid_scale: 175.0, ..PaneOptions::DEFAULT };
        for target in [id, other] {
            app.workspace.panel_mut(target).unwrap().set_pane_options(Some(custom));
        }
        save(&mut app).unwrap();
        let state = Rc::new(RefCell::new(app));
        show(&state, id).unwrap();
        let hwnd = state.borrow().panel_settings.as_ref().unwrap().1.hwnd();
        let scale = common::scale(hwnd);
        let bounds = common::client(hwnd);
        let x = (60.0 * scale).round() as isize;
        let y = bounds.bottom as isize - ((2.0 * Tokens::GAP + NavigationItem::HEIGHT / 2.0) * scale).round() as isize;
        for choice in [IDCANCEL, IDOK] {
            unsafe {
                SendMessageW(hwnd, WM_LBUTTONDOWN, 1, (y << 16) | x);
                SendMessageW(hwnd, WM_LBUTTONUP, 0, (y << 16) | x);
            }
            assert_eq!(state.borrow().workspace.panel(id).unwrap().pane_options(), Some(custom));
            ANSWER.set((hwnd, choice));
            let timer = unsafe { SetTimer(null_mut(), 0, 20, Some(answer)) };
            assert_ne!(timer, 0);
            let deadline = Instant::now() + Duration::from_secs(3);
            while ANSWER.get().1 != 0 && Instant::now() < deadline {
                let mut message = MSG::default();
                if unsafe { PeekMessageW(&raw mut message, null_mut(), 0, 0, PM_REMOVE) } != 0 {
                    unsafe { DispatchMessageW(&raw const message); }
                } else {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            unsafe { KillTimer(null_mut(), timer); }
            assert_eq!(ANSWER.get().1, 0, "expected a confirmation dialog");
            let loaded = state.borrow().store.load_workspace().unwrap();
            assert_eq!(loaded.panel(id).unwrap().pane_options(), (choice == IDCANCEL).then_some(custom));
            assert_eq!(loaded.panel(other).unwrap().pane_options(), Some(custom));
        }
        unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
    }

    #[test]
    fn native_caption_buttons_restore_reuse_and_close_the_panel_settings_window() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let target = PanelId::new(1);
        show(&state, target).unwrap();
        let window = || state.borrow().panel_settings.as_ref().unwrap().1.hwnd();
        let hwnd = window();
        let click = |command| unsafe {
            let scale = common::scale(hwnd);
            let bounds = common::client(hwnd);
            let size = (bounds.right as f32 / scale, bounds.bottom as f32 / scale);
            let scene = build_scene(&state.borrow(), target, size, IsZoomed(hwnd) != 0, 0, &mut 0.0, None).unwrap();
            let c = scene.controls.iter().find(|c| matches!(c.action, Action::Window(cmd) if cmd == command)).unwrap();
            let x = (scale * (c.bounds.left + c.bounds.right) * 0.5) as isize;
            let y = (scale * TITLE_HEIGHT * 0.5) as isize;
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, (y << 16) | x);
            SendMessageW(hwnd, WM_LBUTTONUP, 0, (y << 16) | x);
            let mut message = MSG::default();
            assert_ne!(PeekMessageW(&raw mut message, hwnd, WM_SYSCOMMAND, WM_SYSCOMMAND, PM_REMOVE), 0);
            assert_eq!(message.wParam, command as usize);
            DispatchMessageW(&raw const message);
        };
        unsafe {
            SendMessageW(hwnd, WM_ACTIVATE, WA_INACTIVE as usize, 0);
            assert_ne!(IsWindow(hwnd), 0);
            state.borrow_mut().workspace.panel_mut(target).unwrap().set_title("Inbox");
            SendMessageW(hwnd, WM_PAINT, 0, 0);
            let mut title = [0; 128];
            let len = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
            assert!(String::from_utf16_lossy(&title[..len as usize]).ends_with("Inbox"));
            click(SC_MAXIMIZE);
            assert_ne!(IsZoomed(hwnd), 0);
            click(SC_RESTORE);
            assert_eq!(IsZoomed(hwnd), 0);
            click(SC_MINIMIZE);
            assert_ne!(IsIconic(hwnd), 0);
            show(&state, target).unwrap();
            assert_eq!(window(), hwnd);
            assert_eq!(IsIconic(hwnd), 0);
            click(SC_CLOSE);
            assert_eq!(IsWindow(hwnd), 0);
            assert!(state.borrow().panel_settings.is_none());
        }
    }

    #[test]
    fn panel_settings_renders_each_page_with_the_settings_frame() {
        let _sta = crate::pane::test_support::apartment();
        let app = crate::pane::tests::test_state();
        let painter = Painter::new().unwrap();
        let device = windows_canvas::GpuDevice::new_warp().unwrap();
        crate::i18n::with_locale(0, || {
            for tab in 0..TABS.len() {
                let scene = build_scene(&app, PanelId::new(1), (900.0, 600.0), false, tab, &mut 0.0, None).unwrap();
                let bitmap = crate::pane::canvas::Offscreen::new(&device, 900, 600).unwrap();
                painter.paint(&bitmap.target, &scene, 900.0, 600.0, 1.0, tab == 2, false, None, None, &Default::default()).unwrap();
                let pixels = bitmap.pixels().unwrap();
                assert!(pixels.chunks_exact(4).all(|p| p[3] == 255));
                if let Some(dir) = std::env::var_os("LUCIDDESK_PANEL_SNAPSHOT_DIR") {
                    std::fs::write(std::path::PathBuf::from(dir).join(format!("panel-settings-{tab}.bgra")), pixels).unwrap();
                }
            }
        });
    }

    #[test]
    fn each_tab_builds_navigation_and_panel_controls() {
        let _apartment = crate::pane::test_support::apartment();
        let app = crate::pane::tests::test_state();
        let target = app.workspace.panels()[0].id();
        for tab in 0..TABS.len() {
            let mut scroll = 0.0;
            let scene = build_scene(&app, target, (WIDTH as f32, HEIGHT as f32), false, tab, &mut scroll, None)
                .expect("panel settings scene");
            assert!(scene.viewport.is_some());
            assert!(scene.controls.iter().any(|c| matches!(c.action, Action::Page(i) if i == tab && c.selected)));
            assert!(scene.controls.iter().any(|c| !matches!(c.kind, ControlKind::Navigation(_))));
        }
    }
}
