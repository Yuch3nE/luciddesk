//! WinUI-inspired composition flyout. Uses the owning pane material with default properties.
#![allow(
    clippy::wildcard_imports,
    clippy::fn_params_excessive_bools,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
use super::{composition::Surface, render::Renderer};
use crate::window_visibility::HiddenWindow;
use luciddesk_core::Backdrop;
use luciddesk_window::composition::FirstFrame;
use luciddesk_window::controls::motion::{PointerMotion, ScalarMotion};
use std::{cell::{Cell, RefCell}, collections::HashMap, rc::Rc, time::{Duration, Instant}};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const POPUP_OPACITY: u32 = WM_APP + 104;
const FIRST_FRAME_TIMER: usize = 4;
const POPUP_DISMISS_DURATION: Duration = Duration::from_millis(85);

thread_local! {
    static DISMISSING_POPUPS: RefCell<HashMap<usize, (HiddenWindow, ScalarMotion)>> =
        RefCell::new(HashMap::new());
}

fn dismiss_popup(window: HiddenWindow) {
    unsafe extern "system" fn tick(_: HWND, _: u32, timer: usize, _: u32) {
        let Some((window, mut motion)) = DISMISSING_POPUPS.with(|popups| popups.borrow_mut().remove(&timer)) else {
            return;
        };
        let hwnd = window.hwnd().cast();
        let (opacity, playing) = motion.retarget(0.0, Instant::now(), true, POPUP_DISMISS_DURATION);
        unsafe {
            if opacity > 0.0 && playing && SendMessageW(hwnd, POPUP_OPACITY, opacity.to_bits() as usize, 0) != 0 {
                DISMISSING_POPUPS.with(|popups| popups.borrow_mut().insert(timer, (window, motion)));
            } else {
                let _ = SendMessageW(hwnd, POPUP_OPACITY, 0.0f32.to_bits() as usize, 0);
                KillTimer(std::ptr::null_mut(), timer);
            }
        }
    }

    let hwnd = window.hwnd().cast();
    let opacity = f32::from_bits(unsafe { SendMessageW(hwnd, POPUP_OPACITY, 0, 0) } as u32);
    if opacity <= 0.0 {
        return;
    }
    let now = Instant::now();
    let mut motion = ScalarMotion::settled(opacity);
    let (_, playing) = motion.retarget(0.0, now, true, POPUP_DISMISS_DURATION);
    if !playing {
        return;
    }
    let timer = unsafe { SetTimer(std::ptr::null_mut(), 0, USER_TIMER_MINIMUM, Some(tick)) };
    if timer == 0 { return; }
    // The popup is visual only while closing. Return the command immediately
    // and release the window from the thread timer, outside its message handler.
    unsafe { EnableWindow(hwnd, 0); }
    DISMISSING_POPUPS.with(|popups| popups.borrow_mut().insert(timer, (window, motion)));
}

#[derive(Clone)]
pub struct Entry {
    pub id: i32,
    pub enabled: bool,
    pub label: std::borrow::Cow<'static, str>,
    pub icon: &'static str,
    pub trailing: std::borrow::Cow<'static, str>,
    pub children: Vec<Entry>,
    checkable: bool,
    trailing_icon_slot: bool,
}
impl Entry {
    pub fn trailing_is_icon(&self) -> bool {
        self.trailing.chars().next().is_some_and(|ch| ('\u{e000}'..='\u{f8ff}').contains(&ch))
    }

    pub fn trailing_width(&self) -> f32 {
        if !self.children.is_empty() || self.trailing_icon_slot || self.trailing_is_icon() { 24.0 }
        else if self.trailing.is_empty() { 0.0 }
        else if self.trailing.len() > 14 { 128.0 }
        else if self.trailing.len() > 8 { 96.0 }
        else { 68.0 }
    }
}

pub(super) fn has_leading_column(rows: &[Entry]) -> bool {
    rows.iter().any(|row| row.id != 0 && (row.checkable || !row.icon.is_empty()))
}

pub const ROW_HEIGHT: f32 = super::control_style::HEIGHT;
pub(super) const CORNER_RADIUS: f32 = luciddesk_window::control_style::WINDOW_RADIUS;
const SUBMENU_GAP: f32 = 4.0;
const SUBMENU_DELAY_MS: u32 = 200;

fn submenu_left(row: RECT, child_width: i32, work: RECT, scale: f32) -> i32 {
    let gap = (SUBMENU_GAP * scale).round() as i32;
    let limits = menu_limits((child_width, 0), work, scale);
    let right_side = row.right + gap;
    let left_side = row.left - gap - child_width;
    let left = if right_side <= limits.right {
        right_side
    } else if left_side >= limits.left || row.left - work.left >= work.right - row.right {
        left_side
    } else {
        right_side
    };
    left.clamp(limits.left, limits.right)
}
pub fn row_top(rows: &[Entry], index: usize) -> f32 {
    4.0 + rows[..index]
        .iter()
        .map(|row| if row.id == 0 { 7.0 } else { ROW_HEIGHT })
        .sum::<f32>()
}

fn pointer_row(rows: &[Entry], width: f32, x: f32, y: f32) -> Option<usize> {
    rows.iter().enumerate().find_map(|(index, row)| {
        let top = row_top(rows, index);
        (row.enabled && row.id != 0 && x >= 5.0 && x < width - 5.0
            && y >= top && y < top + ROW_HEIGHT).then_some(index)
    })
}

#[derive(Clone, Copy)]
struct SubmenuHover {
    row: usize,
    timer: usize,
}

fn cancel_submenu_hover(hwnd: HWND, hover: &mut Option<SubmenuHover>) {
    if let Some(hover) = hover.take() {
        unsafe { KillTimer(hwnd, hover.timer); }
    }
}

impl SubmenuHover {
    fn target(self, rows: &[Entry], selected: Option<usize>, under_pointer: Option<usize>) -> Option<usize> {
        (selected == Some(self.row) && under_pointer == Some(self.row)
            && rows.get(self.row).is_some_and(|row| row.enabled && !row.children.is_empty()))
            .then_some(self.row)
    }
}

fn closes_menu(key: u16, is_submenu: bool) -> bool {
    key == VK_ESCAPE || key == VK_LEFT && is_submenu
}
pub(crate) fn entry(
    id: i32,
    label: impl Into<std::borrow::Cow<'static, str>>,
    icon: &'static str,
    trailing: impl Into<std::borrow::Cow<'static, str>>,
) -> Entry {
    Entry {
        id,
        enabled: true,
        label: label.into(),
        icon,
        trailing: trailing.into(),
        children: Vec::new(),
        checkable: false,
        trailing_icon_slot: false,
    }
}

pub(super) fn check_entry(
    id: i32,
    label: impl Into<std::borrow::Cow<'static, str>>,
    checked: bool,
) -> Entry {
    Entry { checkable: true, ..entry(id, label, if checked { "\u{e73e}" } else { "" }, "") }
}

// Skip disabled commands and separators without allocating on every key.
fn keyboard_selection(rows: &[Entry], selected: Option<usize>, key: u16) -> Option<usize> {
    let enabled = |i: usize| rows[i].enabled && rows[i].id != 0;
    match key {
        VK_HOME => (0..rows.len()).find(|&i| enabled(i)),
        VK_END => (0..rows.len()).rev().find(|&i| enabled(i)),
        VK_DOWN => {
            let start = selected.filter(|&i| i < rows.len()).map_or(0, |i| i + 1);
            (start..rows.len()).chain(0..start).find(|&i| enabled(i))
        }
        VK_UP => {
            let end = selected.filter(|&i| i < rows.len()).unwrap_or(rows.len());
            (0..end).rev().chain((end..rows.len()).rev()).find(|&i| enabled(i))
        }
        _ => selected,
    }
}

fn default_material(backdrop: Backdrop, dark: bool) -> Backdrop {
    match backdrop {
        Backdrop::Solid { .. } => Backdrop::Solid {
            color: luciddesk_window::control_style::Palette::for_theme(dark).flyout,
            opacity: 0.85,
        },
        Backdrop::Translucent { .. } => Backdrop::Translucent { opacity: 1.0 },
        other => other.base(),
    }
}

pub fn show(
    owner: HWND,
    anchor: Anchor,
    auto_hide: bool,
    locked: bool,
    theme: luciddesk_core::PanelTheme,
    backdrop: Backdrop,
    folder: (bool, bool),
    visible_columns: u8,
    collapsed: bool,
    fixed_grid: bool,
    free_layout: bool,
    sort_order: Option<(u8, bool)>,
    display: luciddesk_core::IconDisplay,
    tab_position: Option<(usize, usize)>,
) -> i32 {
    let topmost = super::quick_reveal::permanent_topmost(owner);
    let mut rows = pane_entries_fixed(folder, visible_columns, auto_hide, locked, topmost, collapsed, fixed_grid, free_layout, tab_position);
    set_sort_entries(&mut rows, sort_order);
    set_icon_entries(&mut rows, folder.1, display);
    show_entries(owner, anchor, theme, backdrop, rows)
}

fn set_icon_entries(rows: &mut Vec<Entry>, list_view: bool, display: luciddesk_core::IconDisplay) {
    if let Some(view) = rows.iter_mut().find(|row| row.id == 22) {
        let arrangement: Vec<_> = view.children.drain(..).filter(|row| matches!(row.id, 54 | 55)).collect();
        view.children = [
            (25, "menu-icons-with-names", !list_view && !display.icon_only),
            (70, "menu-icons-only", !list_view && display.icon_only),
            (26, "ui-list", list_view),
        ].into_iter().map(|(id, key, checked)| check_entry(id, crate::i18n::text(key), checked)).collect();
        if !list_view && display.icon_only {
            view.children.push(entry(0, "", "", ""));
            view.children.extend(
                [
                    (71, "icon-size-small", luciddesk_core::IconSize::Small),
                    (72, "icon-size-medium", luciddesk_core::IconSize::Medium),
                    (73, "icon-size-large", luciddesk_core::IconSize::Large),
                ]
                .into_iter()
                .map(|(id, key, size)| check_entry(id, crate::i18n::text(key), display.size == size)),
            );
        }
        if !arrangement.is_empty() {
            view.children.push(entry(0, "", "", ""));
            view.children.extend(arrangement);
        }
    }
}

