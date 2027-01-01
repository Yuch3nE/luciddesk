//! WinUI-inspired composition flyout using the owning pane's material.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
use super::window::common;
use luciddesk_core::{Backdrop, PanelTheme, TextShadow, TextShadowStyle};
use luciddesk_window::PlacementScreen;
use std::cell::Cell;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::ClientToScreen,
    UI::{
        Input::KeyboardAndMouse::{
            VK_DOWN, VK_END, VK_ESCAPE, VK_F10, VK_HOME, VK_LEFT, VK_RIGHT, VK_UP,
        },
        WindowsAndMessaging::{MSG, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN},
    },
};

pub(super) mod panel;
pub(super) use panel::pane_entries;
mod popup;
pub(super) mod shadow;
#[cfg(test)]
pub(super) use popup::POPUP_FINISH_REVEAL;
pub(super) use popup::{clear_dismissing_popups, on_desktop_input};
mod viewport;

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(super) use tests::{flyout_height, row_top, row_top_with_bar};

pub(super) use viewport::SCROLL_HEIGHT;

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

impl ActionBar {
    fn button_width(&self, width: f32) -> f32 {
        (width - 2.0 * ACTION_BAR_INSET).max(ACTION_BUTTON_WIDTH) / self.buttons.len().max(1) as f32
    }
}

#[derive(Clone, Default)]
pub struct Entry {
    pub id: i32,
    pub enabled: bool,
    pub label: std::borrow::Cow<'static, str>,
    pub icon: &'static str,
    pub svg_icon: Option<&'static str>,
    pub bitmap: Option<luciddesk_shell::MenuBitmap>,
    pub bold: bool,
    pub trailing: std::borrow::Cow<'static, str>,
    pub children: Vec<Entry>,
    checkable: bool,
    trailing_icon_slot: bool,
}
impl Entry {
    fn selectable(&self) -> bool {
        self.enabled && self.id != 0
    }

    pub fn trailing_is_icon(&self) -> bool {
        self.trailing
            .chars()
            .next()
            .is_some_and(|ch| ('\u{e000}'..='\u{f8ff}').contains(&ch))
    }

    pub(super) fn has_trailing_icon_slot(&self) -> bool {
        !self.children.is_empty() || self.trailing_icon_slot || self.trailing_is_icon()
    }

    pub fn trailing_width(&self) -> f32 {
        if self.has_trailing_icon_slot() {
            24.0
        } else if self.trailing.is_empty() {
            0.0
        } else if self.trailing.len() > 14 {
            128.0
        } else if self.trailing.len() > 8 {
            96.0
        } else {
            68.0
        }
    }
}

