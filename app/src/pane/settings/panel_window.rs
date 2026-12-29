//! Modeless per-panel settings using the main settings window frame and controls.
use super::*;
use crate::pane::window::common;
use luciddesk_core::{IconSize, PaneOptions, PanelTabStyle};
use std::time::Instant;
#[cfg(test)]
use std::time::Duration;
use windows_sys::Win32::{Foundation::HWND, UI::Controls::WM_MOUSELEAVE};

const LAYOUT_TAB: usize = 1;
const VIEW_TAB: usize = 2;
const THEME_TAB: usize = 3;
const TABS: [(&str, &str); 4] = [
    ("panel-general", "\u{e713}"),
    ("ui-panel-layout", "\u{f0e2}"),
    ("ui-view", "\u{e8fd}"),
    ("ui-theme-materials", "\u{e790}"),
];
const FOLDER_TAB: usize = TABS.len();
const COLORS: usize = FOLDER_TAB + 1;
pub(super) const TEXT_ADVANCED: usize = COLORS + 1;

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
        activate_existing(hwnd);
        common::invalidate(hwnd);
        return Ok(());
    }
    let screen = opening_screen(panel_hwnd(&state.borrow(), target));
    let previous = state.borrow_mut().panel_settings.take();
    if let Some((_, window)) = previous {
        unsafe { SendMessageW(window.hwnd(), WM_CLOSE, 0, 0); }
    }

    let weak = Rc::downgrade(state);
    let mut host = WindowHost::new("pane.panel-settings")?;
    let prepared = Rc::clone(&host.prepared);
    let mut hover: Option<usize> = None;
    let mut hover_tip = interaction::HoverTip::default();
    let mut focus: Option<usize> = None;
    let mut keyboard_focus = false;
    let mut press: Option<PanelPress> = None;
    let reset_pending = Rc::new(std::cell::Cell::new(false));
    let mut tab = 0usize;
    let mut style_input: Option<(bool, String)> = None;
    let mut scroll = ScrollState::default();
    let mut scroll_max = 0.0f32;
    let mut scroll_drag = ScrollDrag::default();
    let mut scroll_hover: Option<usize> = None;
    let mut toggle_motion = motions::ToggleMotions::default();
    let mut interface_motion = motions::InterfaceMotion::default();
    let mut reveal_motions = motions::RevealMotions::default();
    let mut timer = motions::FrameTimer::default();
    let mut glass_warmup = None;
    let mut native_title = title.clone();
    let (action_sender, action_receiver) = std::sync::mpsc::channel();

    let window = crate::window_visibility::HiddenWindow::create(
        &title,
        (DEFAULT_WIDTH, DEFAULT_HEIGHT),
        WS_OVERLAPPEDWINDOW,
        WS_EX_APPWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE,
        std::ptr::null_mut(),
        move |hwnd, msg, wp, lp| {
            let (msg, retry_setting) = controls::dropdown_owner_message(hwnd, msg, wp);
            hover_tip.on_message(msg);
            let interrupted = GestureEnd::from_message(msg, wp) == Some(GestureEnd::Interrupted)
                || (msg == WM_KEYDOWN && wp == VK_ESCAPE as usize && matches!(tab, COLORS | TEXT_ADVANCED))
                || matches!(msg, WM_SIZE | WM_DPICHANGED | crate::i18n::CHANGED);
            if interrupted && msg != WM_CLOSE {
                scroll_drag.cancel(hwnd);
                if let Some(held) = press.take() {
                    interaction::release_capture(hwnd);
                    if held.preview.is_some() && let Some(state) = weak.upgrade() {
                        restore_preview(&state, target);
                    }
                    common::invalidate(hwnd);
                }
            }
            if host.reveal_message(hwnd, msg, wp) {
                return Some(0);
            }
            if let Some(result) = theme::handle_system_message(hwnd, msg, host.surface.as_ref(), || {}) {
                return Some(result);
            }
            if msg == crate::i18n::CHANGED {
                common::invalidate(hwnd);
                return Some(0);
            }
            if let Some(result) = host.frame_message(hwnd, msg, lp) {
                return Some(result);
            }
            if let Some((percentage, text)) = &mut style_input {
                match msg {
                    WM_CHAR => {
                        edit_style_char(text, wp);
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    WM_KEYDOWN => {
                        match wp as u16 {
                            VK_ESCAPE => style_input = None,
                            VK_RETURN => {
                                let state = weak.upgrade()?;
                                let material = state.borrow().workspace.panel(target)?.backdrop();
                                if let Some(value) = edited_solid(material, *percentage, text) {
                                    dispatch(&state, target, Event::PanelMaterial(target, value));
                                    style_input = None;
                                } else {
                                    window::defer_error(0, "pane.panel-settings",
                                        crate::i18n::text("ui-enter-a-six-digit-hex-color-or-a-percentage-from-0-to-100").into());
                                }
                            }
                            _ => return Some(0),
                        }
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    WM_LBUTTONDOWN => style_input = None,
                    _ => {}
                }
            }
            if msg == WM_KEYDOWN && wp == VK_ESCAPE as usize && matches!(tab, COLORS | TEXT_ADVANCED) {
                tab = THEME_TAB;
                scroll.jump(0.0);
                hover = None;
                focus = None;
                common::invalidate(hwnd);
                return Some(0);
            }
            if msg == WM_CLOSE || (msg == WM_KEYDOWN && wp == VK_ESCAPE as usize) {
                if let Some(state) = weak.upgrade() {
                    let Ok(mut app) = state.try_borrow_mut() else {
                        unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0); }
                        return Some(0);
                    };
                    if press.take().is_some_and(|held| held.preview.is_some()) {
                        show_preview(&app, target, None);
                    }
                    if app.panel_settings.as_ref().is_some_and(|(_, win)| win.hwnd() == hwnd) {
                        let window = app.panel_settings.take();
                        drop(app);
                        glass_warmup = None;
                        reveal_motions.clear();
                        timer.sync(hwnd, false);
                        lifecycle::stop_window(hwnd);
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
                        keyboard_focus = false;
                    }
                    common::invalidate(hwnd);
                    return Some(0);
                }
                WM_TIMER if wp == CONTROL_MOTION_TIMER => {
                    if timer.tick(hwnd) {
                        common::invalidate(hwnd);
                    }
                    return Some(0);
                }
                _ => {}
            }
            let state = weak.upgrade()?;
            let scale = common::scale(hwnd);
            if tab == COLORS && matches!(msg, WM_PAINT | WM_KEYDOWN | WM_LBUTTONDOWN)
                && !state.try_borrow().ok()?.workspace.panel(target)
                .is_some_and(|panel| matches!(panel.backdrop(), Backdrop::Solid { .. }))
            {
                tab = THEME_TAB;
                style_input = None;
                scroll.jump(0.0);
                hover = None;
                focus = None;
            }
            let bounds = common::client(hwnd);
            let (w, h) = (bounds.right as f32 / scale, bounds.bottom as f32 / scale);
            let maximized = unsafe { IsZoomed(hwnd) } != 0;
            let mut activate = None;
            let mut anchor = None;
            match msg {
                SELECT_SETTING => {
                    activate = controls::receive_setting_action(
                        hwnd, &action_receiver, state.try_borrow_mut().is_ok(), retry_setting,
                    );
                    if activate.is_none() || !is_current(&state.borrow(), hwnd, target) {
                        return Some(0);
                    }
                }
                WM_PAINT => {
                    if tab == THEME_TAB {
                        glass_warmup.get_or_insert_with(super::acrylic::refraction::warm_for_theme_page);
                    } else {
                        glass_warmup = None;
                    }
                    WindowHost::acknowledge_paint(hwnd);
                    if bounds.right <= 0 || bounds.bottom <= 0 { return Some(0); }
                    let _ = host.refresh_typography();
                    let now = Instant::now();
                    let enabled = animations_enabled();
                    let scroll_playing = scroll.frame(now, enabled);
                    let (scene, dark) = {
                        let app = state.try_borrow().ok()?;
                        (
                            reveal_motions.scope(tab, now, enabled, || {
                                build_scene(&app, target, (w, h), maximized, tab, &mut scroll.offset, press.as_ref().and_then(|p| p.preview.as_ref()))
                            }),
                            theme::is_dark(app.workspace.appearance_or_default().0),
                        )
                    };
                    if let Some(mut scene) = scene {
                        if let Some((percentage, text)) = &style_input {
                            show_style_input(&mut scene, *percentage, text);
                        }
                        // Renames and language changes also affect the taskbar and Alt+Tab.
                        if let Some((_, title, _)) = scene.text.iter().find(|(_, _, style)| *style == Tokens::CAPTION_TEXT)
                            && title != &native_title
                        {
                            native_title.clone_from(title);
                            let text = windows_sys::wide(title);
                            unsafe { SetWindowTextW(hwnd, text.as_ptr()); }
                        }
                        scroll_max = scene.scroll_max;
                        scroll.constrain(scroll_max);
                        let toggling = toggle_motion.frame(&scene, now, enabled);
                        let (motion, playing) = interface_motion.frame(&scene, motions::MotionInput {
                            owner: hwnd,
                            hover,
                            pressed: press.as_ref().map(|p| p.index),
                            scrollbar: scroll_drag.active().or(scroll_hover),
                            now,
                            enabled,
                        });
                        timer.sync(hwnd, toggling || playing || reveal_motions.is_playing() || (scroll_playing && (scroll.offset - scroll.target).abs() > 0.01));
                        host.paint(hwnd, SettingsFrame {
                            scene: &scene, bounds, scale, dark, material: scene.material,
                            hover, focus: if keyboard_focus { focus } else { None },
                            toggles: &toggle_motion.positions, motion,
                        });
                    } else {
                        unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0); }
                    }
                    return Some(0);
                }
                WM_MOUSEWHEEL => {
                    scroll.request(scroll.target + interaction::wheel_delta(wp), scroll_max);
                    hover = None;
                    scroll_hover = None;
                    common::invalidate(hwnd);
                    return Some(0);
                }
                WM_CAPTURECHANGED | WM_CANCELMODE => {
                    common::invalidate(hwnd);
                    return Some(0);
                }
                WM_KEYDOWN | WM_SYSKEYDOWN if press.is_none() && scroll_drag.active().is_none() => {
                    let key = wp as u16;
                    let scene = {
                        let app = state.try_borrow().ok()?;
                        reveal_motions.sample_scope(|| {
                            build_scene(&app, target, (w, h), maximized, tab, &mut scroll.offset, None)
                        })?
                    };
                    let current = focus.and_then(|i| scene.controls.get(i)).filter(|c| c.enabled);
                    let open_combo = controls::combo_shortcut(current, msg, key);
                    if msg == WM_SYSKEYDOWN && !open_combo { return None; }
                    match key {
                        VK_TAB | VK_UP | VK_DOWN if !open_combo => {
                            focus = scene.next_focus(focus, key);
                            keyboard_focus = true;
                            if let Some(control) = focus.and_then(|i| scene.controls.get(i))
                                && !Scene::fixed_control(control)
                            {
                                scroll.reveal(&scene, control.bounds);
                            }
                        }
                        VK_PRIOR | VK_NEXT => {
                            let step = scene.viewport.map_or(0.0, |v| v.bottom - v.top - 16.0);
                            scroll.request(scroll.target + if key == VK_NEXT { step } else { -step }, scene.scroll_max);
                        }
                        _ if (open_combo || matches!(key, VK_SPACE | VK_RETURN)) && lp & (1 << 30) == 0 => {
                            anchor = current.map(|control| scroll.activation_bounds(&scene, control, true));
                            activate = current.map(|control| control.action.clone());
                        }
                        VK_LEFT | VK_RIGHT | VK_HOME | VK_END => {
                            let value = current?.action.slider_step(key)?;
                            let event = slider_event(&state.borrow(), target, &value)?;
                            if slider_changed(&state.borrow(), target, &event) {
                                activate = Some(Action::Change(event));
                            }
                        }
                        _ => return None,
                    }
                    common::invalidate(hwnd);
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSELEAVE => {
                    if msg == WM_MOUSELEAVE {
                        hover = None;
                        if press.as_ref().is_some_and(|held| held.preview.is_none()) {
                            press = None;
                            interaction::release_capture(hwnd);
                        }
                        scroll_hover = None;
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    let point = common::point(lp);
                    let x = point.x as f32 / scale;
                    let y = point.y as f32 / scale;
                    if msg == WM_MOUSEMOVE {
                        interaction::track_leave(hwnd);
                    }
                    let scene = {
                        let app = state.borrow();
                        reveal_motions.sample_scope(|| {
                            build_scene(&app, target, (w, h), maximized, tab, &mut scroll.offset, press.as_ref().and_then(|p| p.preview.as_ref()))
                        })
                    };
                    let Some(scene) = scene else { return Some(0); };
                    scroll_max = scene.scroll_max;
                    scroll_hover = motions::scrollbar_at(&scene, x, y);
                    if let Some((_, offset)) = scroll_drag.pointer(hwnd, &scene, msg, scroll_hover, y) {
                        scroll.jump(offset);
                        hover = None;
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    let hit = scene.hit_test(x, y, |_| true);
                    if msg == WM_MOUSEMOVE && press.is_none() {
                        hover_tip.update(hwnd, scale, scene.description_tip(x, y));
                    }
                    if msg == WM_LBUTTONDOWN {
                        focus = hit;
                        keyboard_focus = false;
                        press = hit.map(|index| PanelPress {
                            index, id: scene.controls[index].id(), preview: None,
                        });
                        unsafe {
                            SetFocus(hwnd);
                            if press.is_some() { SetCapture(hwnd); }
                        }
                    }
                    if msg == WM_LBUTTONUP {
                        let held = press.take();
                        interaction::release_capture(hwnd);
                        if let Some(held) = held {
                            let valid = scene.controls.get(held.index)
                                .filter(|c| c.enabled && c.id() == held.id);
                            if let Some(event) = held.preview {
                                if valid.is_some() && slider_changed(&state.borrow(), target, &event) {
                                    dispatch(&state, target, event);
                                }
                                restore_preview(&state, target);
                            } else if hit == Some(held.index) {
                                anchor = valid.map(|control| scroll.activation_bounds(&scene, control, false));
                                activate = valid.map(|control| control.action.clone());
                            }
                        }
                    } else if let Some(held) = press.as_mut()
                        && let Some(control) = scene.controls.get(held.index)
                        && control.id() == held.id && matches!(control.kind, ControlKind::Slider(_))
                    {
                        held.preview = preview_slider(&state.borrow(), target, &control.action,
                            controls::slider_fraction(control.bounds, x));
                    }
                    if msg != WM_MOUSEMOVE || hover != hit || press.is_some() {
                        hover = hit;
                        common::invalidate(hwnd);
                    }
                }
                _ => return None,
            }
            if let Some(action) = activate {
                let action = if matches!(action, Action::SolidColor) { Action::Page(COLORS) } else { action };
                match action {
                    Action::Dropdown(options) => {
                        if let Some(bounds) = anchor {
                            let appearance = {
                                let app = state.try_borrow().ok()?;
                                app.workspace.appearance_or_default()
                            };
                            controls::open_dropdown(hwnd, appearance, scale, bounds, &options, action_sender.clone());
                        }
                    }
                    Action::Window(command) => window_command(hwnd, command),
                    Action::Page(page) if page <= TEXT_ADVANCED => {
                        if tab != page { toggle_motion.clear(); }
                        if tab >= COLORS || page >= COLORS { focus = None; }
                        tab = page;
                        scroll.jump(0.0);
                        hover = None;
                    }
                    Action::StyleInput(percentage) => style_input = Some((percentage, String::new())),
                    Action::ColorPreset(_) | Action::SolidReset | Action::StrengthReset => {
                        let event = material_action(&state.borrow(), target, &action);
                        if let Some(event) = event { dispatch(&state, target, event); }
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
                common::invalidate(hwnd);
            }
            Some(0)
        },
    )
    .map_err(|e| e.to_string())?;
    let hwnd = window.hwnd();
    install_settings_frame(hwnd)?;
    state.borrow_mut().panel_settings = Some((target, window));

    center_settings(hwnd, screen, (DEFAULT_WIDTH, DEFAULT_HEIGHT));
    unsafe { window_host::show(hwnd, &prepared); }
    Ok(())
}

// A preview cannot outlive the press which produced it.
struct PanelPress {
    index: usize,
    id: controls::ControlId,
    preview: Option<Event>,
}

fn restore_preview(state: &Rc<RefCell<PaneApp>>, target: PanelId) {
    if let Ok(app) = state.try_borrow() {
        show_preview(&app, target, None);
    } else {
        let weak = Rc::downgrade(state);
        window::defer_action(move || {
            if let Some(state) = weak.upgrade() && let Ok(app) = state.try_borrow() {
                show_preview(&app, target, None);
            }
        });
    }
}

fn is_current(app: &PaneApp, hwnd: HWND, target: PanelId) -> bool {
    app.panel_settings.as_ref().is_some_and(|(id, window)| *id == target && window.hwnd() == hwnd)
        && app.workspace.panel(target).is_some()
}

fn reset_message(panel: &Panel, grouped: bool) -> String {
    let mut body = crate::i18n::format("ui-reset-panel-confirm", &[("panel", panel.title().to_owned())]);
    if grouped {
        body.push_str("\n\n");
        body.push_str(crate::i18n::text("ui-reset-panel-shared"));
    }
    body
}

fn confirm_reset(state: &Rc<RefCell<PaneApp>>, hwnd: HWND, target: PanelId) {
    let current = |app: &PaneApp| is_current(app, hwnd, target);
    let (body, members) = {
        let app = state.borrow();
        if !current(&app) { return; }
        let panel = app.workspace.panel(target).unwrap();
        let (theme, backdrop) = app.workspace.appearance_or_default();
        theme::set_message_appearance(theme, backdrop);
        let members = app.workspace.tab_members(&target);
        (reset_message(panel, members.len() > 1), members.to_vec())
    };
    if !crate::error_report::confirm_action(
        hwnd as isize,
        crate::i18n::text("ui-reset-panel-settings"),
        &body,
        crate::i18n::text("ui-reset"),
    ) {
        return;
    }
    // The modal loop can process a merge or detach. Never reset newly added tabs.
    {
        let app = state.borrow();
        if !current(&app) || app.workspace.tab_members(&target) != members {
            return;
        }
    }
    dispatch(state, target, Event::PanelResetSettings(target));
    common::invalidate(hwnd);
}

fn dispatch(state: &Rc<RefCell<PaneApp>>, target: PanelId, event: Event) {
    // Window commands belong to the active tab, even when settings were
    // opened by right-clicking an inactive tab.
    let active = state.borrow().workspace.tab_group(target).map(|group| group.active);
    let (owner, event) = match (active, event) {
        (Some(id), Event::RenameTitle) => (id, Event::RenameTab(target)),
        (Some(id), event @ (Event::SetAutoHide(_) | Event::SetTopmost(_) | Event::SetLocked(_))) => (id, event),
        (_, event) => (target, event),
    };
    if let Err(error) = events::handle(state, owner, event) {
        window::defer_error(0, "pane.panel-settings", error);
    }
}

// Only the live view previews a drag. An unrelated save must not persist it.
fn show_preview(app: &PaneApp, target: PanelId, event: Option<&Event>) {
    for view in &app.views {
        let mut model = view.model.borrow_mut();
        if model.active_tab != target { continue; }
        match event {
            Some(Event::PanelOptions(_, PanelOption::GridScale(Some(grid_scale)))) => {
                let old = model.options;
                let options = PaneOptions { grid_scale: *grid_scale, ..app.workspace.panel_options(target) };
                model.apply_options(options, old, model::GridScroll::PreserveHorizontal);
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

fn material_action(app: &PaneApp, target: PanelId, action: &Action) -> Option<Event> {
    let panel = app.workspace.panel(target)?;
    let material = panel.backdrop();
    let value = match *action {
        Action::StrengthReset => material.base(),
        Action::SolidReset => Backdrop::solid_default(theme::is_dark(panel.theme())),
        Action::ColorPreset(color) => {
            let Backdrop::Solid { opacity, .. } = material else { return None; };
            Backdrop::Solid { color, opacity }
        }
        Action::Channel(channel, value) => {
            let Backdrop::Solid { color, opacity } = material else { return None; };
            Backdrop::Solid { color: color_channel(color, channel, value), opacity }
        }
        _ => return None,
    };
    Some(Event::PanelMaterial(target, value))
}

fn preview_slider(app: &PaneApp, target: PanelId, action: &Action, fraction: f32) -> Option<Event> {
    let value = match action {
        Action::GridSize(_) => Action::GridSize(grid_slider_value(fraction)),
        Action::Strength(_) => Action::Strength((fraction * 100.0).round() as u8),
        Action::Opacity(_) => Action::Opacity((fraction * 100.0).round() as u8),
        Action::Channel(channel, _) => Action::Channel(*channel, (fraction * 255.0).round() as u8),
        _ => return None,
    };
    let event = slider_event(app, target, &value)?;
    show_preview(app, target, Some(&event));
    Some(event)
}

// A click or a drag back to the original value must not pin an inherited setting.
fn slider_changed(app: &PaneApp, target: PanelId, event: &Event) -> bool {
    match event {
        Event::PanelOptions(_, PanelOption::GridScale(Some(scale))) =>
            app.workspace.panel_options(target).grid_scale != *scale,
        Event::PanelMaterial(_, value) =>
            app.workspace.panel(target).is_some_and(|panel| panel.backdrop() != *value),
        _ => false,
    }
}

fn slider_event(app: &PaneApp, target: PanelId, value: &Action) -> Option<Event> {
    let panel = app.workspace.panel(target)?;
    Some(match *value {
        Action::GridSize(grid_scale) => Event::PanelOptions(target, PanelOption::GridScale(Some(grid_scale))),
        Action::Strength(strength) => {
            let backdrop = panel.backdrop();
            backdrop.strength()?;
            Event::PanelMaterial(target, backdrop.with_strength(strength))
        }
        Action::Channel(..) => return material_action(app, target, value),
        Action::Opacity(value) => {
            let Backdrop::Solid { color, .. } = panel.backdrop() else { return None; };
            Event::PanelMaterial(target, Backdrop::Solid { color, opacity: f32::from(value) / 100.0 })
        }
        _ => return None,
    })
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
    let (app_theme, backdrop) = app.workspace.appearance_or_default();
    let dark = theme::is_dark(app_theme);
    let material = backdrop.kind().window_backdrop(dark);
    let selected = if matches!(tab, COLORS | TEXT_ADVANCED) { THEME_TAB } else { tab };
    let mut entries: Vec<_> = TABS.iter().enumerate()
        .filter(|(index, _)| *index != VIEW_TAB || panel.supports_tabs() || panel.folder().is_some())
        .map(|(index, &(key, icon))| layout::Navigation {
        action: Action::Page(index),
        label: crate::i18n::text(key).into(),
        icon,
        section: match index {
            0 => Some(crate::i18n::text("settings-nav-basics")),
            THEME_TAB => Some(crate::i18n::text("ui-appearance")),
            _ => None,
        },
    }).collect();
    if panel.folder().is_some() {
        entries.push(layout::Navigation {
            action: Action::Page(FOLDER_TAB),
            label: crate::i18n::text("ui-folder-type").into(),
            icon: "\u{e8b7}",
            section: Some(crate::i18n::text("panel-content")),
        });
    }
    let reset = crate::i18n::text("ui-reset-panel-settings");
    let content_x = Tokens::navigation_width(
        entries.iter().map(|e| (e.label.as_str(), e.section)).chain(std::iter::once((reset, None))),
    );
    let mut s = Scene::empty(material, content_x, TITLE_HEIGHT);
    let nav_width = content_x - Tokens::NAV_RIGHT_GAP - Tokens::NAV_LEFT;
    let nav_y = layout::sidebar(&mut s, content_x, height - TITLE_HEIGHT, &entries,
        |action| matches!(action, Action::Page(index) if *index == selected));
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
    s.page_title(width, match tab {
        COLORS => crate::i18n::text("ui-colors"),
        TEXT_ADVANCED => crate::i18n::text("ui-advanced-options"),
        _ => &entries.iter().find(|entry| matches!(entry.action, Action::Page(id) if id == tab))?.label,
    });
    let mut options = app.workspace.panel_options(target);
    if let Some(Event::PanelOptions(_, PanelOption::GridScale(Some(scale)))) = preview {
        options.grid_scale = *scale;
    }
    let backdrop = match preview {
        Some(Event::PanelMaterial(_, backdrop)) => *backdrop,
        _ => panel.backdrop(),
    };
    match tab {
        COLORS => layout::color_editor(&mut s, width, backdrop, Action::Page(THEME_TAB)),
        TEXT_ADVANCED => {
            let mut form = SettingsForm::new(&mut s, width, "");
            form.back(Action::Page(THEME_TAB));
            form.section(crate::i18n::text("ui-text-readability"));
            form.group(|form| layout::text_effects(form, options, Some(panel)));
        }
        THEME_TAB => layout::theme_materials(
            &mut s, width, (panel.theme(), backdrop), options, !windows_before_11(), layout::ThemeTarget::Panel(panel),
        ),
        _ => {
            let mut form = SettingsForm::new(&mut s, width, "");
            match tab {
                LAYOUT_TAB => layout_tab(&mut form, panel, target, options),
                VIEW_TAB => view_tab(&mut form, app, panel, target),
                FOLDER_TAB => folder_tab(&mut form, app, panel),
                _ => general_tab(&mut form, app, panel),
            }
        }
    }
    let mut s = with_named_titlebar(s, width, maximized, &window_title(panel), Tokens::NAV_LEADING);
    s.scroll_to(width, height, scroll);
    let mut navigation_offset = 0.0;
    s.scroll_navigation(&mut navigation_offset);
    Some(s)
}

fn general_tab(form: &mut SettingsForm<'_>, app: &PaneApp, panel: &Panel) {
    use crate::i18n::text;
    let target = panel.id();
    let grouped = app.workspace.tab_group(target).is_some();
    // Keep the focus index of the lock switch stable when renaming is unavailable.
    form.button_enabled(text("panel-name"), panel.title(),
        text(if grouped { "ui-rename-tab" } else { "ui-rename-panel" }),
        Action::Change(Event::RenameTitle), !panel.locked());
    form.section(text("panel-window-behavior"));
    form.group(|form| {
        let shared = if grouped { text("panel-window-shared") } else { "" };
        form.toggle(text("ui-lock-panel"), shared, panel.locked(), Action::Change(Event::SetLocked(!panel.locked())));
        form.toggle(text("ui-always-on-top"), "", panel.always_on_top(),
            Action::Change(Event::SetTopmost(!panel.always_on_top())));
    });
    form.section(text("ui-folding"));
    form.group(|form| {
        form.toggle(text("ui-auto-collapse"), "", panel.auto_hide(), Action::Change(Event::SetAutoHide(!panel.auto_hide())));
        let hover = interface_flags::panel_auto_hide_hover(panel.auto_hide_hover());
        form.inherited_bool(
            crate::i18n::text("ui-hover-restore"),
            crate::i18n::text("ui-hover-restore-description"),
            panel.auto_hide_hover(),
            hover,
            |value| Event::PanelAutoHideHover(target, value),
        );
    });
}

fn folder_tab(form: &mut SettingsForm<'_>, app: &PaneApp, panel: &Panel) {
    use crate::i18n::text;
    let Some(root) = panel.folder() else { return; };
    let current = app.folders.get(&panel.id()).map_or(root, |source| source.path.as_path());
    let open = (text("ui-open-in-file-explorer"), Action::Change(Event::OpenFolder));
    let change = (text("ui-change-folder"), Action::Change(Event::ChangeFolder));
    if root == current {
        form.actions(text("panel-current-folder"), &root.to_string_lossy(), vec![open, change]);
    } else {
        form.group(|form| {
            form.button(text("panel-current-folder"), &current.to_string_lossy(), open.0, open.1);
            form.button(text("panel-folder-root"), &root.to_string_lossy(), change.0, change.1);
        });
    }
}

fn layout_tab(form: &mut SettingsForm<'_>, panel: &Panel, target: PanelId, options: PaneOptions) {
    form.inherited_bool(
        crate::i18n::text("ui-show-border"),
        crate::i18n::text("ui-separate-panels-from-the-desktop-with-a-thin-border"),
        panel.pane_options().and_then(|o| o.border),
        options.border,
        |value| Event::PanelOptions(target, PanelOption::Border(value)),
    );
    if panel.supports_tabs() {
        form.section(crate::i18n::text("ui-tabs"));
        form.group(|form| {
            let style = interface_flags::panel_tab_style(panel.tab_style());
            let mut styles = vec![
                (
                    crate::i18n::text("ui-tab-style-tab"),
                    Action::Change(Event::PanelTabStyle(target, Some(PanelTabStyle::Tab))),
                    style == PanelTabStyle::Tab,
                ),
                (
                    crate::i18n::text("ui-tab-style-button"),
                    Action::Change(Event::PanelTabStyle(target, Some(PanelTabStyle::Button))),
                    style == PanelTabStyle::Button,
                ),
            ];
            form.add_global_choice(
                &mut styles, Event::PanelTabStyle(target, None), panel.tab_style().is_none(),
            );
            form.dropdown(
                crate::i18n::text("ui-tab-style"),
                crate::i18n::text("ui-tab-style-description"),
                styles,
            );
            let left = panel
                .tab_left_aligned()
                .unwrap_or_else(|| interface_flags::TAB_LEFT_ALIGNED.get());
            let mut alignments = vec![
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
            ];
            form.add_global_choice(
                &mut alignments, Event::PanelTabLeftAligned(target, None), panel.tab_left_aligned().is_none(),
            );
            form.dropdown(
                crate::i18n::text("ui-tab-alignment"),
                crate::i18n::text("ui-tab-alignment-description"),
                alignments,
            );
        });
    }
    if !panel.supports_tabs() && panel.folder().is_none() { return; }
    form.section(crate::i18n::text("panel-arrangement"));
    form.group(|form| {
        let follows = panel.pane_options().and_then(|o| o.grid_scale).is_none();
        if follows {
            form.title_badge(crate::i18n::text("ui-follow-global"));
        }
        form.slider(
            crate::i18n::text("ui-icon-grid-scale"),
            crate::i18n::text("ui-adjust-icon-size-and-spacing-together"),
            Slider::centered(grid_slider_position(options.grid_scale), 1.0),
            &format!("{}%", options.grid_scale.round() as i32),
            Action::GridSize(options.grid_scale),
        );
        form.footer_link(
            crate::i18n::text(if follows { "panel-pin-scale" } else { "ui-follow-global" }),
            Action::Change(Event::PanelOptions(
                target, PanelOption::GridScale(follows.then_some(options.grid_scale)),
            )),
        );
    });
}

fn view_tab(form: &mut SettingsForm<'_>, app: &PaneApp, panel: &Panel, target: PanelId) {
    use crate::i18n::text;
    use crate::pane::columns;
    let display = panel.icon_display();
    let list = panel.list_view();
    let current = ViewMode::current(list, display);
    let inherited = panel.view_inheritance();
    let folder = panel.folder().is_some();
    // Use the same live column and sort state as both context menus.
    let folder_view = folder.then(|| {
        if let Some(view) = app.views.iter().find(|view| view.id == target)
            && let Ok(model) = view.model.try_borrow()
        {
            return (model.folder_sort, model.folder_visible_columns, model.folder_columns_inherited);
        }
        let p = app.store.folder_preferences(target).unwrap_or_default();
        ((p.sort_column, p.descending), p.visible_columns, p.inherit_columns)
    });
    form.group(|form| {
        let mut modes = ViewMode::CHOICES.into_iter().map(|(_, label, mode)| {
            (text(label), Action::Change(Event::SetViewMode(mode)), mode == current)
        }).collect();
        form.add_global_choice(&mut modes, Event::PanelInheritView(target), inherited.mode);
        form.dropdown(text("ui-view"), "", modes);
        if !list && display.icon_only {
            let mut sizes = [
                ("icon-size-small", IconSize::Small),
                ("icon-size-medium", IconSize::Medium),
                ("icon-size-large", IconSize::Large),
            ].into_iter().map(|(label, size)| (
                text(label),
                Action::Change(Event::SetPanelIconSize(target, size)),
                display.size == size,
            )).collect();
            form.add_global_choice(&mut sizes, Event::PanelInheritIconSize(target), inherited.icon_size);
            form.dropdown(text("icon-size-title"), text("icon-size-description"), sizes);
        }
    });
    if !list && panel.supports_tabs() {
        form.group(|form| {
            if inherited.arrangement { form.title_badge(text("ui-follow-global")); }
            form.toggle(text("ui-align-icons-to-grid"), "", !panel.free_layout(),
                Action::Change(Event::ToggleGridAlignment));
            if inherited.arrangement { form.title_badge(text("ui-follow-global")); }
            form.toggle(text("ui-auto-arrange-icons"), "", !panel.fixed_grid(),
                Action::Change(Event::ToggleFixedGrid));
            if !inherited.arrangement {
                form.footer_link(text("ui-follow-global"), Action::Change(Event::PanelInheritArrangement(target)));
            }
        });
    }
    if list && let Some((_, visible, follows)) = folder_view {
        form.group(|form| {
            if follows { form.title_badge(text("ui-follow-global")); }
            form.checkboxes(text("folder-columns-title"), text("folder-columns-description"),
                columns::ORDER.into_iter().skip(1).map(|column| (
                    columns::label(column),
                    Action::Change(Event::ToggleFolderColumn(columns::index(column))),
                    visible & columns::bit(column) != 0,
                )).collect());
            if !follows {
                form.footer_link(text("ui-follow-global"), Action::Change(Event::PanelInheritColumns(target)));
            }
        });
    }
    let order = if folder {
        folder_view.map(|(order, _, _)| order)
    } else {
        app.sorting.orders.borrow().get(&target).copied()
    };
    form.group(|form| {
        form.dropdown_with_placeholder(text("ui-sort-by"), "", columns::ORDER.into_iter().map(|column| {
            let index = columns::index(column);
            let event = if folder { Event::SortFolder(index) } else { Event::SortPaneColumn(target, index) };
            (columns::label(column), Action::Change(event), order.is_some_and(|(key, _)| key == index))
        }).collect(), text("ui-manual"));
        form.choices(text("panel-sort-direction"), "", [
            ("panel-sort-ascending", false), ("panel-sort-descending", true),
        ].into_iter().map(|(label, descending)| (
            text(label), Action::Change(Event::SetSortDirection(descending)),
            order.is_some_and(|(_, desc)| desc == descending),
        )).collect());
    });
}

pub(super) fn panel_hwnd(app: &PaneApp, target: PanelId) -> Option<HWND> {
    // Inactive tabs share the active tab's native window and monitor.
    let active = app.workspace.tab_group(target).map_or(target, |group| group.active);
    app.views.iter().find(|view| view.id == active).map(|view| view.window.hwnd().cast())
}

#[cfg(test)]
mod tests {
    use super::*;
    use luciddesk_core::IconDisplay;

    fn page(app: &PaneApp, id: PanelId, tab: usize) -> Scene {
        build_scene(app, id, (900.0, 600.0), false, tab, &mut 0.0, None).unwrap()
    }

    fn items(scene: &Scene) -> impl Iterator<Item = (&str, &Action, bool)> {
        scene.controls.iter().flat_map(|c| {
            let (direct, options) = match &c.action {
                Action::Dropdown(options) => (None, options.as_ref()),
                _ => (Some((c.label.as_str(), &c.action, c.selected)), &[][..]),
            };
            direct.into_iter().chain(options.iter().map(|(label, action, selected)| {
                (label.as_str(), action, *selected)
            }))
        })
    }

    fn check_menu(app: &PaneApp, id: PanelId) {
        let model = app.views.iter().find(|v| v.id == id).unwrap().model.borrow();
        let entries = menu::pane_entries(&model, app.workspace.panel(id).unwrap().always_on_top(), None);
        let general = page(app, id, 0);
        let view = page(app, id, VIEW_TAB);
        for entry in entries.iter().chain(entries.iter().flat_map(|item| &item.children)) {
            if !matches!(entry.id, 7 | 10 | 12 | 25 | 26 | 31..=33 | 54 | 55 | 60..=63 | 70..=73) {
                continue;
            }
            let scene = if entry.id < 20 { &general } else { &view };
            let (label, _, selected) = items(scene).find(|&(label, action, _)| match entry.id {
                7 => matches!(action, Action::Change(Event::SetAutoHide(_))),
                10 => matches!(action, Action::Change(Event::SetLocked(_))),
                12 => matches!(action, Action::Change(Event::SetTopmost(_))),
                31..=33 => matches!(*action, Action::Change(Event::ToggleFolderColumn(column))
                    if i32::from(column) == entry.id - 30),
                54 => matches!(action, Action::Change(Event::ToggleFixedGrid)),
                55 => matches!(action, Action::Change(Event::ToggleGridAlignment)),
                60..=63 => matches!(*action, Action::Change(Event::SortFolder(column) | Event::SortPaneColumn(_, column))
                    if i32::from(column) == entry.id - 60),
                _ => label == entry.label,
            })
                .unwrap_or_else(|| panic!("missing menu choice {}", entry.label));
            assert!(label == entry.label || scene.text.iter().any(|(_, text, _)| *text == entry.label));
            let inheritance = app.workspace.panel(id).unwrap().view_inheritance();
            let follows = match entry.id {
                25 | 26 | 70 => inheritance.mode,
                71..=73 => inheritance.icon_size,
                _ => false,
            };
            let checked = if follows {
                assert!(!selected);
                assert!(items(scene).any(|(_, action, selected)| selected && match entry.id {
                    25 | 26 | 70 => matches!(action, Action::Change(Event::PanelInheritView(_))),
                    _ => matches!(action, Action::Change(Event::PanelInheritIconSize(_))),
                }));
                scene.text.iter().any(|(_, value, kind)| *kind == Tokens::TITLE_BADGE && value == label)
            } else {
                selected
            };
            assert_eq!(checked, !entry.icon.is_empty(), "{}", entry.label);
        }
    }

    #[test]
    fn tab_dropdowns_distinguish_inheritance_from_explicit_choices() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        let follow = crate::i18n::text("ui-follow-global");
        for (style, left) in [
            (None, None), (Some(PanelTabStyle::Button), None),
            (None, Some(false)), (Some(PanelTabStyle::Tab), Some(true)),
        ] {
            let panel = app.workspace.panel_mut(id).unwrap();
            panel.set_tab_style(style);
            panel.set_tab_left_aligned(left);
            let scene = page(&app, id, LAYOUT_TAB);
            let mut styles = Vec::new();
            let mut alignments = Vec::new();
            for (label, action, selected) in items(&scene) {
                match action {
                    Action::Change(Event::PanelTabStyle(target, value)) if *target == id => {
                        assert_eq!(label == follow, value.is_none());
                        if selected { styles.push(*value); }
                    }
                    Action::Change(Event::PanelTabLeftAligned(target, value)) if *target == id => {
                        assert_eq!(label == follow, value.is_none());
                        if selected { alignments.push(*value); }
                    }
                    _ => {}
                }
            }
            assert_eq!(styles, [style]);
            assert_eq!(alignments, [left]);
        }
    }

    #[test]
    fn panel_dropdowns_pin_matching_values_and_offer_inheritance_again() {
        use luciddesk_core::{AdaptiveText, PanelText, TextShadow};
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        let follow = crate::i18n::text("ui-follow-global");
        let hover = interface_flags::AUTO_HIDE_HOVER.get();
        for (tab, title, key) in [
            (0, "ui-hover-restore", if hover { "ui-text-shadow-on" } else { "ui-text-shadow-off" }),
            (LAYOUT_TAB, "ui-show-border", "ui-text-shadow-on"),
            (THEME_TAB, "ui-panel-text", "ui-panel-text-adaptive-panel"),
            (TEXT_ADVANCED, "ui-text-shadow", "ui-automatic"),
            (TEXT_ADVANCED, "ui-text-contrast-backing", "ui-text-shadow-off"),
        ] {
            let matches_setting = |action: &Action| match action {
                Action::Change(Event::PanelAutoHideHover(_, _)) => title == "ui-hover-restore",
                Action::Change(Event::PanelOptions(_, option)) => matches!((title, option),
                    ("ui-show-border", PanelOption::Border(_))
                    | ("ui-panel-text", PanelOption::Text(_))
                    | ("ui-text-shadow", PanelOption::TextShadow(_))
                    | ("ui-text-contrast-backing", PanelOption::TextProtection(_))),
                _ => false,
            };
            let value = crate::i18n::text(key);
            for (selected, next) in [(follow, value), (value, follow), (follow, value)] {
                let scene = page(&state.borrow(), id, tab);
                let choices = items(&scene).filter(|(_, a, _)| matches_setting(a)).collect::<Vec<_>>();
                let checked = choices.iter().filter(|c| c.2).map(|c| c.0).collect::<Vec<_>>();
                assert_eq!(checked, [selected], "{title}");
                if selected == follow {
                    assert!(scene.text.iter().any(|(_, label, _)| label == value), "{title}");
                }
                let (_, Action::Change(event), _) = choices.into_iter().find(|c| c.0 == next).unwrap()
                    else { unreachable!() };
                dispatch(&state, id, event.clone());
            }
        }
        let saved = state.borrow().store.load_workspace().unwrap();
        let panel = saved.panel(id).unwrap();
        assert_eq!(panel.auto_hide_hover(), Some(hover));
        let options = panel.pane_options().unwrap();
        assert_eq!(options.border, Some(true));
        assert_eq!(options.text, Some(PanelText::Auto));
        assert_eq!(options.adaptive_text, Some(AdaptiveText::Panel));
        assert_eq!(options.text_shadow, Some(TextShadow::Auto));
        assert_eq!(options.text_protection, Some(false));
    }

    #[test]
    fn inherited_view_size_and_arrangement_can_be_changed_and_restored_independently() {
        let _sta = crate::pane::test_support::apartment();
        let id = PanelId::new(1);
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let initial = IconDisplay { icon_only: true, size: IconSize::Medium };
        state.borrow_mut().workspace.set_icon_defaults(initial);
        save(&mut state.borrow_mut()).unwrap();
        create_view(&state, id).unwrap();
        let click = |predicate: fn(&Event) -> bool| {
            let scene = page(&state.borrow(), id, VIEW_TAB);
            let event = items(&scene).find_map(|(_, action, _)| match action {
                Action::Change(event) if predicate(event) => Some(event.clone()),
                _ => None,
            }).expect("view setting must be accessible");
            events::handle(&state, id, event).unwrap();
        };
        check_menu(&state.borrow(), id);
        click(|e| matches!(e, Event::SetPanelIconSize(_, IconSize::Medium)));
        let pinned = state.borrow().workspace.panel(id).unwrap().view_inheritance();
        assert!(pinned.mode && !pinned.icon_size && pinned.arrangement);
        state.borrow_mut().workspace.set_icon_defaults(IconDisplay { size: IconSize::Small, ..initial });
        events::view_defaults::sync(&state.borrow(), None);
        assert_eq!(state.borrow().views[0].model.borrow().icon_display, initial);
        click(|e| matches!(e, Event::PanelInheritIconSize(_)));
        assert_eq!(state.borrow().views[0].model.borrow().icon_display.size, IconSize::Small);
        click(|e| matches!(e, Event::SetViewMode(ViewMode::Icons { icon_only: true })));
        click(|e| matches!(e, Event::ToggleGridAlignment));
        events::view_defaults::arrangement(&mut state.borrow_mut(), layout_defaults::Mode::Grid).unwrap();
        let saved = state.borrow().store.load_workspace().unwrap();
        let p = saved.panel(id).unwrap();
        assert!(p.free_layout());
        assert!(!p.view_inheritance().mode && p.view_inheritance().icon_size && !p.view_inheritance().arrangement);
        click(|e| matches!(e, Event::PanelInheritArrangement(_)));
        click(|e| matches!(e, Event::PanelInheritView(_)));
        let saved = state.borrow().store.load_workspace().unwrap();
        let p = saved.panel(id).unwrap();
        assert_eq!(p.view_inheritance(), luciddesk_core::ViewInheritance::GLOBAL);
        assert!(p.fixed_grid() && !p.free_layout());
        check_menu(&state.borrow(), id);
    }

    #[test]
    fn inherited_folder_columns_and_mode_update_without_losing_sort_or_widths() {
        let _sta = crate::pane::test_support::apartment();
        let root = tempfile::tempdir().unwrap();
        let id = PanelId::new(1);
        let mut app = crate::pane::tests::test_state();
        app.workspace.panel_mut(id).unwrap().set_folder(Some(root.path().into()));
        folder::ensure(&mut app, id).unwrap();
        save(&mut app).unwrap();
        let state = Rc::new(RefCell::new(app));
        create_view(&state, id).unwrap();
        let global = |list, columns| {
            events::view_defaults::folders(&mut state.borrow_mut(), folder::Defaults { list, columns }).unwrap();
        };
        let check = |list, mask, inherited| {
            let s = state.borrow();
            let model = s.views.iter().find(|v| v.id == id).unwrap().model.borrow();
            assert_eq!((model.list_view, model.folder_visible_columns, model.folder_columns_inherited),
                (list, mask, inherited));
            let prefs = s.store.folder_preferences(id).unwrap();
            assert_eq!((prefs.visible_columns, prefs.inherit_columns), (mask, inherited));
            assert_eq!(s.store.load_workspace().unwrap().panel(id).unwrap().list_view(), list);
        };
        let model = state.borrow().views[0].model.clone();
        model.borrow_mut().scroll = 3;
        events::handle(&state, id, Event::SetPanelIconSize(id, IconSize::Small)).unwrap();
        assert_eq!(model.borrow().scroll, 3, "hidden icon sizes do not move list rows");
        global(true, 5);
        check(true, 5, true);
        assert_eq!(model.borrow().scroll, 3, "changing columns preserves the current row");
        events::handle(&state, id, Event::ToggleFolderColumn(1)).unwrap();
        global(false, 9);
        check(false, 7, false);
        assert_eq!(model.borrow().scroll, 0);
        events::handle(&state, id, Event::SetViewMode(ViewMode::List)).unwrap();
        let scene = page(&state.borrow(), id, VIEW_TAB);
        assert!(items(&scene).any(|(_, a, _)| matches!(a, Action::Change(Event::PanelInheritColumns(_)))));
        events::handle(&state, id, Event::PanelInheritColumns(id)).unwrap();
        global(false, 3);
        check(true, 3, true);
        events::handle(&state, id, Event::ToggleFolderColumn(2)).unwrap();
        events::handle(&state, id, Event::SetFolderColumns([0.4, 0.2, 0.2, 0.2])).unwrap();
        events::handle(&state, id, Event::SortFolder(2)).unwrap();
        events::handle(&state, id, Event::PanelResetSettings(id)).unwrap();
        check(false, 3, true);
        global(true, 13);
        check(true, 13, true);
        let prefs = state.borrow().store.folder_preferences(id).unwrap();
        assert_eq!(prefs.sort_column, 2);
        assert_eq!(prefs.column_widths, Some([0.4, 0.2, 0.2, 0.2]));
    }

    #[test]
    fn menu_and_panel_controls_share_view_grid_and_sort_state() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        create_view(&state, id).unwrap();
        for event in [
            Event::SetLocked(true), Event::SetLocked(false), Event::SetAutoHide(true),
            Event::ToggleGridAlignment, Event::ToggleFixedGrid,
            Event::SetViewMode(ViewMode::List), Event::SetViewMode(ViewMode::Icons { icon_only: true }),
            Event::SetPanelIconSize(id, IconSize::Large),
            Event::SortPaneColumn(id, 0), Event::SetSortDirection(true), Event::SetSortDirection(true),
        ] {
            events::handle(&state, id, event).unwrap();
            check_menu(&state.borrow(), id);
        }
        let app = state.borrow();
        assert_eq!(app.sorting.orders.borrow().get(&id), Some(&(0, true)));
        let scene = page(&app, id, VIEW_TAB);
        assert!(scene.controls.iter().any(|c| c.selected && matches!(c.action, Action::Change(Event::SetSortDirection(true)))));
        let saved = app.store.load_workspace().unwrap();
        assert!(saved.panel(id).unwrap().auto_hide());
        assert_eq!(saved.panel(id).unwrap().icon_display().size, IconSize::Large);
        assert!(!saved.panel(PanelId::new(2)).unwrap().auto_hide());
    }

    #[test]
    fn folder_page_and_list_columns_track_the_folder_menu() {
        let _sta = crate::pane::test_support::apartment();
        let root = tempfile::tempdir().unwrap();
        let id = PanelId::new(1);
        let mut app = crate::pane::tests::test_state();
        app.workspace.panel_mut(id).unwrap().set_folder(Some(root.path().into()));
        folder::ensure(&mut app, id).unwrap();
        save(&mut app).unwrap();
        let state = Rc::new(RefCell::new(app));
        create_view(&state, id).unwrap();
        let folder = page(&state.borrow(), id, FOLDER_TAB);
        assert!(folder.controls.iter().any(|c| matches!(c.action, Action::Change(Event::OpenFolder))));
        assert!(folder.controls.iter().any(|c| matches!(c.action, Action::Change(Event::ChangeFolder))));
        assert!(folder.text.iter().any(|(_, label, _)| *label == root.path().to_string_lossy()));
        events::handle(&state, id, Event::SetViewMode(ViewMode::Icons { icon_only: false })).unwrap();
        let icons = page(&state.borrow(), id, VIEW_TAB);
        assert!(!icons.controls.iter().any(|c| matches!(c.action,
            Action::Change(Event::ToggleFolderColumn(_) | Event::ToggleFixedGrid | Event::ToggleGridAlignment))));
        for event in [Event::SetViewMode(ViewMode::List), Event::ToggleFolderColumn(1),
            Event::SortFolder(2), Event::SetSortDirection(false)] {
            events::handle(&state, id, event).unwrap();
            check_menu(&state.borrow(), id);
        }
        let saved = state.borrow().store.folder_preferences(id).unwrap();
        assert_eq!(saved.visible_columns & 3, 1);
        assert_eq!((saved.sort_column, saved.descending), (2, false));
    }

    #[test]
    fn inactive_tab_window_commands_affect_the_group_and_search_hides_unsupported_pages() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let [one, two] = [1, 2].map(PanelId::new);
        app.workspace.set_tab_groups(vec![luciddesk_core::PaneTabs { members: vec![one, two], active: one }]).unwrap();
        let state = Rc::new(RefCell::new(app));
        for event in [Event::SetLocked(true), Event::SetAutoHide(true), Event::SetTopmost(true)] {
            dispatch(&state, two, event);
        }
        let mut app = state.borrow_mut();
        let saved = app.store.load_workspace().unwrap();
        for panel in saved.panels() {
            assert!(panel.locked() && panel.auto_hide() && panel.always_on_top());
        }
        assert!(page(&app, two, 0).controls.iter().any(|c| !c.enabled && matches!(c.action, Action::Change(Event::RenameTitle))));
        app.workspace.set_tab_groups(vec![]).unwrap();
        app.workspace.panel_mut(one).unwrap().set_search(true);
        let scene = page(&app, one, LAYOUT_TAB);
        assert!(!items(&scene).any(|(_, action, _)| matches!(action, Action::Page(VIEW_TAB | FOLDER_TAB)
            | Action::Change(Event::PanelTabStyle(..)) | Action::GridSize(_))));
        assert!(items(&page(&app, one, THEME_TAB)).any(|(_, action, _)| matches!(action,
            Action::Change(Event::PanelOptions(..)))));
    }

    #[test]
    fn toggling_lock_twice_with_enter_does_not_toggle_topmost() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        show(&state, id).unwrap();
        let hwnd = state.borrow().panel_settings.as_ref().unwrap().1.hwnd();
        let scene = page(&state.borrow(), id, 0);
        let key = |vk: u16| unsafe { SendMessageW(hwnd, WM_KEYDOWN, vk as usize, 0); };
        for control in scene.controls.iter().filter(|c| c.enabled) {
            key(VK_DOWN);
            if matches!(control.action, Action::Change(Event::SetLocked(_))) { break; }
        }
        for locked in [true, false] {
            key(VK_RETURN);
            let app = state.borrow();
            let panel = app.workspace.panel(id).unwrap();
            assert_eq!(panel.locked(), locked);
            assert!(!panel.always_on_top());
        }
        unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
    }

    fn select_layout(state: &Rc<RefCell<PaneApp>>, id: PanelId, hwnd: HWND, size: (f32, f32)) -> Scene {
        let home = build_scene(&state.borrow(), id, size, false, 0, &mut 0.0, None).unwrap();
        let item = home.controls.iter().find(|c| matches!(c.action, Action::Page(LAYOUT_TAB))).unwrap();
        let scale = common::scale(hwnd);
        let point = (((item.bounds.top + 10.0) * scale) as isize) << 16
            | ((item.bounds.left + 10.0) * scale) as isize;
        unsafe {
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point);
            SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
        }
        build_scene(&state.borrow(), id, size, false, LAYOUT_TAB, &mut 0.0, None).unwrap()
    }

    #[test]
    fn interrupted_slider_cannot_commit_on_a_late_mouse_up() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        create_view(&state, id).unwrap();
        save(&mut state.borrow_mut()).unwrap();
        show(&state, id).unwrap();
        let hwnd = state.borrow().panel_settings.as_ref().unwrap().1.hwnd();
        let scale = common::scale(hwnd);
        let bounds = common::client(hwnd);
        let size = (bounds.right as f32 / scale, bounds.bottom as f32 / scale);
        let scene = select_layout(&state, id, hwnd, size);
        let slider = scene.controls.iter().find(|c| matches!(c.action, Action::GridSize(_))).unwrap();
        let before = state.borrow().workspace.panel_options(id);
        let x = slider.bounds.left + 2.0;
        let y = (slider.bounds.top + slider.bounds.bottom) * 0.5;
        let point = (((y * scale).round() as isize) << 16) | (x * scale).round() as isize;
        let view_options = || state.borrow().views[0].model.borrow().options;
        unsafe {
            for (msg, wp) in [
                (WM_MOUSEWHEEL, 120 << 16), (WM_CANCELMODE, 0),
                (WM_CAPTURECHANGED, 0), (WM_ACTIVATE, WA_INACTIVE as usize),
            ] {
                SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point);
                assert_ne!(view_options().grid_scale, before.grid_scale);
                SendMessageW(hwnd, msg, wp, 0);
                SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
                assert_eq!(view_options(), before);
                assert_eq!(state.borrow().workspace.panel_options(id), before);
                assert_eq!(state.borrow().store.load_workspace().unwrap().panel_options(id), before);
            }
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point);
            SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
            assert_ne!(state.borrow().workspace.panel_options(id).grid_scale, before.grid_scale);
            SendMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }

    #[test]
    fn panel_sort_combo_does_not_imply_an_order_until_one_is_set() {
        let _sta = crate::pane::test_support::apartment();
        let app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        for order in [None, Some((0, false)), Some((2, true))] {
            if let Some(value) = order {
                app.sorting.orders.borrow_mut().insert(id, value);
            }
            let view = page(&app, id, VIEW_TAB);
            let (combo, options) = view.controls.iter().find_map(|c| match &c.action {
                Action::Dropdown(opts) if matches!(opts[0].1, Action::Change(Event::SortPaneColumn(..)))
                    => Some((c, opts)),
                _ => None,
            }).unwrap();
            assert!(matches!(combo.kind, ControlKind::Combo));
            assert_eq!(options.len(), columns::ORDER.len());
            assert_eq!(options.iter().filter(|item| item.2).count(), usize::from(order.is_some()));
            assert_eq!(combo.label, order.map_or(crate::i18n::text("ui-manual"), |(index, _)| {
                columns::label(columns::ORDER[index as usize])
            }));
        }
    }

    #[test]
    fn panel_combo_shortcuts_open_and_owner_changes_cancel_deferred_requests() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        show(&state, id).unwrap();
        let hwnd = state.borrow().panel_settings.as_ref().unwrap().1.hwnd();
        let scale = common::scale(hwnd);
        let client = common::client(hwnd);
        let size = (client.right as f32 / scale, client.bottom as f32 / scale);
        let scene = select_layout(&state, id, hwnd, size);
        let mut focus = scene.controls.iter().position(|c| matches!(c.action, Action::Page(LAYOUT_TAB)));
        unsafe {
            for _ in 0..scene.controls.len() {
                focus = scene.next_focus(focus, VK_DOWN);
                SendMessageW(hwnd, WM_KEYDOWN, VK_DOWN as usize, 0);
                if matches!(scene.controls[focus.unwrap()].kind, ControlKind::Combo) { break; }
            }
            for (msg, key, cancel) in [
                (WM_KEYDOWN, VK_F4, WM_CANCELMODE),
                (WM_SYSKEYDOWN, VK_DOWN, WM_MOVE),
                (WM_KEYDOWN, VK_SPACE, WM_SIZE),
                (WM_KEYDOWN, VK_RETURN, WM_CLOSE),
            ] {
                SendMessageW(hwnd, msg, key as usize, 0);
                assert!(controls::has_dropdown(hwnd));
                SendMessageW(hwnd, cancel, 0, 0);
                assert!(!controls::has_dropdown(hwnd));
            }
        }
    }

    #[test]
    fn keyboard_reaches_panel_slider_and_persists_the_step() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        save(&mut state.borrow_mut()).unwrap();
        show(&state, id).unwrap();
        let hwnd = state.borrow().panel_settings.as_ref().unwrap().1.hwnd();
        let scale = common::scale(hwnd);
        let bounds = common::client(hwnd);
        let size = (bounds.right as f32 / scale, bounds.bottom as f32 / scale);
        let scene = select_layout(&state, id, hwnd, size);
        unsafe {
            let mut focus = scene.controls.iter().position(|c| matches!(c.action, Action::Page(LAYOUT_TAB)));
            for _ in 0..scene.controls.len() {
                focus = scene.next_focus(focus, VK_DOWN);
                SendMessageW(hwnd, WM_KEYDOWN, VK_DOWN as usize, 0);
                if matches!(scene.controls[focus.unwrap()].action, Action::GridSize(_)) { break; }
            }
            SendMessageW(hwnd, WM_KEYDOWN, VK_END as usize, 0);
            SendMessageW(hwnd, WM_KEYDOWN, VK_LEFT as usize, 0);
            let saved = state.borrow().store.load_workspace().unwrap();
            assert_eq!(saved.panel_options(id).grid_scale, PaneOptions::GRID_SCALE_RANGE.1 - 1.0);
            SendMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }

    #[test]
    fn settings_center_on_scaled_work_areas_and_fit_small_displays() {
        use windows_sys::Win32::Foundation::RECT;
        for (work, scale, expected) in [
            (RECT { left: 0, top: 0, right: 1920, bottom: 1040 }, 1.0, (510, 220, 900, 600)),
            (RECT { left: -1280, top: -100, right: 0, bottom: 580 }, 1.25, (-1203, -100, 1125, 680)),
            (RECT { left: 1920, top: 0, right: 4480, bottom: 1400 }, 1.5, (2525, 250, 1350, 900)),
            (RECT { left: 64, top: 42, right: 1366, bottom: 768 }, 2.0, (64, 42, 1302, 726)),
        ] {
            let screen = luciddesk_window::PlacementScreen { work, dpi: (96.0 * scale) as u32 };
            let r = centered_bounds(screen, (DEFAULT_WIDTH, DEFAULT_HEIGHT));
            assert_eq!((r.left, r.top, r.right - r.left, r.bottom - r.top), expected);
        }
    }

    #[test]
    fn inactive_tab_settings_center_on_the_shared_window_monitor_only_on_first_show() {
        use windows_sys::Win32::Foundation::RECT;
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let [active, target] = [1, 2].map(PanelId::new);
        app.workspace.set_tab_groups(vec![luciddesk_core::PaneTabs {
            members: vec![active, target], active,
        }]).unwrap();
        let state = Rc::new(RefCell::new(app));
        create_view(&state, active).unwrap();
        let owner = state.borrow().views[0].window.hwnd().cast();
        assert_eq!(panel_hwnd(&state.borrow(), target), Some(owner));
        if let Some(other) = luciddesk_window::enumerate_monitors().iter().find(|m| !m.primary) {
            let work = other.work_area;
            unsafe {
                assert_ne!(SetWindowPos(owner, std::ptr::null_mut(), work.x, work.y, 360, 240,
                    SWP_NOZORDER | SWP_NOACTIVATE), 0);
            }
        }
        show(&state, target).unwrap();
        let hwnd = state.borrow().panel_settings.as_ref().unwrap().1.hwnd();
        unsafe {
            let monitor = MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST);
            assert_eq!(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), monitor);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            assert_ne!(GetMonitorInfoW(monitor, &raw mut info), 0);
            let work = info.rcWork;
            let mut r = RECT::default();
            assert_ne!(GetWindowRect(hwnd, &raw mut r), 0);
            assert!(r.left >= work.left && r.top >= work.top && r.right <= work.right && r.bottom <= work.bottom);
            assert!(((r.left - work.left) - (work.right - r.right)).abs() <= 1);
            assert!(((r.top - work.top) - (work.bottom - r.bottom)).abs() <= 1);
            assert_ne!(SetWindowPos(hwnd, std::ptr::null_mut(), work.left, work.top, 0, 0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE), 0);
            show(&state, target).unwrap();
            assert_ne!(GetWindowRect(hwnd, &raw mut r), 0);
            assert_eq!((r.left, r.top), (work.left, work.top));
            SendMessageW(hwnd, WM_CLOSE, 0, 0);
        }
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
            let scene = build_scene(&state.borrow(), id, (800.0, 560.0), false, LAYOUT_TAB, &mut 0.0, None).unwrap();
            let control = scene.controls.iter().find(|c| matches!(c.action, Action::GridSize(_))).unwrap();
            let ControlKind::Slider(slider) = control.kind else { panic!() };
            let b = control.bounds;
            let inset = controls::Style::SLIDER_INSET;
            let x = b.left + inset + (b.right - b.left - 2.0 * inset) * slider.value / slider.max;
            let event = preview_slider(&state.borrow(), id, &control.action, controls::slider_fraction(b, x)).unwrap();
            assert!(!slider_changed(&state.borrow(), id, &event));
            assert_eq!(state.borrow().workspace.panel(id).unwrap().pane_options(), None);
        }
    }

    #[test]
    fn scale_can_be_pinned_at_the_global_value_and_released_without_dragging() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        let click = |key| {
            let scene = page(&state.borrow(), id, LAYOUT_TAB);
            let link = scene.controls.iter().find(|c| matches!(c.kind, ControlKind::FooterLink)
                && c.label == crate::i18n::text(key)).unwrap();
            let Action::Change(event) = &link.action else { panic!("missing scale action") };
            dispatch(&state, id, event.clone());
        };
        click("panel-pin-scale");
        events::handle(&state, id, Event::SetIconGrid(150.0)).unwrap();
        assert_eq!(state.borrow().workspace.panel_options(id).grid_scale, 100.0);
        click("ui-follow-global");
        assert_eq!(state.borrow().workspace.panel_options(id).grid_scale, 150.0);
        assert_eq!(state.borrow().store.load_workspace().unwrap().panel(id).unwrap().pane_options(), None);
    }

    #[test]
    fn returning_a_material_slider_to_its_start_keeps_inheritance() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        for (material, action) in [
            (Backdrop::Acrylic, Action::Strength(50)),
            (Backdrop::Solid { color: 0x888888, opacity: 0.5 }, Action::Opacity(50)),
        ] {
            app.workspace.set_appearance(PanelTheme::Light, material);
            let changed = preview_slider(&app, id, &action, 0.75).unwrap();
            let unchanged = preview_slider(&app, id, &action, 0.5).unwrap();
            assert!(slider_changed(&app, id, &changed));
            assert!(!slider_changed(&app, id, &unchanged));
            assert!(app.workspace.panel(id).unwrap().inherits_backdrop());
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
                    assert!(scene.controls.iter().filter(|c| matches!(c.kind, ControlKind::Navigation(_)) && matches!(c.action, Action::Page(_)))
                        .all(|c| c.bounds.bottom < divider.top));
                    assert!(scene.accepts_pointer(button, button.bounds.left + 5.0, button.bounds.bottom - 5.0));
                    assert_eq!(scene.navigation_max, 0.0);
                }
            }
        }
    }

    #[test]
    #[ignore = "Samples a visible confirmation on an interactive desktop"]
    fn reset_confirmation_fades_on_its_own_centered_window() {
        use std::{cell::Cell, ptr::null_mut};
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};

        #[derive(Debug)]
        struct Frame {
            alpha: u8,
            centered: bool,
            button: u32,
            displaced: u32,
        }
        thread_local! {
            static OWNER: Cell<HWND> = const { Cell::new(null_mut()) };
            static FRAMES: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) };
        }
        unsafe extern "system" fn sample(_: HWND, _: u32, timer: usize, _: u32) {
            unsafe {
                let owner = OWNER.get();
                let dialog = GetLastActivePopup(owner);
                let button = GetDlgItem(dialog, IDOK);
                if dialog == owner || button.is_null() { return; }
                let bounds = |hwnd| {
                    let mut r = RECT::default();
                    GetWindowRect(hwnd, &raw mut r);
                    r
                };
                let (p, d, b) = (bounds(owner), bounds(dialog), bounds(button));
                let dx = (p.right - p.left - (d.right - d.left)) / 2;
                let dy = (p.bottom - p.top - (d.bottom - d.top)) / 2;
                let mut alpha = 255;
                let mut cloaked = 0u32;
                GetLayeredWindowAttributes(dialog, null_mut(), &raw mut alpha, null_mut());
                DwmGetWindowAttribute(dialog, DWMWA_CLOAKED as u32,
                    (&raw mut cloaked).cast(), size_of::<u32>() as u32);
                // Compare the primary button with its former double-offset location.
                let (x, y) = (b.left + 12, (b.top + b.bottom) / 2);
                let dc = GetDC(null_mut());
                let (center, displaced) = (GetPixel(dc, x, y), GetPixel(dc, x + dx, y + dy));
                ReleaseDC(null_mut(), dc);
                FRAMES.with_borrow_mut(|frames| {
                    let slide = (8.0 * common::scale(dialog)).ceil() as i32;
                    let centered = cloaked == 0 && (d.left - p.left - dx).abs() <= 1
                        && (-1..=slide + 1).contains(&(d.top - p.top - dy));
                    frames.push(Frame { alpha, centered, button: center, displaced });
                    if frames.len() >= 24 {
                        KillTimer(null_mut(), timer);
                        PostMessageW(dialog, WM_COMMAND, IDCANCEL as usize, 0);
                    }
                });
            }
        }

        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        show(&state, id).unwrap();
        let owner = state.borrow().panel_settings.as_ref().unwrap().1.hwnd();
        OWNER.set(owner);
        crate::pane::test_support::wait_until_revealed(owner);
        unsafe {
            SetWindowPos(owner, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        for (material, grouped) in [
            (Backdrop::Acrylic, false),
            (Backdrop::Mica, false),
            (Backdrop::Acrylic, true),
            (Backdrop::Mica, true),
        ] {
            if grouped {
                state.borrow_mut().workspace.set_tab_groups(vec![luciddesk_core::PaneTabs {
                    members: vec![id, PanelId::new(2)],
                    active: id,
                }]).unwrap();
            }
            state.borrow_mut().workspace.panel_mut(id).unwrap().set_backdrop(material);
            let timer = unsafe { SetTimer(null_mut(), 0, 10, Some(sample)) };
            assert_ne!(timer, 0);
            confirm_reset(&state, owner, id);
            unsafe { KillTimer(null_mut(), timer); }
            let frames = FRAMES.take();
            assert!(frames.iter().all(|f| f.centered), "{material:?} grouped={grouped} {frames:?}");
            let button = frames.last().unwrap().button;
            let distance = |pixel: u32| pixel.to_le_bytes().into_iter().zip(button.to_le_bytes())
                .map(|(a, b)| u32::from(a.abs_diff(b))).sum::<u32>();
            if animations_enabled() {
                assert!(frames.iter().any(|f| (180..255).contains(&f.alpha) && distance(f.button) < 90),
                    "button did not fade in at the center: {material:?} {frames:?}");
            } else {
                assert!(frames.iter().all(|f| f.alpha == 255),
                    "animations disabled, expected opaque confirmation: {material:?} {frames:?}");
            }
            assert!(frames.iter().all(|f| distance(f.displaced) > 60), "{material:?} {frames:?}");
        }
        unsafe { SendMessageW(owner, WM_CLOSE, 0, 0); }
    }

    #[test]
    fn reset_warning_mentions_shared_settings_only_for_grouped_panels() {
        let panel = Panel::new(PanelId::new(1), "Project", RectDip::default());
        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                let shared = crate::i18n::text("ui-reset-panel-shared");
                assert_ne!(shared, "ui-reset-panel-shared");
                let single = reset_message(&panel, false);
                assert!(single.contains(panel.title()));
                assert!(!single.contains(shared));
                assert_eq!(reset_message(&panel, true), format!("{single}\n\n{shared}"));
            });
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
        let custom = luciddesk_core::PaneOptionsOverride {
            grid_scale: Some(175.0),
            ..Default::default()
        };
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
    fn panel_settings_keep_the_app_theme_while_the_preview_tracks_the_panel() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        let dark = theme::is_dark(PanelTheme::System);
        let opposite = if dark { PanelTheme::Light } else { PanelTheme::Dark };
        let solid = Backdrop::solid_default(!dark);
        app.workspace.panel_mut(id).unwrap().set_theme(PanelTheme::System);
        app.workspace.set_appearance(opposite, solid);
        for inherit in [false, true] {
            if inherit {
                app.workspace.panel_mut(id).unwrap().inherit_theme(opposite);
            }
            let scene =
                build_scene(&app, id, (900.0, 600.0), false, THEME_TAB, &mut 0.0, None).unwrap();
            assert_eq!(scene.material, solid.kind().window_backdrop(!dark));
            assert_eq!(scene.preview_dark, Some(if inherit { !dark } else { dark }));
        }
    }

    #[test]
    fn theme_presets_show_only_the_relevant_controls_in_every_language() {
        use ThemePreset::{Custom, Unified, WallpaperPanels};
        use PanelTheme::{Dark, Light, System, Wallpaper};
        let _sta = crate::pane::test_support::apartment();
        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                for (app, panel, editing, expected) in [
                    (System, None, false, Unified(System)),
                    (System, Some(Wallpaper), false, WallpaperPanels),
                    (Wallpaper, None, false, Unified(Wallpaper)),
                    (Wallpaper, Some(Wallpaper), false, Unified(Wallpaper)),
                    (Light, None, false, Unified(Light)),
                    (Dark, None, false, Unified(Dark)),
                    (Dark, Some(Wallpaper), false, Custom),
                    (System, Some(Light), false, Custom),
                    (Light, None, true, Custom),
                ] {
                    let scene = layout::scene_with_mica(
                        800.0, 560.0, 0, false, (app, Backdrop::Mica), luciddesk_core::PaneOptions::default(),
                        layout::SceneOptions { panel_theme: panel, editing_theme: editing, ..Default::default() },
                    );
                    let presets: Vec<_> = items(&scene).filter_map(|(label, action, checked)| {
                        let Action::ThemePreset(value) = action else { return None };
                        Some((label, *value, checked))
                    }).collect();
                    let scope = matches!(expected, WallpaperPanels | Unified(Wallpaper));
                    assert_eq!(presets.len(), if scope { 7 } else { 5 });
                    let active: Vec<_> = presets[..5].iter().filter_map(|&(_, value, checked)| checked.then_some(value)).collect();
                    assert_eq!(active, [expected]);
                    if locale == 0 {
                        let (title, _, _) = scene.text.iter().find(|(_, label, _)| label == crate::i18n::text("ui-theme")).unwrap();
                        let first = scene.controls.iter().find(|c| matches!(c.action, Action::ThemePreset(_))).unwrap();
                        assert!(title.right <= first.bounds.left && title.bottom > first.bounds.top);
                    }
                    if scope {
                        assert_eq!(presets[5], (crate::i18n::text("ui-wallpaper-scope-panels"), WallpaperPanels, expected == WallpaperPanels));
                        assert_eq!(presets[6], (crate::i18n::text("ui-wallpaper-scope-app"), Unified(Wallpaper), expected == Unified(Wallpaper)));
                    }
                    let custom_rows = items(&scene).filter(|(_, a, _)|
                        matches!(a, Action::Change(Event::Theme(_) | Event::DefaultPanelTheme(_)))
                    ).count();
                    assert_eq!(custom_rows, if expected == Custom { 9 } else { 0 });
                }
            });
        }
    }

    #[test]
    fn wallpaper_is_a_distinct_global_and_panel_choice_in_every_language() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        app.workspace.set_appearance(PanelTheme::Wallpaper, Backdrop::Acrylic);
        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                let label = crate::i18n::text("ui-theme-wallpaper");
                let mut scene = Scene::empty(Backdrop::Acrylic, 220.0, 32.0);
                layout::theme_materials(
                    &mut scene, 900.0, app.workspace.appearance_or_default(),
                    luciddesk_core::PaneOptions::default(), true,
                    layout::ThemeTarget::Global { panel_theme: Some(PanelTheme::Light), editing: false },
                );
                let themes: Vec<_> = items(&scene).filter_map(|(name, action, selected)| {
                    let Action::Change(Event::Theme(mode)) = action else { return None };
                    if *mode == PanelTheme::Wallpaper {
                        assert_eq!(name, label);
                    }
                    Some((*mode, selected))
                }).collect();
                assert_eq!(themes, [
                    (PanelTheme::System, false), (PanelTheme::Light, false),
                    (PanelTheme::Dark, false), (PanelTheme::Wallpaper, true),
                ]);
                let defaults: Vec<_> = items(&scene).filter_map(|(name, action, selected)| {
                    let Action::Change(Event::DefaultPanelTheme(mode)) = action else { return None };
                    if mode.is_none() {
                        assert_eq!(name, crate::i18n::text("ui-follow-app"));
                    }
                    Some((*mode, selected))
                }).collect();
                assert_eq!(scene.preview_dark, Some(false));
                assert_eq!(defaults, [
                    (None, false), (Some(PanelTheme::System), false), (Some(PanelTheme::Light), true),
                    (Some(PanelTheme::Dark), false), (Some(PanelTheme::Wallpaper), false),
                ]);
                for inherit in [true, false] {
                    let panel = app.workspace.panel_mut(id).unwrap();
                    if inherit {
                        panel.inherit_theme(PanelTheme::Wallpaper);
                    } else {
                        panel.set_theme(PanelTheme::Wallpaper);
                    }
                    let scene = page(&app, id, THEME_TAB);
                    assert!(items(&scene).any(|(name, action, selected)| {
                        matches!(action, Action::Change(Event::PanelTheme(_, PanelTheme::Wallpaper)))
                            && name == label && selected != inherit
                    }));
                }
            });
        }
    }

    #[test]
    fn follow_global_choices_are_independent_of_the_effective_values() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        app.workspace.set_appearance(PanelTheme::System, Backdrop::Acrylic);
        for (follow_theme, follow_material) in [(true, true), (false, true), (true, false), (false, false)] {
            let panel = app.workspace.panel_mut(id).unwrap();
            if follow_theme { panel.inherit_theme(PanelTheme::System); } else { panel.set_theme(PanelTheme::System); }
            if follow_material { panel.inherit_backdrop(Backdrop::Acrylic); } else { panel.set_backdrop(Backdrop::Acrylic); }
            for locale in 0..7 {
                crate::i18n::with_locale(locale, || {
                    let scene = build_scene(&app, id, (900.0, 600.0), false, THEME_TAB, &mut 0.0, None).unwrap();
                    let selected = |matches: fn(&Action) -> bool| {
                        items(&scene).find(|(_, action, _)| matches(action)).unwrap().2
                    };
                    assert_eq!(selected(|a| matches!(a, Action::Change(Event::PanelInheritTheme(_)))), follow_theme);
                    assert_eq!(selected(|a| matches!(a, Action::Change(Event::PanelTheme(_, PanelTheme::System)))), !follow_theme);
                    assert_eq!(selected(|a| matches!(a, Action::Change(Event::PanelInheritMaterial(_)))), follow_material);
                    assert_eq!(selected(|a| matches!(a, Action::Change(Event::PanelMaterial(_, Backdrop::Acrylic)))), !follow_material);
                });
            }
        }
    }

    #[test]
    fn theme_page_shares_material_choices_and_preview_but_keeps_panel_actions() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let id = app.workspace.panels()[0].id();
        for material in [Backdrop::Acrylic.with_strength(18), Backdrop::LiquidGlass.with_strength(30), Backdrop::Mica,
            Backdrop::MicaAlt, Backdrop::Solid { color: 0x214365, opacity: 0.37 }] {
            app.workspace.panel_mut(id).unwrap().set_backdrop(material);
            let panel = app.workspace.panel(id).unwrap();
            let global = layout::scene(900.0, 600.0, 0, false, (panel.theme(), material), app.workspace.panel_options(id));
            let local = build_scene(&app, id, (900.0, 600.0), false, THEME_TAB, &mut 0.0, None).unwrap();
            let choices = |scene: &Scene| scene.controls.iter().filter_map(|c| match c.action {
                Action::Change(Event::Material(value) | Event::PanelMaterial(_, value)) =>
                    Some((c.label.clone(), visible_material(value, !windows_before_11()).base(), c.selected)),
                _ => None,
            }).collect::<Vec<_>>();
            assert!(!choices(&global).is_empty());
            assert_eq!(choices(&local), choices(&global));
            assert_eq!(local.previews[0].1, global.previews[0].1);
            assert!(local.controls.iter().any(|c| matches!(c.action,
                Action::Change(Event::PanelShowBackground(target, _)) if target == id)));
            assert!(!items(&local).any(|(_, action, _)| matches!(action,
                Action::ThemePreset(_) | Action::Change(Event::Material(_) | Event::Theme(_)
                    | Event::DefaultPanelTheme(_) | Event::SetSystemRendering(_) | Event::SetImmersiveMenu(_)))));
            if material.strength().is_some() {
                assert!(local.controls.iter().any(|c| c.selected && matches!(c.action,
                    Action::Change(Event::PanelMaterial(target, value)) if target == id && value == material)));
                assert!(local.controls.iter().any(|c| matches!(c.action, Action::StrengthReset)));
                assert!(matches!(material_action(&app, id, &Action::StrengthReset),
                    Some(Event::PanelMaterial(target, value)) if target == id && value == material.base()));
            }
        }
    }

    #[test]
    fn panel_color_editor_edits_only_its_panel_and_returns_to_theme() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        let other = PanelId::new(2);
        let global = app.workspace.appearance();
        let sibling = app.workspace.panel(other).unwrap().backdrop();
        let solid = |color| Backdrop::Solid { color, opacity: 0.4 };
        app.workspace.panel_mut(id).unwrap().set_backdrop(solid(0x123456));
        save(&mut app).unwrap();
        let state = Rc::new(RefCell::new(app));
        show(&state, id).unwrap();
        let hwnd = state.borrow().panel_settings.as_ref().unwrap().1.hwnd();
        let scale = common::scale(hwnd);
        let bounds = common::client(hwnd);
        let size = (bounds.right as f32 / scale, bounds.bottom as f32 / scale);
        let key = |vk: u16| unsafe { SendMessageW(hwnd, WM_KEYDOWN, vk as usize, 0); };
        let activate = |tab, from, predicate: fn(&Action) -> bool| {
            let scene = build_scene(&state.borrow(), id, size, false, tab, &mut 0.0, None).unwrap();
            let mut focus = from;
            for _ in 0..scene.controls.len() {
                focus = scene.next_focus(focus, VK_DOWN);
                key(VK_DOWN);
                if predicate(&scene.controls[focus.unwrap()].action) {
                    key(VK_RETURN);
                    return focus;
                }
            }
            panic!("action was not reachable on page {tab}");
        };
        let focus = activate(0, None, |a| matches!(a, Action::Page(THEME_TAB)));
        activate(THEME_TAB, focus, |a| matches!(a, Action::SolidColor));
        let rgb = activate(COLORS, None, |a| matches!(a, Action::Channel(0, _)));
        key(VK_END);
        assert_eq!(state.borrow().workspace.panel(id).unwrap().backdrop(), solid(0xff3456));
        activate(COLORS, rgb, |a| matches!(a, Action::StyleInput(false)));
        for c in "#2468AC".chars() {
            unsafe { SendMessageW(hwnd, WM_CHAR, c as usize, 0); }
        }
        key(VK_RETURN);
        let saved = state.borrow().store.load_workspace().unwrap();
        assert_eq!(saved.panel(id).unwrap().backdrop(), solid(0x2468ac));
        assert_eq!(saved.panel(other).unwrap().backdrop(), sibling);
        assert_eq!(saved.appearance(), global);
        key(VK_ESCAPE);
        activate(THEME_TAB, None, |a| matches!(a, Action::SolidReset));
        let app = state.borrow();
        let panel = app.workspace.panel(id).unwrap();
        assert_eq!(panel.backdrop(), Backdrop::solid_default(theme::is_dark(panel.theme())));
        drop(app);
        unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
    }

    #[test]
    fn panel_settings_renders_each_page_with_the_settings_frame() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let painter = Painter::new().unwrap();
        let device = crate::pane::native_graphics::GpuDevice::new_warp().unwrap();
        crate::i18n::with_locale(0, || {
            for tab in (0..TABS.len()).chain([TEXT_ADVANCED, FOLDER_TAB, VIEW_TAB]) {
                if tab == FOLDER_TAB {
                    let panel = app.workspace.panel_mut(PanelId::new(1)).unwrap();
                    panel.set_folder(Some(r"C:\Users\Public\Documents".into()));
                    panel.set_list_view(true);
                }
                let scene = build_scene(&app, PanelId::new(1), (900.0, 600.0), false, tab, &mut 0.0, None).unwrap();
                let bitmap = crate::pane::canvas::Offscreen::new(&device, 900, 600).unwrap();
                painter.paint(&bitmap.target, &scene, 900.0, 600.0, 1.0, tab == THEME_TAB, false, None, None, &Default::default()).unwrap();
                let pixels = bitmap.pixels().unwrap();
                assert!(pixels.chunks_exact(4).all(|p| p[3] == 255));
            }
        });
    }

    #[test]
    fn panel_text_effects_are_in_advanced_options_and_shadow_style_is_global() {
        use luciddesk_core::{AdaptiveText, PanelText, TextShadow, TextShadowStyle};
        let _sta = crate::pane::test_support::apartment();
        let app = crate::pane::tests::test_state();
        let id = app.workspace.panels()[0].id();
        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                let global = layout::scene(900.0, 600.0, 0, false,
                    (PanelTheme::Dark, Backdrop::Mica), app.workspace.pane_options());
                let theme = page(&app, id, THEME_TAB);
                let advanced = page(&app, id, TEXT_ADVANCED);
                let layout = page(&app, id, LAYOUT_TAB);
                let contains = |scene: &Scene, key| scene.text.iter().any(|(_, s, _)| s == crate::i18n::text(key));
                for key in ["ui-corner-radius", "ui-edge-snapping", "ui-header-divider"] {
                    assert!(!contains(&layout, key));
                }
                for key in ["ui-text-shadow", "ui-text-contrast-backing"] {
                    assert!(contains(&global, key) && contains(&advanced, key));
                    assert!(!contains(&theme, key) && !contains(&layout, key));
                }
                for key in ["ui-menu-appearance",
                    "ui-text-shadow-style", "ui-text-shadow-style-description"] {
                    assert!(contains(&global, key));
                    assert!(!contains(&theme, key) && !contains(&advanced, key));
                }
                for (key, enabled) in [("ui-menu-standard", false), ("ui-menu-immersive", true)] {
                    assert!(items(&global).any(|(name, action, selected)| {
                        name == crate::i18n::text(key)
                            && matches!(action, Action::Change(Event::SetImmersiveMenu(v)) if *v == enabled)
                            && selected == (interface_flags::immersive_menu() == enabled)
                    }));
                }
                assert!(items(&theme).any(|(label, a, _)| label == crate::i18n::text("ui-advanced-options")
                    && matches!(a, Action::Page(TEXT_ADVANCED))));
                assert!(items(&advanced).any(|(_, a, _)| matches!(a, Action::Page(THEME_TAB))));
                for mode in [AdaptiveText::Off, AdaptiveText::Panel, AdaptiveText::Local] {
                    assert!(items(&global).any(|(_, a, _)| matches!(*a,
                        Action::Change(Event::SetTextColor(PanelText::Auto, Some(v))) if v == mode)));
                    assert!(items(&theme).any(|(_, a, _)| matches!(*a,
                        Action::Change(Event::PanelOptions(target, PanelOption::Text(Some((PanelText::Auto, v)))))
                        if target == id && v == mode)));
                }
                for mode in [TextShadow::Auto, TextShadow::On, TextShadow::Off] {
                    assert!(items(&advanced).any(|(_, a, _)| matches!(*a,
                        Action::Change(Event::PanelOptions(target, PanelOption::TextShadow(Some(v))))
                        if target == id && v == mode)));
                }
                for style in [TextShadowStyle::Windows, TextShadowStyle::Soft] {
                    assert!(items(&global).any(|(_, a, _)| matches!(*a,
                        Action::Change(Event::SetTextShadowStyle(v)) if v == style)));
                }
            });
        }
    }

    #[test]
    fn each_tab_builds_navigation_and_panel_controls() {
        let _apartment = crate::pane::test_support::apartment();
        let app = crate::pane::tests::test_state();
        let target = app.workspace.panels()[0].id();
        for tab in 0..TABS.len() {
            let mut scroll = 0.0;
            let scene = build_scene(&app, target, (DEFAULT_WIDTH as f32, DEFAULT_HEIGHT as f32), false, tab, &mut scroll, None)
                .expect("panel settings scene");
            assert!(scene.viewport.is_some());
            let headings: Vec<_> = scene.text[scene.navigation_text.clone()].iter()
                .map(|(_, text, _)| text.as_str()).collect();
            assert_eq!(headings, [crate::i18n::text("settings-nav-basics"), crate::i18n::text("ui-appearance")]);
            assert!(scene.controls.iter().any(|c| matches!(c.action, Action::Page(i) if i == tab && c.selected)));
            assert!(scene.controls.iter().any(|c| !matches!(c.kind, ControlKind::Navigation(_))));
        }
    }
}
