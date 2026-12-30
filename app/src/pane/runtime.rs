//! Desktop integration can recover without taking independent panes down.
use super::search::everything_settings;
use super::*;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

mod memory;
mod wallpaper;
pub(super) use wallpaper::{listener as wallpaper_listener, wallpaper_dark};

pub(super) struct State {
    pub path: PathBuf,
    pub desktop_error: Option<String>,
    notice: ConnectionNotice,
    pub(super) last_attempt: Instant,
    pub(super) reconnect_failures: u8,
    pub(super) reconnecting: bool,
    readiness: Option<desktop_ready::Probe>,
    pub(super) desktop_generation: u64,
    waiting_for_desktop: bool,
    readiness_since: Instant,
    last_maintenance: Instant,
    memory: memory::Maintenance,
    pub layouts: display_layout::Layouts,
    pub(super) icon_prewarm: Option<hybrid::IconPrewarm>,
    pub backup: recovery::Manager,
    pub updates: Rc<RefCell<crate::updates::Controller>>,
}

impl State {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            desktop_error: None,
            notice: ConnectionNotice::default(),
            last_attempt: Instant::now() - reconnect_delay(0),
            reconnect_failures: 0,
            reconnecting: false,
            readiness: None,
            desktop_generation: 0,
            waiting_for_desktop: true,
            readiness_since: Instant::now(),
            last_maintenance: Instant::now(),
            memory: memory::Maintenance::default(),
            layouts: Default::default(),
            icon_prewarm: None,
            backup: recovery::Manager::default(),
            updates: Default::default(),
        }
    }
}

#[derive(Default)]
struct ConnectionNotice {
    unavailable: bool,
    generation: u64,
    last_error: Option<String>,
}
impl ConnectionNotice {
    fn update(&mut self, unavailable: bool, warning_due: bool) -> bool {
        // Do not consume the unavailable transition during the recovery grace
        // period: a persistent failure must still notify once it expires.
        if unavailable && !warning_due { return false; }
        self.transition(unavailable)
    }
    fn error_changed(&mut self, error: Option<&str>) -> bool {
        if self.last_error.as_deref() == error { return false; }
        self.last_error = error.map(str::to_owned);
        true
    }
    fn transition(&mut self, unavailable: bool) -> bool {
        if self.unavailable == unavailable { return false; }
        self.unavailable = unavailable;
        self.generation += 1;
        true
    }
}

fn desktop_connection_log(database: &std::path::Path, error: Option<&str>) -> std::io::Result<PathBuf> {
    crate::init_logging(database);
    luciddesk_diagnostics::try_log(
        if error.is_some() {
            luciddesk_diagnostics::Level::Error
        } else {
            luciddesk_diagnostics::Level::Info
        },
        "desktop.connection",
        error.unwrap_or("connection recovered"),
    )?;
    luciddesk_diagnostics::path().ok_or_else(|| std::io::Error::other("diagnostics not initialized"))
}

fn notify_connection(state: &Rc<RefCell<PaneApp>>) {
    state.borrow().invalidate_organizer();
    let (path, error, generation, notify) = {
        let mut s = state.borrow_mut();
        let Some(runtime) = &mut s.runtime else { return; };
        // Readiness, attachment and post-attach synchronization can all race
        // Explorer startup/restart. Apply the same grace period to every path.
        let warning_due = runtime.readiness_since.elapsed() >= Duration::from_secs(30);
        let notify = runtime.notice.update(runtime.desktop_error.is_some(), warning_due);
        runtime.notice.error_changed(runtime.desktop_error.as_deref());
        (runtime.path.clone(), runtime.desktop_error.clone(), runtime.notice.generation, notify)
    };
    let logged = desktop_connection_log(&path, error.as_deref());
    // One log outside the app borrow; the sink coalesces retries independently of notices.
    if !notify {
        if let Err(error) = logged { luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "desktop.connection", &format!("Desktop connection log: {error}")); }
        return;
    }
    let Some(error) = error else {
        if let Err(error) = logged { luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "desktop.connection", &format!("Desktop connection log: {error}")); }
        return;
    };
    let log = match logged {
        Ok(path) => crate::i18n::format("ui-desktop-log-saved", &[("path",path.display().to_string())]),
        Err(error) => crate::i18n::format("ui-desktop-log-failed", &[("error",error.to_string())]),
    };
    let message = crate::i18n::format("ui-desktop-connection-warning", &[("error",error),("log",log)]);
    let weak = Rc::downgrade(state);
    // Modal dialogs pump messages; release all app borrows before showing one.
    window::defer_action(move || {
        let still_unavailable = weak.upgrade().is_some_and(|state| {
            state.borrow().runtime.as_ref().is_some_and(|r| r.notice.unavailable && r.notice.generation == generation)
        });
        if still_unavailable { crate::error_report::show(0, "desktop.connection", crate::i18n::text("error-connection-title"), &message, luciddesk_window::MessageKind::Warning); }
    });
}

