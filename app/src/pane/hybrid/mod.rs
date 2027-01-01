//! Pane UI with Explorer-owned desktop membership, drawing, layout and input.
mod audit;
mod audit_schedule;
mod classification;
mod icon_changes;
mod icons;
mod image_retention;
mod shortcut_retention;
pub(super) mod inventory;
mod organize;
mod origins;
pub(in crate::pane) mod rename_transaction;
use luciddesk_shell::icons::RECYCLE_BIN_PARSING_NAME;
use super::search::everything_settings;
use super::*;
use audit::DesktopAudit;
pub(super) use classification::KEY as CLASSIFICATION_KEY;
pub(super) use classification::{Move as OrganizeMove, RuleTrial};
pub(super) use icons::refresh_icons;
pub(super) use icons::IconPrewarm;
use icons::{queue_pane_icons, retain_pane_images};
use inventory::Inventory;
use organize::OrganizeRequest;
pub(super) use organize::{
    OrganizeOutcome, OrganizePreview, OrganizeUndo, PreviewChange, PreviewEntry, SkipReason, apply_organize,
    preview_organize, test_rule, undo_organize,
};
use luciddesk_explorer::{
    filter::{DesktopDrop, DesktopDropItem, FilterSession},
    notifications::{DESKTOP_EXIT_MESSAGE, DESKTOP_INPUT_MESSAGE},
};
pub(super) use rename_transaction::commit as rename_item;
use std::{
    cell::Cell,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(super) struct Session {
    wake: wake::Wake,
    // Drop the Hook before its owner HWND and before the pane windows.
    hook: Rc<FilterSession>,
    pending_origins: Option<(origins::Request, luciddesk_explorer::filter::OriginExchange)>,
    published_layout: Option<String>,
    _icon_subscription: luciddesk_shell::DesktopChangeSubscription,
    recycle_subscription: Option<luciddesk_shell::DesktopChangeSubscription>,
    recycle_retry: Instant,
    _controller: windows_window::Window,
    icons_dirty: Rc<RefCell<icon_changes::Pending>>,
    icon_due: Option<Instant>,
    icon_source_size: icons::SourceSize,
    icon_reload: Option<icons::RefreshJob>,
    icon_refresh_failures: u32,
    pub(super) view: isize,
    snapshot: Inventory,
    last_reconcile: Instant,
    classification: classification::Automatic,
    organize: Option<OrganizeRequest>,
    audit: DesktopAudit,
    last_tick: Instant,
    tick_deferred: bool,
    last_icon_scan: Instant,
    published: RefCell<Option<Vec<String>>>,
    membership_pending: Option<Instant>,
    desktop_drops: Vec<DesktopDrop>,
    sender: mpsc::Sender<Loaded>,
    requested: std::collections::HashSet<String>,
    drop_icons: std::collections::HashSet<String>,
    icon_failures: HashMap<String, (u32, Instant)>,
    image_retention: image_retention::ImageRetention,
    shortcut_retention: shortcut_retention::ShortcutRetention,
    initial_batches: usize,
    desktop_operation_active: Cell<bool>,
    last_pane_input: Cell<Option<u32>>,
    pending_desktop_input: Rc<Cell<Option<u32>>>,
    dirty: Rc<Cell<bool>>,
    retry_after: Option<Instant>,
    last_failure: Option<String>,
    pending_workspace_save: bool,
    save_due: Option<Instant>,
}

impl Session {
    // Reconciliation keeps inventory order. Verify the identity during pending renames.
    pub(super) fn desktop_entry(&self, index: usize, identity: &ShellIdentity) -> Option<&luciddesk_shell::ShellEntry> {
        self.snapshot.items.get(index).filter(|entry| &entry.identity == identity)
    }

    pub(super) fn is_alive(&self) -> bool {
        self.hook.is_alive()
    }

    pub(super) fn terminal_failure(&self) -> Option<String> {
        self.hook.terminal_failure()
    }

    pub(super) fn sync_confirmed(&self) -> bool {
        self.membership_pending.is_none() && self.published.borrow().is_some()
    }

    pub(super) fn layout_ready(&self) {
        self.dirty.set(true);
        self.wake.notify();
    }

    fn can_start_desktop_operation(&self) -> bool {
        self.is_alive() && !self.desktop_operation_active.get()
    }
}

pub(super) fn discard_inactive_images(s: &mut PaneApp) {
    if let Some(session) = &mut s.session {
        session.image_retention.invalidate(&mut s.images);
    }
}

pub(super) fn visibility_hook(s: &PaneApp) -> Option<(Rc<FilterSession>, bool)> {
    s.session.as_ref().map(|h| (Rc::clone(&h.hook),
        h.membership_pending.is_none() && h.can_start_desktop_operation()))
}

pub(super) fn folder_keys(s: &PaneApp) -> std::collections::HashSet<String> {
    s.session
        .as_ref()
        .map(|session| {
            session
                .snapshot
                .items
                .iter()
                .filter(|entry| entry.attributes.filesystem_directory == Some(true))
                .map(|entry| entry.identity.persistent_key())
                .collect()
        })
        .unwrap_or_default()
}

/// Desired Explorer-hidden names, independent of image loading and submitted IPC.
pub(super) fn desired_membership(s: &PaneApp) -> Vec<String> {
    pane_names(s, |_| true)
}

/// Explorer may hide an item only once the pane can draw its image.
fn hidden_names(s: &PaneApp) -> Vec<String> {
    pane_names(s, |identity| s.images.contains_key(&identity.persistent_key()))
}

fn pane_names(s: &PaneApp, include: impl Fn(&ShellIdentity) -> bool) -> Vec<String> {
    let mut names: Vec<_> = s.workspace.desktop_items().iter()
        .filter(|item| matches!(item.placement(), DesktopPlacement::Pane { .. }))
        .map(|item| item.identity())
        .filter(|id| include(id) && !rename_transaction::awaiting_identity(s, id))
        .map(|id| id.activation_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names.dedup();
    names
}
pub(super) fn membership_status(s: &PaneApp) -> &'static str {
    let Some(session) = &s.session else {
        return "disconnected";
    };
    if !session.is_alive() {
        return "disconnected";
    }
    if session.desktop_operation_active.get() {
        return "deferred";
    }
    if session.membership_pending.is_some()
        || session.published.borrow().as_ref() != Some(&desired_membership(s))
    {
        "pending"
    } else {
        "applied"
    }
}

pub(super) fn drop_icon_pending(s: &PaneApp, key: &str) -> bool {
    s.session.as_ref().is_some_and(|h| h.drop_icons.contains(key))
}
pub fn run(path: &Path, title: Option<String>) -> Result<(), String> {
    let _ole = luciddesk_shell::ShellApartment::initialize_sta().map_err(|e| e.to_string())?;
    let _graphics = super::native_graphics::GraphicsLifetime;
    let first_run = !path.exists();
    let store = WorkspaceStore::open(path).map_err(|e| e.to_string())?;
    load_log_level(&store)?;
    super::native_graphics::load(&store)?;
    crate::plugins::initialize(&store)?;
    crate::i18n::initialize(&store)?;
    super::peek::load(&store)?;
    fonts::load(&store)?;
    interface_flags::load(&store)?;
    // Overlap the isolated host's cold start with workspace loading and
    // window creation. Local compact metadata and SVGs still wait for startup.
    super::shell_menu::prewarm_host();
    let mut workspace = store.load_workspace().map_err(|e| e.to_string())?;
    let (message_theme, message_backdrop) = workspace.appearance_or_default();
    theme::set_message_appearance(message_theme, message_backdrop);
    // Migrate older workspaces that allowed multiple search panes.
    let duplicates: Vec<_> = workspace
        .panels()
        .iter()
        .filter(|p| p.is_search())
        .skip(1)
        .map(Panel::id)
        .collect();
    let mut workspace_changed = !duplicates.is_empty();
    for id in duplicates {
        remove_panel(&mut workspace, id);
    }
    let monitors = luciddesk_window::enumerate_monitors();
    if workspace.panels().is_empty() && first_run {
        let mut pane = Panel::new(
            PanelId::new(1),
            title
                .clone()
                .unwrap_or_else(|| crate::i18n::text("ui-new-panel-title").into()),
            display_layout::new_pane(&workspace, false),
        );
        layout_defaults::Mode::load(&store)?.apply(&mut pane);
        workspace.add_panel(pane).map_err(|e| e.to_string())?;
        workspace_changed = true;
    } else if let Some(title) = title.filter(|_| !workspace.panels().is_empty()) {
        let id = workspace.panels()[0].id();
        let panel = workspace.panel_mut(id).unwrap();
        if panel.title() != title {
            panel.set_title(title);
            workspace_changed = true;
        }
    }
    let (_, receiver) = mpsc::channel();
    let state = Rc::new(RefCell::new(PaneApp {
        monitors: Default::default(),
        monitor_child: false,
        sorting: Default::default(),
        preview: crate::pane::events::AppearancePreview::default(),
        wake: Default::default(),
        folders: HashMap::new(),
        folder_images: Default::default(),
        folder_entry_mode: std::cell::Cell::new(None),
        tab_models: HashMap::new(),
        settings: None,
        panel_settings: None,
        startup: crate::startup::Service::default(),
        organizer: None,
        session: None,
        pending_desktop_renames: Vec::new(),
        last_organize: None,
        drops: Vec::new(),
        runtime: Some(runtime::State::new(path.to_path_buf())),
        workspace,
        store,
        views: Vec::new(),
        images: HashMap::new(),
        receiver,
    }));
    let layout_changes = display_layout::initialize(&mut state.borrow_mut(), monitors)?;
    if workspace_changed || layout_changes.workspace {
        let mut s = state.borrow_mut();
        let PaneApp { store, workspace, .. } = &mut *s;
        store.save_workspace(workspace).map_err(|e| e.to_string())?;
    }
    shortcut::sync(&state.borrow());
    let prewarm = IconPrewarm::start(&state.borrow());
    state.borrow_mut().runtime.as_mut().unwrap().icon_prewarm = prewarm;
    // Read the desktop in parallel with independent windows. The supervisor's
    // initial wake also handles a snapshot completed before it could bind.
    runtime::reconnect(&state);
    let search_enabled = everything_settings::configured_enabled(&state.borrow().store)?;
    let ids: Vec<_> = state
        .borrow()
        .workspace
        .panels()
        .iter()
        .filter(|p| {
            (!p.is_search() || search_enabled)
                && (tabs::independent(&state.borrow().workspace, p.id())
                    || state.borrow().session.is_some())
        })
        .map(Panel::id)
        .collect();
    for id in ids {
        create_view(&state, id)?;
    }
    let tray_state = Rc::downgrade(&state);
    let appearance_state = Rc::downgrade(&state);
    let tray = crate::tray::Tray::new(
        move || {
            appearance_state
                .upgrade()
                .map(|state| {
                    let s = state.borrow();
                    let (theme, backdrop) = s.workspace.appearance_or_default();
                    let show_shortcut = show_hotkey::enabled(&s.store)
                        .then(|| show_hotkey::label(show_hotkey::settings(&s.store)));
                    let available_update = s
                        .runtime
                        .as_ref()
                        .and_then(|r| r.updates.borrow().available_version().map(str::to_owned));
                    crate::tray::MenuState {
                        theme,
                        backdrop,
                        search_enabled: search::everything_settings::configured_enabled(&s.store)
                            .unwrap_or(false),
                        show_shortcut,
                        desktop_disconnected: s.session.is_none(),
                        panels_hidden: desktop_toggle::hidden(),
                        available_update,
                    }
                })
                .unwrap_or(crate::tray::MenuState {
                    theme: luciddesk_core::PanelTheme::System,
                    backdrop: luciddesk_core::Backdrop::DEFAULT,
                    search_enabled: false,
                    show_shortcut: None,
                    desktop_disconnected: false,
                    panels_hidden: false,
                    available_update: None,
                })
        },
        move |action, tray_hwnd| {
            let Some(state) = tray_state.upgrade() else {
                return;
            };
            match action {
                crate::tray::Action::ReconnectDesktop => {
                    if let Err(error) = handle(&state, PanelId::new(0), Event::RetryDesktop) {
                        crate::error_report::error_in(0, "tray.reconnect", &error);
                    }
                }
                crate::tray::Action::Update => {
                    if let Err(error) = settings::show_updates(&state, tray_hwnd) {
                        crate::error_report::error_in(0, "tray.update", &error);
                    }
                }
                crate::tray::Action::Search => search::activate(&state),
                crate::tray::Action::Organize => {
                    if let Err(error) = settings::show_organize_preview(&state, tray_hwnd) {
                        crate::error_report::error_in(0, "tray.organize", &error);
                    }
                }
                crate::tray::Action::Refresh => {
                    let mut s = state.borrow_mut();
                    refresh_icons(&mut s);
                    for source in s.folders.values() {
                        source.refresh();
                    }
                    for view in &s.views {
                        if s.workspace.panel(view.id).is_some_and(Panel::is_search) {
                            search::refresh(view.window.hwnd().cast());
                        }
                    }
                    s.wake.notify();
                }
                crate::tray::Action::NewFolder => {
                    if let Err(error) = handle(&state, PanelId::new(0), Event::NewFolder) {
                        crate::error_report::error_in(0, "tray.folder.new", &error);
                    }
                }
                crate::tray::Action::Settings => {
                    if let Err(error) = settings::show_home(&state, Some(tray_hwnd)) {
                        crate::error_report::error_in(0, "tray.settings", &error);
                    }
                }
                crate::tray::Action::Exit => windows_window::quit(),
                crate::tray::Action::Show => quick_reveal::show_all(&state),
                crate::tray::Action::New => {
                    if let Err(error) = handle(&state, PanelId::new(0), Event::New) {
                        crate::error_report::error_in(0, "tray.desktop.new", &error);
                    }
                }
            }
        },
    )?;
    if let Err(error) = monitor::process::schedule_startup(&mut state.borrow_mut()) {
        luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "monitor.process", &error);
    }
    {
        let mut s = state.borrow_mut();
        // Folder and search windows can adjust their physical bounds after creation.
        if layout_changes.positions || !s.views.is_empty() {
            display_layout::record(&mut s, layout_changes)?;
        }
    }
    let supervisor = runtime::supervisor(&state)?;
    let control = control::start(&state)?;
    // Confirm readiness only after loading the workspace and starting the desktop services.
    crate::updates::notify_ready();
    super::shell_menu::prewarm_if_enabled();
    // Settings are opened only by an explicit user action, including offline startup.
    windows_window::run();
    if let Err(error) = desktop_toggle::restore(&state) {
        luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Error, "desktop.visibility", "Shutdown restore: {}", crate::error_report::diagnostic(&error));
    }
    crate::pane::render_trace(format_args!("shutdown: stop supervisor"));
    let mut monitors = std::mem::take(&mut state.borrow_mut().monitors);
    monitors.begin_shutdown();
    drop(control);
    drop(supervisor);
    drop(tray);
    // DETACH restores Explorer's Shell view and can synchronously call back
    // into our windows. Do not hold PaneApp's RefMut across native teardown.
    let session = state.borrow_mut().session.take();
    crate::pane::render_trace(format_args!("shutdown: detach Explorer begin"));
    drop(session);
    crate::pane::render_trace(format_args!("shutdown: detach Explorer returned"));
    monitors.shutdown();
    Ok(())
}

