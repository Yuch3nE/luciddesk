//! Hybrid pane UI and persisted group interaction. Native desktop synchronization lives in hybrid.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
// Application state and native desktop integration.
mod control;
mod diagnostics;
mod desktop_ready;
mod display_layout;
mod events;
mod hybrid;
mod recovery;
mod runtime;
mod wake;

// Panel content and configuration.
mod fixed_grid;
mod folder;
mod free_layout;
mod layout_defaults;
mod monitor;
mod search;
mod settings;
mod sorting;
mod tabs;

// Window interaction.
mod auto_hide;
mod columns;
mod drag_drop;
mod app_discovery;
mod availability;
mod keyboard;
mod layout;
mod marquee;
mod peek;
mod quick_reveal;
mod desktop_toggle;
mod rename;
mod scrollbar;
mod show_hotkey;
mod snap;
mod gpu_lifecycle;
mod visibility;
mod window;

// Rendering and shared visual resources.
mod render;
pub(crate) use diagnostics::render_trace;
mod backdrop;
mod animation;
mod frame_clock;
mod assets;
mod canvas;
mod composition;
mod fonts;
mod image_pool;
mod win11_svg;
mod interface_flags;
mod label;
mod native_graphics;
mod scaled_icons;
mod shell_menu;
mod shortcut;
pub(crate) use shell_menu::run_menu_host;
mod theme;
mod wallpaper;

pub(crate) mod menu;
mod menu_idle;
mod dropdown;
use luciddesk_ui::control_style;
mod tooltip;
use events::handle;
pub use hybrid::run;
pub(crate) use monitor::process::run as run_monitor_child;
pub(crate) use fonts::with_family as with_interface_font;

use luciddesk_core::{
    DesktopItem, DesktopPlacement, GridPosition, Panel, PanelId, PanelTabStyle, RectDip, ShellIdentity, Workspace,
};
use luciddesk_shell::{ShellApartment, open_shell_identity};
use luciddesk_storage::WorkspaceStore;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{InvalidateRect, ScreenToClient};
#[cfg(test)]
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsWindow, PostMessageW, SetWindowTextW, WM_CLOSE, WindowFromPoint,
};

#[derive(Clone)]
pub struct Item {
    pub details: ItemDetails,
    pub identity: ShellIdentity,
    pub label: String,
    pub image: Option<Arc<assets::Pixels>>,
}

#[derive(Clone, Default, PartialEq)]
pub struct ItemDetails {
    pub grid_position: Option<GridPosition>,
    pub free_position: Option<luciddesk_core::PointDip>,
    pub free_layer: u64,
    pub defer_placeholder: bool,
    // A folder snapshot and its visible model share immutable display text.
    pub kind: Arc<str>,
    pub modified: Arc<str>,
    pub folder: bool,
    pub shortcut: bool,
    pub hidden: bool,
    pub modified_time: Option<std::time::SystemTime>,
    pub size: Option<u64>,
}

impl ItemDetails {
    pub fn kind_text(&self) -> &str {
        // Shell type names use the Windows language and may be cached across
        // application language changes. Resolve folders when rendering instead.
        if self.folder {
            crate::i18n::text("ui-folder-type")
        } else {
            &self.kind
        }
    }
}

mod model;
use model::GroupModel;

struct View {
    id: PanelId,
    target: Rc<std::cell::Cell<PanelId>>,
    window: windows_window::Window,
    model: Rc<RefCell<GroupModel>>,
}

struct PaneApp {
    monitors: monitor::process::Manager,
    monitor_child: bool,
    sorting: sorting::State,
    preview: events::AppearancePreview,
    wake: wake::Wake,
    folders: HashMap<PanelId, folder::Source>,
    folder_images: folder::ImageCache,
    folder_entry_mode: std::cell::Cell<Option<(u64, folder::EntryMode)>>,
    tab_models: HashMap<PanelId, GroupModel>,
    settings: Option<luciddesk_window::visibility::HiddenWindow>,
    panel_settings: Option<(PanelId, luciddesk_window::visibility::HiddenWindow)>,
    startup: crate::startup::Service,
    organizer: Option<windows_window::Window>,
    // Desktop membership is suspended while Explorer/its compatible Hook is unavailable.
    session: Option<hybrid::Session>,
    pending_desktop_renames: Vec<hybrid::rename_transaction::PendingRename>,
    last_organize: Option<hybrid::OrganizeUndo>,
    drops: Vec<drag_drop::target::Registration>,
    runtime: Option<runtime::State>,
    workspace: Workspace,
    store: WorkspaceStore,
    views: Vec<View>,
    images: HashMap<String, Arc<assets::Pixels>>,
    receiver: mpsc::Receiver<Loaded>,
}

