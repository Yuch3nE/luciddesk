//! Settings window construction and native message dispatch.
use std::cell::Cell;
use crate::pane::native_editor;
use crate::pane::window::common;
use windows_sys::Win32::Foundation::HWND;

use super::*;

fn focus_scroll_target(bounds: Rect, viewport: Rect, offset: f32, target: f32, max: f32) -> f32 {
    // Bounds already include the current offset. Keep the pending destination
    // only if the new focus will still be visible when the animation settles.
    let upper = offset + bounds.top - viewport.top - 8.0;
    let lower = offset + bounds.bottom - viewport.bottom + 8.0;
    target.max(lower).min(upper).clamp(0.0, max)
}

#[cfg(test)]
#[test]
fn keyboard_focus_retargets_from_visible_bounds_during_scroll() {
    let viewport = Rect::from_xywh(0.0, 40.0, 400.0, 200.0);
    let target = |top, offset, pending| {
        let bounds = Rect::from_xywh(0.0, top, 100.0, 32.0);
        focus_scroll_target(bounds, viewport, offset, pending, 500.0)
    };
    assert_eq!(target(260.0, 20.0, 60.0), 80.0);
    assert_eq!(target(240.0, 40.0, 80.0), 80.0);
    assert_eq!(target(52.0, 40.0, 80.0), 44.0);
    assert_eq!(target(28.0, 100.0, 90.0), 80.0);
    assert_eq!(target(260.0, 490.0, 500.0), 500.0);
}

pub(super) fn clamp_backup_offset(offset: usize, total: usize) -> usize {
    const PAGE_SIZE: usize = 6;
    if offset < total {
        offset
    } else {
        total.saturating_sub(1) / PAGE_SIZE * PAGE_SIZE
    }
}

pub(super) fn sync_backup_page(
    state: &Rc<RefCell<PaneApp>>,
    previous: usize,
    page: usize,
    reload_succeeded: &mut Rc<Cell<bool>>,
) {
    if previous == page {
        return;
    }
    if previous == 10 || page == 10 {
        *reload_succeeded = Rc::default();
    }
    if matches!(page, 6 | 9) {
        recovery::refresh_history(state);
    }
}

pub(super) fn refresh_programs(page: usize) {
    match page {
        3 => peek::refresh_availability(),
        4 => everything_settings::refresh_availability(),
        _ => {}
    }
}

#[derive(Default)]
struct ProgramProbes {
    active: bool,
    page: Option<usize>,
    wake: wake::Wake,
}

impl ProgramProbes {
    fn sync(&mut self, hwnd: HWND, page: usize, msg: u32, wp: usize) {
        let visible = matches!(page, 3 | 4) && match msg {
            WM_CLOSE | WM_DESTROY | WM_NCDESTROY => false,
            // WM_SHOWWINDOW can precede the visibility style change.
            WM_SHOWWINDOW => wp != 0 && unsafe { IsIconic(hwnd) == 0 },
            WM_SIZE if wp == SIZE_MINIMIZED as usize => false,
            _ => unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 },
        };
        let next = visible.then_some(page);
        // Foreground activation during reveal can occur inside the window callback.
        let active = visible && match msg {
            WM_ACTIVATE => wp as u16 != WA_INACTIVE as u16,
            _ => unsafe { GetForegroundWindow() == hwnd },
        };
        if self.page == next && self.active == active { return; }

        if self.active {
            unsafe { KillTimer(hwnd, PROGRAM_PROBE_TIMER); }
        }
        // Keep the result queue bound across focus changes, including manual refreshes.
        if self.page != next {
            self.wake.unbind();
            self.release_worker();
            self.page = next;
            if let Some(page) = next {
                refresh_programs(page);
                self.wake.bind(hwnd as isize);
            }
        } else if active {
            self.wake.notify();
        }
        self.active = active;
    }

    fn release_worker(&mut self) {
        match self.page.take() {
            Some(3) => peek::stop_availability_worker(),
            Some(4) => everything_settings::stop_availability_worker(),
            _ => {}
        }
    }

    fn poll(&self, hwnd: HWND) -> bool {
        unsafe { KillTimer(hwnd, PROGRAM_PROBE_TIMER); }
        let interval = if self.active { std::time::Duration::from_secs(10) } else { std::time::Duration::MAX };
        let (changed, next_poll) = match self.page {
            Some(3) => peek::poll_availability(peek::settings().provider, &self.wake, interval),
            Some(4) => everything_settings::poll_availability(&self.wake, interval),
            _ => return false,
        };
        // Only schedule the next running-state probe. Workers wake us to collect results.
        if self.active && let Some(delay) = next_poll {
            let millis = delay.as_nanos().div_ceil(1_000_000).max(u128::from(USER_TIMER_MINIMUM));
            unsafe { SetTimer(hwnd, PROGRAM_PROBE_TIMER, millis as u32, None); }
        }
        changed
    }
}

impl Drop for ProgramProbes {
    fn drop(&mut self) {
        self.wake.unbind();
        self.release_worker();
    }
}

pub(in crate::pane) fn show(state: &Rc<RefCell<PaneApp>>, id: PanelId) -> Result<(), String> {
    let page = match state.borrow().workspace.panel(id) {
        Some(panel) if panel.is_search() => EVERYTHING_SEARCH_PAGE,
        Some(panel) if panel.folder().is_some() => FOLDER_PANELS_PAGE,
        Some(_) => PANEL_LAYOUT_PAGE,
        None => GENERAL_PAGE,
    };
    show_at(state, id, page)
}

pub(in crate::pane) fn show_home(state: &Rc<RefCell<PaneApp>>) -> Result<(), String> {
    show_at(state, PanelId::new(0), GENERAL_PAGE)
}

pub(in crate::pane) fn show_monitor(state: &Rc<RefCell<PaneApp>>) -> Result<(), String> { show_plugin(state, monitor::PLUGIN_ID) }
pub(in crate::pane) fn show_updates(state: &Rc<RefCell<PaneApp>>) -> Result<(), String> { show_at(state, PanelId::new(0), 5) }

pub(super) fn show_plugin(state: &Rc<RefCell<PaneApp>>, id: &str) -> Result<(), String> {
    if !crate::plugins::supports(id, luciddesk_plugin_api::SETTINGS_PAGE_CAPABILITY) { return Err(format!("Plugin {id} settings are unavailable")); }
    let selected = state.borrow().workspace.panels().iter().find(|p| p.is_monitor()).map_or(PanelId::new(0), Panel::id);
    show_at(state, selected, 15)?;
    let hwnd = state.borrow().settings.as_ref().unwrap().hwnd();
    PLUGIN_SELECTION.with(|pending| *pending.borrow_mut() = Some(id.to_owned()));
    if unsafe { PostMessageW(hwnd.cast(), SELECT_PLUGIN, 0, 0) } == 0 { return Err(std::io::Error::last_os_error().to_string()); }
    Ok(())
}