pub(super) fn start_connection(
    state: &Rc<RefCell<PaneApp>>,
    generation: u64,
) -> Result<super::desktop_ready::Probe, super::desktop_ready::ConnectError> {
    use super::desktop_ready::ConnectError;
    use diagnostics::{Operation, failure};
    desktop_toggle::connection_changed();
    let desktop = super::desktop_ready::Desktop::current().map_err(ConnectError::Stale)?;
    let view = desktop.view;
    let dirty = Rc::new(Cell::new(false));
    let notify = Rc::clone(&dirty);
    let icons_dirty = Rc::new(RefCell::new(icon_changes::Pending::default()));
    let icon_notify = Rc::clone(&icons_dirty);
    let input_receiver = Rc::downgrade(state);
    let pending_desktop_input = Rc::new(Cell::new(None));
    let pending_input = Rc::clone(&pending_desktop_input);
    let work_ready = state.borrow().wake.clone();
    let controller = windows_window::Window::new("LucidDesk Hybrid Controller")
        .quit_on_close(false)
        .size(1, 1)
        .style(WS_POPUP)
        .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
        .on_message(move |_, message, wparam, lparam| {
            if unsafe { luciddesk_window::visibility::defer_show(message, lparam, false) } {
                return Some(0);
            }
            if message == WM_DESTROY {
                // Releasing a failed/stale connection must not quit independent panes.
                Some(0)
            } else if message == DESKTOP_EXIT_MESSAGE {
                work_ready.notify();
                Some(0)
            } else if message == ICON_CHANGE_MESSAGE {
                notify.set(true);
                let event = windows::Win32::UI::Shell::SHCNE_ID(lparam as u32);
                if (event & windows::Win32::UI::Shell::SHCNE_ASSOCCHANGED).0 != 0 {
                    shortcut::invalidate();
                    folder::invalidate_types();
                }
                work_ready.notify();
                if luciddesk_diagnostics::enabled(luciddesk_diagnostics::Level::Debug) {
                    luciddesk_diagnostics::log(
                        luciddesk_diagnostics::Level::Debug,
                        "pane.hybrid",
                        &format!("icon-notify event={:x}", lparam),
                    );
                }
                let changes = unsafe { icon_changes::capture(wparam, event) };
                icon_notify.borrow_mut().notify(event, changes);
                Some(0)
            } else if message == RECYCLE_CHANGE_MESSAGE {
                work_ready.notify();
                icon_notify
                    .borrow_mut()
                    .add([icon_changes::Change::Name(RECYCLE_BIN_PARSING_NAME.into())]);
                Some(0)
            } else if message == luciddesk_explorer::notifications::DESKTOP_TOGGLE_MESSAGE {
                if wparam as isize == view {
                    desktop_toggle::request(lparam as u32);
                    work_ready.notify();
                }
                Some(0)
            } else if message == DESKTOP_INPUT_MESSAGE {
                work_ready.notify();
                if wparam as isize == view {
                    super::menu::on_desktop_input(lparam as u32);
                    pending_input.set(Some(lparam as u32));
                    if let Some(state) = input_receiver.upgrade() {
                        if let Ok(s) = state.try_borrow() {
                            clear_pane_selection_on_desktop_input(&s);
                        }
                    }
                }
                Some(0)
            } else {
                None
            }
        })
        .create()
        .map_err(|error| ConnectError::Attach(Operation::Controller, error.to_string()))?;
    // Subscribe before reading so changes during initialization are not lost.
    let icon_subscription = luciddesk_shell::DesktopChangeSubscription::register(
        controller.hwnd() as isize,
        ICON_CHANGE_MESSAGE,
    )
    .map_err(|error| ConnectError::Attach(Operation::SubscribeDesktop, error.to_string()))?;
    // A complete snapshot also proves ShellWindows is ready for the hook.
    let managed = managed_identities(&state.borrow());
    let member_keys = inventory::revision_keys(&managed);
    let observer = DesktopObserver {
        icon_subscription,
        controller,
        icons_dirty,
        pending_desktop_input,
        dirty,
    };
    super::desktop_ready::Probe::start(
        state.borrow().wake.clone(),
        desktop,
        managed,
        move |state, snapshot| {
            desktop.validate()
                .inspect_err(|error| failure(Operation::ValidateView, error))
                .map_err(ConnectError::Stale)?;
            if inventory::revision_keys(&managed_identities(&state.borrow())) != member_keys {
                return Err(ConnectError::Stale(
                    crate::i18n::text("ui-desktop-is-changing-group-refresh-deferred").into(),
                ));
            }
            finish_connection(state, view, observer, snapshot, generation)
        },
    ).map_err(|error| ConnectError::Attach(Operation::InitialInventory, error))
}