pub(super) fn status(s: &PaneApp) -> String {
    if s.session.is_none() {
        return crate::i18n::format(
            "ui-desktop-groups-unavailable-folder-panels-and-search-still-work-n",
            &[("error", s.runtime.as_ref().and_then(|r| r.desktop_error.clone()).unwrap_or_default())],
        ).trim_end().to_owned();
    }
    crate::i18n::text("ui-desktop-groups-connected").into()
}

pub(super) fn reconnect(state: &Rc<RefCell<PaneApp>>) {
    reconnect_with(state, hybrid::start_connection);
}

fn reconnect_with(
    state: &Rc<RefCell<PaneApp>>,
    start: impl FnOnce(&Rc<RefCell<PaneApp>>, u64) -> Result<desktop_ready::Probe, String>,
) {
    let (ready, generation) = {
        let mut s = state.borrow_mut();
        if s.session.is_some() {
            return;
        }
        let Some(runtime) = &mut s.runtime else {
            return;
        };
        if runtime.reconnecting { return; }
        let ready = if let Some(probe) = &runtime.readiness {
            let Some(result) = probe.poll() else { return; };
            let mut probe = runtime.readiness.take().unwrap();
            probe.take_finish().map(|finish| (finish, result))
        } else {
            None
        };
        runtime.reconnecting = true;
        (ready, runtime.desktop_generation)
    };

    use desktop_ready::ConnectError;
    let result = match ready {
        Some((finish, result)) => result.map_err(ConnectError::Stale)
            .and_then(|inventory| finish(state, inventory)),
        None => match start(state, generation) {
            Ok(mut probe) => {
                let stale_observer = {
                    let mut s = state.borrow_mut();
                    let runtime = s.runtime.as_mut().unwrap();
                    let stale_observer = if runtime.desktop_generation != generation {
                        probe.take_finish()
                    } else {
                        None
                    };
                    runtime.reconnecting = false;
                    runtime.readiness = Some(probe);
                    stale_observer
                };
                drop(stale_observer);
                return;
            }
            Err(error) => Err(ConnectError::Stale(error)),
        },
    };
    let (waiting, error) = match result {
        Ok(()) => (false, None),
        Err(ConnectError::Stale(error)) => (true, Some(error)),
        Err(ConnectError::Attach(error)) => (false, Some(error)),
    };

    let mut s = state.borrow_mut();
    if let Some(runtime) = &mut s.runtime {
        runtime.reconnecting = false;
        if runtime.desktop_generation != generation {
            // Reload ran inside a native callback. Its replacement should
            // start on the next Wake once this attempt has unwound.
            s.wake.notify();
            return;
        }
        runtime.waiting_for_desktop = waiting;
        runtime.last_attempt = Instant::now();
        runtime.reconnect_failures = if error.is_some() {
            runtime.reconnect_failures.saturating_add(1)
        } else { 0 };
        runtime.desktop_error = error;
    }
    if let Some(settings) = &s.settings {
        unsafe {
            InvalidateRect(settings.hwnd().cast(), std::ptr::null(), 0);
        }
    }
    drop(s);
    notify_connection(state);
}

fn suspend(state: &Rc<RefCell<PaneApp>>) {
    if let Err(error) = desktop_toggle::restore(state) {
        luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Error, "desktop.visibility", "Connection loss restore: {error}");
    }
    // Detach can service sent Shell callbacks. As during normal shutdown,
    // release the app borrow before dropping the native filter session.
    let session = state.borrow_mut().session.take();
    drop(session);
    let removed = {
        let mut s = state.borrow_mut();
        if let Some(runtime) = &mut s.runtime {
            runtime.desktop_error = Some(crate::i18n::text("ui-explorer-disconnected-waiting-to-reconnect").into());
            runtime.reconnect_failures = 0;
            runtime.waiting_for_desktop = true;
            runtime.readiness_since = Instant::now();
            runtime.last_attempt = Instant::now() - reconnect_delay(0);
        }
        let mut removed = Vec::new();
        let mut at = 0;
        while at < s.views.len() {
            let view = &s.views[at];
            if tabs::independent(&s.workspace, view.id)
            {
                at += 1;
            } else {
                let view = s.views.remove(at);
                window::prepare_close(view.window.hwnd().cast());
                hybrid::unregister_drop(&mut s, view.window.hwnd().cast());
                removed.push(view);
            }
        }
        removed
    };
    drop(removed);
    notify_connection(state);
}

fn maintain_updates(state: &Rc<RefCell<PaneApp>>) {
    let s = state.borrow();
    let Some(runtime) = &s.runtime else { return; };
    let mut updates = runtime.updates.borrow_mut();
    let before = updates.status();
    updates.maintain(crate::updates::automatic_enabled(&s.store), Instant::now());
    if before != updates.status() && let Some(settings) = &s.settings {
        unsafe { InvalidateRect(settings.hwnd().cast(), std::ptr::null(), 0); }
    }
}