#[test]
fn icon_menu_matches_active_panel_and_preserves_list_mode() {
    let mut model = super::tests::test_model("Icons");
    model.icon_display = luciddesk_core::IconDisplay { icon_only: true, size: luciddesk_core::IconSize::Medium };
    for list in [false, true] {
        model.list_view = list;
        let rows = tab_context_entries(&model, false, model.active_tab);
        assert!(!rows.iter().any(|r| r.id == 74));
        let view = rows.iter().find(|r| r.id == 22).unwrap();
        let only = view.children.iter().find(|r| r.id == 70).unwrap();
        assert!(only.enabled);
        assert_eq!(!only.icon.is_empty(), !list);
        assert_eq!(view.children.iter().filter(|r| matches!(r.id, 25 | 26 | 70) && !r.icon.is_empty()).count(), 1);
        let sizes: Vec<i32> = view.children.iter()
            .filter(|r| matches!(r.id, 71..=73))
            .map(|r| r.id)
            .collect();
        if list {
            assert!(sizes.is_empty());
            continue;
        }
        assert_eq!(sizes, vec![71, 72, 73]);
        assert_eq!(
            view.children.iter().filter(|r| matches!(r.id, 71..=73) && !r.icon.is_empty()).map(|r| r.id).collect::<Vec<_>>(),
            vec![72]
        );
    }
}

#[cfg(test)]
fn pane_entries(folder: (bool, bool), visible_columns: u8,
    auto_hide: bool, locked: bool, topmost: bool, collapsed: bool) -> Vec<Entry> {
    pane_entries_fixed(folder, visible_columns, auto_hide, locked, topmost, collapsed, false, false, None)
}
#[allow(clippy::too_many_arguments)]
fn pane_entries_fixed(folder: (bool, bool), visible_columns: u8,
    auto_hide: bool, locked: bool, topmost: bool, collapsed: bool, fixed_grid: bool, free_layout: bool,
    tab_position: Option<(usize, usize)>) -> Vec<Entry> {
    let mut view = entry(22, crate::i18n::text("ui-view"), "", "");
    view.children = vec![
        check_entry(25, crate::i18n::text("menu-icons-with-names"), !folder.1),
        check_entry(26, crate::i18n::text("ui-list"), folder.1),
    ];
    if !folder.0 && !folder.1 {
        view.children.push(entry(0, "", "", ""));
        view.children.push(check_entry(55, crate::i18n::text("ui-align-icons-to-grid"), !free_layout));
        view.children.push(check_entry(54, crate::i18n::text("ui-auto-arrange-icons"), !fixed_grid));
    }
    let mut rows = vec![view];
    rows.push(Entry { children: sort_entries(None), ..entry(51, crate::i18n::text("ui-sort-by"), "", "") });
    if folder.0 && folder.1 {
        rows.push(Entry { children: column_entries(visible_columns), ..entry(24, crate::i18n::text("ui-columns"), "", "") });
    }
    if folder.0 {
        rows.push(entry(0, "", "", ""));
        rows.push(entry(20, crate::i18n::text("ui-open-in-file-explorer"), "", ""));
        rows.push(entry(21, crate::i18n::text("ui-change-folder"), "", ""));
    }
    rows.push(entry(9, crate::i18n::text("ui-refresh"), "", "F5"));
    rows.push(entry(0, "", "", ""));
    if !locked {
        rows.push(entry(43, crate::i18n::text("ui-rename-panel"), "", ""));
    }
    rows.extend([
        entry(48, crate::i18n::text(if collapsed { "ui-expand-panel" } else { "ui-collapse-panel" }), "", ""),
        check_entry(7, crate::i18n::text("ui-auto-collapse"), auto_hide),
        check_entry(10, crate::i18n::text("ui-lock-panel"), locked),
        check_entry(12, crate::i18n::text("ui-always-on-top"), topmost),
        entry(0, "", "", ""),
    ]);
    let mut create = entry(50, crate::i18n::text("ui-new-group"), "", "");
    create.children = vec![
        entry(1, crate::i18n::text("ui-new-group-panel"), "\u{e710}", ""),
        entry(19, crate::i18n::text("ui-new-folder-panel"), "\u{e8f4}", ""),
    ];
    rows.push(create);
    if !folder.0 {
        let mut children = tab_entries(tab_position, locked);
        if children.len() == 1 {
            rows.push(children.remove(0));
        } else {
            rows.push(Entry { children, ..entry(39, crate::i18n::text("ui-tabs"), "", "") });
        }
    }
    rows.extend([
        entry(18, crate::i18n::text("ui-settings"), "", ""),
        entry(0, "", "", ""),
        entry(11, crate::i18n::text("ui-close-panel"), "", ""),
    ]);
    rows
}

#[test]
fn sort_menu_is_available_when_locked() {
    let rows = pane_entries((false,false),15,false,false,false,false);
    let sort = rows.iter().find(|e|e.id==51).unwrap();
    assert_eq!(sort.children.iter().map(|e|e.id).collect::<Vec<_>>(), vec![60,62,61,63]);
    for (folder,locked) in [(true,true),(false,true)] {
        assert!(pane_entries((folder,false),15,false,locked,false,false).iter().any(|e|e.id==51));
    }
}

pub(super) fn tab_position(model: &super::GroupModel, target: luciddesk_core::PanelId) -> Option<(usize, usize)> {
    model.tabs.iter().position(|(id, _)| *id == target).map(|index| (index, model.tabs.len()))
}

fn tab_entries(position: Option<(usize, usize)>, locked: bool) -> Vec<Entry> {
    let create = entry(40, crate::i18n::text("ui-new-group-tab"), "", "");
    let Some((index, count)) = position.filter(|(index, count)| *count > 1 && index < count) else {
        return vec![create];
    };
    let mut rows = vec![
        create,
        entry(0, "", "", ""),
        entry(46, crate::i18n::text("ui-previous-tab"), "", "Ctrl+Shift+Tab"),
        entry(47, crate::i18n::text("ui-next-tab"), "", "Ctrl+Tab"),
        entry(44, crate::i18n::text("ui-move-left"), "", ""),
        entry(45, crate::i18n::text("ui-move-right"), "", ""),
        entry(49, crate::i18n::text("ui-detach-as-panel"), "", ""),
        entry(0, "", "", ""),
        entry(42, crate::i18n::text("ui-close-tab"), "", "Ctrl+W"),
    ];
    for row in &mut rows {
        row.enabled = match row.id {
            44 => index > 0,
            45 => index + 1 < count,
            49 => !locked,
            _ => row.enabled,
        };
    }
    rows
}

pub(super) fn tab_context_entries(model: &super::GroupModel, topmost: bool, target: luciddesk_core::PanelId) -> Vec<Entry> {
    // Keep every ordinary pane command directly accessible from a tab.
    let position = tab_position(model, target);
    let mut entries = pane_entries_fixed((model.folder.is_some(), model.is_list()),
        model.folder_visible_columns, model.auto_hide, model.locked, topmost, model.collapsed,
        model.fixed_grid, model.free_layout, position);
    let order = if model.folder.is_some() && target == model.active_tab { Some(model.folder_sort) }
        else { model.sort_orders.borrow().get(&target).copied() };
    set_sort_entries(&mut entries, order);
    if target == model.active_tab { set_icon_entries(&mut entries, model.is_list(), model.icon_display); }
    if position.is_none_or(|(_, count)| count <= 1) {
        return entries;
    }
    entries.retain(|row| row.id != 43);
    if target != model.active_tab { entries.retain(|row| !matches!(row.id, 22 | 24)); }
    for row in &mut entries {
        if row.id == 22 {
            // Arrangement commands target the active model, not the clicked tab.
            row.children.retain(|child| !matches!(child.id, 54 | 55));
        } else if row.id == 39 {
            // Direct tab management commands are promoted to the top group.
            row.children.retain(|child| !matches!(child.id, 40 | 42 | 44 | 45 | 49));
            if target != model.active_tab {
                for child in &mut row.children {
                    if matches!(child.id, 46 | 47) {
                        child.trailing = "".into();
                    }
                }
            }
        }
        row.children.dedup_by(|a, b| a.id == 0 && b.id == 0);
        while row.children.first().is_some_and(|child| child.id == 0) {
            row.children.remove(0);
        }
        while row.children.last().is_some_and(|child| child.id == 0) {
            row.children.pop();
        }
    }
    entries.dedup_by(|a, b| a.id == 0 && b.id == 0);
    if entries.first().is_some_and(|row| row.id == 0) { entries.remove(0); }
    let actions = tab_entries(position, model.locked);
    let pick = |id| actions.iter().find(|row| row.id == id).unwrap().clone();
    let mut tab_actions = vec![pick(40)];
    if !model.locked {
        tab_actions.push(entry(43, crate::i18n::text("ui-rename-tab"), "", ""));
    }
    let mut close_tab = pick(42);
    if target != model.active_tab {
        close_tab.trailing = "".into();
    }
    tab_actions.extend([
        pick(44),
        pick(45),
        pick(49),
        close_tab,
        entry(0, "", "", ""),
    ]);
    entries.splice(0..0, tab_actions);
    entries
}

