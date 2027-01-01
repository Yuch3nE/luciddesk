//! Modeless per-panel settings using the main settings window frame and controls.
use luciddesk_ui::control_style as icon;
use super::*;
use crate::pane::window::common;
use luciddesk_core::PaneOptions;
use std::time::Instant;
#[cfg(test)]
use std::time::Duration;
use windows_sys::Win32::{Foundation::HWND, UI::Controls::WM_MOUSELEAVE};

const LAYOUT_TAB: usize = 1;
const THEME_TAB: usize = 2;
const TEXT_TAB: usize = 3;
const TABS: [(&str, &str); 4] = [
    ("panel-general", icon::SETTINGS_ICON),
    ("ui-panel-layout", icon::LAYOUT_ICON),
    ("ui-theme-materials", icon::THEME_ICON),
    ("panel-title-text", icon::FONT_ICON),
];
const COLORS: usize = TABS.len();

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
    let mut labels = LabelMotion::default();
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
                || (msg == WM_KEYDOWN && wp == VK_ESCAPE as usize && tab == COLORS)
                || matches!(msg, WM_SIZE | WM_DPICHANGED | crate::i18n::CHANGED);
            if interrupted || matches!(msg, WM_ACTIVATE | WM_MOUSEWHEEL | WM_LBUTTONDOWN) {
                labels = LabelMotion::default();
            } else if msg == WM_MOUSELEAVE {
                labels.hover = None;
            }
            if interrupted && msg != WM_CLOSE {
                scroll_drag.cancel(hwnd);
                if let Some(held) = press.take() {
                    input::release_capture(hwnd);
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
                                        crate::i18n::text("ui-invalid-hex-color").into());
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
            if msg == WM_KEYDOWN && wp == VK_ESCAPE as usize && tab == COLORS {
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
                .is_some_and(|panel| panel.show_background() && matches!(panel.backdrop(), Backdrop::Solid { .. }))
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
            let mut before_focus = None;
            let mut finish_preview = false;
            match msg {
                SELECT_SETTING => {
                    activate = controls::receive_setting_action(
                        hwnd, &action_receiver, state.try_borrow_mut().is_ok(), retry_setting,
                    );
                    if activate.is_none() || !is_current(&state.borrow(), hwnd, target) {
                        return Some(0);
                    }
                    // Only deferred dropdown selections arrive without an input scene.
                    if focus.is_some() {
                        let app = state.borrow();
                        before_focus = reveal_motions.sample_scope(|| {
                            build_scene(&app, target, (w, h), maximized, tab, &mut scroll.offset, None)
                        });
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
                        let key_focus = if keyboard_focus { focus } else { None };
                        let panning = labels.frame(&mut scene, key_focus, now, enabled);
                        let toggling = toggle_motion.frame(&scene, now, enabled);
                        let (motion, playing) = interface_motion.frame(&scene, motions::MotionInput {
                            owner: hwnd,
                            hover,
                            pressed: press.as_ref().map(|p| p.index),
                            scrollbar: scroll_drag.active().or(scroll_hover),
                            now,
                            enabled,
                        });
                        timer.sync(hwnd, panning || toggling || playing || reveal_motions.is_playing() || (scroll_playing && (scroll.offset - scroll.target).abs() > 0.01));
                        host.paint(hwnd, SettingsFrame {
                            scene: &scene, bounds, scale, dark, material: scene.material,
                            hover, focus: key_focus,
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
                            labels = LabelMotion::default();
                            if let Some(control) = focus.and_then(|i| scene.controls.get(i))
                                && !scene.fixed_control(control)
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
                            if let Some(value) = current?.action.slider_step(key) {
                                let event = slider_event(&state.borrow(), target, &value)?;
                                if slider_changed(&state.borrow(), target, &event) {
                                    activate = Some(Action::Change(event));
                                }
                            } else if !keyboard_focus || animations_enabled() || !labels.step(&scene, focus?, key) {
                                return None;
                            }
                        }
                        _ => return None,
                    }
                    if activate.is_some() { before_focus = Some(scene); }
                    common::invalidate(hwnd);
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSELEAVE => {
                    if msg == WM_MOUSELEAVE {
                        hover = None;
                        if press.as_ref().is_some_and(|held| held.preview.is_none()) {
                            press = None;
                            input::release_capture(hwnd);
                        }
                        scroll_hover = None;
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    let point = common::point(lp);
                    let x = point.x as f32 / scale;
                    let y = point.y as f32 / scale;
                    if msg == WM_MOUSEMOVE {
                        input::track_leave(hwnd);
                    }
                    let scene = {
                        let app = state.borrow();
                        reveal_motions.sample_scope(|| {
                            build_scene(&app, target, (w, h), maximized, tab, &mut scroll.offset, press.as_ref().and_then(|p| p.preview.as_ref()))
                        })
                    };
                    let Some(scene) = scene else { return Some(0); };
                    scroll_max = scene.scroll_max;
                    let bars = scene.scrollbars();
                    scroll_hover = input::scrollbar_at(&bars, x, y);
                    if let Some((_, offset)) = scroll_drag.pointer(hwnd, &bars, msg, scroll_hover, y) {
                        scroll.jump(offset);
                        hover = None;
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    let hit = scene.hit_test(x, y, |_| true);
                    let mut label_hover = None;
                    if msg == WM_MOUSEMOVE && press.is_none() {
                        let label = scene.scroll_label_at(x, y, hit);
                        label_hover = label.map(|(owner, _, _)| owner);
                        let tip = scene.description_tip(x, y).or_else(|| {
                            let (_, bounds, text) = label?;
                            (!animations_enabled()).then_some((bounds, text))
                        });
                        hover_tip.update(hwnd, scale, tip);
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
                        input::release_capture(hwnd);
                        if let Some(held) = held {
                            let valid = scene.controls.get(held.index)
                                .filter(|c| c.enabled && c.id() == held.id);
                            if let Some(event) = held.preview {
                                if valid.is_some() && slider_changed(&state.borrow(), target, &event) {
                                    activate = Some(Action::Change(event));
                                }
                                finish_preview = true;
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
                    if activate.is_some() { before_focus = Some(scene); }
                    if msg != WM_MOUSEMOVE || hover != hit || labels.hover != label_hover || press.is_some() {
                        labels.hover = label_hover;
                        hover = hit;
                        common::invalidate(hwnd);
                    }
                }
                _ => return None,
            }
            if let Some(action) = activate {
                labels = LabelMotion::default();
                let mut track_focus = false;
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
                    Action::Page(page) if page <= COLORS => {
                        if tab != page { toggle_motion.clear(); }
                        if tab >= COLORS || page >= COLORS { focus = None; }
                        tab = page;
                        scroll.jump(0.0);
                        hover = None;
                    }
                    Action::StyleInput(percentage) => style_input = Some((percentage, String::new())),
                    Action::ColorPreset(_) | Action::SolidReset | Action::StrengthReset => {
                        let event = material_action(&state.borrow(), target, &action);
                        if let Some(event) = event {
                            dispatch(&state, target, event);
                            track_focus = true;
                        }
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
                        track_focus = true;
                        hover = None;
                    }
                    _ => {}
                }
                if track_focus
                    && let (Some(before), Some(index)) = (before_focus, focus)
                    && let Ok(app) = state.try_borrow()
                    && let Some(after) = reveal_motions.sample_scope(|| {
                        build_scene(&app, target, (w, h), maximized, tab, &mut scroll.offset, None)
                    })
                {
                    focus = after.general_focus(&before, index);
                }
                common::invalidate(hwnd);
            }
            if finish_preview { restore_preview(&state, target); }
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

#[derive(Default)]
struct LabelMotion {
    hover: Option<usize>,
    active: Option<(usize, Instant)>,
    manual_offset: f32,
}

impl LabelMotion {
    fn step(&mut self, scene: &Scene, control: usize, key: u16) -> bool {
        let Some(label) = scene.scroll_labels.iter().find(|l| l.control == control) else {
            return false;
        };
        // Overlap adjacent views so words cut by the clip can still be read.
        let step = (label.width - label.travel) * 0.75;
        self.manual_offset = match key {
            VK_LEFT => (self.manual_offset - step).max(0.0),
            VK_RIGHT => (self.manual_offset + step).min(label.travel),
            VK_HOME => 0.0,
            VK_END => label.travel,
            _ => return false,
        };
        true
    }

    fn frame(&mut self, scene: &mut Scene, focus: Option<usize>, now: Instant, enabled: bool) -> bool {
        for label in &mut scene.scroll_labels { label.offset = 0.0; }
        let target = if enabled { self.hover.or(focus) } else { focus };
        let Some(label) = scene.scroll_labels.iter_mut().find(|l| Some(l.control) == target) else {
            self.active = None;
            return false;
        };
        if !enabled {
            self.active = None;
            label.offset = self.manual_offset.min(label.travel);
            return false;
        }
        let start = match self.active {
            Some((id, start)) if id == label.control => start,
            _ => {
                self.active = Some((label.control, now));
                now
            }
        };
        // Pause on the beginning, then pan once at a constant speed in DIPs per second.
        let elapsed = (now.saturating_duration_since(start).as_secs_f32() - 0.5).max(0.0);
        label.offset = (elapsed * 40.0).min(label.travel);
        label.offset < label.travel
    }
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
    let selected = if tab == COLORS { THEME_TAB } else { tab };
    let entries: Vec<_> = TABS.iter().enumerate()
        .filter(|(index, _)| *index != LAYOUT_TAB || !panel.is_search())
        .map(|(index, &(key, icon))| layout::Navigation {
            action: Action::Page(index),
            label: crate::i18n::text(if index == TEXT_TAB && panel.is_search() { "ui-text-readability" } else { key }).into(),
            icon,
            section: match index {
                0 => Some(crate::i18n::text("settings-nav-panel")),
                THEME_TAB => Some(crate::i18n::text("ui-appearance")),
                _ => None,
            },
        }).collect();
    let reset = crate::i18n::text("ui-reset-panel-settings");
    // Only page names size the sidebar. The pinned action scrolls inside its own label.
    let content_x = Tokens::navigation_width(entries.iter().map(|e| (e.label.as_str(), e.section)));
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
    let label_width = nav_width - NavigationItem::SIDEBAR_LABEL_INSET - NavigationItem::END_INSET;
    s.scroll_label(None, components::text_width(reset, Style::TEXT_SIZE), label_width);
    s.control(
        ControlKind::Navigation(icon::RESET_ICON),
        Rect::from_xywh(Tokens::NAV_LEFT, reset_y, nav_width, NavigationItem::HEIGHT),
        reset,
        Action::Change(Event::PanelResetSettings(target)),
        false,
    );
    s.page_title(width, match tab {
        COLORS => crate::i18n::text("ui-colors"),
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
        TEXT_TAB => layout::panel_text(
            &mut SettingsForm::panel(&mut s, width), options, panel, app.workspace.tab_group(target).is_some(),
        ),
        THEME_TAB => layout::theme_materials(
            &mut s, width, (panel.theme(), backdrop), options, !windows_before_11(), layout::ThemeTarget::Panel(panel),
        ),
        LAYOUT_TAB => layout_tab(&mut SettingsForm::panel(&mut s, width), app, panel, options),
        _ => general_tab(&mut SettingsForm::panel(&mut s, width), app, panel),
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
    form.group(|form| {
        form.button_enabled(
            text(if grouped { "panel-tab-name" } else { "panel-name" }),
            panel.title(), text("ui-rename-panel"), Action::Change(Event::RenameTitle), !panel.locked(),
        );
        if panel.is_search() {
            layout::shortcut_arrows(form, Some(panel));
        }
        if let Some(root) = panel.folder() {
            let current = app.folders.get(&target).map_or(root, |source| source.path.as_path());
            let open = (text("ui-open"), Action::Change(Event::OpenFolder));
            let change = (text("ui-change-folder"), Action::Change(Event::ChangeFolder));
            if root == current {
                form.actions(text("panel-current-folder"), &root.to_string_lossy(), vec![open, change]);
            } else {
                form.button(text("panel-current-folder"), &current.to_string_lossy(), open.0, open.1);
                form.button(text("panel-folder-root"), &root.to_string_lossy(), change.0, change.1);
            }
        }
    });
    form.section(text(if grouped { "panel-window-shared" } else { "panel-window-behavior" }));
    form.group(|form| {
        form.toggle(text("ui-lock-panel"), "", panel.locked(), Action::Change(Event::SetLocked(!panel.locked())));
        form.toggle(text("ui-always-on-top"), "", panel.always_on_top(),
            Action::Change(Event::SetTopmost(!panel.always_on_top())));
        let auto = panel.auto_hide();
        let hint = if auto { text("panel-auto-collapse-hint") } else { "" };
        form.toggle(text("ui-auto-collapse"), hint, auto, Action::Change(Event::SetAutoHide(!auto)));
        // Auto-collapse always restores on hover, independently of the manual preference.
        if !auto {
            let local = panel.auto_hide_hover();
            let effective = interface_flags::panel_auto_hide_hover(local);
            form.global_state(local.is_none(), Event::PanelAutoHideHover(target, None));
            form.toggle(
                text("ui-hover-restore"),
                text("panel-manual-hover-hint"),
                effective,
                Action::Change(Event::PanelAutoHideHover(target, Some(!effective))),
            );
        }
    });
}

fn layout_tab(form: &mut SettingsForm<'_>, app: &PaneApp, panel: &Panel, options: PaneOptions) {
    use crate::i18n::text;
    let target = panel.id();
    let folder = panel.folder().is_some();
    form.section(text(if folder { "panel-view-sorting-section" } else { "panel-view-defaults-section" }));
    form.group(|form| {
        if folder {
            layout::folder_navigation(form, folder::EntryMode::for_panel(app, panel).unwrap_or_default(), Some(panel));
        }
        let current = ViewMode::current(panel.list_view(), panel.icon_display());
        let mut modes = ViewMode::CHOICES.into_iter().map(|(_, label, mode)| {
            (text(label), Action::Change(Event::SetViewMode(mode)), mode == current)
        }).collect();
        form.add_global_choice(&mut modes, Event::PanelInheritView(target), panel.view_inheritance().mode);
        form.dropdown(text("ui-view"), "", modes);
        if !panel.list_view() {
            icon_layout(form, panel, options.grid_scale);
        }
        layout::shortcut_arrows(form, Some(panel));
    });
    if folder {
        folder_columns_and_sort(form, app, panel);
    } else if panel.supports_tabs() {
        form.section(text("ui-tabs"));
        form.group(|form| layout::tab_layout(form, Some(panel)));
    }
}

fn icon_layout(form: &mut SettingsForm<'_>, panel: &Panel, scale: f32) {
    let target = panel.id();
    if panel.supports_tabs() {
        layout::arrangement(form, layout_defaults::Mode::current(panel), Some(panel));
    }
    if panel.icon_display().icon_only {
        layout::icon_size(form, Some(panel));
    } else {
        let follows = panel.pane_options().and_then(|o| o.grid_scale).is_none();
        form.global_state(follows, Event::PanelOptions(target, PanelOption::GridScale(None)));
        layout::grid_scale(form, scale, "");
    }
}

fn folder_columns_and_sort(form: &mut SettingsForm<'_>, app: &PaneApp, panel: &Panel) {
    use crate::i18n::text;
    use crate::pane::columns;
    let target = panel.id();
    let ((sort_column, descending), visible, follows) =
        if let Some(view) = app.views.iter().find(|view| view.id == target)
            && let Ok(model) = view.model.try_borrow()
        {
            (model.folder_sort, model.folder_visible_columns, model.folder_columns_inherited)
        } else {
            let p = app.store.folder_preferences(target).unwrap_or_default();
            ((p.sort_column, p.descending), p.visible_columns, p.inherit_columns)
        };
    if panel.list_view() {
        form.group(|form| {
            form.global_state(follows, Event::PanelInheritColumns(target));
            layout::folder_columns(form, visible, "", |column| {
                Action::Change(Event::ToggleFolderColumn(columns::index(column)))
            });
        });
    }
    form.group(|form| {
        form.dropdown(text("ui-sort-by"), "", columns::ORDER.into_iter().map(|column| {
            let index = columns::index(column);
            (columns::label(column), Action::Change(Event::SortFolder(index)), sort_column == index)
        }).collect());
        form.choices(text("panel-sort-direction"), "", [
            ("panel-sort-ascending", false), ("panel-sort-descending", true),
        ].into_iter().map(|(label, value)| (
            text(label), Action::Change(Event::SetFolderSortDirection(value)), descending == value,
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
    use luciddesk_core::IconSize;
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

    fn has_title_pill(scene: &Scene, title: &str, expected: &str) -> bool {
        let Some((title_bounds, _, _)) = scene.text.iter().find(|(_, label, style)| {
            *style == 1 && label == title
        }) else {
            return false;
        };
        scene.text.iter().any(|(b, label, token)| {
            *token == Tokens::NEUTRAL_BADGE
                && label == expected
                && ((b.top - title_bounds.top).abs() < 4.0
                    || (b.top >= title_bounds.bottom && b.top - title_bounds.bottom <= 8.0))
        })
    }

    fn has_title_follow_pill(scene: &Scene, title: &str) -> bool {
        has_title_pill(scene, title, crate::i18n::text("ui-follow-global"))
    }

    fn has_reset_pill(scene: &Scene, matches: impl Fn(&Action) -> bool) -> bool {
        scene.controls.iter().any(|c| {
            matches!(c.kind, ControlKind::ResetPill)
                && c.label == crate::i18n::text("ui-follow-global")
                && matches(&c.action)
        })
    }

    fn check_menu(app: &PaneApp, id: PanelId) {
        let model = app.views.iter().find(|v| v.id == id).unwrap().model.borrow();
        let entries = menu::pane_entries(&model, app.workspace.panel(id).unwrap().always_on_top(), None);
        let general = page(app, id, 0);
        let layout = page(app, id, LAYOUT_TAB);
        for entry in entries.iter().chain(entries.iter().flat_map(|item| &item.children)) {
            if !matches!(entry.id, 7 | 10 | 12 | 25 | 26 | 31..=33 | 54 | 55 | 60..=63 | 70..=73) {
                continue;
            }
            if matches!(entry.id, 60..=63) && app.workspace.panel(id).unwrap().folder().is_none() {
                continue;
            }
            if matches!(entry.id, 54 | 55) {
                use layout_defaults::Mode;
                let panel = app.workspace.panel(id).unwrap();
                let selected = items(&layout).find_map(|(_, action, selected)| match action {
                    Action::Change(Event::PanelArrangement(_, mode)) if selected => Some(*mode),
                    _ => None,
                }).expect("one arrangement must be selected");
                assert_eq!(selected.is_none(), panel.view_inheritance().arrangement);
                let mode = selected.unwrap_or_else(|| Mode::current(panel));
                let checked = if entry.id == 54 { mode == Mode::Compact } else { mode != Mode::Free };
                assert_eq!(checked, !entry.icon.is_empty(), "{}", entry.label);
                continue;
            }
            let scene = if entry.id < 20 { &general } else { &layout };
            let (label, _, selected) = items(scene).find(|&(label, action, _)| match entry.id {
                7 => matches!(action, Action::Change(Event::SetAutoHide(_))),
                10 => matches!(action, Action::Change(Event::SetLocked(_))),
                12 => matches!(action, Action::Change(Event::SetTopmost(_))),
                31..=33 => matches!(*action, Action::Change(Event::ToggleFolderColumn(column))
                    if i32::from(column) == entry.id - 30),
                60..=63 => matches!(*action, Action::Change(Event::SortFolder(column))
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
                let title = crate::i18n::text(if matches!(entry.id, 25 | 26 | 70) {
                    "ui-view"
                } else {
                    "icon-size-title"
                });
                has_title_pill(scene, title, label)
            } else {
                selected
            };
            assert_eq!(checked, !entry.icon.is_empty(), "{}", entry.label);
        }
    }

    #[test]
    fn inherited_dropdown_shows_follow_global_in_combo_and_effective_value_in_title_pill() {
        let _sta = crate::pane::test_support::apartment();
        let follow = crate::i18n::text("ui-follow-global");
        let value = "An unusually long inherited display option";
        for width in [260.0, 800.0] {
            let mut scene = Scene::empty(Backdrop::Mica, 24.0, 0.0);
            let mut form = SettingsForm::panel(&mut scene, width);
            let mut choices = vec![(value, Action::Page(1), true)];
            form.add_global_choice(&mut choices, Event::PanelInheritView(PanelId::new(1)), true);
            form.dropdown("View", "", choices);
            form.dropdown("Sort", "", vec![("Name", Action::Page(2), true)]);
            let combo = &scene.controls[0];
            let Action::Dropdown(items) = &combo.action else { unreachable!() };
            assert!(items[0].2 && !items[1].2);
            assert_eq!(combo.label, follow);
            assert!(has_title_pill(&scene, "View", value));
            assert_eq!(scene.controls[1].label, "Name");
            assert_eq!(scene.text.iter().filter(|(_, _, token)| *token == Tokens::NEUTRAL_BADGE).count(), 1);
            let (bounds, _, _) = scene.text.iter().find(|(_, label, token)| {
                *token == Tokens::NEUTRAL_BADGE && label == value
            }).unwrap();
            assert!(bounds.right <= scene.cards[0].right - Tokens::INSET);
            if width < 300.0 {
                assert!(bounds.bottom < combo.bounds.top);
            }
        }
    }

    #[test]
    fn tab_controls_match_global_segments_and_distinguish_inheritance() {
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
            for c in &scene.controls {
                match &c.action {
                    Action::Change(Event::PanelTabStyle(target, value)) if *target == id => {
                        assert!(matches!(c.kind, ControlKind::Segment));
                        assert_eq!(c.label == follow, value.is_none());
                        if c.selected { styles.push(*value); }
                    }
                    Action::Change(Event::PanelTabLeftAligned(target, value)) if *target == id => {
                        assert!(matches!(c.kind, ControlKind::Segment));
                        assert_eq!(c.label == follow, value.is_none());
                        if c.selected { alignments.push(*value); }
                    }
                    _ => {}
                }
            }
            assert_eq!(styles, [style]);
            assert_eq!(alignments, [left]);
            let global_style = crate::i18n::text(match interface_flags::tab_style() {
                PanelTabStyle::Tab => "ui-tab-style-tab",
                PanelTabStyle::Button => "ui-tab-style-button",
            });
            let global_align = crate::i18n::text(if interface_flags::TAB_LEFT_ALIGNED.get() {
                "ui-tab-alignment-left"
            } else {
                "ui-tab-alignment-fill"
            });
            assert_eq!(has_title_pill(&scene, crate::i18n::text("ui-tab-style"), global_style), style.is_none());
            assert_eq!(has_title_pill(&scene, crate::i18n::text("ui-tab-alignment"), global_align), left.is_none());
        }
    }

    #[test]
    fn panel_toggles_can_be_pinned_to_the_global_value_and_reset() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        let hover = interface_flags::AUTO_HIDE_HOVER.get();
        let arrows = interface_flags::SHORTCUT_ARROWS.get();
        let bold = interface_flags::title_bold(false).get();
        let divider = interface_flags::HEADER_DIVIDER.get();

        // Toggle settings use ControlKind::Toggle with [Use global] <-> [ResetPill].
        for (tab, title, reset_matches, toggle_matches) in [
            (
                0,
                "ui-hover-restore",
                (|a: &Action| matches!(a, Action::Change(Event::PanelAutoHideHover(_, None)))) as fn(&Action) -> bool,
                (|a: &Action| matches!(a, Action::Change(Event::PanelAutoHideHover(_, Some(_))))) as fn(&Action) -> bool,
            ),
            (
                LAYOUT_TAB,
                "shortcut-arrows-title",
                |a| matches!(a, Action::Change(Event::PanelOptions(_, PanelOption::ShortcutArrows(None)))),
                |a| matches!(a, Action::Change(Event::PanelOptions(_, PanelOption::ShortcutArrows(Some(_))))),
            ),
            (
                TEXT_TAB,
                "pane-title-bold",
                |a| matches!(a, Action::Change(Event::PanelOptions(_, PanelOption::TitleBold(None)))),
                |a| matches!(a, Action::Change(Event::PanelOptions(_, PanelOption::TitleBold(Some(_))))),
            ),
            (
                TEXT_TAB,
                "ui-header-divider",
                |a| matches!(a, Action::Change(Event::PanelOptions(_, PanelOption::HeaderDivider(None)))),
                |a| matches!(a, Action::Change(Event::PanelOptions(_, PanelOption::HeaderDivider(Some(_))))),
            ),
            (
                THEME_TAB,
                "ui-show-border",
                |a| matches!(a, Action::Change(Event::PanelOptions(_, PanelOption::Border(None)))),
                |a| matches!(a, Action::Change(Event::PanelOptions(_, PanelOption::Border(Some(_))))),
            ),
            (
                TEXT_TAB,
                "ui-text-contrast-backing",
                |a| matches!(a, Action::Change(Event::PanelOptions(_, PanelOption::TextProtection(None)))),
                |a| matches!(a, Action::Change(Event::PanelOptions(_, PanelOption::TextProtection(Some(_))))),
            ),
        ] {
            let scene = page(&state.borrow(), id, tab);
            assert!(has_title_follow_pill(&scene, crate::i18n::text(title)), "{title}");
            assert!(!has_reset_pill(&scene, reset_matches), "{title}");
            let toggle = scene.controls.iter().find(|c| toggle_matches(&c.action)).unwrap();
            assert!(matches!(toggle.kind, ControlKind::Toggle), "{title}");
            let Action::Change(flip) = toggle.action.clone() else { unreachable!() };
            dispatch(&state, id, flip);

            let scene = page(&state.borrow(), id, tab);
            assert!(has_reset_pill(&scene, reset_matches), "{title}");
            let toggle = scene.controls.iter().find(|c| toggle_matches(&c.action)).unwrap();
            let Action::Change(flip_back) = toggle.action.clone() else { unreachable!() };
            dispatch(&state, id, flip_back);

            let scene = page(&state.borrow(), id, tab);
            assert!(has_reset_pill(&scene, reset_matches), "{title}");
            let reset = scene.controls.iter().position(|c| {
                matches!(c.kind, ControlKind::ResetPill) && reset_matches(&c.action)
            }).unwrap();
            assert_eq!(scene.general_focus(&scene, reset), Some(reset), "{title}");
            let Action::Change(reset_event) = scene.controls[reset].action.clone() else { unreachable!() };
            dispatch(&state, id, reset_event);
            let restored = page(&state.borrow(), id, tab);
            let focus = restored.general_focus(&scene, reset).unwrap();
            assert!(toggle_matches(&restored.controls[focus].action), "{title}");
            assert!(has_title_follow_pill(&restored, crate::i18n::text(title)), "{title}");
            // Leave pinned to the global value for the final save check below.
            let toggle = &restored.controls[focus];
            let Action::Change(flip) = toggle.action.clone() else { unreachable!() };
            dispatch(&state, id, flip);
            let scene = page(&state.borrow(), id, tab);
            let toggle = scene.controls.iter().find(|c| toggle_matches(&c.action)).unwrap();
            let Action::Change(flip_back) = toggle.action.clone() else { unreachable!() };
            dispatch(&state, id, flip_back);
        }

        let saved = state.borrow().store.load_workspace().unwrap();
        let panel = saved.panel(id).unwrap();
        assert_eq!(panel.auto_hide_hover(), Some(hover));
        let options = panel.pane_options().unwrap();
        assert_eq!(options.border, Some(true));
        assert_eq!(options.display.shortcut_arrows, Some(arrows));
        assert_eq!(options.display.title_bold, Some(bold));
        assert_eq!(options.display.header_divider, Some(divider));
        assert_eq!(options.text_protection, Some(false));
    }

    #[test]
    fn panel_segments_and_dropdowns_can_be_pinned_to_the_global_value_and_reset() {
        use luciddesk_core::{AdaptiveText, PanelText, TextShadow, TextShadowStyle};
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        let follow = crate::i18n::text("ui-follow-global");

        // Segmented settings select "Use global" and show the effective global value in the title pill.
        for (title, key, matches_setting) in [
            (
                "ui-text-shadow",
                "ui-automatic",
                (|a: &Action| matches!(a, Action::Change(Event::PanelOptions(_, PanelOption::TextShadow(_))))) as fn(&Action) -> bool,
            ),
            (
                "ui-text-shadow-style",
                "ui-text-shadow-style-windows",
                |a| matches!(a, Action::Change(Event::PanelOptions(_, PanelOption::TextShadowStyle(_)))),
            ),
        ] {
            let value = crate::i18n::text(key);
            for (selected, next) in [(follow, value), (value, follow), (follow, value)] {
                let scene = page(&state.borrow(), id, TEXT_TAB);
                let segs: Vec<_> = scene.controls.iter()
                    .filter(|c| matches!(c.kind, ControlKind::Segment) && matches_setting(&c.action))
                    .collect();
                let checked: Vec<_> = segs.iter().filter(|c| c.selected).map(|c| c.label.as_str()).collect();
                assert_eq!(checked, [selected], "{title}");
                assert_eq!(has_title_pill(&scene, crate::i18n::text(title), value), selected == follow, "{title}");
                let Action::Change(event) = segs.into_iter().find(|c| c.label == next).unwrap().action.clone()
                    else { unreachable!() };
                dispatch(&state, id, event);
            }
        }

        // Dropdown settings select "Use global" in the combo and show the effective global value in the title pill.
        let value = crate::i18n::text("ui-panel-text-adaptive-panel");
        let is_text = |a: &Action| matches!(a, Action::Change(Event::PanelOptions(_, PanelOption::Text(_))));
        for (selected, next) in [(follow, value), (value, follow), (follow, value)] {
            let scene = page(&state.borrow(), id, TEXT_TAB);
            let choices = items(&scene).filter(|(_, a, _)| is_text(a)).collect::<Vec<_>>();
            let checked = choices.iter().filter(|c| c.2).map(|c| c.0).collect::<Vec<_>>();
            assert_eq!(checked, [selected]);
            let combo = scene.controls.iter().find(|c| matches!(&c.action,
                Action::Dropdown(opts) if opts.iter().any(|(_, a, _)| is_text(a))
            )).unwrap();
            assert_eq!(combo.label, selected);
            assert_eq!(has_title_pill(&scene, crate::i18n::text("ui-panel-text"), value), selected == follow);
            let (_, Action::Change(event), _) = choices.into_iter().find(|c| c.0 == next).unwrap()
                else { unreachable!() };
            dispatch(&state, id, event.clone());
        }

        let saved = state.borrow().store.load_workspace().unwrap();
        let options = saved.panel(id).unwrap().pane_options().unwrap();
        assert_eq!(options.display.text_shadow_style, Some(TextShadowStyle::Windows));
        assert_eq!(options.text, Some(PanelText::Auto));
        assert_eq!(options.adaptive_text, Some(AdaptiveText::Panel));
        assert_eq!(options.text_shadow, Some(TextShadow::Auto));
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
            let layout = page(&state.borrow(), id, LAYOUT_TAB);
            let event = items(&layout).find_map(|(_, action, _)| match action {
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
        click(|e| matches!(e, Event::PanelArrangement(_, Some(layout_defaults::Mode::Free))));
        events::view_defaults::arrangement(&mut state.borrow_mut(), layout_defaults::Mode::Grid).unwrap();
        let saved = state.borrow().store.load_workspace().unwrap();
        let p = saved.panel(id).unwrap();
        assert!(p.free_layout());
        assert!(!p.view_inheritance().mode && p.view_inheritance().icon_size && !p.view_inheritance().arrangement);
        click(|e| matches!(e, Event::PanelArrangement(_, None)));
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
        let scene = page(&state.borrow(), id, LAYOUT_TAB);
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
    fn reduced_motion_keyboard_can_read_the_middle_of_a_long_label() {
        let _sta = crate::pane::test_support::apartment();
        let mut scene = Scene::empty(Backdrop::Mica, 244.0, 0.0);
        let mut form = SettingsForm::panel(&mut scene, 800.0);
        form.combo("Text", &"Long description ".repeat(40), "Auto", Action::Page(0));
        form.combo("Mode", "Short", "Auto", Action::Page(1));
        let label = scene.scroll_labels[0];
        let visible = label.width - label.travel;
        assert!(label.travel > visible * 2.0);
        let mut motion = LabelMotion::default();
        let now = Instant::now();
        let mut read = |key| {
            assert!(motion.step(&scene, label.control, key));
            assert!(!motion.frame(&mut scene, Some(label.control), now, false));
            scene.scroll_labels[0].offset
        };
        let first = read(VK_RIGHT);
        assert!(first > 0.0 && first < visible);
        let second = read(VK_RIGHT);
        assert!(second > first && second < first + visible);
        assert_eq!(read(VK_END), label.travel);
        assert_eq!(read(VK_RIGHT), label.travel);
        assert!(read(VK_LEFT) < label.travel);
        assert_eq!(read(VK_HOME), 0.0);
        assert_eq!(read(VK_LEFT), 0.0);
        assert!(!motion.step(&scene, 1, VK_RIGHT));
    }

    #[test]
    fn panel_long_labels_scroll_only_inside_their_text_bounds() {
        let _sta = crate::pane::test_support::apartment();
        let device = crate::pane::native_graphics::GpuDevice::new_warp().unwrap();
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        let panel = app.workspace.panel_mut(id).unwrap();
        panel.set_folder(Some(r"C:\Users\Public\Documents".into()));
        panel.set_auto_hide(false);
        let now = Instant::now();
        let mut covered = [false; 2];
        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                let painter = Painter::new().unwrap();
                for tab in [0, TEXT_TAB] {
                    let mut scene = build_scene(&app, id, (800.0, 560.0), false, tab, &mut 0.0, None).unwrap();
                    for scale in [1.0, 1.5, 2.0] {
                        let width = (800.0 * scale) as u32;
                        let bitmap = crate::pane::canvas::Offscreen::new(&device, width, (560.0 * scale) as u32).unwrap();
                        let render = |s: &Scene| {
                            painter.paint(&bitmap.target, s, 800.0, 560.0, scale, false, false, None, None,
                                &std::collections::HashMap::new()).unwrap();
                            bitmap.pixels().unwrap()
                        };
                        let before = render(&scene);
                        for label in scene.scroll_labels.clone() {
                            let control = &scene.controls[label.control];
                            let mut clip = control.bounds;
                            if let Some(i) = label.text {
                                assert!(matches!(control.kind, ControlKind::Toggle | ControlKind::Combo));
                                clip = scene.text[i].0;
                                assert!(clip.right < control.bounds.left || clip.bottom < control.bounds.top);
                            } else {
                                assert!(matches!(control.action, Action::Change(Event::PanelResetSettings(_))));
                                clip.left += NavigationItem::SIDEBAR_LABEL_INSET;
                                clip.right -= NavigationItem::END_INSET;
                            }
                            covered[usize::from(label.text.is_some())] = true;
                            let (x, y) = (clip.left + 1.0, clip.top + 1.0);
                            let hit = scene.hit_test(x, y, |_| true);
                            let mut motion = LabelMotion {
                                hover: scene.scroll_label_at(x, y, hit).map(|(owner, _, _)| owner),
                                ..Default::default()
                            };
                            assert_eq!(motion.hover, Some(label.control));
                            assert!(motion.frame(&mut scene, None, now, true));
                            assert!(scene.scroll_labels.iter().all(|l| l.offset == 0.0));
                            motion.hover = None;
                            let focus = Some(label.control);
                            assert!(motion.frame(&mut scene, focus, now + Duration::from_millis(510), true));
                            assert!(scene.scroll_labels.iter().any(|l| l.offset > 0.0 && l.offset < l.travel));
                            assert!(!motion.frame(&mut scene, focus, now + Duration::from_secs(60), true));
                            assert!(scene.scroll_labels.iter().any(|l| l.offset == l.travel));
                            let after = render(&scene);
                            let mut changed = false;
                            for (i, (a, b)) in before.chunks_exact(4).zip(after.chunks_exact(4)).enumerate() {
                                if a == b { continue; }
                                let x = (i % width as usize) as f32;
                                let y = (i / width as usize) as f32;
                                assert!(x >= (clip.left * scale).floor() && x < (clip.right * scale).ceil()
                                    && y >= (clip.top * scale).floor() && y < (clip.bottom * scale).ceil(),
                                    "{} at {scale}x: ({x}, {y})", crate::i18n::language());
                                changed = true;
                            }
                            assert!(changed);
                            assert!(!motion.frame(&mut scene, None, now, true));
                            assert!(scene.scroll_labels.iter().all(|l| l.offset == 0.0));
                            assert!(!motion.frame(&mut scene, focus, now, false));
                            assert!(motion.active.is_none());
                            motion.frame(&mut scene, None, now, false);
                        }
                    }
                }
            });
        }
        assert_eq!(covered, [true, true]);
    }

    #[test]
    fn layout_offers_only_the_controls_that_apply_to_the_current_view() {
        use crate::i18n::{text, with_locale};
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        for locale in 0..7 {
            with_locale(locale, || {
                for (_, _, mode) in ViewMode::CHOICES {
                    let panel = app.workspace.panel_mut(id).unwrap();
                    let list = mode == ViewMode::List;
                    let pure = mode == ViewMode::Icons { icon_only: true };
                    panel.inherit_view(list, pure);
                    let layout = build_scene(
                        &app, id, (800.0, 560.0), false, LAYOUT_TAB, &mut 0.0, None,
                    ).unwrap();
                    assert!(layout.scroll_max <= 0.0, "default layout should fit in {}", crate::i18n::language());
                    let count = |predicate: fn(&Action) -> bool| {
                        items(&layout).filter(|(_, action, _)| predicate(action)).count()
                    };
                    assert_eq!(count(|a| matches!(a, Action::Change(Event::SetViewMode(_)))), 3);
                    assert_eq!(count(|a| matches!(a, Action::GridSize(_))), usize::from(!list && !pure));
                    assert_eq!(count(|a| matches!(a, Action::Change(Event::SetPanelIconSize(..)))), if pure { 3 } else { 0 });
                    assert_eq!(count(|a| matches!(a, Action::Change(Event::PanelArrangement(..)))), if list { 0 } else { 4 });
                    if !list {
                        assert!(has_title_pill(&layout, text("panel-arrangement"), text("panel-layout-compact")));
                        assert!(layout.controls.iter().any(|c| matches!(c.kind, ControlKind::Segment)
                            && c.selected && c.label == text("ui-follow-global")
                            && matches!(c.action, Action::Change(Event::PanelArrangement(_, None)))));
                    }
                }
            });
        }
    }

    #[test]
    fn desktop_menu_keeps_sorting_while_layout_shares_view_and_grid_state() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        create_view(&state, id).unwrap();
        for event in [
            Event::SetLocked(true), Event::SetLocked(false), Event::SetAutoHide(true),
            Event::ToggleGridAlignment, Event::ToggleFixedGrid,
            Event::SetViewMode(ViewMode::List), Event::SetViewMode(ViewMode::Icons { icon_only: true }),
            Event::SetPanelIconSize(id, IconSize::Large),
            Event::SortPaneColumn(id, 0), Event::SortPaneColumn(id, 0),
        ] {
            events::handle(&state, id, event).unwrap();
            check_menu(&state.borrow(), id);
        }
        let app = state.borrow();
        assert_eq!(app.sorting.orders.borrow().get(&id), Some(&(0, true)));
        let scene = page(&app, id, LAYOUT_TAB);
        assert!(!items(&scene).any(|(_, action, _)| matches!(action, Action::Change(
            Event::SortPaneColumn(..) | Event::SortFolder(_) | Event::SetFolderSortDirection(_)
        ))));
        let saved = app.store.load_workspace().unwrap();
        assert!(saved.panel(id).unwrap().auto_hide());
        assert_eq!(saved.panel(id).unwrap().icon_display().size, IconSize::Large);
        assert!(!saved.panel(PanelId::new(2)).unwrap().auto_hide());
    }

    #[test]
    fn general_settings_fit_the_minimum_window_in_every_language() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        app.workspace.panel_mut(id).unwrap().set_folder(Some(r"C:\Users\Public\Documents".into()));
        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                for auto in [false, true] {
                    app.workspace.panel_mut(id).unwrap().set_auto_hide(auto);
                    let scene = build_scene(&app, id, (800.0, 560.0), false, 0, &mut 0.0, None).unwrap();
                    assert_eq!(scene.scroll_max, 0.0, "{}", crate::i18n::language());
                    assert!(scene.description_tips.is_empty(), "{}", crate::i18n::language());
                }
            });
        }
    }

    #[test]
    fn folder_and_search_pages_offer_only_applicable_overrides_and_fit_all_locales() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let [folder, search] = [1, 2].map(PanelId::new);
        app.workspace.panel_mut(folder).unwrap().set_folder(Some(r"C:\Users\Public\Documents".into()));
        app.workspace.panel_mut(search).unwrap().set_search(true);
        let state = Rc::new(RefCell::new(app));
        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                let app = state.borrow();
                let fit = |id, tab| {
                    let scene = build_scene(&app, id, (800.0, 560.0), false, tab, &mut 0.0, None).unwrap();
                    assert_eq!(scene.scroll_max, 0.0, "{} {tab}", crate::i18n::language());
                    check_sidebar_groups(&scene);
                    scene
                };
                let layout = fit(folder, LAYOUT_TAB);
                let text = fit(folder, TEXT_TAB);
                let home = fit(search, 0);
                let results = fit(search, TEXT_TAB);
                for scene in [&layout, &text, &home, &results] {
                    let mut left = None;
                    for c in &scene.controls {
                        let Action::Dropdown(choices) = &c.action else { continue };
                        assert_eq!(*left.get_or_insert(c.bounds.left), c.bounds.left, "{}", crate::i18n::language());
                        let follows = choices.iter().any(|(label, _, selected)| {
                            *selected && label == crate::i18n::text("ui-follow-global")
                        });
                        if follows {
                            assert_eq!(c.label, crate::i18n::text("ui-follow-global"));
                        }
                    }
                }
                for scene in [&layout, &home] {
                    assert!(has_title_follow_pill(scene, crate::i18n::text("shortcut-arrows-title")));
                    assert!(scene.controls.iter().any(|c| matches!(c.kind, ControlKind::Toggle)
                        && matches!(c.action, Action::Change(Event::PanelOptions(_, PanelOption::ShortcutArrows(Some(_)))))));
                }
                assert!(!items(&results).any(|(_, a, _)| matches!(a,
                    Action::Change(Event::PanelOptions(_, PanelOption::TitleBold(_)
                        | PanelOption::HeaderDivider(_) | PanelOption::FolderTitleIconColor(_))))));
                assert!(has_title_follow_pill(&text, crate::i18n::text("folder-title-icon-color")));
                assert!(text.controls.iter().any(|c| matches!(c.kind, ControlKind::Toggle)
                    && matches!(c.action, Action::Change(Event::PanelOptions(_, PanelOption::FolderTitleIconColor(Some(_)))))));
                assert!(items(&layout).any(|(_, a, selected)| selected && matches!(a,
                    Action::Change(Event::PanelOptions(_, PanelOption::FolderEntryMode(None))))));
            });
        }
        let set = |tab, check: fn(&PanelOption) -> bool| {
            let scene = page(&state.borrow(), folder, tab);
            let (_, Action::Change(event), _) = items(&scene).find(|(_, action, _)| matches!(action,
                Action::Change(Event::PanelOptions(id, option)) if *id == folder && check(option))).unwrap()
                else { unreachable!() };
            dispatch(&state, folder, event.clone());
        };
        set(LAYOUT_TAB, |o| matches!(o, PanelOption::FolderEntryMode(Some(folder::EntryMode::Explorer))));
        let initial_color = interface_flags::FOLDER_TITLE_ICON_COLOR.get();
        set(TEXT_TAB, |o| matches!(o, PanelOption::FolderTitleIconColor(Some(_))));
        let saved = state.borrow().store.load_workspace().unwrap();
        let local = saved.panel(folder).unwrap().display_overrides();
        assert_eq!(local.folder_title_icon_color, Some(!initial_color));
        assert_eq!(local.open_subfolders_in_explorer, Some(true));
        assert!(saved.panel(search).unwrap().display_overrides().is_empty());
        set(LAYOUT_TAB, |o| matches!(o, PanelOption::FolderEntryMode(None)));
        set(TEXT_TAB, |o| matches!(o, PanelOption::FolderTitleIconColor(None)));
        assert!(state.borrow().store.load_workspace().unwrap().panel(folder).unwrap().pane_options().is_none());
    }

    #[test]
    fn general_folder_actions_and_list_columns_track_the_folder_menu() {
        let _sta = crate::pane::test_support::apartment();
        let root = tempfile::tempdir().unwrap();
        let id = PanelId::new(1);
        let mut app = crate::pane::tests::test_state();
        app.workspace.panel_mut(id).unwrap().set_folder(Some(root.path().into()));
        folder::ensure(&mut app, id).unwrap();
        save(&mut app).unwrap();
        let state = Rc::new(RefCell::new(app));
        create_view(&state, id).unwrap();
        let folder = page(&state.borrow(), id, 0);
        assert!(folder.controls.iter().any(|c| matches!(c.action, Action::Change(Event::OpenFolder))));
        assert!(folder.controls.iter().any(|c| matches!(c.action, Action::Change(Event::ChangeFolder))));
        assert!(folder.text.iter().any(|(_, label, _)| *label == root.path().to_string_lossy()));
        let nested = root.path().join("nested");
        state.borrow_mut().folders.get_mut(&id).unwrap().path = nested.clone();
        let subfolder = page(&state.borrow(), id, 0);
        for path in [root.path(), &nested] {
            assert!(subfolder.text.iter().any(|(_, label, _)| *label == path.to_string_lossy()));
        }
        state.borrow_mut().folders.get_mut(&id).unwrap().path = root.path().to_owned();
        events::handle(&state, id, Event::SetViewMode(ViewMode::Icons { icon_only: false })).unwrap();
        let layout = page(&state.borrow(), id, LAYOUT_TAB);
        assert!(!items(&layout).any(|(_, a, _)| matches!(a, Action::Change(Event::ToggleFolderColumn(_)))));
        assert!(items(&layout).any(|(_, a, _)| matches!(a, Action::GridSize(_))));
        assert!(!items(&layout).any(|(_, a, _)| matches!(a, Action::Change(Event::PanelArrangement(..)))));
        for event in [Event::SetViewMode(ViewMode::List), Event::ToggleFolderColumn(1),
            Event::SortFolder(2), Event::SetFolderSortDirection(false)] {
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
        let grouped = page(&app, two, 0);
        let text = page(&app, two, TEXT_TAB);
        assert!(!items(&text).any(|(_, a, _)| matches!(a,
            Action::Change(Event::PanelOptions(_, PanelOption::TitleBold(_))))));
        assert!(grouped.controls.iter().any(|c| !c.enabled && matches!(c.action, Action::Change(Event::RenameTitle))));
        for key in ["panel-tab-name", "panel-window-shared"] {
            assert!(grouped.text.iter().any(|(_, label, _)| label == crate::i18n::text(key)));
        }
        app.workspace.set_tab_groups(vec![]).unwrap();
        app.workspace.panel_mut(one).unwrap().set_search(true);
        let scene = page(&app, one, 0);
        assert!(!items(&scene).any(|(_, action, _)| matches!(action,
            Action::Page(LAYOUT_TAB) | Action::GridSize(_)
            | Action::Change(Event::OpenFolder | Event::ChangeFolder | Event::PanelTabStyle(..)
                | Event::SetViewMode(_) | Event::PanelArrangement(..))
        )));
        assert!(items(&page(&app, one, THEME_TAB)).any(|(_, action, _)| matches!(action,
            Action::Change(Event::PanelOptions(_, PanelOption::Border(_))))));
    }

    #[test]
    fn auto_collapse_hides_manual_hover_without_changing_the_saved_choice() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        app.workspace.panel_mut(id).unwrap().set_auto_hide_hover(Some(false));
        let state = Rc::new(RefCell::new(app));
        for auto in [true, false] {
            dispatch(&state, id, Event::SetAutoHide(auto));
            let app = state.borrow();
            let scene = page(&app, id, 0);
            assert_eq!(scene.controls.iter().any(|c| matches!(c.kind, ControlKind::Toggle)
                && !c.selected
                && matches!(c.action, Action::Change(Event::PanelAutoHideHover(_, Some(true))))), !auto);
            assert_eq!(
                has_reset_pill(&scene, |a| matches!(a, Action::Change(Event::PanelAutoHideHover(_, None)))),
                !auto
            );
            assert_eq!(app.store.load_workspace().unwrap().panel(id).unwrap().auto_hide_hover(), Some(false));
        }
    }

    #[test]
    fn hiding_background_keeps_text_and_restores_material_settings_when_shown() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        let material = Backdrop::Solid { color: 0x0021_4365, opacity: 0.37 };
        app.workspace.panel_mut(id).unwrap().set_backdrop(material);
        let state = Rc::new(RefCell::new(app));
        for visible in [false, true] {
            dispatch(&state, id, Event::PanelShowBackground(id, visible));
            let app = state.borrow();
            let scene = page(&app, id, THEME_TAB);
            assert_eq!(app.workspace.panel(id).unwrap().backdrop(), material);
            assert_eq!(!scene.previews.is_empty(), visible);
            assert_eq!(items(&scene).any(|(_, a, _)| matches!(a, Action::Opacity(_))), visible);
            assert_eq!(items(&scene).any(|(_, a, _)| matches!(a, Action::Change(Event::PanelMaterial(..)))), visible);
            assert!(items(&scene).any(|(_, a, _)| matches!(a, Action::Page(TEXT_TAB))));
            assert!(items(&scene).any(|(_, a, _)| matches!(a, Action::Change(Event::PanelShowBackground(_, next)) if *next != visible)));
        }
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

    fn select_layout(state: &Rc<RefCell<PaneApp>>, id: PanelId, hwnd: HWND) -> Scene {
        let scale = common::scale(hwnd);
        let bounds = common::client(hwnd);
        let size = (bounds.right as f32 / scale, bounds.bottom as f32 / scale);
        let home = build_scene(&state.borrow(), id, size, false, 0, &mut 0.0, None).unwrap();
        let item = home.controls.iter().find(|c| matches!(c.action, Action::Page(LAYOUT_TAB))).unwrap();
        let point = (((item.bounds.top + 10.0) * scale) as isize) << 16
            | ((item.bounds.left + 10.0) * scale) as isize;
        unsafe {
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point);
            SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
        }
        build_scene(&state.borrow(), id, size, false, LAYOUT_TAB, &mut 0.0, None).unwrap()
    }

    fn focus_layout_control(hwnd: HWND, scene: &Scene, matches: impl Fn(&Control) -> bool) {
        let mut focus = scene.controls.iter().position(|c| matches!(c.action, Action::Page(LAYOUT_TAB)));
        for _ in 0..scene.controls.len() {
            focus = scene.next_focus(focus, VK_DOWN);
            unsafe { SendMessageW(hwnd, WM_KEYDOWN, usize::from(VK_DOWN), 0); }
            if matches(&scene.controls[focus.unwrap()]) { return; }
        }
        panic!("layout control was not reachable");
    }

    #[test]
    fn repeated_space_toggles_only_the_focused_folder_column() {
        let _sta = crate::pane::test_support::apartment();
        let root = tempfile::tempdir().unwrap();
        let id = PanelId::new(1);
        let mut app = crate::pane::tests::test_state();
        app.workspace.panel_mut(id).unwrap().set_folder(Some(root.path().into()));
        folder::ensure(&mut app, id).unwrap();
        save(&mut app).unwrap();
        let state = Rc::new(RefCell::new(app));
        create_view(&state, id).unwrap();
        events::handle(&state, id, Event::SetViewMode(ViewMode::List)).unwrap();
        show(&state, id).unwrap();
        let hwnd = state.borrow().panel_settings.as_ref().unwrap().1.hwnd();
        let scene = select_layout(&state, id, hwnd);
        let column = luciddesk_api::FolderColumn::Modified;
        let index = crate::pane::columns::index(column);
        focus_layout_control(hwnd, &scene, |c| matches!(c.action,
            Action::Change(Event::ToggleFolderColumn(value)) if value == index));
        let columns = || state.borrow().store.folder_preferences(id).unwrap().visible_columns;
        let before = columns();
        for expected in [before ^ crate::pane::columns::bit(column), before] {
            unsafe { SendMessageW(hwnd, WM_KEYDOWN, usize::from(VK_SPACE), 0); }
            assert_eq!(columns(), expected);
        }
        unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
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
        let scene = select_layout(&state, id, hwnd);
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
                (WM_SIZE, SIZE_MINIMIZED as usize),
            ] {
                SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point);
                assert_ne!(view_options().grid_scale, before.grid_scale);
                SendMessageW(hwnd, msg, wp, 0);
                if msg == WM_SIZE { SendMessageW(hwnd, WM_SIZE, 0, 0); }
                SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
                assert_eq!(view_options(), before);
                assert_eq!(state.borrow().workspace.panel_options(id), before);
                assert_eq!(state.borrow().store.load_workspace().unwrap().panel_options(id), before);
            }
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point);
            SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
            let clicked = view_options().grid_scale;
            assert_ne!(clicked, before.grid_scale);
            // The new reset button precedes the slider. Arrow keys still belong to the slider.
            for key in [VK_RIGHT, VK_RETURN] {
                SendMessageW(hwnd, WM_KEYDOWN, usize::from(key), 0);
                assert_eq!(view_options().grid_scale, clicked + 1.0);
            }
            // Reverting to inheritance removes the reset button and returns focus to the slider.
            for key in [VK_UP, VK_RETURN] {
                SendMessageW(hwnd, WM_KEYDOWN, usize::from(key), 0);
            }
            assert_eq!(view_options(), before);
            SendMessageW(hwnd, WM_KEYDOWN, usize::from(VK_RIGHT), 0);
            let saved = state.borrow().store.load_workspace().unwrap();
            assert_eq!(saved.panel_options(id).grid_scale, before.grid_scale + 1.0);
            SendMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }

    #[test]
    fn only_folder_panels_offer_sorting_in_both_views() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        let root = tempfile::tempdir().unwrap();
        for folder in [false, true] {
            app.workspace.panel_mut(id).unwrap().set_folder(folder.then(|| root.path().into()));
            for list in [false, true] {
                app.workspace.panel_mut(id).unwrap().set_list_view(list);
                let layout = page(&app, id, LAYOUT_TAB);
                let count = |predicate: fn(&Event) -> bool| items(&layout).filter(|(_, a, _)|
                    matches!(a, Action::Change(e) if predicate(e))).count();
                assert_eq!(count(|e| matches!(e, Event::SortPaneColumn(..))), 0);
                assert_eq!(count(|e| matches!(e, Event::SortFolder(_))), if folder { crate::pane::columns::ORDER.len() } else { 0 });
                assert_eq!(count(|e| matches!(e, Event::SetFolderSortDirection(_))), if folder { 2 } else { 0 });
                assert_eq!(count(|e| matches!(e, Event::ToggleFolderColumn(_))), if folder && list { 3 } else { 0 });
            }
        }
    }

    #[test]
    fn panel_combo_shortcuts_open_and_owner_changes_cancel_deferred_requests() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        show(&state, id).unwrap();
        let hwnd = state.borrow().panel_settings.as_ref().unwrap().1.hwnd();
        let scene = select_layout(&state, id, hwnd);
        focus_layout_control(hwnd, &scene, |c| matches!(c.kind, ControlKind::Combo));
        unsafe {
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
        let scene = select_layout(&state, id, hwnd);
        focus_layout_control(hwnd, &scene, |c| matches!(c.action, Action::GridSize(_)));
        unsafe {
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
    fn scale_only_offers_restore_for_a_saved_override_even_if_equal_to_global() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        let scale_link = || {
            let scene = page(&state.borrow(), id, LAYOUT_TAB);
            scene.controls.iter().find_map(|c| match &c.action {
                Action::Change(event @ Event::PanelOptions(_, PanelOption::GridScale(value))) => {
                    assert_eq!(*value, None);
                    assert!(matches!(c.kind, ControlKind::ResetPill));
                    assert_eq!(c.label, crate::i18n::text("ui-follow-global"));
                    Some(event.clone())
                }
                _ => None,
            })
        };
        assert!(scale_link().is_none());
        // Older versions allowed pinning the current global value.
        dispatch(&state, id, Event::PanelOptions(id, PanelOption::GridScale(Some(100.0))));
        let saved = state.borrow().store.load_workspace().unwrap();
        state.borrow_mut().workspace = saved;
        assert!(scale_link().is_some());
        events::handle(&state, id, Event::SetIconGrid(150.0)).unwrap();
        assert_eq!(state.borrow().workspace.panel_options(id).grid_scale, 100.0);
        dispatch(&state, id, scale_link().unwrap());
        assert_eq!(state.borrow().workspace.panel_options(id).grid_scale, 150.0);
        assert!(scale_link().is_none());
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
                    assert!(matches!(button.kind, ControlKind::Navigation(icon::RESET_ICON)));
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
        unsafe extern "system" fn answer_dialog(dialog: HWND, _: isize) -> i32 {
            let (owner, choice) = ANSWER.get();
            unsafe {
                if GetWindow(dialog, GW_OWNER) == owner && IsWindowVisible(dialog) != 0
                    && !GetDlgItem(dialog, IDOK).is_null() && !GetDlgItem(dialog, IDCANCEL).is_null()
                    && PostMessageW(dialog, WM_COMMAND, choice as usize, 0) != 0
                {
                    ANSWER.set((owner, 0));
                    return 0;
                }
            }
            1
        }
        unsafe extern "system" fn answer(_: HWND, _: u32, timer: usize, _: u32) {
            // An inactive desktop can show the confirmation without marking it as the last active popup.
            unsafe {
                let thread = GetWindowThreadProcessId(ANSWER.get().0, null_mut());
                EnumThreadWindows(thread, Some(answer_dialog), 0);
                if ANSWER.get().1 == 0 { KillTimer(null_mut(), timer); }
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
            common::invalidate(hwnd);
            SendMessageW(hwnd, WM_PAINT, 0, 0);
            assert_eq!(GetUpdateRect(hwnd, std::ptr::null_mut(), 0), 0);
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
                        let combo = scene.controls.iter().find(|c| matches!(&c.action,
                            Action::Dropdown(opts) if opts.iter().any(|(_, a, _)| matches!(a, Action::ThemePreset(_)))
                        )).unwrap();
                        assert!(matches!(combo.kind, ControlKind::Combo));
                        assert!(title.right <= combo.bounds.left && title.bottom > combo.bounds.top);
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
                    assert_eq!(
                        has_title_pill(&scene, crate::i18n::text("ui-panel-theme"), label),
                        inherit
                    );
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
                    assert_eq!(
                        has_title_pill(&scene, crate::i18n::text("ui-panel-theme"), crate::i18n::text("ui-system-default")),
                        follow_theme
                    );
                    assert_eq!(
                        has_title_pill(&scene, crate::i18n::text("ui-window-material"), crate::i18n::text("ui-acrylic")),
                        follow_material
                    );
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
            let choices = |scene: &Scene| items(scene).filter_map(|(label, action, selected)| match action {
                Action::Change(Event::Material(value) | Event::PanelMaterial(_, value)) =>
                    Some((label.to_owned(), visible_material(*value, !windows_before_11()).base(), selected)),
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
                assert!(items(&local).any(|(_, action, selected)| selected && matches!(action,
                    Action::Change(Event::PanelMaterial(target, value)) if *target == id && *value == material)));
                assert_eq!(local.controls.iter().any(|c| matches!(c.action, Action::StrengthReset)),
                    material.strength() != Some(50));
                assert!(matches!(material_action(&app, id, &Action::StrengthReset),
                    Some(Event::PanelMaterial(target, value)) if target == id && value == material.base()));
            }
        }
    }

    #[test]
    fn default_solid_background_offers_reset_only_after_customization() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        let dark = theme::is_dark(app.workspace.panel(id).unwrap().theme());
        for (material, custom) in [(Backdrop::solid_default(dark), false),
            (Backdrop::Solid { color: 0x0012_3456, opacity: 0.1 }, true)] {
            app.workspace.panel_mut(id).unwrap().set_backdrop(material);
            let scene = page(&app, id, THEME_TAB);
            assert_eq!(items(&scene).any(|(_, a, _)| matches!(a, Action::SolidReset)), custom);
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
        let swatch = activate(COLORS, None, |a| matches!(a, Action::ColorPreset(0x0032_463d)));
        assert_eq!(state.borrow().workspace.panel(id).unwrap().backdrop(), solid(0x0032_463d));
        key(VK_RETURN);
        assert_eq!(state.borrow().workspace.panel(id).unwrap().backdrop(), solid(0x0032_463d));
        let rgb = activate(COLORS, swatch, |a| matches!(a, Action::Channel(0, _)));
        key(VK_END);
        assert_eq!(state.borrow().workspace.panel(id).unwrap().backdrop(), solid(0x00ff_463d));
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
        let idle = std::collections::HashMap::new();
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let painter = Painter::new().unwrap();
        let device = crate::pane::native_graphics::GpuDevice::new_warp().unwrap();
        let export = std::env::var_os("LUCIDDESK_TEST_EXPORT_SNAPSHOTS").is_some();
        crate::i18n::with_locale(0, || {
            for (folder, tab) in (0..TABS.len()).map(|tab| (false, tab))
                .chain([(true, 0), (true, LAYOUT_TAB)]) {
                if folder {
                    let panel = app.workspace.panel_mut(PanelId::new(1)).unwrap();
                    panel.set_folder(Some(r"C:\Users\Public\Documents".into()));
                    panel.set_list_view(true);
                }
                let scene = build_scene(&app, PanelId::new(1), (900.0, 600.0), false, tab, &mut 0.0, None).unwrap();
                let themes: &[bool] = if !folder && matches!(tab, TEXT_TAB | LAYOUT_TAB | THEME_TAB) {
                    &[true, false]
                } else {
                    &[tab == THEME_TAB]
                };
                for &dark in themes {
                    let bitmap = crate::pane::canvas::Offscreen::new(&device, 900, 600).unwrap();
                    painter.paint(&bitmap.target, &scene, 900.0, 600.0, 1.0, dark, false, None, None, &idle).unwrap();
                    let pixels = bitmap.pixels().unwrap();
                    assert!(pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
                    if !folder && tab == TEXT_TAB {
                        let (pill, _, _) = scene.text.iter().find(|(_, _, token)| *token == Tokens::NEUTRAL_BADGE).unwrap();
                        let sample = |x: f32, y: f32| {
                            let idx = (y.round() as usize * 900 + x.round() as usize) * 4;
                            [pixels[idx], pixels[idx + 1], pixels[idx + 2]]
                        };
                        let bg = sample(pill.right + 8.0, pill.top.midpoint(pill.bottom));
                        let inside = sample(pill.left + 3.0, pill.top + 3.0);
                        assert_ne!(bg, inside, "neutral pill surface must separate from card fill (dark={dark})");
                    }
                    if export && !folder && matches!(tab, TEXT_TAB | LAYOUT_TAB | THEME_TAB) {
                        let mut bmp = vec![0_u8; 54];
                        bmp[0..2].copy_from_slice(b"BM");
                        bmp[2..6].copy_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
                        bmp[10..14].copy_from_slice(&54_u32.to_le_bytes());
                        bmp[14..18].copy_from_slice(&40_u32.to_le_bytes());
                        bmp[18..22].copy_from_slice(&900_i32.to_le_bytes());
                        bmp[22..26].copy_from_slice(&(-600_i32).to_le_bytes());
                        bmp[26..28].copy_from_slice(&1_u16.to_le_bytes());
                        bmp[28..30].copy_from_slice(&32_u16.to_le_bytes());
                        bmp.extend_from_slice(&pixels);
                        let name = match tab {
                            TEXT_TAB => "text",
                            LAYOUT_TAB => "layout",
                            _ => "theme",
                        };
                        let tone = if dark { "dark" } else { "light" };
                        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target");
                        let _ = std::fs::create_dir_all(&dir);
                        std::fs::write(dir.join(format!("panel-settings-{name}-{tone}.bmp")), bmp).unwrap();
                    }
                }
            }
            if export {
                let mut mixed = crate::pane::tests::test_state();
                let panel = mixed.workspace.panel_mut(PanelId::new(1)).unwrap();
                panel.set_pane_options(Some(luciddesk_core::PaneOptionsOverride {
                    text: Some(luciddesk_core::PanelText::Light),
                    text_shadow: Some(luciddesk_core::TextShadow::On),
                    display: luciddesk_core::PanelDisplayOverrides {
                        title_bold: Some(false),
                        ..Default::default()
                    },
                    ..Default::default()
                }));
                let scene = build_scene(&mixed, PanelId::new(1), (900.0, 600.0), false, TEXT_TAB, &mut 0.0, None).unwrap();
                let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target");
                let _ = std::fs::create_dir_all(&dir);
                for dark in [true, false] {
                    let bitmap = crate::pane::canvas::Offscreen::new(&device, 900, 600).unwrap();
                    painter.paint(&bitmap.target, &scene, 900.0, 600.0, 1.0, dark, false, None, None, &idle).unwrap();
                    let pixels = bitmap.pixels().unwrap();
                    let mut bmp = vec![0_u8; 54];
                    bmp[0..2].copy_from_slice(b"BM");
                    bmp[2..6].copy_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
                    bmp[10..14].copy_from_slice(&54_u32.to_le_bytes());
                    bmp[14..18].copy_from_slice(&40_u32.to_le_bytes());
                    bmp[18..22].copy_from_slice(&900_i32.to_le_bytes());
                    bmp[22..26].copy_from_slice(&(-600_i32).to_le_bytes());
                    bmp[26..28].copy_from_slice(&1_u16.to_le_bytes());
                    bmp[28..30].copy_from_slice(&32_u16.to_le_bytes());
                    bmp.extend_from_slice(&pixels);
                    let tone = if dark { "dark" } else { "light" };
                    std::fs::write(dir.join(format!("panel-settings-mixed-{tone}.bmp")), bmp).unwrap();
                }
            }
        });
    }

    #[test]
    fn title_and_text_page_reuses_global_choices_with_panel_events() {
        use luciddesk_core::{AdaptiveText, PanelText, TextShadow, TextShadowStyle};
        let _sta = crate::pane::test_support::apartment();
        let app = crate::pane::tests::test_state();
        let id = app.workspace.panels()[0].id();
        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                let global = layout::scene(900.0, 600.0, 0, false,
                    (PanelTheme::Dark, Backdrop::Mica), app.workspace.pane_options());
                let theme = page(&app, id, THEME_TAB);
                let text_page = page(&app, id, TEXT_TAB);
                let layout = page(&app, id, LAYOUT_TAB);
                let contains = |scene: &Scene, key| scene.text.iter().any(|(_, s, _)| s == crate::i18n::text(key));
                for key in ["ui-corner-radius", "ui-edge-snapping"] {
                    assert!(!contains(&layout, key) && !contains(&text_page, key));
                }
                for key in ["ui-panel-text", "ui-text-shadow", "ui-text-shadow-style", "ui-text-contrast-backing"] {
                    assert!(contains(&global, key) && contains(&text_page, key));
                    assert!(!contains(&theme, key) && !contains(&layout, key));
                }
                for key in ["ui-header-divider", "pane-title-bold"] {
                    assert!(contains(&text_page, key));
                    assert!(!contains(&theme, key) && !contains(&layout, key));
                }
                for key in ["ui-menu-appearance", "ui-text-shadow-style-description"] {
                    assert!(contains(&global, key));
                    assert!(!contains(&theme, key) && !contains(&text_page, key));
                }
                for (key, enabled) in [("ui-menu-standard", false), ("ui-menu-immersive", true)] {
                    assert!(items(&global).any(|(name, action, selected)| {
                        name == crate::i18n::text(key)
                            && matches!(action, Action::Change(Event::SetImmersiveMenu(v)) if *v == enabled)
                            && selected == (interface_flags::immersive_menu() == enabled)
                    }));
                }
                assert!(items(&theme).any(|(label, a, _)| label == crate::i18n::text("panel-title-text")
                    && matches!(a, Action::Page(TEXT_TAB))));
                assert!(items(&text_page).any(|(_, a, _)| matches!(a, Action::Page(THEME_TAB))));
                for mode in [AdaptiveText::Off, AdaptiveText::Panel, AdaptiveText::Local] {
                    assert!(items(&global).any(|(_, a, _)| matches!(*a,
                        Action::Change(Event::SetTextColor(PanelText::Auto, Some(v))) if v == mode)));
                    assert!(items(&text_page).any(|(_, a, _)| matches!(*a,
                        Action::Change(Event::PanelOptions(target, PanelOption::Text(Some((PanelText::Auto, v)))))
                        if target == id && v == mode)));
                }
                for mode in [TextShadow::Auto, TextShadow::On, TextShadow::Off] {
                    assert!(items(&text_page).any(|(_, a, _)| matches!(*a,
                        Action::Change(Event::PanelOptions(target, PanelOption::TextShadow(Some(v))))
                        if target == id && v == mode)));
                }
                for style in [TextShadowStyle::Windows, TextShadowStyle::Soft] {
                    assert!(items(&global).any(|(_, a, _)| matches!(*a,
                        Action::Change(Event::SetTextShadowStyle(v)) if v == style)));
                    assert!(items(&text_page).any(|(_, a, _)| matches!(*a,
                        Action::Change(Event::PanelOptions(target, PanelOption::TextShadowStyle(Some(v))))
                        if target == id && v == style)));
                }
            });
        }
    }

    fn check_sidebar_groups(scene: &Scene) {
        let headings = &scene.text[scene.navigation_text.clone()];
        assert_eq!(headings.len(), 2);
        for ((bounds, label, _), (key, first)) in headings.iter().zip([
            ("settings-nav-panel", 0), ("ui-appearance", THEME_TAB),
        ]) {
            assert_eq!(label, crate::i18n::text(key));
            let page = scene.controls.iter().find(|c| {
                matches!(c.kind, ControlKind::Navigation(_)) && matches!(c.action, Action::Page(id) if id == first)
            }).unwrap();
            assert_eq!(bounds.bottom, page.bounds.top);
        }
        assert_eq!(scene.navigation_max, 0.0);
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
            check_sidebar_groups(&scene);
            let pages: Vec<_> = scene.controls.iter().filter_map(|c| match c.action {
                Action::Page(index) if matches!(c.kind, ControlKind::Navigation(_)) => Some(index),
                _ => None,
            }).collect();
            assert_eq!(pages, [0, LAYOUT_TAB, THEME_TAB, TEXT_TAB]);
            assert!(scene.controls.iter().any(|c| matches!(c.action, Action::Page(i) if i == tab && c.selected)));
            assert!(scene.controls.iter().any(|c| !matches!(c.kind, ControlKind::Navigation(_))));
        }
    }
}