pub(super) fn show_at(state: &Rc<RefCell<PaneApp>>, id: PanelId, initial_page: usize) -> Result<(), String> {
    PLUGIN_SELECTION.with(|pending| *pending.borrow_mut() = None);
    // Native activation synchronously dispatches messages to other panes. Do not
    // hold a shared-state borrow while showing or activating this window.
    let existing = state.borrow().settings.as_ref().map(|window| window.hwnd());
    if let Some(hwnd) = existing {
        unsafe {
            SendMessageW(hwnd.cast(), SELECT_PANEL, id.get() as usize, initial_page as isize);
            ShowWindow(hwnd.cast(), SW_RESTORE);
            SetForegroundWindow(hwnd.cast());
        }
        return Ok(());
    }
    let weak = Rc::downgrade(state);
    let (mut panels, mut appearance) = {
        let state = state.borrow();
        (
            state.workspace.panels().to_vec(),
            state
                .workspace
                .appearance()
                .or_else(|| {
                    state
                        .workspace
                        .panels()
                        .first()
                        .map(|p| (p.theme(), p.backdrop()))
                })
                .unwrap_or((PanelTheme::System, Backdrop::Mica)),
        )
    };
    let mut options = state.borrow().workspace.pane_options();
    let mut folder_defaults = folder::Defaults::load(&state.borrow().store)?;
    let mut layout_defaults = layout_defaults::Mode::load(&state.borrow().store)?;
    let mut folder_entry_mode = folder::EntryMode::load(&state.borrow().store)?;
    let (mut show_panels_enabled, mut show_panels_shortcut, mut chosen_language) = {
        let owner = state.borrow();
        (
            show_hotkey::enabled(&owner.store),
            show_hotkey::settings(&owner.store),
            owner
                .store
                .preference("language")
                .ok()
                .flatten()
                .unwrap_or_else(|| "system".into()),
        )
    };
    let mut font_choices = Vec::<String>::new();
    let mut all_fonts = Vec::<String>::new();
    let mut font_load: Option<fonts::CandidateLoad> = None;
    let mut fonts_loaded = false;
    let mut font_load_failed = false;
    let mut font_editor = font_search::Editor::default();
    let mut painter_family = fonts::family();
    let mut painter_language = crate::i18n::language();
    let mut painter = Painter::new().map_err(|e| e.to_string())?;
    let mut surface: Option<composition::Surface> = None;
    let mut paint_recovery = composition::PaintRecovery::default();
    let mut reveal: Option<PendingReveal> = None;
    let mut prepared_reveal = None;
    // Navigation belongs to this window, not the saved workspace or connection state.
    let mut page = initial_page;
    let mut selected_plugin: Option<String> = None;
    let mut plugin_document: Option<(String, Result<serde_json::Value, String>)> = None;
    let mut plugin_dirty = true;
    let mut preference_revision = None;
    let mut resolved_theme = None;
    #[cfg(test)]
    let mut snapshot_reads = 0_isize;
    let mut navigation_offset = 0.0_f32;
    let mut reveal_navigation = true;
    let (action_sender, action_receiver) = std::sync::mpsc::channel::<Action>();
    let mut recording_peek = false;
    let mut program_probes = ProgramProbes::default();
    let mut recording_show_panels = false;
    let mut search_enabled = false;
    let mut selected = id;
    let mut hover = None;
    let mut icon_tip: Option<super::super::tooltip::Tooltip> = None;
    let mut focus = None;
    let mut keyboard_focus = false;
    let mut pressed = None;
    let mut pending_styles = PendingStyles::default();
    let mut style_input: Option<(bool, String)> = None;
    let mut cached_scene = None;
    let mut scene_key = None;
    let mut scroll_offset = 0.0f32;
    let mut scroll_target = 0.0f32;
    let mut scroll_motion = ToggleMotion::settled(0.0, std::time::Instant::now());
        let mut scroll_drag = None;
    let mut scroll_page = page;
    let mut desktop_connected = false;
    let mut diagnostics_copied = false;
    let mut skill_prompt_copied = false;
    let mut cli_enabled = control::enabled(&state.borrow().store);
    let updates = state.borrow().runtime.as_ref().map(|r| Rc::clone(&r.updates)).unwrap_or_default();
    let mut auto_check_updates = crate::updates::automatic_enabled(&state.borrow().store);
    let mut desktop_double_click = desktop_toggle::enabled(&state.borrow().store);
    let mut classification_summary = classification::summary(&state.borrow().store);
    let mut startup = crate::startup::Controller::new(state.borrow().startup.clone());
    let mut backup_view = recovery::View::default();
    let mut reload_succeeded = Rc::new(Cell::new(false));
    let mut backup_policy = recovery::Policy::default();
    let mut backup_offset = 0usize;
    let mut motion_timer_running = false;
    let mut toggle_motion = std::collections::HashMap::<usize, ToggleMotion>::new();
    let mut toggle_positions = std::collections::HashMap::<usize, f32>::new();
    let mut interface_motion = motions::InterfaceMotion::default();
    let mut scroll_hover = None;
    let prepared = Rc::new(std::cell::Cell::new(false));
    let show_prepared = Rc::clone(&prepared);
    let window = crate::window_visibility::HiddenWindow::create(
        crate::i18n::text("ui-luciddesk-settings"), (900, DEFAULT_HEIGHT), WS_OVERLAPPEDWINDOW,
        WS_EX_APPWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE, std::ptr::null_mut(),
        move |hwnd, msg, wp, lp| {
            let retry_setting = msg == WM_TIMER && wp == SELECT_SETTING_TIMER;
            let msg = if retry_setting { SELECT_SETTING } else { msg };
            if msg == WM_NCCALCSIZE || msg == WM_NCPAINT {
                return Some(0);
            }
            if matches!(msg, WM_NCACTIVATE | WM_ERASEBKGND) {
                return Some(1);
            }
            #[cfg(test)]
            if msg == INSPECT_SNAPSHOT_READS {
                return Some(snapshot_reads);
            }
            if msg == WM_TIMER && wp == CONTROL_MOTION_TIMER {
                let visible = motion_timer_running
                    && unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 };
                if visible {
                    common::invalidate(hwnd);
                } else if motion_timer_running {
                    motion_timer_running = false;
                    unsafe { KillTimer(hwnd, CONTROL_MOTION_TIMER); }
                }
                return Some(0);
            }
            let probe_timer = msg == WM_TIMER && wp == PROGRAM_PROBE_TIMER;
            if msg == wake::READY {
                program_probes.wake.received();
            }
            if matches!(msg, WM_ACTIVATE | WM_CLOSE | WM_DESTROY | WM_NCDESTROY)
                || show_prepared.get() && (probe_timer || matches!(msg,
                    wake::READY | WM_PAINT | WM_SIZE | WM_SHOWWINDOW | WM_WINDOWPOSCHANGED
                ))
            {
                program_probes.sync(hwnd, page, msg, wp);
            }
            if msg == wake::READY || probe_timer {
                if program_probes.poll(hwnd) {
                    scene_key = None;
                    common::invalidate(hwnd);
                }
                return Some(0);
            }
            let Some(state) = weak.upgrade() else {
                return Some(0);
            };
            if msg == SELECT_SETTING && state.try_borrow_mut().is_err() {
                controls::receive_setting_action(hwnd, &action_receiver, false, retry_setting);
                return Some(0);
            }
            let page_before = page;
            if msg == REFRESH_SNAPSHOT {
                preference_revision = None;
                plugin_dirty = true;
                scene_key = None;
                program_probes.wake.notify();
                common::invalidate(hwnd);
                return Some(0);
            }
            if matches!(
                msg,
                WM_LBUTTONDOWN | WM_MOUSELEAVE | WM_NCMOUSEMOVE | WM_MOUSEWHEEL
                    | WM_SIZE | WM_ACTIVATE | WM_KEYDOWN | WM_SYSKEYDOWN | SELECT_PLUGIN
            ) && let Some(tip) = &mut icon_tip
            {
                tip.hide();
            }
            #[cfg(test)]
            if msg == INSPECT_STARTUP {
                return Some(isize::from(match wp {
                    1 => {
                        let state = startup.state();
                        state.editable()
                            || state.can_transfer()
                            || state.status == crate::startup::Status::Unknown
                    }
                    2 => reveal.is_some(),
                    _ => startup.busy(),
                }));
            }
            if msg == WM_TIMER && wp == UPDATE_TIMER {
                if state.borrow().runtime.is_none() { updates.borrow_mut().poll(); }
                if !updates.borrow().busy() { unsafe { KillTimer(hwnd, UPDATE_TIMER); } }
                scene_key = None;
                common::invalidate(hwnd);
                return Some(0);
            }
            if msg == REFRESH_STARTUP {
                if let Err(error) = start_login_operation(&mut startup, hwnd, crate::startup::Request::AUTO_REFRESH) {
                    window::error_for(hwnd, &error);
                }
                return Some(0);
            }
            if msg == WM_TIMER && wp == STARTUP_TIMER {
                if let Some(error) = startup.poll() { window::error_for(hwnd, &error); }
                if !startup.needs_poll() { unsafe { KillTimer(hwnd, STARTUP_TIMER); } }
                scene_key = None;
                common::invalidate(hwnd);
                return Some(0);
            }
            if msg == WM_TIMER && wp == FONT_LOAD_TIMER {
                if let Some(load) = &font_load {
                    match load.poll() {
                        Err(std::sync::mpsc::TryRecvError::Empty) => return Some(0),
                        result => {
                            font_load_failed = result.is_err();
                            all_fonts = result.unwrap_or_default();
                            font_choices = filter_fonts(&all_fonts, &native_editor::text(font_editor.hwnd));
                            fonts_loaded = true; font_load = None; scene_key = None;
                        }
                    }
                }
                unsafe { KillTimer(hwnd, FONT_LOAD_TIMER); }
                common::invalidate(hwnd);
                return Some(0);
            }
            if page == 11 && !fonts_loaded && font_load.is_none() && msg == WM_PAINT {
                match fonts::CandidateLoad::start() {
                    Ok(load) => {
                        if unsafe { SetTimer(hwnd, FONT_LOAD_TIMER, 100, None) } != 0 { font_load = Some(load); }
                        else { fonts_loaded = true; font_load_failed = true; }
                    }
                    Err(_) => { fonts_loaded = true; font_load_failed = true; }
                }
                scene_key = None;
            }
            if let Some(result) = theme::handle_system_message(hwnd, msg, surface.as_ref(), || {
                resolved_theme = None;
                scene_key = None;
            }) {
                if msg == WM_FONTCHANGE {
                    font_load = None;
                    fonts_loaded = false;
                    font_load_failed = false;
                    all_fonts.clear();
                    font_choices = filter_fonts(&all_fonts, &native_editor::text(font_editor.hwnd));
                    scroll_offset = 0.0;
                    scroll_target = 0.0;
                    scroll_motion = ToggleMotion::settled(0.0, std::time::Instant::now());
                    focus = None;
                    return Some(result);
                }
                // Preserve default processing of native settings and power messages.
                if msg == composition::SYSTEM_EFFECTS_CHANGED { return Some(result); }
            }
            if msg == crate::i18n::CHANGED {
                scene_key = None;
                plugin_dirty = true;
                font_load = None; fonts_loaded = false; font_load_failed = false;
                all_fonts.clear(); font_choices.clear();
                // Keep the query and page position. The new language's background
                // scan reapplies the current query when its results arrive.
                unsafe { KillTimer(hwnd, FONT_LOAD_TIMER); }
                focus = None;
                hover = None;
                pressed = None;
                scroll_drag = None;
                toggle_motion.clear();
                unsafe {
                    SetWindowTextW(hwnd, crate::i18n::wide("ui-luciddesk-settings"));
                    common::invalidate(hwnd);
                }
                return Some(0);
            }
            if msg == WM_COMMAND && !font_editor.hwnd.is_null() && lp == font_editor.hwnd as isize
                && (wp >> 16) as u32 == EN_CHANGE {
                let query = native_editor::text(font_editor.hwnd);
                font_choices = filter_fonts(&all_fonts, &query);
                 scroll_offset = 0.0; scroll_target = 0.0;
                scroll_motion = ToggleMotion::settled(0.0, std::time::Instant::now());
                scene_key = None;
                common::invalidate(hwnd);
                return Some(0);
            }
            if let Some((percentage, text)) = &mut style_input {
                if msg == WM_CHAR {
                    if wp == 8 { text.pop(); }
                    else if let Some(c) = char::from_u32(wp as u32) {
                        if (c.is_ascii_hexdigit() || c == '#' || c == '%') && text.len() < 8 { text.push(c); }
                    }
                    scene_key = None;
                    common::invalidate(hwnd);
                    return Some(0);
                }
                if msg == WM_KEYDOWN {
                    if wp == VK_ESCAPE as usize { style_input = None; }
                    else if wp == VK_RETURN as usize {
                        if let Some(value) = edited_solid(appearance.1, *percentage, text) {
                            if let Err(error) = handle(&state, selected, Event::Material(value)) { window::error_for(hwnd, &error); }
                            style_input = None;
                        } else { window::error_for(hwnd, crate::i18n::text("ui-enter-a-six-digit-hex-color-or-a-percentage-from-0-to-100")); }
                    } else { return Some(0); }
                    scene_key = None;
                    common::invalidate(hwnd);
                    return Some(0);
                }
                if msg == WM_LBUTTONDOWN { style_input = None; scene_key = None; }
            }
            if msg == PREPARE_REVEAL {
                if wp != 0 {
                    prepared_reveal = PreparedReveal::start(hwnd, surface.as_ref());
                    if prepared_reveal.is_none() {
                        show_prepared_window(hwnd, &show_prepared);
                    }
                } else {
                    reveal = PendingReveal::start(hwnd, surface.as_ref());
                }
                program_probes.sync(hwnd, page, msg, wp);
                return Some(0);
            }
            if msg == WM_TIMER && wp == REVEAL_TIMER {
                if let Some(pending) = &mut prepared_reveal {
                    if !pending.tick(hwnd, &show_prepared, surface.as_ref()) {
                        prepared_reveal = None;
                    }
                } else if let Some(pending) = &mut reveal
                    && !pending.tick(hwnd, surface.as_ref())
                {
                    reveal = None;
                }
                program_probes.sync(hwnd, page, msg, wp);
                return Some(0);
            }
            let requested_page = match msg {
                SELECT_PLUGIN => {
                    let Some(id) = PLUGIN_SELECTION.with(|pending| pending.borrow_mut().take()) else {
                        return Some(0);
                    };
                    selected_plugin = Some(id);
                    plugin_dirty = true;
                    Some(15)
                }
                SELECT_PANEL => {
                    if wp != 0 { selected = PanelId::new(wp as u64); }
                    Some(lp as usize)
                }
                #[cfg(test)]
                SELECT_TEST_PAGE => Some(wp),
                #[cfg(test)]
                INSPECT_PAGE => return Some(if selected_plugin.is_some() { -1 } else { page as isize }),
                _ => None,
            };
            if let Some(target) = requested_page {
                // Selecting another panel on the same page preserves its scroll and editor.
                if msg != SELECT_PANEL || page != target || selected_plugin.is_some() {
                    if msg == SELECT_PANEL {
                        selected_plugin = None;
                        plugin_document = None;
                    }
                    page = target;
                    program_probes.sync(hwnd, page, msg, wp);
                    sync_backup_page(&state, page_before, page, &mut reload_succeeded);
                    scene_key = None;
                    scroll_offset = 0.0;
                    scroll_target = 0.0;
                    scroll_motion = ToggleMotion::settled(0.0, std::time::Instant::now());
                    focus = None;
                    if msg != SELECT_PLUGIN { hover = None; }
                    if matches!(msg, SELECT_PANEL | SELECT_PLUGIN) {
                        reveal_navigation = true;
                        recording_peek = false;
                        recording_show_panels = false;
                        style_input = None;
                    }
                    if msg == SELECT_PANEL && page == GENERAL_PAGE
                        && let Err(error) = start_login_operation(&mut startup, hwnd, crate::startup::Request::AUTO_REFRESH)
                    {
                        window::error_for(hwnd, &error);
                    }
                }
                common::invalidate(hwnd);
                return Some(0);
            }
            if msg == WM_CLOSE {
                icon_tip = None;
                if !lifecycle::close(&state, hwnd, &mut pending_styles) {
                    unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0); }
                }
                return Some(0);
            }
            if msg == WM_DESTROY {
                motion_timer_running = false;
                unsafe {
                    KillTimer(hwnd, CONTROL_MOTION_TIMER);
                    KillTimer(hwnd, UPDATE_TIMER);
                    KillTimer(hwnd, STARTUP_TIMER);
                    KillTimer(hwnd, SELECT_SETTING_TIMER);
                    KillTimer(hwnd, FONT_LOAD_TIMER);
                    KillTimer(hwnd, REVEAL_TIMER);
                }
                return Some(0);
            }
            let scale = common::scale(hwnd);
            if msg == WM_NCHITTEST {
                let mut point = common::point(lp);
                let bounds = common::client(hwnd);
                unsafe { ScreenToClient(hwnd, &raw mut point); }
                return Some(frame_hit(
                    point.x as f32 / scale,
                    point.y as f32 / scale,
                    bounds.right as f32 / scale,
                    bounds.bottom as f32 / scale,
                    unsafe { IsZoomed(hwnd) } != 0,
                ) as isize);
            }
            if msg == WM_GETMINMAXINFO {
                unsafe {
                    let info = &mut *(lp as *mut MINMAXINFO);
                    info.ptMinTrackSize.x = (800.0 * scale) as i32;
                    info.ptMinTrackSize.y = (MIN_HEIGHT * scale) as i32;
                    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                    let mut metrics = MONITORINFO {
                        cbSize: size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if GetMonitorInfoW(monitor, &raw mut metrics) != 0 {
                        info.ptMinTrackSize.x = info
                            .ptMinTrackSize
                            .x
                            .min(metrics.rcWork.right - metrics.rcWork.left);
                        info.ptMinTrackSize.y = info
                            .ptMinTrackSize
                            .y
                            .min(metrics.rcWork.bottom - metrics.rcWork.top);
                        info.ptMaxPosition.x = metrics.rcWork.left - metrics.rcMonitor.left;
                        info.ptMaxPosition.y = metrics.rcWork.top - metrics.rcMonitor.top;
                        info.ptMaxSize.x = metrics.rcWork.right - metrics.rcWork.left;
                        info.ptMaxSize.y = metrics.rcWork.bottom - metrics.rcWork.top;
                    }
                }
                return Some(0);
            }
            if msg == WM_DPICHANGED {
                let _ = crate::app_icon::apply(hwnd);
                if lp != 0 { common::position(hwnd, unsafe { &*(lp as *const RECT) }, 0); }
                return Some(0);
            }
            if msg == WM_SETCURSOR && (lp as u16) as u32 == HTCLIENT && page == 11 {
                if let Some(scene) = cached_scene.as_ref() {
                    let mut point = windows_sys::Win32::Foundation::POINT::default();
                    unsafe { GetCursorPos(&raw mut point); ScreenToClient(hwnd, &raw mut point); }
                    let x = point.x as f32 / scale;
                    let y = point.y as f32 / scale;
                    if font_search_hit(scene, x, y) {
                        let clear = scene.controls.iter().any(|c| matches!(c.action, Action::FontSearch)
                            && c.selected && x >= c.bounds.right - 40.0);
                        unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), if clear { IDC_ARROW } else { IDC_IBEAM })); }
                        return Some(1);
                    }
                }
            }
            // Hook synchronization can repaint/activate this window while the
            // workspace is mutably borrowed. Render the last complete snapshot
            // during that reentry; unrelated native messages need no snapshot.
            if !matches!(
                msg,
                WM_PAINT
                    | SELECT_SETTING
                    | WM_SIZE
                    | WM_ACTIVATE
                    | WM_ACTIVATEAPP
                    | WM_WINDOWPOSCHANGED
                    | WM_SHOWWINDOW
                    | WM_MOUSEWHEEL
                    | WM_MOUSEMOVE
                    | WM_MOUSELEAVE
                    | WM_NCMOUSEMOVE
                    | WM_LBUTTONDOWN
                    | WM_LBUTTONUP
                    | WM_CAPTURECHANGED
                    | WM_CANCELMODE
                    | WM_KEYDOWN
                    | WM_SYSKEYDOWN
            ) {
                return None;
            }
            let mut snapshot_changed = false;
            if fonts::with_family(|family| painter_family != family) || painter_language != crate::i18n::language() {
                if let Ok(fresh) = Painter::new() {
                    painter = fresh;
                    painter_family = fonts::family();
                    painter_language = crate::i18n::language();
                    snapshot_changed = true;
                }
            }
            if msg == WM_ACTIVATE && wp & 0xffff != WA_INACTIVE as usize {
                preference_revision = None;
                plugin_dirty = true;
            }
            let available = if let Ok(state) = state.try_borrow() {
                if panels != state.workspace.panels() {
                    panels = state.workspace.panels().to_vec();
                    snapshot_changed = true;
                }
                desktop_connected = state.session.is_some();
                if matches!(page, 6 | 9 | 10) {
                    let fresh = recovery::view(&state);
                    snapshot_changed |= fresh != backup_view;
                    backup_view = fresh;
                    backup_offset = clamp_backup_offset(backup_offset, backup_view.records.len());
                }
                let revision = state.store.change_count();
                if preference_revision != Some(revision) {
                    #[cfg(test)]
                    { snapshot_reads += 1; }
                    preference_revision = Some(revision);
                    let previous = (cli_enabled, auto_check_updates, desktop_double_click, backup_policy,
                        folder_defaults, layout_defaults, folder_entry_mode, show_panels_enabled,
                        show_panels_shortcut, classification_summary);
                    search_enabled = everything_settings::configured_enabled(&state.store).unwrap_or(search_enabled);
                    cli_enabled = control::enabled(&state.store);
                    auto_check_updates = crate::updates::automatic_enabled(&state.store);
                    desktop_double_click = desktop_toggle::enabled(&state.store);
                    backup_policy = recovery::Policy::load(&state.store).unwrap_or(backup_policy);
                    folder_defaults = folder::Defaults::load(&state.store).unwrap_or_default();
                    layout_defaults = layout_defaults::Mode::load(&state.store).unwrap_or_default();
                    folder_entry_mode = folder::EntryMode::load(&state.store).unwrap_or_default();
                    show_panels_enabled = show_hotkey::enabled(&state.store);
                    show_panels_shortcut = show_hotkey::settings(&state.store);
                    classification_summary = classification::summary(&state.store);
                    let language = state.store.preference("language").ok().flatten().unwrap_or_else(|| "system".into());
                    snapshot_changed |= chosen_language != language;
                    chosen_language = language;
                    snapshot_changed |= previous != (cli_enabled, auto_check_updates, desktop_double_click, backup_policy,
                        folder_defaults, layout_defaults, folder_entry_mode, show_panels_enabled,
                        show_panels_shortcut, classification_summary);
                }
                options = state.workspace.pane_options();
                appearance = state
                    .workspace
                    .appearance()
                    .or_else(|| panels.first().map(|p| (p.theme(), p.backdrop())))
                    .unwrap_or((PanelTheme::System, Backdrop::Mica));
                true
            } else {
                false
            };
            if available && std::mem::take(&mut plugin_dirty) {
                if let Some(id) = &selected_plugin {
                    if plugin_content::pages().iter().any(|plugin| &plugin.id == id) {
                        plugin_document = Some((id.clone(), plugin_content::load(id)));
                    } else {
                        selected_plugin = None;
                        page = 15;
                        plugin_document = None;
                        scroll_offset = 0.0;
                        scroll_target = 0.0;
                        scroll_motion = ToggleMotion::settled(0.0, std::time::Instant::now());
                    }
                } else {
                    plugin_document = None;
                }
                snapshot_changed = true;
            }
            let at = panels.iter().position(|p| p.id() == selected).unwrap_or(0);
            let panel = panels.get(at);
            if let Some(p) = panel {
                selected = p.id();
            }
            let dark = match resolved_theme {
                Some((mode, dark)) if mode == appearance.0 => dark,
                _ => {
                    let dark = theme::is_dark(appearance.0);
                    resolved_theme = Some((appearance.0, dark));
                    dark
                }
            };
            theme::set_message_appearance(appearance.0, appearance.1);
            let bounds = common::client(hwnd);
            let (w, h) = (bounds.right as f32 / scale, bounds.bottom as f32 / scale);
            let maximized = unsafe { IsZoomed(hwnd) } != 0;
            let startup_state = startup.state();
            let startup_busy = startup.busy();
            let key = (
                w.to_bits(),
                h.to_bits(),
                page,
                selected,
                appearance,
                options,
                peek::settings(),
                (recording_peek,
                    recording_show_panels, show_panels_enabled,
                    show_panels_shortcut, show_hotkey::status()),
                maximized,
                search_enabled,
                (desktop_connected, (interface_flags::display_preferences(), snap::gap(), luciddesk_diagnostics::level()),
                    (page == 5).then(|| updates.borrow().status()), startup_state, startup_busy,
                    classification_summary, navigation_offset.to_bits(), reload_succeeded.get()),
            );
            if scroll_page != page {
                scroll_offset = 0.0;
                scroll_target = 0.0;
                scroll_motion = ToggleMotion::settled(0.0, std::time::Instant::now());
                scroll_page = page;
                reveal_navigation = true;
            }
            if msg == WM_SIZE { reveal_navigation = true; }
            let scroll_animate = !cfg!(test) && scrollbar::animations_enabled();
            let value = scroll_motion.retarget_with_duration(
                scroll_target,
                std::time::Instant::now(),
                scroll_animate,
                std::time::Duration::from_millis(240),
            );
            let scroll_playing = (value - scroll_target).abs() > 0.01;
            let visual_scroll = if scroll_playing { value } else { scroll_target };
            if (visual_scroll - scroll_offset).abs() > 0.001 {
                scroll_offset = visual_scroll;
                scene_key = None;
            }
            let scene_changed = snapshot_changed || scene_key.as_ref() != Some(&key);
            if scene_changed {
                if let Some(tip) = &mut icon_tip {
                    tip.hide();
                }
                let mut body = if let Some(id) = &selected_plugin {
                    layout::plugin_scene(w, h - TITLE_HEIGHT, id, appearance, options)
                } else { scene(
                        w,
                        h - TITLE_HEIGHT,
                        page,
                        search_enabled,
                        appearance,
                        options,
                    ) };
                if let Some(id) = &selected_plugin {
                    if let Some((loaded, document)) = &plugin_document && loaded == id {
                        plugin_content::draw(&mut body, w, id, document.clone());
                    }
                } else if page == 15 {
                    plugin_page::draw(&mut body, w);
                }
                if page == GENERAL_PAGE {
                    layout::general(&mut body, w, layout::GeneralSettings {
                        startup: startup_state,
                        startup_busy,
                        desktop_double_click,
                        show_panels_enabled,
                        show_panels_shortcut,
                        cli_enabled,
                        skill_prompt_copied,
                        language: &chosen_language,
                    });
                }
                if page == 1 {
                    layout::desktop_defaults(&mut body, w, layout_defaults);
                    layout::panel_reset(&mut body, w);
                }
                if page == 16 {
                    classification::settings_entry(&mut body, w, classification_summary);
                }
                if page == 11 { layout::fonts_status(&mut body, w, &font_choices, if !fonts_loaded { Some("font-loading") } else if font_load_failed { Some("font-load-failed") } else { None }); }
                if page == 8 { layout::folder_defaults(&mut body, w, folder_defaults, folder_entry_mode); }
                if matches!(page,6|9|10) {
                    if page == 9 {
                        layout::backup_history(&mut body, w, &backup_view, backup_offset);
                    } else {
                        layout::backup_page(&mut body, w, &backup_view, backup_policy, page == 10, reload_succeeded.get());
                    }
                }
                if page == 5 {
                    layout::about_updates(&mut body, w, desktop_connected, diagnostics_copied, &updates.borrow(), auto_check_updates);
                }
                let mut full = with_titlebar(body, w, maximized);
                full.scroll_to(w, h, &mut scroll_offset);
                if scroll_target > full.scroll_max { scroll_target = full.scroll_max; }
                if !scroll_playing && (scroll_offset - scroll_target).abs() < 0.01 { scroll_offset = scroll_target; }
                if std::mem::take(&mut reveal_navigation) { full.reveal_navigation(&mut navigation_offset); }
                full.scroll_navigation(&mut navigation_offset);
                if page == GENERAL_PAGE && let Some(old) = &cached_scene {
                    focus = focus.and_then(|index| full.general_focus(old, index));
                    if focus.is_none() { keyboard_focus = false; }
                    pressed = pressed.filter(|&index| full.general_pointer_still_valid(old, index));
                    hover = hover.filter(|&index| full.general_pointer_still_valid(old, index));
                }
                // Conditional controls can move another switch into the same slot.
                // Keep motion only for the same toggle at the same location.
                toggle_motion.retain(|index, _| {
                    cached_scene.as_ref().and_then(|old| old.controls.get(*index))
                        .zip(full.controls.get(*index))
                        .is_some_and(|(old, new)| old.same_toggle(new))
                });
                cached_scene = Some(full);
                scene_key = Some(key);
            }
            if recording_peek || recording_show_panels {
                for control in &mut cached_scene.as_mut().unwrap().controls {
                    if (recording_peek && matches!(control.action, Action::PeekShortcut)) || (recording_show_panels && matches!(control.action, Action::ShowPanelsShortcut)) { control.label = crate::i18n::text("ui-press-a-shortcut").into(); }
                }
            }
            if let Some((percentage, text)) = &style_input {
                for control in &mut cached_scene.as_mut().unwrap().controls {
                    if matches!(control.action, Action::StyleInput(p) if p == *percentage) { control.label = format!("{text}|"); }
                }
            }
            for control in &mut cached_scene.as_mut().unwrap().controls {
                if matches!(control.action, Action::FontSearch) {
                    let empty = font_editor.hwnd.is_null() || unsafe { GetWindowTextLengthW(font_editor.hwnd) } == 0;
                    let focused = !font_editor.hwnd.is_null() && unsafe { GetFocus() } == font_editor.hwnd;
                    control.selected = !empty;
                    control.label = if empty && !focused { crate::i18n::text("font-search").into() } else { String::new() };
                }
            }
            let scene = cached_scene.as_ref().unwrap();
            if !font_editor.sync(hwnd, page, scene, scale, dark) { return Some(0); }

            let interaction_before = (hover, focus, keyboard_focus, pressed, scroll_hover);
            let mut activate = None;
            let mut radius_change = None;
            let mut snap_gap_change = None;
            let mut grid_change = None;
            let mut opacity_change = None;
            let mut strength_change = None;
            let mut channel_change = None;
            match msg {
                SELECT_SETTING => {}
                WM_MOUSEWHEEL if scene.viewport.is_some() => {
                    let mut pointer = common::point(lp);
                    unsafe { ScreenToClient(hwnd, &raw mut pointer); }
                    let delta = ((wp >> 16) as u16 as i16) as f32 / 120.0;
                    if pointer.x as f32 / scale < Tokens::content_x() {
                        navigation_offset = (navigation_offset - delta * 64.0).clamp(0.0, scene.navigation_max);
                        scene_key = None; hover = None; pressed = None;
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    scroll_target = (scroll_target - delta * 64.0).clamp(0.0, scene.scroll_max);
                    if !scroll_animate || !scrollbar::animations_enabled() {
                        scroll_offset = scroll_target;
                        scroll_motion = ToggleMotion::settled(scroll_target, std::time::Instant::now());
                    }
                    scene_key = None; hover = None; pressed = None;
                    common::invalidate(hwnd);
                    return Some(0);
                }
                WM_PAINT => {
                    let now = std::time::Instant::now();
                    let enabled = scrollbar::animations_enabled();
                    toggle_positions.clear();
                    let mut animating = scroll_playing;
                    for (i, control) in scene.controls.iter().enumerate().filter(|(_, c)| c.is_toggle())
                    {
                        let to = if control.selected { 1.0 } else { 0.0 };
                        let motion = toggle_motion.entry(i).or_insert_with(|| ToggleMotion::settled(to, now));
                        let value = motion.retarget(to, now, enabled);
                        animating |= (value - to).abs() > 0.0001;
                        toggle_positions.insert(i, value);
                    }
                    let (motion, playing) = interface_motion.frame(scene, motions::MotionInput {
                        hover,
                        pressed,
                        scrollbar: scroll_drag.map(|(navigation, _)| usize::from(navigation)).or(scroll_hover),
                        now,
                        enabled,
                    });
                    animating |= playing;
                    let should_tick = animating
                        && unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 };
                    unsafe {
                        if should_tick != motion_timer_running {
                            motion_timer_running = should_tick
                                && SetTimer(hwnd, CONTROL_MOTION_TIMER, USER_TIMER_MINIMUM, None) != 0;
                            if !motion_timer_running { KillTimer(hwnd, CONTROL_MOTION_TIMER); }
                        }
                    }
                    unsafe {
                        let mut ps = PAINTSTRUCT::default();
                        BeginPaint(hwnd, &raw mut ps);
                        EndPaint(hwnd, &raw const ps);
                    }
                    if bounds.right > 0 && bounds.bottom > 0 {
                        paint_recovery.paint(hwnd, &mut surface, "pane.settings", |surface| -> windows::core::Result<bool> {
                            if surface.is_none() {
                                *surface = Some(composition::Surface::new_settings(
                                    windows::Win32::Foundation::HWND(hwnd),
                                )?);
                            }
                            let surface = surface.as_mut().unwrap();
                            surface.theme(windows::Win32::Foundation::HWND(hwnd), dark);
                            surface.material(windows::Win32::Foundation::HWND(hwnd), settings_backdrop(appearance.1, dark))?;
                            let Some(target) =
                                surface.try_begin_settings_frame(
                                    bounds.right as u32, bounds.bottom as u32,
                                    scene.window_border_radius, scale,
                                )? else {
                                    return Ok(false);
                                };
                            painter.paint_animated(
                                &target,
                                &scene,
                                w,
                                h,
                                scale,
                                dark,
                                surface.native,
                                hover,
                                if keyboard_focus { focus } else { None },
                                &toggle_positions,
                                motion,
                                surface.has_composition_clip(),
                            )?;
                            surface.end_frame()?;
                            Ok(true)
                        });
                    }
                }
                WM_SIZE => {
                    hover = None;
                }
                WM_ACTIVATE => {
                    scene_key = None;
                    if wp & 0xffff == WA_INACTIVE as usize {
                        hover = None;
                        scroll_hover = None;
                        pressed = None;
                        keyboard_focus = false;
                    }
                }
                WM_ACTIVATEAPP => {
                    // Owned flyouts activate/deactivate this HWND without leaving
                    // the application. Only an external application switch needs
                    // to recheck changes made in Windows startup settings.
                    if wp != 0 && page == GENERAL_PAGE {
                        if let Err(error) = start_login_operation(&mut startup, hwnd, crate::startup::Request::AUTO_REFRESH) { window::error_for(hwnd, &error); }
                        scene_key = None;
                    }
                }
                WM_MOUSELEAVE | WM_NCMOUSEMOVE => {
                    hover = None;
                    scroll_hover = None;
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                    if msg == WM_MOUSEMOVE {
                        unsafe {
                            let mut tracking = TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            TrackMouseEvent(&raw mut tracking);
                        }
                    }
                    let point = common::point(lp);
                    let x = point.x as f32 / scale;
                    let y = point.y as f32 / scale;
                    scroll_hover = motions::scrollbar_at(scene, x, y);
                    if msg == WM_LBUTTONDOWN && !font_editor.hwnd.is_null() && font_search_hit(scene, x, y) {
                        if scene.controls.iter().any(|c| matches!(c.action, Action::FontSearch) && c.selected && x >= c.bounds.right - 40.0) {
                            unsafe { SetWindowTextW(font_editor.hwnd, windows_sys::w!("")); SetFocus(font_editor.hwnd); }
                            font_choices = all_fonts.clone(); scroll_offset = 0.0; scroll_target = 0.0;
                            scroll_motion = ToggleMotion::settled(0.0, std::time::Instant::now());
                            scene_key = None;
                            common::invalidate(hwnd);
                            return Some(0);
                        }
                        // Color-keyed EDIT pixels hit the owner; forward the click so
                        // the native editor can position the caret and capture dragging.
                        focus = scene.controls.iter().position(|c| matches!(c.action, Action::FontSearch));
                        let mut point = common::point(lp);
                        unsafe {
                            MapWindowPoints(hwnd, font_editor.hwnd, &raw mut point, 1);
                            SetFocus(font_editor.hwnd);
                            SendMessageW(font_editor.hwnd, WM_LBUTTONDOWN, wp,
                                ((point.x as u16 as u32) | ((point.y as u16 as u32) << 16)) as isize);
                        }
                        return Some(0);
                    }
                    for (navigation, scrollbar, viewport) in [
                        (false, scene.scrollbar(), scene.viewport),
                        (true, scene.navigation_scrollbar(), scene.navigation_viewport),
                    ] {
                        if let (Some(scrollbar), Some(viewport)) = (scrollbar, viewport) {
                            if msg == WM_LBUTTONDOWN && x >= viewport.right - luciddesk_window::controls::Scrollbar::GUTTER && contains(&viewport, x, y) {
                                scroll_drag = Some((navigation, scrollbar.grab(y)));
                                unsafe { SetCapture(hwnd); }
                            }
                            if let Some((_, grab)) = scroll_drag.filter(|(kind, _)| *kind == navigation) {
                                let offset = scrollbar.drag_to(y, grab);
                                if navigation { navigation_offset = offset; } else {
                                    scroll_offset = offset;
                                    scroll_target = offset;
                                    scroll_motion = ToggleMotion::settled(offset, std::time::Instant::now());
                                }
                                if msg == WM_LBUTTONUP { scroll_drag = None; unsafe { ReleaseCapture(); } }
                                scene_key = None; hover = None; pressed = None;
                                common::invalidate(hwnd);
                                return Some(0);
                            }
                        }
                    }
                    let hit = scene
                        .controls
                        .iter()
                        .position(|c| c.enabled && scene.accepts_pointer(c, x, y));
                    if msg == WM_MOUSEMOVE && (hit != hover || scene_changed) {
                        let icon = hit.and_then(|index| scene.controls.get(index))
                            .filter(|control| matches!(control.kind, ControlKind::IconButton(_)));
                        if let Some(control) = icon {
                            if icon_tip.is_none() {
                                icon_tip = super::super::tooltip::Tooltip::new(hwnd);
                            }
                            if let Some(tip) = &mut icon_tip {
                                let bounds = control.bounds;
                                tip.show(&control.label, RECT {
                                    left: (bounds.left * scale).round() as i32,
                                    top: (bounds.top * scale).round() as i32,
                                    right: (bounds.right * scale).round() as i32,
                                    bottom: (bounds.bottom * scale).round() as i32,
                                });
                            }
                        } else if let Some(tip) = &mut icon_tip {
                            tip.hide();
                        }
                    }
                    hover = hit;
                    if msg == WM_LBUTTONDOWN {
                        pressed = hit;
                        focus = hit;
                        keyboard_focus = false;
                        unsafe {
                            SetFocus(hwnd);
                            SetCapture(hwnd);
                        }
                    }
                    if let Some(control) = pressed.and_then(|i| scene.controls.get(i)) {
                        if let Action::Channel(channel, _) = control.action {
                            let fraction = controls::slider_fraction(control.bounds, x);
                            channel_change = Some((channel, (fraction * 255.0).round() as u8));
                        }
                        if matches!(control.action, Action::Strength(_)) {
                            strength_change = Some((controls::slider_fraction(control.bounds, x) * 100.0).round() as u8);
                        }
                        if matches!(control.action, Action::Opacity(_)) {
                            opacity_change = Some((controls::slider_fraction(control.bounds, x) * 100.0).round() as u8);
                        }
                        if let Action::GridSize(_) = control.action {
                            let fraction = controls::slider_fraction(control.bounds, x);
                            grid_change = Some(grid_slider_value(fraction));
                        }
                        if matches!(control.action, Action::SnapGap(_)) {
                            snap_gap_change = Some((controls::slider_fraction(control.bounds, x) * snap::MAX_GAP as f32).round() as u32);
                        }
                        if matches!(control.action, Action::Radius(_)) {
                            radius_change = Some(radius_from_pointer(control.bounds, x));
                        }
                    }
                    if msg == WM_LBUTTONUP {
                        if pressed.take() == hit {
                            activate = hit;
                        }
                        unsafe {
                            ReleaseCapture();
                        }
                    }
                }
                WM_CAPTURECHANGED | WM_CANCELMODE => {
                    scroll_drag = None;
                    pressed = None;
                }
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    if recording_show_panels {
                        if lp & (1 << 30) != 0 { return Some(0); }
                        let key = wp as u16;
                        if matches!(key, VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN | VK_RWIN) { return Some(0); }
                        if key != VK_ESCAPE {
                            let value = show_hotkey::Shortcut { key, modifiers: peek::modifier_bits(&keyboard::Modifiers::current()) };
                            let result = show_hotkey::save(&state.borrow().store, value);
                            if let Err(error) = result { window::error_for(hwnd, &error); return Some(0); }
                        }
                        recording_show_panels = false;
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    if recording_peek {
                        if lp & (1 << 30) != 0 { return Some(0); }
                        let key = wp as u16;
                        if matches!(key, VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN | VK_RWIN) { return Some(0); }
                        if key != VK_ESCAPE {
                            let bits = peek::modifier_bits(&keyboard::Modifiers::current());
                            if !peek::valid_shortcut(key, bits) {
                                window::error_for(hwnd, crate::i18n::text("ui-shortcut-conflicts-or-is-unsupported-use-letters-digits-function-key"));
                                return Some(0);
                            }
                            let mut value = peek::settings(); value.key = key; value.modifiers = bits;
                            let saved = peek::save(&state.borrow().store, value);
                            if let Err(error) = saved { window::error_for(hwnd, &error); }
                        }
                        recording_peek = false;
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    let open_combo = focus.and_then(|i| scene.controls.get(i))
                        .is_some_and(|c| c.enabled && matches!(c.kind, ControlKind::Combo))
                        && (wp == VK_F4 as usize || (msg == WM_SYSKEYDOWN && wp == VK_DOWN as usize));
                    if msg == WM_SYSKEYDOWN && !open_combo { return None; }
                    if wp == VK_ESCAPE as usize {
                        if page == 7 {
                            page = 0; scene_key = None; focus = None;
                            common::invalidate(hwnd);
                            return Some(0);
                        }
                        unsafe {
                            PostMessageW(hwnd, WM_CLOSE, 0, 0);
                        }
                        return Some(0);
                    }
                    if let Some(control) = focus.and_then(|i| scene.controls.get(i)) {
                        if let Action::Channel(channel, value) = control.action {
                            channel_change = match wp as u16 {
                                VK_LEFT => Some(value.saturating_sub(1)), VK_RIGHT => Some(value.saturating_add(1)),
                                VK_HOME => Some(0), VK_END => Some(255), _ => None,
                            }.map(|value| (channel, value));
                        }
                        if let Action::Strength(value) = control.action {
                            strength_change = match wp as u16 {
                                VK_LEFT => Some(value.saturating_sub(1)), VK_RIGHT => Some((value + 1).min(100)),
                                VK_HOME => Some(0), VK_END => Some(100), _ => None,
                            };
                        }
                        if let Action::Opacity(value) = control.action {
                            opacity_change = match wp as u16 {
                                VK_LEFT => Some(value.saturating_sub(1)), VK_RIGHT => Some((value + 1).min(100)),
                                VK_HOME => Some(0), VK_END => Some(100), _ => None,
                            };
                        }
                        if let Action::GridSize(value) = control.action {
                            let range = grid_range();
                            grid_change = match wp as u16 {
                                VK_LEFT => Some((value - 1.0).max(range.0)),
                                VK_RIGHT => Some((value + 1.0).min(range.1)),
                                VK_HOME => Some(range.0), VK_END => Some(range.1), _ => None,
                            };
                        }
                        if let Action::SnapGap(value) = control.action {
                            snap_gap_change = match wp as u16 {
                                VK_LEFT => Some(value.saturating_sub(1)),
                                VK_RIGHT => Some((value + 1).min(snap::MAX_GAP)),
                                VK_HOME => Some(0), VK_END => Some(snap::MAX_GAP), _ => None,
                            };
                        }
                        if let Action::Radius(value) = control.action {
                            radius_change = match wp as u16 {
                                VK_LEFT => Some((value - 0.1).max(0.0)),
                                VK_RIGHT => Some((value + 0.1).min(24.0)),
                                VK_HOME => Some(0.0),
                                VK_END => Some(24.0),
                                _ => None,
                            };
                        }
                    }
                    if scene.viewport.is_some() && (wp == VK_NEXT as usize || wp == VK_PRIOR as usize) {
                        let step = scene.viewport.unwrap().bottom - scene.viewport.unwrap().top - 16.0;
                        let next = (scroll_target + if wp == VK_NEXT as usize { step } else { -step }).clamp(0.0, scene.scroll_max);
                        scroll_target = next;
                        if !scroll_animate || !scrollbar::animations_enabled() {
                            scroll_offset = next;
                            scroll_motion = ToggleMotion::settled(next, std::time::Instant::now());
                        }
                        scene_key = None;
                        common::invalidate(hwnd);
                    } else if !open_combo && (wp == VK_TAB as usize || wp == VK_DOWN as usize || wp == VK_UP as usize) {
                        keyboard_focus = true;
                        let n = scene.controls.len();
                        let backwards = wp == VK_UP as usize
                            || (wp == VK_TAB as usize
                                && unsafe { GetKeyState(VK_SHIFT as i32) } < 0);
                        focus = Some(match focus {
                            Some(i) if backwards => (i + n - 1) % n,
                            Some(i) => (i + 1) % n,
                            None => {
                                if backwards {
                                    n - 1
                                } else {
                                    0
                                }
                            }
                        });
                        for _ in 0..n {
                            if scene.controls[focus.unwrap()].enabled { break; }
                            let i = focus.unwrap();
                            focus = Some(if backwards { (i + n - 1) % n } else { (i + 1) % n });
                        }
                        if let (Some(index), Some(viewport)) = (focus, scene.viewport) {
                            let c = &scene.controls[index];
                            if matches!(c.kind, ControlKind::Navigation(_)) && let Some(viewport) = scene.navigation_viewport {
                                let delta = if c.bounds.top < viewport.top { c.bounds.top-viewport.top }
                                    else if c.bounds.bottom > viewport.bottom { c.bounds.bottom-viewport.bottom } else { 0.0 };
                                if delta != 0.0 { navigation_offset = (navigation_offset+delta).clamp(0.0, scene.navigation_max); scene_key = None; }
                            }
                            if !matches!(c.kind, ControlKind::Caption) && c.bounds.left >= Tokens::content_x() && (!scene.fixed_list() || Scene::list_row(c)) {
                                let next = focus_scroll_target(c.bounds, viewport, scene.scroll_offset, scroll_target, scene.scroll_max);
                                if next != scroll_target {
                                    scroll_target = next;
                                    if !scroll_animate || !scrollbar::animations_enabled() {
                                        scroll_offset = next;
                                        scroll_motion = ToggleMotion::settled(next, std::time::Instant::now());
                                    }
                                    scene_key = None;
                                }
                            }
                        }
                    } else if open_combo || wp == VK_SPACE as usize || wp == VK_RETURN as usize {
                        activate = focus;
                    }
                }
                _ => return None,
            }
            // Keyboard steps persist immediately; pointer gestures share one
            // preview/commit path regardless of the material property edited.
            let mut apply_material = |backdrop| {
                if msg == WM_KEYDOWN {
                    if let Err(error) = handle(&state, selected, Event::Material(backdrop)) { window::error_for(hwnd, &error); }
                } else {
                    pending_styles.material.get_or_insert(appearance.1);
                    events::preview_material(&mut state.borrow_mut(), backdrop);
                }
            };
            if let Some((channel, value)) = channel_change.filter(|_| available) {
                if let Backdrop::Solid { color, opacity } = appearance.1 {
                    let backdrop = Backdrop::Solid { color: color_channel(color, channel, value), opacity };
                    apply_material(backdrop);
                }
            }
            if let Some(value) = strength_change.filter(|_| available) {
                let backdrop = appearance.1.with_strength(value);
                apply_material(backdrop);
            }
            if let Some(value) = opacity_change.filter(|_| available) {
                if let Backdrop::Solid { color, .. } = appearance.1 {
                    let backdrop = Backdrop::Solid { color, opacity: f32::from(value) / 100.0 };
                    apply_material(backdrop);
                }
            }
            if available && matches!(msg, WM_LBUTTONUP | WM_CAPTURECHANGED | WM_CANCELMODE) {
                if let Some(original) = pending_styles.material.take() {
                    let saved = events::commit_material(&mut state.borrow_mut(), original);
                    if let Err(error) = saved { window::error_for(hwnd, &error); }
                }
            }
            if let Some(value) = grid_change.filter(|_| available) {
                if msg == WM_KEYDOWN {
                    if let Err(error) = handle(&state, selected, Event::SetIconGrid(value)) { window::error_for(hwnd, &error); }
                } else {
                    let mut owner = state.borrow_mut();
                    let options = owner.workspace.pane_options();
                    pending_styles.grid.get_or_insert(options.grid_scale);
                    events::preview_grid(&mut owner, value);
                }
            }
            if available && matches!(msg, WM_LBUTTONUP | WM_CAPTURECHANGED | WM_CANCELMODE) {
                if let Some(original) = pending_styles.grid.take() {
                    let saved = events::commit_grid(&mut state.borrow_mut(), original);
                    if let Err(error) = saved { window::error_for(hwnd, &error); }
                }
            }
            if let Some(value) = snap_gap_change.filter(|value| available && *value != snap::gap()) {
                if let Err(error) = snap::save_gap(&state.borrow().store, value) {
                    window::error_for(hwnd, &error);
                }
            }
            if let Some(radius) = radius_change.filter(|_| available && !interface_flags::effective_panel_shadow()) {
                if msg == WM_KEYDOWN {
                    if let Err(error) = handle(&state, selected, Event::SetCornerRadius(radius)) {
                        window::error_for(hwnd, &error);
                    }
                } else {
                    let mut owner = state.borrow_mut();
                    pending_styles.radius.get_or_insert(owner.workspace.pane_options().corner_radius);
                    events::preview_radius(&mut owner, radius);
                }
            }
            if available && matches!(msg, WM_LBUTTONUP | WM_CAPTURECHANGED | WM_CANCELMODE) {
                if let Some(original) = pending_styles.radius.take() {
                    let saved = events::commit_radius(&mut state.borrow_mut(), original);
                    if let Err(error) = saved {
                        window::error_for(hwnd, &error);
                    }
                }
            }
            let queued_action = if msg == SELECT_SETTING {
                controls::receive_setting_action(
                    hwnd, &action_receiver, available && state.try_borrow_mut().is_ok(), retry_setting,
                )
            } else {
                None
            };
            let clicked = activate.and_then(|i| scene.controls.get(i)).filter(|c| c.enabled);
            if let Some((action, bounds)) = queued_action.as_ref().map(|action| (action, None))
                .or_else(|| clicked.map(|c| (&c.action, Some(c.bounds))))
                .filter(|_| available)
            {
                plugin_dirty |= matches!(action, Action::Page(_) | Action::PluginPage(_) | Action::PluginAction(..) | Action::PluginEnabled(..));
                let scroll_before_action = scroll_offset;
                if actions::execute(actions::Context {
                    action_sender: &action_sender,
                    program_wake: &program_probes.wake,
                    state: &state, hwnd, selected, appearance, dark, scale, backup_view: &backup_view, font_search: font_editor.hwnd, all_fonts: &all_fonts,
                    reload_succeeded: &reload_succeeded,
                    page: &mut page,
                    selected_plugin: &mut selected_plugin,
                    focus: &mut focus,
                    hover: &mut hover,
                    backup_policy: &mut backup_policy,
                    backup_offset: &mut backup_offset,
                    scroll_offset: &mut scroll_offset,
                    folder_entry_mode: &mut folder_entry_mode,
                    folder_defaults: &mut folder_defaults,
                    layout_defaults: &mut layout_defaults,
                    style_input: &mut style_input,
                    startup: &mut startup,
                    diagnostics_copied: &mut diagnostics_copied,
                    skill_prompt_copied: &mut skill_prompt_copied,
                    updates: &updates,
                    recording_show_panels: &mut recording_show_panels,
                    recording_peek: &mut recording_peek,
                    painter: &mut painter,
                    font_choices: &mut font_choices,
                    fonts_loaded: &mut fonts_loaded,
                    font_load_failed: &mut font_load_failed,
                    toggle_motion: &mut toggle_motion,
                }, action, bounds) { scene_key = None; }
                if (scroll_offset - scroll_before_action).abs() > 0.001 {
                    scroll_target = scroll_offset;
                    scroll_motion = ToggleMotion::settled(scroll_offset, std::time::Instant::now());
                }
            }
            if page != page_before {
                program_probes.sync(hwnd, page, msg, wp);
                sync_backup_page(&state, page_before, page, &mut reload_succeeded);
            } else if matches!(page, 6 | 9) && msg == WM_ACTIVATEAPP && wp != 0 {
                recovery::refresh_history(&state);
            }
            if msg != WM_PAINT
                && (scene_changed
                    || interaction_before != (hover, focus, keyboard_focus, pressed, scroll_hover)
                    || activate.is_some()
                    || queued_action.is_some()
                    || grid_change.is_some()
                    || snap_gap_change.is_some()
                    || radius_change.is_some_and(|radius| radius != options.corner_radius)
                    || matches!(msg, WM_SIZE | WM_ACTIVATE | WM_ACTIVATEAPP | WM_TIMER))
            {
                common::invalidate(hwnd);
            }
            Some(0)
        })
        .map_err(|e| e.to_string())?;
    wake::protect_dispatch(window.hwnd() as isize)?;
    crate::app_icon::apply(window.hwnd().cast())?;
    unsafe {
        if windows_sys::Win32::UI::Shell::SetWindowSubclass(
            window.hwnd().cast(),
            Some(frame_proc),
            0x4c505346,
            0,
        ) == 0
        {
            return Err(crate::i18n::text("ui-could-not-initialize-settings-window-frame").into());
        }
        let hwnd = window.hwnd().cast();
        crate::window_visibility::prepare_canvas(hwnd);
        let dpi = common::scale(hwnd);
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
            &raw mut monitor,
        ) != 0
        {
            let work = monitor.rcWork;
            let width = ((900.0 * dpi).round() as i32).min(work.right - work.left);
            let height = ((DEFAULT_HEIGHT as f32 * dpi).round() as i32).min(work.bottom - work.top);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                work.left + (work.right - work.left - width) / 2,
                work.top + (work.bottom - work.top - height) / 2,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        if initial_page == GENERAL_PAGE {
            SendMessageW(hwnd, REFRESH_STARTUP, 0, 0);
        }
        // Prepare material and content at the final size before exposing the HWND.
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        reveal_settings_window(hwnd, &prepared);
    }
    state.borrow_mut().settings = Some(window);
    if matches!(initial_page, 6 | 9) {
        recovery::refresh_history(state);
    }
    Ok(())
}
