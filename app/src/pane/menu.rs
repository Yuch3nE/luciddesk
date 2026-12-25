//! WinUI-inspired composition flyout using the owning pane's material.
#![allow(
    clippy::wildcard_imports,
    clippy::fn_params_excessive_bools,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
use super::render::{FlyoutShadow, Renderer};
use super::{columns, composition::Surface};
use super::window::common;
use crate::window_visibility::HiddenWindow;
use luciddesk_core::{Backdrop, TextShadow};
use luciddesk_window::PlacementScreen;
use luciddesk_window::composition::FirstFrame;
use luciddesk_window::controls::motion::{PointerMotion, ScalarMotion};
use std::{cell::{Cell, RefCell}, collections::HashMap, rc::Rc, time::{Duration, Instant}};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

mod viewport;
pub(super) const SCROLL_HEIGHT: f32 = viewport::SCROLL_HEIGHT;

const POPUP_OPACITY: u32 = WM_APP + 104;
const POPUP_SHOW_FILE_MENU: u32 = WM_APP + 105;
pub(super) const POPUP_FINISH_REVEAL: u32 = WM_APP + 106;
const POPUP_CHECK_ACTIVATION: u32 = WM_APP + 108;
const SUBMENU_SLIDE_TIMER: usize = 3;
// The first composited sample holds for about 8 ms, then travels for 250 ms.
const SUBMENU_SLIDE_MS: u32 = 258;
const FIRST_FRAME_TIMER: usize = 4;
const SUBMENU_AIM_TIMER: usize = 5;
const SUBMENU_AIM_MS: u32 = 250;
const POPUP_DISMISS_DURATION: Duration = Duration::from_millis(85);

thread_local! {
    // Submenus run nested loops but all keyboard/focus handling belongs to the root.
    static FILE_MENU_ROOT: Cell<Option<(HWND, u32)>> = const { Cell::new(None) };
    static DISMISSING_POPUPS: RefCell<HashMap<usize, (HiddenWindow, ScalarMotion)>> =
        RefCell::new(HashMap::new());
}

/// Explorer can receive a desktop press before activating the desktop. Let it
/// keep that input and cancel only the flyout already open at the time.
pub(super) fn on_desktop_input(time: u32) {
    if let Some((root, opened)) = FILE_MENU_ROOT.get()
        && super::hybrid::desktop_input_is_newer(time, Some(opened))
    {
        unsafe { PostMessageW(root, WM_CANCELMODE, 0, 0); }
    }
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitmapIcon {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA32 pixels (`width * height * 4` bytes).
    pub bgra: std::sync::Arc<[u8]>,
}

#[derive(Clone)]
pub struct ActionButton {
    pub id: i32,
    pub enabled: bool,
    pub icon: &'static str,
    pub svg_icon: Option<&'static str>,
    pub label: std::borrow::Cow<'static, str>,
    pub shortcut: &'static str,
}

impl ActionButton {
    pub fn tooltip_text(&self) -> String {
        if self.shortcut.is_empty() {
            self.label.to_string()
        } else {
            format!("{} ({})", self.label, self.shortcut)
        }
    }
}

#[derive(Clone, Default)]
pub struct ActionBar {
    pub buttons: Vec<ActionButton>,
    pub bottom: bool,
}

#[derive(Clone)]
pub struct Entry {
    pub id: i32,
    pub enabled: bool,
    pub label: std::borrow::Cow<'static, str>,
    pub icon: &'static str,
    pub svg_icon: Option<&'static str>,
    pub bitmap: Option<BitmapIcon>,
    pub bold: bool,
    pub trailing: std::borrow::Cow<'static, str>,
    pub children: Vec<Entry>,
    checkable: bool,
    trailing_icon_slot: bool,
}
impl Entry {
    pub fn trailing_is_icon(&self) -> bool {
        self.trailing.chars().next().is_some_and(|ch| ('\u{e000}'..='\u{f8ff}').contains(&ch))
    }

    pub(super) fn has_trailing_icon_slot(&self) -> bool {
        !self.children.is_empty() || self.trailing_icon_slot || self.trailing_is_icon()
    }

    pub fn trailing_width(&self) -> f32 {
        if self.has_trailing_icon_slot() { 24.0 }
        else if self.trailing.is_empty() { 0.0 }
        else if self.trailing.len() > 14 { 128.0 }
        else if self.trailing.len() > 8 { 96.0 }
        else { 68.0 }
    }
}

pub(super) fn has_leading_column(rows: &[Entry]) -> bool {
    rows.iter().any(|row| {
        row.id != 0
            && (row.checkable || !row.icon.is_empty() || row.svg_icon.is_some() || row.bitmap.is_some())
    })
}

pub const ROW_HEIGHT: f32 = super::control_style::HEIGHT;
pub const WIN11_ROW_HEIGHT: f32 = 32.0;
const WIN11_SUBMENU_ROW_HEIGHT: f32 = 31.5;
const WIN11_SUBMENU_PADDING: f32 = 2.5;
pub(super) const WIN11_HOVER_INSET: f32 = 6.0;
pub(super) const WIN11_SEPARATOR_HEIGHT: f32 = 9.0;
pub const ACTION_BAR_HEIGHT: f32 = 52.0;
pub const ACTION_BAR_DIVIDER: f32 = 8.0;
pub const ACTION_BUTTON_WIDTH: f32 = 65.0;
const ACTION_BAR_INSET: f32 = 2.5;
pub const ACTION_BUTTON_HEIGHT: f32 = 50.0;
pub(super) const CLOSE_ICON: &str = "\u{e8bb}";
pub(super) const CORNER_RADIUS: f32 = luciddesk_window::control_style::WINDOW_RADIUS;
pub(super) const WIN11_BORDER_WIDTH: f32 = 1.0;
const SUBMENU_GAP: f32 = 4.0;
const WIN11_SUBMENU_GAP: f32 = -6.5;
const SUBMENU_DELAY_MS: u32 = 200;

fn submenu_slide_offset(
    parent: Option<RECT>, top: i32, height: i32, win11: bool, animate: bool,
) -> Option<i32> {
    let row = parent.filter(|_| win11 && animate)?;
    // A cascade constrained by the bottom of the work area may open upward.
    let from_bottom = (top + height - row.bottom).abs() < (row.top - top).abs();
    // Explorer's first visible frame already shows the bottom half of the list.
    let distance = (height + 1) / 2;
    Some(if from_bottom { distance } else { -distance })
}

// Keep the cascade alive only while the pointer travels inside the triangle
// from its last position in the parent row to the child's near edge.
fn approaching_child(origin: POINT, point: POINT, child: RECT, tolerance: i32) -> bool {
    let edge = if origin.x < child.left { child.left } else { child.right };
    let dx = i64::from(edge - origin.x);
    let travel = i64::from(point.x - origin.x);
    if dx == 0 || travel.signum() != dx.signum() || travel.abs() > dx.abs() {
        return false;
    }
    let projected = i64::from(point.y - origin.y) * dx.abs();
    let low = i64::from(child.top - tolerance - origin.y) * travel.abs();
    let high = i64::from(child.bottom + tolerance - origin.y) * travel.abs();
    (low..=high).contains(&projected)
}

fn submenu_origin(
    row: RECT, size: (i32, i32), work: RECT, scale: f32, win11: bool,
) -> (i32, i32) {
    let gap_dip = if win11 { WIN11_SUBMENU_GAP } else { SUBMENU_GAP };
    let gap = (gap_dip * scale).round() as i32;
    let limits = menu_limits(size, work, scale);
    let right_side = row.right + gap;
    let left_side = row.left - gap - size.0;
    let left = if right_side <= limits.right {
        right_side
    } else if left_side >= limits.left || row.left - work.left >= work.right - row.right {
        left_side
    } else {
        right_side
    };
    let top = if win11 { row.top } else { row.top - gap };
    (left.clamp(limits.left, limits.right), top.clamp(limits.top, limits.bottom))
}
#[cfg_attr(not(test), allow(dead_code))]
pub fn row_top(rows: &[Entry], index: usize) -> f32 {
    4.0 + rows[..index]
        .iter()
        .map(|row| if row.id == 0 { 7.0 } else { ROW_HEIGHT })
        .sum::<f32>()
}

/// Snap the submenu pitch before accumulating rows. A fractional pixel per
/// item otherwise shifts the last rows away from the native cascade.
#[derive(Clone, Copy)]
pub(super) struct RowMetrics {
    pub win11: bool,
    pub height: f32,
    padding: f32,
    pub(super) separator: f32,
    scale: f32,
    viewport: Option<viewport::Viewport>,
}

impl RowMetrics {
    pub fn new(bar: Option<&ActionBar>, win11: bool, scale: f32) -> Self {
        let root = bar.is_some_and(|b| !b.buttons.is_empty());
        let win11 = win11 || root;
        let (height, padding) = if root {
            (WIN11_ROW_HEIGHT, 4.0)
        } else if win11 {
            ((WIN11_SUBMENU_ROW_HEIGHT * scale).round() / scale, WIN11_SUBMENU_PADDING)
        } else {
            (ROW_HEIGHT, 4.0)
        };
        let separator = if win11 { (WIN11_SEPARATOR_HEIGHT * scale).round() / scale } else { 7.0 };
        Self { win11, height, padding, separator, scale, viewport: None }
    }

    pub(super) fn snap(self, dip: f32) -> f32 {
        (dip * self.scale).round() / self.scale
    }

    fn span(self, rows: &[Entry], count: usize) -> f32 {
        let dividers = rows[..count].iter().filter(|row| row.id == 0).count();
        self.padding + (count - dividers) as f32 * self.height + dividers as f32 * self.separator
    }
}

#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn row_top_with_bar(rows: &[Entry], index: usize, bar: Option<&ActionBar>) -> f32 {
    row_top_styled(rows, index, bar, RowMetrics::new(bar, false, 1.0))
}

pub(super) fn row_top_styled(
    rows: &[Entry],
    index: usize,
    bar: Option<&ActionBar>,
    metrics: RowMetrics,
) -> f32 {
    let first = metrics.visible(rows).start;
    let base = metrics.span(&rows[first..], index - first)
        + if metrics.viewport.is_some() { SCROLL_HEIGHT } else { 0.0 };
    if bar.is_some_and(|b| !b.buttons.is_empty() && !b.bottom) {
        ACTION_BAR_HEIGHT + ACTION_BAR_DIVIDER + base
    } else if bar.is_some_and(|b| b.bottom) && metrics.viewport.is_none() {
        // At fractional DPI the mirrored strip leaves half its physical
        // divider at the leading edge of the command list.
        base + (metrics.scale.round() * 0.5).floor() / metrics.scale
    } else {
        base
    }
}

#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn flyout_height(rows: &[Entry], bar: Option<&ActionBar>) -> f32 {
    flyout_height_styled(rows, bar, RowMetrics::new(bar, false, 1.0))
}

pub(super) fn flyout_height_styled(
    rows: &[Entry],
    bar: Option<&ActionBar>,
    metrics: RowMetrics,
) -> f32 {
    let base = metrics.span(rows, rows.len()) + metrics.padding;
    if bar.is_some_and(|b| !b.buttons.is_empty()) {
        base + ACTION_BAR_HEIGHT + ACTION_BAR_DIVIDER
    } else {
        base
    }
}

pub(super) fn action_bar_min_width(bar: &ActionBar) -> f32 {
    if bar.buttons.is_empty() {
        return 0.0;
    }
    2.0 * ACTION_BAR_INSET + bar.buttons.len() as f32 * ACTION_BUTTON_WIDTH
}

/// Keep the center of the action strip on a physical pixel, including
/// when an odd-sized strip is mirrored to the bottom of the flyout.
pub(super) fn flyout_pixel_size(width: f32, height: f32, scale: f32, has_bar: bool) -> (i32, i32) {
    let pixels = |dip: f32| {
        if has_bar {
            2 * (dip * scale * 0.5).ceil() as i32
        } else {
            (dip * scale).round() as i32
        }
    };
    (pixels(width), pixels(height))
}

pub(super) fn action_bar_top(height: f32, bar: &ActionBar) -> f32 {
    if bar.bottom {
        height - ACTION_BAR_HEIGHT - 4.0
    } else {
        4.0
    }
}

pub(super) fn action_bar_divider_y(height: f32, bar: &ActionBar) -> f32 {
    if bar.bottom {
        action_bar_top(height, bar) - ACTION_BAR_DIVIDER * 0.5
    } else {
        4.0 + ACTION_BAR_HEIGHT + ACTION_BAR_DIVIDER * 0.5
    }
}

pub(super) fn action_button_rect(
    bar: &ActionBar,
    index: usize,
    menu_width: f32,
    height: f32,
) -> luciddesk_core::RectDip {
    let count = bar.buttons.len().max(1);
    let inner_left = ACTION_BAR_INSET;
    let inner_width = (menu_width - 2.0 * inner_left).max(ACTION_BUTTON_WIDTH);
    let step = inner_width / count as f32;
    let x = inner_left + index as f32 * step;
    let y = action_bar_top(height, bar) + (ACTION_BAR_HEIGHT - ACTION_BUTTON_HEIGHT) * 0.5;
    luciddesk_core::RectDip::from_bounds(x, y, step, ACTION_BUTTON_HEIGHT)
}

