//! Settings window construction and native message dispatch.
use crate::pane::window::common;
use luciddesk_ui::native_edit;
use std::cell::Cell;
use windows_sys::Win32::Foundation::HWND;

use super::*;
use crate::error_report::error_in;

mod commands;
mod input_events;
mod messages;
mod scene;
mod snapshot;
mod state;
use scene::{Frame, SceneKey};
use snapshot::Snapshot;
use state::{Animation, FontPicker, InputState, Navigation, ShortcutTarget};

pub(super) fn clamp_backup_offset(offset: usize, total: usize) -> usize {
    if offset < total { offset } else { total.saturating_sub(1) / BACKUP_PAGE_SIZE * BACKUP_PAGE_SIZE }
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
    if matches!(page, BACKUP_PAGE | BACKUP_HISTORY_PAGE) {
        recovery::refresh_history(state);
    }
}

pub(super) fn refresh_programs(page: usize) {
    match page {
        PREVIEW_PAGE => peek::refresh_availability(),
        EVERYTHING_SEARCH_PAGE => everything_settings::refresh_availability(),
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
        let visible = matches!(page, PREVIEW_PAGE | EVERYTHING_SEARCH_PAGE)
            && !matches!(msg, WM_CLOSE | WM_DESTROY | WM_NCDESTROY)
            && visibility::from_message(hwnd, msg, wp).unwrap_or_else(|| visibility::drawable(hwnd));
        let next = visible.then_some(page);
        // Foreground activation during reveal can occur inside the window callback.
        let active = visible
            && match msg {
                WM_ACTIVATE => wp as u16 != WA_INACTIVE as u16,
                _ => unsafe { GetForegroundWindow() == hwnd },
            };
        if self.page == next && self.active == active {
            return;
        }

        if self.active {
            unsafe {
                KillTimer(hwnd, PROGRAM_PROBE_TIMER);
            }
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
            Some(PREVIEW_PAGE) => peek::stop_availability_worker(),
            Some(EVERYTHING_SEARCH_PAGE) => everything_settings::stop_availability_worker(),
            _ => {}
        }
    }

    fn poll(&self, hwnd: HWND) -> bool {
        unsafe {
            KillTimer(hwnd, PROGRAM_PROBE_TIMER);
        }
        let interval = if self.active { std::time::Duration::from_secs(10) } else { std::time::Duration::MAX };
        let (changed, next_poll) = match self.page {
            Some(PREVIEW_PAGE) => peek::poll_availability(peek::settings().provider, &self.wake, interval),
            Some(EVERYTHING_SEARCH_PAGE) => everything_settings::poll_availability(&self.wake, interval),
            _ => return false,
        };
        // Only schedule the next running-state probe. Workers wake us to collect results.
        if self.active
            && let Some(delay) = next_poll
        {
            let millis = delay.as_nanos().div_ceil(1_000_000).max(u128::from(USER_TIMER_MINIMUM));
            unsafe {
                SetTimer(hwnd, PROGRAM_PROBE_TIMER, millis as u32, None);
            }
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
    show_from(state, PanelId::new(0), ABOUT_PAGE, Some(source))
}

pub(in crate::pane) fn show_plugin(state: &Rc<RefCell<PaneApp>>, id: &str) -> Result<(), String> {
    if !crate::plugins::supports(id, luciddesk_plugin_api::SETTINGS_PAGE_CAPABILITY) {
        return Err(format!("Plugin {id} settings are unavailable"));
    }
    let selected =
        state.borrow().workspace.panels().iter().find(|p| p.is_monitor()).map_or(PanelId::new(0), Panel::id);
    show_at(state, selected, PLUGINS_PAGE)?;
    let hwnd = state.borrow().settings.as_ref().unwrap().hwnd();
    PLUGIN_SELECTION.with(|pending| *pending.borrow_mut() = Some(id.to_owned()));
    if unsafe { PostMessageW(hwnd.cast(), SELECT_PLUGIN, 0, 0) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(())
}

pub(super) fn show_classification(state: &Rc<RefCell<PaneApp>>, source: Option<HWND>) -> Result<(), String> {
    show_from(state, PanelId::new(0), CLASSIFICATION_PAGE, source)
}

pub(super) fn show_at(state: &Rc<RefCell<PaneApp>>, id: PanelId, initial_page: usize) -> Result<(), String> {
    let source = panel_window::panel_hwnd(&state.borrow(), id);
    show_from(state, id, initial_page, source)
}

#[derive(Clone, Copy)]
struct Message {
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    retry_setting: bool,
}

struct SettingsWindow {
    host: WindowHost,
    snapshot: Snapshot,
    nav: Navigation,
    fonts: FontPicker,
    input: InputState,
    animation: Animation,
    scroll: ScrollState,
    cached_scene: Option<Scene>,
    scene_key: Option<SceneKey>,
    program_probes: ProgramProbes,
    classification_page: classification::PageController,
    startup: crate::startup::Controller,
    updates: Rc<RefCell<crate::updates::Controller>>,
    maintenance: Option<Rc<Cell<bool>>>,
    diagnostics_copied: bool,
    skill_prompt_copied: bool,
    action_sender: std::sync::mpsc::Sender<Action>,
    action_receiver: std::sync::mpsc::Receiver<Action>,
}

impl SettingsWindow {
    fn new(app: &PaneApp, id: PanelId, page: usize) -> Result<Self, String> {
        let (action_sender, action_receiver) = std::sync::mpsc::channel();
        let updates = app.runtime.as_ref().map(|r| Rc::clone(&r.updates)).unwrap_or_default();
        updates.borrow_mut().load_route(&app.store);
        Ok(Self {
            host: WindowHost::new("pane.settings")?,
            snapshot: Snapshot::new(app)?,
            nav: Navigation::new(id, page),
            fonts: FontPicker::default(),
            input: InputState::default(),
            animation: Animation::default(),
            scroll: ScrollState::default(),
            cached_scene: None,
            scene_key: None,
            program_probes: ProgramProbes::default(),
            classification_page: classification::PageController::default(),
            startup: crate::startup::Controller::new(app.startup.clone()),
            updates,
            maintenance: None,
            diagnostics_copied: false,
            skill_prompt_copied: false,
            action_sender,
            action_receiver,
        })
    }

    fn message(&mut self, state: &Rc<RefCell<PaneApp>>, mut message: Message) -> Option<isize> {
        let page_before = self.nav.page;
        if let Some(result) = self
            .lifecycle_message(state, message)
            .or_else(|| self.editor_message(state, &mut message))
            .or_else(|| self.route_message(state, message))
            .or_else(|| self.close_message(state, message.hwnd, message.msg))
        {
            return Some(result);
        }
        let scale = common::scale(message.hwnd);
        if let Some(result) = self.cursor_message(message, scale) {
            return Some(result);
        }
        if !self.needs_scene(message) {
            return None;
        }
        let (available, changed) = self.refresh_snapshot(state, message);
        let Some(frame) = self.layout(message.hwnd, message.msg, scale, changed) else {
            return Some(0);
        };
        self.interact(state, message, frame, available, page_before)
    }
}

fn show_from(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    initial_page: usize,
    source: Option<HWND>,
) -> Result<(), String> {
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
    let mut ui = SettingsWindow::new(&state.borrow(), id, initial_page)?;
    let prepared = Rc::clone(&ui.host.prepared);
    let window = luciddesk_window::visibility::HiddenWindow::create(
        crate::i18n::text("ui-luciddesk-settings"),
        (DEFAULT_WIDTH, DEFAULT_HEIGHT),
        WS_OVERLAPPEDWINDOW,
        WS_EX_APPWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE,
        std::ptr::null_mut(),
        move |hwnd, msg, wp, lp| {
            let (msg, retry_setting) = controls::dropdown_owner_message(hwnd, msg, wp);
            if let Some(result) = ui.frame_message(hwnd, msg, wp, lp) {
                return Some(result);
            }
            let Some(state) = weak.upgrade() else {
                return Some(0);
            };
            ui.message(&state, Message { hwnd, msg, wp, lp, retry_setting })
        },
    )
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
    if matches!(initial_page, BACKUP_PAGE | BACKUP_HISTORY_PAGE) {
        recovery::refresh_history(state);
    }
    Ok(())
}
