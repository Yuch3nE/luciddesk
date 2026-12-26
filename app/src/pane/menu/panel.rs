//! Pane, tab, list-column and monitor commands. The rows and their actions
//! share IDs and the same view, size and column tables.
use super::{Entry, check_entry, entry};
use crate::i18n::text;
use crate::pane::{Event, GroupModel, ViewMode, columns, tabs};
use luciddesk_core::{IconSize, PanelId};
use std::cell::RefCell;

const NEW_PANE: i32 = 1;
const AUTO_HIDE: i32 = 7;
const REFRESH: i32 = 9;
const LOCK: i32 = 10;
const CLOSE: i32 = 11;
const TOPMOST: i32 = 12;
const PANEL_SETTINGS: i32 = 17;
const SETTINGS: i32 = 18;
const NEW_FOLDER: i32 = 19;
const OPEN_FOLDER: i32 = 20;
const CHANGE_FOLDER: i32 = 21;
const NEW_TAB: i32 = 40;
const CLOSE_TAB: i32 = 42;
const RENAME: i32 = 43;
const MOVE_LEFT: i32 = 44;
const MOVE_RIGHT: i32 = 45;
const PREVIOUS_TAB: i32 = 46;
const NEXT_TAB: i32 = 47;
const COLLAPSE: i32 = 48;
const DETACH_TAB: i32 = 49;
const AUTO_ARRANGE: i32 = 54;
const ALIGN_TO_GRID: i32 = 55;

const ICON_SIZES: [(i32, &str, IconSize); 3] = [
    (71, "icon-size-small", IconSize::Small),
    (72, "icon-size-medium", IconSize::Medium),
    (73, "icon-size-large", IconSize::Large),
];

// A popup pumps native messages. Apply the choice shown when it opened,
// even if another action already changed a checkmark in the meantime.
#[derive(Clone, Copy)]
pub(in crate::pane) struct Checks {
    pinned: bool,
    locked: bool,
    auto_hide: bool,
    collapsed: bool,
    fixed_grid: bool,
    free_layout: bool,
    columns: u8,
}

impl Checks {
    pub(in crate::pane) fn capture(m: &GroupModel, pinned: bool) -> Self {
        Self {
            pinned,
            locked: m.locked,
            auto_hide: m.auto_hide,
            collapsed: m.collapsed,
            fixed_grid: m.fixed_grid,
            free_layout: m.free_layout,
            columns: m.folder_visible_columns,
        }
    }
}

fn command(id: i32, key: &'static str) -> Entry {
    entry(id, text(key), "", "")
}

fn view_entries(model: &GroupModel, show_arrangement: bool) -> Vec<Entry> {
    let list_view = model.is_list();
    let display = model.icon_display;
    let current = ViewMode::current(list_view, display);
    let mut rows: Vec<_> = ViewMode::CHOICES
        .into_iter()
        .map(|(id, key, mode)| check_entry(id, text(key), mode == current))
        .collect();
    if !list_view && display.icon_only {
        rows.push(entry(0, "", "", ""));
        rows.extend(
            ICON_SIZES
                .into_iter()
                .map(|(id, key, size)| check_entry(id, text(key), display.size == size)),
        );
    }
    if show_arrangement && !list_view && model.folder.is_none() {
        rows.extend([
            entry(0, "", "", ""),
            check_entry(
                ALIGN_TO_GRID,
                text("ui-align-icons-to-grid"),
                !model.free_layout,
            ),
            check_entry(
                AUTO_ARRANGE,
                text("ui-auto-arrange-icons"),
                !model.fixed_grid,
            ),
        ]);
    }
    rows
}