struct DesktopObserver {
    // Unsubscribe before destroying the owner window.
    icon_subscription: luciddesk_shell::DesktopChangeSubscription,
    controller: windows_window::Window,
    icons_dirty: Rc<RefCell<icon_changes::Pending>>,
    pending_desktop_input: Rc<Cell<Option<u32>>>,
    dirty: Rc<Cell<bool>>,
}

fn finish_connection(
    state: &Rc<RefCell<PaneApp>>,
    view: isize,
    observer: DesktopObserver,
    snapshot: Inventory,
    generation: u64,
) -> Result<(), super::desktop_ready::ConnectError> {
    use super::desktop_ready::ConnectError;
    use diagnostics::Operation;
    let DesktopObserver { icon_subscription, controller, icons_dirty, pending_desktop_input, dirty } =
        observer;
    let component_started = Instant::now();
    let hook_dll = crate::desktop_component::prepare()
        .map_err(|error| ConnectError::Attach(Operation::Component, format!("桌面连接准备失败 (Component): {error}")))?;
    diagnostics::completed(
        Operation::Component,
        format_args!("elapsed_ms={}", component_started.elapsed().as_millis()),
    );
    let attach_started = Instant::now();
    let (hook, timings) = FilterSession::connect_checked(view, controller.hwnd() as isize, &hook_dll.path)
        .map_err(|error| match error {
            luciddesk_explorer::filter::AttachError::Occupied(details) => ConnectError::Occupied(details),
            luciddesk_explorer::filter::AttachError::Failed(message) => ConnectError::Attach(Operation::AttachHook, message),
        })?;
    diagnostics::completed(
        Operation::AttachHook,
        format_args!(
            "view=0x{view:x} owner=0x{:x} dll={} elapsed_ms={} module_check_ms={} handshake_ms={}",
            controller.hwnd() as usize,
            hook_dll.path.display(),
            attach_started.elapsed().as_millis(),
            timings.modules.as_millis(),
            timings.handshake.as_millis(),
        ),
    );
    let wake = state.borrow().wake.clone();
    let audit = DesktopAudit::start(wake.clone()).map_err(|error| ConnectError::Attach(Operation::StartAudit, error))?;
    let (sender, receiver) = mpsc::channel();
    let session = Session {
        wake,
        hook: Rc::new(hook),
        _icon_subscription: icon_subscription,
        recycle_subscription: None,
        recycle_retry: Instant::now(),
        _controller: controller,
        icons_dirty,
        icon_due: None,
        icon_source_size: icons::SourceSize::default(),
        icon_reload: None,
        icon_refresh_failures: 0,
        view,
        snapshot,
        last_reconcile: Instant::now(),
        classification: Default::default(),
        organize: None,
        audit,
        last_tick: Instant::now() - Duration::from_millis(20),
        tick_deferred: false,
        last_icon_scan: Instant::now() - Duration::from_secs(1),
        published: RefCell::new(Some(Vec::new())),
        membership_pending: None,
        pending_origins: None,
        published_layout: None,
        desktop_drops: Vec::new(),
        sender,
        requested: Default::default(),
        drop_icons: Default::default(),
        icon_failures: HashMap::new(),
        image_retention: Default::default(),
        shortcut_retention: Default::default(),
        initial_batches: 0,
        desktop_operation_active: Cell::new(false),
        last_pane_input: Cell::new(None),
        pending_desktop_input,
        dirty,
        retry_after: None,
        last_failure: None,
        pending_workspace_save: false,
        save_due: None,
    };
    let mut s = state.borrow_mut();
    if s.runtime.as_ref().is_none_or(|runtime| runtime.desktop_generation != generation) {
        drop(s);
        return Ok(());
    }
    s.receiver = receiver;
    s.session = Some(session);
    // A fresh hook has no desired membership. Cached pane images may produce
    // no loading-completion event, so publish now rather than waiting for one.
    if let Err(error) = reconcile_inventory(&mut s)
        .map_err(|error| ConnectError::Attach(Operation::Reconcile, error))
        .and_then(|()| sync(&mut s).map_err(|error| ConnectError::Attach(Operation::PublishMembership, error)))
    {
        let session = s.session.take();
        drop(s);
        // Detach and subscription teardown can synchronously call our windows.
        drop(session);
        return Err(error);
    }
    Ok(())
}