fn sort_entries(order: Option<(u8, bool)>) -> Vec<Entry> {
    [(0, "ui-name"), (2, "ui-modified"), (1, "ui-type"), (3, "ui-size")].into_iter()
        .map(|(column, key)| {
            let direction = order.filter(|(selected, _)| *selected == column);
            let mut row = check_entry(60 + i32::from(column), crate::i18n::text(key), direction.is_some());
            row.trailing_icon_slot = true;
            if let Some((_, descending)) = direction {
                row.trailing = if descending { "\u{e70d}" } else { "\u{e70e}" }.into();
            }
            row
        })
        .collect()
}
fn set_sort_entries(rows: &mut [Entry], order: Option<(u8, bool)>) {
    if let Some(sort) = rows.iter_mut().find(|row| row.id == 51) { sort.children = sort_entries(order); }
}

pub(super) fn column_entries(visible: u8) -> Vec<Entry> {
    [(1, crate::i18n::text("ui-type")), (2, crate::i18n::text("ui-modified")), (3, crate::i18n::text("ui-size"))].into_iter()
        .map(|(column, label)| check_entry(30 + column, label, visible & (1 << column) != 0))
        .collect()
}

#[derive(Clone, Copy)]
pub(crate) enum Anchor {
    Point(POINT),
    Button(RECT),
}

pub(super) fn screen_button(owner: HWND, bounds: luciddesk_core::RectDip, scale: f32) -> Anchor {
    let mut origin = POINT::default();
    unsafe { ClientToScreen(owner, &raw mut origin); }
    Anchor::Button(RECT {
        left: origin.x + (bounds.x * scale).round() as i32,
        top: origin.y + (bounds.y * scale).round() as i32,
        right: origin.x + ((bounds.x + bounds.width) * scale).round() as i32,
        bottom: origin.y + ((bounds.y + bounds.height) * scale).round() as i32,
    })
}

#[derive(Clone, Copy)]
enum Placement<'a> {
    Menu(Anchor),
    Tray(POINT),
    Submenu(Submenu<'a>),
}

fn menu_limits((width, height): (i32, i32), work: RECT, scale: f32) -> RECT {
    let margin = (8.0 * scale).round() as i32;
    let inset_x = margin.min((work.right - work.left - width).max(0) / 2);
    let inset_y = margin.min((work.bottom - work.top - height).max(0) / 2);
    let min_x = work.left + inset_x;
    let min_y = work.top + inset_y;
    RECT { left: min_x, top: min_y,
        right: (work.right - width - inset_x).max(min_x),
        bottom: (work.bottom - height - inset_y).max(min_y) }
}

fn standard_menu_origin(anchor: Anchor, (width, height): (i32, i32), work: RECT, scale: f32) -> (i32, i32) {
    let limits = menu_limits((width, height), work, scale);
    let gap = (SUBMENU_GAP * scale).round() as i32;
    let (left, top_edge, bottom_edge) = match anchor {
        Anchor::Point(point) => (point.x, point.y, point.y),
        Anchor::Button(rect) => (rect.right - width, rect.top, rect.bottom),
    };
    let below = bottom_edge + gap;
    let above = top_edge - gap - height;
    let top = if below > limits.bottom
        && (above >= limits.top || top_edge - work.top > work.bottom - bottom_edge)
    {
        above
    } else {
        below
    };
    (left.clamp(limits.left, limits.right), top.clamp(limits.top, limits.bottom))
}

fn tray_menu_origin(anchor: POINT, (width, height): (i32, i32), work: RECT, scale: f32) -> (i32, i32) {
    let gap = (SUBMENU_GAP * scale).round() as i32;
    let limits = menu_limits((width, height), work, scale);
    let left = anchor.x.clamp(limits.left, limits.right);
    let above = anchor.y - gap - height;
    let top = if above >= limits.top {
        above.clamp(limits.top, limits.bottom)
    } else {
        (anchor.y + gap).clamp(limits.top, limits.bottom)
    };
    (left, top)
}

pub(crate) fn show_entries(
    owner: HWND,
    anchor: Anchor,
    theme: luciddesk_core::PanelTheme,
    backdrop: Backdrop,
    rows: Vec<Entry>,
) -> i32 {
    show_level(
        owner,
        Placement::Menu(anchor),
        theme,
        backdrop,
        rows,
        None,
    )
}

pub(crate) fn show_tray_entries(
    owner: HWND,
    anchor: POINT,
    theme: luciddesk_core::PanelTheme,
    backdrop: Backdrop,
    rows: Vec<Entry>,
) -> i32 {
    show_level(owner, Placement::Tray(anchor), theme, backdrop, rows, None)
}

pub(super) fn show_picker(
    owner: HWND,
    appearance: (luciddesk_core::PanelTheme, Backdrop),
    rows: Vec<Entry>,
    options: super::dropdown::Options,
) -> i32 {
    let anchor = POINT { x: options.anchor.left, y: options.anchor.bottom };
    show_level(
        owner,
        Placement::Menu(Anchor::Point(anchor)),
        appearance.0,
        appearance.1,
        rows,
        Some(options),
    )
}

#[derive(Clone, Copy)]
struct Submenu<'a> {
    parent_row: RECT,
    work: RECT,
    keyboard_window: HWND,
    root_done: &'a Cell<bool>,
    root_button: Option<(HWND, RECT)>,
    initial_focus: bool,
}

fn initial_menu_selection(rows: &[Entry], keyboard_submenu: bool) -> Option<usize> {
    keyboard_submenu.then(|| keyboard_selection(rows, None, VK_HOME)).flatten()
}

fn monitor_work_area(anchor: POINT) -> RECT {
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetMonitorInfoW(MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST), &raw mut monitor); }
    monitor.rcWork
}

fn is_toggle_press(message: &MSG, owner: HWND, button: RECT) -> bool {
    if message.hwnd != owner || !matches!(message.message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
        return false;
    }
    let mut point = POINT {
        x: i32::from((message.lParam as u16).cast_signed()),
        y: i32::from(((message.lParam >> 16) as u16).cast_signed()),
    };
    let translated = unsafe { ClientToScreen(owner, &raw mut point) != 0 };
    translated && (button.left..button.right).contains(&point.x)
        && (button.top..button.bottom).contains(&point.y)
}