pub(super) fn has_leading_column(rows: &[Entry]) -> bool {
    rows.iter().any(|row| {
        row.id != 0
            && (row.checkable
                || !row.icon.is_empty()
                || row.svg_icon.is_some()
                || row.bitmap.is_some())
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
pub(super) use luciddesk_ui::control_style::CLOSE_ICON;
pub(super) const CORNER_RADIUS: f32 = luciddesk_ui::control_style::WINDOW_RADIUS;
pub(super) const WIN11_BORDER_WIDTH: f32 = 1.0;
const SUBMENU_GAP: f32 = 4.0;
const WIN11_SUBMENU_GAP: f32 = -6.5;

fn submenu_slide_offset(
    parent: Option<RECT>,
    top: i32,
    height: i32,
    win11: bool,
    animate: bool,
) -> Option<i32> {
    let row = parent.filter(|_| win11 && animate && height > 0)?;
    // A cascade constrained by the bottom of the work area may open upward.
    let bottom = i64::from(top) + i64::from(height);
    let from_bottom = (bottom - i64::from(row.bottom)).abs() < i64::from(row.top.abs_diff(top));
    // Explorer's first visible frame already shows the bottom half of the list.
    let distance = height / 2 + height % 2;
    Some(if from_bottom { distance } else { -distance })
}

// Keep the cascade alive only while the pointer travels inside the triangle
// from its last position in the parent row to the child's near edge.
fn approaching_child(origin: POINT, point: POINT, child: RECT, tolerance: i32) -> bool {
    let edge = if origin.x < child.left {
        child.left
    } else {
        child.right
    };
    // Each difference may span the entire signed coordinate range. Their
    // cross products can exceed i64 even though each point fits in i32.
    let dx = i128::from(edge) - i128::from(origin.x);
    let travel = i128::from(point.x) - i128::from(origin.x);
    if dx == 0 || travel.signum() != dx.signum() || travel.abs() > dx.abs() {
        return false;
    }
    let origin_y = i128::from(origin.y);
    let tolerance = i128::from(tolerance);
    let projected = (i128::from(point.y) - origin_y) * dx.abs();
    let low = (i128::from(child.top) - tolerance - origin_y) * travel.abs();
    let high = (i128::from(child.bottom) + tolerance - origin_y) * travel.abs();
    (low..=high).contains(&projected)
}

fn submenu_origin(row: RECT, size: (i32, i32), work: RECT, scale: f32, win11: bool) -> (i32, i32) {
    let gap_dip = if win11 {
        WIN11_SUBMENU_GAP
    } else {
        SUBMENU_GAP
    };
    let gap = i64::from((gap_dip * scale).round() as i32);
    let limits = menu_limits(size, work, scale);
    let right_side = i64::from(row.right) + gap;
    let left_side = i64::from(row.left) - gap - i64::from(size.0);
    let left = if right_side <= limits.right {
        right_side
    } else if left_side >= limits.left
        || i64::from(row.left) - i64::from(work.left) >= i64::from(work.right) - i64::from(row.right)
    {
        left_side
    } else {
        right_side
    };
    let top = i64::from(row.top) - if win11 { 0 } else { gap };
    limits.clamp(left, top)
}

/// Snap the submenu pitch before accumulating rows. A fractional pixel per
/// item otherwise shifts the last rows away from the native cascade.
#[derive(Clone, Copy)]
pub(super) struct RowMetrics {
    pub win11: bool,
    pub height: f32,
    pub menu_height: f32,
    padding: f32,
    pub(super) separator: f32,
    pub(super) scale: f32,
    viewport: Option<viewport::Viewport>,
}

impl RowMetrics {
    pub fn new(rows: &[Entry], bar: Option<&ActionBar>, win11: bool, scale: f32) -> Self {
        let root = bar.is_some_and(|b| !b.buttons.is_empty());
        let win11 = win11 || root;
        let (height, padding) = if root {
            (WIN11_ROW_HEIGHT, 4.0)
        } else if win11 {
            (
                (WIN11_SUBMENU_ROW_HEIGHT * scale).round() / scale,
                WIN11_SUBMENU_PADDING,
            )
        } else {
            (ROW_HEIGHT, 4.0)
        };
        let separator = if win11 {
            (WIN11_SEPARATOR_HEIGHT * scale).round() / scale
        } else {
            7.0
        };
        let mut metrics = Self {
            win11,
            height,
            padding,
            separator,
            scale,
            menu_height: 0.0,
            viewport: None,
        };
        // Rows are immutable for this level. Count separators once, including
        // for a bottom toolbar whose position depends on the entire height.
        let dividers = rows.iter().filter(|row| row.id == 0).count();
        metrics.menu_height = metrics.span(rows.len(), dividers) + padding;
        if root {
            metrics.menu_height += ACTION_BAR_HEIGHT;
            metrics.menu_height += ACTION_BAR_DIVIDER;
        }
        metrics
    }

    pub(super) fn snap(self, dip: f32) -> f32 {
        (dip * self.scale).round() / self.scale
    }

    fn span(self, count: usize, dividers: usize) -> f32 {
        self.padding + (count - dividers) as f32 * self.height + dividers as f32 * self.separator
    }

    fn row_top(self, count: usize, dividers: usize, bar: Option<&ActionBar>) -> f32 {
        let base = self.span(count, dividers)
            + if self.viewport.is_some() {
                SCROLL_HEIGHT
            } else {
                0.0
            };
        if bar.is_some_and(|b| !b.buttons.is_empty() && !b.bottom) {
            ACTION_BAR_HEIGHT + ACTION_BAR_DIVIDER + base
        } else if bar.is_some_and(|b| b.bottom) && self.viewport.is_none() {
            // A mirrored strip leaves half its physical divider at the leading edge.
            base + (self.scale.round() * 0.5).floor() / self.scale
        } else {
            base
        }
    }

    /// Share the same geometry across painting and hit testing. Count separators
    /// once per pass and preserve the original rounding at fractional DPI.
    pub(super) fn positioned_rows(
        self,
        rows: &[Entry],
        bar: Option<&ActionBar>,
    ) -> impl Iterator<Item = (usize, f32)> {
        let mut dividers = 0;
        self.visible(rows).enumerate().map(move |(count, index)| {
            let top = self.row_top(count, dividers, bar);
            dividers += usize::from(rows[index].id == 0);
            (index, top)
        })
    }
}

fn row_top_styled(
    rows: &[Entry],
    index: usize,
    bar: Option<&ActionBar>,
    metrics: RowMetrics,
) -> f32 {
    let preceding = &rows[metrics.visible(rows).start..index];
    let dividers = preceding.iter().filter(|row| row.id == 0).count();
    metrics.row_top(preceding.len(), dividers, bar)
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
    let step = bar.button_width(menu_width);
    let x = ACTION_BAR_INSET + index as f32 * step;
    let y = action_bar_top(height, bar) + (ACTION_BAR_HEIGHT - ACTION_BUTTON_HEIGHT) * 0.5;
    luciddesk_core::RectDip::from_bounds(x, y, step, ACTION_BUTTON_HEIGHT)
}

pub(super) fn action_bar_separator_x(bar: &ActionBar, index: usize, menu_width: f32) -> f32 {
    ACTION_BAR_INSET + (index + 1) as f32 * bar.button_width(menu_width)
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
    let inset = if metrics.win11 {
        WIN11_HOVER_INSET
    } else {
        5.0
    };
    if !(inset..width - inset).contains(&x) {
        return None;
    }
    for (index, top) in metrics.positioned_rows(rows, bar) {
        if top > y {
            break;
        }
        let row = &rows[index];
        // At fractional DPI adjacent ranges can overlap by a rounding unit.
        // A disabled row must not mask the enabled row at that boundary.
        if row.selectable() && y >= top && y < top + metrics.height {
            return Some(index);
        }
    }
    None
}

fn pointer_action(
    height: f32,
    bar: Option<&ActionBar>,
    width: f32,
    x: f32,
    y: f32,
) -> Option<usize> {
    let bar = bar?;
    bar.buttons.iter().enumerate().find_map(|(index, button)| {
        if !button.enabled {
            return None;
        }
        let rect = action_button_rect(bar, index, width, height);
        (x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height)
            .then_some(index)
    })
}

fn pointer_hit_styled(
    rows: &[Entry],
    bar: Option<&ActionBar>,
    metrics: RowMetrics,
    width: f32,
    x: f32,
    y: f32,
) -> Option<MenuTarget> {
    if let Some(action) = pointer_action(metrics.menu_height, bar, width, x, y) {
        return Some(MenuTarget::Action(action));
    }
    pointer_row_styled(rows, bar, metrics, width, x, y).map(MenuTarget::Row)
}

// A single wrap around the slice, even when every entry is disabled.
fn cycle_enabled<T>(
    items: &[T],
    selected: Option<usize>,
    forward: bool,
    enabled: impl Fn(&T) -> bool,
) -> Option<usize> {
    let end = items.len();
    let pivot = selected.map_or(0, |i| i.saturating_add(usize::from(forward)).min(end));
    let selectable = |&i: &usize| enabled(&items[i]);
    if forward {
        (pivot..end).chain(0..pivot).find(selectable)
    } else {
        (0..pivot).rev().chain((pivot..end).rev()).find(selectable)
    }
}

fn keyboard_focus(
    rows: &[Entry],
    bar: Option<&ActionBar>,
    current: Option<MenuTarget>,
    key: u16,
) -> Option<MenuTarget> {
    use MenuTarget::{Action, Row};
    let Some((bar, first)) = bar.and_then(|bar| {
        bar.buttons
            .iter()
            .position(|b| b.enabled)
            .map(|i| (bar, Action(i)))
    }) else {
        let row = match current {
            Some(Row(i)) => Some(i),
            _ => None,
        };
        return keyboard_selection(rows, row, key).map(Row);
    };
    let last = || bar.buttons.iter().rposition(|b| b.enabled).map(Action);
    let first_row = || keyboard_selection(rows, None, VK_HOME).map(Row);
    let last_row = || keyboard_selection(rows, None, VK_END).map(Row);

    // Home and End follow the visual order. Vertical navigation treats the
    // toolbar as one row, while left and right move between enabled actions.
    match (key, current) {
        (VK_LEFT | VK_RIGHT, Some(Action(i))) => {
            cycle_enabled(&bar.buttons, Some(i), key == VK_RIGHT, |b| b.enabled).map(Action)
        }
        (VK_LEFT, None) => last(),
        (VK_RIGHT, None) => Some(first),
        (VK_HOME, _) | (VK_DOWN, None) => {
            if bar.bottom {
                first_row().or(Some(first))
            } else {
                Some(first)
            }
        }
        (VK_END, _) | (VK_UP, None) => {
            if bar.bottom {
                last()
            } else {
                last_row().or_else(last)
            }
        }
        (VK_DOWN, Some(Action(_))) => first_row().or(Some(first)),
        (VK_UP, Some(Action(_))) => last_row().or_else(last),
        (VK_DOWN, Some(Row(_))) if current == last_row() => Some(first),
        (VK_UP, Some(Row(_))) if current == first_row() => Some(first),
        (VK_DOWN | VK_UP, Some(Row(i))) => keyboard_selection(rows, Some(i), key).map(Row),
        _ => current,
    }
}

fn shift_f10_matches(key: u16, shift_down: bool, shift_f10_command: Option<i32>) -> Option<i32> {
    shift_f10_command.filter(|_| key == VK_F10 && shift_down)
}

#[derive(Clone, Copy)]
struct SubmenuHover {
    row: usize,
    timer: usize,
}

impl SubmenuHover {
    fn target(
        self,
        rows: &[Entry],
        selected: Option<usize>,
        under_pointer: Option<usize>,
    ) -> Option<usize> {
        (selected == Some(self.row)
            && under_pointer == Some(self.row)
            && rows
                .get(self.row)
                .is_some_and(|row| row.enabled && !row.children.is_empty()))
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
        ..Entry::default()
    }
}

pub(super) fn check_entry(
    id: i32,
    label: impl Into<std::borrow::Cow<'static, str>>,
    checked: bool,
) -> Entry {
    Entry {
        checkable: true,
        ..entry(
            id,
            label,
            if checked {
                super::control_style::CHECK_MARK
            } else {
                ""
            },
            "",
        )
    }
}

// Skip disabled commands and separators without allocating on every key.
fn keyboard_selection(rows: &[Entry], selected: Option<usize>, key: u16) -> Option<usize> {
    match key {
        VK_HOME => rows.iter().position(Entry::selectable),
        VK_END => rows.iter().rposition(Entry::selectable),
        VK_DOWN | VK_UP => cycle_enabled(rows, selected, key == VK_DOWN, Entry::selectable),
        _ => selected,
    }
}

/// Only the owning panel's resolved values cross the deferred menu boundary.
#[derive(Clone, Copy, Default)]
pub(super) struct MenuInk {
    pub adaptive: Option<(bool, f32)>,
    pub protection: f32,
}

// Carry the root's policy through submenus. Never sample the popup's surroundings.
#[derive(Clone, Copy)]
pub(super) enum FlyoutMaterial {
    Panel {
        material: Backdrop,
        mode: TextShadow,
        style: TextShadowStyle,
    },
    Immersive {
        theme: PanelTheme,
        material: Backdrop,
        light_text: bool,
        scrim: f32,
        mode: TextShadow,
        style: TextShadowStyle,
        shadow: f32,
    },
    Standard(Backdrop),
    Picker(Backdrop),
}

impl FlyoutMaterial {
    pub(super) fn panel(model: &super::GroupModel, source: impl FnOnce() -> MenuInk) -> Self {
        if super::interface_flags::immersive_menu() {
            return Self::immersive(model, source());
        }
        Self::Panel {
            material: model.backdrop.base(),
            mode: model.options.text_shadow,
            style: model.options.text_shadow_style,
        }
    }

    fn immersive(model: &super::GroupModel, source: MenuInk) -> Self {
        use luciddesk_core::{AdaptiveText, PanelText};
        let options = &model.options;
        let material = model.backdrop;
        let mut contrast = super::theme::panel_contrast(material, model.dark, options.text, true);
        let mut sampled_shadow = None;
        if options.text_protection {
            contrast.scrim = contrast.scrim.max(source.protection);
        } else {
            contrast.scrim = 0.;
            if options.text == PanelText::Auto && options.adaptive_text != AdaptiveText::Off
                && let Some((light, opacity)) = source.adaptive
            {
                contrast.light_text = light;
                sampled_shadow = Some(opacity);
            }
        }
        let mode = options.text_shadow;
        // FlyoutShadow applies the manual dark-ink attenuation at draw time.
        let shadow = if mode == TextShadow::Auto {
            sampled_shadow.unwrap_or_else(|| super::theme::panel_shadow_opacity(
                mode, material, contrast.light_text, options.text_protection, contrast.scrim,
            ))
        } else {
            mode.opacity(material)
        };
        Self::Immersive {
            theme: model.theme,
            material,
            light_text: contrast.light_text,
            scrim: contrast.scrim,
            mode,
            style: options.text_shadow_style,
            shadow,
        }
    }

    // Only immersive flyouts borrow the source panel's palette. The classic
    // shell fallback keeps the app theme even after a Win11 flyout.
    fn popup_theme(self, app_theme: PanelTheme) -> PanelTheme {
        match self {
            Self::Immersive { theme, .. } => theme,
            _ => app_theme,
        }
    }

    fn immersive_ink(self) -> Option<super::theme::PanelContrast> {
        match self {
            Self::Immersive { light_text, scrim, .. } => Some(super::theme::PanelContrast { light_text, scrim }),
            _ => None,
        }
    }

    pub(super) fn floating_glass(self) -> super::backdrop::FloatingGlass {
        use super::backdrop::FloatingGlass;
        match self {
            Self::Panel { .. } => FloatingGlass::Menu,
            Self::Immersive { .. } => FloatingGlass::Immersive,
            Self::Standard(_) | Self::Picker(_) => FloatingGlass::Window,
        }
    }

    fn shadow_opacity(self) -> f32 {
        match self {
            Self::Immersive { shadow, .. } => shadow,
            Self::Panel { material, mode: TextShadow::Auto, .. }
                if material.base() == Backdrop::LiquidGlass => TextShadow::Auto.opacity(Backdrop::LiquidGlass) * 0.65,
            Self::Panel { mode: TextShadow::On, material, .. } => TextShadow::On.opacity(material),
            _ => 0.0,
        }
    }

    fn text_shadow(self) -> super::render::FlyoutShadow {
        match self {
            Self::Panel { mode, style, .. } | Self::Immersive { mode, style, .. } => {
                super::render::FlyoutShadow::new(mode, self.shadow_opacity(), style)
            }
            Self::Standard(_) | Self::Picker(_) => Default::default(),
        }
    }

    fn resolve(self, dark: bool) -> Backdrop {
        match self {
            Self::Immersive { material, .. } => material,
            Self::Panel { material, .. } | Self::Standard(material) => match material.base() {
                Backdrop::Solid { .. } => Backdrop::Solid {
                    color: luciddesk_ui::control_style::Palette::for_theme(dark).flyout,
                    opacity: if matches!(self, Self::Panel { .. }) { 0.96 } else { 0.85 },
                },
                Backdrop::Translucent { .. } => Backdrop::Translucent { opacity: 1.0 },
                other => other,
            },
            Self::Picker(material) => match material.base() {
                Backdrop::Solid { .. } => Backdrop::Solid {
                    color: luciddesk_ui::control_style::Palette::for_theme(dark).flyout,
                    opacity: 0.96,
                },
                Backdrop::Translucent { .. } => Backdrop::Acrylic,
                other => other,
            },
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Anchor {
    Point(POINT),
    Button(RECT),
}

impl Anchor {
    pub(super) fn point(self) -> POINT {
        match self {
            Self::Point(point) => point,
            Self::Button(rect) => POINT {
                x: rect.right,
                y: rect.bottom,
            },
        }
    }
}

pub(super) fn screen_button(owner: HWND, bounds: luciddesk_core::RectDip, scale: f32) -> Anchor {
    let mut origin = POINT::default();
    unsafe {
        ClientToScreen(owner, &raw mut origin);
    }
    Anchor::Button(RECT {
        left: origin.x.saturating_add((bounds.x * scale).round() as i32),
        top: origin.y.saturating_add((bounds.y * scale).round() as i32),
        right: origin.x.saturating_add(((bounds.x + bounds.width) * scale).round() as i32),
        bottom: origin.y.saturating_add(((bounds.y + bounds.height) * scale).round() as i32),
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

// An off-screen candidate can exceed Win32's range before we decide
// which side to open on. Narrow only after fitting to the work area.
struct MenuLimits {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

impl MenuLimits {
    fn clamp(&self, left: i64, top: i64) -> (i32, i32) {
        (left.clamp(self.left, self.right) as i32, top.clamp(self.top, self.bottom) as i32)
    }
}

fn menu_limits((width, height): (i32, i32), work: RECT, scale: f32) -> MenuLimits {
    let margin = i64::from((8.0 * scale).round() as i32).max(0);
    let axis = |start: i32, end: i32, size: i32| {
        let start = i64::from(start);
        let room = (i64::from(end) - start - i64::from(size.max(0))).max(0);
        let inset = margin.min(room / 2);
        (start + inset, start + room - inset)
    };
    let (left, right) = axis(work.left, work.right, width);
    let (top, bottom) = axis(work.top, work.bottom, height);
    MenuLimits { left, top, right, bottom }
}

fn standard_menu_origin(
    anchor: Anchor,
    (width, height): (i32, i32),
    work: RECT,
    scale: f32,
) -> (i32, i32) {
    let limits = menu_limits((width, height), work, scale);
    let gap = i64::from((SUBMENU_GAP * scale).round() as i32);
    let (left, top_edge, bottom_edge) = match anchor {
        Anchor::Point(point) => (i64::from(point.x), i64::from(point.y), i64::from(point.y)),
        Anchor::Button(rect) => (
            i64::from(rect.right) - i64::from(width), i64::from(rect.top), i64::from(rect.bottom),
        ),
    };
    let below = bottom_edge + gap;
    let above = top_edge - gap - i64::from(height);
    let top = if below > limits.bottom
        && (above >= limits.top || top_edge - i64::from(work.top) > i64::from(work.bottom) - bottom_edge)
    {
        above
    } else {
        below
    };
    limits.clamp(left, top)
}

fn file_menu_origin(
    point: POINT,
    size: (i32, i32),
    work: RECT,
    scale: f32,
    has_bar: bool,
) -> (i32, i32, bool) {
    let limits = menu_limits(size, work, scale);
    let (x, y) = (i64::from(point.x), i64::from(point.y));
    let left = if x > limits.right && x - i64::from(size.0) >= limits.left {
        x - i64::from(size.0)
    } else {
        x
    };
    // Explorer aligns the top edge with the click when opening down. When
    // opening up, the divider above the mirrored strip sits at the click.
    let strip = if has_bar {
        ((ACTION_BAR_HEIGHT + ACTION_BAR_DIVIDER) * scale + 0.5 * scale.round()).round() as i32
    } else {
        0
    };
    let above = y - i64::from(size.1) + i64::from(strip);
    let flip = y > limits.bottom
        && (above >= limits.top || y - i64::from(work.top) > i64::from(work.bottom) - y);
    let (left, top) = limits.clamp(left, if flip { above } else { y });
    (left, top, flip)
}

fn tray_menu_origin(
    anchor: POINT,
    (width, height): (i32, i32),
    work: RECT,
    scale: f32,
) -> (i32, i32) {
    let gap = i64::from((SUBMENU_GAP * scale).round() as i32);
    let limits = menu_limits((width, height), work, scale);
    let above = i64::from(anchor.y) - gap - i64::from(height);
    let top = if above >= limits.top { above } else { i64::from(anchor.y) + gap };
    limits.clamp(i64::from(anchor.x), top)
}

pub(super) fn show_entries(
    owner: HWND,
    anchor: Anchor,
    theme: PanelTheme,
    backdrop: FlyoutMaterial,
    rows: Vec<Entry>,
) -> i32 {
    popup::show(
        owner,
        Placement::Menu(anchor),
        theme,
        backdrop,
        rows,
        None,
        popup::Style::Standard,
    )
}

/// The worker sends an entire level, including the command for the classic handoff.
pub(super) struct FileMenu {
    pub actions: Option<ActionBar>,
    pub rows: Vec<Entry>,
    pub more: Option<i32>,
}

impl FileMenu {
    pub(super) fn show(
        self,
        owner: HWND,
        anchor: Anchor,
        theme: PanelTheme,
        backdrop: FlyoutMaterial,
    ) -> i32 {
        popup::show(
            owner,
            Placement::Menu(anchor),
            theme,
            backdrop,
            self.rows,
            self.actions,
            popup::Style::File { more: self.more },
        )
    }
}

pub(crate) fn show_tray_entries(
    owner: HWND,
    anchor: POINT,
    theme: PanelTheme,
    backdrop: Backdrop,
    rows: Vec<Entry>,
) -> i32 {
    popup::show(
        owner,
        Placement::Tray(anchor),
        theme,
        FlyoutMaterial::Standard(backdrop),
        rows,
        None,
        popup::Style::Standard,
    )
}

pub(super) fn show_picker(
    owner: HWND,
    theme: PanelTheme,
    backdrop: Backdrop,
    rows: Vec<Entry>,
    options: super::dropdown::Options,
) -> i32 {
    popup::show(
        owner,
        Placement::Picker(options),
        theme,
        FlyoutMaterial::Picker(backdrop),
        rows,
        None,
        popup::Style::Standard,
    )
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
    if keyboard_submenu {
        rows.iter().position(Entry::selectable)
    } else {
        None
    }
}

fn is_toggle_press(message: &MSG, owner: HWND, button: RECT) -> bool {
    if message.hwnd != owner || !matches!(message.message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
        return false;
    }
    let mut point = common::point(message.lParam);
    let translated = unsafe { ClientToScreen(owner, &raw mut point) != 0 };
    translated
        && (button.left..button.right).contains(&point.x)
        && (button.top..button.bottom).contains(&point.y)
}