pub(super) fn action_bar_separator_x(bar: &ActionBar, index: usize, menu_width: f32) -> f32 {
    let count = bar.buttons.len().max(1);
    let inner_width = (menu_width - 2.0 * ACTION_BAR_INSET).max(ACTION_BUTTON_WIDTH);
    let step = inner_width / count as f32;
    ACTION_BAR_INSET + (index + 1) as f32 * step
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuTarget {
    Action(usize),
    Row(usize),
}

fn pointer_row_styled(
    rows: &[Entry],
    bar: Option<&ActionBar>,
    metrics: RowMetrics,
    width: f32,
    x: f32,
    y: f32,
) -> Option<usize> {
    let row_h = metrics.height;
    let inset = if metrics.win11 { WIN11_HOVER_INSET } else { 5.0 };
    metrics.visible(rows).find_map(|index| {
        let row = &rows[index];
        let top = row_top_styled(rows, index, bar, metrics);
        (row.enabled && row.id != 0 && x >= inset && x < width - inset
            && y >= top && y < top + row_h)
            .then_some(index)
    })
}

fn pointer_action(
    height: f32,
    bar: Option<&ActionBar>,
    width: f32,
    x: f32,
    y: f32,
) -> Option<usize> {
    let bar = bar.filter(|b| !b.buttons.is_empty())?;
    bar.buttons.iter().enumerate().find_map(|(index, button)| {
        if !button.enabled {
            return None;
        }
        let rect = action_button_rect(bar, index, width, height);
        (x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height)
            .then_some(index)
    })
}

#[cfg_attr(not(test), allow(dead_code))]
fn pointer_hit(
    rows: &[Entry],
    bar: Option<&ActionBar>,
    width: f32,
    x: f32,
    y: f32,
) -> Option<MenuTarget> {
    pointer_hit_styled(rows, bar, RowMetrics::new(bar, false, 1.0), width, x, y)
}

fn pointer_hit_styled(
    rows: &[Entry],
    bar: Option<&ActionBar>,
    metrics: RowMetrics,
    width: f32,
    x: f32,
    y: f32,
) -> Option<MenuTarget> {
    let height = metrics.menu_height(rows, bar);
    if let Some(action) = pointer_action(height, bar, width, x, y) {
        return Some(MenuTarget::Action(action));
    }
    pointer_row_styled(rows, bar, metrics, width, x, y).map(MenuTarget::Row)
}

fn first_enabled_action(bar: &ActionBar) -> Option<usize> {
    bar.buttons.iter().position(|b| b.enabled)
}

fn last_enabled_action(bar: &ActionBar) -> Option<usize> {
    bar.buttons.iter().rposition(|b| b.enabled)
}

fn step_enabled_action(bar: &ActionBar, current: usize, forward: bool) -> Option<usize> {
    let len = bar.buttons.len();
    if len == 0 {
        return None;
    }
    if forward {
        let start = (current + 1).min(len);
        (start..len)
            .chain(0..start)
            .find(|&i| bar.buttons[i].enabled)
    } else {
        let end = current.min(len);
        (0..end)
            .rev()
            .chain((end..len).rev())
            .find(|&i| bar.buttons[i].enabled)
    }
}

fn keyboard_focus(
    rows: &[Entry],
    bar: Option<&ActionBar>,
    current: Option<MenuTarget>,
    key: u16,
) -> Option<MenuTarget> {
    let active_bar = bar.filter(|b| first_enabled_action(b).is_some());
    let Some(bar) = active_bar else {
        let row = match current {
            Some(MenuTarget::Row(i)) => Some(i),
            _ => None,
        };
        return keyboard_selection(rows, row, key).map(MenuTarget::Row);
    };
    let first_row = keyboard_selection(rows, None, VK_HOME);
    let last_row = keyboard_selection(rows, None, VK_END);
    match key {
        VK_LEFT => match current {
            Some(MenuTarget::Action(i)) => step_enabled_action(bar, i, false).map(MenuTarget::Action),
            None => last_enabled_action(bar).map(MenuTarget::Action),
            other => other,
        },
        VK_RIGHT => match current {
            Some(MenuTarget::Action(i)) => step_enabled_action(bar, i, true).map(MenuTarget::Action),
            None => first_enabled_action(bar).map(MenuTarget::Action),
            other => other,
        },
        VK_HOME => {
            if !bar.bottom {
                first_enabled_action(bar)
                    .map(MenuTarget::Action)
                    .or_else(|| first_row.map(MenuTarget::Row))
            } else {
                first_row
                    .map(MenuTarget::Row)
                    .or_else(|| first_enabled_action(bar).map(MenuTarget::Action))
            }
        }
        VK_END => {
            if bar.bottom {
                last_enabled_action(bar)
                    .map(MenuTarget::Action)
                    .or_else(|| last_row.map(MenuTarget::Row))
            } else {
                last_row
                    .map(MenuTarget::Row)
                    .or_else(|| last_enabled_action(bar).map(MenuTarget::Action))
            }
        }
        VK_DOWN => match current {
            None => {
                if !bar.bottom {
                    first_enabled_action(bar)
                        .map(MenuTarget::Action)
                        .or_else(|| first_row.map(MenuTarget::Row))
                } else {
                    first_row
                        .map(MenuTarget::Row)
                        .or_else(|| first_enabled_action(bar).map(MenuTarget::Action))
                }
            }
            Some(MenuTarget::Action(_)) => first_row
                .map(MenuTarget::Row)
                .or_else(|| first_enabled_action(bar).map(MenuTarget::Action)),
            Some(MenuTarget::Row(r)) => {
                if Some(r) == last_row {
                    first_enabled_action(bar)
                        .map(MenuTarget::Action)
                        .or_else(|| first_row.map(MenuTarget::Row))
                } else {
                    keyboard_selection(rows, Some(r), VK_DOWN).map(MenuTarget::Row)
                }
            }
        },
        VK_UP => match current {
            None => {
                if bar.bottom {
                    last_enabled_action(bar)
                        .map(MenuTarget::Action)
                        .or_else(|| last_row.map(MenuTarget::Row))
                } else {
                    last_row
                        .map(MenuTarget::Row)
                        .or_else(|| last_enabled_action(bar).map(MenuTarget::Action))
                }
            }
            Some(MenuTarget::Action(_)) => last_row
                .map(MenuTarget::Row)
                .or_else(|| last_enabled_action(bar).map(MenuTarget::Action)),
            Some(MenuTarget::Row(r)) => {
                if Some(r) == first_row {
                    first_enabled_action(bar)
                        .map(MenuTarget::Action)
                        .or_else(|| last_row.map(MenuTarget::Row))
                } else {
                    keyboard_selection(rows, Some(r), VK_UP).map(MenuTarget::Row)
                }
            }
        },
        _ => current,
    }
}

fn shift_f10_matches(key: u16, shift_down: bool, shift_f10_command: Option<i32>) -> Option<i32> {
    (key == VK_F10 && shift_down).then_some(shift_f10_command).flatten()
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
        svg_icon: None,
        bitmap: None,
        bold: false,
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

// Carry the root's policy through submenus. Resolve theme-dependent colors at paint time.
#[derive(Clone, Copy)]
pub(super) enum FlyoutMaterial {
    Panel(Backdrop, TextShadow),
    Standard(Backdrop),
    Picker,
}

impl FlyoutMaterial {
    pub(super) fn panel(model: &super::GroupModel) -> Self {
        // Resolve once for the entire menu tree, including automatic text shadows.
        let material = if model.monitor.is_some() || super::interface_flags::MENU_FOLLOWS_STRENGTH.get() {
            model.backdrop
        } else {
            model.backdrop.base()
        };
        Self::Panel(material, model.options.text_shadow)
    }

    fn shadow_opacity(self) -> f32 {
        match self {
            Self::Panel(material, mode) => mode.opacity(material),
            Self::Standard(_) | Self::Picker => 0.0,
        }
    }

    fn dark_palette(self, dark: bool, native: bool) -> bool {
        // A solid panel can be white in dark mode or black in light mode.
        // Keep the material intact and adapt the ink, hover and shadow together.
        match self {
            Self::Panel(solid @ Backdrop::Solid { .. }, _) if native => {
                super::theme::panel_contrast(solid, dark, luciddesk_core::PanelText::Auto, true).light_text
            }
            _ => dark,
        }
    }

    fn resolve(self, dark: bool) -> Backdrop {
        match self {
            Self::Panel(material, _) => material,
            Self::Standard(material) => match material.base() {
                Backdrop::Solid { .. } => Backdrop::Solid {
                    color: luciddesk_window::control_style::Palette::for_theme(dark).flyout,
                    opacity: 0.85,
                },
                Backdrop::Translucent { .. } => Backdrop::Translucent { opacity: 1.0 },
                other => other,
            },
            Self::Picker => Backdrop::Acrylic,
        }
    }
}

fn view_entries(model: &super::GroupModel, show_arrangement: bool) -> Vec<Entry> {
    let list_view = model.is_list();
    let display = model.icon_display;
    let current = super::ViewMode::current(list_view, display);
    let mut rows: Vec<_> = super::ViewMode::CHOICES
    .into_iter()
    .map(|(id, key, mode)| check_entry(id, crate::i18n::text(key), mode == current))
    .collect();
    if !list_view && display.icon_only {
        rows.push(entry(0, "", "", ""));
        rows.extend(
            [
                (71, "icon-size-small", luciddesk_core::IconSize::Small),
                (72, "icon-size-medium", luciddesk_core::IconSize::Medium),
                (73, "icon-size-large", luciddesk_core::IconSize::Large),
            ]
            .into_iter()
            .map(|(id, key, size)| check_entry(id, crate::i18n::text(key), display.size == size)),
        );
    }
    if show_arrangement && !list_view && model.folder.is_none() {
        rows.extend([
            entry(0, "", "", ""),
            check_entry(55, crate::i18n::text("ui-align-icons-to-grid"), !model.free_layout),
            check_entry(54, crate::i18n::text("ui-auto-arrange-icons"), !model.fixed_grid),
        ]);
    }
    rows
}

#[test]
fn icon_menu_matches_active_panel_and_preserves_list_mode() {
    let mut model = super::tests::test_model("Icons");
    model.tabs = vec![
        (model.active_tab, "First".into()),
        (luciddesk_core::PanelId::new(1), "Second".into()),
    ];
    model.icon_display = luciddesk_core::IconDisplay { icon_only: true, size: luciddesk_core::IconSize::Medium };
    for list in [false, true] {
        model.list_view = list;
        let rows = pane_entries(&model, false, Some(model.active_tab));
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

#[test]
fn panel_menu_shadows_use_effective_strength_while_tray_and_picker_keep_their_defaults() {
    for dark in [true, false] {
        for base in [Backdrop::Mica, Backdrop::Acrylic] {
            for strength in 0..=100 {
                let tuned = base.with_strength(strength);
                let panel = FlyoutMaterial::Panel(tuned, TextShadow::Auto);
                assert_eq!(panel.resolve(dark), tuned);
                assert_eq!(FlyoutMaterial::Standard(tuned).resolve(dark), base);
                assert_eq!(FlyoutMaterial::Standard(tuned).shadow_opacity(), 0.0);
                let expected = if strength < 20 { 0.6 - f32::from(strength) * 0.012 } else { 0.0 };
                assert!((panel.shadow_opacity() - expected).abs() < 1e-6);
                assert_eq!(FlyoutMaterial::Panel(tuned, TextShadow::Off).shadow_opacity(), 0.0);
            }
        }
        assert_eq!(FlyoutMaterial::Picker.resolve(dark), Backdrop::Acrylic);
        assert_eq!(FlyoutMaterial::Picker.shadow_opacity(), 0.0);
        assert_eq!(FlyoutMaterial::Panel(Backdrop::MicaAlt, TextShadow::Auto).resolve(dark), Backdrop::MicaAlt);
        let solid = Backdrop::Solid { color: 0x112233, opacity: 0.3 };
        assert_eq!(FlyoutMaterial::Panel(solid, TextShadow::Auto).resolve(dark), solid);
        assert_eq!(FlyoutMaterial::Panel(solid, TextShadow::Auto).shadow_opacity(), 0.0);
        assert_eq!(FlyoutMaterial::Panel(solid, TextShadow::On).shadow_opacity(), 0.6);
        assert_eq!(FlyoutMaterial::Standard(solid).resolve(dark), Backdrop::Solid {
            color: luciddesk_window::control_style::Palette::for_theme(dark).flyout,
            opacity: 0.85,
        });
        let translucent = Backdrop::Translucent { opacity: 0.4 };
        assert_eq!(FlyoutMaterial::Panel(translucent, TextShadow::Auto).resolve(dark), translucent);
        assert_eq!(FlyoutMaterial::Standard(translucent).resolve(dark), Backdrop::Translucent { opacity: 1.0 });
    }
}

#[test]
fn solid_panel_menu_ink_contrasts_with_the_actual_fill_without_a_scrim() {
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Solid menu contrast")
        .size(240, 48).style(WS_POPUP).ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create().unwrap();
    let hwnd = windows::Win32::Foundation::HWND(window.hwnd().cast());
    let mut surface = Surface::new_flyout(hwnd, 1.0).unwrap();
    let renderer = Renderer::new().unwrap();
    let rows = [entry(1, "Settings", "", "")];
    for dark in [false, true] {
        for color in [0x000000, 0xffffff] {
            let solid = Backdrop::Solid { color, opacity: 1.0 };
            let policy = FlyoutMaterial::Panel(solid, TextShadow::Auto);
            assert_eq!(policy.resolve(dark), solid);
            assert_eq!(policy.dark_palette(dark, false), dark);
            assert_eq!(FlyoutMaterial::Standard(solid).dark_palette(dark, true), dark);
            assert_eq!(FlyoutMaterial::Picker.dark_palette(dark, true), dark);
            surface.theme(hwnd, dark);
            surface.material(hwnd, solid).unwrap();
            let target = surface.begin_frame(240, 48).unwrap();
            renderer.paint_flyout(
                &target, 240, 48, 1.0, &rows, &[0.0], surface.native,
                policy.dark_palette(dark, surface.native), surface.has_composition_clip(),
                &mut FlyoutShadow::new(policy.shadow_opacity()),
            ).unwrap();
            // Present rotates the swap chain. Inspect the frame we just drew.
            let pixels = surface.readback().unwrap();
            surface.end_frame().unwrap();
            let interior = pixels.chunks_exact(240 * 4).skip(8).take(32);
            let peak = interior.clone().flat_map(|row| row[12 * 4..120 * 4].chunks_exact(4))
                .max_by_key(|p| p[3]).unwrap();
            assert!(interior.clone().all(|row| row[150 * 4 + 3] == 0));
            assert!(peak[3] > 200 && if color == 0 { peak[1] > 170 } else { peak[1] < 80 },
                "unreadable solid menu, dark={dark}, background={color:#x}, peak={peak:?}");
        }
    }
}

#[test]
fn dark_win11_submenu_border_preserves_fractional_pixel_coverage() {
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Submenu border regression")
        .size(246, 56).style(WS_POPUP).ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create().unwrap();
    let hwnd = windows::Win32::Foundation::HWND(window.hwnd().cast());
    let mut surface = Surface::new_flyout(hwnd, 1.0).unwrap();
    let renderer = Renderer::new().unwrap();
    let rows = [entry(1, "Move", "", "")];
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for clipped in [false, true] {
            let target = surface.begin_frame(246, 56).unwrap();
            renderer.paint_flyout_styled(
                &target, 246, 56, scale, &rows, &[0.0], None, &[],
                RowMetrics::new(None, true, scale), true, true, clipped,
                &mut FlyoutShadow::new(0.0),
            ).unwrap();
            let pixels = surface.readback().unwrap();
            surface.end_frame().unwrap();
            let alpha = |x: usize, y: usize| pixels[(246 * y + x) * 4 + 3] as f32;
            for i in 0..3 {
                let expected = 255.0 * 0.20 * (scale - i as f32).clamp(0.0, 1.0);
                for actual in [alpha(150, i), alpha(150, 55 - i), alpha(i, 28), alpha(245 - i, 28)] {
                    assert!((actual - expected).abs() <= 5.0,
                        "scale={scale} clipped={clipped} inset={i} alpha={actual} expected={expected}");
                }
            }
        }
    }
}

#[test]
fn panel_menu_content_leaves_the_composited_material_uncovered() {
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Panel menu material regression")
        .size(240, 48).style(WS_POPUP).ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create().unwrap();
    let hwnd = windows::Win32::Foundation::HWND(window.hwnd().cast());
    let mut surface = Surface::new_flyout(hwnd, 1.0).unwrap();
    let renderer = Renderer::new().unwrap();
    let rows = [entry(1, "Settings", "", "")];
    for dark in [true, false] {
        surface.theme(hwnd, dark);
        for base in [Backdrop::Mica, Backdrop::Acrylic] {
            for strength in [0, 10, 49, 50, 100] {
                let policy = FlyoutMaterial::Panel(base.with_strength(strength), TextShadow::Auto);
                let material = policy.resolve(dark);
                surface.material(hwnd, material).unwrap();
                let target = surface.begin_frame(240, 48).unwrap();
                assert!(surface.native);
                renderer.paint_flyout(
                    &target, 240, 48, 1.0, &rows, &[0.0], surface.native,
                    dark, surface.has_composition_clip(), &mut FlyoutShadow::new(policy.shadow_opacity()),
                ).unwrap();
                // Only glyphs, their shadows and borders sit above the material.
                let pixels = surface.readback().unwrap();
                let mut interior = pixels.chunks_exact(240 * 4).skip(8).take(32);
                assert!(
                    interior.clone().all(|row| row[12 * 4 + 3] == 0),
                    "extra fill for {material:?}, dark={dark}",
                );
                assert!(
                    interior.any(|row| row[40 * 4..180 * 4].chunks_exact(4).any(|px| px[3] > 0)),
                    "missing label",
                );
                surface.end_frame().unwrap();
            }
        }
    }
}

pub(super) fn pane_entries(
    model: &super::GroupModel,
    topmost: bool,
    tab_context: Option<luciddesk_core::PanelId>,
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
    let mut rows = Vec::new();
    let tabs = (!folder).then(|| tab_entries(&mut rows, position, model.locked, tab_menu, active));

    if !tab_menu || active {
        rows.push(Entry {
            children: view_entries(model, !tab_menu),
            ..entry(22, crate::i18n::text("ui-view"), "", "")
        });
    }
    let sort = if folder {
        Some(model.folder_sort)
    } else {
        model.sort_orders.borrow().get(&target).copied()
    };
    rows.push(Entry {
        children: sort_entries(sort),
        ..entry(51, crate::i18n::text("ui-sort-by"), "", "")
    });
    if folder {
        if model.is_list() {
            rows.push(Entry {
                children: column_entries(model.folder_visible_columns),
                ..entry(24, crate::i18n::text("ui-columns"), "", "")
            });
        }
        rows.extend([
            entry(0, "", "", ""),
            entry(20, crate::i18n::text("ui-open-in-file-explorer"), "", ""),
            entry(21, crate::i18n::text("ui-change-folder"), "", ""),
        ]);
    }
    rows.extend([entry(9, crate::i18n::text("ui-refresh"), "", "F5"), entry(0, "", "", "")]);
    if !model.locked && !tab_menu {
        rows.push(entry(43, crate::i18n::text("ui-rename-panel"), "", ""));
    }
    rows.extend([
        entry(48, crate::i18n::text(if model.collapsed { "ui-expand-panel" } else { "ui-collapse-panel" }), "", ""),
        check_entry(7, crate::i18n::text("ui-auto-collapse"), model.auto_hide),
        check_entry(10, crate::i18n::text("ui-lock-panel"), model.locked),
        check_entry(12, crate::i18n::text("ui-always-on-top"), topmost),
        entry(0, "", "", ""),
        Entry {
            children: vec![
                entry(1, crate::i18n::text("ui-new-group-panel"), "\u{e710}", ""),
                entry(19, crate::i18n::text("ui-new-folder-panel"), "\u{e8f4}", ""),
            ],
            ..entry(50, crate::i18n::text("ui-new-group"), "", "")
        },
    ]);
    rows.extend(tabs);
    rows.extend([
        entry(17, crate::i18n::text("ui-panel-settings"), "", ""),
        entry(18, crate::i18n::text("ui-settings"), "", ""),
        entry(0, "", "", ""),
        entry(11, crate::i18n::text("ui-close-panel"), "", ""),
    ]);
    rows
}

#[test]
fn sort_menu_is_available_when_locked() {
    let mut model = super::tests::test_model("Sort");
    for folder in [None, Some(std::path::PathBuf::from(r"C:\Data"))] {
        model.folder = folder;
        model.locked = true;
        let rows = pane_entries(&model, false, None);
        let sort = rows.iter().find(|row| row.id == 51).unwrap();
        assert_eq!(sort.children.iter().map(|row| row.id).collect::<Vec<_>>(), [60, 61, 62, 63]);
    }
}

fn tab_entries(
    rows: &mut Vec<Entry>,
    position: Option<(usize, usize)>,
    locked: bool,
    tab_menu: bool,
    active: bool,
) -> Entry {
    let create = entry(40, crate::i18n::text("ui-new-group-tab"), "", "");
    let Some((index, count)) = position else {
        return create;
    };
    let navigation = [
        entry(46, crate::i18n::text("ui-previous-tab"), "", if active { "Ctrl+Shift+Tab" } else { "" }),
        entry(47, crate::i18n::text("ui-next-tab"), "", if active { "Ctrl+Tab" } else { "" }),
    ];
    let management = [
        Entry { enabled: index > 0, ..entry(44, crate::i18n::text("ui-move-left"), "", "") },
        Entry { enabled: index + 1 < count, ..entry(45, crate::i18n::text("ui-move-right"), "", "") },
        Entry { enabled: !locked, ..entry(49, crate::i18n::text("ui-detach-as-panel"), "", "") },
    ];
    let close = entry(42, crate::i18n::text("ui-close-tab"), "", if active { "Ctrl+W" } else { "" });
    let children = if tab_menu {
        rows.push(create);
        if !locked {
            rows.push(entry(43, crate::i18n::text("ui-rename-tab"), "", ""));
        }
        rows.extend(management);
        rows.extend([close, entry(0, "", "", "")]);
        Vec::from(navigation)
    } else {
        let mut children = vec![create, entry(0, "", "", "")];
        children.extend(navigation);
        children.extend(management);
        children.extend([entry(0, "", "", ""), close]);
        children
    };
    Entry { children, ..entry(39, crate::i18n::text("ui-tabs"), "", "") }
}

fn sort_entries(order: Option<(u8, bool)>) -> Vec<Entry> {
    columns::ORDER.into_iter()
        .map(|column| {
            let index = columns::index(column);
            let direction = order.filter(|(selected, _)| *selected == index);
            let mut row = check_entry(60 + i32::from(index), columns::label(column), direction.is_some());
            row.trailing_icon_slot = true;
            if let Some((_, descending)) = direction {
                row.trailing = if descending { "\u{e70d}" } else { "\u{e70e}" }.into();
            }
            row
        })
        .collect()
}
pub(super) fn column_entries(visible: u8) -> Vec<Entry> {
    columns::ORDER.into_iter().skip(1)
        .map(|column| check_entry(30 + i32::from(columns::index(column)), columns::label(column), visible & columns::bit(column) != 0))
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
    Picker(super::dropdown::Options),
    Submenu(Submenu<'a>),
}

impl Placement<'_> {
    fn screen(self) -> Option<PlacementScreen> {
        match self {
            Self::Menu(Anchor::Point(point)) | Self::Tray(point) => PlacementScreen::at(point),
            Self::Menu(Anchor::Button(bounds)) => PlacementScreen::for_rect(bounds),
            Self::Picker(options) => PlacementScreen::for_rect(options.anchor),
            Self::Submenu(child) => Some(child.screen),
        }
    }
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

fn file_menu_origin(
    point: POINT, size: (i32, i32), work: RECT, scale: f32, has_bar: bool,
) -> (i32, i32, bool) {
    let limits = menu_limits(size, work, scale);
    let left = if point.x > limits.right && point.x - size.0 >= limits.left {
        point.x - size.0
    } else {
        point.x
    };
    // Explorer aligns the top edge with the click when opening down. When
    // opening up, the divider above the mirrored strip sits at the click.
    let strip = if has_bar {
        ((ACTION_BAR_HEIGHT + ACTION_BAR_DIVIDER) * scale + 0.5 * scale.round()).round() as i32
    } else {
        0
    };
    let above = point.y - size.1 + strip;
    let flip = point.y > limits.bottom
        && (above >= limits.top || point.y - work.top > work.bottom - point.y);
    let top = if flip { above } else { point.y };
    (left.clamp(limits.left, limits.right), top.clamp(limits.top, limits.bottom), flip)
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

pub(super) fn show_entries(
    owner: HWND,
    anchor: Anchor,
    theme: luciddesk_core::PanelTheme,
    backdrop: FlyoutMaterial,
    rows: Vec<Entry>,
) -> i32 {
    show_level(owner, Placement::Menu(anchor), theme, backdrop, rows)
}

fn set_file_menu_arrow() -> bool {
    unsafe {
        let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
        if arrow.is_null() { return false; }
        SetCursor(arrow);
        true
    }
}

// A stationary pointer may never receive WM_SETCURSOR when a popup opens.
// Only clear temporary busy cursors on the menu thread, never a hidden cursor
// or the owner's text/resize cursor when opening from the keyboard.
pub(super) fn clear_file_menu_busy_cursor() {
    unsafe {
        let cursor = GetCursor();
        if !cursor.is_null() && (cursor == LoadCursorW(std::ptr::null_mut(), IDC_WAIT)
            || cursor == LoadCursorW(std::ptr::null_mut(), IDC_APPSTARTING))
        {
            set_file_menu_arrow();
        }
    }
}

pub(super) fn show_win11_menu(
    owner: HWND,
    anchor: Anchor,
    theme: luciddesk_core::PanelTheme,
    backdrop: FlyoutMaterial,
    action_bar: Option<ActionBar>,
    rows: Vec<Entry>,
    show_more_command: Option<i32>,
) -> i32 {
    show_level_with_options(
        owner,
        Placement::Menu(anchor),
        theme,
        backdrop,
        rows,
        action_bar,
        show_more_command,
        true,
    )
}

pub(crate) fn show_tray_entries(
    owner: HWND,
    anchor: POINT,
    theme: luciddesk_core::PanelTheme,
    backdrop: Backdrop,
    rows: Vec<Entry>,
) -> i32 {
    show_level(owner, Placement::Tray(anchor), theme, FlyoutMaterial::Standard(backdrop), rows)
}

pub(super) fn show_picker(
    owner: HWND,
    appearance: (luciddesk_core::PanelTheme, Backdrop),
    rows: Vec<Entry>,
    options: super::dropdown::Options,
) -> i32 {
    // Dropdowns always use standard acrylic, independent of the pane material.
    show_level(owner, Placement::Picker(options), appearance.0, FlyoutMaterial::Picker, rows)
}

#[derive(Clone, Copy)]
struct Submenu<'a> {
    parent_row: RECT,
    screen: PlacementScreen,
    keyboard_window: HWND,
    root_done: &'a Cell<bool>,
    root_button: Option<(HWND, RECT)>,
    initial_focus: bool,
}

fn initial_menu_selection(rows: &[Entry], keyboard_submenu: bool) -> Option<usize> {
    keyboard_submenu.then(|| keyboard_selection(rows, None, VK_HOME)).flatten()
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
    theme: luciddesk_core::PanelTheme, backdrop: FlyoutMaterial, rows: Vec<Entry>,
) -> i32 {
    show_level_with_options(owner, placement, theme, backdrop, rows, None, None, false)
}

fn show_level_with_options(
    owner: HWND, placement: Placement<'_>,
    theme: luciddesk_core::PanelTheme, backdrop: FlyoutMaterial, rows: Vec<Entry>,
    mut action_bar: Option<ActionBar>,
    show_more_command: Option<i32>,
    win11_style: bool,
) -> i32 {
    if win11_style {
        clear_file_menu_busy_cursor();
    }
    let Some(screen) = placement.screen().or_else(|| PlacementScreen::for_window(owner as isize)) else {
        return 0;
    };
    let work = screen.work;
    let scale = screen.scale();
    let picker_options = match placement { Placement::Picker(options) => Some(options), _ => None };
    let submenu = match placement { Placement::Submenu(child) => Some(child), _ => None };
    if picker_options.is_some() || submenu.is_some() {
        action_bar = None;
    } else if action_bar.as_ref().is_some_and(|bar| bar.buttons.is_empty()) {
        action_bar = None;
    }
    let root_button = match placement {
        Placement::Menu(Anchor::Button(bounds)) => Some((owner, bounds)),
        Placement::Submenu(child) => child.root_button,
        _ => None,
    };
    let parent_row = submenu.as_ref().map(|child| child.parent_row);
    let mut metrics = RowMetrics::new(action_bar.as_ref(), win11_style, scale);
    let accepts_text = picker_options.is_some();
    let mut dark = super::theme::is_dark(theme);
    let mut shadow = FlyoutShadow::new(backdrop.shadow_opacity());
    let downlevel = super::composition::downlevel_transient_windows();
    let animate = luciddesk_window::controls::motion::animations_enabled();
    let renderer = if picker_options.is_none() {
        let Ok(renderer) = Renderer::new() else { return 0; };
        Some(renderer)
    } else { None };
    let picker_anchor = picker_options.as_ref().map(|options| options.anchor);
    let mut picker = if let Some(options) = picker_options {
        let Ok(popup) = super::dropdown::Popup::new(&rows, options, work, scale) else { return 0; };
        Some(popup)
    } else { None };
    let (left, top, width, height) = if let Some(picker) = &picker {
        let r = picker.bounds;
        (r.left, r.top, r.right - r.left, r.bottom - r.top)
    } else {
        let width_dip = renderer
            .as_ref()
            .unwrap()
            .menu_width_styled(&rows, action_bar.as_ref(), win11_style);
        let height_dip = flyout_height_styled(&rows, action_bar.as_ref(), metrics);
        let (width, full_height) = flyout_pixel_size(width_dip, height_dip, scale, action_bar.is_some());
        let margin = (8.0 * scale).round() as i32;
        let width = width.min((work.right - work.left - 2 * margin).max(1));
        let height = full_height.min((work.bottom - work.top - 2 * margin).max(1));
        let (left, top) = match placement {
            Placement::Picker(_) => unreachable!("picker provides its own bounds"),
            Placement::Tray(point) => tray_menu_origin(point, (width, height), work, scale),
            Placement::Menu(Anchor::Point(point)) if metrics.win11 => {
                let (x, y, bottom) = file_menu_origin(point, (width, height), work, scale, action_bar.is_some());
                if let Some(bar) = &mut action_bar { bar.bottom = bottom; }
                (x, y)
            }
            Placement::Menu(anchor) => {
                let (l, t) = standard_menu_origin(anchor, (width, height), work, scale);
                // When the flyout opens upward above the cursor near the bottom of the screen,
                // move the Win11 quick-action bar to the bottom edge closest to the cursor.
                if let Some(bar) = action_bar.as_mut() {
                    let anchor_y = match anchor {
                        Anchor::Point(p) => p.y,
                        Anchor::Button(r) => r.top,
                    };
                    bar.bottom = t + height <= anchor_y;
                }
                (l, t)
            }
            Placement::Submenu(child) => submenu_origin(
                child.parent_row, (width, height), work, scale, metrics.win11,
            ),
        };
        if height < full_height {
            metrics.constrain(&rows, action_bar.as_ref(), height as f32 / scale);
        }
        (left, top, width, height)
    };
    let done = Rc::new(Cell::new(false));
    let command = Rc::new(Cell::new(0));
    let done_handler = Rc::clone(&done);
    let external_cancel = Rc::new(Cell::new(false));
    let external_cancel_handler = Rc::clone(&external_cancel);
    let command_handler = Rc::clone(&command);
    let child_active = Rc::new(Cell::new(false));
    let child_active_handler = Rc::clone(&child_active);
    let pending = Rc::new(Cell::new(None));
    let pending_handler = Rc::clone(&pending);
    // Both the message handler and the nested loop read the same command tree.
    let rows = Rc::new(rows);
    let child_rows = Rc::clone(&rows);
    let mut surface: Option<Surface> = None;
    let mut flyout_shape = super::window::WindowShape::default();
    let first_frame = Rc::new(RefCell::new(None::<FirstFrame>));
    let pending_frame = Rc::clone(&first_frame);
    let mut prepare_first_frame = downlevel;
    let mut selected = picker
        .as_ref()
        .and_then(|popup| popup.model.focus)
        .or_else(|| initial_menu_selection(&rows, submenu.is_some_and(|child| child.initial_focus)));
    let mut selected_action: Option<usize> = None;
    if let Some(index) = selected {
        metrics.reveal(&rows, index);
    }
    let mut wheel_remainder = 0i32;
    let menu_height = metrics.menu_height(&rows, action_bar.as_ref());
    let mut pointer_selected = false;
    let mut tracking_pointer = false;
    let mut submenu_hover: Option<SubmenuHover> = None;
    let mut next_submenu_timer = SUBMENU_AIM_TIMER + 1;
    let mut down: Option<MenuTarget> = None;
    let mut action_tip: Option<super::tooltip::Tooltip> = None;
    let current_item = picker.as_ref().and_then(|popup| popup.model.current);
    let mut pointer = POINT::default();
    unsafe { GetCursorPos(&raw mut pointer); }
    let mut aim_origin = pointer;
    let mut aiming = false;
    let bounds = RECT { left, top, right: left + width, bottom: top + height };
    let file_menu = metrics.win11 && !downlevel;
    let slide_offset = submenu_slide_offset(parent_row, top, height, file_menu, animate);
    // Explorer shows the full root and its shadow on the first visible frame.
    // Only a cascading menu enters with a translation.
    let fade_in = animate && !file_menu && picker.is_none();
    let mut sliding = false;
    let mut opacity = if fade_in || slide_offset.is_some() { 0.0f32 } else { 1.0 };
    let mut fade = ScalarMotion::settled(opacity);
    let mut reveal = if animate && picker.is_some() { 0.0f32 } else { 1.0 };
    let mut painted_band = 0..0;
    let reveal_start = Rc::new(Cell::new(Instant::now()));
    let reveal_clock = Rc::clone(&reveal_start);
    let mut dismissing = false;
    let mut checking_activation = false;
    let mut hover_motion: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let mut motion = PointerMotion::default();
            if selected == Some(i) && current_item != Some(i) {
                let _ = motion.frame(true, false, Instant::now(), false);
            }
            motion
        })
        .collect();
    let mut highlights = vec![0.0; rows.len()];
    let action_count = action_bar.as_ref().map_or(0, |b| b.buttons.len());
    let mut action_motion: Vec<_> = (0..action_count).map(|_| PointerMotion::default()).collect();
    let mut action_highlights = vec![0.0; action_count];
    let mut hover_timer_running = false;
    let window = HiddenWindow::create(crate::i18n::text("ui-group-menu"), (width, height),
        WS_POPUP, WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        owner, move |hwnd, message, wparam, lparam| {
            if win11_style && parent_row.is_none() && !dismissing && !done_handler.get() {
                let losing_focus = message == WM_KILLFOCUS
                    || (message == WM_ACTIVATE && wparam & 0xffff == WA_INACTIVE as usize);
                // The owner can be activated and give focus back in the same dispatch.
                // Recheck this thread's active window after the current dispatch.
                if losing_focus && (checking_activation
                    || unsafe { PostMessageW(hwnd, POPUP_CHECK_ACTIVATION, 0, 0) != 0 })
                {
                    checking_activation = true;
                    return Some(0);
                }
                if message == POPUP_CHECK_ACTIVATION {
                    checking_activation = false;
                    if unsafe { GetActiveWindow() } == hwnd { return Some(0); }
                }
                if losing_focus || matches!(message, WM_CANCELMODE | POPUP_CHECK_ACTIVATION) {
                    luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Debug, "shell.menu",
                        "Win11 menu dismissed: {}", if message == WM_CANCELMODE { "cancel mode" } else { "deactivated" });
                    external_cancel_handler.set(true);
                    done_handler.set(true);
                    // An explicit cancellation can arrive inside a blocking GetMessage.
                    if message != POPUP_CHECK_ACTIVATION {
                        unsafe { PostMessageW(hwnd, WM_NULL, 0, 0); }
                    }
                    return Some(0);
                }
            }
            // EnableWindow(false) sends WM_CANCELMODE during the normal fade.
            if !dismissing && matches!(message, super::dropdown::CANCEL_DROPDOWN | WM_CANCELMODE)
                && let Some(popup) = &mut picker
            {
                if message == WM_CANCELMODE {
                    unsafe {
                        ShowWindow(hwnd, SW_HIDE);
                        // Wake GetMessage even for a synchronous cancellation from another thread.
                        PostMessageW(hwnd, WM_NULL, 0, 0);
                    }
                }
                popup.hide_tip();
                if popup.model.scroll.grab.take().is_some() && unsafe { GetCapture() } == hwnd {
                    unsafe { ReleaseCapture(); }
                }
                done_handler.set(true);
                return Some(0);
            }
            if message == POPUP_OPACITY {
                if wparam == 0 && !dismissing {
                    cancel_submenu_hover(hwnd, &mut submenu_hover);
                    if let Some(tip) = &mut action_tip {
                        tip.hide();
                    }
                    dismissing = true;
                    if let Some(popup) = &mut picker {
                        popup.hide_tip();
                        popup.begin_close(painted_band.clone(), scale);
                        reveal = 1.0;
                    }
                    return Some(opacity.to_bits() as isize);
                }
                let applied = surface.as_mut().is_some_and(|surface| {
                    surface.opacity(f32::from_bits(wparam as u32)).is_ok()
                });
                if applied {
                    opacity = f32::from_bits(wparam as u32);
                    if dismissing && picker.is_some() {
                        reveal = opacity;
                        common::invalidate(hwnd);
                    }
                }
                return Some(isize::from(applied));
            }
            if dismissing && !(message == WM_PAINT && picker.is_some()) {
                return match message {
                    WM_NCHITTEST => Some(HTTRANSPARENT as isize),
                    WM_ERASEBKGND | WM_NCCALCSIZE | WM_CLOSE | WM_DESTROY => Some(0),
                    _ => None,
                };
            }
            if let Some(result) = super::theme::handle_system_message(hwnd, message, surface.as_ref(), || {
                dark = super::theme::is_dark(theme);
            }) {
                return Some(result);
            }
            let mut activate: Option<MenuTarget> = None;
            let update_action_tooltip = |tip: &mut Option<super::tooltip::Tooltip>, active: Option<usize>| {
                if let (Some(bar), Some(idx)) = (action_bar.as_ref(), active)
                    && let Some(button) = bar.buttons.get(idx)
                {
                    if tip.is_none() {
                        *tip = super::tooltip::Tooltip::new(hwnd);
                    }
                    if let Some(t) = tip.as_mut() {
                        let r = action_button_rect(bar, idx, width as f32 / scale, menu_height);
                        t.show(
                            &button.tooltip_text(),
                            RECT {
                                left: (r.x * scale).round() as i32,
                                top: (r.y * scale).round() as i32,
                                right: ((r.x + r.width) * scale).round() as i32,
                                bottom: ((r.y + r.height) * scale).round() as i32,
                            },
                        );
                    }
                } else if let Some(t) = tip.as_mut() {
                    t.hide();
                }
            };
            if message == POPUP_SHOW_FILE_MENU {
                let Some(value) = surface.as_mut() else { return Some(0); };
                let Some(from_y) = slide_offset else {
                    let _ = value.show_file_menu_shadow();
                    return Some(0);
                };
                let duration = Duration::from_millis(u64::from(SUBMENU_SLIDE_MS));
                // The compositor advances both visuals. The timer releases the edge clip.
                sliding = value.slide_file_menu(from_y, duration)
                    && unsafe { SetTimer(hwnd, SUBMENU_SLIDE_TIMER, SUBMENU_SLIDE_MS, None) != 0 };
                if !sliding {
                    let _ = value.finish_file_menu_slide();
                }
                opacity = 1.0;
                if let Err(error) = value.opacity(opacity) {
                    luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Error, "shell.menu",
                        "Win11 menu reveal failed: {:?}", error.code());
                    done_handler.set(true);
                }
                return Some(0);
            }
            let slide_timer = message == WM_TIMER && wparam == SUBMENU_SLIDE_TIMER;
            if sliding && (slide_timer || matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN | WM_LBUTTONDOWN)) {
                unsafe { KillTimer(hwnd, SUBMENU_SLIDE_TIMER); }
                sliding = false;
                if let Some(value) = &mut surface {
                    let _ = value.finish_file_menu_slide();
                }
                common::invalidate(hwnd);
                if slide_timer { return Some(0); }
            }
            if metrics.viewport.is_some() {
                let step = match message {
                    WM_MOUSEWHEEL => {
                        wheel_remainder += i32::from(((wparam >> 16) as u16).cast_signed());
                        let ticks = wheel_remainder / 120;
                        wheel_remainder %= 120;
                        if ticks == 0 { return Some(0); }
                        Some(-3 * ticks as isize)
                    }
                    WM_LBUTTONDOWN => {
                        let y = f32::from(((lparam >> 16) as u16).cast_signed()) / scale;
                        metrics.button_at(rows.len(), y)
                    }
                    _ => None,
                };
                if let Some(delta) = step {
                    cancel_submenu_hover(hwnd, &mut submenu_hover);
                    metrics.scroll(&rows, delta);
                    selected = None;
                    selected_action = None;
                    down = None;
                    update_action_tooltip(&mut action_tip, None);
                    common::invalidate(hwnd);
                    return Some(0);
                }
            }
            match message {
                WM_ERASEBKGND | WM_NCCALCSIZE => return Some(0),
                WM_SETCURSOR if win11_style && wparam == hwnd as usize && lparam as u16 == HTCLIENT as u16 => {
                    return set_file_menu_arrow().then_some(1);
                }
                WM_MOUSEACTIVATE if parent_row.is_some() => return Some(MA_NOACTIVATE as isize),
                WM_DESTROY | WM_CLOSE => {
                    if let Some(tip) = &mut action_tip {
                        tip.hide();
                    }
                    done_handler.set(true);
                    return Some(0);
                }
                WM_ACTIVATE if wparam & 0xffff == WA_INACTIVE as usize => {
                    if parent_row.is_none() { done_handler.set(true); }
                    return Some(0);
                }
                POPUP_FINISH_REVEAL if picker.is_some() => {
                    unsafe { KillTimer(hwnd, 1); }
                    reveal = 1.0;
                    common::invalidate(hwnd);
                    return Some(0);
                }
                WM_PAINT => {
                    unsafe {
                        let mut paint = PAINTSTRUCT::default();
                        BeginPaint(hwnd, &raw mut paint);
                        EndPaint(hwnd, &raw const paint);
                    }
                    let result = (|| -> windows::core::Result<()> {
                        let first_frame = surface.is_none();
                        if first_frame {
                            if let Some(popup) = &mut picker {
                                popup.watch_owner(owner, hwnd)?;
                            }
                            let hwnd = windows::Win32::Foundation::HWND(hwnd);
                            surface = Some(Surface::new_flyout(hwnd, opacity)?);
                        }
                        let value = surface.as_mut().unwrap();
                        value.theme(windows::Win32::Foundation::HWND(hwnd), dark);
                        value.material(windows::Win32::Foundation::HWND(hwnd), backdrop.resolve(dark))?;
                        if first_frame && metrics.win11 {
                            value.inset_file_menu_material(width as u32, height as u32, scale);
                        }
                        let Some(target) = value.try_begin_frame(width as u32, height as u32)?
                        else {
                            return Ok(());
                        };
                        // Resizing selects the corner mask or its geometric fallback.
                        if let Some(popup) = picker.as_ref() {
                            value.reveal(&popup.band(reveal))?;
                        }
                        flyout_shape.update(
                            hwnd,
                            width,
                            height,
                            value.fallback_corner_radius(CORNER_RADIUS),
                            scale,
                        );
                        let now = Instant::now();
                        let mut hovering = picker.as_mut().is_some_and(|popup| popup.model.scroll.frame(now, animate));
                        let visible = picker.as_ref().map_or_else(|| metrics.visible(&rows), |popup| popup.model.range());
                        for i in visible {
                            let (value, moving) = hover_motion[i].frame(
                                selected == Some(i) && (pointer_selected || current_item != Some(i)),
                                false,
                                now,
                                animate,
                            );
                            hovering |= moving;
                            highlights[i] = value;
                        }
                        for i in 0..action_motion.len() {
                            let (value, moving) = action_motion[i].frame(
                                selected_action == Some(i),
                                false,
                                now,
                                animate,
                            );
                            hovering |= moving;
                            action_highlights[i] = value;
                        }
                        if !dismissing && hovering != hover_timer_running {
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
                            picker.paint(&target, scale, &highlights, value.native, dark, clipped, reveal)?;
                        } else { renderer.as_ref().unwrap().paint_flyout_styled(
                            &target,
                            width as u32,
                            height as u32,
                            scale,
                            &rows,
                            &highlights,
                            action_bar.as_ref(),
                            &action_highlights,
                            metrics,
                            value.native,
                            backdrop.dark_palette(dark, value.native),
                            clipped,
                            &mut shadow,
                        )?; }
                        if !value.end_frame()? {
                            return Ok(());
                        }
                        // A timer tick can arrive before its frame has been presented.
                        if let Some(popup) = &picker {
                            painted_band = popup.band(reveal);
                        }
                        if prepare_first_frame {
                            prepare_first_frame = false;
                            *pending_frame.borrow_mut() = value.commit_ready().ok().map(FirstFrame::new);
                        }
                        Ok(())
                    })();
                    if let Err(error) = result {
                        if win11_style {
                            luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Error, "shell.menu",
                                "Win11 menu paint failed: {:?}", error.code());
                        }
                        done_handler.set(true);
                    }
                    return Some(0);
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                    let x = f32::from((lparam as u16).cast_signed()) / scale;
                    let pixel_y = i32::from(((lparam >> 16) as u16).cast_signed());
                    let y = pixel_y as f32 / scale;
                    if message == WM_MOUSEMOVE && !tracking_pointer {
                        let mut tracking = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0,
                        };
                        tracking_pointer = unsafe { TrackMouseEvent(&raw mut tracking) } != 0;
                    }
                if (picker.is_some() || metrics.viewport.is_some()) && message == WM_MOUSEMOVE {
                        let current = POINT { x: left + (x * scale).round() as i32, y: top + (y * scale).round() as i32 };
                        if current.x == pointer.x && current.y == pointer.y { return Some(0); }
                        pointer = current;
                    }
                    if let Some(popup) = &mut picker {
                        let width_dip = width as f32 / scale;
                        let over_scrollbar = rows.len() > popup.model.visible
                            && (width_dip - super::dropdown::SCROLL_HIT_WIDTH..width_dip).contains(&x)
                            && painted_band.contains(&pixel_y);
                        if popup.model.scroll.hovered != over_scrollbar {
                            popup.model.scroll.hovered = over_scrollbar;
                            common::invalidate(hwnd);
                        }
                        if (0..height).contains(&pixel_y) && !painted_band.contains(&pixel_y) {
                            down = None;
                            popup.hide_tip();
                            if pointer_selected {
                                pointer_selected = false;
                                selected = popup.model.focus;
                                common::invalidate(hwnd);
                            }
                            if message == WM_LBUTTONUP && popup.model.scroll.grab.take().is_some() {
                                unsafe { ReleaseCapture(); }
                                common::invalidate(hwnd);
                            }
                            return Some(0);
                        }
                        if message == WM_LBUTTONDOWN && over_scrollbar
                            && let Some((top, thumb)) = popup.model.scrollbar(height as f32 / scale)
                        {
                            popup.model.scroll.grab = Some(if y >= top && y <= top + thumb { y - top } else { thumb / 2.0 });
                            unsafe { SetCapture(hwnd); }
                        }
                        if let Some(grab) = popup.model.scroll.grab {
                            popup.model.drag_scrollbar(y, grab, height as f32 / scale);
                            popup.hide_tip();
                            down = None; selected = None; popup.model.focus = None;
                            if message == WM_LBUTTONUP { popup.model.scroll.grab = None; unsafe { ReleaseCapture(); } }
                            common::invalidate(hwnd);
                            return Some(0);
                        }
                    }
                    let hit = if let Some(popup) = &picker {
                        popup.model.hit(x, y, width as f32 / scale).map(MenuTarget::Row)
                    } else {
                        pointer_hit_styled(&rows, action_bar.as_ref(), metrics, width as f32 / scale, x, y)
                    };
                    let hit_row = match hit { Some(MenuTarget::Row(r)) => Some(r), _ => None };
                    let hit_action = match hit { Some(MenuTarget::Action(a)) => Some(a), _ => None };
                    if message == WM_MOUSEMOVE && let Some(popup) = &mut picker {
                        popup.hover_tip(hwnd, &rows, hit_row, scale);
                    }
                    if selected != hit_row || selected_action != hit_action || !pointer_selected && message == WM_MOUSEMOVE {
                        selected = hit_row;
                        selected_action = hit_action;
                        cancel_submenu_hover(hwnd, &mut submenu_hover);
                        if message == WM_MOUSEMOVE {
                            update_action_tooltip(&mut action_tip, selected_action);
                        }
                        unsafe {
                            if message == WM_MOUSEMOVE
                                && let Some(row) = hit_row.filter(|&i| !rows[i].children.is_empty())
                            {
                                // A previous row's timer message may already be in the queue.
                                let timer = next_submenu_timer;
                                next_submenu_timer += 1;
                                if SetTimer(hwnd, timer, SUBMENU_DELAY_MS, None) != 0 {
                                    submenu_hover = Some(SubmenuHover { row, timer });
                                }
                            }
                            common::invalidate(hwnd);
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
                        common::invalidate(hwnd);
                    }
                }
                WM_CAPTURECHANGED if picker.is_some() => {
                    let popup = picker.as_mut().unwrap();
                    popup.model.scroll.grab = None;
                    down = None;
                    common::invalidate(hwnd);
                }
                windows_sys::Win32::UI::Controls::WM_MOUSELEAVE => {
                    tracking_pointer = false;
                    cancel_submenu_hover(hwnd, &mut submenu_hover);
                    down = None;
                    if let Some(tip) = &mut action_tip {
                        tip.hide();
                    }
                    if let Some(popup) = &mut picker {
                        popup.hide_tip();
                        popup.model.scroll.hovered = false;
                        pointer_selected = false;
                        selected = popup.model.focus;
                        common::invalidate(hwnd);
                    } else if pointer_selected && !child_active_handler.get() {
                        pointer_selected = false;
                        let changed = selected.take().is_some() | selected_action.take().is_some();
                        if changed {
                            common::invalidate(hwnd);
                        }
                    }
                }
                WM_CHAR if picker.is_some() => {
                    let popup = picker.as_mut().unwrap();
                    if let Some(ch) = char::from_u32(wparam as u32) {
                        popup.model.type_char(ch, Instant::now());
                        pointer_selected = false;
                        selected = popup.model.focus;
                        popup.hide_tip();
                        common::invalidate(hwnd);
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
                        VK_RETURN | VK_SPACE => activate = selected.or(popup.model.focus).map(MenuTarget::Row),
                        VK_UP => popup.model.step(-1),
                        VK_DOWN => popup.model.step(1),
                        VK_HOME => popup.model.edge(false),
                        VK_END => popup.model.edge(true),
                        VK_PRIOR => popup.model.step(-page),
                        VK_NEXT => popup.model.step(page),
                        _ => {}
                    }
                    pointer_selected = false;
                    selected = popup.model.focus;
                    common::invalidate(hwnd);
                }
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let key = wparam as u16;
                    let shift_down = unsafe { GetKeyState(i32::from(VK_SHIFT)) } < 0;
                    if let Some(more_id) = shift_f10_matches(key, shift_down, show_more_command) {
                        cancel_submenu_hover(hwnd, &mut submenu_hover);
                        command_handler.set(more_id);
                        done_handler.set(true);
                        return Some(0);
                    }
                    if message == WM_SYSKEYDOWN {
                        return None;
                    }
                    cancel_submenu_hover(hwnd, &mut submenu_hover);
                    let current_focus = selected_action
                        .map(MenuTarget::Action)
                        .or_else(|| selected.map(MenuTarget::Row));
                    if closes_menu(key, parent_row.is_some()) {
                        done_handler.set(true);
                    } else if matches!(key, VK_LEFT | VK_RIGHT) && selected_action.is_some() {
                        pointer_selected = false;
                        if let Some(MenuTarget::Action(idx)) =
                            keyboard_focus(&rows, action_bar.as_ref(), current_focus, key)
                        {
                            selected_action = Some(idx);
                            selected = None;
                            update_action_tooltip(&mut action_tip, selected_action);
                            common::invalidate(hwnd);
                        }
                    } else if matches!(key, VK_RETURN | VK_SPACE | VK_RIGHT) {
                        pointer_selected = false;
                        activate = current_focus;
                    } else if matches!(key, VK_UP | VK_DOWN | VK_HOME | VK_END)
                        || metrics.viewport.is_some() && matches!(key, VK_PRIOR | VK_NEXT)
                    {
                        pointer_selected = false;
                        let next = if matches!(key, VK_PRIOR | VK_NEXT) {
                            metrics.page(&rows, selected, key == VK_NEXT).map(MenuTarget::Row)
                        } else {
                            keyboard_focus(&rows, action_bar.as_ref(), current_focus, key)
                        };
                        selected = match next { Some(MenuTarget::Row(r)) => Some(r), _ => None };
                        selected_action = match next { Some(MenuTarget::Action(a)) => Some(a), _ => None };
                        if let Some(index) = selected {
                            metrics.reveal(&rows, index);
                        } else if let Some(bar) = action_bar.as_ref() {
                            metrics.scroll(&rows, if bar.bottom { isize::MAX } else { isize::MIN });
                        }
                        update_action_tooltip(&mut action_tip, selected_action);
                        common::invalidate(hwnd);
                    }
                }
                WM_TIMER if wparam == 2 => common::invalidate(hwnd),
                WM_TIMER if wparam == 1 => {
                    // The opening timer is armed only after the popup is shown.
                    let now = Instant::now();
                    let playing = if picker.is_some() {
                        let t = now.saturating_duration_since(reveal_start.get()).as_secs_f32()
                            / super::dropdown::REVEAL_DURATION.as_secs_f32();
                        reveal = if t >= 1.0 { 1.0 } else { super::dropdown::split_open(t) };
                        common::invalidate(hwnd);
                        t < 1.0
                    } else {
                        let (next, running) = fade.retarget(
                            1.0, now, luciddesk_window::controls::motion::animations_enabled(),
                            super::animation::MENU_DURATION,
                        );
                        opacity = next;
                        let failed = surface.as_ref().is_some_and(|surface| surface.opacity(opacity).is_err());
                        if failed {
                            done_handler.set(true);
                        }
                        running && !failed
                    };
                    if !playing {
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
                            let hit = pointer_row_styled(
                                &rows,
                                action_bar.as_ref(),
                                metrics,
                                width as f32 / scale,
                                cursor.x as f32 / scale,
                                cursor.y as f32 / scale,
                            );
                            activate = hover.target(&rows, selected, hit).map(MenuTarget::Row);
                        }
                    }
                }
                _ => return None,
            }
            match activate {
                Some(MenuTarget::Action(idx)) => {
                    if let Some(button) = action_bar.as_ref().and_then(|bar| bar.buttons.get(idx))
                        && button.enabled
                    {
                        command_handler.set(button.id);
                        done_handler.set(true);
                    }
                }
                Some(MenuTarget::Row(index)) if rows[index].enabled => {
                    if rows[index].children.is_empty() {
                        if message != WM_KEYDOWN || wparam as u16 != VK_RIGHT {
                            if let Some(popup) = &mut picker {
                                popup.model.current = Some(index);
                            }
                            command_handler.set(rows[index].id);
                            done_handler.set(true);
                        }
                    } else if !child_active_handler.get() {
                        let row_y = row_top_styled(&rows, index, action_bar.as_ref(), metrics);
                        pending_handler.set(Some((index, message == WM_KEYDOWN, row_y)));
                    }
                }
                _ => {}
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
        SetWindowPos(hwnd, HWND_TOPMOST, left, top, width, height, SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        if done.get() {
            return 0;
        }
        let waiting = first_frame.borrow().is_some()
            && SetTimer(hwnd, FIRST_FRAME_TIMER, USER_TIMER_MINIMUM, None) != 0;
        let previous_root = (win11_style && submenu.is_none()).then(|| {
            FILE_MENU_ROOT.replace(Some((hwnd, GetMessageTime() as u32)))
        });
        let mut shown = false;
        let mut message = MSG::default();
        while !done.get() && !root_done.get() {
            if !shown && (!waiting || first_frame.borrow().as_ref().is_none_or(FirstFrame::ready)) {
                shown = true;
                KillTimer(hwnd, FIRST_FRAME_TIMER);
                reveal_clock.set(Instant::now());
                if file_menu {
                    SendMessageW(hwnd, POPUP_SHOW_FILE_MENU, 0, 0);
                }
                // Keep the entire menu tree on the root's foreground HWND.
                SetWindowPos(hwnd, HWND_TOPMOST, left, top, width, height,
                    SWP_SHOWWINDOW | SWP_NOOWNERZORDER | SWP_NOACTIVATE);
                common::invalidate(hwnd);
                if submenu.is_none() {
                    SetForegroundWindow(hwnd);
                    SetFocus(hwnd);
                }
                if win11_style {
                    clear_file_menu_busy_cursor();
                }
                if animate && !file_menu && SetTimer(hwnd, 1, USER_TIMER_MINIMUM, None) == 0 {
                    if picker_anchor.is_some() {
                        SendMessageW(hwnd, POPUP_FINISH_REVEAL, 0, 0);
                    } else {
                        SendMessageW(hwnd, POPUP_OPACITY, 1.0f32.to_bits() as usize, 0);
                    }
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
                if message.message == WM_MOUSEWHEEL {
                    let target = WindowFromPoint(message.pt);
                    if target == hwnd {
                        message.hwnd = hwnd;
                    } else if target == owner || message.hwnd == owner {
                        PostMessageW(owner, WM_MOUSEWHEEL, message.wParam, message.lParam);
                        break;
                    }
                }
                if message.hwnd == owner && message.message == WM_LBUTTONDOWN {
                    DispatchMessageW(&raw const message);
                    break;
                }
                if message.hwnd == hwnd && message.message == WM_TIMER && message.wParam == SUBMENU_AIM_TIMER {
                    KillTimer(hwnd, SUBMENU_AIM_TIMER);
                    let mut point = POINT::default();
                    if aiming && GetCursorPos(&raw mut point) != 0 && WindowFromPoint(point) == owner
                        && ScreenToClient(owner, &raw mut point) != 0
                    {
                        let packed = (point.y << 16) | (point.x & 0xffff);
                        PostMessageW(owner, WM_MOUSEMOVE, 0, packed as isize);
                        break;
                    }
                    aiming = false;
                    continue;
                }
                if aiming && message.hwnd == hwnd && message.message == WM_MOUSEMOVE {
                    KillTimer(hwnd, SUBMENU_AIM_TIMER);
                    aiming = false;
                }
                if message.hwnd == owner && message.message == WM_MOUSEMOVE {
                    let mut point = POINT {
                        x: i32::from((message.lParam as u16).cast_signed()),
                        y: i32::from(((message.lParam >> 16) as u16).cast_signed()),
                    };
                    ClientToScreen(owner, &raw mut point);
                    if (row.left..row.right).contains(&point.x) && (row.top..row.bottom).contains(&point.y) {
                        aim_origin = point;
                        if aiming {
                            KillTimer(hwnd, SUBMENU_AIM_TIMER);
                            aiming = false;
                        }
                        continue;
                    }
                    if metrics.win11 && (row.top..row.bottom).contains(&aim_origin.y)
                        && (row.left..row.right).contains(&aim_origin.x)
                        && approaching_child(aim_origin, point, bounds, (6.0 * scale).round() as i32)
                    {
                        // Do not restart this timer on every move.
                        if !aiming {
                            aiming = SetTimer(hwnd, SUBMENU_AIM_TIMER, SUBMENU_AIM_MS, None) != 0;
                        }
                        if aiming { continue; }
                    }
                    DispatchMessageW(&raw const message);
                    break;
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
            if submenu.is_some()
                && message.hwnd == keyboard_window
                && matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN)
            {
                message.hwnd = hwnd;
            }
            TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
            if !done.get() && !root_done.get() && let Some((index, initial_focus, row_y)) = pending.take() {
                child_active.set(true);
                let row_h = metrics.height;
                let row = RECT { left, right: left + width,
                    top: top + (row_y * scale).round() as i32,
                    bottom: top + ((row_y + row_h) * scale).round() as i32 };
                let child = Submenu {
                    parent_row: row, screen, keyboard_window, root_done, root_button, initial_focus,
                };
                let result = show_level_with_options(
                    hwnd,
                    Placement::Submenu(child),
                    theme,
                    backdrop,
                    child_rows[index].children.clone(),
                    None,
                    show_more_command,
                    metrics.win11,
                );
                child_active.set(false);
                if result != 0 { command.set(result); done.set(true); }
            }
        }
        if let Some(previous) = previous_root {
            FILE_MENU_ROOT.set(previous);
        }
        KillTimer(hwnd, 1);
        KillTimer(hwnd, 2);
        KillTimer(hwnd, SUBMENU_SLIDE_TIMER);
        KillTimer(hwnd, FIRST_FRAME_TIMER);
        KillTimer(hwnd, SUBMENU_AIM_TIMER);
        // Returning focus after a desktop click would clear Explorer's new selection.
        if !external_cancel.get() && submenu.is_none() && message_loop_available && GetForegroundWindow() == hwnd
            && IsWindow(owner) != 0
        {
            // A selected root command belongs to the owner. Destroying the
            // active flyout first can activate an unrelated application.
            SetForegroundWindow(owner);
            SetFocus(owner);
        }
    }
    // Both the last row and Shift+F10 hand off to a synchronous Shell popup.
    // Destroy the flyout before returning: Explorer may not pump our fade timer.
    let expanding = show_more_command == Some(command.get());
    if !external_cancel.get() && !expanding && animate && submenu.is_none() && message_loop_available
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

    #[test]
    #[ignore = "Opens a real Win11-style menu on the interactive desktop"]
    fn show_more_options_destroys_the_flyout_before_returning() {
        let _sta = crate::pane::test_support::apartment();
        let popup = Rc::new(Cell::<HWND>::new(std::ptr::null_mut()));
        let observed = Rc::clone(&popup);
        let owner = windows_window::Window::new("Classic menu handoff")
            .style(WS_POPUP).size(120, 120)
            .on_message(move |raw, msg, _, _| {
                if msg == WM_DESTROY { return Some(0); }
                if msg != WM_TIMER { return None; }
                unsafe {
                    let root = GetFocus();
                    if !root.is_null() && GetWindow(root, GW_OWNER) == raw.cast() {
                        if observed.get().is_null() {
                            observed.set(root);
                            PostMessageW(root, WM_KEYDOWN, VK_END as usize, 0);
                            PostMessageW(root, WM_KEYDOWN, VK_RETURN as usize, 0);
                        } else {
                            PostMessageW(root, WM_CLOSE, 0, 0);
                        }
                    }
                }
                Some(0)
            }).create().unwrap();
        let hwnd = owner.hwnd().cast();
        unsafe { assert_ne!(SetTimer(hwnd, 99, 350, None), 0); }
        let chosen = show_win11_menu(
            hwnd, Anchor::Point(POINT { x: 160, y: 180 }),
            luciddesk_core::PanelTheme::Dark, FlyoutMaterial::Standard(Backdrop::Acrylic),
            None, vec![entry(1, "Open", "", ""), entry(2, "Show more options", "", "")], Some(2),
        );
        unsafe { KillTimer(hwnd, 99); }
        assert_eq!(chosen, 2);
        assert!(!popup.get().is_null());
        // Explorer can block this thread's timers for the entire classic menu.
        assert_eq!(unsafe { IsWindow(popup.get()) }, 0);
        assert!(DISMISSING_POPUPS.with(|popups| popups.borrow().is_empty()));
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
                    let context = pane_entries(&model, false, Some(target));
                    let active_tab = model.active_tab;
                    model.active_tab = target;
                    let pane = pane_entries(&model, false, None);
                    model.active_tab = active_tab;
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
            let rows = pane_entries(&model, false, context.then_some(target));
            println!("count={count} target={index} locked={locked} context={context} expected={expected}");
            let actual = show_entries(owner.hwnd().cast(), Anchor::Point(POINT { x: 100, y: 100 }),
                luciddesk_core::PanelTheme::Dark, FlyoutMaterial::Panel(Backdrop::Acrylic, TextShadow::Auto), rows);
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn pane_actions_follow_state_and_keep_exit_in_tray() {
        let mut model = super::super::tests::test_model("Pane actions");
        let open = pane_entries(&model, false, None);
        model.auto_hide = true;
        model.locked = true;
        model.collapsed = true;
        let locked = pane_entries(&model, true, None);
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
        let mut model = super::super::tests::test_model("Pane kinds");
        assert!(pane_entries(&model, false, None).iter().any(|row| row.id == 40));
        model.tabs = vec![(model.active_tab, "First".into()), (luciddesk_core::PanelId::new(2), "Second".into())];
        let ordinary = pane_entries(&model, false, Some(model.active_tab));
        assert!(ordinary.iter().any(|row| row.id == 39));
        assert!(!ordinary.iter().any(|row| matches!(row.id, 20 | 21 | 24)));
        model.tabs.clear();
        model.folder = Some(std::path::PathBuf::from(r"C:\Data"));
        let folder = pane_entries(&model, false, None);
        assert!(folder.iter().any(|row| row.id == 20));
        assert!(!folder.iter().any(|row| matches!(row.id, 39 | 40)));
    }

    #[test]
    #[ignore = "Opens a real folder item menu on an interactive desktop"]
    fn folder_item_menu_survives_transient_owner_activation() {
        let _sta = crate::pane::test_support::apartment();
        let stage = Rc::new(Cell::new(0));
        let progress = Rc::clone(&stage);
        let peer = windows_window::Window::new("External focus fixture")
            .style(WS_POPUP).size(100, 100)
            .on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0))
            .create().unwrap();
        let other: HWND = peer.hwnd().cast();
        unsafe { ShowWindow(other, SW_SHOWNOACTIVATE); }
        let owner = windows_window::Window::new("Folder menu focus fixture")
            .style(WS_POPUP).size(120, 120)
            .on_message(move |raw, msg, wp, _| {
                const SWITCH_AWAY: u32 = WM_APP + 1;
                const STILL_OPEN: u32 = WM_APP + 2;
                if msg == WM_DESTROY { return Some(0); }
                if !matches!(msg, SWITCH_AWAY | STILL_OPEN) && !(msg == WM_TIMER && wp == 99) {
                    return None;
                }
                let Some((root, _)) = FILE_MENU_ROOT.get() else { return Some(0); };
                let owner = raw.cast();
                unsafe {
                    match msg {
                        WM_TIMER if progress.get() == 0 && IsWindowVisible(root) != 0 => {
                            SetActiveWindow(owner);
                            if GetActiveWindow() != owner {
                                PostMessageW(root, WM_CLOSE, 0, 0);
                                return Some(0);
                            }
                            SetActiveWindow(root);
                            SetFocus(root);
                            progress.set(1);
                            // Queue each step behind the corresponding activation check.
                            PostMessageW(owner, SWITCH_AWAY, 0, 0);
                        }
                        SWITCH_AWAY if GetActiveWindow() == root => {
                            progress.set(2);
                            SetActiveWindow(other);
                            PostMessageW(owner, STILL_OPEN, 0, 0);
                        }
                        STILL_OPEN | SWITCH_AWAY => {
                            progress.set(3);
                            PostMessageW(root, WM_CLOSE, 0, 0);
                        }
                        _ => {}
                    }
                }
                Some(0)
            }).create().unwrap();
        let hwnd = owner.hwnd().cast();
        let item = luciddesk_core::ShellIdentity::FileSystem {
            path: std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
            volume_id: None, file_id: None,
        };
        unsafe {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetForegroundWindow(hwnd);
            assert_ne!(SetTimer(hwnd, 99, 350, None), 0);
        }
        let outcome = super::super::shell_menu::show_modern_items_menu(
            hwnd, Anchor::Point(POINT { x: 180, y: 160 }), &[item],
            luciddesk_core::PanelTheme::Dark, FlyoutMaterial::Standard(Backdrop::Acrylic), true,
        );
        unsafe { KillTimer(hwnd, 99); }
        assert_eq!(stage.get(), 2, "only a lasting switch should dismiss the menu");
        assert_eq!(outcome.unwrap(), super::super::shell_menu::ModernOutcome::Finished {
            rename: false, deleted: false,
        });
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

    #[test]
    fn file_menu_only_resets_wait_and_app_starting_cursors() {
        unsafe {
            let previous = GetCursor();
            let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
            for kind in [IDC_WAIT, IDC_APPSTARTING, IDC_IBEAM, IDC_SIZEWE] {
                let cursor = LoadCursorW(std::ptr::null_mut(), kind);
                SetCursor(cursor);
                clear_file_menu_busy_cursor();
                let actual = GetCursor();
                SetCursor(previous);
                let expected = if kind == IDC_WAIT || kind == IDC_APPSTARTING { arrow } else { cursor };
                assert!(!expected.is_null());
                assert_eq!(actual, expected);
            }
        }
    }

    #[test]
    #[ignore = "Opens nested menus and changes the test thread's cursor"]
    fn file_menu_clears_busy_cursor_without_pointer_motion() {
        let _sta = crate::pane::test_support::apartment();
        let samples = Rc::new(Cell::new([[false; 2]; 2]));
        let observed = Rc::clone(&samples);
        let mut opening_child = false;
        let mut ticks = 0;
        let owner = windows_window::Window::new("Menu cursor test")
            .style(WS_POPUP).size(120, 120)
            .on_message(move |raw, msg, _, _| {
                if msg == WM_DESTROY { return Some(0); }
                if msg != WM_TIMER { return None; }
                unsafe {
                    let root = owned_popup(raw.cast());
                    if root.is_null() { return Some(0); }
                    ticks += 1;
                    if ticks > 12 {
                        PostMessageW(root, WM_CANCELMODE, 0, 0);
                        return Some(0);
                    }
                    let popup = if opening_child { owned_popup(root) } else { root };
                    if popup.is_null() || IsWindowVisible(popup) == 0 { return Some(0); }
                    let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
                    let initial_arrow = GetCursor() == arrow;
                    SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_WAIT));
                    let handled = SendMessageW(popup, WM_SETCURSOR, popup as usize, HTCLIENT as isize);
                    let mut results = observed.get();
                    results[usize::from(opening_child)] = [initial_arrow, handled != 0 && GetCursor() == arrow];
                    observed.set(results);
                    if opening_child {
                        PostMessageW(root, WM_KEYDOWN, VK_RETURN as usize, 0);
                    } else {
                        opening_child = true;
                        SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_APPSTARTING));
                        for key in [VK_HOME, VK_RIGHT] {
                            PostMessageW(root, WM_KEYDOWN, key as usize, 0);
                        }
                    }
                }
                Some(0)
            }).create().unwrap();
        let hwnd = owner.hwnd().cast();
        let mut cascade = entry(1, "Commands", "", "");
        cascade.children.push(entry(3, "Nested", "", ""));
        let previous = unsafe {
            assert_ne!(SetTimer(hwnd, 99, 150, None), 0);
            SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_WAIT))
        };
        let selected = show_win11_menu(
            hwnd, Anchor::Point(POINT { x: 160, y: 180 }),
            luciddesk_core::PanelTheme::Dark, FlyoutMaterial::Standard(Backdrop::Acrylic),
            None, vec![cascade], None,
        );
        unsafe {
            KillTimer(hwnd, 99);
            SetCursor(previous);
        }
        assert_eq!(selected, 3);
        assert_eq!(samples.get(), [[true; 2]; 2], "root and child at show and WM_SETCURSOR");
    }

    #[test]
    #[ignore = "Opens a real menu and submenu on the interactive desktop"]
    fn desktop_input_closes_the_entire_file_menu_without_a_command() {
        let _sta = crate::pane::test_support::apartment();
        let windows = Rc::new(Cell::<(HWND, HWND)>::default());
        let observed = Rc::clone(&windows);
        let mut ticks = 0;
        let owner = windows_window::Window::new("Desktop menu handoff")
            .style(WS_POPUP).size(120, 120)
            .on_message(move |raw, msg, _, _| {
                if msg == WM_DESTROY { return Some(0); }
                if msg != WM_TIMER { return None; }
                ticks += 1;
                unsafe {
                    let root = owned_popup(raw.cast());
                    if root.is_null() { return Some(0); }
                    if ticks > 8 {
                        observed.set((root, std::ptr::null_mut()));
                        PostMessageW(root, WM_CLOSE, 0, 0);
                    } else if observed.get().0.is_null() {
                        observed.set((root, std::ptr::null_mut()));
                        for key in [VK_HOME, VK_RIGHT] {
                            PostMessageW(root, WM_KEYDOWN, key as usize, 0);
                        }
                    } else {
                        let child = owned_popup(root);
                        if !child.is_null() {
                            observed.set((root, child));
                            on_desktop_input(GetMessageTime() as u32);
                        }
                    }
                }
                Some(0)
            }).create().unwrap();
        let hwnd = owner.hwnd().cast();
        let mut cascade = entry(1, "Commands", "", "");
        cascade.children.push(entry(3, "Nested", "", ""));
        unsafe { assert_ne!(SetTimer(hwnd, 99, 250, None), 0); }
        let selected = show_win11_menu(
            hwnd, Anchor::Point(POINT { x: 160, y: 180 }),
            luciddesk_core::PanelTheme::Dark, FlyoutMaterial::Standard(Backdrop::Acrylic),
            None, vec![cascade, entry(2, "Show more options", "", "")], Some(2),
        );
        unsafe { KillTimer(hwnd, 99); }
        assert_eq!(selected, 0);
        let (root, child) = windows.get();
        assert!(!root.is_null() && !child.is_null());
        assert_eq!(unsafe { IsWindow(root) }, 0);
        assert_eq!(unsafe { IsWindow(child) }, 0);
        assert!(FILE_MENU_ROOT.get().is_none());
        assert!(DISMISSING_POPUPS.with(|popups| popups.borrow().is_empty()));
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
                                let scale = common::scale(root);
                                let p = (16.0 * scale) as i32;
                                move_pointer(root, p, p);
                            }
                            observed.set(1);
                        } else if step == 1 && popup != root {
                            assert!(IsWindowVisible(root) != 0);
                            assert_eq!(GetFocus(), root, "opening a submenu must preserve root focus");
                            first_submenu = popup;
                            if switch_on_hover {
                                let scale = common::scale(root);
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
                            // Keyboard opening already selects the first enabled column.
                            PostMessageW(root, WM_KEYDOWN, VK_RETURN as usize, 0);
                            observed.set(4);
                        }
                    }
                    Some(0)
                }).create().unwrap();
            let hwnd = owner.hwnd().cast();
            let mut model = super::super::tests::test_model("Folder columns");
            model.folder = Some(std::env::temp_dir());
            model.list_view = true;
            let parent = pane_entries(&model, false, None).into_iter().find(|entry| entry.id == 24).unwrap();
            let mut other = entry(90, "Other submenu", "", "");
            other.children.push(entry(91, "Choose this", "", ""));
            unsafe { SetTimer(hwnd, 99, 250, None); }
            let result = show_entries(hwnd, Anchor::Point(POINT { x: 100, y: 100 }),
                luciddesk_core::PanelTheme::Dark, FlyoutMaterial::Panel(Backdrop::Acrylic, TextShadow::Auto), vec![parent, other]);
            unsafe { KillTimer(hwnd, 99); }
            assert_eq!(stage.get(), 4);
            assert_eq!(result, if switch_on_hover { 91 } else { 31 });
        }
    }

    #[test]
    #[ignore = "Opens a long menu and a nested cascade on the interactive desktop"]
    fn long_menu_keyboard_scroll_opens_the_last_submenu() {
        let _sta = crate::pane::test_support::apartment();
        let mut sent = false;
        let owner = windows_window::Window::new("Long menu fixture")
            .style(WS_POPUP).size(120, 120)
            .on_message(move |raw, msg, _, _| {
                if msg == WM_DESTROY { return Some(0); }
                if msg != WM_TIMER { return None; }
                unsafe {
                    let root = GetFocus();
                    if !root.is_null() && GetWindow(root, GW_OWNER) == raw.cast() {
                        if sent {
                            PostMessageW(root, WM_CLOSE, 0, 0);
                        } else {
                            sent = true;
                            for key in [VK_NEXT, VK_END, VK_RIGHT, VK_NEXT, VK_END, VK_RETURN] {
                                PostMessageW(root, WM_KEYDOWN, key as usize, 0);
                            }
                        }
                    }
                }
                Some(0)
            }).create().unwrap();
        let mut rows: Vec<_> = (1..=150).map(|id| entry(id, "Command", "", "")).collect();
        rows[149].children = (151..=300).map(|id| entry(id, "Nested", "", "")).collect();
        let hwnd = owner.hwnd().cast();
        unsafe { SetTimer(hwnd, 99, 650, None); }
        let selected = show_win11_menu(
            hwnd, Anchor::Point(POINT { x: 160, y: 180 }),
            luciddesk_core::PanelTheme::Dark, FlyoutMaterial::Standard(Backdrop::Acrylic),
            None, rows, None,
        );
        unsafe { KillTimer(hwnd, 99); }
        assert_eq!(selected, 300);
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
                                let scale = common::scale(hwnd);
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
        let scale = common::scale(hwnd);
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
        let model = super::super::tests::test_model("Menu button");
        assert_eq!(
            show_entries(
                hwnd,
                screen_button(hwnd, bounds, scale),
                luciddesk_core::PanelTheme::Dark,
                FlyoutMaterial::Panel(Backdrop::Acrylic, TextShadow::Auto),
                pane_entries(&model, false, None),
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
        let model = super::super::tests::test_model("Menu resources");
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
                    show_entries(
                        owner,
                        Anchor::Point(POINT { x: 40, y: 40 }),
                        luciddesk_core::PanelTheme::Dark,
                        FlyoutMaterial::Panel(Backdrop::Mica, TextShadow::Auto),
                        pane_entries(&model, false, None),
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
fn button_picker_and_submenu_share_the_control_screen_at_display_edges() {
    for monitor in luciddesk_window::enumerate_monitors() {
        let b = monitor.bounds;
        let bottom = b.y + b.height;
        let anchor = RECT { left: b.x, top: bottom - 32, right: b.x + 180, bottom };
        let picker = Placement::Picker(super::dropdown::Options { anchor, current: Some(1) });
        let button = Placement::Menu(Anchor::Button(anchor));
        let screen = picker.screen().unwrap();
        let done = Cell::new(false);
        let submenu = Placement::Submenu(Submenu {
            parent_row: anchor, screen, keyboard_window: std::ptr::null_mut(), root_done: &done,
            root_button: None, initial_focus: false,
        });
        let area = monitor.work_area;
        for placement in [picker, button, submenu] {
            let screen = placement.screen().unwrap();
            let work = screen.work;
            assert_eq!(screen.dpi, monitor.dpi);
            assert_eq!((work.left, work.top, work.right - work.left, work.bottom - work.top),
                (area.x, area.y, area.width, area.height));
        }
    }
}

#[test]
fn scrolling_keeps_actions_fixed_and_hit_tests_the_visible_commands() {
    let mut rows: Vec<_> = (1..=48).map(|id| entry(id, "Item", "", "")).collect();
    rows[5] = entry(0, "", "", "");
    rows[6].enabled = false;
    rows[12].children.push(entry(100, "Nested", "", ""));
    for bottom in [None, Some(false), Some(true)] {
        let bar = bottom.map(|bottom| ActionBar {
            bottom,
            buttons: vec![ActionButton {
                id: 50, enabled: true, icon: "", svg_icon: None, label: "Copy".into(), shortcut: "",
            }],
        });
        let bar = bar.as_ref();
        let mut metrics = RowMetrics::new(bar, true, 1.5);
        assert!(metrics.scroll_buttons(rows.len()).is_none());
        metrics.constrain(&rows, bar, 300.0);
        assert_eq!(metrics.visible(&rows).start, 0);
        let buttons = metrics.scroll_buttons(rows.len()).unwrap();
        assert_eq!(metrics.button_at(rows.len(), buttons[0].0 + 5.0), None);
        assert_eq!(metrics.button_at(rows.len(), buttons[1].0 + 5.0), Some(1));
        let page = metrics.page(&rows, None, true).unwrap();
        assert!(rows[page].enabled && rows[page].id != 0);
        metrics.scroll(&rows, 3);
        assert_eq!(metrics.visible(&rows).start, 3);
        for index in [12, 47, 0] {
            metrics.reveal(&rows, index);
            assert!(metrics.visible(&rows).contains(&index));
            let top = row_top_styled(&rows, index, bar, metrics);
            assert!(top >= buttons[0].0 + SCROLL_HEIGHT && top + metrics.height <= buttons[1].0 + 0.01);
            let hit = |y| pointer_hit_styled(&rows, bar, metrics, 260.0, 40.0, y);
            assert_eq!(hit(top + 12.0), Some(MenuTarget::Row(index)));
            if let Some(bar) = bar {
                assert_eq!(hit(if bar.bottom { 275.0 } else { 25.0 }), Some(MenuTarget::Action(0)));
            }
        }
        metrics.scroll(&rows, isize::MAX);
        let last = metrics.visible(&rows);
        assert_eq!(last.end, rows.len());
        metrics.scroll(&rows, 1);
        assert_eq!(last, metrics.visible(&rows));
    }
}

#[test]
fn file_menu_click_anchors_and_monitor_edges() {
    let work = RECT { left: 0, top: 0, right: 3840, bottom: 2088 };
    let pos = |x, y| file_menu_origin(POINT { x, y }, (496, 1090), work, 1.5, true);
    assert_eq!(pos(1110, 623), (1110, 623, false));
    assert_eq!(pos(1110, 1440), (1110, 441, true));
    assert_eq!(pos(3800, 2087), (3304, 986, true));
    assert_eq!(pos(3830, 2087), (3332, 986, true));
    let secondary = RECT { left: -1920, top: -1080, right: 0, bottom: -40 };
    let (x, y, bottom) = file_menu_origin(POINT { x: -15, y: -200 }, (496, 1016), secondary, 1.5, true);
    assert_eq!((x, y, bottom), (-511, -1068, true));
}

#[test]
fn diagonal_movement_toward_either_cascade_edge_has_a_grace_period() {
    let origin = POINT { x: 200, y: 420 };
    for sign in [1, -1] {
        let left = if sign == 1 { 360 } else { -160 };
        let child = RECT { left, top: 320, right: left + 200, bottom: 820 };
        let aims = |dx, y| approaching_child(origin, POINT { x: 200 + sign * dx, y }, child, 8);
        assert!(aims(80, 575));
        assert!(aims(80, 370));
        assert!(!aims(-80, 575));
        assert!(!aims(0, 450));
        assert!(!aims(20, 550));
    }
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
    let submenu_left = |row, width, work, scale| submenu_origin(row, (width, 120), work, scale, false).0;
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
fn win11_submenu_slides_from_the_nearer_edge_only_when_animated() {
    let row = Some(RECT { left: 120, right: 616, top: 654, bottom: 702 });
    assert_eq!(submenu_slide_offset(row, 654, 525, true, true), Some(-263));
    assert_eq!(submenu_slide_offset(row, 600, 525, true, true), Some(-263));
    assert_eq!(submenu_slide_offset(row, 177, 525, true, true), Some(263));
    assert_eq!(submenu_slide_offset(row, 654, 196, true, true), Some(-98));
    assert_eq!(submenu_slide_offset(row, 654, 525, true, false), None);
    assert_eq!(submenu_slide_offset(row, 654, 525, false, true), None);
    assert_eq!(submenu_slide_offset(None, 654, 525, true, true), None);
}

#[test]
fn win11_submenu_columns_follow_only_the_current_level() {
    let _sta = crate::pane::test_support::apartment();
    let renderer = Renderer::new().unwrap();
    let width = |rows: &[Entry]| renderer.menu_width_styled(rows, None, true);
    let mut rows = [
        entry(1, "添加到压缩文件并邮寄", "", ""),
        entry(2, "更多选项", "", ""),
    ];
    let plain = width(&rows);
    assert!(plain > width(&rows[1..]));
    rows[1].icon = "\u{e73e}";
    assert_eq!(width(&rows), plain + 28.0);
    rows[1].icon = "";
    rows[0].children = vec![entry(3, "共享对象", "\u{e72d}", "")];
    // Only the chevron belongs to this level. The child's icon stays in the child.
    assert_eq!(width(&rows), plain + 18.0);
    rows[0].children.clear();
    rows[0].trailing = "\u{e70d}".into();
    assert_eq!(width(&rows), plain + 18.0);
    rows[0].trailing = "Ctrl+Shift+C".into();
    assert_eq!(width(&rows), plain + 36.0 + renderer.shared_shortcut_width(&rows));
}

#[test]
fn win11_submenu_uses_compact_width_row_height_and_overlap_gap() {
    let _apartment = crate::pane::test_support::apartment();
    let renderer = Renderer::new().unwrap();
    let sub_rows = [
        entry(1, "Zip 文件", "", ""),
        entry(2, "7z 文件", "", ""),
        entry(3, "TAR 文件", "", ""),
        entry(4, "其他选项", "", ""),
    ];
    let width = renderer.menu_width_styled(&sub_rows, None, true);
    assert!(
        (94.0..96.0).contains(&width),
        "Win11 submenu should tightly fit its labels, got {width}"
    );
    let metrics = RowMetrics::new(None, true, 1.5);
    assert_eq!((metrics.height * 1.5).round(), 47.0);
    let boundary = row_top_styled(&sub_rows, 1, None, metrics);
    for (x, hit) in [(5.9, None), (6.0, Some(1)), (width - 6.0, None)] {
        assert_eq!(pointer_row_styled(&sub_rows, None, metrics, width, x, boundary), hit);
    }
    assert_eq!(pointer_row_styled(&sub_rows, None, metrics, width, 20.0, boundary - 0.1), Some(0));
    assert_eq!(pointer_row_styled(&sub_rows, None, metrics, width, 20.0, boundary), Some(1));
    let cascade = vec![entry(1, "CRC-32", "", ""); 11];
    assert_eq!((flyout_height_styled(&cascade, None, metrics) * 1.5).round(), 525.0);
    let work = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
    for scale in [1.0f32, 1.25, 1.5, 2.0] {
        let parent_row = RECT { left: 100, top: 200, right: 420, bottom: 234 };
        let child_w = (width * scale).round() as i32;
        let overlap = (WIN11_SUBMENU_GAP * scale).round() as i32;
        assert_eq!(
            submenu_origin(parent_row, (child_w, 200), work, scale, true),
            (parent_row.right + overlap, parent_row.top)
        );
        let lower_right = RECT { left: 1500, right: 1900, top: 960, bottom: 1008 };
        assert_eq!(
            submenu_origin(lower_right, (child_w, 525), work, scale, true),
            (lower_right.left - overlap - child_w, work.bottom - 525 - (8.0 * scale).round() as i32)
        );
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
        let mut model = super::tests::test_model("Grid");
        model.fixed_grid = fixed;
        model.free_layout = free;
        let rows = pane_entries(&model, false, None);
        for (id, checked) in [(54, !fixed), (55, !free)] {
            let entry = rows.iter().find(|r| r.id == 22).unwrap().children.iter().find(|r| r.id == id).unwrap();
            assert!(entry.enabled);
            assert_eq!(!entry.icon.is_empty(), checked);
        }
        let sort = rows.iter().find(|r| r.id == 51).unwrap();
        assert_eq!(sort.children.iter().map(|r| r.id).collect::<Vec<_>>(), [60, 61, 62, 63]);
    }
}

#[test]
fn action_bar_layout_and_hit_testing_work_at_top_and_bottom() {
    let rows = [
        entry(10, "Open", "\u{e8e5}", ""),
        entry(0, "", "", ""),
        entry(11, "Properties", "\u{e946}", "Alt+Enter"),
    ];
    let make_bar = |bottom| ActionBar {
        bottom,
        buttons: vec![
            ActionButton { id: 1, enabled: true, icon: "\u{e8c6}", svg_icon: None, label: "Cut".into(), shortcut: "Ctrl+X" },
            ActionButton { id: 2, enabled: false, icon: "\u{e8c8}", svg_icon: None, label: "Copy".into(), shortcut: "Ctrl+C" },
            ActionButton { id: 3, enabled: true, icon: "\u{e74d}", svg_icon: None, label: "Delete".into(), shortcut: "Del" },
        ],
    };
    let width = 260.0;
    for bottom in [false, true] {
        let bar = make_bar(bottom);
        assert!(flyout_height(&rows, Some(&bar)) > flyout_height(&rows, None));
        let height = flyout_height(&rows, Some(&bar));
        let b0 = action_button_rect(&bar, 0, width, height);
        let b1 = action_button_rect(&bar, 1, width, height);
        let b2 = action_button_rect(&bar, 2, width, height);
        assert!(b0.x < b1.x && b1.x < b2.x);
        assert_eq!(pointer_hit(&rows, Some(&bar), width, b0.x + 5.0, b0.y + 5.0), Some(MenuTarget::Action(0)));
        // Disabled button must not hit-test.
        assert_eq!(pointer_hit(&rows, Some(&bar), width, b1.x + 5.0, b1.y + 5.0), None);
        assert_eq!(pointer_hit(&rows, Some(&bar), width, b2.x + 5.0, b2.y + 5.0), Some(MenuTarget::Action(2)));
        let r0_y = row_top_with_bar(&rows, 0, Some(&bar));
        let r2_y = row_top_with_bar(&rows, 2, Some(&bar));
        if bottom {
            assert!(r2_y < b0.y);
        } else {
            assert!(b0.y < r0_y);
        }
        assert_eq!(pointer_hit(&rows, Some(&bar), width, 40.0, r0_y + 10.0), Some(MenuTarget::Row(0)));
        assert_eq!(pointer_hit(&rows, Some(&bar), width, 40.0, r2_y + 10.0), Some(MenuTarget::Row(2)));
    }
}

#[test]
fn keyboard_focus_navigates_seamlessly_between_action_bar_and_rows() {
    let mut disabled = entry(12, "Disabled", "", "");
    disabled.enabled = false;
    let rows = [
        entry(10, "Open", "", ""),
        disabled,
        entry(0, "", "", ""),
        entry(13, "Show more options", "", "Shift+F10"),
    ];
    let bar = ActionBar {
        bottom: false,
        buttons: vec![
            ActionButton { id: 1, enabled: true, icon: "\u{e8c6}", svg_icon: None, label: "Cut".into(), shortcut: "Ctrl+X" },
            ActionButton { id: 2, enabled: false, icon: "\u{e8c8}", svg_icon: None, label: "Copy".into(), shortcut: "Ctrl+C" },
            ActionButton { id: 3, enabled: true, icon: "\u{e74d}", svg_icon: None, label: "Delete".into(), shortcut: "Del" },
        ],
    };

    // Starting at None: Down enters top ActionBar, Right skips disabled button 1 -> button 2, Left wraps back.
    assert_eq!(keyboard_focus(&rows, Some(&bar), None, VK_DOWN), Some(MenuTarget::Action(0)));
    assert_eq!(keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Action(0)), VK_RIGHT), Some(MenuTarget::Action(2)));
    assert_eq!(keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Action(2)), VK_RIGHT), Some(MenuTarget::Action(0)));
    assert_eq!(keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Action(0)), VK_LEFT), Some(MenuTarget::Action(2)));

    // Down from ActionBar enters first enabled row, Down again skips disabled + separator -> row 3, Down wraps to ActionBar.
    assert_eq!(keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Action(2)), VK_DOWN), Some(MenuTarget::Row(0)));
    assert_eq!(keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Row(0)), VK_DOWN), Some(MenuTarget::Row(3)));
    assert_eq!(keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Row(3)), VK_DOWN), Some(MenuTarget::Action(0)));

    // Up from first enabled row returns to ActionBar; Up from ActionBar wraps to last enabled row.
    assert_eq!(keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Row(0)), VK_UP), Some(MenuTarget::Action(0)));
    assert_eq!(keyboard_focus(&rows, Some(&bar), Some(MenuTarget::Action(0)), VK_UP), Some(MenuTarget::Row(3)));
    assert_eq!(keyboard_focus(&rows, Some(&bar), None, VK_HOME), Some(MenuTarget::Action(0)));
    assert_eq!(keyboard_focus(&rows, Some(&bar), None, VK_END), Some(MenuTarget::Row(3)));

    // Bottom bar flips Home/End order cleanly.
    let bottom_bar = ActionBar { bottom: true, ..bar };
    assert_eq!(keyboard_focus(&rows, Some(&bottom_bar), None, VK_DOWN), Some(MenuTarget::Row(0)));
    assert_eq!(keyboard_focus(&rows, Some(&bottom_bar), None, VK_HOME), Some(MenuTarget::Row(0)));
    assert_eq!(keyboard_focus(&rows, Some(&bottom_bar), None, VK_END), Some(MenuTarget::Action(2)));
}

