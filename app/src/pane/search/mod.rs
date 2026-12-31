//! Compact search pane using the same composition backdrop as icon panes.
#![allow(clippy::wildcard_imports, clippy::too_many_lines)]
mod context_menu;
mod drawing;
mod icons;
pub(super) mod control;
use luciddesk_window::controls::motion::animations_enabled;
use drawing::Drawing;
mod everything;
pub(super) mod everything_settings;

use super::native_editor::{self, EditFont, text};
use super::window::common::{self, invalidate, scale};
use super::{Event, GroupModel, tooltip::Tooltip};
use luciddesk_core::{RectDip, ShellIdentity};
use everything::{Entry, Page};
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
    unsafe { PostMessageW(hwnd, WM_COMMAND, REFRESH, 0); }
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
enum Action { Clear, Retry }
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
        if enabled && action_rect(action, width).is_some_and(|r|
            x >= r.x && x < r.x+r.width && y >= r.y && y < r.y+r.height) { return Some(action); }
    }
    if state.failed && !state.entries.is_empty() && x >= 12.0 && x < width-12.0
        && y >= state.height()-FOOTER && y < state.height() { return Some(Action::Retry); }
    None
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowAction { Location, More }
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
    if action == RowAction::Location && width < 400.0 { return None; }
    Some(RectDip::from_bounds(width - if action == RowAction::More { 42.0 } else { 76.0 }, y + 8.0, 30.0, 32.0))
}
fn row_action_at(state: &Search, width: f32, x: f32, y: f32) -> Option<(usize, RowAction)> {
    let row = state.row_at(y)?;
    let top = row_top(row, state.scroll);
    [RowAction::Location, RowAction::More].into_iter().find_map(|action| {
        let r = row_action_rect(action, width, top)?;
        (x >= r.x && x < r.x+r.width && y >= r.y && y < r.y+r.height).then_some((row, action))
    })
}
fn action_enabled(command: usize, count: usize) -> bool {
    count > 0 && (!matches!(command, OPEN | LOCATION | PEEK) || count == 1)
}
fn path_text(items: &[ShellIdentity]) -> String {
    items.iter().filter_map(ShellIdentity::file_system_path)
        .map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\r\n")
}
fn keyboard_menu_point(focused: Option<usize>, scroll: usize, client: RECT, dpi: f32) -> POINT {
    let x = (50.0 * dpi).round().clamp(0.0, client.right.max(0) as f32) as i32;
    let y = (row_top(focused.unwrap_or(scroll), scroll) * dpi)
        .round()
        .clamp(0.0, client.bottom.max(0) as f32) as i32;
    POINT { x, y }
}
const EDIT_PROPERTY: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.SearchInput");
fn edit(hwnd: HWND) -> HWND {
    unsafe { GetPropW(hwnd, EDIT_PROPERTY) }
}
fn same_click_target(last: Option<&(std::path::PathBuf, Instant)>, path: &std::path::Path, interval: Duration) -> bool {
    last.is_some_and(|(previous, time)| previous == path && time.elapsed() < interval)
}

struct Request {
    generation: u64,
    query: String,
    offset: u32,
    limit: u32,
    cancel: everything::Cancellation,
}
enum Response {
    Page(u64, everything::Cancellation, Result<Page, String>),
    Refresh(u64, everything::Cancellation),
}

fn run_queries(
    requests: mpsc::Receiver<Request>,
    responses: mpsc::SyncSender<Response>,
    ready: super::wake::Wake,
    mut query: impl FnMut(&Request) -> Result<everything::Query, String>,
) {
    while let Ok(mut request) = requests.recv() {
        for next in requests.try_iter() {
            request = next;
        }
        if request.cancel.is_cancelled() {
            continue;
        }
        let result = query(&request);
        if request.cancel.is_cancelled() {
            continue;
        }
        let (result, monitor) = match result {
            Ok(everything::Query::Results(page, monitor)) => (Ok(page), monitor),
            Ok(everything::Query::Reload) => {
                if responses.send(Response::Refresh(request.generation, request.cancel)).is_err() {
                    break;
                }
                ready.notify();
                continue;
            }
            Err(error) => (Err(error), None),
        };
        if responses.send(Response::Page(request.generation, request.cancel.clone(), result)).is_err() {
            break;
        }
        ready.notify();
        // The UI cancels this wait before enqueueing any newer request,
        // including a continuation of the same generation.
        if let Some(monitor) = monitor
            && monitor.changed(&request.cancel)
            && !request.cancel.is_cancelled()
        {
            if responses.send(Response::Refresh(request.generation, request.cancel)).is_err() {
                break;
            }
            ready.notify();
        }
    }
}

struct QueryWorker {
    sender: mpsc::Sender<Request>,
    receiver: mpsc::Receiver<Response>,
}

