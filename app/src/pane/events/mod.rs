//! Group commands and their persisted state transitions.
use super::search::everything_settings;
use super::*;
mod appearance;
mod lifecycle;
mod panel;
mod panel_settings;
mod shell;
mod tab_events;
pub(super) use appearance::{commit_accent_color, commit_grid, commit_material, commit_radius};
pub(super) use appearance::{preview_accent_color, preview_grid, preview_material, preview_radius};
pub(super) use panel::drop_from_ole;
pub(super) use shell::activate_item_with;

pub(super) fn handle(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    event: Event,
) -> Result<bool, String> {
    if let Some(result) = tab_events::route(state, id, &event)? {
        return Ok(result);
    }
    match event {
        Event::DetachTab(_)
        | Event::PreviewPaneMove
        | Event::FinishPaneMove(_)
        | Event::RenameTab(_)
        | Event::MoveTabId(..)
        | Event::PreviewTabDrag(..)
        | Event::DropTab(..)
        | Event::NewTab
        | Event::SelectTab(_)
        | Event::CloseTabId(_)
        | Event::CloseTab => Ok(false),
        Event::FolderViewport => {
            folder::update_viewport(&mut state.borrow_mut(), id);
            Ok(false)
        }
        Event::MonitorOptions(options) => handle_monitor_options(state, id, &options),
        Event::ResetPaneOptions => {
            {
                let mut s = state.borrow_mut();
                s.store
                    .save_metadata_preferences(&[
                        ("pane_title_emoji_color", "true"),
                        ("pane_title_bold", "true"),
                        ("pane_compact_menu", "true"),
                        ("pane_header_divider", "true"),
                        ("pane_auto_hide_hover", "true"),
                        ("pane_tab_left_aligned", "false"),
                        ("pane_tab_style", "tab"),
                        ("pane_tab_underline_accent", "false"),
                        ("pane_icon_only", "false"),
                        ("pane_icon_size", "large"),
                        ("pane_system_corners", "round"),
                        ("pane_snap_gap", "5"),
                        ("pane_wallpaper_refraction", "true"),
                        ("desktop_panel_layout", "compact"),
                    ])
                    .map_err(|e| e.to_string())?;
                interface_flags::load(&s.store)?;
                shell_menu::prewarm_if_enabled();
                s.workspace.set_icon_defaults(luciddesk_core::IconDisplay::DEFAULT);
                for view in &s.views {
                    let mut model = view.model.borrow_mut();
                    tabs::sync_panel(&s.workspace, model.active_tab, &mut model);
                    model.hovered_tab = None;
                    drop(model);
                    restore_fold(&s, view.id);
                    unsafe {
                        PostMessageW(view.window.hwnd().cast(), window::SYNC_POINTER, 0, 0);
                        InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
                    }
                }
            }
            appearance::options(state, appearance::OptionChange::Reset)
        }
        Event::SetTitleEmojiColor(color) => {
            let s = state.borrow();
            interface_flags::TITLE_EMOJI.save(&s.store, color)?;
            for view in &s.views {
                unsafe {
                    InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
                }
            }
            Ok(false)
        }
        Event::SetTitleBold { folder, bold } => {
            let s = state.borrow();
            interface_flags::title_bold(folder).save(&s.store, bold)?;
            for view in &s.views {
                let matches_kind = s.workspace.panel(view.id).is_some_and(|panel| {
                    !panel.is_monitor() && !panel.is_search() && panel.folder().is_some() == folder
                });
                if matches_kind {
                    unsafe { InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0); }
                }
            }
            Ok(false)
        }
        Event::SetFolderTitleIconColor(color) => {
            let s = state.borrow();
            interface_flags::FOLDER_TITLE_ICON_COLOR.save(&s.store, color)?;
            for view in &s.views {
                if view.model.borrow().folder.is_some() {
                    unsafe { InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0); }
                }
            }
            Ok(false)
        }
        Event::ToggleCompactMenu => {
            interface_flags::COMPACT_MENU
                .save(&state.borrow().store, !interface_flags::COMPACT_MENU.get())?;
            shell_menu::prewarm_if_enabled();
            Ok(false)
        }
        Event::SetImmersiveMenu(enabled) => {
            if enabled != interface_flags::immersive_menu() {
                interface_flags::save_immersive_menu(&state.borrow().store, enabled)?;
            }
            Ok(false)
        }
        Event::SetPanelIconDisplay(target, display) => {
            let mut s = state.borrow_mut();
            let panel = s.workspace.panel_mut(target).ok_or("panel does not exist")?;
            let previous = panel.icon_display();
            if previous == display { return Ok(false); }
            panel.set_icon_display(display);
            // Changing artwork does not change Explorer membership or item placement.
            if let Err(error) = s.store.save_preference(
                &format!("panel_icon_display:{}", target.get()),
                &format!("{}|{}", display.icon_only, display.size.name()),
            ) {
                s.workspace.panel_mut(target).unwrap().set_icon_display(previous);
                return Err(error.to_string());
            }
            for view in &s.views {
                let mut model = view.model.borrow_mut();
                if model.active_tab != target { continue; }
                model.icon_display = display;
                model.scroll = 0;
                model.scroll_x = 0.0;
                model.hovered_item = None;
                unsafe {
                    PostMessageW(view.window.hwnd().cast(), window::SYNC_POINTER, 0, 0);
                    InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
                }
            }
            s.invalidate_panel_settings(target);
            Ok(false)
        }
        Event::ToggleIconOnly => {
            let mut s = state.borrow_mut();
            interface_flags::ICON_ONLY.save(&s.store, !interface_flags::ICON_ONLY.get())?;
            let mut defaults = s.workspace.icon_defaults();
            defaults.icon_only = interface_flags::ICON_ONLY.get();
            s.workspace.set_icon_defaults(defaults);
            Ok(false)
        }
        Event::SetTabLeftAligned(enabled) => {
            let s = state.borrow();
            interface_flags::TAB_LEFT_ALIGNED.save(&s.store, enabled)?;
            for view in &s.views {
                let mut model = view.model.borrow_mut();
                model.tab_left_aligned = s.workspace.panel(model.active_tab)
                    .and_then(Panel::tab_left_aligned)
                    .unwrap_or(enabled);
                model.hovered_tab = None;
                drop(model);
                unsafe { InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0); }
            }
            s.refresh_panel_settings();
            Ok(false)
        }
        Event::SetTabStyle(style) => {
            let s = state.borrow();
            interface_flags::save_tab_style(&s.store, style)?;
            for view in &s.views {
                let mut model = view.model.borrow_mut();
                model.tab_style = interface_flags::panel_tab_style(
                    s.workspace.panel(model.active_tab).and_then(Panel::tab_style),
                );
                model.hovered_tab = None;
                drop(model);
                unsafe { InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0); }
            }
            s.refresh_panel_settings();
            Ok(false)
        }
        Event::ToggleTabUnderlineAccent => {
            let s = state.borrow();
            let enabled = !interface_flags::TAB_UNDERLINE_ACCENT.get();
            interface_flags::TAB_UNDERLINE_ACCENT.save(&s.store, enabled)?;
            for view in &s.views {
                let mut model = view.model.borrow_mut();
                model.tab_underline_accent = enabled;
                let visible = model.tab_style == interface_flags::TabStyle::Tab
                    && (model.tabs.len() > 1 || !model.merge_preview.is_empty());
                drop(model);
                if visible {
                    window::common::invalidate(view.window.hwnd().cast());
                }
            }
            Ok(false)
        }
        Event::ToggleHeaderDivider => {
            let s = state.borrow();
            let value = !interface_flags::HEADER_DIVIDER.get();
            interface_flags::HEADER_DIVIDER.save(&s.store, value)?;
            for view in &s.views {
                let mut model = view.model.borrow_mut();
                model.header_divider = value;
                drop(model);
                unsafe {
                    InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
                }
            }
            s.refresh_panel_settings();
            Ok(false)
        }
        Event::ToggleAutoHideHover => {
            let s = state.borrow();
            let value = !interface_flags::AUTO_HIDE_HOVER.get();
            interface_flags::AUTO_HIDE_HOVER.save(&s.store, value)?;
            for view in &s.views {
                {
                    let mut model = view.model.borrow_mut();
                    model.auto_hide_hover = s.workspace.panel(model.active_tab)
                        .and_then(Panel::auto_hide_hover)
                        .unwrap_or(value);
                }
                restore_fold(&s, view.id);
                unsafe {
                    PostMessageW(view.window.hwnd().cast(), window::SYNC_POINTER, 0, 0);
                }
            }
            s.refresh_panel_settings();
            Ok(false)
        }
        toggle @ (Event::ToggleWallpaperRefraction | Event::ToggleLiveRefraction) => {
            let flag = if matches!(toggle, Event::ToggleLiveRefraction) {
                &interface_flags::LIVE_REFRACTION
            } else {
                &interface_flags::WALLPAPER_REFRACTION
            };
            let s = state.borrow();
            flag.save(&s.store, !flag.get())?;
            super::acrylic::refraction::invalidate_wallpaper();
            for view in &s.views {
                super::window::common::invalidate(view.window.hwnd().cast());
            }
            Ok(false)
        }
        Event::SetSystemRendering(enabled) => {
            let s = state.borrow();
            interface_flags::PANEL_SHADOW.save(&s.store, enabled)?;
            for view in &s.views {
                unsafe {
                    InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
                }
            }
            Ok(false)
        }
        Event::SetIconSize(size) => {
            let mut s = state.borrow_mut();
            interface_flags::save_icon_size(&s.store, size)?;
            let mut defaults = s.workspace.icon_defaults();
            defaults.size = size;
            s.workspace.set_icon_defaults(defaults);
            Ok(false)
        }
        Event::SetSystemCorners(corners) => {
            let s = state.borrow();
            interface_flags::save_system_corners(&s.store, corners)?;
            for view in &s.views {
                unsafe {
                    InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
                }
            }
            Ok(false)
        }
        Event::SortPaneColumn(target, column) => {
            if target != id && !state.borrow().workspace.tab_group(id)
                .is_some_and(|g| g.active == id && g.members.contains(&target))
            {
                return Ok(false);
            }
            sorting::request(&mut state.borrow_mut(), target, column)?;
            Ok(false)
        }
        Event::SortFolder(column) => {
            folder::sort(&mut state.borrow_mut(), id, column)?;
            Ok(false)
        }
        Event::SetSortDirection(descending) => {
            let mut s = state.borrow_mut();
            if let Some(source) = s.folders.get(&id) {
                let (column, old) = source.sort;
                if descending != old { folder::set_sort(&mut s, id, (column, descending))?; }
            } else if s.workspace.panel(id).is_some_and(Panel::supports_tabs) {
                let current = s.sorting.orders.borrow().get(&id).copied();
                if current.is_none_or(|(_, old)| old != descending) {
                    sorting::request_direction(&mut s, id, current.map_or(0, |order| order.0), Some(descending))?;
                }
            }
            Ok(false)
        }
        Event::FolderItemCreated(path) => {
            folder::item_created(&mut state.borrow_mut(), id, path);
            Ok(false)
        }
        Event::SetFolderColumns(widths) => {
            folder::save_columns(&state.borrow(), id, widths)?;
            Ok(false)
        }
        Event::ToggleFolderColumn(column) => {
            folder::toggle_column(&state.borrow(), id, column)?;
            Ok(false)
        }
        Event::FolderBack => {
            folder::navigate(&mut state.borrow_mut(), id, folder::Navigation::Back)?;
            Ok(false)
        }
        Event::FolderHome => {
            folder::navigate(&mut state.borrow_mut(), id, folder::Navigation::Home)?;
            Ok(false)
        }
        Event::Activate(index) => {
            activate_item_with(state, id, index, |owner, identity| {
                open_shell_identity(owner, identity).map_err(|error| error.to_string())
            })?;
            Ok(false)
        }
        event @ (Event::ExportBackup
        | Event::CreateBackup
        | Event::RestoreBackupPath(_)
        | Event::ExportBackupPath(_)
        | Event::DeleteBackup(_)
        | Event::RestoreBackup
        | Event::OpenBackups
        | Event::OpenConfigDirectory
        | Event::ReloadConfig) => {
            recovery::request(state, &event);
            Ok(false)
        }
        Event::RetryDesktop => {
            runtime::maintain(state, true)?;
            if state.borrow().session.is_none() {
                return Err(runtime::status(&state.borrow()));
            }
            Ok(false)
        }
        Event::SetViewMode(mode) => {
            let mut s = state.borrow_mut();
            let old = s.workspace.clone();
            let panel = s
                .workspace
                .panel_mut(id)
                .ok_or(crate::i18n::text("ui-panel-closed"))?;
            if panel.is_search() || panel.is_monitor() {
                return Ok(false);
            }
            let enabled = matches!(mode, ViewMode::List);
            let mut display = panel.icon_display();
            if let ViewMode::Icons { icon_only } = mode {
                display.icon_only = icon_only;
            }
            if panel.list_view() == enabled && panel.icon_display() == display {
                return Ok(false);
            }
            // Leaving list mode and choosing an icon style is one menu action.
            panel.set_icon_display(display);
            panel.set_list_view(enabled);
            if let Err(error) = save(&mut s) {
                s.workspace = old;
                return Err(error);
            }
            if let Some(view) = s.views.iter().find(|v| v.id == id) {
                let mut model = view.model.borrow_mut();
                model.list_view = enabled;
                model.icon_display = display;
                model.scroll = 0;
                model.scroll_x = 0.0;
                model.hovered_item = None;
            }
            refresh_changed_views(&mut s, true);
            Ok(false)
        }
        Event::FileDrag { grabbed, offset, image } => {
            shell::drag_files(state, id, grabbed, offset, image)
        }
        Event::NewFolder => {
            folder::request_picker(state, id, false)?;
            Ok(false)
        }
        Event::ChangeFolder => {
            folder::request_picker(state, id, true)?;
            Ok(false)
        }
        Event::SetFolder(path) => shell::set_folder(state, id, path),
        Event::OpenFolder => shell::open_folder(state, id),
        Event::Peek => shell::preview_selection(state, id),
        Event::FileCommand(command) => shell::file_command(state, id, command),
        Event::ActivateSelection => shell::activate_selection(state, id),
        Event::SetCornerRadius(radius) => {
            appearance::options(state, appearance::OptionChange::CornerRadius(radius))
        }
        Event::SetIconGrid(value) => {
            appearance::options(state, appearance::OptionChange::IconGrid(value))
        }
        Event::SetTextColor(text, adaptive) => {
            appearance::options(state, appearance::OptionChange::TextColor(text, adaptive))
        }
        Event::SetTextShadow(mode) => {
            appearance::options(state, appearance::OptionChange::TextShadow(mode))
        }
        Event::SetTextShadowStyle(style) => {
            appearance::options(state, appearance::OptionChange::TextShadowStyle(style))
        }
        Event::SetAccentColor(color) => appearance::accent_color(state, color),
        Event::ToggleTextProtection => {
            appearance::options(state, appearance::OptionChange::ToggleTextProtection)
        }
        Event::ToggleBorder => appearance::options(state, appearance::OptionChange::ToggleBorder),
        Event::ToggleSnap => appearance::options(state, appearance::OptionChange::ToggleSnap),
        Event::PanelSettings(target) => {
            if state.borrow().workspace.panel(target).is_some_and(Panel::is_monitor) {
                settings::show_monitor(state)?;
            } else {
                settings::show_panel(state, target)?;
            }
            Ok(false)
        }
        Event::PanelOptions(target, value) => panel_settings::apply(state, target, panel_settings::Change::Options(value)),
        Event::PanelTabStyle(target, value) => panel_settings::apply(state, target, panel_settings::Change::TabStyle(value)),
        Event::PanelTabLeftAligned(target, value) => panel_settings::apply(state, target, panel_settings::Change::TabLeftAligned(value)),
        Event::PanelAutoHideHover(target, value) => panel_settings::apply(state, target, panel_settings::Change::AutoHideHover(value)),
        Event::PanelShowBackground(target, value) => panel_settings::apply(state, target, panel_settings::Change::ShowBackground(value)),
        Event::PanelTheme(target, value) => panel_settings::apply(state, target, panel_settings::Change::Theme(value)),
        Event::PanelMaterial(target, value) => panel_settings::apply(state, target, panel_settings::Change::Material(value)),
        Event::PanelInheritTheme(target) => panel_settings::apply(state, target, panel_settings::Change::InheritTheme),
        Event::PanelInheritMaterial(target) => panel_settings::apply(state, target, panel_settings::Change::InheritMaterial),
        Event::PanelResetSettings(target) => panel_settings::apply(state, target, panel_settings::Change::Reset),
        Event::Settings => {
            if state.borrow().workspace.panel(id).is_some_and(Panel::is_monitor) {
                settings::show_monitor(state)?;
                return Ok(false);
            }
            settings::show(state, id)?;
            Ok(false)
        }
        Event::Theme(value) => appearance::material(state, appearance::MaterialChange::Theme(value)),
        Event::SetThemes(app, panel) => appearance::material(state, appearance::MaterialChange::Themes(app, panel)),
        Event::DefaultPanelTheme(value) => appearance::material(state, appearance::MaterialChange::DefaultPanelTheme(value)),
        Event::Material(value) => {
            appearance::material(state, appearance::MaterialChange::Material(value))
        }
        Event::ClosePane => lifecycle::close(state, id),
        Event::RenameTitle => {
            if state.borrow().workspace.panel(id).is_some_and(Panel::locked) {
                return Ok(false);
            }
            let target = state
                .borrow()
                .views
                .iter()
                .find(|v| v.id == id)
                .map(|v| (v.window.hwnd().cast(), v.model.clone()));
            if let Some((owner, model)) = target {
                let state = Rc::clone(state);
                rename::show_title(
                    owner,
                    model,
                    Box::new(move |title| handle(&state, id, Event::SetTitle(title)).map(|_| ())),
                )?;
            }
            Ok(false)
        }
        Event::SetTitle(title) => {
            if state.borrow().workspace.panel(id).is_some_and(Panel::locked) {
                return Ok(false);
            }
            panel::apply(state, id, panel::PanelAction::SetTitle(title))
        }
        Event::PaneItemFocus => {
            let s = state.borrow();
            for view in s.views.iter().filter(|view| view.id != id) {
                if s.workspace.panel(view.id).is_some_and(Panel::is_search) {
                    unsafe {
                        PostMessageW(view.window.hwnd().cast(), search::CLEAR_SELECTION, 0, 0);
                    }
                }
                let mut model = view.model.borrow_mut();
                if model.selected.is_some() || !model.selection.is_empty() || model.focused {
                    model.clear_selection();
                    model.focused = false;
                    drop(model);
                    unsafe {
                        windows_sys::Win32::Graphics::Gdi::InvalidateRect(
                            view.window.hwnd().cast(),
                            std::ptr::null(),
                            0,
                        );
                    }
                }
            }
            hybrid::clear_desktop_selection(&s)?;
            Ok(false)
        }
        Event::RenameItem(identity) => {
            hybrid::clear_desktop_selection(&state.borrow())?;
            let target = {
                let s = state.borrow();
                s.views.iter().find(|v| v.id == id).and_then(|v| {
                    let model = v.model.borrow();
                    model
                        .items
                        .iter()
                        .find(|i| i.identity == identity)
                        .map(|i| (v.window.hwnd().cast(), i.label.clone(), v.model.clone()))
                })
            };
            if let Some((owner, label, model)) = target {
                let weak = Rc::downgrade(state);
                rename::show_managed(
                    owner,
                    &identity,
                    &label,
                    model,
                    Rc::new(move |identity, name| {
                        let state = weak.upgrade().ok_or(crate::i18n::text("rename-context-unavailable"))?;
                        hybrid::rename_item(&state, owner, identity, name)
                    }),
                )?;
            }
            Ok(false)
        }
        Event::ToggleSearch => lifecycle::toggle_search(state, id),
        Event::New => {
            if state.borrow().runtime.is_some() && state.borrow().session.is_none() {
                return Err(runtime::status(&state.borrow()));
            }
            lifecycle::create(state, Event::New)
        }
        event @ (Event::EnableSearch | Event::MapFolder(_)) => lifecycle::create(state, event),
        Event::SetLocked(value) => panel::apply(state, id, panel::PanelAction::SetLocked(value)),
        Event::SetTopmost(enabled) => panel::apply(state, id, panel::PanelAction::SetTopmost(enabled)),
        Event::Refresh => panel::apply(state, id, panel::PanelAction::Refresh),
        Event::Moving(rect) => panel::apply(state, id, panel::PanelAction::Moving(rect)),
        Event::Sizing(rect, proposal, edge) => {
            panel::apply(state, id, panel::PanelAction::Sizing(rect, proposal, edge))
        }
        Event::ToggleGridAlignment => {
            panel::apply(state, id, panel::PanelAction::ToggleGridAlignment)
        }
        Event::ToggleFixedGrid => panel::apply(state, id, panel::PanelAction::ToggleFixedGrid),
        Event::SetAutoHide(value) => panel::apply(state, id, panel::PanelAction::SetAutoHide(value)),
        Event::Geometry(rect) => panel::apply(state, id, panel::PanelAction::Geometry(rect)),
        Event::AutoHideCollapsed(collapsed) => {
            panel::apply(state, id, panel::PanelAction::AutoHideCollapsed(collapsed))
        }
        Event::SetCollapsed(value) => panel::apply(state, id, panel::PanelAction::SetCollapsed(value)),
        Event::Drop { index, point, offset } => {
            panel::apply(state, id, panel::PanelAction::Drop { index, point, offset })
        }
    }
}