pub(in crate::pane) fn pane_entries(
    model: &GroupModel,
    topmost: bool,
    tab_context: Option<PanelId>,
) -> Vec<Entry> {
    let target = tab_context.unwrap_or(model.active_tab);
    let active = target == model.active_tab;
    let position = model
        .tabs
        .iter()
        .position(|(id, _)| *id == target)
        .filter(|_| model.tabs.len() > 1)
        .map(|index| (index, model.tabs.len()));
    let tab_menu = tab_context.is_some() && position.is_some();
    let folder = model.folder.is_some();
    let mut rows = Vec::with_capacity(22);
    let tabs = (!folder).then(|| tab_entries(&mut rows, position, model.locked, tab_menu, active));

    if !tab_menu || active {
        rows.push(Entry {
            children: view_entries(model, !tab_menu),
            ..command(22, "ui-view")
        });
    }
    let sort = if folder {
        Some(model.folder_sort)
    } else {
        model.sort_orders.borrow().get(&target).copied()
    };
    rows.push(Entry {
        children: sort_entries(sort),
        ..command(51, "ui-sort-by")
    });
    if folder {
        if model.is_list() {
            rows.push(Entry {
                children: column_entries(model.folder_visible_columns),
                ..command(24, "ui-columns")
            });
        }
        rows.extend([
            entry(0, "", "", ""),
            command(OPEN_FOLDER, "ui-open-in-file-explorer"),
            command(CHANGE_FOLDER, "ui-change-folder"),
        ]);
    }
    rows.extend([
        entry(REFRESH, text("ui-refresh"), "", "F5"),
        entry(0, "", "", ""),
    ]);
    if !model.locked && !tab_menu {
        rows.push(command(RENAME, "ui-rename-panel"));
    }
    rows.extend(window_controls(model, topmost));
    rows.push(Entry {
        children: vec![
            entry(NEW_PANE, text("ui-new-group-panel"), "\u{e710}", ""),
            entry(NEW_FOLDER, text("ui-new-folder-panel"), "\u{e8f4}", ""),
        ],
        ..command(50, "ui-new-group")
    });
    rows.extend(tabs);
    rows.extend([
        command(PANEL_SETTINGS, "ui-panel-settings"),
        command(SETTINGS, "ui-settings"),
        entry(0, "", "", ""),
        command(CLOSE, "ui-close-panel"),
    ]);
    rows
}

fn window_controls(model: &GroupModel, topmost: bool) -> [Entry; 5] {
    [
        command(
            COLLAPSE,
            if model.collapsed {
                "ui-expand-panel"
            } else {
                "ui-collapse-panel"
            },
        ),
        check_entry(AUTO_HIDE, text("ui-auto-collapse"), model.auto_hide),
        check_entry(LOCK, text("ui-lock-panel"), model.locked),
        check_entry(TOPMOST, text("ui-always-on-top"), topmost),
        entry(0, "", "", ""),
    ]
}

pub(in crate::pane) fn monitor_entries(model: &GroupModel, topmost: bool) -> Vec<Entry> {
    let mut rows = Vec::with_capacity(8);
    rows.extend(window_controls(model, topmost));
    rows.extend([
        command(SETTINGS, "monitor-settings"),
        entry(0, "", "", ""),
        command(CLOSE, "ui-close-panel"),
    ]);
    rows
}

fn tab_entries(
    rows: &mut Vec<Entry>,
    position: Option<(usize, usize)>,
    locked: bool,
    tab_menu: bool,
    active: bool,
) -> Entry {
    let create = command(NEW_TAB, "ui-new-group-tab");
    let Some((index, count)) = position else {
        return create;
    };
    let shortcut = |id, key, keys| entry(id, text(key), "", if active { keys } else { "" });
    let navigation = [
        shortcut(PREVIOUS_TAB, "ui-previous-tab", "Ctrl+Shift+Tab"),
        shortcut(NEXT_TAB, "ui-next-tab", "Ctrl+Tab"),
    ];
    let management = [
        Entry {
            enabled: index > 0,
            ..command(MOVE_LEFT, "ui-move-left")
        },
        Entry {
            enabled: index + 1 < count,
            ..command(MOVE_RIGHT, "ui-move-right")
        },
        Entry {
            enabled: !locked,
            ..command(DETACH_TAB, "ui-detach-as-panel")
        },
    ];
    let close = shortcut(CLOSE_TAB, "ui-close-tab", "Ctrl+W");
    let children = if tab_menu {
        rows.push(create);
        if !locked {
            rows.push(command(RENAME, "ui-rename-tab"));
        }
        rows.extend(management);
        rows.extend([close, entry(0, "", "", "")]);
        Vec::from(navigation)
    } else {
        let mut children = Vec::with_capacity(9);
        children.extend([create, entry(0, "", "", "")]);
        children.extend(navigation);
        children.extend(management);
        children.extend([entry(0, "", "", ""), close]);
        children
    };
    Entry {
        children,
        ..command(39, "ui-tabs")
    }
}