pub(super) fn maintain(state: &Rc<RefCell<PaneApp>>, force: bool) -> Result<(), String> {
    maintain_updates(state);
    let now = Instant::now();
    let check = state.borrow_mut().runtime.as_mut().and_then(|runtime| {
        runtime.last_maintenance = now;
        runtime.memory.poll(now)
    });
    if let Some(check) = check {
        check.run(state, now);
    }
    display_layout::tick(state)?;
    recovery::maintain(state);
    if state
        .borrow()
        .session
        .as_ref()
        .is_some_and(|session| !session.is_alive())
    {
        suspend(state);
    }
    let due = state
        .borrow()
        .runtime
        .as_ref()
        .is_some_and(|r| !r.reconnecting && (r.readiness.is_some() || r.last_attempt.elapsed() >= r.retry_delay()));
    if force || due {
        reconnect(state);
    }
    {
        let removed = {
            let mut s = state.borrow_mut();
            let mut removed = Vec::new();
            let mut at = 0;
            while at < s.views.len() {
                if unsafe { IsWindow(s.views[at].window.hwnd().cast()) } == 0 {
                    let view = s.views.remove(at);
                    hybrid::unregister_drop(&mut s, view.window.hwnd().cast());
                    removed.push(view);
                } else {
                    at += 1;
                }
            }
            removed
        };
        drop(removed);
        let ids: Vec<_> = {
            let s = state.borrow();
            let search_enabled = s
                .workspace
                .panels()
                .iter()
                .any(|p| p.is_search() && !s.views.iter().any(|v| v.id == p.id()))
                && everything_settings::configured_enabled(&s.store)?;
            s.workspace
                .panels()
                .iter()
                .filter(|p| {
                    s.workspace.tab_visible(p.id()) && (if p.is_search() {
                        search_enabled
                    } else {
                        tabs::independent(&s.workspace, p.id()) || s.session.is_some()
                    }) && !s.views.iter().any(|v| v.id == p.id())
                })
                .map(Panel::id)
                .collect()
        };
        for id in ids {
            create_view(state, id)?;
        }
    }
    desktop_toggle::maintain(state)?;
    Ok(())
}

fn reconnect_delay(failures: u8) -> Duration {
    Duration::from_millis((250u64 << failures.saturating_sub(1).min(6)).min(10_000))
}

impl State {
    fn invalidate_desktop(&mut self) -> Option<desktop_ready::Finish> {
        self.desktop_generation = self.desktop_generation.wrapping_add(1);
        self.reconnect_failures = 0;
        self.waiting_for_desktop = true;
        self.last_attempt = Instant::now() - reconnect_delay(0);
        self.readiness.as_mut().and_then(desktop_ready::Probe::take_finish)
    }

    fn retry_delay(&self) -> Duration {
        let delay = reconnect_delay(self.reconnect_failures);
        if self.waiting_for_desktop { delay.min(Duration::from_secs(2)) } else { delay }
    }
}

fn next_work(s: &PaneApp, reveal: &show_hotkey::Registration) -> Option<u32> {
    let now = Instant::now();
    let runtime = s.runtime.as_ref();
    // Slow safety check for missed window lifecycle notifications or a failed
    // view creation; ordinary work is driven by notifications and deadlines.
    let maintenance = runtime.map(|r| r.last_maintenance + Duration::from_secs(30));
    // A pending worker wakes the supervisor itself; never spin on an expired deadline.
    let reconnect = runtime.filter(|r| s.session.is_none() && !r.reconnecting && r.readiness.is_none())
        .map(|r| r.last_attempt + r.retry_delay());
    hybrid::next_work(s).map(u64::from).map(Duration::from_millis)
        .map(|delay| now + delay).into_iter()
        .chain(maintenance)
        .chain(desktop_toggle::next_work().map(|delay| now + delay))
        .chain(runtime.filter(|r| r.updates.borrow().busy()).map(|_| now + Duration::from_millis(200)))
        .chain(runtime.filter(|r| !r.updates.borrow().busy()).and_then(|r|
            r.updates.borrow().automatic_deadline(crate::updates::automatic_enabled(&s.store))))
        .chain(reconnect)
        .chain(hybrid::rename_transaction::recovery_deadline(s))
        .chain(runtime.and_then(|r| r.layouts.deadline()))
        .chain(s.monitors.startup_deadline())
        .chain(recovery::deadline(s))
        .chain(reveal.retry_deadline())
        .min()
        .map(|due| due.saturating_duration_since(now).as_millis().clamp(25, u32::MAX as u128) as u32)
}

pub(super) fn backup_status(s: &PaneApp) -> recovery::Status {
    s.runtime.as_ref().map(|runtime| runtime.backup.view.status.clone()).unwrap_or_default()
}

