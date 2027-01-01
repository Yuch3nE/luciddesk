//! Settings window construction and native message dispatch.
use std::cell::Cell;
use luciddesk_ui::native_edit;
use crate::pane::window::common;
use windows_sys::Win32::Foundation::HWND;

use super::*;
use crate::error_report::error_in;

pub(super) fn clamp_backup_offset(offset: usize, total: usize) -> usize {
    if offset < total {
        offset
    } else {
        total.saturating_sub(1) / BACKUP_PAGE_SIZE * BACKUP_PAGE_SIZE
    }
}

pub(super) fn sync_backup_page(
    state: &Rc<RefCell<PaneApp>>,
    previous: usize,
    page: usize,
    maintenance: &mut Option<Rc<Cell<bool>>>,
    offset: &mut usize,
) {
    if previous == page {
        return;
    }
    // Drop outstanding reload feedback when leaving the expanded section.
    *maintenance = None;
    *offset = 0;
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
        let visible = matches!(page, 3 | 4)
            && !matches!(msg, WM_CLOSE | WM_DESTROY | WM_NCDESTROY)
            && visibility::from_message(hwnd, msg, wp).unwrap_or_else(|| visibility::drawable(hwnd));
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

pub(in crate::pane) fn show_home(state: &Rc<RefCell<PaneApp>>, source: Option<HWND>) -> Result<(), String> {
    show_from(state, PanelId::new(0), GENERAL_PAGE, source)
}

pub(in crate::pane) fn show_updates(state: &Rc<RefCell<PaneApp>>, source: HWND) -> Result<(), String> {
    show_from(state, PanelId::new(0), 5, Some(source))
}

pub(in crate::pane) fn show_plugin(state: &Rc<RefCell<PaneApp>>, id: &str) -> Result<(), String> {
    if !crate::plugins::supports(id, luciddesk_plugin_api::SETTINGS_PAGE_CAPABILITY) { return Err(format!("Plugin {id} settings are unavailable")); }
    let selected = state.borrow().workspace.panels().iter().find(|p| p.is_monitor()).map_or(PanelId::new(0), Panel::id);
    show_at(state, selected, 15)?;
    let hwnd = state.borrow().settings.as_ref().unwrap().hwnd();
    PLUGIN_SELECTION.with(|pending| *pending.borrow_mut() = Some(id.to_owned()));
    if unsafe { PostMessageW(hwnd.cast(), SELECT_PLUGIN, 0, 0) } == 0 { return Err(std::io::Error::last_os_error().to_string()); }
    Ok(())
}

pub(super) fn show_classification(state: &Rc<RefCell<PaneApp>>, source: Option<HWND>) -> Result<(), String> {
    show_from(state, PanelId::new(0), 16, source)
}

pub(super) fn show_at(state: &Rc<RefCell<PaneApp>>, id: PanelId, initial_page: usize) -> Result<(), String> {
    let source = panel_window::panel_hwnd(&state.borrow(), id);
    show_from(state, id, initial_page, source)
}

fn show_from(state: &Rc<RefCell<PaneApp>>, id: PanelId, initial_page: usize, source: Option<HWND>) -> Result<(), String> {
    PLUGIN_SELECTION.with(|pending| *pending.borrow_mut() = None);
    // Native activation synchronously dispatches messages to other panes. Do not
    // hold a shared-state borrow while showing or activating this window.
    let existing = state.borrow().settings.as_ref().map(|window| window.hwnd());
    if let Some(hwnd) = existing {
        unsafe {
            SendMessageW(hwnd.cast(), SELECT_PANEL, id.get() as usize, initial_page as isize);
        }
        activate_existing(hwnd.cast());
        return Ok(());
    }
    let screen = opening_screen(source);
    let weak = Rc::downgrade(state);
    let (mut panels, mut appearance, mut panel_theme) = {
        let state = state.borrow();
        (
            state.workspace.panels().to_vec(),
            state.workspace.appearance_or_default(),
            state.workspace.panel_theme_override(),
        )
    };
    let mut options = state.borrow().workspace.pane_options();
    let mut folder_defaults = folder::Defaults::load(&state.borrow().store).map_err(|e| e.to_string())?;
    let mut layout_defaults = layout_defaults::Mode::load(&state.borrow().store)?;
    let mut folder_entry_mode = folder::EntryMode::current(&state.borrow())?;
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
    let mut host = WindowHost::new("pane.settings")?;
    // Navigation belongs to this window, not the saved workspace or connection state.
    let mut page = initial_page;
    let mut editing_theme = false;
    let mut selected_plugin: Option<String> = None;
    let mut plugin_document: Option<(String, Result<serde_json::Value, String>)> = None;
    let mut plugin_dirty = true;
    let mut preference_revision = None;
    let mut graphics_preferences = luciddesk_core::GraphicsPreferences::default();
    let mut graphics_adapters = None;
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
    let mut hover_tip = interaction::HoverTip::default();
    let mut focus = None;
    let mut keyboard_focus = false;
    let mut pressed = None;
    let mut pending_styles = PendingStyles::default();
    let mut style_input: Option<(bool, String)> = None;
    let mut cached_scene = None;
    let mut scene_key = None;
    let mut scroll = ScrollState::default();
    let mut scroll_drag = ScrollDrag::default();
    let mut scroll_page = page;
    let mut desktop = runtime::DesktopStatus::Unavailable;
    let mut diagnostics_copied = false;
    let mut skill_prompt_copied = false;
    let mut cli_enabled = control::enabled(&state.borrow().store);
    let updates = state.borrow().runtime.as_ref().map(|r| Rc::clone(&r.updates)).unwrap_or_default();
    updates.borrow_mut().load_route(&state.borrow().store);
    let mut auto_check_updates = crate::updates::automatic_enabled(&state.borrow().store);
    let mut desktop_double_click = desktop_toggle::enabled(&state.borrow().store);
    let mut classification_config = state.borrow().store.classification_rules();
    let mut classification_page = classification::PageController::default();
    let mut startup = crate::startup::Controller::new(state.borrow().startup.clone());
    let mut backup_view = recovery::View::default();
    let mut maintenance: Option<Rc<Cell<bool>>> = None;
    let mut backup_policy = recovery::Policy::default();
    let mut backup_offset = 0usize;
    let mut timer = motions::FrameTimer::default();
    let mut toggle_motion = motions::ToggleMotions::default();
    let mut interface_motion = motions::InterfaceMotion::default();
    let mut reveal_motions = motions::RevealMotions::default();
    let mut glass_warmup = None;
    let mut scroll_hover = None;
    let prepared = Rc::clone(&host.prepared);
    let window = luciddesk_window::visibility::HiddenWindow::create(
        crate::i18n::text("ui-luciddesk-settings"), (DEFAULT_WIDTH, DEFAULT_HEIGHT), WS_OVERLAPPEDWINDOW,
        WS_EX_APPWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE, std::ptr::null_mut(),
        move |hwnd, msg, wp, lp| {
            let (msg, retry_setting) = controls::dropdown_owner_message(hwnd, msg, wp);
            if let Some(result) = host.frame_message(hwnd, msg, lp) {
                return Some(result);
            }
            #[cfg(test)]
            if msg == INSPECT_SNAPSHOT_READS {
                return Some(snapshot_reads);
            }
            #[cfg(test)]
            if msg == INSPECT_REVEAL {
                return Some(reveal_motions.is_playing() as isize);
            }
            if msg == WM_TIMER && wp == CONTROL_MOTION_TIMER {
                if timer.tick(hwnd) {
                    common::invalidate(hwnd);
                }
                return Some(0);
            }
            let probe_timer = msg == WM_TIMER && wp == PROGRAM_PROBE_TIMER;
            if msg == wake::READY {
                program_probes.wake.received();
            }
            if matches!(msg, WM_ACTIVATE | WM_CLOSE | WM_DESTROY | WM_NCDESTROY)
                || host.prepared.get() && (probe_timer || matches!(msg,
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
            if (GestureEnd::from_message(msg, wp) == Some(GestureEnd::Interrupted) && msg != WM_CLOSE)
                || matches!(msg, SELECT_PANEL | SELECT_PLUGIN | crate::i18n::CHANGED)
            {
                scroll_drag.cancel(hwnd);
                if classification_page.cancel_rule_drag(hwnd) {
                    scene_key = None;
                    common::invalidate(hwnd);
                }
                if pressed.take().is_some() {
                    common::invalidate(hwnd);
                }
                input::release_capture(hwnd);
                pending_styles.finish(&state, hwnd);
            }
            let page_before = page;
            if matches!(msg, WM_DISPLAYCHANGE | WM_DEVICECHANGE) && graphics_adapters.take().is_some() {
                scene_key = None;
                common::invalidate(hwnd);
            }
            if msg == REFRESH_SNAPSHOT {
                editing_theme = false;
                preference_revision = None;
                plugin_dirty = true;
                scene_key = None;
                program_probes.wake.notify();
                common::invalidate(hwnd);
                return Some(0);
            }
            hover_tip.on_message(msg);
            #[cfg(test)]
            if msg == INSPECT_STARTUP {
                return Some(isize::from(match wp {
                    1 => {
                        let state = startup.state();
                        state.editable()
                            || state.can_transfer()
                            || state.status == crate::startup::Status::Unknown
                    }
                    2 => host.revealing(),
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
                    crate::error_report::startup_error_in(hwnd as isize, "startup.refresh", &error);
                }
                return Some(0);
            }
            if msg == WM_TIMER && wp == STARTUP_TIMER {
                if let Some(error) = startup.poll() { crate::error_report::startup_error_in(hwnd as isize, "startup.apply", &error); }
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
                            font_choices = filter_fonts(&all_fonts, &native_edit::text(font_editor.hwnd));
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
            if let Some(result) = theme::handle_system_message(hwnd, msg, host.surface.as_ref(), || {
                resolved_theme = None;
                scene_key = None;
            }) {
                if msg == WM_FONTCHANGE {
                    font_load = None;
                    fonts_loaded = false;
                    font_load_failed = false;
                    all_fonts.clear();
                    font_choices = filter_fonts(&all_fonts, &native_edit::text(font_editor.hwnd));
                    scroll.jump(0.0);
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
                toggle_motion.clear();
                unsafe {
                    SetWindowTextW(hwnd, crate::i18n::wide("ui-luciddesk-settings"));
                    common::invalidate(hwnd);
                }
                return Some(0);
            }
            if msg == WM_COMMAND && !font_editor.hwnd.is_null() && lp == font_editor.hwnd as isize
                && (wp >> 16) as u32 == EN_CHANGE {
                let query = native_edit::text(font_editor.hwnd);
                font_choices = filter_fonts(&all_fonts, &query);
                 scroll.jump(0.0);
                scene_key = None;
                common::invalidate(hwnd);
                return Some(0);
            }
            // Native rule inputs forward navigation and submit keys after IME processing.
            let msg = if msg == CLASSIFICATION_KEY {
                let Some(index) = cached_scene.as_ref().and_then(|scene| classification_page.input_index(scene, lp as _)) else {
                    return Some(0);
                };
                focus = Some(index);
                if wp as u16 == VK_RETURN {
                    classification_page.invoke(&state, hwnd, appearance, classification::Command::Save, &mut focus, &mut hover);
                    scene_key = None;
                    return Some(0);
                }
                unsafe { SetFocus(hwnd); }
                WM_KEYDOWN
            } else {
                msg
            };
            if let Some(changed) = classification_page.handle_window_message(
                &state, hwnd, page, msg, wp, lp, cached_scene.as_ref(),
                &mut focus, &mut keyboard_focus, &mut scroll.offset,
            ) {
                if changed {
                    scroll.jump(scroll.offset);
                    scene_key = None;
                    common::invalidate(hwnd);
                }
                return Some(0);
            }
            if let Some((percentage, text)) = &mut style_input {
                if msg == WM_CHAR {
                    edit_style_char(text, wp);
                    scene_key = None;
                    common::invalidate(hwnd);
                    return Some(0);
                }
                if msg == WM_KEYDOWN {
                    if wp == VK_ESCAPE as usize { style_input = None; }
                    else if wp == VK_RETURN as usize {
                        if page == ACCENT_COLOR_PAGE {
                            let hex = text.trim().trim_prefix('#');
                            if let Some(color) = luciddesk_core::AccentColor::parse_rgb(hex) {
                                if let Err(error) = handle(
                                    &state,
                                    selected,
                                    Event::SetAccentColor(color),
                                ) {
                                    error_in(hwnd as isize, "settings.accent", &error);
                                }
                                style_input = None;
                            } else {
                                crate::error_report::input_hint(hwnd, crate::i18n::text("ui-invalid-hex-color"));
                            }
                        } else if let Some(value) = edited_solid(appearance.1, *percentage, text) {
                            if let Err(error) = handle(&state, selected, Event::Material(value)) { error_in(hwnd as isize, "settings.material", &error); }
                            style_input = None;
                        } else { crate::error_report::input_hint(hwnd, crate::i18n::text("ui-invalid-hex-color")); }
                    } else { return Some(0); }
                    scene_key = None;
                    common::invalidate(hwnd);
                    return Some(0);
                }
                if msg == WM_LBUTTONDOWN { style_input = None; scene_key = None; }
            }
            if host.reveal_message(hwnd, msg, wp) {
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
                controls::cancel_dropdown(hwnd);
                // Selecting another panel on the same page preserves its scroll and editor.
                if msg != SELECT_PANEL || page != target || selected_plugin.is_some() {
                    if msg == SELECT_PANEL {
                        selected_plugin = None;
                        plugin_document = None;
                    }
                    toggle_motion.clear();
                    page = target;
                    program_probes.sync(hwnd, page, msg, wp);
                    sync_backup_page(&state, page_before, page, &mut maintenance, &mut backup_offset);
                    if page_before == 16 && page != 16 {
                        classification_page.on_leave_page(hwnd);
                    }
                    scene_key = None;
                    scroll.jump(0.0);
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
                        crate::error_report::startup_error_in(hwnd as isize, "startup.refresh", &error);
                    }
                }
                common::invalidate(hwnd);
                return Some(0);
            }
            if msg == WM_CLOSE {
                if !lifecycle::close(&state, hwnd, &mut pending_styles) {
                    unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0); }
                }
                return Some(0);
            }
            if msg == WM_DESTROY {
                classification_page.on_leave_page(hwnd);
                glass_warmup = None;
                reveal_motions.clear();
                timer.sync(hwnd, false);
                unsafe {
                    KillTimer(hwnd, UPDATE_TIMER);
                    KillTimer(hwnd, STARTUP_TIMER);
                    KillTimer(hwnd, SELECT_SETTING_TIMER);
                    KillTimer(hwnd, FONT_LOAD_TIMER);
                    KillTimer(hwnd, REVEAL_TIMER);
                }
                return Some(0);
            }
            let scale = common::scale(hwnd);
            if msg == WM_SETCURSOR && u32::from(lp as u16) == HTCLIENT
                && matches!(page, 11 | 16)
                && let Some(scene) = cached_scene.as_ref()
            {
                let mut point = windows_sys::Win32::Foundation::POINT::default();
                unsafe { GetCursorPos(&raw mut point); ScreenToClient(hwnd, &raw mut point); }
                let x = point.x as f32 / scale;
                let y = point.y as f32 / scale;
                if page == 16 && scene.hit_test_with_rules(x, y).is_some_and(|i| {
                    matches!(scene.controls[i].action, Action::Classification(classification::Command::Input(_)))
                }) {
                    unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_IBEAM)); }
                    return Some(1);
                }
                if page == 11 && font_search_hit(scene, x, y) {
                    let clear = scene.controls.iter().any(|c| matches!(c.action, Action::FontSearch)
                        && c.selected && x >= c.bounds.right - 40.0);
                    unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), if clear { IDC_ARROW } else { IDC_IBEAM })); }
                    return Some(1);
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
            // WindowHost handles minimized paints. Position and activation
            // messages can also trigger layout. Keep queued selections flowing.
            if !matches!(msg, WM_PAINT | SELECT_SETTING) && ((msg == WM_SIZE && wp == SIZE_MINIMIZED as usize)
                || unsafe { IsIconic(hwnd) != 0 })
            {
                if msg == WM_SIZE {
                    // A focused EDIT is a separate popup. Hide it before skipping
                    // layout, which normally synchronizes its visibility.
                    font_editor.set_visible(false);
                    timer.sync(hwnd, false);
                    hover = None;
                    scroll_hover = None;
                    interface_motion.brand_pointer = None;
                    scene_key = None;
                }
                return None;
            }
            let mut snapshot_changed = host.refresh_typography().unwrap_or(false);
            if msg == WM_ACTIVATE && wp & 0xffff != WA_INACTIVE as usize {
                preference_revision = None;
                plugin_dirty = true;
            }
            let available = if let Ok(state) = state.try_borrow() {
                if panels != state.workspace.panels() {
                    panels = state.workspace.panels().to_vec();
                    snapshot_changed = true;
                }
                let current = runtime::desktop_status(&state);
                if desktop != current {
                    desktop = current;
                    diagnostics_copied = false;
                }
                if matches!(page, 6 | 9) {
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
                        show_panels_shortcut);
                    search_enabled = everything_settings::configured_enabled(&state.store).unwrap_or(search_enabled);
                    cli_enabled = control::enabled(&state.store);
                    updates.borrow_mut().load_route(&state.store);
                    auto_check_updates = crate::updates::automatic_enabled(&state.store);
                    desktop_double_click = desktop_toggle::enabled(&state.store);
                    backup_policy = recovery::Policy::load(&state.store).unwrap_or(backup_policy);
                    folder_defaults = folder::Defaults::load(&state.store).unwrap_or_default();
                    layout_defaults = layout_defaults::Mode::load(&state.store).unwrap_or_default();
                    folder_entry_mode = folder::EntryMode::current(&state).unwrap_or_default();
                    show_panels_enabled = show_hotkey::enabled(&state.store);
                    show_panels_shortcut = show_hotkey::settings(&state.store);
                    if classification_page.sync_store(&state, hwnd) {
                        classification_config = state.store.classification_rules();
                        snapshot_changed |= page == 16;
                        if page == 16 { pressed = None; }
                    }
                    let language = state.store.preference("language").ok().flatten().unwrap_or_else(|| "system".into());
                    snapshot_changed |= chosen_language != language;
                    chosen_language = language;
                    if let Ok(preferences) = state.store.graphics_preferences() {
                        snapshot_changed |= preferences != graphics_preferences;
                        graphics_preferences = preferences;
                    }
                    snapshot_changed |= previous != (cli_enabled, auto_check_updates, desktop_double_click, backup_policy,
                        folder_defaults, layout_defaults, folder_entry_mode, show_panels_enabled,
                        show_panels_shortcut);
                }
                options = state.workspace.pane_options();
                appearance = state.workspace.appearance_or_default();
                panel_theme = state.workspace.panel_theme_override();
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
                        scroll.jump(0.0);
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
            let palette = theme::resolved(appearance.0);
            let dark = match resolved_theme {
                Some((mode, dark)) if mode == palette => dark,
                _ => {
                    let dark = theme::is_dark(palette);
                    resolved_theme = Some((palette, dark));
                    dark
                }
            };
            theme::set_message_appearance(appearance.0, appearance.1);
            let bounds = common::client(hwnd);
            let (w, h) = (bounds.right as f32 / scale, bounds.bottom as f32 / scale);
            let maximized = unsafe { IsZoomed(hwnd) } != 0;
            let startup_state = startup.state();
            let startup_busy = startup.busy();
            let update_available = updates.borrow().has_update();
            let key = (
                w.to_bits(),
                h.to_bits(),
                page,
                selected,
                (appearance, dark, panel_theme, panel_theme.map(theme::resolved), editing_theme),
                options,
                peek::settings(),
                (recording_peek,
                    recording_show_panels, show_panels_enabled,
                    show_panels_shortcut, show_hotkey::status()),
                maximized,
                search_enabled,
                (desktop, (interface_flags::display_preferences(), snap::gap(), luciddesk_diagnostics::level()),
                    update_available, (page == 5).then(|| {
                        let updates = updates.borrow();
                        (updates.status(), updates.route_key(), updates.release_page(), updates.last_checked().map(str::to_owned))
                    }), startup_state, startup_busy,
                    navigation_offset.to_bits(), maintenance.as_ref().map(|feedback| feedback.get()), classification_page.scene_token()),
            );
            if scroll_page != page {
                scroll.jump(0.0);
                scroll_page = page;
                reveal_navigation = true;
            }
            if msg == WM_SIZE { reveal_navigation = true; }
            let previous_offset = scroll.offset;
            let frame_now = std::time::Instant::now();
            let anim_enabled = animations_enabled();
            let scroll_playing = scroll.frame(frame_now, anim_enabled);
            if (previous_offset - scroll.offset).abs() > 0.001 {
                scene_key = None;
            }
            let scene_changed = snapshot_changed
                || scene_key.as_ref() != Some(&key)
                || (msg == WM_PAINT && (reveal_motions.is_playing() || classification_page.needs_animation()));
            if scene_changed {
                hover_tip.hide();
                let body = reveal_motions.scope(page, frame_now, anim_enabled, || {
                    let mut body = if let Some(id) = &selected_plugin {
                        layout::plugin_scene(w, h - TITLE_HEIGHT, id, appearance, options)
                    } else { layout::scene_with_mica(
                            w,
                            h - TITLE_HEIGHT,
                            page,
                            search_enabled,
                            appearance,
                            options,
                            layout::SceneOptions { panel_theme, editing_theme, arrangement: layout_defaults, ..Default::default() },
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
                            graphics: graphics::View::capture(&graphics_preferences, &mut graphics_adapters),
                        });
                    }
                    if page == 16 {
                        classification_page.draw(&mut body, w, &panels, classification_config.as_deref().map_err(ToString::to_string));
                    }
                    if page == 11 { layout::fonts_status(&mut body, w, &font_choices, if !fonts_loaded { Some("font-loading") } else if font_load_failed { Some("font-load-failed") } else { None }); }
                    if page == 8 { layout::folder_defaults(&mut body, w, folder_defaults, folder_entry_mode); }
                    if matches!(page, 6 | 9) {
                        if page == 9 {
                            layout::backup_history(&mut body, w, &backup_view, backup_offset);
                        } else {
                            layout::backup_page(&mut body, w, &backup_view, backup_policy, maintenance.is_some(), maintenance.as_ref().is_some_and(|feedback| feedback.get()));
                        }
                    }
                    if page == 5 {
                        layout::about_updates(&mut body, w, desktop, diagnostics_copied, &updates.borrow(), auto_check_updates);
                    } else {
                        body.update_available = update_available;
                    }
                    body
                });
                let mut full = with_titlebar(body, w, maximized);
                if page == 16 {
                    let prev_scroll = scroll.offset;
                    classification_page.reveal_control(&full, &mut focus, &mut scroll.offset, h);
                    if (scroll.offset - prev_scroll).abs() > 0.001 {
                        scroll.jump(scroll.offset);
                    }
                }
                full.scroll_to(w, h, &mut scroll.offset);
                if page == 16 {
                    classification_page.apply_overlays(&mut full);
                }
                scroll.constrain(full.scroll_max);
                if std::mem::take(&mut reveal_navigation) { full.reveal_navigation(&mut navigation_offset); }
                full.scroll_navigation(&mut navigation_offset);
                if matches!(page, GENERAL_PAGE | 6 | 9) && let Some(old) = &cached_scene {
                    focus = focus.and_then(|index| full.general_focus(old, index));
                    if focus.is_none() { keyboard_focus = false; }
                    pressed = pressed.filter(|&index| full.general_pointer_still_valid(old, index));
                    hover = hover.filter(|&index| full.general_pointer_still_valid(old, index));
                }
                cached_scene = Some(full);
                scene_key = (!reveal_motions.is_playing() && !classification_page.needs_animation()).then_some(key);
            }
            if recording_peek || recording_show_panels {
                for control in &mut cached_scene.as_mut().unwrap().controls {
                    if (recording_peek && matches!(control.action, Action::PeekShortcut)) || (recording_show_panels && matches!(control.action, Action::ShowPanelsShortcut)) { control.label = crate::i18n::text("ui-press-a-shortcut").into(); }
                }
            }
            if let Some((percentage, text)) = &style_input {
                show_style_input(cached_scene.as_mut().unwrap(), *percentage, text);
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
            let over_brand = interface_motion.over_brand(scene);
            if matches!(msg, WM_MOUSELEAVE | WM_NCMOUSEMOVE | WM_SIZE | WM_CANCELMODE | WM_SHOWWINDOW)
                || (msg == WM_ACTIVATE && wp & 0xffff == WA_INACTIVE as usize)
            {
                interface_motion.brand_pointer = None;
            }
            let mut activate = None;
            let mut radius_change = None;
            let mut snap_gap_change = None;
            let mut grid_change = None;
            let mut opacity_change = None;
            let mut strength_change = None;
            let mut channel_change = None;
            let mut accent_channel_change = None;
            match msg {
                SELECT_SETTING => {}
                WM_MOUSEWHEEL if scene.viewport.is_some() => {
                    let mut pointer = common::point(lp);
                    unsafe { ScreenToClient(hwnd, &raw mut pointer); }
                    let delta = interaction::wheel_delta(wp);
                    if pointer.x as f32 / scale < Tokens::content_x() {
                        navigation_offset = (navigation_offset + delta).clamp(0.0, scene.navigation_max);
                    } else {
                        scroll.request(scroll.target + delta, scene.scroll_max);
                    }
                    scene_key = None; hover = None; pressed = None;
                    common::invalidate(hwnd);
                    return Some(0);
                }
                WM_PAINT => {
                    if page == 0 {
                        glass_warmup.get_or_insert_with(super::wallpaper::warm_for_theme_page);
                    } else {
                        glass_warmup = None;
                    }
                    let now = std::time::Instant::now();
                    let enabled = animations_enabled();
                    let toggling = toggle_motion.frame(scene, now, enabled);
                    let (motion, playing) = interface_motion.frame(scene, motions::MotionInput {
                        owner: hwnd,
                        hover,
                        pressed,
                        scrollbar: scroll_drag.active().or(scroll_hover),
                        now,
                        enabled,
                    });
                    let input_focus = classification_page.sync_inputs(page, scene, scale, dark, motion.page_enter);
                    timer.sync(hwnd, scroll_playing || toggling || playing || reveal_motions.is_playing() || classification_page.needs_animation());
                    WindowHost::acknowledge_paint(hwnd);
                    host.paint(hwnd, SettingsFrame {
                        scene, bounds, scale, dark,
                        material: appearance.1.kind().window_backdrop(dark),
                        hover, focus: input_focus.or(focus.filter(|_| keyboard_focus)),
                        toggles: &toggle_motion.positions, motion,
                    });
                }
                WM_SIZE => {
                    hover = None;
                }
                WM_ACTIVATE => {
                    scene_key = None;
                    if wp & 0xffff == WA_INACTIVE as usize {
                        hover = None;
                        scroll_hover = None;
                        keyboard_focus = false;
                    }
                }
                WM_ACTIVATEAPP => {
                    // Owned flyouts activate/deactivate this HWND without leaving
                    // the application. Only an external application switch needs
                    // to recheck changes made in Windows startup settings.
                    if wp != 0 && page == GENERAL_PAGE {
                        if let Err(error) = start_login_operation(&mut startup, hwnd, crate::startup::Request::AUTO_REFRESH) { crate::error_report::startup_error_in(hwnd as isize, "startup.refresh", &error); }
                        scene_key = None;
                    }
                }
                WM_MOUSELEAVE | WM_NCMOUSEMOVE => {
                    hover = None;
                    scroll_hover = None;
                    if classification_page.clear_hover() {
                        scene_key = None;
                        common::invalidate(hwnd);
                    }
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                    if msg == WM_MOUSEMOVE {
                        input::track_leave(hwnd);
                    }
                    let point = common::point(lp);
                    let x = point.x as f32 / scale;
                    let y = point.y as f32 / scale;
                    interface_motion.brand_pointer = (scene.hero_banner.is_some() && anim_enabled).then_some((x, y));
                    if page == 16 && classification_page.handle_drag_pointer(
                        &state, hwnd, msg, point, scale, scene, &mut hover, &mut pressed, &mut focus,
                    ) {
                        scene_key = None;
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    let bars = scene.scrollbars();
                    scroll_hover = input::scrollbar_at(&bars, x, y);
                    if page == 16 && msg == WM_MOUSEMOVE && classification_page.update_grip_hover(scene, x, y, pressed.is_some()) {
                        scene_key = None;
                        common::invalidate(hwnd);
                    }
                    if msg == WM_LBUTTONDOWN && !font_editor.hwnd.is_null() && font_search_hit(scene, x, y) {
                        if scene.controls.iter().any(|c| matches!(c.action, Action::FontSearch) && c.selected && x >= c.bounds.right - 40.0) {
                            unsafe { SetWindowTextW(font_editor.hwnd, windows_sys::w!("")); SetFocus(font_editor.hwnd); }
                            font_choices = all_fonts.clone();
                            scroll.jump(0.0);
                            scene_key = None;
                            common::invalidate(hwnd);
                            return Some(0);
                        }
                        focus = scene.controls.iter().position(|c| matches!(c.action, Action::FontSearch));
                        native_edit::forward_press(hwnd, font_editor.hwnd, point, wp);
                        return Some(0);
                    }
                    if let Some((bar, offset)) = scroll_drag.pointer(hwnd, &bars, msg, scroll_hover, y) {
                        if bar == 0 { scroll.jump(offset); } else { navigation_offset = offset; }
                        scene_key = None; hover = None; pressed = None;
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    let hit = scene.hit_test_with_rules(x, y);
                    if msg == WM_LBUTTONDOWN && let Some(index) = hit
                        && let Action::Classification(classification::Command::Input(field)) = scene.controls[index].action
                    {
                        focus = Some(index);
                        keyboard_focus = false;
                        if !field.press(hwnd, point, wp) {
                            classification_page.focus_input(field);
                        }
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    if msg == WM_MOUSEMOVE && pressed.is_none() {
                        let target = hit.and_then(|index| scene.controls.get(index))
                            .filter(|control| matches!(control.kind, ControlKind::IconButton(_)))
                            .map(|control| (control.bounds, control.label.as_str()))
                            .or_else(|| scene.description_tip(x, y));
                        hover_tip.update(hwnd, scale, target);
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
                        if let Action::AccentChannel(channel, _) = control.action {
                            let fraction = controls::slider_fraction(control.bounds, x);
                            accent_channel_change = Some((channel, (fraction * 255.0).round() as u8));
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
                        input::release_capture(hwnd);
                    }
                }
                WM_CAPTURECHANGED | WM_CANCELMODE => {}
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    if recording_show_panels {
                        if lp & (1 << 30) != 0 { return Some(0); }
                        let key = wp as u16;
                        if matches!(key, VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN | VK_RWIN) { return Some(0); }
                        if key != VK_ESCAPE {
                            let value = show_hotkey::Shortcut { key, modifiers: peek::modifier_bits(&keyboard::Modifiers::current()) };
                            let result = show_hotkey::save(&state.borrow().store, value);
                            if let Err(error) = result { error_in(hwnd as isize, "settings.hotkey", &error); return Some(0); }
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
                                crate::error_report::input_hint(hwnd, crate::i18n::text("ui-shortcut-conflicts-or-is-unsupported-use-letters-digits-function-key"));
                                return Some(0);
                            }
                            let mut value = peek::settings(); value.key = key; value.modifiers = bits;
                            let saved = peek::save(&state.borrow().store, value);
                            if let Err(error) = saved { error_in(hwnd as isize, "settings.preview.hotkey", &error); }
                        }
                        recording_peek = false;
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    let current = focus.and_then(|i| scene.controls.get(i));
                    let open_combo = controls::combo_shortcut(current, msg, wp as u16);
                    if page == 16 && msg == WM_SYSKEYDOWN && matches!(wp as u16, VK_UP | VK_DOWN)
                        && classification_page.keyboard_reorder(&state, hwnd, scene, focus, wp as u16 == VK_UP)
                    {
                        keyboard_focus = true;
                        scene_key = None;
                        common::invalidate(hwnd);
                        return Some(0);
                    }
                    if msg == WM_SYSKEYDOWN && !open_combo { return None; }
                    if wp == VK_ESCAPE as usize {
                        if page == 16 && classification_page.editing() {
                            classification_page.invoke(&state, hwnd, appearance, classification::Command::Cancel, &mut focus, &mut hover);
                            scene_key = None;
                            common::invalidate(hwnd);
                            return Some(0);
                        }
                        if matches!(page, 7 | ACCENT_COLOR_PAGE) {
                            page = 0; scene_key = None; focus = None;
                            common::invalidate(hwnd);
                            return Some(0);
                        }
                        unsafe {
                            PostMessageW(hwnd, WM_CLOSE, 0, 0);
                        }
                        return Some(0);
                    }
                    if let Some(value) = focus.and_then(|i| scene.controls.get(i))
                        .filter(|control| control.enabled)
                        .and_then(|control| control.action.slider_step(wp as u16))
                    {
                        match value {
                            Action::Channel(channel, value) => channel_change = Some((channel, value)),
                            Action::AccentChannel(channel, value) => accent_channel_change = Some((channel, value)),
                            Action::Strength(value) => strength_change = Some(value),
                            Action::Opacity(value) => opacity_change = Some(value),
                            Action::GridSize(value) => grid_change = Some(value),
                            Action::SnapGap(value) => snap_gap_change = Some(value),
                            Action::Radius(value) => radius_change = Some(value),
                            _ => {}
                        }
                    }
                    if scene.viewport.is_some() && (wp == VK_NEXT as usize || wp == VK_PRIOR as usize) {
                        let step = scene.viewport.unwrap().bottom - scene.viewport.unwrap().top - 16.0;
                        scroll.request(scroll.target + if wp == VK_NEXT as usize { step } else { -step }, scene.scroll_max);
                        scene_key = None;
                        common::invalidate(hwnd);
                    } else if !open_combo && (wp == VK_TAB as usize || wp == VK_DOWN as usize || wp == VK_UP as usize) {
                        keyboard_focus = true;
                        focus = scene.next_focus(focus, wp as u16);
                        if let Some(index) = focus {
                            let c = &scene.controls[index];
                            if matches!(c.kind, ControlKind::Navigation(_)) && let Some(viewport) = scene.navigation_viewport {
                                let delta = if c.bounds.top < viewport.top { c.bounds.top-viewport.top }
                                    else if c.bounds.bottom > viewport.bottom { c.bounds.bottom-viewport.bottom } else { 0.0 };
                                if delta != 0.0 { navigation_offset = (navigation_offset+delta).clamp(0.0, scene.navigation_max); scene_key = None; }
                            }
                            if page == 16 && let Action::Classification(classification::Command::Input(field)) = c.action {
                                classification_page.focus_input(field);
                                scene_key = None;
                            }
                            if !matches!(c.kind, ControlKind::Caption) && c.bounds.left >= Tokens::content_x() && (!scene.fixed_list() || Scene::list_row(c)) {
                                if scroll.reveal(scene, c.bounds) { scene_key = None; }
                            }
                        }
                    } else if open_combo || wp == VK_SPACE as usize || wp == VK_RETURN as usize {
                        if lp & (1 << 30) == 0 || !current.is_some_and(|c| matches!(c.kind, ControlKind::Combo))
                        {
                            activate = focus;
                        }
                    }
                }
                _ => return None,
            }
            // Both input paths update all pane brushes together. A keyboard
            // step ends immediately, while a drag commits on release.
            let mut apply_material = |backdrop| {
                events::preview_material(&mut state.borrow_mut(), backdrop);
                if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) {
                    let result = events::commit_material(&mut state.borrow_mut(), appearance.1);
                    if let Err(error) = result { error_in(hwnd as isize, "settings.material", &error); }
                } else {
                    pending_styles.material.get_or_insert(appearance.1);
                }
            };
            if let Some((channel, value)) = channel_change.filter(|_| available) {
                if let Backdrop::Solid { color, opacity } = appearance.1 {
                    let backdrop = Backdrop::Solid { color: color_channel(color, channel, value), opacity };
                    apply_material(backdrop);
                }
            }
            if let Some((channel, value)) = accent_channel_change.filter(|_| available) {
                let current = accent_color();
                let base = interface_flags::last_custom_accent();
                let next = luciddesk_core::AccentColor::Custom(color_channel(base, channel, value));
                if msg == WM_KEYDOWN {
                    if let Err(error) = handle(&state, selected, Event::SetAccentColor(next)) {
                        error_in(hwnd as isize, "settings.accent", &error);
                    }
                } else {
                    pending_styles.accent.get_or_insert(current);
                    events::preview_accent_color(&mut state.borrow_mut(), next);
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
            if let Some(value) = grid_change.filter(|_| available) {
                if msg == WM_KEYDOWN {
                    if let Err(error) = handle(&state, selected, Event::SetIconGrid(value)) { error_in(hwnd as isize, "settings.grid", &error); }
                } else {
                    let mut owner = state.borrow_mut();
                    let options = owner.workspace.pane_options();
                    pending_styles.grid.get_or_insert(options.grid_scale);
                    events::preview_grid(&mut owner, value);
                }
            }
            if let Some(value) = snap_gap_change.filter(|value| available && *value != snap::gap()) {
                if let Err(error) = snap::save_gap(&state.borrow().store, value) {
                    error_in(hwnd as isize, "settings.snap_gap", &error);
                }
            }
            if let Some(radius) = radius_change.filter(|_| available && !interface_flags::effective_panel_shadow()) {
                if msg == WM_KEYDOWN {
                    if let Err(error) = handle(&state, selected, Event::SetCornerRadius(radius)) {
                        error_in(hwnd as isize, "settings.radius", &error);
                    }
                } else {
                    let mut owner = state.borrow_mut();
                    pending_styles.radius.get_or_insert(owner.workspace.pane_options().corner_radius);
                    events::preview_radius(&mut owner, radius);
                }
            }
            if msg == WM_LBUTTONUP || (msg == WM_PAINT && pressed.is_none()) {
                pending_styles.finish(&state, hwnd);
            }
            let queued_action = if msg == SELECT_SETTING {
                controls::receive_setting_action(
                    hwnd, &action_receiver, available && state.try_borrow_mut().is_ok(), retry_setting,
                )
            } else {
                None
            };
            let clicked = activate.and_then(|i| scene.controls.get(i)).filter(|c| c.enabled && available);
            if let Some((action, bounds)) = queued_action.as_ref().map(|action| (action, None))
                .or_else(|| clicked.map(|c| {
                    let bounds = scroll.activation_bounds(scene, c, matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN));
                    if scroll.offset != scene.scroll_offset { scene_key = None; }
                    (&c.action, Some(bounds))
                }))
            {
                plugin_dirty |= matches!(action, Action::Page(_) | Action::PluginPage(_) | Action::PluginAction(..) | Action::PluginEnabled(..));
                let scroll_before_action = scroll.offset;
                if actions::execute(actions::Context {
                    action_sender: &action_sender,
                    program_wake: &program_probes.wake,
                    state: &state, hwnd, selected, appearance, dark, scale, backup_view: &backup_view, font_search: font_editor.hwnd, all_fonts: &all_fonts,
                    maintenance: &mut maintenance,
                    page: &mut page,
                    editing_theme: &mut editing_theme,
                    selected_plugin: &mut selected_plugin,
                    focus: &mut focus,
                    hover: &mut hover,
                    backup_policy: &mut backup_policy,
                    backup_offset: &mut backup_offset,
                    classification_page: &mut classification_page,
                    scroll_offset: &mut scroll.offset,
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
                    host: &mut host,
                    font_choices: &mut font_choices,
                    fonts_loaded: &mut fonts_loaded,
                    font_load_failed: &mut font_load_failed,
                    toggle_motion: &mut toggle_motion,
                }, action, bounds) { scene_key = None; }
                if (scroll.offset - scroll_before_action).abs() > 0.001 {
                    scroll.jump(scroll.offset);
                }
            }
            if page != page_before {
                controls::cancel_dropdown(hwnd);
                if page_before == 16 {
                    classification_page.on_leave_page(hwnd);
                }
                program_probes.sync(hwnd, page, msg, wp);
                sync_backup_page(&state, page_before, page, &mut maintenance, &mut backup_offset);
            } else if matches!(page, 6 | 9) && msg == WM_ACTIVATEAPP && wp != 0 {
                recovery::refresh_history(&state);
            }
            if msg != WM_PAINT
                && (scene_changed
                    || interaction_before != (hover, focus, keyboard_focus, pressed, scroll_hover)
                     || over_brand != interface_motion.over_brand(scene)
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
    install_settings_frame(window.hwnd())?;
    unsafe {
        let hwnd = window.hwnd().cast();
        center_settings(hwnd, screen, (DEFAULT_WIDTH, DEFAULT_HEIGHT));
        if initial_page == GENERAL_PAGE {
            SendMessageW(hwnd, REFRESH_STARTUP, 0, 0);
        }
        window_host::show(hwnd, &prepared);
    }
    state.borrow_mut().settings = Some(window);
    if matches!(initial_page, 6 | 9) {
        recovery::refresh_history(state);
    }
    Ok(())
}