enum Loaded {
    Image(ShellIdentity, assets::Pixels),
    Finished(Vec<String>),
}

impl PaneApp {
    fn refresh_panel_settings(&self) {
        if let Some((id, window)) = &self.panel_settings {
            if self.workspace.panel(*id).is_some() {
                window::common::invalidate(window.hwnd());
            } else {
                unsafe { PostMessageW(window.hwnd(), WM_CLOSE, 0, 0); }
            }
        }
    }

    fn invalidate_panel_settings(&self, target: PanelId) {
        if let Some((id, window)) = &self.panel_settings && *id == target {
            window::common::invalidate(window.hwnd());
        }
    }

    fn invalidate_organizer(&self) {
        if let Some(window) = &self.organizer {
            unsafe { InvalidateRect(window.hwnd().cast(), std::ptr::null(), 0); }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    List,
    Icons { icon_only: bool },
}

impl ViewMode {
    const CHOICES: [(i32, &'static str, Self); 3] = [
        (25, "menu-icons-with-names", Self::Icons { icon_only: false }),
        (70, "menu-icons-only", Self::Icons { icon_only: true }),
        (26, "ui-list", Self::List),
    ];

    fn current(list: bool, display: luciddesk_core::IconDisplay) -> Self {
        if list { Self::List } else { Self::Icons { icon_only: display.icon_only } }
    }
}

/// A local edit touches only the selected setting. None restores inheritance.
#[derive(Clone, Copy)]
enum PanelOption {
    Border(Option<bool>),
    HeaderDivider(Option<bool>),
    TitleBold(Option<bool>),
    ShortcutArrows(Option<bool>),
    FolderTitleIconColor(Option<bool>),
    FolderEntryMode(Option<folder::EntryMode>),
    TextShadowStyle(Option<luciddesk_core::TextShadowStyle>),
    GridScale(Option<f32>),
    Text(Option<(luciddesk_core::PanelText, luciddesk_core::AdaptiveText)>),
    TextShadow(Option<luciddesk_core::TextShadow>),
    TextProtection(Option<bool>),
}

#[derive(Clone)]
enum Event {
    FolderViewport,
    NewTab,
    SelectTab(PanelId),
    CloseTab,
    CloseTabId(PanelId),
    MoveTabId(PanelId, i8),
    PreviewTabDrag(POINT, Rc<RefCell<tabs::drag::Preview>>),
    DropTab(PanelId, POINT, luciddesk_core::PointDip),
    RenameTab(PanelId),
    DetachTab(PanelId),
    FinishPaneMove(bool),
    PreviewPaneMove,
    ToggleHeaderDivider,
    ToggleAutoHideHover,
    SetTabLeftAligned(bool),
    SetTabStyle(PanelTabStyle),
    ToggleTabUnderlineAccent,
    ToggleIconOnly,
    SetPanelIconSize(PanelId, luciddesk_core::IconSize),
    PanelInheritView(PanelId),
    PanelInheritIconSize(PanelId),
    PanelArrangement(PanelId, Option<layout_defaults::Mode>),
    PanelInheritColumns(PanelId),
    SetIconSize(interface_flags::IconSize),
    SetSystemRendering(bool),
    SetSystemCorners(interface_flags::SystemCorners),
    ToggleCompactMenu,
    SetImmersiveMenu(bool),
    ToggleWallpaperRefraction,
    ToggleLiveRefraction,
    SetTitleEmojiColor(bool),
    SetShortcutArrows(bool),
    SetTitleBold { folder: bool, bold: bool },
    SetFolderTitleIconColor(bool),
    PaneItemFocus,
    RenameItem(ShellIdentity),
    RenameTitle,
    SetTitle(String),
    ClosePane,
    PanelSettings(PanelId),
    PanelOptions(PanelId, PanelOption),
    PanelTabStyle(PanelId, Option<PanelTabStyle>),
    PanelTabLeftAligned(PanelId, Option<bool>),
    PanelAutoHideHover(PanelId, Option<bool>),
    PanelShowBackground(PanelId, bool),
    PanelTheme(PanelId, luciddesk_core::PanelTheme),
    PanelMaterial(PanelId, luciddesk_core::Backdrop),
    PanelInheritTheme(PanelId),
    PanelInheritMaterial(PanelId),
    PanelResetSettings(PanelId),
    Settings,
    Refresh,
    RetryDesktop,
    ExportBackup,
    CreateBackup,
    RestoreBackupPath(std::path::PathBuf),
    ExportBackupPath(std::path::PathBuf),
    DeleteBackup(std::path::PathBuf),
    RestoreBackup,
    OpenBackups,
    OpenConfigDirectory,
    ReloadConfig,
    SetAutoHide(bool),
    SetTopmost(bool),
    SetLocked(bool),
    SetCornerRadius(f32),
    SetIconGrid(f32),
    SetTextColor(luciddesk_core::PanelText, Option<luciddesk_core::AdaptiveText>),
    SetTextShadow(luciddesk_core::TextShadow),
    SetTextShadowStyle(luciddesk_core::TextShadowStyle),
    ToggleTextProtection,
    ToggleBorder,
    ToggleSnap,
    ResetPaneOptions,
    Theme(luciddesk_core::PanelTheme),
    SetThemes(luciddesk_core::PanelTheme, Option<luciddesk_core::PanelTheme>),
    DefaultPanelTheme(Option<luciddesk_core::PanelTheme>),
    SetAccentColor(luciddesk_core::AccentColor),
    // Hover-driven window visibility; never persisted as the manual fold preference.
    AutoHideCollapsed(bool),
    Moving(*mut RECT),
    Sizing(*mut RECT, RECT, u32),
    Material(luciddesk_core::Backdrop),
    New,
    MonitorOptions(monitor::Preferences),
    EnableSearch,
    ToggleSearch,
    NewFolder,
    MapFolder(std::path::PathBuf),
    ChangeFolder,
    SetFolder(std::path::PathBuf),
    OpenFolder,
    SortFolder(u8),
    SortPaneColumn(PanelId, u8),
    SetFolderSortDirection(bool),
    ToggleFixedGrid,
    ToggleGridAlignment,
    FolderItemCreated(std::path::PathBuf),
    SetFolderColumns([f32; 4]),
    ToggleFolderColumn(u8),
    FolderBack,
    FolderHome,
    Activate(usize),
    ActivateSelection,
    Peek,
    FileCommand(luciddesk_shell::FileCommand),
    FileDrag {
        grabbed: ShellIdentity,
        offset: luciddesk_core::PointDip,
        image: Option<luciddesk_shell::FileDragImage>,
    },
    SetViewMode(ViewMode),
    Drop {
        index: usize,
        point: POINT,
        offset: luciddesk_core::PointDip,
    },
    Geometry(RectDip),
    SetCollapsed(bool),
}

impl Event {
    // Stable operation names keep log searches independent of the UI language.
    // Never serialize the full event: it can contain file paths and user text.
    fn error_component(&self) -> &'static str {
        match self {
            Self::New => "pane.desktop.new",
            Self::NewFolder | Self::MapFolder(_) => "pane.folder.new",
            Self::ChangeFolder | Self::SetFolder(_) => "pane.folder.change",
            Self::OpenFolder | Self::FolderBack | Self::FolderHome => "pane.folder.navigate",
            Self::ClosePane => "pane.close",
            Self::RenameItem(_) => "shell.rename",
            Self::RenameTitle | Self::SetTitle(_) => "pane.rename",
            Self::Settings | Self::PanelSettings(_) => "settings.open",
            Self::RetryDesktop => "desktop.reconnect",
            Self::ReloadConfig => "settings.reload",
            Self::CreateBackup => "backup.create",
            Self::RestoreBackup | Self::RestoreBackupPath(_) => "backup.restore",
            Self::ExportBackup | Self::ExportBackupPath(_) => "backup.export",
            Self::DeleteBackup(_) => "backup.delete",
            Self::OpenBackups | Self::OpenConfigDirectory => "settings.open_directory",
            Self::SortFolder(_) | Self::SortPaneColumn(..) | Self::SetFolderSortDirection(_) => "pane.sort",
            Self::Activate(_) | Self::ActivateSelection => "shell.open",
            Self::FileCommand(_) => "shell.file_command",
            Self::FileDrag { .. } | Self::Drop { .. } => "shell.drag",
            Self::Peek => "shell.preview",
            Self::EnableSearch | Self::ToggleSearch => "search.enable",
            _ => "pane.operation",
        }
    }
}

fn items_for(state: &PaneApp, id: PanelId) -> Vec<Item> {
    if state
        .workspace
        .panel(id)
        .is_some_and(|p| p.is_search() || p.is_monitor())
    {
        return Vec::new();
    }
    if state
        .workspace
        .panel(id)
        .is_some_and(|p| p.folder().is_some())
    {
        return state
            .folders
            .get(&id)
            .map(|source| source.items.clone())
            .unwrap_or_default();
    }
    desktop_items_for(state, id, None).unwrap()
}

/// Compare borrowed desktop data before copying unchanged names and identities.
fn desktop_items_for(state: &PaneApp, id: PanelId, current: Option<&[Item]>) -> Option<Vec<Item>> {
    let panel = state.workspace.panel(id);
    let free_grid = panel
        .filter(|p| p.free_layout())
        .map(|_| free_layout::grid(&state.workspace, id));
    let fixed = panel.is_some_and(Panel::fixed_grid);
    let details = |item: &luciddesk_core::DesktopItem| ItemDetails {
        free_position: free_grid.map(|grid| free_layout::point(item, grid)),
        free_layer: item.pane_layer(),
        grid_position: if fixed {
            match item.placement() {
                DesktopPlacement::Pane { position, .. } => Some(*position),
                _ => None,
            }
        } else {
            None
        },
        ..Default::default()
    };
    let items: Vec<_> = ordered_desktop_indices(&state.workspace, id)
        .map(|index| (index, &state.workspace.desktop_items()[index]))
        .filter(|(_, item)| !hybrid::rename_transaction::awaiting_identity(state, item.identity()))
        .map(|(index, item)| {
            let key = item.identity().persistent_key();
            let image = state.images.get(&key);
            let mut details = details(item);
            details.shortcut = state
                .session
                .as_ref()
                .and_then(|session| session.desktop_entry(index, item.identity()))
                .map_or_else(
                    || item.identity().file_system_path().is_some_and(shortcut::has_extension),
                    shortcut::is_shortcut,
                );
            details.defer_placeholder = image.is_none() && hybrid::drop_icon_pending(state, &key);
            (item, details, image)
        })
        .collect();
    if current.is_some_and(|current| {
        current.len() == items.len()
            && current
                .iter()
                .zip(&items)
                .all(|(old, (item, details, image))| {
                    old.identity == *item.identity()
                        && old.label == item.display_name()
                        && old.details == *details
                        && match (old.image.as_ref(), *image) {
                            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                            (None, None) => true,
                            _ => false,
                        }
                })
    }) {
        return None;
    }
    Some(
        items
            .into_iter()
            .map(|(item, details, image)| Item {
                details,
                identity: item.identity().clone(),
                label: item.display_name().to_string(),
                image: image.cloned(),
            })
            .collect(),
    )
}

fn ordered_desktop_items(workspace: &Workspace, id: PanelId) -> Vec<&luciddesk_core::DesktopItem> {
    ordered_desktop_indices(workspace, id)
        .map(|index| &workspace.desktop_items()[index])
        .collect()
}

/// Placement edits leave the item slice in place, so callers can reuse these indices.
fn ordered_desktop_indices(workspace: &Workspace, id: PanelId) -> impl Iterator<Item = usize> + use<> {
    let desktop = workspace.desktop_items();
    let mut items: Vec<_> = desktop
        .iter()
        .enumerate()
        .filter_map(|(index, item)| match item.placement() {
            DesktopPlacement::Pane { pane_id, position } if *pane_id == id => {
                Some(((position.row, position.column), index))
            }
            _ => None,
        })
        .collect();
    items.sort_by(|(a, left), (b, right)| {
        a.cmp(b).then_with(|| {
            desktop[*left].identity()
                .persistent_key()
                .cmp(&desktop[*right].identity().persistent_key())
        })
    });
    items.into_iter().map(|(_, index)| index)
}

fn create_model(state: &PaneApp, id: PanelId) -> Result<GroupModel, String> {
    let panel = state
        .workspace
        .panel(id)
        .ok_or(crate::i18n::text("panel-or-tab-unavailable"))?;
    let items = items_for(state, id);
    let source = panel.folder().and_then(|_| state.folders.get(&id));
    let (folder_visible_columns, folder_columns_inherited) = if panel.folder().is_some() {
        folder::column_selection(&state.store, id)?
    } else {
        (15, false)
    };
    Ok(GroupModel {
        monitor: panel
            .is_monitor()
            .then(|| monitor::Preferences::load())
            .transpose()?,
        merge_preview: Vec::new(),
        merge_occluded: false,
        tabs: Vec::new(),
        active_tab: id,
        sort_orders: state.sorting.orders.clone(),
        folder_sort: source.map_or((0, false), |source| source.sort),
        folder_columns: if panel.folder().is_some() {
            folder::saved_columns(&state.store, id)?
        } else {
            None
        },
        folder_visible_columns,
        folder_columns_inherited,
        folder_navigation: source.map_or([false; 2], folder::Source::navigation),
        list_view: panel.list_view(),
        fixed_grid: panel.fixed_grid(),
        icon_display: panel.icon_display(),
        free_layout: panel.free_layout(),
        folder: source.map(|source| source.path.clone()).or_else(|| panel.folder().map(Path::to_path_buf)),
        folder_status: source.and_then(|source| source.status.clone()),
        folder_revision: source.map_or(0, |source| source.content_revision),
        options: state.visible_panel_options(panel.id()),
        tab_style: interface_flags::panel_tab_style(panel.tab_style()),
        tab_underline_accent: interface_flags::TAB_UNDERLINE_ACCENT.get(),
        tab_left_aligned: panel.tab_left_aligned().unwrap_or_else(|| interface_flags::TAB_LEFT_ALIGNED.get()),
        display: panel.display_overrides(),
        show_background: panel.show_background(),
        app_theme: state.workspace.appearance_or_default().0,
        theme: panel.theme(),
        dark: theme::is_dark(panel.theme()),

        hovered_item: None,
        hovered_column: None,
        scrollbar: Default::default(),
        focused: false,
        auto_hide: panel.auto_hide(),
        auto_hide_hover: interface_flags::panel_auto_hide_hover(panel.auto_hide_hover()),
        locked: panel.locked(),
        reveal: if panel.collapsed() { 0.0 } else { 1.0 },
        hovered_tab: None,
        hovered_button: None,
        pressed_button: None,
        backdrop: state.visible_backdrop(panel),
        native_material: false,
        presented_light: None,
        material_preview: None,
        title: panel.title().to_string(),
        items,
        items_revision: 0,
        image_revision: 0,
        icon_size: layout::DESKTOP_ICON_SIZE,
        selected: None,
        selection: Default::default(),
        selection_anchor: None,
        renaming: None,
        title_editing: None,
        scroll: 0,
        scroll_x: 0.0,
        geometry_cache: Default::default(),
        collapsed: panel.collapsed(),
        // Desktop membership is available before creating the view. Only folder
        // sources have an asynchronous inventory to wait for; icons load separately.
        loading: panel.folder().is_some() && source.is_none_or(|source| source.loading),
    })
}

fn create_view(state: &Rc<RefCell<PaneApp>>, id: PanelId) -> Result<(), String> {
    let (is_monitor, monitor_child) = {
        let s = state.borrow();
        if !s.workspace.tab_visible(id) {
            return Ok(());
        }
        (s.workspace.panel(id).is_some_and(Panel::is_monitor), s.monitor_child)
    };
    if is_monitor
        && (!monitor_child || !monitor::available() || !monitor::Preferences::load()?.enabled)
    {
        return Ok(());
    }
    prepare_view(state, id)?.publish(state);
    Ok(())
}

struct PreparedView {
    // Registration must be revoked before its HWND is destroyed on rollback.
    registration: Option<drag_drop::target::Registration>,
    view: View,
    first_show: Option<window::FirstShow>,
    always_on_top: bool,
}

impl PreparedView {
    fn publish(self, state: &Rc<RefCell<PaneApp>>) {
        let id = self.view.id;
        // Showing the native window can dispatch messages. Keep PaneApp unborrowed.
        if let Some(first_show) = self.first_show {
            first_show.show(&self.view.window);
        }
        window::set_layer(self.view.window.hwnd().cast(), self.always_on_top);
        {
            let mut s = state.borrow_mut();
            s.views.push(self.view);
            s.drops.extend(self.registration);
            s.monitors.pane_created();
            s.wake.notify();
        }
        display_layout::place(&state.borrow(), id);
    }
}

fn prepare_view(state: &Rc<RefCell<PaneApp>>, id: PanelId) -> Result<PreparedView, String> {
    folder::ensure(&mut state.borrow_mut(), id)?;
    let panel = state.borrow().workspace.panel(id).unwrap().clone();
    let mut initial = create_model(&state.borrow(), id)?;
    tabs::decorate(&state.borrow(), id, &mut initial);
    let model = Rc::new(RefCell::new(initial));
    let target = Rc::new(std::cell::Cell::new(id));
    let event_target = target.clone();
    let weak = Rc::downgrade(state);
    let callback = move |event| {
        let Some(state) = weak.upgrade() else {
            return false;
        };
        // A flyout pumps messages. The panel ID can outlive its window or
        // move to a different one before the command returns.
        if matches!(event, Event::SetTopmost(_))
            && !state.borrow().views.iter().any(|v| {
                v.id == event_target.get() && Rc::ptr_eq(&v.target, &event_target)
            })
        {
            return false;
        }
        if matches!(event, Event::ClosePane) {
            let (hwnd, settings) = {
                let state = state.borrow();
                (
                    state.views.iter().find(|v| v.id == event_target.get())
                        .map(|v| v.window.hwnd().cast()),
                    state.settings.as_ref().map(|w| w.hwnd().cast()),
                )
            };
            if let (Some(hwnd), Some(settings)) = (hwnd, settings) {
                unsafe {
                    use windows_sys::Win32::UI::WindowsAndMessaging::*;
                    // Hand off activation before disabling the fading pane.
                    // Background closes must not steal focus or restore minimized settings.
                    let foreground = GetForegroundWindow();
                    if (foreground == hwnd || GetAncestor(foreground, GA_ROOTOWNER) == hwnd)
                        && visibility::drawable(settings)
                    {
                        SetForegroundWindow(settings);
                    }
                }
            }
            if hwnd.is_some_and(visibility::request_close) {
                return false;
            }
        }
        let closing = matches!(event, Event::ClosePane);
        let wake_needed = !matches!(&event, Event::Moving(_) | Event::Sizing(..)
            | Event::FolderViewport | Event::PreviewTabDrag(..));
        let child = state.borrow().monitor_child
            && state.borrow().workspace.panel(event_target.get()).is_some_and(Panel::is_monitor);
        if child && matches!(event, Event::Settings) {
            monitor::process::emit_settings();
            return false;
        }
        let component = event.error_component();
        let result = handle(&state, event_target.get(), event);
        if child { monitor::process::publish(&state, event_target.get()); }
        if wake_needed {
            state.borrow().wake.notify();
        }
        match result {
            Ok(done) => done,
            Err(error) => {
                if closing {
                    let hwnd = state
                        .borrow()
                        .views
                        .iter()
                        .find(|v| v.id == event_target.get())
                        .map(|v| v.window.hwnd().cast());
                    if let Some(hwnd) = hwnd {
                        unsafe {
                            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                                hwnd,
                                visibility::RESTORE,
                                0,
                                0,
                            );
                        }
                    }
                }
                // A posted focus callback still owns its event RefMut here.
                // Defer until it is released, even with an owned dialog: other
                // panes and Shell callbacks can still run in the modal loop.
                let owner = state.borrow().views.iter()
                    .find(|view| view.id == event_target.get())
                    .map_or(0, |view| view.window.hwnd() as isize);
                window::defer_error(owner, component, error);
                false
            }
        }
    };
    let (window, first_show) = if panel.is_search() {
        (search::create(panel.rect(), Rc::clone(&model), callback)?, None)
    } else {
        let (window, first_show) = window::prepare(panel.rect(), &model, callback)?;
        (window, Some(first_show))
    };
    state.borrow().wake.watch_window(window.hwnd() as isize)?;
    let accepts_drop = !panel.is_search() && !panel.is_monitor()
        && (state.borrow().session.is_some() || panel.folder().is_some());
    let registration = accepts_drop
        .then(|| hybrid::prepare_drop(state, id, window.hwnd().cast()))
        .transpose()?;
    Ok(PreparedView {
        registration,
        view: View { id, target, window, model },
        first_show,
        always_on_top: panel.always_on_top(),
    })
}

fn sync_window_title(state: &Rc<RefCell<PaneApp>>, id: PanelId) {
    // WM_SETTEXT is synchronous. Release both borrows before Windows can reenter.
    let (hwnd, title) = {
        let s = state.borrow();
        let Some(view) = s.views.iter().find(|v| v.id == id) else { return; };
        if s.workspace.panel(id).is_some_and(Panel::is_search) {
            return; // The search host owns its localized caption.
        }
        let title = window::caption(&view.model.borrow().title);
        (view.window.hwnd().cast(), windows::core::HSTRING::from(title))
    };
    unsafe { SetWindowTextW(hwnd, title.as_ptr()); }
}

fn refresh_views(state: &mut PaneApp) {
    refresh_changed_views(state, false);
}

fn refresh_changed_views(state: &mut PaneApp, force: bool) {
    state.invalidate_organizer();
    if let Some(undo) = &mut state.last_organize {
        undo.retain_unchanged(&state.workspace);
    }
    sorting::maintain(state);
    for view in &state.views {
        refresh_view(state, view, force);
    }
}

fn refresh_view(state: &PaneApp, view: &View, force: bool) {
    if state.workspace.panel(view.id).is_some_and(Panel::is_search) {
        return;
    }
    let mut model = view.model.borrow_mut();
    tabs::decorate(state, view.id, &mut model);
    let source = state.folders.get(&view.id);
    if model.folder.is_some() {
        model.folder_sort = source.map_or((0, false), |source| source.sort);
        let navigation = source.map_or([false; 2], folder::Source::navigation);
        let status = source.and_then(|source| source.status.as_ref());
        let loading = source.is_none_or(|source| source.loading);
        if model.folder_status.as_ref() != status
            || model.loading != loading
            || model.folder_navigation != navigation
        {
            model.folder_navigation = navigation;
            model.folder_status = status.cloned();
            model.loading = loading;
            unsafe {
                InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
            }
        }
    }
    let items = if let Some(source) = source {
        // A forced layout refresh still needs scroll clamping and a repaint,
        // but an unchanged folder never needs to clone or remap its rows.
        (model.folder_revision != source.content_revision).then(|| source.items.clone())
    } else {
        let current = (!force && !model.loading).then_some(model.items.as_slice());
        desktop_items_for(state, view.id, current)
    };
    if let Some(items) = items {
        model.replace_items(items);
        model.folder_revision = source.map_or(0, |source| source.content_revision);
        model.hovered_item = None;
    } else if !force {
        return;
    }
    let hwnd = view.window.hwnd().cast();
    let mut bounds = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &raw mut bounds);
    }
    let scale = crate::pane::window::common::scale(hwnd);
    model.scroll_x = model.horizontal_offset((bounds.right - bounds.left) as f32 / scale);
    model.scroll = model.scroll.min(
        model
            .grid(
                (bounds.right - bounds.left) as f32 / scale,
                (bounds.bottom - bounds.top) as f32 / scale,
            )
            .max_scroll(model.items.len()),
    );
    if model.selected.is_some_and(|i| i >= model.items.len()) {
        model.selected = None;
    }
    unsafe {
        InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
    }
}