pub(super) fn reload(state: &Rc<RefCell<PaneApp>>) -> Result<(), String> {
    if let Err(error) = desktop_toggle::restore(state) {
        luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Error, "desktop.visibility", "Reload restore: {error}");
    }
    load_log_level(&state.borrow().store)?;
    native_graphics::load(&state.borrow().store)?;
    let children = std::mem::take(&mut state.borrow_mut().monitors);
    children.shutdown();
    crate::plugins::initialize(&state.borrow().store)?;
    let (session, observer, registrations, views, layout) = {
        let mut s = state.borrow_mut();
        let workspace = s.store.load_workspace().map_err(|e| e.to_string())?;
        peek::load(&s.store)?;
        fonts::load(&s.store)?;
        interface_flags::load(&s.store)?;
        let session = s.session.take();
        let registrations = std::mem::take(&mut s.drops);
        s.folders.clear();
        folder::release_unused(&s);
        s.tab_models.clear();
        s.images.clear();
        for v in &s.views {
            window::prepare_close(v.window.hwnd().cast());
        }
        s.workspace = workspace;
        shortcut::sync(&s);
        s.last_organize = None;
        s.invalidate_organizer();
        let runtime = s.runtime.as_mut().unwrap();
        runtime.layouts = Default::default();
        runtime.icon_prewarm = None;
        let observer = runtime.invalidate_desktop();
        let layout = display_layout::initialize(&mut s, luciddesk_window::enumerate_monitors());
        (session, observer, registrations, std::mem::take(&mut s.views), layout)
    };
    // Native detach and observer destruction can dispatch window callbacks.
    drop(session);
    drop(observer);
    drop(registrations);
    drop(views);
    layout?;
    monitor::process::configure(state)?;
    reconnect(state);
    let ids: Vec<_> = {
        let s = state.borrow();
        let search_enabled = everything_settings::configured_enabled(&s.store)?;
        s.workspace
            .panels()
            .iter()
            .filter(|p| {
                if p.is_search() {
                    search_enabled
                } else {
                    tabs::independent(&s.workspace, p.id()) || s.session.is_some()
                }
            })
            .map(Panel::id)
            .collect()
    };
    for id in ids {
        create_view(state, id)?;
    }
    let s = state.borrow();
    if let Some(runtime) = &s.runtime {
        runtime.updates.borrow_mut().load_route(&s.store);
        runtime.updates.borrow_mut().set_automatic_enabled(
            crate::updates::automatic_enabled(&s.store), Instant::now(),
        );
        s.wake.notify();
    }
    if let Some(settings) = &s.settings {
        super::settings::refresh_snapshot(settings.hwnd().cast());
    }
    Ok(())
}

pub(super) const REFRESH_HOTKEYS: u32 = WM_APP + 0x4c4;

