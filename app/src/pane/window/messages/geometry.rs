//! Window bounds, snapping, folding and auto-hide.
use super::{PaneWindow, WindowMessage};
use crate::pane::window::{
    Event, GetCursorPos, GetWindowRect, KillTimer, MANUAL_COLLAPSE, MINMAXINFO, POINT, RECT, RectDip,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SYNC_POINTER, SetTimer, SetWindowPos, Viewport, WM_ACTIVATE,
    WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE, WM_MOUSELEAVE, WM_MOUSEMOVE, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE,
    WM_WINDOWPOSCHANGED, WMSZ_BOTTOMLEFT, WMSZ_BOTTOMRIGHT, WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOPLEFT, WMSZ_TOPRIGHT,
    animations_enabled, client, common, invalidate, pane_hit, point, scale,
};

impl<F: FnMut(Event) -> bool + 'static> PaneWindow<F> {
    pub(super) fn sync_auto_hide(&mut self, msg: WindowMessage) {
        let WindowMessage { hwnd, message, wparam, .. } = msg;
        let model = &self.model;
        let hover_tick = msg.hover_tick();
        if message == SYNC_POINTER && wparam != 0 {
            self.geometry.auto_hide.reset(hwnd, wparam == MANUAL_COLLAPSE);
        }
        if message == WM_ENTERSIZEMOVE {
            self.geometry.moving_or_sizing = true;
            self.geometry.auto_hide.cancel(hwnd);
        } else if message == WM_EXITSIZEMOVE {
            self.geometry.moving_or_sizing = false;
        }
        if matches!(
            message,
            WM_MOUSEMOVE
                | WM_MOUSELEAVE
                | WM_NCMOUSEMOVE
                | WM_NCMOUSELEAVE
                | WM_ACTIVATE
                | WM_WINDOWPOSCHANGED
                | WM_EXITSIZEMOVE
                | SYNC_POINTER
        ) || hover_tick
        {
            let (auto_hide_enabled, hover, collapsed) = {
                let m = model.borrow();
                (m.auto_hide, m.auto_hide_hover, m.collapsed)
            };
            let restore = if auto_hide_enabled {
                crate::pane::auto_hide::Restore::AutoHide
            } else if hover {
                crate::pane::auto_hide::Restore::Manual
            } else {
                crate::pane::auto_hide::Restore::Off
            };
            if restore == crate::pane::auto_hide::Restore::Off
                || self.geometry.moving_or_sizing
                || self.menu_requests.get() != 0
                || crate::pane::rename::active(hwnd)
                || self.pointer.item_drag.press.is_some()
                || unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture() } == hwnd
            {
                self.geometry.auto_hide.cancel(hwnd);
            } else if let Some(collapse) = self.geometry.auto_hide.sync(hwnd, collapsed, restore, hover_tick) {
                self.emit(Event::AutoHideCollapsed(collapse));
            }
            if restore != crate::pane::auto_hide::Restore::Off && message == WM_NCMOUSEMOVE {
                luciddesk_ui::input::track_non_client_leave(hwnd);
            }
        }
    }

    pub(super) fn moving(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, lparam, .. } = msg;
        let model = &self.model;
        self.geometry.pane_moved |=
            unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x01) } < 0;
        if let Some(origin) = &self.geometry.move_origin {
            let mut pointer = POINT::default();
            if unsafe { GetCursorPos(&raw mut pointer) } != 0 {
                unsafe {
                    *(lparam as *mut RECT) = origin.proposal(pointer);
                }
            }
        }
        self.emit(Event::Moving(lparam as *mut RECT));
        if self.geometry.pane_moved {
            unsafe {
                SetTimer(hwnd, 5, 40, None);
            }
            let hidden = model.borrow().merge_occluded;
            self.geometry.drag_clipped.hide(hwnd, hidden);
        }
        1
    }

    pub(super) fn restore_merge(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        let model = &self.model;
        model.borrow_mut().merge_occluded = false;
        self.geometry.drag_clipped.hide(hwnd, false);
        0
    }

    pub(super) fn preview_move(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        let model = &self.model;
        if self.geometry.pane_moved {
            self.emit(Event::PreviewPaneMove);
            let hidden = model.borrow().merge_occluded;
            self.geometry.drag_clipped.hide(hwnd, hidden);
        }
        0
    }

    pub(super) fn animate_fold(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, wparam, lparam, .. } = msg;
        let model = &self.model;
        // A newer request may already have reversed this transition.
        let collapsed = wparam != 0;
        if collapsed != model.borrow().collapsed {
            return 0;
        }
        let enabled = animations_enabled();
        let target_height = f32::from_bits(lparam as u32);
        let target_reveal = if collapsed { 0.0 } else { 1.0 };
        if !enabled || !self.geometry.fold_timer.start(hwnd) {
            self.geometry.fold_timer.stop(hwnd);
            self.geometry.fold = None;
            model.borrow_mut().reveal = target_reveal;
            let bounds = client(hwnd);
            let height = (target_height * scale(hwnd)).round() as i32;
            unsafe {
                if height != bounds.bottom {
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        0,
                        0,
                        bounds.right,
                        height,
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            invalidate(hwnd);
            return 0;
        }
        let current_reveal = model.borrow().reveal;
        self.geometry.fold = Some(crate::pane::animation::Fold::new(
            client(hwnd).bottom as f32 / scale(hwnd),
            target_height,
            current_reveal,
            target_reveal,
            std::time::Instant::now(),
            crate::pane::animation::FOLD_DURATION,
        ));
        0
    }

    pub(super) fn fold_tick(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        let model = &self.model;
        if let Some(animation) = &self.geometry.fold {
            let (height, reveal, done) = animation.sample(std::time::Instant::now());
            let prev_reveal = {
                let mut m = model.borrow_mut();
                let prev = m.reveal;
                m.reveal = reveal;
                prev
            };
            let bounds = client(hwnd);
            let height = (height * scale(hwnd)).round() as i32;
            let resized = height != bounds.bottom;
            if resized {
                unsafe {
                    SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        0,
                        0,
                        bounds.right,
                        height,
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            if resized || (prev_reveal - reveal).abs() > 0.0005 || done {
                invalidate(hwnd);
            }
            if done {
                self.geometry.fold = None;
                self.geometry.fold_timer.stop(hwnd);
            }
        } else {
            self.geometry.fold_timer.stop(hwnd);
        }
        0
    }

    pub(super) fn hit_test(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, lparam, .. } = msg;
        let model = &self.model;
        let mut p = point(lparam);
        unsafe {
            windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &raw mut p);
        }
        let r = client(hwnd);
        let m = model.borrow();
        let hit = pane_hit(r, p, scale(hwnd), &m);
        isize::try_from(hit).unwrap_or_default()
    }

    pub(super) fn min_max_info(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, lparam, .. } = msg;
        let model = &self.model;
        let info = unsafe { &mut *(lparam as *mut MINMAXINFO) };
        let m = model.borrow();
        let cell = m.resize_cell();
        let viewport = Viewport::read(hwnd);
        let s = viewport.scale;
        if let Some(options) = &m.monitor {
            let (width, height) = options.minimum(m.collapsed);
            info.ptMinTrackSize.x = (width * s).ceil() as i32;
            info.ptMinTrackSize.y = (height * s).ceil() as i32;
            return 0;
        }
        let first_row = m.minimum_row_content(viewport.grid(&m));
        let (width, height) = crate::pane::layout::pane_minimum(cell, m.collapsed, m.tabs.len() > 1, first_row);
        info.ptMinTrackSize.x = (width * s).ceil() as i32;
        info.ptMinTrackSize.y = (height * s).ceil() as i32;
        0
    }

    pub(super) fn sizing(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, wparam, lparam, .. } = msg;
        let model = &self.model;
        let rect = unsafe { &mut *(lparam as *mut RECT) };
        let proposal = *rect;
        let m = model.borrow();
        if m.is_list() || m.items.is_empty() || m.free_layout {
            drop(m);
            self.emit(Event::Sizing(rect, proposal, wparam as u32));
            return 1;
        }
        let s = scale(hwnd);
        // Resolve columns first on corner drags, then measure the final row.
        let horizontal = match wparam as u32 {
            WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT => Some(WMSZ_LEFT),
            WMSZ_RIGHT | WMSZ_TOPRIGHT | WMSZ_BOTTOMRIGHT => Some(WMSZ_RIGHT),
            _ => None,
        };
        if let Some(edge) = horizontal {
            crate::pane::layout::resize_pane(rect, edge, m.resize_cell(), s, m.collapsed, &[]);
        }
        let proposed_grid = m.grid((rect.right - rect.left) as f32 / s, (rect.bottom - rect.top) as f32 / s);
        let rows = m.resize_rows(proposed_grid, (rect.bottom - rect.top) as f32 / s);
        crate::pane::layout::resize_pane(rect, wparam as u32, m.resize_cell(), s, m.collapsed, &rows);
        drop(m);
        // Peer alignment wins over content-grid snapping, using the
        // unsnapped Windows proposal to preserve the release distance.
        self.emit(Event::Sizing(rect, proposal, wparam as u32));
        1
    }

    pub(super) fn size(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        let model = &self.model;
        let mut m = model.borrow_mut();
        if self.geometry.fold.is_none() && !m.collapsed {
            let viewport = Viewport::read(hwnd);
            m.scroll = m.scroll.min(viewport.grid(&m).max_scroll(m.items.len()));
            m.scroll_x = m.horizontal_offset(viewport.width);
        }
        drop(m);
        invalidate(hwnd);
        0
    }

    pub(super) fn dpi_changed(msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, lparam, .. } = msg;
        let _ = crate::app_icon::apply(hwnd);
        if lparam != 0 {
            common::position(hwnd, unsafe { &*(lparam as *const RECT) }, 0);
        }
        invalidate(hwnd);
        0
    }

    pub(super) fn exit_size_move(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        let model = &self.model;
        unsafe {
            KillTimer(hwnd, 5);
        }
        if self.geometry.pane_moved {
            let commit = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x1b) } >= 0;
            self.emit(Event::FinishPaneMove(commit));
        }
        let hidden = model.borrow().merge_occluded;
        self.geometry.drag_clipped.hide(hwnd, hidden);
        self.geometry.pane_moved = false;
        self.geometry.move_origin = None;
        let Some(r) = common::layout_bounds(hwnd) else {
            return 0;
        };
        let s = scale(hwnd);
        self.emit(Event::Geometry(RectDip::from_bounds(
            r.left as f32 / s,
            r.top as f32 / s,
            (r.right - r.left) as f32 / s,
            (r.bottom - r.top) as f32 / s,
        )));
        0
    }

    pub(super) fn enter_size_move(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        let model = &self.model;
        self.geometry.pane_moved = false;
        // Finish the fold before manual geometry changes so an intermediate height
        // cannot replace the persisted expanded size.
        if let Some(animation) = self.geometry.fold.take() {
            model.borrow_mut().reveal = animation.to_reveal;
            self.geometry.fold_timer.stop(hwnd);
            unsafe {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    client(hwnd).right,
                    (animation.to * scale(hwnd)).round() as i32,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            invalidate(hwnd);
        }
        let mut bounds = RECT::default();
        let mut pointer = POINT::default();
        if unsafe { GetWindowRect(hwnd, &raw mut bounds) } != 0 && unsafe { GetCursorPos(&raw mut pointer) } != 0 {
            self.geometry.move_origin = Some(crate::pane::snap::DragOrigin::new(bounds, pointer));
        }
        0
    }
}