fn save(state: &mut PaneApp) -> Result<(), String> {
    save_state(state, false, &[], &[])
}

fn save_state(
    state: &mut PaneApp,
    record_layout: bool,
    folders: &[(PanelId, luciddesk_storage::FolderPreferences)],
    metadata: &[(&str, &str)],
) -> Result<(), String> {
    if state.monitor_child {
        if let Some(panel) = state.workspace.panels().first() { monitor::process::publish_panel(panel); }
        return Ok(());
    }
    state.workspace.sync_tab_windows();
    hybrid::sync(state)?;
    let layout = record_layout
        .then(|| display_layout::capture(state))
        .flatten();
    state
        .store
        .save_workspace_with_preferences(
            &state.workspace,
            layout
                .as_ref()
                .map(|(topology, bounds)| (topology.as_str(), bounds.as_slice())),
            folders,
            metadata,
        )
        .map_err(|e| crate::i18n::format("ui-could-not-save-group", &[("error", format!("{}", e))]))?;
    shortcut::sync(state);
    state.refresh_panel_settings();
    Ok(())
}

fn next_panel_id(state: &PaneApp) -> Result<PanelId, String> {
    let high_water = state.store.panel_id_high_water().map_err(|e| e.to_string())?
        .max(state.workspace.panels().iter().map(|p| p.id().get()).max().unwrap_or(0));
    let reserved = state.store.classification_panel_ids().map_err(|e| e.to_string())?;
    next_unreserved_panel_id(high_water, &reserved)
        .map(PanelId::new).ok_or_else(|| crate::i18n::text("tab-id-overflow").into())
}