pub(super) fn supervisor(state: &Rc<RefCell<PaneApp>>) -> Result<windows_window::Window, String> {
    let weak = Rc::downgrade(state);
    let wake = state.borrow().wake.clone();
    let received = wake.clone();
    let changed = wake.clone();
    state.borrow_mut().store.set_change_callback(move || changed.notify());
    let mut reveal_hotkey = show_hotkey::Registration::with_id(show_hotkey::ID);
    let show_message = unsafe { RegisterWindowMessageW(windows_sys::w!("LucidDesk.ShowExisting")) };
    let taskbar_created = unsafe { RegisterWindowMessageW(windows_sys::w!("TaskbarCreated")) };
    let mut language_dirty = false;
    let mut layout_dirty = false;
    let mut reconnect_hint = false;
    let mut wallpaper = wallpaper_listener(state);
    let window = windows_window::Window::new("LucidDesk Runtime")
        .quit_on_close(false)
        .size(1, 1)
        .style(WS_POPUP)
        .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
        .on_message(move |raw, msg, wp, lp| {
            if unsafe { crate::window_visibility::defer_show(msg, lp, false) } {
                return Some(0);
            }
            if wallpaper(raw.cast(), msg, wp) {
                return Some(0);
            }
            if msg == REFRESH_HOTKEYS {
                let Some(state) = weak.upgrade() else { return Some(0); };
                let s = state.borrow();
                reveal_hotkey.update(raw as isize, show_hotkey::enabled(&s.store).then(|| show_hotkey::settings(&s.store)));
                show_hotkey::update_status(reveal_hotkey.message());
                return Some(isize::from(reveal_hotkey.ready()));
            }
            if msg == WM_DESTROY {
                peek::worker::shutdown();
                received.unbind();
                reveal_hotkey.update(raw as isize, None);
                return Some(0);
            }
            if msg == WM_HOTKEY && wp == show_hotkey::ID as usize {
                if let Some(state) = weak.upgrade() { show_hotkey::activate(&state); }
                return Some(0);
            }
            if msg == show_message {
                if let Some(state) = weak.upgrade() {
                    if desktop_toggle::hidden() {
                        quick_reveal::show_all(&state);
                        return Some(0);
                    }
                    let s = state.borrow();
                    for view in &s.views {
                        unsafe {
                            ShowWindow(view.window.hwnd().cast(), SW_SHOWNOACTIVATE);
                        }
                    }
                    if let Some(view) = s.views.first() {
                        unsafe {
                            SetForegroundWindow(view.window.hwnd().cast());
                        }
                    } else if let Some(settings) = &s.settings {
                        unsafe {
                            ShowWindow(settings.hwnd().cast(), SW_RESTORE);
                            SetForegroundWindow(settings.hwnd().cast());
                        }
                    }
                }
                return Some(0);
            }
            if msg == WM_SETTINGCHANGE {
                // The runtime survives when all pane and settings windows are closed.
                luciddesk_window::controls::motion::refresh_animations_enabled();
            }
            if matches!(msg, WM_SETTINGCHANGE | WM_FONTCHANGE | WM_THEMECHANGED) { super::assets::invalidate_font(); }
            language_dirty |= msg == WM_SETTINGCHANGE || msg == super::wake::READY;
            if matches!(msg, WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED | WM_POWERBROADCAST) {
                layout_dirty = true;
            } else if taskbar_created != 0 && msg == taskbar_created {
                shortcut::invalidate();
                reconnect_hint = true;
                layout_dirty = true;
            } else if msg != WM_TIMER && msg != super::wake::READY {
                return None;
            }
            if msg == super::wake::READY {
                layout_dirty |= received.received();
                peek::worker::report_error();
            }
            if let Some(state) = weak.upgrade() {
                if state.try_borrow_mut().is_ok() {
                    unsafe { KillTimer(raw.cast(), 2); }
                    if let Err(error) = monitor::process::poll(&state) {
                        luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "monitor.process", &error);
                    }
                    if std::mem::take(&mut language_dirty) {
                        let result = (|| -> Result<(), String> {
                            let changed = {
                                let s = state.borrow();
                                let changed = crate::i18n::initialize(&s.store)?;
                                if changed {
                                    // A font preference read failure must not swallow the
                                    // notification after the active language has changed.
                                    if let Err(error) = fonts::load(&s.store) {
                                        luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "pane.runtime", &format!("Language font refresh: {error}"));
                                    }
                                }
                                changed
                            };
                            if changed {
                                // Text renderers refresh their language-dependent formats
                                // on repaint. Keep item snapshots, selection, scroll and
                                // any uncommitted rename intact; no data reload is needed.
                                // Notify after releasing PaneApp, including owned windows.
                                unsafe extern "system" fn notify(hwnd: windows_sys::Win32::Foundation::HWND, _: isize) -> i32 {
                                    unsafe { PostMessageW(hwnd, crate::i18n::CHANGED, 0, 0); InvalidateRect(hwnd, std::ptr::null(), 0); }
                                    1
                                }
                                unsafe { EnumThreadWindows(GetWindowThreadProcessId(raw.cast(), std::ptr::null_mut()), Some(notify), 0); }
                            }
                            Ok(())
                        })();
                        if let Err(error) = result { luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "pane.runtime", &format!("Language refresh: {error}")); }
                    }

                    hybrid::rename_transaction::retry_pending(&state);
                    let folder_renames = {
                        let mut s = state.borrow_mut();
                        if let Some(runtime) = &mut s.runtime {
                            if std::mem::take(&mut layout_dirty) {
                                runtime.layouts.invalidate();
                            }
                            if std::mem::take(&mut reconnect_hint) {
                                runtime.reconnect_failures = 0;
                                runtime.last_attempt = Instant::now() - reconnect_delay(0);
                            }
                        }
                        shortcut::poll(&s);
                        sorting::poll(&mut s);
                        let folder_renames = folder::poll(&mut s);
                        if s.session.is_some() {
                            hybrid::tick(&mut s);
                        }
                        folder_renames
                    };
                    for (id, identity) in folder_renames {
                        if let Err(message) = events::handle(&state, id, Event::RenameItem(identity)) {
                            luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "pane.runtime", &format!("New folder item rename: {message}"));
                        }
                    }
                    let previous = {
                        let s = state.borrow();
                        (status(&s), backup_status(&s), show_hotkey::status())
                    };
                    let managed = state.borrow().runtime.is_some();
                    if managed && let Err(error) = maintain(&state, false) {
                        luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "pane.runtime", &format!("Runtime recovery: {error}"));
                    }
                    if let Err(error) = monitor::process::start_when_due(&state) {
                        luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "monitor.process", &error);
                    }
                    let s = state.borrow();
                    reveal_hotkey.update(raw as isize, show_hotkey::enabled(&s.store).then(|| show_hotkey::settings(&s.store)));
                    show_hotkey::update_status(reveal_hotkey.message());
                    unsafe {
                        if let Some(delay) = next_work(&s, &reveal_hotkey) {
                            SetTimer(raw.cast(), 2, delay, None);
                        }
                    }
                    if previous != (status(&s), backup_status(&s), show_hotkey::status())
                        && let Some(settings) = &s.settings
                    {
                        unsafe {
                            InvalidateRect(settings.hwnd().cast(), std::ptr::null(), 0);
                        }
                    }
                } else {
                    // Nested COM/menu callbacks can temporarily hold PaneApp.
                    // Retry the coalesced notification instead of dropping it.
                    unsafe {
                        SetTimer(raw.cast(), 2, 25, None);
                    }
                }
            }
            Some(0)
        })
        .create()
        .map_err(|e| e.to_string())?;
    super::wake::protect_dispatch(window.hwnd() as isize)?;
    peek::worker::bind(wake.clone());
    wake.bind(window.hwnd() as isize);
    Ok(window)
}