fn show_level(
    owner: HWND, placement: Placement<'_>,
    theme: luciddesk_core::PanelTheme, backdrop: Backdrop, rows: Vec<Entry>,
    picker_options: Option<super::dropdown::Options>,
) -> i32 {
    let submenu = match placement { Placement::Submenu(child) => Some(child), _ => None };
    let root_button = match placement {
        Placement::Menu(Anchor::Button(bounds)) => Some((owner, bounds)),
        Placement::Submenu(child) => child.root_button,
        _ => None,
    };
    let parent_row = submenu.as_ref().map(|child| child.parent_row);
    let accepts_text = picker_options.is_some();
    let dark = super::theme::is_dark(theme);
    let backdrop = default_material(backdrop, dark);
    let scale = unsafe { GetDpiForWindow(owner) }.max(96) as f32 / 96.0;
    let downlevel = super::composition::downlevel_transient_windows();
    let animate = luciddesk_window::controls::motion::animations_enabled();
    let renderer = if picker_options.is_none() {
        let Ok(renderer) = Renderer::new() else { return 0; };
        Some(renderer)
    } else { None };
    let work = match placement {
        Placement::Menu(Anchor::Point(point)) | Placement::Tray(point) => monitor_work_area(point),
        Placement::Menu(Anchor::Button(bounds)) => monitor_work_area(POINT {
            x: bounds.left + (bounds.right - bounds.left) / 2,
            y: bounds.top + (bounds.bottom - bounds.top) / 2,
        }),
        Placement::Submenu(child) => child.work,
    };
    let picker_anchor = picker_options.as_ref().map(|options| options.anchor);
    let mut picker = if let Some(options) = picker_options {
        let Ok(popup) = super::dropdown::Popup::new(&rows, options, work, scale) else { return 0; };
        Some(popup)
    } else { None };
    let (left, top, width, height) = if let Some(picker) = &picker {
        let r = picker.bounds;
        (r.left, r.top, r.right - r.left, r.bottom - r.top)
    } else {
        let width = (renderer.as_ref().unwrap().menu_width(&rows) * scale).round() as i32;
        let height = ((row_top(&rows, rows.len()) + 4.0) * scale).round() as i32;
        let (left, top) = match placement {
            Placement::Tray(point) => tray_menu_origin(point, (width, height), work, scale),
            Placement::Menu(anchor) => standard_menu_origin(anchor, (width, height), work, scale),
            Placement::Submenu(child) => {
                let limits = menu_limits((width, height), work, scale);
                (submenu_left(child.parent_row, width, work, scale),
                    (child.parent_row.top - (4.0 * scale).round() as i32).clamp(limits.top, limits.bottom))
            }
        };
        (left, top, width, height)
    };
    let done = Rc::new(Cell::new(false));
    let command = Rc::new(Cell::new(0));
    let done_handler = Rc::clone(&done);
    let command_handler = Rc::clone(&command);
    let child_active = Rc::new(Cell::new(false));
    let child_active_handler = Rc::clone(&child_active);
    let pending = Rc::new(Cell::new(None));
    let pending_handler = Rc::clone(&pending);
    let child_rows = if picker.is_none() { rows.clone() } else { Vec::new() };
    let mut surface: Option<Surface> = None;
    let mut flyout_shape = super::window::WindowShape::default();
    let first_frame = Rc::new(RefCell::new(None::<FirstFrame>));
    let pending_frame = Rc::clone(&first_frame);
    let mut prepare_first_frame = downlevel;
    let mut selected = picker
        .as_ref()
        .and_then(|popup| popup.model.focus)
        .or_else(|| initial_menu_selection(&rows, submenu.is_some_and(|child| child.initial_focus)));
    let mut pointer_selected = false;
    let mut tracking_pointer = false;
    let mut submenu_hover: Option<SubmenuHover> = None;
    let mut next_submenu_timer = FIRST_FRAME_TIMER + 1;
    let mut down: Option<usize> = None;
    let mut picker_drag = None;
    let mut pointer = POINT::default();
    unsafe { GetCursorPos(&raw mut pointer); }
    let mut opacity = if animate { 0.0f32 } else { 1.0 };
    let mut fade = ScalarMotion::settled(opacity);
    let mut dismissing = false;
    let mut hover_motion: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let mut motion = PointerMotion::default();
            if selected == Some(i) {
                let _ = motion.frame(true, false, Instant::now(), false);
            }
            motion
        })
        .collect();
    let mut highlights = vec![0.0; rows.len()];
    let mut hover_timer_running = false;
    let window = HiddenWindow::create(crate::i18n::text("ui-group-menu"), (width, height),
        WS_POPUP, WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        owner, move |hwnd, message, wparam, lparam| {
            if message == POPUP_OPACITY {
                if wparam == 0 {
                    cancel_submenu_hover(hwnd, &mut submenu_hover);
                    dismissing = true;
                    return Some(opacity.to_bits() as isize);
                }
                let applied = surface.as_mut().is_some_and(|surface| {
                    surface.opacity(f32::from_bits(wparam as u32)).is_ok()
                });
                if applied {
                    opacity = f32::from_bits(wparam as u32);
                }
                return Some(isize::from(applied));
            }
            if dismissing {
                return match message {
                    WM_NCHITTEST => Some(HTTRANSPARENT as isize),
                    WM_ERASEBKGND | WM_NCCALCSIZE | WM_CLOSE | WM_DESTROY => Some(0),
                    _ => None,
                };
            }
            let mut activate = None;
            match message {
                WM_SETTINGCHANGE | WM_THEMECHANGED | WM_POWERBROADCAST | super::composition::SYSTEM_EFFECTS_CHANGED => {
                    if message == WM_SETTINGCHANGE {
                        luciddesk_window::controls::motion::refresh_animations_enabled();
                    }
                    if let Some(surface) = &surface { surface.effects_changed(); }
                    unsafe { InvalidateRect(hwnd, std::ptr::null(), 0); }
                    return Some(isize::from(message == WM_POWERBROADCAST));
                }
                WM_ERASEBKGND | WM_NCCALCSIZE => return Some(0),
                WM_MOUSEACTIVATE if parent_row.is_some() => return Some(MA_NOACTIVATE as isize),
                WM_DESTROY | WM_CLOSE => {
                    done_handler.set(true);
                    return Some(0);
                }
                WM_ACTIVATE if wparam & 0xffff == WA_INACTIVE as usize => {
                    if parent_row.is_none() { done_handler.set(true); }
                    return Some(0);
                }
                WM_PAINT => {
                    unsafe {
                        let mut paint = PAINTSTRUCT::default();
                        BeginPaint(hwnd, &raw mut paint);
                        EndPaint(hwnd, &raw const paint);
                    }
                    let result = (|| -> windows::core::Result<()> {
                        if surface.is_none() {
                            let hwnd = windows::Win32::Foundation::HWND(hwnd);
                            let mut value = Surface::new_flyout(hwnd, opacity)?;
                            value.theme(hwnd, dark);
                            surface = Some(value);
                        }
                        let value = surface.as_mut().unwrap();
                        value.material(windows::Win32::Foundation::HWND(hwnd), backdrop)?;
                        let Some(target) = value.try_begin_frame(width as u32, height as u32)?
                        else {
                            return Ok(());
                        };
                        flyout_shape.update(
                            hwnd,
                            width,
                            height,
                            value.fallback_corner_radius(CORNER_RADIUS),
                            scale,
                        );
                        let now = Instant::now();
                        let mut hovering = false;
                        let visible = picker.as_ref().map_or(0..rows.len(), |popup| popup.model.range());
                        for i in visible {
                            let (value, moving) = hover_motion[i].frame(
                                selected == Some(i),
                                false,
                                now,
                                animate,
                            );
                            hovering |= moving;
                            highlights[i] = value;
                        }
                        if hovering != hover_timer_running {
                            unsafe {
                                hover_timer_running =
                                    hovering && SetTimer(hwnd, 2, USER_TIMER_MINIMUM, None) != 0;
                                if !hover_timer_running {
                                    KillTimer(hwnd, 2);
                                }
                            }
                        }
                        let clipped = value.has_composition_clip();
                        if let Some(picker) = &mut picker {
                            picker.paint(&target, scale, &highlights, value.native, dark, clipped)?;
                        } else { renderer.as_ref().unwrap().paint_flyout(
                            &target,
                            width as u32,
                            height as u32,
                            scale,
                            &rows,
                            &highlights,
                            value.native,
                            dark,
                            clipped,
                        )?; }
                        if !value.end_frame()? {
                            return Ok(());
                        }
                        if prepare_first_frame {
                            prepare_first_frame = false;
                            *pending_frame.borrow_mut() = value.commit_ready().ok().map(FirstFrame::new);
                        }
                        Ok(())
                    })();
                    if result.is_err() {
                        done_handler.set(true);
                    }
                    return Some(0);
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                    let x = f32::from((lparam as u16).cast_signed()) / scale;
                    let y = f32::from(((lparam >> 16) as u16).cast_signed()) / scale;
                    if message == WM_MOUSEMOVE && !tracking_pointer {
                        let mut tracking = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0,
                        };
                        tracking_pointer = unsafe { TrackMouseEvent(&raw mut tracking) } != 0;
                    }
                    if picker.is_some() && message == WM_MOUSEMOVE {
                        let current = POINT { x: left + (x * scale).round() as i32, y: top + (y * scale).round() as i32 };
                        if current.x == pointer.x && current.y == pointer.y { return Some(0); }
                        pointer = current;
                    }
                    if let Some(popup) = &mut picker {
                        if picker_drag.is_some() || (message == WM_LBUTTONDOWN && x >= width as f32 / scale - 10.0 && rows.len() > popup.model.visible) {
                            if message == WM_LBUTTONDOWN {
                                let (top, thumb) = popup.model.scrollbar(height as f32 / scale).unwrap();
                                picker_drag = Some(if y >= top && y <= top + thumb { y - top } else { thumb / 2.0 });
                                unsafe { SetCapture(hwnd); }
                            }
                            popup.model.drag_scrollbar(y, picker_drag.unwrap(), height as f32 / scale);
                            popup.hide_tip();
                            down = None; selected = None; popup.model.focus = None;
                            if message == WM_LBUTTONUP { picker_drag = None; unsafe { ReleaseCapture(); } }
                            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0); }
                            return Some(0);
                        }
                    }
                    let hit = if let Some(popup) = &picker {
                        popup.model.hit(x, y, width as f32 / scale)
                    } else {
                        pointer_row(&rows, width as f32 / scale, x, y)
                    };
                    if let Some(popup) = &mut picker {
                        popup.model.focus = hit;
                        if message == WM_MOUSEMOVE { popup.hover_tip(hwnd, &rows, hit, scale); }
                    }
                    if selected != hit || !pointer_selected && message == WM_MOUSEMOVE {
                        selected = hit;
                        cancel_submenu_hover(hwnd, &mut submenu_hover);
                        unsafe {
                            if message == WM_MOUSEMOVE
                                && let Some(row) = hit.filter(|&i| !rows[i].children.is_empty())
                            {
                                // A previous row's timer message may already be in the queue.
                                let timer = next_submenu_timer;
                                next_submenu_timer += 1;
                                if SetTimer(hwnd, timer, SUBMENU_DELAY_MS, None) != 0 {
                                    submenu_hover = Some(SubmenuHover { row, timer });
                                }
                            }
                            InvalidateRect(hwnd, std::ptr::null(), 0);
                        }
                    }
                    pointer_selected = true;
                    if message == WM_LBUTTONDOWN {
                        cancel_submenu_hover(hwnd, &mut submenu_hover);
                        down = hit;
                    }
                    if message == WM_LBUTTONUP && down.take() == hit {
                        cancel_submenu_hover(hwnd, &mut submenu_hover);
                        activate = hit;
                    }
                }
                WM_MOUSEWHEEL if picker.is_some() => {
                    let popup = picker.as_mut().unwrap();
                    if popup.model.wheel(i32::from(((wparam >> 16) as u16).cast_signed())) {
                        popup.hide_tip(); down = None; selected = None; popup.model.focus = None;
                        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0); }
                    }
                }
                WM_CAPTURECHANGED if picker.is_some() => { picker_drag = None; down = None; }
                windows_sys::Win32::UI::Controls::WM_MOUSELEAVE => {
                    tracking_pointer = false;
                    cancel_submenu_hover(hwnd, &mut submenu_hover);
                    down = None;
                    if let Some(popup) = &mut picker {
                        popup.hide_tip();
                        selected = None;
                        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0); }
                    } else if pointer_selected && !child_active_handler.get() {
                        pointer_selected = false;
                        if selected.take().is_some() {
                            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0); }
                        }
                    }
                }
                WM_CHAR if picker.is_some() => {
                    let popup = picker.as_mut().unwrap();
                    if let Some(ch) = char::from_u32(wparam as u32) {
                        popup.model.type_char(ch, Instant::now());
                        selected = popup.model.focus;
                        popup.hide_tip();
                        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0); }
                    }
                }
                WM_SYSKEYDOWN if picker.is_some() && matches!(wparam as u16, VK_UP | VK_DOWN) => { done_handler.set(true); }
                WM_KEYDOWN if picker.is_some() => {
                    let popup = picker.as_mut().unwrap();
                    popup.hide_tip();
                    let page = i32::try_from(popup.model.visible.saturating_sub(1).max(1)).unwrap_or(1);
                    match wparam as u16 {
                        VK_ESCAPE | VK_F4 => done_handler.set(true),
                        VK_TAB => {
                            done_handler.set(true);
                            unsafe { PostMessageW(owner, WM_KEYDOWN, wparam, lparam); }
                        }
                        VK_RETURN | VK_SPACE => activate = selected,
                        VK_UP => popup.model.step(-1),
                        VK_DOWN => popup.model.step(1),
                        VK_HOME => popup.model.edge(false),
                        VK_END => popup.model.edge(true),
                        VK_PRIOR => popup.model.step(-page),
                        VK_NEXT => popup.model.step(page),
                        _ => {}
                    }
                    selected = popup.model.focus;
                    unsafe { InvalidateRect(hwnd, std::ptr::null(), 0); }
                }
                WM_KEYDOWN => {
                    let key = wparam as u16;
                    cancel_submenu_hover(hwnd, &mut submenu_hover);
                    if closes_menu(key, parent_row.is_some()) {
                        done_handler.set(true);
                    } else if matches!(key, VK_RETURN | VK_SPACE | VK_RIGHT) {
                        pointer_selected = false;
                        activate = selected;
                    } else if matches!(key, VK_UP | VK_DOWN | VK_HOME | VK_END) {
                        pointer_selected = false;
                        selected = keyboard_selection(&rows, selected, key);
                        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0); }
                    }
                }
                WM_TIMER if wparam == 2 => unsafe {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                },
                WM_TIMER if wparam == 1 => {
                    // The opening timer is armed only after the popup is shown.
                    let (next, playing) = fade.retarget(
                        1.0, Instant::now(), luciddesk_window::controls::motion::animations_enabled(),
                        super::animation::MENU_DURATION,
                    );
                    opacity = next;
                    let failed = surface.as_ref().is_some_and(|surface| surface.opacity(opacity).is_err());
                    if failed {
                        done_handler.set(true);
                    }
                    if !playing || failed {
                        unsafe { KillTimer(hwnd, 1); }
                    }
                }
                WM_TIMER => {
                    let Some(hover) = submenu_hover.filter(|hover| hover.timer == wparam) else {
                        return None;
                    };
                    cancel_submenu_hover(hwnd, &mut submenu_hover);
                    unsafe {
                        let mut cursor = POINT::default();
                        if GetCursorPos(&raw mut cursor) != 0 && WindowFromPoint(cursor) == hwnd
                            && ScreenToClient(hwnd, &raw mut cursor) != 0
                        {
                            let hit = pointer_row(&rows, width as f32 / scale,
                                cursor.x as f32 / scale, cursor.y as f32 / scale);
                            activate = hover.target(&rows, selected, hit);
                        }
                    }
                }
                _ => return None,
            }
            if let Some(index) = activate.filter(|&index| rows[index].enabled) {
                if rows[index].children.is_empty() {
                    if message != WM_KEYDOWN || wparam as u16 != VK_RIGHT {
                        command_handler.set(rows[index].id);
                        done_handler.set(true);
                    }
                } else if !child_active_handler.get() {
                    pending_handler.set(Some((index, message == WM_KEYDOWN)));
                }
            }

            Some(0)
        });
    let Ok(window) = window else {
        return 0;
    };
    let hwnd = window.hwnd().cast();
    let keyboard_window = submenu.as_ref().map_or(hwnd, |child| child.keyboard_window);
    let root_done = submenu.as_ref().map_or(done.as_ref(), |child| child.root_done);
    let mut message_loop_available = true;
    unsafe {
        if submenu.is_none() {
            crate::window_visibility::prepare_canvas(hwnd);
        } else {
            windows_sys::Win32::UI::Input::Ime::ImmAssociateContextEx(hwnd, std::ptr::null_mut(), 0);
        }
        // Pickers support type-ahead, including composed characters. Ordinary
        // command menus have no text input and do not need an IME context.
        if accepts_text {
            windows_sys::Win32::UI::Input::Ime::ImmAssociateContextEx(hwnd, std::ptr::null_mut(),
                windows_sys::Win32::UI::Input::Ime::IACE_DEFAULT);
        }
        // Prepare the complete first frame while the popup is still hidden.
        // Neither the content target nor the material starts at full opacity.
        SetWindowPos(hwnd, HWND_TOPMOST, left, top, width, height, SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        if done.get() {
            return 0;
        }
        let waiting = first_frame.borrow().is_some()
            && SetTimer(hwnd, FIRST_FRAME_TIMER, USER_TIMER_MINIMUM, None) != 0;
        let mut shown = false;
        let mut message = MSG::default();
        while !done.get() && !root_done.get() {
            if !shown && (!waiting || first_frame.borrow().as_ref().is_none_or(FirstFrame::ready)) {
                shown = true;
                KillTimer(hwnd, FIRST_FRAME_TIMER);
                // Keep the entire menu tree on the root's foreground HWND.
                SetWindowPos(hwnd, HWND_TOPMOST, left, top, width, height,
                    SWP_SHOWWINDOW | SWP_NOOWNERZORDER | SWP_NOACTIVATE);
                InvalidateRect(hwnd, std::ptr::null(), 0);
                if submenu.is_none() {
                    SetForegroundWindow(hwnd);
                    SetFocus(hwnd);
                }
                if animate && SetTimer(hwnd, 1, USER_TIMER_MINIMUM, None) == 0 {
                    SendMessageW(hwnd, POPUP_OPACITY, 1.0f32.to_bits() as usize, 0);
                }
            }
            let status = GetMessageW(&raw mut message, std::ptr::null_mut(), 0, 0);
            if status <= 0 {
                message_loop_available = false;
                if status == 0 {
                    PostQuitMessage(i32::try_from(message.wParam).unwrap_or_default());
                }
                break;
            }
            if let Some((owner, button)) = root_button
                && is_toggle_press(&message, owner, button)
            {
                // Check this before dispatch in every level so the owner cannot reopen the menu.
                root_done.set(true);
                break;
            }
            if let Some(row) = parent_row {
                if message.hwnd == owner && message.message == WM_MOUSEMOVE {
                    let mut point = POINT {
                        x: i32::from((message.lParam as u16).cast_signed()),
                        y: i32::from(((message.lParam >> 16) as u16).cast_signed()),
                    };
                    ClientToScreen(owner, &raw mut point);
                    if point.x < row.left || point.x >= row.right || point.y < row.top || point.y >= row.bottom {
                        DispatchMessageW(&raw const message);
                        break;
                    }
                }
            }
            if let Some(anchor) = picker_anchor {
                if message.hwnd == owner && message.message == WM_MOUSEWHEEL {
                    PostMessageW(owner, message.message, message.wParam, message.lParam);
                    break;
                }
                if matches!(message.message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) && message.hwnd != hwnd {
                    let mut point = POINT { x: i32::from((message.lParam as u16).cast_signed()), y: i32::from(((message.lParam >> 16) as u16).cast_signed()) };
                    ClientToScreen(message.hwnd, &raw mut point);
                    if point.x >= anchor.left && point.x < anchor.right && point.y >= anchor.top && point.y < anchor.bottom { break; }
                }
            }
            if submenu.is_some() && message.hwnd == keyboard_window && message.message == WM_KEYDOWN {
                message.hwnd = hwnd;
            }
            TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
            if !done.get() && !root_done.get() && let Some((index, initial_focus)) = pending.take() {
                child_active.set(true);
                let row = RECT { left, right: left + width,
                    top: top + (row_top(&child_rows, index) * scale).round() as i32,
                    bottom: top + ((row_top(&child_rows, index) + ROW_HEIGHT) * scale).round() as i32 };
                let child = Submenu {
                    parent_row: row, work, keyboard_window, root_done, root_button, initial_focus,
                };
                let result = show_level(hwnd, Placement::Submenu(child), theme, backdrop,
                    child_rows[index].children.clone(), None);
                child_active.set(false);
                if result != 0 { command.set(result); done.set(true); }
            }
        }
        KillTimer(hwnd, 1);
        KillTimer(hwnd, 2);
        KillTimer(hwnd, FIRST_FRAME_TIMER);
        if submenu.is_none() && message_loop_available && GetForegroundWindow() == hwnd
            && IsWindow(owner) != 0
        {
            // A selected root command belongs to the owner. Destroying the
            // active flyout first can activate an unrelated application.
            SetForegroundWindow(owner);
            SetFocus(owner);
        }
    }
    if animate && submenu.is_none() && message_loop_available
        && unsafe { IsWindow(owner) != 0 && IsWindowVisible(hwnd) != 0 }
    {
        dismiss_popup(window);
        return command.get();
    }
    drop(window);
    debug_assert_eq!(Rc::strong_count(&done), 1, "menu callback was not released");
    command.get()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::{ProcessStatus::*, Threading::*};

    #[test]
    fn dismissed_popup_releases_input_and_drops_after_its_fade() {
        let _sta = crate::pane::test_support::apartment();
        let updates = Rc::new(Cell::new(0));
        let samples = Rc::clone(&updates);
        let window = HiddenWindow::create("Picker dismissal test", (100, 100), WS_POPUP,
            WS_EX_NOACTIVATE, std::ptr::null_mut(), move |_, message, opacity, _| match message {
                POPUP_OPACITY if opacity == 0 => Some(1.0f32.to_bits() as isize),
                POPUP_OPACITY => {
                    assert!(f32::from_bits(opacity as u32) <= 1.0);
                    samples.set(samples.get() + 1);
                    Some(1)
                }
                WM_DESTROY => Some(0),
                _ => None,
            }).unwrap();
        let hwnd = window.hwnd().cast();
        dismiss_popup(window);
        assert_ne!(unsafe { IsWindow(hwnd) }, 0);
        assert_eq!(unsafe { IsWindowEnabled(hwnd) }, 0);
        let deadline = Instant::now() + Duration::from_secs(2);
        while unsafe { IsWindow(hwnd) } != 0 && Instant::now() < deadline {
            let mut message = MSG::default();
            unsafe {
                while PeekMessageW(&raw mut message, std::ptr::null_mut(), WM_TIMER, WM_TIMER, PM_REMOVE) != 0 {
                    DispatchMessageW(&raw const message);
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        assert_eq!(Rc::strong_count(&updates), 1);
    }

    fn tab_commands(rows: &[Entry]) -> Vec<(i32, bool)> {
        let mut commands = Vec::new();
        for row in rows {
            if matches!(row.id, 40 | 42 | 44..=47 | 49) {
                commands.push((row.id, row.enabled));
            }
            commands.extend(tab_commands(&row.children));
        }
        commands.sort();
        commands
    }

    fn assert_clean_separators(rows: &[Entry]) {
        assert!(rows.first().is_none_or(|row| row.id != 0));
        assert!(rows.last().is_none_or(|row| row.id != 0));
        assert!(!rows.windows(2).any(|pair| pair[0].id == 0 && pair[1].id == 0));
        for row in rows { assert_clean_separators(&row.children); }
    }

    #[test]
    fn tab_menus_follow_count_target_position_and_lock_state() {
        use luciddesk_core::PanelId;
        for count in [0, 1, 2, 3] {
            for index in 0..count.max(1) {
                for locked in [false, true] {
                    let mut model = super::super::tests::test_model("Tabs");
                    model.tabs = (0..count).map(|i| (PanelId::new(i + 1), format!("Tab {i}"))).collect();
                    model.active_tab = PanelId::new(1);
                    model.locked = locked;
                    let target = PanelId::new(index + 1);
                    let position = tab_position(&model, target);
                    let pane = pane_entries_fixed((false, false), 15, false, locked, false, false, false, false, position);
                    let context = tab_context_entries(&model, false, target);
                    assert_eq!(tab_commands(&pane), tab_commands(&context));
                    for rows in [&pane, &context] {
                        assert_clean_separators(rows);
                        let commands = tab_commands(rows);
                        if count <= 1 {
                            assert_eq!(commands, vec![(40, true)]);
                            assert!(!rows.iter().any(|row| row.id == 39));
                            assert!(rows.iter().any(|row| row.id == 40));
                        } else {
                            assert_eq!(commands, vec![
                                (40, true), (42, true),
                                (44, index > 0),
                                (45, index + 1 < count),
                                (46, true), (47, true), (49, !locked),
                            ]);
                            assert!(rows.iter().any(|row| row.id == 39));
                        }
                    }
                    if count > 1 {
                        let top_group: Vec<i32> = context.iter().take_while(|row| row.id != 0).map(|row| row.id).collect();
                        let expected_top = if locked { vec![40, 44, 45, 49, 42] } else { vec![40, 43, 44, 45, 49, 42] };
                        assert_eq!(top_group, expected_top);
                        let close_row = context.iter().find(|row| row.id == 42).unwrap();
                        let tabs_sub = context.iter().find(|row| row.id == 39).unwrap();
                        let active = target == model.active_tab;
                        assert_eq!(!close_row.trailing.is_empty(), active);
                        for id in [46, 47] {
                            assert_eq!(
                                !tabs_sub.children.iter().find(|row| row.id == id).unwrap().trailing.is_empty(),
                                active
                            );
                        }
                        assert_eq!(super::super::tabs::adjacent_from(&model, target, 1),
                            Some(PanelId::new((index + 1) % count + 1)));
                        assert_eq!(super::super::tabs::adjacent_from(&model, target, -1),
                            Some(PanelId::new((index + count - 1) % count + 1)));
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "Requires an operator to select commands in real menus"]
    fn tab_menus_interactive_validation() {
        let _sta = crate::pane::test_support::apartment();
        let ready = Rc::new(Cell::new(false));
        let ready_handler = ready.clone();
        let owner = windows_window::Window::new("Tab menu validation - press Enter")
            .style(WS_OVERLAPPEDWINDOW)
            .size(320, 240)
            .on_message(move |_, msg, key, _| {
                if msg == WM_KEYDOWN && key == VK_RETURN as usize {
                    ready_handler.set(true);
                    return Some(0);
                }
                (msg == WM_DESTROY).then_some(0)
            })
            .create().unwrap();
        unsafe { ShowWindow(owner.hwnd().cast(), SW_SHOWNOACTIVATE); }
        let started = Instant::now();
        while !ready.get() && started.elapsed().as_secs() < 180 {
            unsafe {
                let mut message = MSG::default();
                while PeekMessageW(&raw mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(ready.get(), "operator must activate the fixture and press Enter");
        assert_eq!(unsafe { GetForegroundWindow() }, owner.hwnd().cast());
        // Select New tab; Move right; Move left; Next tab, in that order.
        // The final locked menu must keep structural commands disabled.
        for (count, index, locked, context, expected) in [
            (1, 0, false, false, 40),
            (3, 0, false, false, 45),
            (3, 2, false, true, 44),
            (3, 1, true, true, 47),
        ] {
            let mut model = super::super::tests::test_model("Tabs");
            model.tabs = (0..count).map(|i| (luciddesk_core::PanelId::new(i + 1), format!("Tab {i}"))).collect();
            model.active_tab = luciddesk_core::PanelId::new(1);
            model.locked = locked;
            let target = luciddesk_core::PanelId::new(index + 1);
            let rows = if context {
                tab_context_entries(&model, false, target)
            } else {
                pane_entries_fixed((false, false), 15, false, locked, false, false,
                    false, false, tab_position(&model, target))
            };
            println!("count={count} target={index} locked={locked} context={context} expected={expected}");
            let actual = show_entries(owner.hwnd().cast(), Anchor::Point(POINT { x: 100, y: 100 }),
                luciddesk_core::PanelTheme::Dark, Backdrop::Acrylic, rows);
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn pane_actions_follow_state_and_keep_exit_in_tray() {
        let open = pane_entries((false, false), 7, false, false, false, false);
        let locked = pane_entries((false, false), 7, true, true, true, true);
        assert!(open.iter().any(|row| row.id == 9));
        assert!(open.iter().any(|row| row.id == 43));
        assert!(!locked.iter().any(|row| row.id == 43));
        assert_eq!(open.iter().find(|row| row.id == 48).unwrap().label,
            crate::i18n::text("ui-collapse-panel"));
        assert_eq!(locked.iter().find(|row| row.id == 48).unwrap().label,
            crate::i18n::text("ui-expand-panel"));
        for (rows, enabled) in [(&open, false), (&locked, true)] {
            assert!(!rows.iter().any(|row| row.id == 4));
            assert_eq!(rows.last().unwrap().id, 11);
            assert_eq!(rows[rows.len() - 2].id, 0);
            let collapse = rows.iter().position(|row| row.id == 48).unwrap();
            assert_eq!(rows[collapse + 1..collapse + 4].iter().map(|row| row.id).collect::<Vec<_>>(), [7, 10, 12]);
            for id in [7, 10, 12] {
                assert_eq!(!rows.iter().find(|row| row.id == id).unwrap().icon.is_empty(), enabled);
            }
            assert_clean_separators(rows);
        }
    }

    #[test]
    fn folder_menus_exclude_tabs_and_ordinary_tabs_exclude_folders() {
        assert!(!pane_entries((true, false), 7, false, false, false, false).iter().any(|r| r.id == 39));
        assert!(pane_entries((false, false), 7, false, false, false, false).iter().any(|r| r.id == 40));
        assert!(!tab_entries(Some((0, 2)), false).iter().any(|r| r.id == 41));
    }

    #[test]
    #[ignore = "Opens nested menus on the interactive desktop"]
    fn columns_submenu_opens_on_hover_and_keyboard() {
        struct CursorRestore(POINT);
        impl Drop for CursorRestore {
            fn drop(&mut self) {
                unsafe { SetCursorPos(self.0.x, self.0.y); }
            }
        }
        fn move_pointer(hwnd: HWND, x: i32, y: i32) {
            let mut screen = POINT { x, y };
            unsafe {
                ClientToScreen(hwnd, &raw mut screen);
                SetCursorPos(screen.x, screen.y);
                // Setting the same point twice need not produce another mouse message.
                PostMessageW(hwnd, WM_MOUSEMOVE, 0,
                    ((y as u16 as u32) << 16 | x as u16 as u32) as i32 as isize);
            }
        }
        unsafe fn owned_popup(owner: HWND) -> HWND {
            unsafe extern "system" fn visit(hwnd: HWND, data: isize) -> i32 {
                unsafe {
                    let pair = &mut *(data as *mut (HWND, HWND));
                    let mut title = [0u16; 64];
                    let length = GetWindowTextW(hwnd, title.as_mut_ptr(), 64);
                    if GetWindow(hwnd, GW_OWNER) == pair.0
                        && String::from_utf16_lossy(&title[..length as usize]) == crate::i18n::text("ui-group-menu") {
                        pair.1 = hwnd;
                    }
                }
                1
            }
            let mut pair = (owner, std::ptr::null_mut());
            unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(visit), (&raw mut pair) as isize); }
            pair.1
        }
        let _sta = crate::pane::test_support::apartment();
        let mut cursor = POINT::default();
        assert_ne!(unsafe { GetCursorPos(&raw mut cursor) }, 0);
        let _restore_cursor = CursorRestore(cursor);
        for (keyboard, switch_on_hover) in [(false, false), (true, false), (false, true)] {
            let stage = Rc::new(Cell::new(0));
            let observed = Rc::clone(&stage);
            let root_window: Cell<HWND> = Cell::new(std::ptr::null_mut());
            let mut first_submenu = std::ptr::null_mut();
            let mut ticks = 0;
            let owner = windows_window::Window::new("Submenu fixture")
                .style(WS_POPUP).size(100, 100)
                .on_message(move |raw, msg, _, _| {
                    if msg == WM_DESTROY { return Some(0); }
                    if msg != WM_TIMER { return None; }
                    unsafe {
                        ticks += 1;
                        if root_window.get().is_null() {
                            root_window.set(owned_popup(raw.cast()));
                        }
                        let root = root_window.get();
                        let child = owned_popup(root);
                        let popup = if child.is_null() { root } else { child };
                        let step = observed.get();
                        if ticks > 20 {
                            PostMessageW(popup, WM_CLOSE, 0, 0);
                            PostMessageW(root, WM_CLOSE, 0, 0);
                            return Some(0);
                        }
                        if step == 0 && !root.is_null() {
                            if keyboard {
                                PostMessageW(root, WM_KEYDOWN, VK_DOWN as usize, 0);
                                PostMessageW(root, WM_KEYDOWN, VK_RIGHT as usize, 0);
                            } else {
                                let scale = GetDpiForWindow(root).max(96) as f32 / 96.0;
                                let p = (16.0 * scale) as i32;
                                move_pointer(root, p, p);
                            }
                            observed.set(1);
                        } else if step == 1 && popup != root {
                            assert!(IsWindowVisible(root) != 0);
                            assert_eq!(GetFocus(), root, "opening a submenu must preserve root focus");
                            first_submenu = popup;
                            if switch_on_hover {
                                let scale = GetDpiForWindow(root).max(96) as f32 / 96.0;
                                let x = (16.0 * scale) as i32;
                                let y = ((16.0 + ROW_HEIGHT) * scale) as i32;
                                move_pointer(root, x, y);
                            } else {
                                PostMessageW(root, WM_KEYDOWN, VK_LEFT as usize, 0);
                            }
                            observed.set(2);
                        } else if step == 2 && switch_on_hover && popup != root && popup != first_submenu {
                            assert_eq!(GetFocus(), root, "switching submenus must preserve root focus");
                            assert_eq!(IsWindow(first_submenu), 0, "the old submenu must be destroyed before switching");
                            PostMessageW(root, WM_KEYDOWN, VK_DOWN as usize, 0);
                            PostMessageW(root, WM_KEYDOWN, VK_RETURN as usize, 0);
                            observed.set(4);
                        } else if step == 2 && !switch_on_hover && popup == root {
                            PostMessageW(root, WM_KEYDOWN, VK_RIGHT as usize, 0);
                            observed.set(3);
                        } else if step == 3 && popup != root {
                            PostMessageW(root, WM_KEYDOWN, VK_DOWN as usize, 0);
                            PostMessageW(root, WM_KEYDOWN, VK_RETURN as usize, 0);
                            observed.set(4);
                        }
                    }
                    Some(0)
                }).create().unwrap();
            let hwnd = owner.hwnd().cast();
            let mut parent = entry(24, "显示列", "", "");
            parent.children = column_entries(15);
            let mut other = entry(90, "Other submenu", "", "");
            other.children.push(entry(91, "Choose this", "", ""));
            unsafe { SetTimer(hwnd, 99, 250, None); }
            let result = show_entries(hwnd, Anchor::Point(POINT { x: 100, y: 100 }),
                luciddesk_core::PanelTheme::Dark, Backdrop::Acrylic, vec![parent, other]);
            unsafe { KillTimer(hwnd, 99); }
            assert_eq!(stage.get(), 4);
            assert_eq!(result, if switch_on_hover { 91 } else { 31 });
        }
    }

    #[test]
    #[ignore = "Opens a real menu; run in an interactive desktop session"]
    fn owner_menu_button_dismisses_without_rearming() {
        let _sta = crate::pane::test_support::apartment();
        let clicks = Rc::new(Cell::new(0));
        let pulses = Rc::new(Cell::new(0));
        let topmost = Rc::new(Cell::new(false));
        let observed_topmost = Rc::clone(&topmost);
        let observed_clicks = Rc::clone(&clicks);
        let observed_pulses = Rc::clone(&pulses);
        let owner = windows_window::Window::new("Menu toggle fixture")
            .style(WS_POPUP)
            .size(320, 240)
            .on_message(move |raw, msg, _, _| {
                let hwnd = raw.cast();
                match msg {
                    WM_DESTROY => Some(0),
                    WM_LBUTTONDOWN => {
                        observed_clicks.set(observed_clicks.get() + 1);
                        Some(0)
                    }
                    WM_TIMER => {
                        observed_pulses.set(observed_pulses.get() + 1);
                        unsafe {
                            if observed_pulses.get() == 1 {
                                let popup =
                                    FindWindowW(std::ptr::null(), windows_sys::w!("面板菜单"));
                                observed_topmost.set(
                                    !popup.is_null()
                                        && GetWindow(popup, GW_OWNER) == hwnd
                                        && GetWindowLongW(popup, GWL_EXSTYLE) as u32
                                            & WS_EX_TOPMOST
                                            != 0,
                                );
                                let mut bounds = RECT::default();
                                GetClientRect(hwnd, &raw mut bounds);
                                let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
                                let x = ((super::super::layout::header_button_x(
                                    bounds.right as f32 / scale,
                                    1,
                                ) + 14.0)
                                    * scale) as isize;
                                let point = (((19.0 * scale) as isize) << 16) | x;
                                PostMessageW(hwnd, WM_LBUTTONDOWN, 0, point);
                            } else {
                                let popup = GetLastActivePopup(hwnd);
                                if popup != hwnd {
                                    PostMessageW(popup, WM_CLOSE, 0, 0);
                                }
                            }
                        }
                        Some(0)
                    }
                    _ => None,
                }
            })
            .create()
            .unwrap();
        let hwnd = owner.hwnd().cast();
        let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
        let mut client = RECT::default();
        unsafe { GetClientRect(hwnd, &raw mut client); }
        use super::super::layout::{header_button_x, HEADER_INSET, HEADER_BUTTON_SIZE};
        let bounds = luciddesk_core::RectDip::from_bounds(
            header_button_x(client.right as f32 / scale, 1), HEADER_INSET,
            HEADER_BUTTON_SIZE, HEADER_BUTTON_SIZE,
        );
        unsafe {
            SetTimer(hwnd, 99, 160, None);
        }
        assert_eq!(
            show(
                hwnd,
                screen_button(hwnd, bounds, scale),
                false,
                false,
                luciddesk_core::PanelTheme::Dark,
                Backdrop::Acrylic,
                (false, false), 15, false, false, false, None, Default::default(), None
            ),
            0
        );
        unsafe {
            KillTimer(hwnd, 99);
        }
        assert_eq!(
            pulses.get(),
            1,
            "toggle click must close without the watchdog"
        );
        assert_eq!(clicks.get(), 0, "owner must not arm another menu open");
        assert!(topmost.get(), "menu must be above topmost panes");
    }

    #[test]
    #[ignore = "Opens real menus repeatedly; run alone in an interactive desktop session"]
    fn repeated_open_close_releases_resources() {
        unsafe extern "system" fn close(hwnd: HWND, _: isize) -> i32 {
            let mut title = [0u16; 32];
            unsafe {
                let len = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
                if String::from_utf16_lossy(&title[..len.max(0) as usize]) == crate::i18n::text("ui-group-menu") {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
            1
        }
        unsafe extern "system" fn tick(_: HWND, _: u32, _: usize, _: u32) {
            unsafe {
                EnumThreadWindows(GetCurrentThreadId(), Some(close), 0);
            }
        }
        let _sta = crate::pane::test_support::apartment();
        let owner = windows_window::Window::new("Menu lifecycle fixture")
            .style(WS_POPUP)
            .size(320, 240)
            .on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0))
            .create()
            .unwrap();
        let owner = owner.hwnd().cast();
        unsafe {
            assert_ne!(SetTimer(owner, 99, 160, Some(tick)), 0);
        }
        let mut samples = Vec::new();
        let picker = std::env::var("LUCIDDESK_MENU_PROBE").is_ok_and(|value| value == "picker");
        for batch in 0..6 {
            let started = Instant::now();
            for _ in 0..20 {
                if picker {
                    assert_eq!(show_picker(owner, (luciddesk_core::PanelTheme::Dark, Backdrop::Mica),
                        (1..=40).map(|id| entry(id, format!("Item {id}"), "", "")).collect(),
                        super::super::dropdown::Options {
                            anchor: RECT { left: 40, top: 40, right: 300, bottom: 80 }, current: Some(20),
                        }), 0);
                    continue;
                }
                assert_eq!(
                    show(
                        owner,
                        Anchor::Point(POINT { x: 40, y: 40 }),
                        false,
                        false,
                        luciddesk_core::PanelTheme::Dark,
                        Backdrop::Mica,
                        (false, false), 15, false, false, false, None, Default::default(), None
                    ),
                    0
                );
            }
            unsafe {
                let process = GetCurrentProcess();
                let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
                memory.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
                assert_ne!(
                    GetProcessMemoryInfo(process, (&raw mut memory).cast(), memory.cb),
                    0
                );
                let mut handles = 0;
                assert_ne!(GetProcessHandleCount(process, &raw mut handles), 0);
                let gui = (
                    GetGuiResources(process, GR_GDIOBJECTS),
                    GetGuiResources(process, GR_USEROBJECTS),
                );
                println!(
                    "menus={} private_kib={} working_kib={} handles={} gui={gui:?} batch_ms={}",
                    (batch + 1) * 20,
                    memory.PrivateUsage / 1024,
                    memory.WorkingSetSize / 1024,
                    handles,
                    started.elapsed().as_millis()
                );
                samples.push((memory.PrivateUsage, handles, gui));
            }
        }
        unsafe {
            KillTimer(owner, 99);
        }
        let warm = samples[1];
        let last = samples[5];
        assert!(
            last.0 <= warm.0 + 16 * 1024 * 1024,
            "private bytes keep growing: {samples:?}"
        );
        assert!(
            last.1 <= warm.1 + 8,
            "process handles keep growing: {samples:?}"
        );
        // DWM/driver lazy initialization may add a small number of helper windows.
        assert!(
            last.2.0 <= warm.2.0 + 2 && last.2.1 <= warm.2.1 + 2,
            "GUI resources keep growing: {samples:?}"
        );
    }
}

#[test]
fn sort_fields_show_only_the_current_direction() {
    for column in 0..4 {
        for descending in [false, true] {
            let rows = sort_entries(Some((column, descending)));
            assert_eq!(rows.iter().filter(|e| e.icon == "\u{e73e}").count(), 1);
            let selected = rows.iter().find(|e| e.id == 60 + i32::from(column)).unwrap();
            assert_eq!(selected.trailing, if descending { "\u{e70d}" } else { "\u{e70e}" });
        }
    }
    assert!(sort_entries(None).iter().all(|e| e.icon.is_empty() && e.trailing.is_empty()));
}

#[test]
fn keyboard_navigation_skips_disabled_rows_and_wraps() {
    let mut disabled = entry(2, "disabled", "", "");
    disabled.enabled = false;
    let rows = [entry(0, "", "", ""), entry(1, "first", "", ""), disabled,
        entry(3, "last", "", ""), entry(0, "", "", "")];
    for selected in [None, Some(0), Some(2), Some(usize::MAX)] {
        assert_eq!(keyboard_selection(&rows, selected, VK_HOME), Some(1));
        assert_eq!(keyboard_selection(&rows, selected, VK_END), Some(3));
    }
    assert_eq!(keyboard_selection(&rows, Some(1), VK_DOWN), Some(3));
    assert_eq!(keyboard_selection(&rows, Some(3), VK_DOWN), Some(1));
    assert_eq!(keyboard_selection(&rows, Some(1), VK_UP), Some(3));
    assert_eq!(keyboard_selection(&rows, Some(3), VK_UP), Some(1));
    for key in [VK_UP, VK_DOWN, VK_HOME, VK_END] {
        assert_eq!(keyboard_selection(&[], Some(0), key), None);
        assert_eq!(keyboard_selection(&rows[2..3], None, key), None);
    }
}

#[test]
fn left_only_dismisses_submenus_and_escape_dismisses_either_level() {
    assert!(!closes_menu(VK_LEFT, false));
    assert!(closes_menu(VK_LEFT, true));
    assert!(closes_menu(VK_ESCAPE, false));
    assert!(closes_menu(VK_ESCAPE, true));
}

#[test]
fn keyboard_opened_submenu_focuses_first_enabled_row() {
    let mut disabled = entry(1, "disabled", "", "");
    disabled.enabled = false;
    let rows = [entry(0, "", "", ""), disabled, entry(2, "first", "", ""), entry(3, "second", "", "")];
    assert_eq!(initial_menu_selection(&rows, true), Some(2));
    assert_eq!(initial_menu_selection(&rows, false), None);
    assert_eq!(initial_menu_selection(&rows[..2], true), None);
}

#[test]
fn toggle_press_uses_the_supplied_button_bounds_and_owner() {
    let window = HiddenWindow::create("Toggle hit test", (320, 240), WS_POPUP, 0,
        std::ptr::null_mut(), |_, _, _, _| None).unwrap();
    let owner = window.hwnd().cast();
    let Anchor::Button(button) = screen_button(
        owner, luciddesk_core::RectDip::from_bounds(220.0, 150.0, 50.0, 30.0), 1.0,
    ) else { unreachable!() };
    let mut message = MSG { hwnd: owner, message: WM_LBUTTONDOWN,
        lParam: (165 << 16) | 240, ..Default::default() };
    assert!(is_toggle_press(&message, owner, button));
    message.message = WM_LBUTTONDBLCLK;
    assert!(is_toggle_press(&message, owner, button));
    message.message = WM_LBUTTONUP;
    assert!(!is_toggle_press(&message, owner, button));
    message.message = WM_LBUTTONDOWN;
    message.lParam = (165 << 16) | 270;
    assert!(!is_toggle_press(&message, owner, button));
    message.hwnd = std::ptr::null_mut();
    assert!(!is_toggle_press(&message, owner, button));
}

#[test]
fn submenu_hover_cannot_execute_a_leaf_or_open_after_the_pointer_leaves() {
    let mut parent = entry(1, "Parent", "", "");
    parent.children.push(entry(2, "Child", "", ""));
    let rows = [parent, entry(3, "Command", "", "")];
    let hover = SubmenuHover { row: 0, timer: FIRST_FRAME_TIMER + 1 };
    assert_eq!(hover.target(&rows, Some(0), Some(0)), Some(0));
    assert_eq!(hover.target(&rows, Some(0), None), None);
    assert_eq!(hover.target(&rows, Some(1), Some(1)), None);
    let leaf = SubmenuHover { row: 1, ..hover };
    assert_eq!(leaf.target(&rows, Some(1), Some(1)), None);
}

#[test]
fn check_column_and_sort_arrow_space_are_reserved_before_any_selection() {
    let _apartment = crate::pane::test_support::apartment();
    let renderer = Renderer::new().unwrap();
    let label = "A long checkbox command that will affect measured menu width";
    let unchecked = [check_entry(1, label, false)];
    let checked = [check_entry(1, label, true)];
    assert!(has_leading_column(&unchecked));
    assert_eq!(renderer.menu_width(&unchecked), renderer.menu_width(&checked));
    assert!(!has_leading_column(&[entry(1, label, "", "")]));

    let unsorted = sort_entries(None);
    let sorted = sort_entries(Some((0, true)));
    assert_eq!(unsorted[0].trailing_width(), sorted[0].trailing_width());
    assert_eq!(renderer.menu_width(&unsorted), renderer.menu_width(&sorted));
}

#[test]
fn standard_menus_flip_above_the_pointer_or_button_with_work_area_margins() {
    let work = RECT { left: -1200, top: 20, right: 0, bottom: 780 };
    let size = (260, 300);
    let scale = 1.5;
    let gap = (SUBMENU_GAP * scale).round() as i32;
    let point = POINT { x: -20, y: 730 };
    assert_eq!(
        standard_menu_origin(Anchor::Point(point), size, work, scale),
        (-272, point.y - size.1 - gap)
    );
    let button = RECT { left: -500, top: 712, right: -458, bottom: 754 };
    assert_eq!(
        standard_menu_origin(Anchor::Button(button), size, work, scale),
        (button.right - size.0, button.top - size.1 - gap)
    );
    let top_point = POINT { x: -1198, y: 32 };
    assert_eq!(
        standard_menu_origin(Anchor::Point(top_point), size, work, scale),
        (-1188, top_point.y + gap)
    );
}

#[test]
fn submenu_placement_leaves_a_scaled_gap_on_both_sides() {
    let work = RECT { left: 0, top: 0, right: 1000, bottom: 800 };
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let gap = (SUBMENU_GAP * scale).round() as i32;
        let child_width = (240.0 * scale).round() as i32;
        let left_row = RECT { left: 100, top: 100, right: 320, bottom: 132 };
        assert_eq!(submenu_left(left_row, child_width, work, scale), left_row.right + gap);
        let right_row = RECT { left: 760, top: 100, right: 980, bottom: 132 };
        assert_eq!(submenu_left(right_row, child_width, work, scale), right_row.left - gap - child_width);
        let centered_row = RECT { left: 390, top: 100, right: 610, bottom: 132 };
        if scale == 2.0 {
            assert_eq!(submenu_left(centered_row, child_width, work, scale), 16);
            // When neither side fits completely, keep the submenu on the roomier side.
            let left_leaning = RECT { left: 200, top: 100, right: 420, bottom: 132 };
            assert_eq!(submenu_left(left_leaning, 600, work, scale), 1000 - 600 - 16);
        }
    }
}

#[test]
fn tray_menu_opens_above_bottom_taskbar_and_overflow_with_margin() {
    let bottom_taskbar_work = RECT { left: 0, top: 0, right: 1920, bottom: 1032 };
    for scale in [1.0f32, 1.25, 1.5, 2.0] {
        let margin = (8.0 * scale).round() as i32;
        let gap = (4.0 * scale).round() as i32;
        let size = ((240.0 * scale).round() as i32, (320.0 * scale).round() as i32);

        // Right-clicking on the bottom taskbar opens upward with breathing margin from both edges.
        let (left, top) = tray_menu_origin(POINT { x: 1840, y: 1056 }, size, bottom_taskbar_work, scale);
        assert_eq!(left, bottom_taskbar_work.right - size.0 - margin);
        assert_eq!(top, bottom_taskbar_work.bottom - size.1 - margin);

        // Clicking an icon inside the overflow tray popup opens upward above the clicked point.
        let overflow_anchor = POINT { x: 1780, y: 900 };
        let (_, overflow_top) = tray_menu_origin(overflow_anchor, size, bottom_taskbar_work, scale);
        assert_eq!(overflow_top, overflow_anchor.y - gap - size.1);

        // Keyboard trigger on the taskbar icon opens upward with bottom margin.
        let (_, key_top) = tray_menu_origin(POINT { x: 1840, y: 1036 }, size, bottom_taskbar_work, scale);
        assert_eq!(key_top, bottom_taskbar_work.bottom - size.1 - margin);

        // Top taskbar has no room above, so it falls back below the anchor with top margin.
        let top_taskbar_work = RECT { left: 0, top: 48, right: 1920, bottom: 1080 };
        let (_, top_bar_y) = tray_menu_origin(POINT { x: 1840, y: 24 }, size, top_taskbar_work, scale);
        assert_eq!(top_bar_y, top_taskbar_work.top + margin);
    }
}

#[test]
fn view_contains_grid_alignment_and_auto_arrangement() {
    for (fixed, free) in [(false, false), (true, false), (true, true)] {
        let rows = pane_entries_fixed((false, false), 7, false, false, false, false, fixed, free, None);
        for (id, checked) in [(54, !fixed), (55, !free)] {
            let entry = rows.iter().find(|r| r.id == 22).unwrap().children.iter().find(|r| r.id == id).unwrap();
            assert!(entry.enabled);
            assert_eq!(!entry.icon.is_empty(), checked);
        }
        let sort = rows.iter().find(|r| r.id == 51).unwrap();
        assert_eq!(sort.children.iter().map(|r| r.id).collect::<Vec<_>>(), [60, 62, 61, 63]);
    }
}