pub(super) fn register_drop(state: &Rc<RefCell<PaneApp>>, id: PanelId) -> Result<(), String> {
    if state
        .borrow()
        .workspace
        .panel(id)
        .is_some_and(|p| p.is_search() || p.is_monitor())
    {
        return Ok(());
    }
    let hwnd = state
        .borrow()
        .views
        .iter()
        .find(|v| v.id == id)
        .unwrap()
        .window
        .hwnd();
    let registration = prepare_drop(state, id, hwnd.cast())?;
    state.borrow_mut().drops.push(registration);
    Ok(())
}

/// Register against the hidden HWND, keeping ownership local until the view is published.
pub(super) fn prepare_drop(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    hwnd: windows_sys::Win32::Foundation::HWND,
) -> Result<super::drag_drop::target::Registration, String> {
    let weak = Rc::downgrade(state);
    super::drag_drop::target::Registration::new(
        windows::Win32::Foundation::HWND(hwnd.cast()),
        if state
            .borrow()
            .workspace
            .panel(id)
            .is_some_and(|p| p.folder().is_some())
        {
            windows::Win32::System::Ole::DROPEFFECT_COPY
        } else {
            windows::Win32::System::Ole::DROPEFFECT_LINK
        },
        move |identities, pane_drag, drop_point| {
            let Some(state) = weak.upgrade() else {
                return false;
            };
            let Ok(s) = state.try_borrow_mut() else {
                return false;
            };
            if s.views
                .iter()
                .find(|v| v.id == id)
                .is_none_or(|v| v.model.borrow().collapsed)
            {
                return false;
            }
            if let Some(path) = s.folders.get(&id).map(|source| source.path.clone()) {
                if !folder::accepts_copy(identities, &path) {
                    return false;
                }
                if drop_point.is_none() {
                    return true;
                }
                let items = identities.to_vec();
                drop(s);
                return window::post_action(hwnd.cast(), move || {
                    if let Err(error) = luciddesk_shell::copy_to_folder(
                        windows::Win32::Foundation::HWND(hwnd.cast()),
                        &items,
                        &path,
                    ) {
                        crate::error_report::error_in(hwnd as isize, "shell.copy_to_folder", &error.to_string());
                    }
                });
            }
            if let Some(drag) = pane_drag {
                let Some(point) = drop_point else { return true };
                let drag = drag.clone();
                let point = POINT { x: point.screen.x, y: point.screen.y };
                drop(s);
                return window::post_action(hwnd.cast(), move || {
                    if let Err(error) = events::drop_from_ole(&mut state.borrow_mut(), Some((id, hwnd.cast())), &drag, point) {
                        window::defer_error(hwnd as isize, "desktop.operation", error);
                    }
                });
            }
            let keys: Option<Vec<_>> = identities
                .iter()
                .map(|identity| {
                    s.workspace
                        .desktop_items()
                        .iter()
                        .find(|i| i.identity().equivalent_to(identity))
                        .map(|i| i.identity().clone())
                })
                .collect();
            let Some(keys) = keys else {
                return false;
            };
            let Some(point) = drop_point else { return true; };
            let destination = s.views.iter().find(|view| view.id == id).and_then(|view| {
                let model = view.model.borrow();
                if !model.free_layout || model.is_list() { return None; }
                let screen = POINT { x: point.screen.x, y: point.screen.y };
                window::drop_destination(hwnd.cast(), &model, screen, None)?.1
            });
            drop(s);
            let offsets = destination.and_then(|_| point.offsets(keys.len(), window::common::scale(hwnd.cast())));
            // Explorer is the OLE caller. Apply membership only after returning
            // from Drop, so its desktop STA can process our asynchronous request.
            window::post_action(hwnd.cast(), move || {
                let mut s = state.borrow_mut();
                if s.workspace.panel(id).is_none()
                    || keys
                        .iter()
                        .any(|identity| s.workspace.desktop_item(identity).is_none())
                {
                    return;
                }
                let old = s.workspace.clone();
                normalize_pane_orders(&mut s);
                let mut reordered = Vec::new();
                if s.workspace.panel(id).is_some_and(Panel::fixed_grid) {
                    let keys: Vec<_> = keys.iter().filter(|key| !matches!(s.workspace.desktop_item(key).unwrap().placement(), DesktopPlacement::Pane { pane_id, .. } if *pane_id == id))
                        .map(ShellIdentity::persistent_key).collect();
                    if let Some(position) = destination
                        && s.workspace.panel(id).is_some_and(|p| p.free_layout() && !p.list_view())
                    {
                        free_layout::drop_desktop(&mut s.workspace, id, &keys, position, offsets.as_deref());
                    } else {
                        fixed_grid::place(&mut s.workspace, id, &keys, GridPosition::new(0, 0));
                    }
                } else {
                    let before = items_for(&s, id);
                    let mut at = before.len();
                    for identity in &keys {
                        s.workspace
                            .desktop_item_mut(identity)
                            .unwrap()
                            .set_placement(DesktopPlacement::Pane {
                                pane_id: id,
                                position: GridPosition::new(at as u32, 0),
                            });
                        at += 1;
                    }
                    if s.last_organize.is_some() {
                        let dropped: std::collections::HashSet<_> = keys.iter().map(ShellIdentity::persistent_key).collect();
                        let order = |items: Vec<Item>| items.into_iter().map(|item| item.identity.persistent_key());
                        reordered.extend(sorting::reordered_keys(order(before), order(items_for(&s, id)))
                            .filter(|key| dropped.contains(key)));
                    }
                }
                if let Err(error) = save_placement(&mut s, &keys) {
                    s.workspace = old;
                    let restored = sync(&mut s);
                    crate::pane::render_trace(format_args!(
                        "collection rollback: save={error}; restored={}", restored.is_ok()
                    ));
                    luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "pane.hybrid", &format!("Desktop collection rejected: {}", crate::error_report::diagnostic(&error)));
                } else if let Some(undo) = &mut s.last_organize {
                    undo.forget_moves(&reordered);
                }
                refresh_views(&mut s);
            })
        },
    )
    .map_err(|e| e.to_string())
}

pub(super) fn unregister_drop(state: &mut PaneApp, hwnd: windows_sys::Win32::Foundation::HWND) {
    state
        .drops
        .retain(|registration| registration.window().0 != hwnd);
}

fn managed_identities(s: &PaneApp) -> Vec<ShellIdentity> {
    s.workspace
        .desktop_items()
        .iter()
        .filter(|item| matches!(item.placement(), DesktopPlacement::Pane { .. }))
        .map(|item| item.identity().clone())
        .collect()
}
// Apply the captured inventory without another synchronous Shell enumeration.
fn reconcile_inventory(s: &mut PaneApp) -> Result<(), String> {
    update_inventory(s);
    // The first inventory after a restore applies the reloaded rules before publishing membership.
    classification::apply(s, true)?;
    if let Some(prewarm) = s.runtime.as_mut().and_then(|runtime| runtime.icon_prewarm.take()) {
        prewarm.apply(s);
    }
    finish_inventory_update(s);
    // The supervisor already ran its tick before attaching. Persist now so
    // sync can hand ready icons to Explorer while the panes are being created.
    // On failure the pending flag still blocks publication until a retry.
    flush_workspace(s);
    Ok(())
}