#[cfg(test)]
mod tests {
    #[test]
    fn all_connection_failure_phases_share_the_recovery_grace_period() {
        let mut notice = super::ConnectionNotice::default();
        for error in ["Shell not ready", "Inventory changed", "Hook not ready", "Synchronization timeout"] {
            assert!(notice.error_changed(Some(error)));
            assert!(!notice.update(true, false));
            assert!(!notice.unavailable);
            assert_eq!(notice.generation, 0);
        }
        assert!(!notice.update(false, false), "recovery before the deadline must stay silent");
        assert!(notice.update(true, true), "persistent failures must still warn");
        let queued_generation = notice.generation;
        assert!(!notice.update(true, true), "retries must not repeat the warning");
        assert!(notice.update(false, false), "recovery must invalidate queued warnings");
        assert_ne!(notice.generation, queued_generation);
        assert!(!notice.unavailable);
        assert!(!notice.update(true, false), "a new disconnect gets its own grace period");
        assert!(notice.update(true, true));
    }

    #[test]
    fn connection_failure_capture_survives_recovery_and_notice_deduplication() {
        let mut app = super::super::tests::test_state();
        let directory = tempfile::tempdir().unwrap();
        let mut runtime = super::State::new(directory.path().join("workspace.db"));
        let error = "Hook load failed: 0x80070005";
        runtime.desktop_error = Some(error.into());
        runtime.notice.transition(true);
        runtime.notice.error_changed(Some(error));
        app.runtime = Some(runtime);
        let state = Rc::new(RefCell::new(app));
        // An already displayed/recorded notice must not prevent diagnostic capture.
        super::notify_connection(&state);
        super::notify_connection(&state);
        {
            let mut s = state.borrow_mut();
            let r = s.runtime.as_mut().unwrap();
            r.desktop_error = None;
            r.notice.transition(false);
            r.notice.error_changed(None);
        }
        super::notify_connection(&state);
        let snapshot = diagnostics::Snapshot::capture(&state.borrow());
        let report = snapshot.report();
        assert!(report.contains(error));
        assert!(report.matches(error).count() >= 2);
        assert!(report.contains("Current desktop connection error:\r\nNone"));
    }

    #[test]
    fn changed_failure_is_logged_without_a_second_notification() {
        let mut notice = super::ConnectionNotice::default();
        assert!(notice.transition(true));
        assert!(notice.error_changed(Some("snapshot")));
        assert!(!notice.transition(true));
        assert!(!notice.error_changed(Some("snapshot")));
        assert!(notice.error_changed(Some("hook")));
        assert_eq!(notice.generation, 1);
        assert!(notice.transition(false));
        assert!(notice.error_changed(None));
        assert!(!notice.error_changed(None));
    }

