//! Compact search pane using the same composition backdrop as icon panes.
#![allow(clippy::wildcard_imports, clippy::too_many_lines)]

mod context_menu;
pub(super) mod control;
mod drawing;
mod editor;
mod everything;
pub(super) mod everything_settings;
mod geometry;
mod host;
mod icons;
mod paging;
mod query;
mod results;

use drawing::Drawing;
use editor::{Editor, edit, editor_light_text, sync_editor};
use everything::{Entry, Page};
#[cfg(test)]
use geometry::fit_search;
use geometry::{client_width, resize, search_frame_hit};
pub(super) use host::create;
use query::QueryWorker;
#[cfg(test)]
use query::{Request, Response, run_queries};

use super::window::common::{self, invalidate, scale};
use super::{Event, GroupModel, tooltip::Tooltip};
use luciddesk_core::{RectDip, ShellIdentity};
use luciddesk_ui::controls::motion::animations_enabled;
use luciddesk_ui::native_edit::{self, EditFont, text};
use std::{
    cell::RefCell,
    collections::BTreeSet,
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{
        Controls::*,
        Input::KeyboardAndMouse::*,
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const OPEN: usize = 110;
const LOCATION: usize = 111;
const COPY: usize = 112;
const CUT: usize = 113;
const DELETE: usize = 114;
const PEEK: usize = 115;
const COPY_PATH: usize = 116;
const COPIED: u32 = WM_APP + 131;
const FEEDBACK: usize = 39;
const REFRESH: usize = 107;

pub(super) fn refresh(hwnd: HWND) {
    unsafe {
        PostMessageW(hwnd, WM_COMMAND, REFRESH, 0);
    }
}

pub(super) const INPUT: u32 = WM_APP + 119;
const NAVIGATE: u32 = WM_APP + 120;
pub(super) const FOCUS_INPUT: u32 = WM_APP + 130;
pub(super) const RESTORE_LAYOUT: u32 = WM_APP + 129;
pub(super) const CLEAR_SELECTION: u32 = WM_APP + 118;
const POLL: usize = 38;
const QUERY_DELAY: Duration = Duration::from_millis(250);
const TOP: f32 = 56.0;
const ROW: f32 = 48.0;
const FOOTER: f32 = 32.0;
const ROW_INSET: f32 = 4.0;
const VISIBLE: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Action {
    Clear,
    Retry,
}
fn action_rect(action: Action, width: f32) -> Option<RectDip> {
    let rect = match action {
        Action::Clear => RectDip::from_bounds(width - 44.0, 12.0, 32.0, 32.0),
        Action::Retry => RectDip::from_bounds(18.0, TOP + 60.0, 84.0, 28.0),
    };
    (rect.x >= 0.0 && rect.x + rect.width <= width - 12.0).then_some(rect)
}
fn action_at(state: &Search, width: f32, has_input: bool, x: f32, y: f32) -> Option<Action> {
    for action in [Action::Clear, Action::Retry] {
        let enabled = if action == Action::Clear { has_input } else { state.failed && state.entries.is_empty() };
        if enabled
            && action_rect(action, width)
                .is_some_and(|r| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
        {
            return Some(action);
        }
    }
    if state.failed
        && !state.entries.is_empty()
        && x >= 12.0
        && x < width - 12.0
        && y >= state.height() - FOOTER
        && y < state.height()
    {
        return Some(Action::Retry);
    }
    None
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowAction {
    Location,
    More,
}
fn row_top(row: usize, scroll: usize) -> f32 {
    TOP + ROW_INSET + row.saturating_sub(scroll) as f32 * ROW
}

fn row_tooltip_rect(hwnd: HWND, top: f32) -> RECT {
    let dpi = scale(hwnd);
    let inset = 8.0 * dpi;
    RECT {
        left: inset as i32,
        top: (top * dpi) as i32,
        right: (common::client(hwnd).right as f32 - inset) as i32,
        bottom: ((top + ROW) * dpi) as i32,
    }
}

fn row_action_rect(action: RowAction, width: f32, y: f32) -> Option<RectDip> {
    if action == RowAction::Location && width < 400.0 {
        return None;
    }
    Some(RectDip::from_bounds(width - if action == RowAction::More { 42.0 } else { 76.0 }, y + 8.0, 30.0, 32.0))
}
fn row_action_at(state: &Search, width: f32, x: f32, y: f32) -> Option<(usize, RowAction)> {
    let row = state.row_at(y)?;
    let top = row_top(row, state.scroll);
    [RowAction::Location, RowAction::More].into_iter().find_map(|action| {
        let r = row_action_rect(action, width, top)?;
        (x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height).then_some((row, action))
    })
}
fn action_enabled(command: usize, count: usize) -> bool {
    count > 0 && (!matches!(command, OPEN | LOCATION | PEEK) || count == 1)
}
fn path_text(items: &[ShellIdentity]) -> String {
    items
        .iter()
        .filter_map(ShellIdentity::file_system_path)
        .map(|p| p.to_string_lossy())
        .collect::<Vec<_>>()
        .join("\r\n")
}
fn keyboard_menu_point(focused: Option<usize>, scroll: usize, client: RECT, dpi: f32) -> POINT {
    let x = (50.0 * dpi).round().clamp(0.0, client.right.max(0) as f32) as i32;
    let y =
        (row_top(focused.unwrap_or(scroll), scroll) * dpi).round().clamp(0.0, client.bottom.max(0) as f32) as i32;
    POINT { x, y }
}
fn same_click_target(
    last: Option<&(std::path::PathBuf, Instant)>,
    path: &std::path::Path,
    interval: Duration,
) -> bool {
    last.is_some_and(|(previous, time)| previous == path && time.elapsed() < interval)
}

struct Search {
    wake: super::wake::Wake,
    worker: Option<QueryWorker>,
    active_query: Option<everything::Cancellation>,
    // Keep the observed total private until all matching chunks are verified.
    check_total: Option<u32>,
    generation: u64,
    query: String,
    due: Option<Instant>,
    busy: bool,
    total: u32,
    snapshot_id: String,
    entries: Vec<Entry>,
    selection: BTreeSet<usize>,
    menu_selection: Option<Rc<()>>,
    focused: Option<usize>,
    anchor: Option<usize>,
    scroll: usize,
    visible_rows: usize,
    status: Option<String>,
    replacing: bool,
    preserve_selection: bool,
    failed: bool,
    hovered: Option<usize>,
    hovered_action: Option<Action>,
    hovered_row_action: Option<(usize, RowAction)>,
    copied: bool,
}
impl Search {
    fn new() -> Self {
        Self {
            wake: Default::default(),
            worker: None,
            active_query: None,
            check_total: None,
            generation: 0,
            query: String::new(),
            due: None,
            busy: false,
            total: 0,
            snapshot_id: String::new(),
            entries: Vec::new(),
            selection: BTreeSet::new(),
            menu_selection: None,
            focused: None,
            anchor: None,
            scroll: 0,
            visible_rows: VISIBLE,
            status: None,
            replacing: false,
            preserve_selection: false,
            failed: false,
            hovered: None,
            hovered_action: None,
            hovered_row_action: None,
            copied: false,
        }
    }
}

#[cfg(test)]
mod tests;

fn action(hwnd: HWND, command: usize, items: Vec<ShellIdentity>) {
    if !action_enabled(command, items.len()) {
        return;
    }
    let window = super::window::MenuOwner::capture(hwnd);
    super::window::defer_action(move || {
        if !window.is_current() {
            return;
        }
        let owner = windows::Win32::Foundation::HWND(hwnd);
        let result = match command {
            OPEN => luciddesk_shell::open_shell_identity(hwnd as isize, &items[0]).map_err(|e| e.to_string()),
            LOCATION => show_location(&items[0]),
            PEEK => super::peek::open_path(hwnd as isize, &items[0]),
            COPY_PATH => windows::checked::copy_text(owner, &path_text(&items)).map_err(|e| e.to_string()),
            COPY | CUT | DELETE => luciddesk_shell::invoke_file_commands(
                owner,
                &items,
                match command {
                    COPY => luciddesk_shell::FileCommand::Copy,
                    CUT => luciddesk_shell::FileCommand::Cut,
                    _ => luciddesk_shell::FileCommand::Delete,
                },
            )
            .map(|_| ())
            .map_err(|e| e.to_string()),
            _ => Ok(()),
        };
        if !window.is_current() {
            return;
        }
        if result.is_ok() && command == COPY_PATH {
            unsafe {
                PostMessageW(hwnd, COPIED, 0, 0);
            }
        }
        if let Err(error) = result {
            if command == COPY_PATH {
                let message = crate::i18n::text("error-copy-clipboard");
                crate::error_report::with_detail(
                    hwnd as isize,
                    "search.copy_path",
                    crate::i18n::text("error-operation-title"),
                    message,
                    &error,
                );
            } else {
                let component = match command {
                    OPEN => "search.open",
                    LOCATION => "search.location",
                    PEEK => "search.preview",
                    COPY => "search.copy",
                    CUT => "search.cut",
                    DELETE => "search.delete",
                    _ => "search.action",
                };
                crate::error_report::error_in(hwnd as isize, component, &error);
            }
        }
        if command == DELETE {
            unsafe {
                PostMessageW(hwnd, WM_COMMAND, REFRESH, 0);
            }
        }
    });
}
fn show_location(item: &ShellIdentity) -> Result<(), String> {
    use windows::Win32::UI::Shell::SHOpenFolderAndSelectItems;
    let path = item.file_system_path().ok_or(crate::i18n::text("ui-search-result-has-no-file-path"))?;
    let pidl = windows::checked::Pidl::parse(path.as_os_str()).map_err(|e| e.to_string())?;
    unsafe { SHOpenFolderAndSelectItems(pidl.as_ptr(), None, 0) }.map_err(|e| e.to_string())
}

pub(in crate::pane) fn activate(state: &Rc<RefCell<super::PaneApp>>) {
    if !everything_settings::configured_enabled(&state.borrow().store).unwrap_or(false) {
        return;
    }
    let target = || {
        let s = state.borrow();
        s.views
            .iter()
            .find(|v| s.workspace.panel(v.id).is_some_and(luciddesk_core::Panel::is_search))
            .map(|v| v.window.hwnd() as isize)
    };
    let target = target().or_else(|| {
        if let Err(error) = super::handle(state, luciddesk_core::PanelId::new(0), Event::EnableSearch) {
            crate::error_report::error_in(0, "search.enable", &error);
            return None;
        }
        target()
    });
    if let Some(hwnd) = target {
        unsafe {
            super::desktop_toggle::show_explicitly(hwnd as _);
            SetForegroundWindow(hwnd as _);
            PostMessageW(hwnd as _, FOCUS_INPUT, 0, 0);
        }
    }
}