fn update_inventory(s: &mut PaneApp) {
    s.session
        .as_mut()
        .unwrap()
        .image_retention
        .invalidate(&mut s.images);
    normalize_pane_orders(s);
    let mut incoming: Vec<_> = s.session.as_ref().unwrap().snapshot.items.iter()
        .map(|item| DesktopItem::new(item.identity.clone(), item.display_name.clone())).collect();
    rename_transaction::retain_unresolved(s, &mut incoming);
    let h = s.session.as_mut().unwrap();
    let snapshot = &h.snapshot;
    h.shortcut_retention.reconcile(&mut s.workspace, incoming, Instant::now());
    let valid: Vec<_> = s.workspace.panels().iter().map(Panel::id).collect();
    for item in s.workspace.desktop_items_mut() {
        if matches!(item.placement(), DesktopPlacement::Pane { pane_id, .. } if !valid.contains(pane_id))
        {
            item.set_placement(DesktopPlacement::default());
        }
    }
    let live: std::collections::HashSet<_> = snapshot
        .items
        .iter()
        .map(|item| item.identity.persistent_key())
        .collect();
    s.images.retain(|key, _| live.contains(key));
    let h = s.session.as_mut().unwrap();
    h.requested.retain(|key| live.contains(key));
    h.icon_failures.retain(|key, _| live.contains(key));
    h.last_reconcile = Instant::now();
}

fn finish_inventory_update(s: &mut PaneApp) {
    queue_pane_icons(s, true);
    s.session.as_mut().unwrap().pending_workspace_save = true;
    // Never publish a new membership before this inventory is durable.
    refresh_views(s);
}

pub(super) fn classification_settings_changed(s: &mut PaneApp) {
    s.invalidate_organizer();
    let Some(session) = s.session.as_mut() else {
        return;
    };
    if let Ok(config) = s.store.classification_rules()
        && session.classification.set_enabled(config.enabled)
        && config.enabled
    {
        // The baseline must come from an audit started after the switch was enabled.
        session.audit.invalidate_snapshot();
        s.wake.notify();
    }
}

pub(super) fn record_released_items(s: &mut PaneApp, before: &Workspace) {
    if let Some(session) = &mut s.session {
        session.classification.record_released(before, &s.workspace);
    }
}

fn persist_pending(
    pending: &mut bool,
    save: impl FnOnce() -> Result<(), String>,
) -> Result<bool, String> {
    if !*pending {
        return Ok(false);
    }
    save()?;
    *pending = false;
    Ok(true)
}

fn retry_save(
    pending: &mut bool,
    due: &mut Option<Instant>,
    now: Instant,
    save: impl FnOnce() -> Result<(), String>,
) -> Result<bool, String> {
    if due.is_some_and(|deadline| now < deadline) {
        return Ok(false);
    }
    let result = persist_pending(pending, save);
    *due = result.is_err().then_some(now + Duration::from_secs(5));
    result
}

fn flush_workspace(s: &mut PaneApp) -> bool {
    let h = s.session.as_mut().unwrap();
    retry_save(
        &mut h.pending_workspace_save,
        &mut h.save_due,
        Instant::now(),
        || {
            s.store
                .save_workspace(&s.workspace)
                .map_err(|error| error.to_string())
        },
    )
    .inspect_err(|error| diagnostics::failure(diagnostics::Operation::SaveWorkspace, error))
    .unwrap_or_else(|error| {
        let error = fail_organize(h, error);
        luciddesk_diagnostics::log(
            luciddesk_diagnostics::Level::Warn,
            "pane.hybrid.save",
            &format!("Workspace save pending; retrying in 5s: {}", crate::error_report::diagnostic(&error)),
        );
        false
    })
}
// An IPC error does not cancel a request already accepted by Explorer.
// Invalidate before sending so even a rollback to the previous (possibly empty)
// set must be published again after a timeout or partial native update.
fn publish_membership(
    published: &RefCell<Option<Vec<String>>>,
    names: Vec<String>,
    published_layout: &mut Option<String>,
    layout: Option<String>,
    send: impl FnOnce(&[String], Option<String>) -> Result<(), String>,
) -> Result<(), String> {
    // A stable geometry needs one exchange even if a SET already hid the
    // same names during display debounce. Never resend just to omit hints.
    let refresh = layout.is_some() && layout != *published_layout;
    if !refresh && published.borrow().as_ref() == Some(&names) {
        return Ok(());
    }
    published.replace(None);
    send(&names, layout.clone())?;
    *published_layout = layout;
    published.replace(Some(names));
    Ok(())
}

pub(super) fn sync(s: &mut PaneApp) -> Result<(), String> {
    let Some(h) = s.session.as_ref() else {
        return Ok(());
    };
    if h.desktop_operation_active.get() {
        return Ok(());
    }
    if !h.is_alive() {
        let error = crate::i18n::text("ui-explorer-view-filter-disconnected");
        diagnostics::failure(diagnostics::Operation::ValidateHook, error);
        return Err(error.into());
    }
    let h = s.session.as_mut().unwrap();
    if let Some(started) = h.membership_pending {
        match h.hook.poll_hidden().inspect_err(|error| {
            diagnostics::failure(diagnostics::Operation::PollMembership, error)
        }) {
            Ok(false) => return Ok(()),
            Ok(true) => {
                h.membership_pending = None;
                origins::confirm(h, &s.store, s.runtime.as_ref());
                h.audit.invalidate();
                crate::pane::render_trace(format_args!(
                    "membership confirmed elapsed={}ms",
                    started.elapsed().as_millis()
                ));
            }
            Err(error) => {
                h.membership_pending = None;
                h.pending_origins = None;
                h.published.replace(None);
                h.dirty.set(true);
                return Err(error);
            }
        }
    }
    if h.pending_workspace_save {
        return Ok(());
    }
    if h.dirty.get() || !h.icons_dirty.borrow().is_empty() {
        h.image_retention.invalidate(&mut s.images);
    }
    let live = retain_pane_images(
        &s.workspace,
        &mut s.images,
        &mut h.image_retention,
        Instant::now(),
    );
    let names = hidden_names(s);
    let assigned = (!s.session.as_ref().unwrap().desktop_drops.is_empty())
        .then(|| desired_membership(s));
    let h = s.session.as_mut().unwrap();
    if let Some(assigned) = assigned {
        h.desktop_drops.retain_mut(|drop| {
            drop.items.retain(|item| assigned.binary_search(&item.name).is_err());
            !drop.items.is_empty()
        });
        if !h.desktop_drops.is_empty() {
            // A pane item can still be visible in Explorer while its hiding
            // update is pending. Its drop must be sent even if names did not change.
            h.published.replace(None);
        }
    }
    let layout = if names.is_empty() { None } else { origins::layout(s.runtime.as_ref(), &h.snapshot) };
    if let Err(error) = publish_membership(&h.published, names, &mut h.published_layout, layout, |names, layout| {
        let request = origins::Request::prepare(&s.store, &s.workspace, layout, names);
        let (fallback, exchange) = h.hook.submit_hidden_with_origins(
            names, &h.desktop_drops, h.snapshot.icon_size,
            request.as_ref().map_or(&[], |request| request.points.as_slice()),
        )?;
        h.pending_origins = request.zip(exchange);
        if let Some(reason) = fallback {
            luciddesk_diagnostics::emit!(
                luciddesk_diagnostics::Level::Warn,
                "pane.hybrid",
                "Sent desktop membership without drop positions: {}", crate::error_report::diagnostic(&reason)
            );
        }
        h.desktop_drops.clear();
        h.audit.invalidate_snapshot();
        h.membership_pending = Some(Instant::now());
        crate::pane::render_trace(format_args!(
            "membership submitted count={}",
            names.len()
        ));
        Ok(())
    })
    .inspect_err(|error| diagnostics::failure(diagnostics::Operation::PublishMembership, error))
    {
        // A failed immediate rollback may meet the same busy Explorer. Ensure
        // the supervisor retries the authoritative workspace after Drop returns.
        h.dirty.set(true);
        h.wake.notify();
        return Err(error);
    }
    h.icon_failures.retain(|key, _| live.contains(key));
    h.drop_icons.retain(|key| live.contains(key));
    queue_pane_icons(s, true);
    Ok(())
}

pub(super) fn clear_desktop_selection(s: &PaneApp) -> Result<(), String> {
    if let Some(h) = &s.session {
        if !h.is_alive() {
            // Focus can return again when the first error dialog closes. Let
            // the supervisor retire the session instead of opening another one.
            h.wake.notify();
            return Ok(());
        }
        h.last_pane_input
            .set(Some(unsafe { GetMessageTime() } as u32));
        if !h.desktop_operation_active.get() && h.membership_pending.is_none() {
            h.hook.clear_selection()?;
        }
    }
    Ok(())
}