impl QueryWorker {
    fn start(ready: super::wake::Wake) -> std::io::Result<Self> {
        let (sender, requests) = mpsc::channel();
        // Keep at most one completed page queued while a Shell menu blocks the UI.
        let (responses, receiver) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("everything-query".into())
            .spawn(move || {
                // Normal retirement needs no redraw. On panic, wake the UI
                // after run_queries has disconnected the response channel.
                let _exit = std::mem::DropGuard::new(ready.clone(), |wake| {
                    if std::thread::panicking() {
                        wake.notify();
                    }
                });
                let mut client = everything::Client::default();
                run_queries(requests, responses, ready, |request| {
                    client.query(&request.query, request.offset, request.limit, &request.cancel)
                });
            })?;
        Ok(Self { sender, receiver })
    }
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
    // Changing the result set or its selection invalidates deferred item commands.
    fn selection_mut(&mut self) -> &mut BTreeSet<usize> {
        self.menu_selection = None;
        &mut self.selection
    }
    fn change(&mut self, value: String) {
        self.menu_selection = None;
        self.cancel_query();
        self.wake.notify();
        self.generation += 1;
        self.snapshot_id.clear();
        self.preserve_selection = value.trim() == self.query;
        self.query = value.trim().into();
        if !self.preserve_selection || self.query.is_empty() {
            self.selection_mut().clear();
            self.focused = None;
            self.anchor = None;
            self.scroll = 0;
        }
        if self.query.is_empty() {
            self.entries = Vec::new();
            self.total = 0;
        }
        self.hovered = None;
        self.failed = false;
        self.replacing = !self.query.is_empty();
        self.busy = !self.query.is_empty();
        self.status = self.busy.then(|| crate::i18n::text("ui-searching").into());
        // One timer covers input, silent refresh and idle retirement.
        // Never retire a nonempty query: IPC3 may be watching it for changes.
        self.due = if self.busy {
            Some(Instant::now() + QUERY_DELAY)
        } else {
            self.worker.as_ref().map(|_| Instant::now() + Duration::from_secs(60))
        };
    }
    fn cancel_query(&mut self) {
        self.check_total = None;
        if let Some(cancel) = self.active_query.take() {
            cancel.cancel();
        }
    }
    fn request(&mut self, offset: u32) {
        // Foreground work supersedes even a refresh still in its debounce period.
        self.due = None;
        self.busy = true;
        // Everything executes a fresh query per page. Overlap the last row
        // so a shifted boundary cannot silently duplicate or skip that row.
        let (offset, limit) = if offset > 0 {
            (offset - 1, everything::PAGE_SIZE + 1)
        } else if self.preserve_selection {
            (0, self.refresh_limit(0))
        } else {
            (0, everything::PAGE_SIZE)
        };
        self.send_request(offset, limit);
    }
    fn refresh_limit(&self, offset: u32) -> u32 {
        let remaining = self.entries.len() as u32 - offset;
        remaining.clamp(everything::PAGE_SIZE, everything::MAX_REFRESH_RESULTS)
    }
    fn check_results(&mut self, offset: u32, total: u32) {
        self.send_request(offset, self.refresh_limit(offset));
        if self.active_query.is_some() {
            self.check_total = Some(total);
        }
    }
    fn send_request(&mut self, offset: u32, limit: u32) {
        self.cancel_query();
        let cancel = match everything::Cancellation::new() {
            Ok(cancel) => cancel,
            Err(error) => {
                self.accept(self.generation, Err(error.to_string()));
                return;
            }
        };
        let worker = match &mut self.worker {
            Some(worker) => worker,
            None => match QueryWorker::start(self.wake.clone()) {
                Ok(worker) => self.worker.insert(worker),
                Err(error) => {
                    self.accept(self.generation, Err(error.to_string()));
                    return;
                }
            },
        };
        if worker.sender
            .send(Request {
                generation: self.generation,
                query: self.query.clone(),
                offset,
                limit,
                cancel: cancel.clone(),
            })
            .is_err()
        {
            self.worker = None;
            self.accept(
                self.generation,
                Err(crate::i18n::text("ui-search-thread-stopped-reopen-the-panel").into()),
            );
        } else {
            self.active_query = Some(cancel);
        }
    }
    fn replace_results(&mut self, page: Page) {
        let focus_was_visible = self.focused.is_some_and(|index| {
            (self.scroll..self.scroll + self.visible_rows).contains(&index)
        });
        // Keep a verified prefix in place when a later chunk has changed.
        let start = if page.total == 0 { 0 } else { page.offset as usize };
        self.total = page.total;
        self.snapshot_id = luciddesk_api::request_id();
        if self.preserve_selection {
            let selected: BTreeSet<_> = self.selection.range(start..)
                .filter_map(|&i| self.entries.get(i).map(|entry| &entry.path))
                .collect();
            let restored: Vec<_> = page.entries
                .iter()
                .enumerate()
                .filter_map(|(i, entry)| selected.contains(&entry.path).then_some(start + i))
                .collect();
            let selection = self.selection_mut();
            selection.retain(|&i| i < start);
            selection.extend(restored);
            let find = |i| {
                if i < start {
                    return Some(i);
                }
                let entry: &Entry = self.entries.get(i)?;
                page.entries.iter().position(|e| e.path == entry.path).map(|j| start + j)
            };
            self.focused = self.focused.and_then(find);
            self.anchor = self.anchor.and_then(find);
        } else {
            self.selection_mut().clear();
            self.focused = None;
            self.anchor = None;
        }
        if start == 0 {
            self.entries = page.entries;
        } else {
            self.entries.truncate(start);
            self.entries.extend(page.entries);
        }
        self.scroll = self.scroll.min(self.entries.len().saturating_sub(self.visible_rows));
        if focus_was_visible && let Some(index) = self.focused {
            self.reveal(index);
        }
    }

    fn rows_changed(&mut self, page: &Page, expected_total: u32) -> bool {
        let start = page.offset as usize;
        let end = start + page.entries.len();
        // A long list is checked in bounded chunks with a one-row overlap.
        // If the boundary shifted mid-check, retry from the beginning.
        if start > 0 && (page.total != expected_total || page.entries.first() != self.entries.get(start)) {
            self.due = Some(Instant::now() + QUERY_DELAY);
            return false;
        }
        if self.entries.get(start..end) == Some(page.entries.as_slice()) {
            if end < self.entries.len().min(page.total as usize) && page.entries.len() > 1 {
                self.check_results((end - 1) as u32, page.total);
                return false;
            }
            if end == self.entries.len() {
                self.total = page.total;
                return false;
            }
        }
        true
    }

