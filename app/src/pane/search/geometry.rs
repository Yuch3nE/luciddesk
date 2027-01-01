//! Work-area fitting, resizing and frame hit testing.
use super::*;

pub(super) fn client_width(hwnd: HWND) -> f32 {
    common::client(hwnd).right as f32 / scale(hwnd)
}

pub(super) fn fit_search(work: RECT, current: RECT, scale: f32, state: &mut Search) -> RECT {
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
    let anchor = current.top.clamp(work.top, (work.bottom - (minimum * scale).ceil() as i32).max(work.top));
    state.visible_rows = (((work.bottom - anchor) as f32 / scale - TOP - ROW_INSET - FOOTER) / ROW)
        .floor()
        .clamp(1.0, VISIBLE as f32) as usize;
    state.scroll = state.scroll.min(state.entries.len().saturating_sub(state.visible_rows));
    if let Some(focused) = state.focused.filter(|_| previous_rows != state.visible_rows) {
        state.reveal(focused);
    }
    let height = ((state.height() * scale).round() as i32).min(work.bottom - work.top).max(1);
    let width = (current.right - current.left).min(work.right - work.left).max(1);
    let left = current.left.clamp(work.left, (work.right - width).max(work.left));
    let top = anchor.clamp(work.top, (work.bottom - height).max(work.top));
    RECT { left, top, right: left + width, bottom: top + height }
}

pub(super) fn resize(hwnd: HWND, state: &mut Search) {
    let editor = edit(hwnd);
    if crate::pane::window::defer_search_layout(hwnd, editor) {
        return;
    }
    let Some(current) = common::layout_bounds(hwnd) else {
        return;
    };
    let Some(screen) = luciddesk_window::PlacementScreen::for_window(hwnd as isize) else {
        return;
    };
    let bounds = fit_search(screen.work, current, scale(hwnd), state);
    common::position(hwnd, &bounds, 0);
    // SetWindowPos can reenter a busy owner callback, so do not depend on
    // WM_WINDOWPOSCHANGED to move the owned native editor with the pane.
    if !editor.is_null() {
        let mut bounds = RECT::default();
        unsafe {
            GetWindowRect(editor, &raw mut bounds);
        }
        super::editor::position_editor(hwnd, editor, bounds.bottom - bounds.top);
    }
    invalidate(hwnd);
}

pub(super) fn search_frame_hit(bounds: RECT, point: POINT, scale: f32, locked: bool) -> u32 {
    if locked {
        return HTCLIENT;
    }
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