pub(super) fn desktop_input_is_newer(input: u32, pane_input: Option<u32>) -> bool {
    // GetMessageTime wraps every 49.7 days. Equal ticks conservatively preserve
    // the pane's choice; compare event times, never foreground activation order.
    pane_input.is_none_or(|pane| input.wrapping_sub(pane) as i32 > 0)
}

fn clear_pane_selection_on_desktop_input(s: &PaneApp) {
    let Some(h) = &s.session else {
        return;
    };
    let Some(input) = h.pending_desktop_input.take() else {
        return;
    };
    // The first native press can arrive before Explorer activates its desktop.
    // Ordering protects a newer pane selection without discarding that press.
    if h.desktop_operation_active.get() || !desktop_input_is_newer(input, h.last_pane_input.get()) {
        return;
    }
    for view in &s.views {
        let Ok(mut model) = view.model.try_borrow_mut() else {
            // A nested paint/COM callback may still borrow the model. Keep the
            // event for the existing UI tick instead of silently losing it.
            h.pending_desktop_input.set(Some(input));
            continue;
        };
        let changed = model.selected.is_some() || !model.selection.is_empty() || model.focused;
        model.clear_selection();
        model.focused = false;
        if changed {
            unsafe {
                InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
            }
        }
    }
}

pub(super) fn desktop_preview_busy(state: &PaneApp) -> bool {
    state.session.as_ref().is_some_and(|session| session.desktop_operation_active.get())
}

pub(super) fn with_desktop_preview(
    state: &Rc<RefCell<PaneApp>>,
    open: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let hook = {
        let s = state.borrow();
        if desktop_preview_busy(&s) {
            return Ok(());
        }
        s.session.as_ref().map(|_| begin_desktop_operation(&s)).transpose()?
    };
    let Some(hook) = hook else { return open(); };

    // A failed PAUSE may have already changed the view. Always attempt RESUME
    // on the same session, without an application borrow across either call.
    let result = hook.pause(true).and_then(|_| open());
    let restored = hook.resume_preview();
    let s = state.borrow();
    if let Some(h) = s.session.as_ref().filter(|h| Rc::ptr_eq(&h.hook, &hook)) {
        h.desktop_operation_active.set(false);
        h.wake.notify();
    }
    result.and(restored)
}

pub(super) fn begin_desktop_operation(s: &PaneApp) -> Result<Rc<FilterSession>, String> {
    let h = s
        .session
        .as_ref()
        .ok_or(crate::i18n::text("ui-desktop-filter-is-not-ready"))?;
    if h.membership_pending.is_some() {
        return Err(crate::i18n::text("ui-desktop-groups-are-syncing-try-again-shortly").into());
    }
    if h.desktop_operation_active.replace(true) {
        return Err(crate::i18n::text("ui-finish-preview-or-rename").into());
    }
    h.last_pane_input
        .set(Some(unsafe { GetMessageTime() } as u32));
    Ok(Rc::clone(&h.hook))
}
pub(super) fn end_desktop_operation(s: &PaneApp) {
    if let Some(h) = &s.session {
        h.desktop_operation_active.set(false);
    }
}

pub(super) fn tick(s: &mut PaneApp) {
    clear_pane_selection_on_desktop_input(s);
    let h = s.session.as_ref().unwrap();
    if h.retry_after
        .is_some_and(|deadline| Instant::now() < deadline)
    {
        return;
    }
    match tick_once(s) {
        Ok(()) => {
            let h = s.session.as_mut().unwrap();
            h.retry_after = None;
            h.last_failure = None;
        }
        Err(error) => {
            let h = s.session.as_mut().unwrap();
            if h.last_failure.as_ref() != Some(&error) {
                luciddesk_diagnostics::log(
                    luciddesk_diagnostics::Level::Warn,
                    "pane.hybrid",
                    &format!("Hybrid synchronization deferred: {}", crate::error_report::diagnostic(&error)),
                );
                h.last_failure = Some(error);
            }
            // Sorting can invalidate the inventory while it is being read. Leave
            // the pane and its membership alive; re-read before the next publish.
            h.dirty.set(true);
            h.retry_after = Some(Instant::now() + Duration::from_millis(250));
        }
    }
}

// Failed optional subscriptions retry on a bounded deadline. Callers also refresh
// the affected icon after each attempt, covering the notification gap.
fn retry_subscription<T>(
    slot: &mut Option<T>,
    due: &mut Instant,
    now: Instant,
    register: impl FnOnce() -> Result<T, String>,
) -> Result<bool, String> {
    if slot.is_some() || now < *due {
        return Ok(false);
    }
    *due = now + Duration::from_secs(30);
    *slot = Some(register()?);
    Ok(true)
}

pub(super) fn workspace_save_pending(s: &PaneApp) -> bool {
    s.session.as_ref().is_some_and(|h| h.pending_workspace_save)
}

fn tick_once(s: &mut PaneApp) -> Result<(), String> {
    let h = s.session.as_mut().unwrap();
    if h.desktop_operation_active.get() {
        return Ok(());
    }
    if !h.desktop_drops.is_empty() && !h.pending_workspace_save {
        // A committed drop can reach Explorer on this wake without waiting
        // for the maintenance throttle, inventory, or icon refresh work.
        return sync(s);
    }
    h.shortcut_retention.expire(&s.workspace, Instant::now());
    {
        let h = s.session.as_mut().unwrap();
        let owner = h._controller.hwnd() as isize;
        let attempted = retry_subscription(
            &mut h.recycle_subscription,
            &mut h.recycle_retry,
            Instant::now(),
            || {
                luciddesk_shell::DesktopChangeSubscription::register_recycle_bin(
                    owner,
                    RECYCLE_CHANGE_MESSAGE,
                )
                .map_err(|error| error.to_string())
            },
        )
        .inspect_err(|error| diagnostics::failure(diagnostics::Operation::SubscribeRecycle, error));
        if !matches!(attempted, Ok(false)) {
            h.icons_dirty
                .borrow_mut()
                .add([icon_changes::Change::Name(RECYCLE_BIN_PARSING_NAME.into())]);
        }
        if let Err(error) = attempted {
            luciddesk_diagnostics::log(
                luciddesk_diagnostics::Level::Warn,
                "pane.hybrid.recycle",
                &format!("Recycle notification unavailable; retrying in 30s: {error}"),
            );
        }
    }
    if flush_workspace(s) {
        s.session.as_ref().unwrap().dirty.set(true);
        refresh_views(s);
    }
    let h = s.session.as_mut().unwrap();
    if h.last_tick.elapsed() < Duration::from_millis(20) {
        h.tick_deferred = true;
        return Ok(());
    }
    h.tick_deferred = false;
    h.last_tick = Instant::now();
    let mut urgent = h.dirty.replace(false);
    let refresh = urgent && h.icons_dirty.borrow_mut().take_desktop_refresh();
    if urgent && h.organize.is_some() {
        h.audit.invalidate_snapshot();
    } else if refresh && h.classification.enabled() {
        h.audit.desktop_refreshed();
    } else if urgent {
        h.audit.invalidate();
    }
    urgent |= icons::tick(s, urgent);
    urgent |= poll_inventory(s, urgent)?;
    urgent |= s.session.as_ref().unwrap().membership_pending.is_some();
    // The Hook repairs its retained desired set. Publish only when application
    // state changed, rather than duplicating its watchdog with periodic SETs.
    if urgent { sync(s) } else { Ok(()) }
}

