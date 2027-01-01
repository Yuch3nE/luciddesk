//! Reusable single-selection flyout. Business actions stay with the caller;
//! the shared menu host owns window lifetime, composition and dismissal.
use super::menu::Entry;
use luciddesk_ui::controls::DropdownModel as Model;
use std::time::Duration;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};

mod painter;
pub(super) const ROW_HEIGHT: f32 = Model::ROW_HEIGHT;
pub(super) const PADDING: f32 = Model::PADDING;
pub(super) const SCROLL_HIT_WIDTH: f32 = Model::SCROLL_HIT_WIDTH;
/// ComboBoxPopupMaxNumberOfItems with MaxDropDownHeight 504.
const MAX_ROWS: usize = 15;

#[derive(Clone, Copy)]
pub(super) struct Options {
    pub anchor: RECT,
    pub current: Option<usize>,
}

pub(super) fn show(
    owner: HWND,
    anchor: RECT,
    theme: luciddesk_core::PanelTheme,
    backdrop: luciddesk_core::Backdrop,
    mut rows: Vec<Entry>,
    current: Option<usize>,
) -> Option<usize> {
    if rows.is_empty() {
        return None;
    }
    // Return a position regardless of the caller's command IDs.
    for (index, row) in rows.iter_mut().enumerate() {
        row.id = i32::try_from(index + 1).ok()?;
        row.children.clear();
    }
    let command = super::menu::show_picker(owner, theme, backdrop, rows, Options { anchor, current });
    usize::try_from(command.checked_sub(1)?).ok()
}

pub(super) fn placement(
    anchor: RECT,
    work: RECT,
    scale: f32,
    desired_width: f32,
    count: usize,
    current: usize,
) -> (RECT, usize, usize) {
    let inset = (8.0 * scale).round() as i32;
    let left_edge = work.left + inset.min((work.right - work.left).max(0) / 4);
    let right_edge = work.right - inset.min((work.right - work.left).max(0) / 4);
    let top_edge = work.top + inset.min((work.bottom - work.top).max(0) / 4);
    let bottom_edge = work.bottom - inset.min((work.bottom - work.top).max(0) / 4);
    let width = ((desired_width * scale).ceil() as i32)
        .min(right_edge - left_edge)
        .max(anchor.right - anchor.left)
        .min(work.right - work.left)
        .max(1);
    let available = (bottom_edge - top_edge).max(1);
    let mut visible = (((available as f32 / scale - 2.0 * PADDING) / ROW_HEIGHT).floor() as usize)
        .max(1)
        .min(count.max(1))
        .min(MAX_ROWS);
    let current = current.min(count.saturating_sub(1));
    let center = anchor.top + (anchor.bottom - anchor.top) / 2;
    if visible < count {
        // Near either end of a scrollable list, fewer rows may fit around the field.
        // Keep at least two choices when possible, even with the field against an edge.
        let room = |pixels: i32| {
            ((pixels as f32 / scale - PADDING) / ROW_HEIGHT - 0.5).floor() as usize
        };
        let above = current.min(room(center - work.top));
        let below = (count - 1 - current).min(room(work.bottom - center));
        visible = visible.min((above + 1 + below).max(2));
    }
    let height =
        (((visible as f32 * ROW_HEIGHT + 2.0 * PADDING) * scale).round() as i32).min(available);
    let left = anchor.left.clamp(work.left, (work.right - width).max(work.left));
    // Try each possible slot for the selected row. Scroll before shifting the popup
    // away from the field, preferring a centered selection when several slots fit.
    let first_min = (current + 1).saturating_sub(visible);
    let first_max = current.min(count.saturating_sub(visible));
    let (first, top, _) = (first_min..=first_max)
        .map(|first| {
            let slot = current - first;
            let offset = (PADDING + (slot as f32 + 0.5) * ROW_HEIGHT) * scale;
            let ideal = center - offset.round() as i32;
            let top = ideal.clamp(work.top, (work.bottom - height).max(work.top));
            // Use the work area margin before moving a row away from the control.
            let inset_top = ideal.clamp(top_edge, (bottom_edge - height).max(top_edge));
            (first, top, (ideal.abs_diff(top), ideal.abs_diff(inset_top), slot.abs_diff(visible / 2)))
        })
        .min_by_key(|&(_, _, score)| score)
        .unwrap();
    (
        RECT {
            left,
            top,
            right: left + width,
            bottom: top + height,
        },
        visible,
        first,
    )
}

fn selection_model(rows: &[Entry], current: Option<usize>, visible: usize) -> Model {
    Model::new(rows.iter().map(|row| (row.label.as_ref(), row.enabled)), current, visible)
}

pub(super) const CANCEL_DROPDOWN: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 107;

// The system's move/size loop can run inside DispatchMessage until the mouse is
// released. Hide the flyout before handing the drag to that loop. Keep watching
// through the closing fade, when the popup no longer pumps its own messages.
struct OwnerWatch {
    owner: HWND,
    popup: HWND,
}