fn next_unreserved_panel_id(after: u64, reserved: &std::collections::HashSet<u64>) -> Option<u64> {
    (after.checked_add(1)?..=i64::MAX as u64).find(|id| !reserved.contains(id))
}

fn remove_panel(workspace: &mut Workspace, id: PanelId) {
    workspace.remove_panel(id);
    for item in workspace.desktop_items_mut() {
        if matches!(item.placement(), DesktopPlacement::Pane { pane_id, .. } if *pane_id == id) {
            item.set_placement(DesktopPlacement::default());
        }
    }
}

fn set_order(workspace: &mut Workspace, id: PanelId, items: &[Item]) {
    set_order_in_batch(workspace, id, items, &std::cell::OnceCell::new());
}

/// Placement edits do not change identities or inventory indices. The two
/// halves of a cross-pane move can therefore share a single lookup table.
fn set_order_in_batch(
    workspace: &mut Workspace,
    id: PanelId,
    items: &[Item],
    index: &std::cell::OnceCell<luciddesk_core::ShellIdentityIndex>,
) {
    let Some(panel) = workspace.panel(id).filter(|panel| panel.supports_tabs()) else {
        return;
    };
    if items.is_empty() {
        return;
    }
    let columns = fixed_grid::visible_columns(workspace, id);
    let free = panel.free_layout();
    let metrics = free_layout::grid(workspace, id);
    let fixed = panel.fixed_grid();
    let index = index.get_or_init(|| workspace.desktop_items().iter().map(DesktopItem::identity).collect());
    let entries = workspace.desktop_items_mut();
    for (position, item) in items.iter().enumerate() {
        let Some(at) = index.position(&item.identity) else { continue };
        let cell = if fixed {
            fixed_grid::position(position, columns)
        } else {
            GridPosition::new(position as u32, 0)
        };
        fixed_grid::set_position(&mut entries[at], id, cell, free, metrics);
    }
}