    fn accept(&mut self, generation: u64, result: Result<Page, String>) -> bool {
        if generation != self.generation || self.query.is_empty() {
            return false;
        }
        self.busy = false;
        let check_total = self.check_total.take();
        match result {
            Ok(page) => {
                if let Some(total) = check_total {
                    if !self.rows_changed(&page, total) {
                        return false;
                    }
                    self.preserve_selection = true;
                    self.replace_results(page);
                } else if page.offset == 0 || page.total == 0 {
                    self.replace_results(page);
                } else if page.total == self.total
                    && page.offset as usize == self.entries.len().saturating_sub(1)
                    && page.entries.len() > 1
                    && page.entries.first() == self.entries.last()
                {
                    self.entries.extend(page.entries.into_iter().skip(1));
                } else {
                    // The index changed between pages. Block old actions and
                    // cursors, then reload once under the same query generation.
                    self.snapshot_id.clear();
                    self.menu_selection = None;
                    self.replacing = true;
                    self.preserve_selection = true;
                    self.hovered = None;
                    self.status = Some(crate::i18n::text("ui-searching").into());
                    self.request(0);
                    return true;
                }
                self.replacing = false;
                self.failed = false;
                self.hovered = None;
                self.status = if self.entries.is_empty() {
                    Some(crate::i18n::text("ui-no-matching-files").into())
                } else {
                    None
                };
            }
            Err(error) => {
                crate::error_report::log("search.query", &error);
                self.failed = true;
                if self.replacing {
                    self.entries = Vec::new();
                    self.selection_mut().clear();
                    self.focused = None;
                    self.anchor = None;
                    self.total = 0;
                }
                self.replacing = false;
                self.status = Some(error);
            }
        }
        true
    }
    fn tick(&mut self) -> bool {
        let mut changed = false;
        if self.due.is_some_and(|t| Instant::now() >= t) {
            self.due = None;
            if self.query.is_empty() {
                self.worker = None;
                return false;
            }
            if self.busy {
                self.request(0);
                changed = true;
            } else {
                self.check_results(0, self.total);
            }
        }
        while let Some(worker) = &self.worker {
            match worker.receiver.try_recv() {
                Ok(Response::Page(generation, cancel, result)) => {
                    // Pagination can supersede a queued check in the same generation.
                    if !cancel.is_cancelled() {
                        changed |= self.accept(generation, result);
                    }
                }
                Ok(Response::Refresh(generation, cancel)) => {
                    if generation == self.generation && !cancel.is_cancelled() && !self.query.is_empty() {
                        if self.busy {
                            // A provider switch during pagination requires a full reload.
                            self.change(self.query.clone());
                            changed = true;
                        } else {
                            self.due = Some(Instant::now() + QUERY_DELAY);
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.worker = None;
                    if self.busy {
                        self.due = None;
                        changed |= self.accept(
                            self.generation,
                            Err(
                                crate::i18n::text("ui-search-thread-stopped-reopen-the-panel")
                                    .into(),
                            ),
                        );
                    }
                    break;
                }
            }
        }
        changed
    }
    fn load_more(&mut self) -> Result<(), &'static str> {
        if self.busy {
            return Err("search is busy");
        }
        if self.failed {
            return Err("search failed; refresh before loading more");
        }
        if !self.query.is_empty() && self.entries.len() < self.total as usize {
            self.request(self.entries.len() as u32);
        }
        Ok(())
    }
    fn more(&mut self) {
        if self.scroll + self.visible_rows >= self.entries.len() {
            let _ = self.load_more();
        }
    }
    fn height(&self) -> f32 {
        if self.query.is_empty() {
            TOP
        } else if self.entries.is_empty() {
            TOP + 96.0
        } else {
            TOP + ROW_INSET + ROW * self.entries.len().min(self.visible_rows) as f32 + FOOTER
        }
    }
    fn select(&mut self, index: usize, ctrl: bool, shift: bool) {
        let count = self.entries.len();
        if index >= count {
            return;
        }
        if ctrl && self.selection.last().is_some_and(|&i| i >= count) {
            self.selection_mut().retain(|&i| i < count);
        }
        if shift {
            let anchor = self.anchor.filter(|&i| i < count).unwrap_or(index);
            self.anchor = Some(anchor);
            let selection = self.selection_mut();
            if !ctrl {
                selection.clear();
            }
            selection.extend(anchor.min(index)..=anchor.max(index));
        } else {
            let selection = self.selection_mut();
            if ctrl {
                if !selection.remove(&index) {
                    selection.insert(index);
                }
            } else {
                selection.clear();
                selection.insert(index);
            }
            self.anchor = Some(index);
        }
        self.focused = Some(index);
        self.reveal(index);
    }
    fn reveal(&mut self, index: usize) {
        if index < self.scroll {
            self.scroll = index;
        } else if index >= self.scroll + self.visible_rows {
            self.scroll = index + 1 - self.visible_rows;
        }
        self.scroll = self.scroll.min(self.entries.len().saturating_sub(self.visible_rows));
    }
    fn selected(&self) -> Vec<ShellIdentity> {
        if self.replacing {
            return Vec::new();
        }
        self.selection
            .iter()
            .filter_map(|i| self.entries.get(*i))
            .map(|e| ShellIdentity::from_path(&e.path))
            .collect()
    }
    fn move_focus(&mut self, index: usize, ctrl: bool, shift: bool) {
        if ctrl && !shift {
            if index < self.entries.len() {
                self.focused = Some(index);
                self.anchor = Some(index);
                self.reveal(index);
            }
        } else {
            self.select(index, ctrl, shift);
        }
    }

    fn row_at(&self, y: f32) -> Option<usize> {
        let y = y - TOP - ROW_INSET;
        if self.replacing || y < 0.0 || y >= ROW * self.entries.len().min(self.visible_rows) as f32
        {
            return None;
        }
        Some(self.scroll + (y / ROW) as usize).filter(|i| *i < self.entries.len())
    }

    fn footer(&self) -> String {
        if self.copied { return crate::i18n::text("ui-copied").into(); }
        if self.busy {
            return if self.replacing {
                crate::i18n::text("ui-searching")
            } else {
                crate::i18n::text("ui-loading-more")
            }
            .into();
        }
        if self.failed {
            return crate::i18n::text("ui-loading-failed-click-to-retry").into();
        }
        if self.selection.is_empty() {
            crate::i18n::format("ui-results", &[("count", format!("{}", self.total))])
        } else {
            crate::i18n::format("ui-results-selected", &[("total", format!("{}", self.total)), ("selected", format!("{}", self.selection.len()))])
        }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.cancel_query();
    }
}
fn client_width(hwnd: HWND) -> f32 {
    common::client(hwnd).right as f32 / scale(hwnd)
}

// A color-keyed EDIT exposes the pane backdrop while retaining native IME,
// caret and selection. The owner forwards clicks through transparent pixels.
struct Editor {
    hwnd: HWND,
    font: Option<EditFont>,
    font_family: String,
    dark: bool,
    dpi: u32,
    line_height: i32,
    alpha: u8,
}
impl Editor {
    fn new(owner: HWND) -> Result<Self, String> {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                windows_sys::w!("EDIT"),
                std::ptr::null(),
                WS_POPUP | ES_AUTOHSCROLL as u32,
                0,
                0,
                1,
                1,
                owner,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return Err(crate::i18n::text("ui-could-not-create-search-box").into());
        }
        unsafe {
            SetPropW(owner, EDIT_PROPERTY, hwnd);
            SetWindowSubclass(owner, Some(input_color_proc), 1, 0);
            SetWindowSubclass(hwnd, Some(input_proc), 1, 0);
            SendMessageW(hwnd, EM_SETLIMITTEXT, 16384, 0);
        }
        Ok(Self {
            hwnd,
            font: None,
            font_family: String::new(),
            dark: false,
            dpi: 0,
            line_height: 24,
            alpha: 255,
        })
    }
    fn appearance(&mut self, owner: HWND, dark: bool) {
        let dpi = common::dpi(owner);
        let family = crate::pane::fonts::family();
        if self.dpi == dpi && self.dark == dark && self.font_family == family {
            return;
        }
        if let Some(font) = EditFont::new(&family, (14 * dpi / 96).cast_signed()) {
            font.apply(self.hwnd, false);
            self.font = Some(font);
            self.font_family = family;
        }
        native_editor::set_key(self.hwnd, dark, Some(self.alpha));
        self.dark = dark;
        self.dpi = dpi;
        if let Some(font) = &self.font
            && let Some(height) = luciddesk_window::interop::native_edit::line_height(self.hwnd, font.handle())
        {
            self.line_height = height;
        }
        self.position(owner);
        invalidate(self.hwnd);
    }
    fn opacity(&mut self, opacity: f32) {
        self.alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        native_editor::set_key(self.hwnd, self.dark, Some(self.alpha));
    }
    fn position(&self, owner: HWND) {
        position_editor(owner, self.hwnd, self.line_height);
    }
}
fn position_editor(owner: HWND, editor: HWND, line_height: i32) {
    let s = scale(owner);
    let r = common::client(owner);
    let origin = POINT {
        x: (44.0 * s) as i32,
        y: (((TOP * s).round() as i32 - line_height) / 2).max(0),
    };
    let width = (r.right - (90.0 * s) as i32).max(1);
    super::window::position_editor(owner, editor, origin, width, line_height, SWP_NOZORDER);
}
impl Drop for Editor {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}
// Color requests can reenter the owner while its application callback is busy
// forwarding focus/mouse messages. Handle them before that callback, without
// borrowing its state, so EDIT never falls back to the system white brush.
unsafe extern "system" fn input_color_proc(
    owner: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    _: usize,
) -> LRESULT {
    let editor = edit(owner);
    if msg == WM_WINDOWPOSCHANGED && !editor.is_null() {
        unsafe {
            let topmost = GetWindowLongW(owner, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
            let editor_topmost = GetWindowLongW(editor, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
            let mut previous = GetWindow(owner, GW_HWNDPREV);
            if topmost != editor_topmost || previous != editor {
                if previous == editor { previous = GetWindow(editor, GW_HWNDPREV); }
                let after = if topmost {
                    if previous.is_null() { HWND_TOPMOST } else { previous }
                } else if previous.is_null()
                    || GetWindowLongW(previous, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
                { HWND_NOTOPMOST } else { previous };
                SetWindowPos(editor, after,
                    0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            }
        }
    }
    if msg == WM_MOUSEACTIVATE && !editor.is_null() && unsafe { GetFocus() } == editor {
        return MA_NOACTIVATE as isize;
    }
    if matches!(msg, WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC)
        && !editor.is_null()
        && lp == editor as isize
    {
        return unsafe { input_background(editor, wp as HDC) } as isize;
    }
    unsafe { DefSubclassProc(owner, msg, wp, lp) }
}

unsafe fn input_background(hwnd: HWND, dc: HDC) -> HBRUSH {
    native_editor::keyed_colors(hwnd, dc, true, |dark| if dark { 0x00f0_f0f0 } else { 0x0020_2020 })
}

unsafe extern "system" fn input_proc(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    _: usize,
) -> LRESULT {
    let owner = unsafe { GetParent(hwnd) };
    if msg == WM_WINDOWPOSCHANGING {
        let position = unsafe { &mut *(lp as *mut WINDOWPOS) };
        if position.flags & SWP_NOZORDER == 0
            && super::window::is_desktop_layer(owner)
            && !super::window::following_desktop(owner, position.flags)
        {
            // Focusing the popup EDIT must not lift it out of the pane's band.
            // Keep it immediately above the owner instead of above applications.
            unsafe {
                let mut previous = GetWindow(owner, GW_HWNDPREV);
                if previous == hwnd { previous = GetWindow(hwnd, GW_HWNDPREV); }
                position.hwndInsertAfter = if previous.is_null()
                    || GetWindowLongW(previous, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
                { HWND_TOP } else { previous };
                position.flags |= SWP_NOOWNERZORDER;
            }
        }
    }
    // The native EDIT is an owned popup, so its clicks do not reach the pane's
    // borderless subclass. Apply the same desktop-band ordering before focus
    // handling, including clicks while the editor already holds focus.
    if matches!(msg, WM_MOUSEACTIVATE | WM_LBUTTONDOWN) {
        super::window::raise_among_peers(owner);
    }
    if matches!(msg, WM_SETFOCUS | WM_KILLFOCUS) {
        invalidate(owner);
    }
    if msg == WM_MOUSEACTIVATE && unsafe { GetFocus() } == hwnd {
        return MA_NOACTIVATE as isize;
    }
    if msg == WM_SETCURSOR {
        unsafe {
            SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_IBEAM));
        }
        return 1;
    }
    if msg == WM_ERASEBKGND {
        unsafe {
            let mut rect = RECT::default();
            GetClientRect(hwnd, &raw mut rect);
            let dc = wp as HDC;
            FillRect(dc, &rect, input_background(hwnd, dc));
        }
        return 1;
    }
    if msg == WM_MOUSEWHEEL {
        unsafe {
            PostMessageW(owner, msg, wp, lp);
        }
        return 0;
    }
    const COMPOSING: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.SearchComposing");
    if msg == WM_IME_STARTCOMPOSITION {
        unsafe {
            SetPropW(hwnd, COMPOSING, 1usize as _);
        }
    }
    if msg == WM_IME_ENDCOMPOSITION {
        unsafe {
            RemovePropW(hwnd, COMPOSING);
        }
    }
    if msg == WM_KEYDOWN && unsafe { GetPropW(hwnd, COMPOSING) }.is_null() {
        let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
        match wp as u16 {
            VK_ESCAPE => {
                unsafe {
                    SetWindowTextW(hwnd, windows_sys::w!(""));
                }
                return 0;
            }
            VK_DOWN => {
                unsafe {
                    SetFocus(owner);
                    PostMessageW(owner, NAVIGATE, VK_DOWN as usize, 0);
                }
                return 0;
            }
            VK_RETURN | VK_F5 => {
                unsafe {
                    PostMessageW(owner, WM_COMMAND, REFRESH, 0);
                }
                return 0;
            }
            0x41 | 0x4c if ctrl => {
                unsafe {
                    SendMessageW(hwnd, EM_SETSEL, 0, -1);
                }
                return 0;
            }
            _ => {}
        }
    }
    let result = unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
    if matches!(
        msg,
        WM_CHAR | WM_PASTE | WM_CUT | WM_CLEAR | WM_UNDO | WM_SETTEXT | WM_IME_ENDCOMPOSITION
    ) {
        unsafe {
            PostMessageW(owner, INPUT, 0, 0);
        }
    }
    result
}

fn fit_search(work: RECT, current: RECT, scale: f32, state: &mut Search) -> RECT {
    let previous_rows = state.visible_rows;
    // Keep the input anchored while results expand. Move only when even one
    // result (or the empty/error state) cannot fit below the input.
    let minimum = if state.query.is_empty() {
        TOP
    } else if state.entries.is_empty() {
        TOP + 96.0
    } else {
        TOP + ROW_INSET + ROW + FOOTER
    };
    let anchor = current.top.clamp(
        work.top,
        (work.bottom - (minimum * scale).ceil() as i32).max(work.top),
    );
    state.visible_rows = (((work.bottom - anchor) as f32 / scale - TOP - ROW_INSET - FOOTER) / ROW)
        .floor()
        .clamp(1.0, VISIBLE as f32) as usize;
    state.scroll = state
        .scroll
        .min(state.entries.len().saturating_sub(state.visible_rows));
    if let Some(focused) = state
        .focused
        .filter(|_| previous_rows != state.visible_rows)
    {
        state.reveal(focused);
    }
    let height = ((state.height() * scale).round() as i32)
        .min(work.bottom - work.top)
        .max(1);
    let width = (current.right - current.left)
        .min(work.right - work.left)
        .max(1);
    let left = current
        .left
        .clamp(work.left, (work.right - width).max(work.left));
    let top = anchor.clamp(work.top, (work.bottom - height).max(work.top));
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

fn resize(hwnd: HWND, state: &mut Search) {
    let editor = edit(hwnd);
    if super::window::defer_search_layout(hwnd, editor) { return; }
    let Some(current) = common::layout_bounds(hwnd) else { return; };
    let Some(screen) = luciddesk_window::PlacementScreen::for_window(hwnd as isize) else { return; };
    let bounds = fit_search(screen.work, current, scale(hwnd), state);
    common::position(hwnd, &bounds, 0);
    // SetWindowPos can reenter a busy owner callback, so do not depend on
    // WM_WINDOWPOSCHANGED to move the owned native editor with the pane.
    if !editor.is_null() {
        let mut bounds = RECT::default();
        unsafe {
            GetWindowRect(editor, &raw mut bounds);
        }
        position_editor(hwnd, editor, bounds.bottom - bounds.top);
    }
    invalidate(hwnd);
}

fn search_frame_hit(bounds: RECT, point: POINT, scale: f32, locked: bool) -> u32 {
    if locked { return HTCLIENT; }
    let x = point.x as f32 / scale;
    let y = point.y as f32 / scale;
    let width = bounds.right as f32 / scale;
    let edge = 5.0_f32.min(width / 2.0);
    if x < edge {
        HTLEFT
    } else if x >= width - edge {
        HTRIGHT
    } else if !locked && y < TOP && (x < 40.0 || x > width - 12.0 || y < 5.0 || y >= TOP - 5.0) {
        HTCAPTION
    } else {
        HTCLIENT
    }
}

fn editor_light_text(model: &GroupModel) -> bool {
    super::theme::panel_contrast(model.backdrop, model.dark, model.options.text, true).light_text
}

fn sync_editor(
    input: &RefCell<Option<Editor>>,
    hwnd: HWND,
    model: &RefCell<GroupModel>,
    override_light: Option<bool>,
) {
    if let Some(input) = input.borrow_mut().as_mut() {
        let light_text = override_light.unwrap_or_else(|| editor_light_text(&model.borrow()));
        input.appearance(hwnd, light_text);
    }
}

pub(super) fn create(
    rect: RectDip,
    model: Rc<RefCell<GroupModel>>,
    event: impl FnMut(Event) -> bool + 'static,
) -> Result<windows_window::Window, String> {
    let initial_dark = editor_light_text(&model.borrow());
    let event = Rc::new(RefCell::new(event));
    let callback = Rc::clone(&event);
    let editor: Rc<RefCell<Option<Editor>>> = Rc::new(RefCell::new(None));
    let input = Rc::clone(&editor);
    let mut drawing: Option<Drawing> = None;
    let mut gpu = super::gpu_lifecycle::PaneGpu::default();
    let mut control_redraw = super::canvas::ControlRedraw::default();
    let mut paint_recovery = super::composition::PaintRecovery::default();
    let mut visibility = super::visibility::Transition::default();
    let mut state = Search::new();
    let mailbox = Rc::new(RefCell::new(control::Mailbox::default()));
    let control_mailbox = Rc::clone(&mailbox);
    let wake = state.wake.clone();
    let mut last_click: Option<(std::path::PathBuf, Instant)> = None;
    let mut move_origin: Option<super::snap::DragOrigin> = None;
    let mut minimized = false;
    let mut tooltip: Option<Tooltip> = None;
    let mut error_tip = false;
    let prepared = Rc::new(std::cell::Cell::new(false));
    let show_prepared = Rc::clone(&prepared);
    let window = windows_window::Window::new(crate::i18n::text("ui-everything-search"))
        .style(WS_POPUP | WS_THICKFRAME)
        .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE)
        .size(rect.width.max(1.0) as i32, TOP as i32)
        .on_message(move |raw, msg, wp, lp| {
            let hwnd = raw.cast();
            super::shell_menu::press::observe(hwnd, msg, wp);
            if unsafe { common::defer_pane_show(hwnd, msg, lp, show_prepared.get()) } {
                return Some(0);
            }
            if let Some(visible) = super::visibility::from_message(hwnd, msg, wp) {
                gpu.visibility_changed(hwnd, visible, show_prepared.get());
                if msg == super::visibility::RECHECK_VISIBILITY && !visible && !edit(hwnd).is_null() {
                    unsafe { ShowWindow(edit(hwnd), SW_HIDE); }
                }
            }
            if msg == super::window::PREVIEW_MATERIAL {
                if let Some(drawing) = &mut drawing {
                    drawing.surface.preview_pane(&model);
                }
                return Some(0);
            }
            if gpu.message(hwnd, msg, wp, || {
                control_redraw.sync(hwnd, false);
                paint_recovery.cancel(hwnd);
                if let Some(drawing) = drawing.take() {
                    drawing.retire();
                }
            }) { return Some(0); }
            if msg == crate::i18n::CHANGED {
                unsafe { SetWindowTextW(hwnd, crate::i18n::wide("ui-everything-search")); }
                if state.busy { state.status = Some(crate::i18n::text("ui-searching").into()); }
                invalidate(hwnd);
                return Some(0);
            }
            #[cfg(test)]
            if msg == super::window::TEST_SURFACE_OPACITY {
                return Some(drawing.as_ref().map_or(-1, |d| (d.surface.current_opacity() * 1000.0) as isize));
            }
            #[cfg(test)]
            if msg == super::window::TEST_HOST_BACKDROP {
                return Some(drawing.as_ref().is_some_and(|d| d.surface.has_host_backdrop()) as isize);
            }
            if msg == WM_DESTROY || (msg == WM_SHOWWINDOW && wp == 0) {
                control_redraw.sync(hwnd, false);
                if let Some(drawing) = drawing.as_mut() {drawing.clear_icons();}
            }
            let surface = drawing.as_ref().map(|d| &d.surface);
            if visibility.message(hwnd, msg, wp, lp, surface.filter(|_| gpu.active()), |opacity| {
                if let Some(editor) = input.borrow_mut().as_mut() {
                    editor.opacity(if gpu.active() { opacity } else { 0.0 });
                }
            }) { return Some(0); }
            if let Some(result) = super::theme::handle_pane_message(hwnd, msg, surface, &model) {
                return Some(result);
            }
            let refract = super::interface_flags::refract_wallpaper();
            if refract || surface.is_some_and(|s| s.auto_ink || s.protect_text) {
                use super::acrylic::refraction::{FRAME, WATCH};
                let live_update = super::interface_flags::LIVE_REFRACTION.get()
                    && (msg == FRAME || (msg == WM_TIMER && wp == WATCH));
                if live_update && !gpu.active() && surface.is_some_and(|s| s.awaiting_first_glass()) {
                    invalidate(hwnd);
                } else if (msg == WM_MOVE || live_update)
                    && gpu.active()
                    && let Some(drawing) = drawing.as_mut()
                    && drawing.refresh_wallpaper(refract)
                {
                    invalidate(hwnd);
                }
            }
            if msg == control::MESSAGE {control::receive(hwnd,&mut state,&control_mailbox);return Some(0);}
            match msg {
                WM_NCCALCSIZE | WM_ERASEBKGND => return Some(0),
                WM_DESTROY => {
                    super::peek::worker::owner_closed(hwnd as isize);
                    control::remove(hwnd);
                    tooltip = None;
                    state.cancel_query();
                    state.wake.unbind();
                    unsafe {
                        KillTimer(hwnd, POLL);
                        KillTimer(hwnd, FEEDBACK);
                    }
                    return Some(0);
                }
                COPIED => {
                    state.copied = true;
                    unsafe { SetTimer(hwnd, FEEDBACK, 1800, None); }
                    invalidate(hwnd);
                    return Some(0);
                }
                _ if control_redraw.tick(hwnd, msg, wp, lp) => {
                    return Some(0);
                }
                WM_TIMER if wp == FEEDBACK => {
                    state.copied = false;
                    unsafe { KillTimer(hwnd, FEEDBACK); }
                    invalidate(hwnd);
                    return Some(0);
                }
                WM_CLOSE | super::visibility::CLOSED => {
                    let event = Rc::clone(&callback);
                    super::window::defer_action(move || {
                        (event.borrow_mut())(Event::ClosePane);
                    });
                    return Some(0);
                }
                WM_NCHITTEST => {
                    let mut p = common::point(lp);
                    let mut r = RECT::default();
                    unsafe {
                        ScreenToClient(hwnd, &raw mut p);
                        GetClientRect(hwnd, &raw mut r);
                    }
                    return Some(
                        search_frame_hit(r, p, scale(hwnd), model.borrow().locked) as isize
                    );
                }
                WM_SETCURSOR if lp as u16 as u32 == HTCLIENT => {
                    let mut point = POINT::default();
                    unsafe {
                        GetCursorPos(&raw mut point);
                        ScreenToClient(hwnd, &raw mut point);
                        SetCursor(LoadCursorW(
                            std::ptr::null_mut(),
                            if action_at(&state, client_width(hwnd), GetWindowTextLengthW(edit(hwnd)) > 0,
                                point.x as f32 / scale(hwnd), point.y as f32 / scale(hwnd)).is_some()
                                || row_action_at(&state, client_width(hwnd), point.x as f32 / scale(hwnd), point.y as f32 / scale(hwnd)).is_some() {
                                IDC_HAND
                            } else if point.y as f32 / scale(hwnd) < TOP
                                && point.x as f32 / scale(hwnd) < client_width(hwnd) - 44.0
                            {
                                IDC_IBEAM
                            } else {
                                IDC_ARROW
                            },
                        ));
                    }
                    return Some(1);
                }
                WM_GETMINMAXINFO if lp != 0 => {
                    let info = unsafe { &mut *(lp as *mut MINMAXINFO) };
                    info.ptMinTrackSize.x = 1;
                    info.ptMinTrackSize.y = (TOP * scale(hwnd)).round() as i32;
                    return Some(0);
                }
                WM_ENTERSIZEMOVE => {
                    let mut bounds = RECT::default();
                    let mut pointer = POINT::default();
                    move_origin = if unsafe { GetWindowRect(hwnd, &raw mut bounds) } != 0
                        && unsafe { GetCursorPos(&raw mut pointer) } != 0
                    {
                        Some(super::snap::DragOrigin::new(bounds, pointer))
                    } else {
                        None
                    };
                    return Some(0);
                }
                WM_MOVING if lp != 0 => {
                    if let Some(origin) = &move_origin {
                        let mut pointer = POINT::default();
                        if unsafe { GetCursorPos(&raw mut pointer) } != 0 {
                            unsafe {
                                *(lp as *mut RECT) = origin.proposal(pointer);
                            }
                        }
                    }
                    (callback.borrow_mut())(Event::Moving(lp as *mut RECT));
                    return Some(1);
                }
                WM_SIZING if lp != 0 => {
                    let bounds = unsafe { &mut *(lp as *mut RECT) };
                    let proposal = *bounds;
                    (callback.borrow_mut())(Event::Sizing(bounds, proposal, wp as u32));
                    return Some(1);
                }
                WM_WINDOWPOSCHANGED | WM_SIZE => {
                    if msg == WM_SIZE {
                        let was_minimized = minimized;
                        minimized = wp == SIZE_MINIMIZED as usize;
                        if was_minimized && !minimized {
                            // Results may have changed while resize was deferred.
                            resize(hwnd, &mut state);
                        }
                    }
                    if let Some(input) = input.borrow().as_ref() {
                        input.position(hwnd);
                    }
                    if msg == WM_SIZE {
                        invalidate(hwnd);
                    }
                }
                WM_SHOWWINDOW => {
                    let editor = edit(hwnd);
                    if !editor.is_null() {
                        let show = wp != 0 && !super::desktop_toggle::blocks_show(hwnd);
                        unsafe { ShowWindow(editor, if show { SW_SHOWNOACTIVATE } else { SW_HIDE }); }
                    }
                }
                FOCUS_INPUT => {
                    let editor = edit(hwnd);
                    if !editor.is_null() {
                        unsafe {
                            SetFocus(editor);
                            SendMessageW(editor, EM_SETSEL, 0, -1);
                        }
                    }
                    return Some(0);
                }
                RESTORE_LAYOUT => {
                    resize(hwnd, &mut state);
                    invalidate(hwnd);
                    return Some(0);
                }
                WM_EXITSIZEMOVE => {
                    move_origin = None;
                    resize(hwnd, &mut state);
                    let Some(r) = common::layout_bounds(hwnd) else { return Some(0); };
                    let s = scale(hwnd);
                    (callback.borrow_mut())(Event::Geometry(RectDip::new(
                        r.left as f32 / s,
                        r.top as f32 / s,
                        (r.right - r.left) as f32 / s,
                        rect.height,
                    )));
                }
                WM_DPICHANGED => {
                    sync_editor(&input, hwnd, &model, drawing.as_ref().and_then(Drawing::resolved_light));
                    if lp != 0 {
                        let mut bounds = unsafe { *(lp as *const RECT) };
                        bounds.bottom = bounds.top + (state.height() * scale(hwnd)) as i32;
                        common::position(hwnd, &bounds, 0);
                    }
                    resize(hwnd, &mut state);
                }
                INPUT => {
                    let value = text(edit(hwnd));
                    if value.trim().is_empty() {
                        if let Some(drawing) = drawing.as_mut() {drawing.clear_icons();}
                    }
                    invalidate(hwnd);
                    if value.trim() != state.query {
                        if let Some(tip) = &mut tooltip {
                            tip.hide();
                        }
                        last_click = None;
                        state.change(value);
                        resize(hwnd, &mut state);
                    }
                    return Some(0);
                }
                WM_COMMAND if (wp >> 16) as u32 == EN_CHANGE => {
                    unsafe {
                        PostMessageW(hwnd, INPUT, 0, 0);
                    }
                    return Some(0);
                }
                message if message == super::wake::READY || (message == WM_TIMER && wp == POLL) => {
                    state.wake.received();
                    unsafe {
                        KillTimer(hwnd, POLL);
                    }
                    let previous_total = state.total;
                    if state.tick() {
                        last_click = None;
                        if let Some(tip) = &mut tooltip {
                            tip.hide();
                        }
                        resize(hwnd, &mut state);
                        sync_editor(&input, hwnd, &model, drawing.as_ref().and_then(Drawing::resolved_light));
                    } else if state.total != previous_total || state.busy {
                        // Count-only changes affect the footer, not the row interactions.
                        invalidate(hwnd);
                    }
                    if let Some(due) = state.due {
                        let delay = due
                            .saturating_duration_since(Instant::now())
                            .as_nanos().div_ceil(1_000_000)
                            .clamp(1, 60_000) as u32;
                        unsafe {
                            SetTimer(hwnd, POLL, delay, None);
                        }
                    }
                    return Some(0);
                }
                CLEAR_SELECTION => {
                    state.selection_mut().clear();
                    state.focused = None;
                    state.anchor = None;
                    last_click = None;
                    invalidate(hwnd);
                    return Some(0);
                }
                WM_MOUSEWHEEL => {
                    state.hovered = None;
                    if let Some(tip) = &mut tooltip {
                        tip.hide();
                    }
                    let delta = (wp >> 16) as u16 as i16;
                    if delta > 0 {
                        state.scroll = state.scroll.saturating_sub(3);
                    } else {
                        state.scroll = (state.scroll + 3)
                            .min(state.entries.len().saturating_sub(state.visible_rows));
                        state.more();
                    }
                    invalidate(hwnd);
                    return Some(0);
                }
                WM_RBUTTONDOWN => {
                    let y = common::point(lp).y as f32 / scale(hwnd);
                    if let Some(row) = state.row_at(y) {
                        unsafe {
                            SetFocus(hwnd);
                        }
                        state.select_for_menu(row);
                        (callback.borrow_mut())(Event::PaneItemFocus);
                        invalidate(hwnd);
                        let theme = model.borrow().app_theme;
                        super::shell_menu::press::begin(hwnd, state.selected(), false, theme);
                    }
                    return Some(0);
                }
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                    let dpi_scale = scale(hwnd);
                    let point = common::point(lp);
                    let x = point.x as f32 / dpi_scale;
                    let y = point.y as f32 / dpi_scale;
                    let width = client_width(hwnd);
                    let hit_action = action_at(&state, width, unsafe { GetWindowTextLengthW(edit(hwnd)) } > 0, x, y);
                    if hit_action == Some(Action::Clear) {
                        unsafe {
                            SetWindowTextW(edit(hwnd), windows_sys::w!(""));
                            SetFocus(edit(hwnd));
                        }
                        return Some(0);
                    }
                    if hit_action == Some(Action::Retry) {
                        unsafe {
                            PostMessageW(hwnd, WM_COMMAND, REFRESH, 0);
                        }
                        return Some(0);
                    }
                    if let Some((row, button)) = row_action_at(&state, width, x, y) {
                        last_click = None;
                        state.select_for_menu(row);
                        unsafe { SetFocus(hwnd); }
                        (callback.borrow_mut())(Event::PaneItemFocus);
                        if button == RowAction::Location {
                            action(hwnd, LOCATION, vec![ShellIdentity::from_path(&state.entries[row].path)]);
                        } else if let Some(bounds) = row_action_rect(
                            button, width, row_top(row, state.scroll),
                        ) {
                            let anchor = super::menu::screen_button(hwnd, bounds, dpi_scale);
                            state.show_item_menu(hwnd, anchor, &model.borrow(), drawing.as_ref(), None);
                        }
                        if let Some(tip) = &mut tooltip { tip.hide(); }
                        invalidate(hwnd);
                        return Some(0);
                    }
                    if y < TOP {
                        let editor = edit(hwnd);
                        let mut point = common::point(lp);
                        unsafe {
                            MapWindowPoints(hwnd, editor, &raw mut point, 1);
                            if GetFocus() != editor {
                                SetFocus(editor);
                            }
                            let position =
                                (point.x as u16 as usize) | ((point.y as u16 as usize) << 16);
                            SendMessageW(editor, msg, wp, position as isize);
                        }
                    } else if let Some(row) = state.row_at(y) {
                        unsafe {
                            SetFocus(hwnd);
                        }
                        let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) } < 0;
                        let shift = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
                        state.select(row, ctrl, shift);
                        (callback.borrow_mut())(Event::PaneItemFocus);
                        if !ctrl
                            && !shift
                            && same_click_target(last_click.as_ref(), &state.entries[row].path,
                                Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() })))
                        {
                            action(hwnd, OPEN, state.selected());
                            last_click = None;
                        } else {
                            last_click = Some((state.entries[row].path.clone(), Instant::now()));
                        }
                    }
                    invalidate(hwnd);
                    return Some(0);
                }
                WM_SYSKEYDOWN if super::peek::matches(wp as u16, &super::keyboard::Modifiers::current(), lp & (1 << 30) != 0) => {
                    action(hwnd, PEEK, state.selected());
                    return Some(0);
                }
                NAVIGATE | WM_KEYDOWN => {
                    let mods = super::keyboard::Modifiers::current();
                    let key = wp as u16;
                    if mods.ctrl && key == 0x4c {
                        unsafe {
                            SetFocus(edit(hwnd));
                            SendMessageW(edit(hwnd), EM_SETSEL, 0, -1);
                        }
                        return Some(0);
                    }
                    if key == VK_ESCAPE {
                        unsafe {
                            SetWindowTextW(edit(hwnd), windows_sys::w!(""));
                            SetFocus(edit(hwnd));
                        }
                        return Some(0);
                    }
                    if mods.ctrl && key == 0x41 {
                        if !state.replacing {
                            let rows = 0..state.entries.len();
                            state.selection_mut().extend(rows);
                        }
                        (callback.borrow_mut())(Event::PaneItemFocus);
                        invalidate(hwnd);
                        return Some(0);
                    }
                    if matches!(key, VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT) {
                        if key == VK_UP && state.focused == Some(0) && !mods.ctrl && !mods.shift {
                            unsafe {
                                SetFocus(edit(hwnd));
                            }
                            invalidate(hwnd);
                            return Some(0);
                        }
                        if !state.entries.is_empty() && !state.replacing {
                            let current = state.focused.unwrap_or(0);
                            let index = match key {
                                VK_UP => current.saturating_sub(1),
                                VK_DOWN => {
                                    if state.focused.is_none() {
                                        0
                                    } else {
                                        current + 1
                                    }
                                }
                                VK_HOME => 0,
                                VK_END => state.entries.len() - 1,
                                VK_PRIOR => current.saturating_sub(state.visible_rows),
                                _ => current + state.visible_rows,
                            }
                            .min(state.entries.len() - 1);
                            state.move_focus(index, mods.ctrl, mods.shift);
                            state.more();
                            (callback.borrow_mut())(Event::PaneItemFocus);
                            invalidate(hwnd);
                        }
                        return Some(0);
                    }
                    let command = if super::peek::matches(key, &mods, lp & (1 << 30) != 0) {
                        Some(PEEK)
                    } else {
                        match key {
                            VK_RETURN => Some(if mods.ctrl { LOCATION } else { OPEN }),
                            VK_F5 => Some(REFRESH),
                            VK_DELETE if !mods.shift && !mods.ctrl && !mods.alt => Some(DELETE),
                            0x43 if mods.ctrl => Some(if mods.shift { COPY_PATH } else { COPY }),
                            0x58 if mods.ctrl => Some(CUT),
                            _ => None,
                        }
                    };
                    if let Some(command) = command {
                        if lp & (1 << 30) == 0 {
                            if command == REFRESH { unsafe { PostMessageW(hwnd, WM_COMMAND, command, 0); } }
                            else { action(hwnd, command, state.selected()); }
                        }
                        return Some(0);
                    }
                }
                WM_COMMAND => {
                    if wp == REFRESH {
                        last_click = None;
                        state.change(text(edit(hwnd)));
                        resize(hwnd, &mut state);
                    } else {
                        action(hwnd, wp, state.selected());
                    }
                    return Some(0);
                }
                WM_SETFOCUS | WM_KILLFOCUS | WM_LBUTTONUP => {
                    invalidate(hwnd);
                }
                WM_MOUSELEAVE => {
                    state.hovered = None;
                    state.hovered_action = None;
                    state.hovered_row_action = None;
                    error_tip = false;
                    if let Some(tip) = &mut tooltip {
                        tip.hide();
                    }
                    invalidate(hwnd);
                }
                WM_MOUSEMOVE => {
                    let point = common::point(lp);
                    let s = scale(hwnd);
                    let x = point.x as f32 / s;
                    let y = point.y as f32 / s;
                    let action = action_at(&state, client_width(hwnd), unsafe { GetWindowTextLengthW(edit(hwnd)) } > 0, x, y);
                    if action != state.hovered_action { state.hovered_action = action; invalidate(hwnd); }
                    let row_action = row_action_at(&state, client_width(hwnd), x, y);
                    let action_changed = row_action != state.hovered_row_action;
                    if action_changed { state.hovered_row_action = row_action; invalidate(hwnd); }
                    let hovered = state.row_at(y);
                    if hovered != state.hovered {
                        super::shell_menu::press::hover(hwnd, hovered.is_some(), wp);
                    }
                    let show_error = state.failed
                        && state.entries.is_empty()
                        && (TOP + 10.0..TOP + 56.0).contains(&y);
                    if hovered != state.hovered || show_error != error_tip || action_changed {
                        state.hovered = hovered;
                        error_tip = show_error;
                        if tooltip.is_none() {
                            tooltip = Tooltip::new(hwnd);
                        }
                        if let Some(tip) = &mut tooltip {
                            if let Some((row, button)) = row_action {
                                let key = if button == RowAction::Location { "ui-open-file-location" } else { "ui-search-more-actions" };
                                tip.show(crate::i18n::text(key), row_tooltip_rect(hwnd, row_top(row, state.scroll)));
                            } else if let Some(row) = hovered {
                                tip.show(
                                    &state.entries[row].path.to_string_lossy(),
                                    row_tooltip_rect(hwnd, row_top(row, state.scroll)),
                                );
                            } else if show_error {
                                tip.show(
                                    state.status.as_deref().unwrap_or(crate::i18n::text("ui-please-try-again")),
                                    row_tooltip_rect(hwnd, TOP + 10.0),
                                );
                            } else {
                                tip.hide();
                            }
                        }
                        invalidate(hwnd);
                    }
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
                WM_CONTEXTMENU => {
                    if let Some(tip) = &mut tooltip { tip.hide(); }
                    state.show_context_menu(hwnd, lp, &model.borrow(), drawing.as_ref(), &callback);
                    return Some(0);
                }
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    unsafe {
                        BeginPaint(hwnd, &raw mut ps);
                        EndPaint(hwnd, &ps);
                    }
                    if !gpu.can_paint(hwnd) {
                        sync_editor(&input, hwnd, &model, drawing.as_ref().and_then(Drawing::resolved_light));
                        return Some(0);
                    }
                    paint_recovery.paint(hwnd, &mut drawing, "pane.search", |drawing| {
                        if let Some(old) = drawing.take_if(|d| !d.surface.is_current()) {
                            old.retire();
                        }
                        if drawing.is_none() {
                            *drawing = Some(Drawing::create(hwnd, &mut gpu)?);
                        }
                        let drawing = drawing.as_mut().unwrap();
                        let presented = drawing.paint(hwnd, &model, &state)?;
                        if !presented {
                            gpu.defer_glass(&drawing.surface).map_err(|e| e.to_string())?;
                        }
                        sync_editor(&input, hwnd, &model, drawing.resolved_light());
                        if presented && !gpu.active() {
                            gpu.presented(hwnd, &drawing.surface, &mut visibility, animations_enabled())
                                .map_err(|e| e.to_string())?;
                            if let Some(editor) = input.borrow_mut().as_mut() {
                                editor.opacity(visibility.opacity());
                            }
                        }
                        Ok::<_, String>(presented)
                    });
                    control_redraw.sync(hwnd, drawing.as_ref().is_some_and(|drawing| drawing.controls_playing));
                    return Some(0);
                }
                _ => {}
            }
            None
        })
        .create()
        .map_err(|e| e.to_string())?;
    let hwnd = window.hwnd().cast();
    super::wake::protect_dispatch(hwnd as isize)?;
    unsafe {
        crate::window_visibility::prepare_canvas(hwnd);
        super::window::attach_desktop(hwnd);
        SetWindowSubclass(hwnd, Some(super::window::borderless_proc), 1, 0);
    }
    let mut native = Editor::new(hwnd)?;
    native.appearance(hwnd, initial_dark);
    *editor.borrow_mut() = Some(native);
    let s = scale(hwnd);
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            (rect.x * s) as i32,
            (rect.y * s) as i32,
            (rect.width.max(1.0) * s) as i32,
            (TOP * s) as i32,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    if let Some(input) = editor.borrow().as_ref() {
        input.position(hwnd);
    }
    invalidate(hwnd);
    unsafe {
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        super::window::start_desktop(hwnd);
        super::window::start_desktop_diagnostics(hwnd);
        prepared.set(true);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        if IsWindowVisible(hwnd) != 0 { ShowWindow(edit(hwnd), SW_SHOWNOACTIVATE); }
    }
    control::register(window.hwnd().cast(),&mailbox);
    wake.bind(hwnd as isize);
    Ok(window)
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
        if !window.is_current() { return; }
        if result.is_ok() && command == COPY_PATH {
            unsafe { PostMessageW(hwnd, COPIED, 0, 0); }
        }
        if let Err(error) = result {
            if command == COPY_PATH {
                let message = crate::i18n::text("error-copy-clipboard");
                crate::error_report::with_detail(hwnd as isize, "search.copy_path",
                    crate::i18n::text("error-operation-title"), message, &error);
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