#[test]
fn shift_f10_shortcut_triggers_show_more_options() {
    assert_eq!(shift_f10_matches(VK_F10, true, Some(99)), Some(99));
    assert_eq!(shift_f10_matches(VK_F10, false, Some(99)), None);
    assert_eq!(shift_f10_matches(VK_F10, true, None), None);
    assert_eq!(shift_f10_matches(VK_ESCAPE, true, Some(99)), None);
}

#[test]
fn flyout_with_action_bar_and_bitmap_icons_renders_colored_icons_and_bar() {
    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();
    // Solid bright green 16x16 premultiplied BGRA32 icon (B=0, G=255, R=0, A=255)
    let mut green = Vec::with_capacity(16 * 16 * 4);
    for _ in 0..(16 * 16) {
        green.extend_from_slice(&[0, 255, 0, 255]);
    }
    let mut open_row = entry(10, "Open", "\u{e8e5}", "");
    open_row.bold = true;
    let mut ext_row = entry(11, "NanaZip", "", "");
    ext_row.bitmap = Some(BitmapIcon {
        width: 16,
        height: 16,
        bgra: std::sync::Arc::from(green),
    });
    let rows = [
        open_row,
        entry(0, "", "", ""),
        ext_row,
        entry(12, "Show more options", "\u{e712}", "Shift+F10"),
    ];
    let bar = ActionBar {
        bottom: false,
        buttons: vec![
            ActionButton { id: 1, enabled: true, icon: "\u{e8c6}", svg_icon: Some("windows.cut.svg"), label: "Cut".into(), shortcut: "Ctrl+X" },
            ActionButton { id: 2, enabled: true, icon: "\u{e8c8}", svg_icon: Some("windows.copy.svg"), label: "Copy".into(), shortcut: "Ctrl+C" },
            ActionButton { id: 3, enabled: true, icon: "\u{e8ac}", svg_icon: Some("windows.rename.svg"), label: "Rename".into(), shortcut: "F2" },
            ActionButton { id: 4, enabled: false, icon: "\u{e72d}", svg_icon: Some("Windows.ModernShare.svg"), label: "Share".into(), shortcut: "" },
            ActionButton { id: 5, enabled: true, icon: "\u{e74d}", svg_icon: Some("windows.recycle.svg"), label: "Delete".into(), shortcut: "Del" },
        ],
    };

    assert!(has_leading_column(&rows));
    let width_dip = renderer.menu_width_with_bar(&rows, Some(&bar));
    let height_dip = flyout_height(&rows, Some(&bar));
    assert_eq!(action_bar_min_width(&bar), 330.0);
    assert_eq!(flyout_pixel_size(330.0, 726.0, 1.5, true), (496, 1090));
    assert_eq!(action_bar_divider_y(height_dip, &bar), 60.0);
    assert_eq!(row_top_with_bar(&rows, 0, Some(&bar)), 64.0);
    assert_eq!(row_top_with_bar(&rows, 2, Some(&bar)), 105.0);
    let width = width_dip.round() as u32;
    let height = height_dip.round() as u32;

    for dark in [true, false] {
        let pixels = renderer
            .flyout_with_bar(width, height, 1.0, &rows, Some(0), Some(&bar), Some(1), false, dark)
            .unwrap();
        assert_eq!(pixels.len(), (width * height * 4) as usize);

        let rim = (width / 2 * 4) as usize;
        let expected = if dark { 51 } else { 36 };
        assert!(pixels[rim + 3].abs_diff(expected) <= 2, "outer rim should expose the scene");
        assert_eq!(pixels[rim + width as usize * 4 + 3], 255, "opaque fallback fill");
        // Verify the bright green bitmap icon was rendered inside row 2's leading 16x16 icon slot.
        let ext_top = row_top_with_bar(&rows, 2, Some(&bar)).round() as u32;
        let icon_y = ext_top + ((WIN11_ROW_HEIGHT - 16.0) * 0.5).round() as u32 + 8;
        let icon_x = 14 + 8;
        let offset = ((icon_y * width + icon_x) * 4) as usize;
        let px = &pixels[offset..offset + 4];
        assert!(
            px[1] > 200 && px[0] < 40 && px[2] < 40 && px[3] > 200,
            "expected crisp green bitmap icon at ({icon_x},{icon_y}), got BGRA={px:?} (dark={dark})"
        );
        // Verify labeled action bar renders text pixels in the bottom half of the first button.
        let b0 = action_button_rect(&bar, 0, width_dip, height_dip);
        let label_y0 = (b0.y + 27.0).round() as usize;
        let label_y1 = (b0.y + 45.0).round() as usize;
        let label_x0 = (b0.x + 2.0).round() as usize;
        let label_x1 = (b0.x + b0.width - 2.0).round() as usize;
        let bg_sample = &pixels[(((b0.y + 1.0) as usize * width as usize + (b0.x + 1.0) as usize) * 4)
            ..(((b0.y + 1.0) as usize * width as usize + (b0.x + 1.0) as usize) * 4 + 4)];
        let has_label_ink = (label_y0..label_y1).any(|y| {
            (label_x0..label_x1).any(|x| {
                let o = (y * width as usize + x) * 4;
                pixels[o].abs_diff(bg_sample[0]) > 25
                    || pixels[o + 1].abs_diff(bg_sample[1]) > 25
                    || pixels[o + 2].abs_diff(bg_sample[2]) > 25
            })
        });
        assert!(has_label_ink, "expected labeled action bar text ink in button 0 (dark={dark})");
    }
}