fn poll_inventory(s: &mut PaneApp, urgent: bool) -> Result<bool, String> {
    let h = s.session.as_mut().unwrap();
    if h.pending_workspace_save || h.membership_pending.is_some() || h.published.borrow().is_none()
    {
        return Ok(false);
    }
    if h.classification.take_due(Instant::now()) {
        // Re-read timestamps on the worker. A write since the last inventory
        // can move the deadline even if Explorer sent no change notification.
        h.audit.invalidate_snapshot();
    }
    if h.audit.due(h.last_reconcile.elapsed()) {
        let managed = managed_identities(s);
        let h = s.session.as_mut().unwrap();
        if let Err(error) = h.audit.submit(managed, urgent) {
            diagnostics::failure(diagnostics::Operation::SubmitAudit, &error);
            return Err(fail_organize(h, error));
        }
    }
    let h = s.session.as_mut().unwrap();
    let result = match h.audit.poll() {
        Ok(Some(result)) => result,
        Ok(None) => return Ok(false),
        Err(error) => {
            diagnostics::failure(diagnostics::Operation::PollAudit, &error);
            return Err(fail_organize(h, error));
        }
    };
    let managed_keys = inventory::revision_keys(&managed_identities(s));
    let h = s.session.as_mut().unwrap();
    if result.member_keys != managed_keys {
        h.dirty.set(true);
        return Ok(false);
    }
    h.last_reconcile = Instant::now();
    let snapshot = match result.inventory {
        Ok(snapshot) => snapshot,
        Err(error) => {
            diagnostics::failure(diagnostics::Operation::ReadAudit, &error);
            return Err(fail_organize(h, error));
        }
    };
    let changed = snapshot
        .as_ref()
        .is_some_and(|next| !inventory::same(&h.snapshot, next));
    h.audit.complete(changed);
    // One scheduler owns fallback audits and hook repair. Changed inventories
    // publish membership through sync(); unchanged ones still repair missed events.
    if !changed && let Err(error) = h.hook.repair() {
        diagnostics::failure(diagnostics::Operation::Repair, &error);
        return Err(fail_organize(h, error));
    }
    if let Some(snapshot) = snapshot {
        if changed {
            h.snapshot = snapshot;
        }
        let organize = h.organize.take();
        if changed {
            update_inventory(s);
        }
        let organized = organize.is_some_and(|OrganizeRequest { operation, result }| {
            let saved = organize::commit(s, operation);
            let changed = saved.as_ref().is_ok_and(OrganizeOutcome::changed);
            let _ = result.send(saved);
            changed
        });
        let classified = classification::apply(s, changed).inspect_err(|error| {
            diagnostics::failure(diagnostics::Operation::Reconcile, error)
        })?;
        if classified || (changed && !organized) {
            finish_inventory_update(s);
        }
        return Ok(changed || classified || organized);
    } else if h.organize.is_some() {
        // A confirmation requires a full capture even if the Shell revision matches.
        h.audit.invalidate_snapshot();
    }
    Ok(changed)
}

fn fail_organize(session: &mut Session, error: String) -> String {
    if let Some(request) = session.organize.take() {
        let _ = request.result.send(Err(error.clone()));
    }
    error
}

// Schedule the next input, retry, audit, cache expiry or repair deadline.
// Worker completions and Shell changes wake the supervisor independently.
pub(super) fn next_work(s: &PaneApp) -> Option<u32> {
    let h = s.session.as_ref()?;
    let now = Instant::now();
    if let Some(retry) = h.retry_after {
        return Some(
            retry
                .saturating_duration_since(now)
                .as_millis()
                .clamp(25, u32::MAX as u128) as u32,
        );
    }
    if h.desktop_operation_active.get() {
        return None;
    }
    if h.tick_deferred
        || h.membership_pending.is_some()
        || h.dirty.get()
        || h.pending_desktop_input.get().is_some()
        || (!h.pending_workspace_save && h.audit.due(Duration::ZERO))
    {
        return Some(25);
    }
    let icon_due = h
        .icon_due
        .filter(|_| h.initial_batches == 0 && h.icon_reload.is_none());
    icon_due
        .into_iter()
        .chain(h.icon_source_size.deadline())
        .chain(
            (!h.pending_workspace_save)
                .then(|| h.audit.remaining(h.last_reconcile.elapsed()))
                .flatten()
                .map(|delay| now + delay),
        )
        .chain(
            h.pending_workspace_save
                .then_some(h.save_due.unwrap_or(now)),
        )
        .chain(
            h.image_retention
                .deadline()
                .filter(|_| !h.pending_workspace_save),
        )
        .chain(h.shortcut_retention.deadline())
        .chain(
            h.classification.deadline().filter(|_| {
                !h.pending_workspace_save
                    && h.membership_pending.is_none()
                    && h.published.borrow().is_some()
            }),
        )
        .chain(h.recycle_subscription.is_none().then_some(h.recycle_retry))
        .chain(icons::retry_deadline(
            h.initial_batches != 0 || h.icon_reload.is_some(),
            h.last_icon_scan,
            &s.images,
            &h.requested,
            &h.icon_failures,
        ))
        .min()
        .map(|due| {
            due.saturating_duration_since(now)
                .as_millis()
                .clamp(25, u32::MAX as u128) as u32
        })
}

// Persist drag intent and present it before asking Explorer to update its view.
// A slow Shell operation must not roll back a successfully saved user action.
fn save_placement(s: &mut PaneApp, dropped: &[ShellIdentity]) -> Result<(), String> {
    s.workspace.sync_tab_windows();
    s.store
        .save_workspace(&s.workspace)
        .map_err(|error| error.to_string())?;
    if let Some(h) = &mut s.session {
        for identity in dropped {
            let key = identity.persistent_key();
            h.image_retention.promote(&key);
            if !s.images.contains_key(&key) {
                h.icon_failures.remove(&key);
                h.drop_icons.insert(key);
            }
        }
        h.audit.invalidate_snapshot();
        h.dirty.set(true);
        h.wake.notify();
    }
    if !dropped.is_empty() && s.session.is_some() {
        queue_pane_icons(s, true);
    }
    refresh_views(s);
    Ok(())
}