    #[test]
    fn saved_language_notifies_open_windows_without_restart() {
        let _apartment = crate::pane::test_support::apartment();
        crate::i18n::with_locale(0, || {
            let state = Rc::new(RefCell::new(super::super::tests::test_state()));
            let observed = Rc::new(std::cell::Cell::new(false));
            let flag = observed.clone();
            let observer = windows_window::Window::new("language observer")
                .size(1, 1).style(WS_POPUP)
                .on_message(move |_, msg, _, _| {
                    if msg == crate::i18n::CHANGED { flag.set(true); return Some(0); }
                    None
                }).create().unwrap();
            let runtime = supervisor(&state).unwrap();
            state.borrow().store.save_preference("language", "en-US").unwrap();
            unsafe { SendMessageW(runtime.hwnd().cast(), super::super::wake::READY, 0, 0); }
            assert_eq!(crate::i18n::language(), "en-US");
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&raw mut msg, observer.hwnd().cast(), crate::i18n::CHANGED, crate::i18n::CHANGED, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
            }
            assert!(observed.get());
            state.borrow().store.save_preference("language", "zh-CN").unwrap();
            unsafe { SendMessageW(runtime.hwnd().cast(), super::super::wake::READY, 0, 0); }
            assert_eq!(crate::i18n::language(), "zh-CN");
        });
    }

    use super::*;

    #[test]
    fn reconnect_retries_start_fast_and_remain_bounded() {
        let delays: Vec<_> = (1..=9).map(|n| reconnect_delay(n).as_millis()).collect();
        assert_eq!(delays, [250, 500, 1000, 2000, 4000, 8000, 10000, 10000, 10000]);
        assert_eq!(reconnect_delay(u8::MAX), Duration::from_secs(10));
        assert_eq!(reconnect_delay(0), Duration::from_millis(250));
    }

    #[test]
    fn readiness_retries_are_fast_without_changing_hook_failure_backoff() {
        let mut runtime = State::new("unused.db".into());
        for (failures, milliseconds) in [(1, 250), (2, 500), (3, 1000), (4, 2000), (255, 2000)] {
            runtime.reconnect_failures = failures;
            assert_eq!(runtime.retry_delay(), Duration::from_millis(milliseconds));
        }
        runtime.waiting_for_desktop = false;
        assert_eq!(runtime.retry_delay(), Duration::from_secs(10));
    }

    #[test]
    fn pending_readiness_is_single_flight_and_failure_never_attaches() {
        let mut app = super::super::tests::test_state();
        let mut runtime = State::new("unused.db".into());
        let (probe, sender) = desktop_ready::Probe::pending();
        runtime.readiness = Some(probe);
        let attempt = runtime.last_attempt;
        app.runtime = Some(runtime);
        let state = Rc::new(RefCell::new(app));
        for _ in 0..3 { reconnect(&state); }
        {
            let s = state.borrow();
            let runtime = s.runtime.as_ref().unwrap();
            assert!(runtime.readiness.is_some());
            assert_eq!(runtime.last_attempt, attempt);
            assert_eq!(runtime.reconnect_failures, 0);
            assert!(s.session.is_none());
        }
        sender.send(Err("Shell not ready".into())).unwrap();
        reconnect(&state);
        let s = state.borrow();
        let runtime = s.runtime.as_ref().unwrap();
        assert!(runtime.readiness.is_none());
        assert!(runtime.waiting_for_desktop);
        assert_eq!(runtime.reconnect_failures, 1);
        assert_eq!(runtime.desktop_error.as_deref(), Some("Shell not ready"));
        assert!(!runtime.notice.unavailable, "transient startup errors must not open a warning");
        assert!(s.session.is_none());
    }

    #[test]
    fn reload_retires_the_observer_and_restarts_after_the_old_worker_finishes() {
        use std::{cell::Cell, rc::Weak};

        struct Observer {
            state: Weak<RefCell<PaneApp>>,
            released: Rc<Cell<bool>>,
        }

        impl Drop for Observer {
            fn drop(&mut self) {
                let state = self.state.upgrade().unwrap();
                assert!(state.try_borrow().is_ok(), "observer closes outside the app borrow");
                self.released.set(true);
            }
        }

        let _apartment = super::super::test_support::apartment();
        let mut app = super::super::tests::test_state();
        app.runtime = Some(State::new("unused.db".into()));
        app.runtime.as_ref().unwrap().updates.borrow_mut().set_automatic_enabled(false, Instant::now());
        app.store.save_preference("auto_check_updates", "true").unwrap();
        let state = Rc::new(RefCell::new(app));
        let released = Rc::new(Cell::new(false));
        let observer = Observer { state: Rc::downgrade(&state), released: Rc::clone(&released) };
        let (old, sender) = desktop_ready::Probe::pending_with(move |_, _| {
            let _observer = observer;
            panic!("reload must discard the old inventory");
        });
        state.borrow_mut().runtime.as_mut().unwrap().readiness = Some(old);

        reload(&state).unwrap();
        assert!(released.get());
        let deadline = state.borrow().runtime.as_ref().unwrap().updates.borrow().automatic_deadline(true);
        assert!(deadline.is_some_and(|deadline| deadline <= Instant::now()));
        reconnect_with(&state, |_, _| panic!("native collection is still pending"));

        sender.send(Ok(hybrid::inventory::Inventory {
            icon_size: 48,
            spacing: (64, 64),
            dpi: 96,
            items: Vec::new(),
        })).unwrap();
        let (replacement, _replacement_sender) = desktop_ready::Probe::pending();
        let started = Cell::new(false);
        reconnect_with(&state, |_, generation| {
            assert_eq!(generation, 1);
            started.set(true);
            Ok(replacement)
        });
        assert!(started.get());
        let s = state.borrow();
        let runtime = s.runtime.as_ref().unwrap();
        assert!(runtime.readiness.is_some());
        assert_eq!(runtime.reconnect_failures, 0);
    }

    #[test]
    fn nested_reconnect_does_not_start_another_shell_connection() {
        let mut app = super::super::tests::test_state();
        let mut runtime = State::new(std::path::PathBuf::from("unused-reconnect-test.db"));
        runtime.reconnecting = true;
        runtime.reconnect_failures = 3;
        let attempt = runtime.last_attempt;
        app.runtime = Some(runtime);
        let state = Rc::new(RefCell::new(app));
        reconnect(&state);
        let s = state.borrow();
        let runtime = s.runtime.as_ref().unwrap();
        assert!(runtime.reconnecting);
        assert_eq!(runtime.last_attempt, attempt);
        assert_eq!(runtime.reconnect_failures, 3);
        assert!(s.session.is_none());
    }

    #[test]
    fn store_changes_wake_runtime_without_a_fixed_heartbeat() {
        let root = tempfile::tempdir().unwrap();
        let mut app = super::super::tests::test_state();
        app.workspace = Workspace::default();
        app.runtime = Some(State::new(root.path().join("workspace.db")));
        let state = Rc::new(RefCell::new(app));
        let supervisor = supervisor(&state).unwrap();
        unsafe {
            let mut message = MSG::default();
            // Remove the initial bind notification so only the write can wake us.
            PeekMessageW(&raw mut message, supervisor.hwnd().cast(), super::super::wake::READY, super::super::wake::READY, PM_REMOVE);
        }
        state.borrow().wake.received();
        state.borrow().store.save_preference("event-test", "written").unwrap();
        unsafe {
            let mut message = MSG::default();
            assert_ne!(PeekMessageW(&raw mut message, supervisor.hwnd().cast(), super::super::wake::READY, super::super::wake::READY, PM_REMOVE), 0);
            assert_eq!(KillTimer(supervisor.hwnd().cast(), 1), 0, "no fixed heartbeat");
        }
    }
    #[test]
    fn folder_completion_reaches_supervisor_without_timer_polling() {
        let root = std::env::temp_dir().join(format!(
            "luciddesk-wake-folder-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let state = Rc::new(RefCell::new(super::super::tests::test_state()));
        let id = PanelId::new(2);
        state
            .borrow_mut()
            .workspace
            .panel_mut(id)
            .unwrap()
            .set_folder(Some(root.clone()));
        folder::ensure(&mut state.borrow_mut(), id).unwrap();
        let supervisor = supervisor(&state).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while state.borrow().folders[&id].loading && Instant::now() < deadline {
            unsafe {
                let mut msg = MSG::default();
                // Deliberately do not dispatch WM_TIMER: the worker notification
                // must deliver the initial snapshot even if it finished pre-bind.
                while PeekMessageW(
                    &raw mut msg,
                    supervisor.hwnd().cast(),
                    super::super::wake::READY,
                    super::super::wake::READY,
                    PM_REMOVE,
                ) != 0
                {
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!state.borrow().folders[&id].loading);
        assert!(state.borrow().folders[&id].status.is_none());
        drop(supervisor);
        state.borrow_mut().folders.clear();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn suspended_desktop_preserves_membership_and_independent_panes() {
        let _sta = crate::pane::test_support::apartment();
        let _everything = everything_settings::everything_available_for_test();
        let state = Rc::new(RefCell::new(super::super::tests::test_state()));
        create_view(&state, PanelId::new(1)).unwrap();
        handle(
            &state,
            PanelId::new(0),
            Event::MapFolder(std::env::temp_dir()),
        )
        .unwrap();
        handle(&state, PanelId::new(0), Event::EnableSearch).unwrap();
        let before = state.borrow().workspace.clone();
        let independent: Vec<_> = state
            .borrow()
            .views
            .iter()
            .filter(|v| v.id != PanelId::new(1))
            .map(|v| (v.id, v.window.hwnd()))
            .collect();
        assert_eq!(
            state.borrow().drops.len(),
            1,
            "folder drops must register without a desktop session"
        );
        suspend(&state);
        assert_eq!(state.borrow().workspace, before);
        assert_eq!(state.borrow().views.len(), 2);
        for (id, hwnd) in independent {
            assert!(
                state
                    .borrow()
                    .views
                    .iter()
                    .any(|v| v.id == id && v.window.hwnd() == hwnd)
            );
            unsafe {
                SendMessageW(hwnd.cast(), WM_DISPLAYCHANGE, 0, 0);
            }
        }
        let mut msg = MSG::default();
        assert_eq!(
            unsafe {
                PeekMessageW(
                    &raw mut msg,
                    std::ptr::null_mut(),
                    WM_QUIT,
                    WM_QUIT,
                    PM_REMOVE,
                )
            },
            0
        );
        let mut s = state.borrow_mut();
        s.drops.clear();
        for view in &s.views {
            window::prepare_close(view.window.hwnd().cast());
        }
    }
}

#[cfg(test)]
mod connection_notice_tests {
    #[test]
    fn retries_do_not_repeat_notice_but_new_outages_do() {
        let mut notice = super::ConnectionNotice::default();
        assert!(!notice.transition(false));
        assert!(notice.transition(true));
        let first = notice.generation;
        for _ in 0..50 { assert!(!notice.transition(true)); }
        assert_eq!(notice.generation,first);
        assert!(notice.transition(false));
        assert!(notice.transition(true));
        assert_ne!(notice.generation,first);
    }
}