unsafe extern "system" fn watch_owner(
    owner: HWND, message: u32, wp: usize, lp: isize, id: usize, _: usize,
) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        if matches!(message, WM_ENTERSIZEMOVE | WM_MOVE | WM_SIZE | WM_DPICHANGED | WM_NCLBUTTONDOWN
            | WM_CANCELMODE | CANCEL_DROPDOWN) || (message == WM_SHOWWINDOW && wp == 0)
        {
            let popup = id as HWND;
            RemoveWindowSubclass(owner, Some(watch_owner), id);
            if GetWindow(popup, GW_OWNER) == owner {
                ShowWindow(popup, SW_HIDE);
                SendMessageW(popup, CANCEL_DROPDOWN, 0, 0);
                // Wake GetMessage even when the owner was repositioned by a sent message.
                PostMessageW(popup, CANCEL_DROPDOWN, 0, 0);
            }
        }
        DefSubclassProc(owner, message, wp, lp)
    }
}

impl Drop for OwnerWatch {
    fn drop(&mut self) {
        unsafe { RemoveWindowSubclass(self.owner, Some(watch_owner), self.popup as usize); }
    }
}

pub(super) struct Popup {
    pub bounds: RECT,
    owner_watch: Option<OwnerWatch>,
    origin: std::ops::Range<i32>,
    extent: std::ops::Range<i32>,
    pub model: Model,
    painter: painter::Painter,
    tooltip: Option<super::tooltip::Tooltip>,
    tooltip_row: Option<usize>,
}
impl Popup {
    pub fn watch_owner(&mut self, owner: HWND, popup: HWND) -> windows::core::Result<()> {
        if unsafe { SetWindowSubclass(owner, Some(watch_owner), popup as usize, 0) } == 0 {
            return Err(windows::core::Error::from_thread());
        }
        self.owner_watch = Some(OwnerWatch { owner, popup });
        Ok(())
    }

    fn row_band(slot: usize, scale: f32) -> std::ops::Range<i32> {
        let top = PADDING + slot as f32 * ROW_HEIGHT;
        (top * scale).round() as i32..((top + ROW_HEIGHT) * scale).round() as i32
    }

    pub fn band(&self, progress: f32) -> std::ops::Range<i32> {
        super::animation::split_open_band(&self.origin, &self.extent, progress)
    }

    pub fn begin_close(&mut self, painted: std::ops::Range<i32>, scale: f32) {
        if let Some(index) = self.model.current.filter(|index| self.model.range().contains(index)) {
            self.origin = Self::row_band(index - self.model.first, scale);
        }
        // A quick choice can interrupt opening. Never expand beyond the last painted frame.
        self.extent = painted;
    }

    pub fn new(
        rows: &[Entry],
        options: Options,
        work: RECT,
        scale: f32,
    ) -> windows::core::Result<Self> {
        let mut painter = painter::Painter::new(rows)?;
        let current = options.current.filter(|&i| rows.get(i).is_some_and(|row| row.enabled))
            .or_else(|| rows.iter().position(|row| row.enabled)).unwrap_or(0);
        let (bounds, visible, first) = placement(options.anchor, work, scale, painter.width, rows.len(), current);
        painter.fit((bounds.right - bounds.left) as f32 / scale, rows.len() > visible)?;
        let mut model = selection_model(rows, options.current, visible);
        model.first = first;
        Ok(Self {
            bounds,
            owner_watch: None,
            origin: Self::row_band(current - first, scale),
            extent: 0..bounds.bottom - bounds.top,
            model,
            painter,
            tooltip: None,
            tooltip_row: None,
        })
    }
    pub fn hide_tip(&mut self) {
        if let Some(tip) = &mut self.tooltip {
            tip.hide();
        }
        self.tooltip_row = None;
    }
    pub fn hover_tip(&mut self, hwnd: HWND, rows: &[Entry], index: Option<usize>, scale: f32) {
        let index = index.filter(|i| self.painter.truncated(*i));
        if index == self.tooltip_row {
            return;
        }
        self.hide_tip();
        if let Some(index) = index {
            if self.tooltip.is_none() {
                self.tooltip = crate::pane::tooltip::create(hwnd);
            }
            if let Some(tip) = &mut self.tooltip {
                let top = PADDING + (index - self.model.first) as f32 * ROW_HEIGHT;
                tip.show(
                    &rows[index].label,
                    RECT {
                        left: (PADDING * scale) as i32,
                        top: (top * scale) as i32,
                        right: self.bounds.right - self.bounds.left - (PADDING * scale) as i32,
                        bottom: ((top + ROW_HEIGHT) * scale) as i32,
                    },
                );
            }
            self.tooltip_row = Some(index);
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        target: &windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
        scale: f32,
        highlights: &[f32],
        native: bool,
        dark: bool,
        glass: bool,
        composition_clip: bool,
        reveal: f32,
    ) -> windows::core::Result<()> {
        self.painter.paint(
            target,
            self.bounds,
            scale,
            &self.model,
            highlights,
            (native, dark, glass),
            composition_clip,
            self.band(reveal),
        )
    }
}

/// WinUI SplitOpenThemeAnimation: 250ms, cubic-bezier(0, 0, 0, 1).
pub(super) const REVEAL_DURATION: Duration = Duration::from_millis(250);
pub(super) fn split_open(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0).cbrt();
    (3.0 - 2.0 * u) * u * u
}

#[cfg(test)]
mod tests;