pub(super) fn release(
    s: &mut PaneApp,
    id: PanelId,
    grabbed: usize,
    indices: &[usize],
    point: POINT,
) -> Result<(), String> {
    let Some(h) = &s.session else {
        return Ok(());
    };
    if !drag_drop::is_desktop_drop(h.view, point) {
        return Ok(());
    }
    let Some(view) = s.views.iter().find(|view| view.id == id) else {
        return Ok(());
    };
    let old = s.workspace.clone();
    let (items, rows) = {
        let model = view.model.borrow();
        if !indices.contains(&grabbed) || indices.iter().any(|&index| index >= model.items.len()) {
            return Ok(());
        }
        let grid = window::Viewport::read(view.window.hwnd().cast()).grid(&model);
        let (anchor_x, anchor_y) = model.cell(grid, grabbed);
        let order = std::iter::once(grabbed)
            .chain(indices.iter().copied().filter(|&index| index != grabbed));
        let mut items = Vec::new();
        let mut rows = Vec::new();
        for index in order {
            let item = &model.items[index];
            let Some(entry) = s.workspace.desktop_item_mut(&item.identity) else { continue; };
            if matches!(entry.placement(), DesktopPlacement::Pane { pane_id, .. } if *pane_id == id) {
                let (x, y) = model.cell(grid, index);
                entry.set_placement(DesktopPlacement::default());
                rows.push(entry.clone());
                items.push(DesktopDropItem {
                    name: item.identity.activation_name().to_string_lossy().into_owned(),
                    offset: [(x - anchor_x) / grid.cell_width, (y - anchor_y) / grid.cell_height],
                });
            }
        }
        (items, rows)
    };
    if items.is_empty() {
        return Ok(());
    }
    let full_save = workspace_save_pending(s);
    let save = if full_save {
        s.workspace.sync_tab_windows();
        s.store.save_workspace(&s.workspace)
    } else {
        s.store.save_desktop_items(&rows)
    };
    if let Err(error) = save {
        s.workspace = old;
        return Err(error.to_string());
    }
    if let Some(h) = &mut s.session {
        if full_save {
            h.pending_workspace_save = false;
            h.save_due = None;
        }
        let released: std::collections::HashSet<_> = items.iter().map(|item| item.name.as_str()).collect();
        h.desktop_drops.retain_mut(|drop| {
            drop.items.retain(|item| !released.contains(item.name.as_str()));
            !drop.items.is_empty()
        });
        h.desktop_drops.push(DesktopDrop { x: point.x, y: point.y, items });
        h.audit.invalidate_snapshot();
        h.dirty.set(true);
        h.wake.notify();
    }
    record_released_items(s, &old);
    refresh_views(s);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_subscription_failure_retries_without_busy_loop_or_replacing_success() {
        let now = Instant::now();
        let mut due = now;
        let mut slot = None;
        assert!(
            retry_subscription(&mut slot, &mut due, now, || Err::<u8, _>(
                "unavailable".into()
            ))
            .is_err()
        );
        assert!(slot.is_none());
        assert_eq!(due, now + Duration::from_secs(30));
        assert!(!retry_subscription(&mut slot, &mut due, now, || panic!("early retry")).unwrap());
        let next = due;
        assert!(retry_subscription(&mut slot, &mut due, next, || Ok(7)).unwrap());
        assert_eq!(slot, Some(7));
        let next = due;
        assert!(
            !retry_subscription(&mut slot, &mut due, next, || panic!("already subscribed"))
                .unwrap()
        );
    }
    #[test]
    fn drag_round_trip_saves_all_placements_without_shell_confirmation() {
        let mut s = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        let identities: Vec<_> = s
            .workspace
            .desktop_items()
            .iter()
            .map(|item| item.identity().clone())
            .collect();
        for identity in &identities {
            s.workspace
                .desktop_item_mut(identity)
                .unwrap()
                .set_placement(DesktopPlacement::default());
        }
        save_placement(&mut s, &[]).unwrap();
        assert!(
            items_for(&s, id).is_empty(),
            "released items must leave the pane immediately"
        );
        assert_eq!(s.store.load_workspace().unwrap(), s.workspace);
        for (index, identity) in identities.iter().enumerate() {
            s.workspace
                .desktop_item_mut(identity)
                .unwrap()
                .set_placement(DesktopPlacement::Pane {
                    pane_id: id,
                    position: GridPosition::new(index as u32, 0),
                });
        }
        save_placement(&mut s, &[]).unwrap();
        assert_eq!(items_for(&s, id).len(), identities.len());
        assert_eq!(s.store.load_workspace().unwrap(), s.workspace);
    }

    #[test]
    fn unchanged_membership_republishes_once_per_stable_geometry() {
        let published = RefCell::new(None);
        let mut previous = None;
        let mut sent = Vec::new();
        for key in [None, None, Some("A"), Some("A"), None, Some("A"), Some("B"), Some("B")] {
            publish_membership(
                &published, vec!["icon".into()], &mut previous, key.map(str::to_owned),
                |_, layout| { sent.push(layout); Ok(()) },
            ).unwrap();
        }
        assert_eq!(sent, [None, Some("A".into()), Some("B".into())]);
    }

    #[test]
    fn timed_out_collection_republishes_rollback_after_partial_or_late_hiding() {
        for original in [Vec::new(), vec!["existing".to_string()]] {
            for applied in [0, 2, 3] {
                let published = RefCell::new(Some(original.clone()));
                let requested = vec!["A".to_string(), "B".to_string(), "C".to_string()];
                let mut native = original.clone();
                assert!(
                    publish_membership(&published, requested.clone(), &mut None, None, |names, _| {
                        native = names[..applied].to_vec();
                        Err("injected timeout after accepting SET".into())
                    })
                    .is_err()
                );
                assert!(published.borrow().is_none());
                // The first rollback can be rejected while that SET is pending.
                assert!(
                    publish_membership(&published, original.clone(), &mut None, None, |_, _| {
                        Err("Explorer still busy".into())
                    })
                    .is_err()
                );
                // The timed-out SET completes later, after the app rolled back.
                native = requested;
                let mut sent = false;
                publish_membership(&published, original.clone(), &mut None, None, |names, _| {
                    sent = true;
                    native = names.to_vec();
                    Ok(())
                })
                .unwrap();
                assert!(sent, "rollback must not be skipped by the old cache");
                assert_eq!(native, original);
                publish_membership(&published, original.clone(), &mut None, None, |_, _| {
                    panic!("an acknowledged unchanged set must not be resent")
                })
                .unwrap();
            }
        }
    }

    #[test]
    fn reconnect_membership_uses_cached_images_and_waits_only_for_missing_ones() {
        let mut s = crate::pane::tests::test_state();
        s.images.clear();
        assert!(hidden_names(&s).is_empty());
        let desired = desired_membership(&s);
        let identities: Vec<_> = s
            .workspace
            .desktop_items()
            .iter()
            .filter(|item| matches!(item.placement(), DesktopPlacement::Pane { .. }))
            .map(|item| item.identity().clone())
            .collect();
        assert!(identities.len() > 1);
        assert_eq!(desired.len(), identities.len());
        let image = Arc::new(assets::Pixels {
            width: 1,
            height: 1,
            data: vec![0; 4],
        });
        s.images
            .insert(identities[0].persistent_key(), image.clone());
        assert_eq!(
            hidden_names(&s),
            vec![
                identities[0]
                    .activation_name()
                    .to_string_lossy()
                    .into_owned()
            ]
        );
        for identity in &identities {
            s.images.insert(identity.persistent_key(), image.clone());
        }
        assert_eq!(hidden_names(&s).len(), identities.len());
        assert_eq!(hidden_names(&s), desired);
        s.workspace
            .desktop_item_mut(&identities[0])
            .unwrap()
            .set_placement(DesktopPlacement::default());
        assert_eq!(
            hidden_names(&s).len(),
            identities.len() - 1,
            "cached pixels must not cause an item released to Explorer to be hidden"
        );
    }

    #[test]
    fn failed_inventory_save_remains_pending_until_persisted_and_presented() {
        let mut pending = true;
        let mut presented = 0;
        for fails in [true, true, false, false] {
            let result = persist_pending(&mut pending, || {
                if fails {
                    Err("injected database busy".into())
                } else {
                    Ok(())
                }
            });
            if fails {
                assert!(result.is_err());
                assert!(pending);
            } else if result.unwrap() {
                presented += 1;
            }
        }
        assert_eq!(presented, 1);
        assert!(!pending);
        assert!(!persist_pending(&mut pending, || panic!("already saved")).unwrap());
    }
    #[test]
    fn failed_save_has_its_own_deadline_and_does_not_clear_pending_state() {
        let now = Instant::now();
        let mut pending = true;
        let mut due = None;
        assert!(retry_save(&mut pending, &mut due, now, || Err("disk full".into())).is_err());
        assert!(pending);
        assert_eq!(due, Some(now + Duration::from_secs(5)));
        assert!(!retry_save(&mut pending, &mut due, now, || panic!("early write")).unwrap());
        assert!(
            retry_save(&mut pending, &mut due, now + Duration::from_secs(5), || Ok(
                ()
            ))
            .unwrap()
        );
        assert!(!pending);
        assert!(due.is_none());
    }
    #[test]
    fn database_failure_preserves_published_members_until_save_recovers() {
        let mut pending = true;
        let published = RefCell::new(Some(vec!["existing".into()]));
        let mut native = vec!["existing".to_string()];
        let desired = vec!["existing".to_string(), "new".to_string()];
        for fails in [true, true, false] {
            let saved = persist_pending(&mut pending, || {
                if fails {
                    Err("injected disk write failure".into())
                } else {
                    Ok(())
                }
            });
            if saved.is_err() {
                assert!(pending);
                assert_eq!(native, vec!["existing"]);
                assert_eq!(*published.borrow(), Some(native.clone()));
                continue;
            }
            publish_membership(&published, desired.clone(), &mut None, None, |names, _| {
                native = names.to_vec();
                Ok(())
            })
            .unwrap();
        }
        assert!(!pending);
        assert_eq!(native, desired);
    }
    #[test]
    fn desktop_input_order_preserves_newer_pane_selection() {
        assert!(desktop_input_is_newer(120, Some(100)));
        assert!(!desktop_input_is_newer(120, Some(140)));
        assert!(!desktop_input_is_newer(120, Some(120)));
        assert!(desktop_input_is_newer(10, Some(u32::MAX - 10)));
    }
}

const ICON_CHANGE_MESSAGE: u32 = WM_APP + 0x352;

const RECYCLE_CHANGE_MESSAGE: u32 = WM_APP + 0x353;