// Persist a unique pane-local order before Shell replaces its inventory order.
// Only compact panels need renumbering. Their indices already identify the
// entries, without copying display names, icons or folder inventories.
fn normalize_pane_orders(state: &mut PaneApp) {
    let workspace = &mut state.workspace;
    let ids: Vec<_> = workspace.panels().iter()
        .filter(|panel| panel.supports_tabs() && !panel.fixed_grid())
        .map(Panel::id)
        .collect();
    for id in ids {
        for (slot, index) in ordered_desktop_indices(workspace, id).enumerate() {
            workspace.desktop_items_mut()[index].set_placement(DesktopPlacement::Pane {
                pane_id: id,
                position: GridPosition::new(slot as u32, 0),
            });
        }
    }
}

#[cfg(test)]
fn transfer(
    state: &mut PaneApp,
    source: PanelId,
    index: usize,
    target: PanelId,
    at: usize,
) -> Result<(), String> {
    transfer_many(state, source, &[index], target, at)
}

fn transfer_many(
    state: &mut PaneApp,
    source: PanelId,
    indices: &[usize],
    target: PanelId,
    at: usize,
) -> Result<(), String> {
    if state.workspace.panel(target).is_none() {
        return Err(crate::i18n::text("ui-target-panel-unavailable").into());
    }
    let items = items_for(state, source);
    let selected: std::collections::BTreeSet<_> = indices.iter().copied().collect();
    if selected.is_empty() || selected.iter().any(|i| *i >= items.len()) {
        return Err(crate::i18n::text("ui-selection-changed-drag-again").into());
    }
    let old = state.workspace.clone();
    if state.workspace.panel(target).is_some_and(Panel::fixed_grid) {
        let keys: Vec<_> = selected
            .iter()
            .map(|i| items[*i].identity.persistent_key())
            .collect();
        let cell = fixed_grid::position(at, fixed_grid::columns(&state.workspace, target));
        fixed_grid::place(&mut state.workspace, target, &keys, cell);
        if source != target && !state.workspace.panel(source).is_some_and(Panel::fixed_grid) {
            let remaining = items_for(state, source);
            set_order(&mut state.workspace, source, &remaining);
        }
        return sorting::finish_move(state, old, source, target);
    }
    let moving: Vec<_> = items
        .iter()
        .enumerate()
        .filter(|(i, _)| selected.contains(i))
        .map(|(_, item)| item.clone())
        .collect();
    let remaining: Vec<_> = items
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !selected.contains(i))
        .map(|(_, item)| item)
        .collect();
    let insertion = if source == target {
        at.saturating_sub(selected.iter().filter(|i| **i < at).count())
    } else {
        at
    };
    let index = std::cell::OnceCell::new();
    if source != target && !state.workspace.panel(source).is_some_and(Panel::fixed_grid) {
        set_order_in_batch(&mut state.workspace, source, &remaining, &index);
    }
    let mut destination = if source == target {
        remaining
    } else {
        items_for(state, target)
    };
    let insertion = insertion.min(destination.len());
    let reordered = (source == target && state.last_organize.is_some()).then(|| {
        selected.iter().zip(&moving).enumerate()
            .filter(|(offset, (previous, _))| **previous != insertion + offset)
            .map(|(_, (_, item))| item.identity.persistent_key())
            .collect::<Vec<_>>()
    });
    destination.splice(insertion..insertion, moving);
    set_order_in_batch(&mut state.workspace, target, &destination, &index);
    sorting::finish_move(state, old, source, target)?;
    if let (Some(undo), Some(reordered)) = (&mut state.last_organize, reordered) {
        undo.forget_moves(&reordered);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;

fn load_log_level(store: &WorkspaceStore) -> Result<(), String> {
    let value = store
        .preference("log_level")
        .map_err(|e| e.to_string())?
        .unwrap_or_else(|| "error".into());
    luciddesk_diagnostics::set_level(luciddesk_diagnostics::Level::parse(&value));
    Ok(())
}