fn handle_monitor_options(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    options: &monitor::Preferences,
) -> Result<bool, String> {
    if !state.borrow().monitor_child {
        options.save()?;
        monitor::process::configure(state)?;
        return Ok(false);
    }
    let s = state.borrow();
    if !s.workspace.panel(id).is_some_and(Panel::is_monitor) {
        return Ok(false);
    }
    options.save()?;
    let has_view = s.views.iter().any(|view| view.id == id);
    if !options.enabled || !has_view {
        drop(s);
        if options.enabled {
            create_view(state, id)?;
        } else {
            let removed = {
                let mut s = state.borrow_mut();
                s.views
                    .iter()
                    .position(|v| v.id == id)
                    .map(|at| s.views.remove(at))
            };
            if let Some(view) = &removed {
                window::prepare_close(view.window.hwnd().cast());
            }
            drop(removed);
        }
        return Ok(false);
    }
    let mut resize = None;
    if let Some(view) = s.views.iter().find(|v| v.id == id) {
        if !view.model.borrow().collapsed
            && view
                .model
                .borrow()
                .monitor
                .as_ref()
                .is_some_and(|old| old.compact != options.compact)
        {
            resize = Some(view.window.hwnd() as isize);
        }
        view.model.borrow_mut().monitor = Some(options.clone());
        unsafe {
            InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
        }
    }
    drop(s);
    if let Some(hwnd) = resize {
        let weak = Rc::downgrade(state);
        let compact = options.compact;
        window::post_action(hwnd as _, move || {
            let Some(state) = weak.upgrade() else {
                return;
            };
            if let Some(rect) = monitor::resize_layout(hwnd as _, compact) {
                if let Err(error) = handle(&state, id, Event::Geometry(rect)) {
                    window::error_for(hwnd as _, &error);
                }
            }
        });
    }
    Ok(false)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FoldChange {
    Manual,
    AutoHide,
}

impl FoldChange {
    pub(super) fn between(old: &Panel, new: &Panel) -> Option<Self> {
        if old.collapsed() != new.collapsed() {
            Some(Self::Manual)
        } else if old.auto_hide() != new.auto_hide() {
            Some(Self::AutoHide)
        } else {
            None
        }
    }
}

/// Apply a saved preference change to the shared window. Enabling hover
/// starts a fresh dwell, disabling it restores the last manual choice.
pub(super) fn sync_fold(state: &PaneApp, id: PanelId, change: FoldChange) {
    let Some(panel) = state.workspace.panel(id) else { return; };
    let Some(view) = state.views.iter().find(|v| v.id == id) else { return; };
    let enabled = panel.auto_hide();
    let manual = change == FoldChange::Manual;
    view.model.borrow_mut().auto_hide = enabled;
    window::update_auto_hide(view.window.hwnd().cast(), manual && panel.collapsed());
    if manual || !enabled {
        show_collapsed(state, id, panel.collapsed());
    }
}

/// Drop a transient hover fold when its restore switch no longer applies.
pub(super) fn restore_fold(state: &PaneApp, id: PanelId) {
    let Some(panel) = state.workspace.panel(id) else { return; };
    if !panel.auto_hide() {
        show_collapsed(state, id, panel.collapsed());
    }
}

/// Animate effective visibility without changing saved window preferences.
fn show_collapsed(state: &PaneApp, id: PanelId, collapsed: bool) {
    let Some(panel) = state.workspace.panel(id) else {
        return;
    };
    let Some(view) = state.views.iter().find(|v| v.id == id) else {
        return;
    };
    if view.model.borrow().collapsed == collapsed {
        return;
    }
    view.model.borrow_mut().collapsed = collapsed;
    let height = if collapsed {
        layout::HEADER
    } else {
        panel.rect().height
    };
    unsafe {
        PostMessageW(
            view.window.hwnd().cast(),
            window::ANIMATE_FOLD,
            usize::from(collapsed),
            height.to_bits() as isize,
        );
    }
}