pub(super) fn sort_entries(order: Option<(u8, bool)>) -> Vec<Entry> {
    columns::ORDER
        .into_iter()
        .map(|column| {
            let index = columns::index(column);
            let direction = order.filter(|(selected, _)| *selected == index);
            let mut row = check_entry(sort_id(index), columns::label(column), direction.is_some());
            row.trailing_icon_slot = true;
            if let Some((_, descending)) = direction {
                row.trailing = if descending { "\u{e70d}" } else { "\u{e70e}" }.into();
            }
            row
        })
        .collect()
}
pub(in crate::pane) fn column_entries(visible: u8) -> Vec<Entry> {
    columns::ORDER
        .into_iter()
        .skip(1)
        .map(|column| {
            check_entry(
                column_id(columns::index(column)),
                columns::label(column),
                visible & columns::bit(column) != 0,
            )
        })
        .collect()
}

pub(in crate::pane) fn sort_id(column: u8) -> i32 {
    60 + i32::from(column)
}

fn column_id(column: u8) -> i32 {
    30 + i32::from(column)
}

fn choice(command: i32, target: PanelId, checks: Checks, model: &GroupModel) -> Option<Event> {
    let display = model.icon_display;
    if let Some((_, _, mode)) = ViewMode::CHOICES
        .into_iter()
        .find(|(id, _, _)| *id == command)
    {
        let list = model.is_list();
        return (mode != ViewMode::current(list, display))
            .then(|| mode.change(model.active_tab, list, display));
    }
    if let Some((_, _, size)) = ICON_SIZES.into_iter().find(|(id, _, _)| *id == command) {
        let mut updated = display;
        updated.size = size;
        return (updated != display)
            .then_some(Event::SetPanelIconDisplay(model.active_tab, updated));
    }
    for column in columns::ORDER {
        let index = columns::index(column);
        if sort_id(index) == command {
            return Some(if model.folder.is_some() {
                Event::SortFolder(index)
            } else {
                Event::SortPaneColumn(target, index)
            });
        }
        if index != 0 && column_id(index) == command {
            let changed = (model.folder_visible_columns ^ checks.columns) & columns::bit(column);
            return (changed == 0).then_some(Event::ToggleFolderColumn(index));
        }
    }
    None
}

pub(in crate::pane) fn dispatch_command(
    command: i32,
    tab_context: Option<PanelId>,
    checks: Checks,
    model: &RefCell<GroupModel>,
    event: impl FnOnce(Event) -> bool,
) {
    let m = model.borrow();
    let target = tab_context.unwrap_or(m.active_tab);
    let action = match command {
        NEW_PANE => Event::New,
        AUTO_HIDE => Event::SetAutoHide(!checks.auto_hide),
        REFRESH => Event::Refresh,
        LOCK => Event::SetLocked(!checks.locked),
        CLOSE => Event::ClosePane,
        TOPMOST => Event::SetTopmost(!checks.pinned),
        PANEL_SETTINGS => Event::PanelSettings(target),
        SETTINGS => Event::Settings,
        NEW_FOLDER => Event::NewFolder,
        OPEN_FOLDER => Event::OpenFolder,
        CHANGE_FOLDER => Event::ChangeFolder,
        NEW_TAB => Event::NewTab,
        CLOSE_TAB => Event::CloseTabId(target),
        RENAME => tab_context.map_or(Event::RenameTitle, Event::RenameTab),
        MOVE_LEFT => Event::MoveTabId(target, -1),
        MOVE_RIGHT => Event::MoveTabId(target, 1),
        PREVIOUS_TAB | NEXT_TAB => {
            let step = if command == PREVIOUS_TAB { -1 } else { 1 };
            let Some(next) = tabs::adjacent_from(&m, target, step) else {
                return;
            };
            Event::SelectTab(next)
        }
        COLLAPSE => Event::SetCollapsed(!checks.collapsed),
        DETACH_TAB => Event::DetachTab(target),
        // Both operations can change both layout flags. Discard a stale
        // choice before it can rearrange the user's newly positioned icons.
        AUTO_ARRANGE | ALIGN_TO_GRID
            if (m.fixed_grid, m.free_layout) != (checks.fixed_grid, checks.free_layout) =>
        {
            return;
        }
        AUTO_ARRANGE => Event::ToggleFixedGrid,
        ALIGN_TO_GRID => Event::ToggleGridAlignment,
        _ => {
            let Some(event) = choice(command, target, checks, &m) else {
                return;
            };
            event
        }
    };
    // Several actions synchronously refresh this very model.
    drop(m);
    event(action);
}