#[test]
fn win11_shortcuts_left_align_in_shared_column_without_truncation() {
    let _sta = crate::pane::test_support::apartment();
    let mut renderer = Renderer::new().unwrap();
    let rows = [
        entry(1, "打开", "", "Enter"),
        entry(2, "复制文件地址", "", "Ctrl+Shift+C"),
        entry(3, "属性", "", "Alt+Enter"),
    ];
    let bar = ActionBar {
        bottom: false,
        buttons: vec![
            ActionButton { id: 10, enabled: true, icon: "\u{e8c6}", svg_icon: Some("windows.cut.svg"), label: "剪切".into(), shortcut: "Ctrl+X" },
            ActionButton { id: 11, enabled: true, icon: "\u{e8c8}", svg_icon: Some("windows.copy.svg"), label: "复制".into(), shortcut: "Ctrl+C" },
            ActionButton { id: 12, enabled: true, icon: "\u{e8ac}", svg_icon: Some("windows.rename.svg"), label: "重命名".into(), shortcut: "F2" },
            ActionButton { id: 13, enabled: true, icon: "\u{e72d}", svg_icon: Some("Windows.ModernShare.svg"), label: "共享".into(), shortcut: "" },
            ActionButton { id: 14, enabled: true, icon: "\u{e74d}", svg_icon: Some("windows.recycle.svg"), label: "删除".into(), shortcut: "Del" },
        ],
    };

    let shared_col = renderer.shared_shortcut_width(&rows);
    // "Ctrl+Shift+C" at 12 DIP is ~68-76px wide; shared column must exceed 64px so it never clips.
    assert!(shared_col >= 64.0, "shared shortcut column too narrow: {shared_col}");
    let width_dip = renderer.menu_width_with_bar(&rows, Some(&bar));
    let height_dip = flyout_height(&rows, Some(&bar));
    let width = width_dip.round() as u32;
    let height = height_dip.round() as u32;

    let pixels = renderer
        .flyout_with_bar(width, height, 1.0, &rows, None, Some(&bar), None, false, true)
        .unwrap();

    // Find leftmost ink X inside the right-hand shortcut column for each of the 3 rows.
    let col_x0 = (width_dip - shared_col - 16.0).floor().max(0.0) as usize;
    let col_x1 = (width_dip - 12.0).ceil().min(width as f32) as usize;
    let bg_off = ((4 * width + 10) * 4) as usize;
    let bg = &pixels[bg_off..bg_off + 4];
    let mut first_xs = Vec::new();
    for idx in 0..rows.len() {
        let top = row_top_with_bar(&rows, idx, Some(&bar)).round() as usize;
        let bottom = (top + WIN11_ROW_HEIGHT as usize).min(height as usize);
        let first_x = (col_x0..col_x1)
            .find(|&x| {
                (top..bottom).any(|y| {
                    let o = (y * width as usize + x) * 4;
                    pixels[o].abs_diff(bg[0]) > 20
                        || pixels[o + 1].abs_diff(bg[1]) > 20
                        || pixels[o + 2].abs_diff(bg[2]) > 20
                })
            })
            .unwrap_or_else(|| panic!("no shortcut ink rendered in row {idx}"));
        first_xs.push(first_x);
    }
    // Left-aligned shared column: Enter, Ctrl+Shift+C, and Alt+Enter must align at the same X!
    let min_x = *first_xs.iter().min().unwrap();
    let max_x = *first_xs.iter().max().unwrap();
    assert!(
        max_x - min_x <= 3,
        "shortcuts are not left-aligned in a shared column: first_xs={first_xs:?}"
    );
    // Win11 native font check
    assert_eq!(super::fonts::win11_menu_family(), "Segoe UI Variable Text");
}
