//! Synchronize popup position, pane bounds and DPI changes.
use super::*;

impl<F: FnMut(Event) -> bool + 'static> SearchWindow<F> {
    pub(super) fn hit_test(&mut self, hwnd: HWND, lp: isize) -> isize {
        let mut p = common::point(lp);
        let mut r = RECT::default();
        unsafe {
            ScreenToClient(hwnd, &raw mut p);
            GetClientRect(hwnd, &raw mut r);
        }
        search_frame_hit(r, p, scale(hwnd), self.model.borrow().locked) as isize
    }

    pub(super) fn track_limits(hwnd: HWND, lp: isize) -> isize {
        let info = unsafe { &mut *(lp as *mut MINMAXINFO) };
        info.ptMinTrackSize.x = 1;
        info.ptMinTrackSize.y = (TOP * scale(hwnd)).round() as i32;
        0
    }

    pub(super) fn enter_size_move(&mut self, hwnd: HWND) -> isize {
        let mut bounds = RECT::default();
        let mut pointer = POINT::default();
        self.move_origin = if unsafe { GetWindowRect(hwnd, &raw mut bounds) } != 0
            && unsafe { GetCursorPos(&raw mut pointer) } != 0
        {
            Some(crate::pane::snap::DragOrigin::new(bounds, pointer))
        } else {
            None
        };
        0
    }

    pub(super) fn moving(&mut self, lp: isize) -> isize {
        if let Some(origin) = &self.move_origin {
            let mut pointer = POINT::default();
            if unsafe { GetCursorPos(&raw mut pointer) } != 0 {
                unsafe {
                    *(lp as *mut RECT) = origin.proposal(pointer);
                }
            }
        }
        (self.callback.borrow_mut())(Event::Moving(lp as *mut RECT));
        1
    }

    pub(super) fn sizing(&mut self, wp: usize, lp: isize) -> isize {
        let bounds = unsafe { &mut *(lp as *mut RECT) };
        let proposal = *bounds;
        (self.callback.borrow_mut())(Event::Sizing(bounds, proposal, wp as u32));
        1
    }

    pub(super) fn size_changed(&mut self, hwnd: HWND, msg: u32, wp: usize) {
        if msg == WM_SIZE {
            let was_minimized = self.minimized;
            self.minimized = wp == SIZE_MINIMIZED as usize;
            if was_minimized && !self.minimized {
                // Results may have changed while resize was deferred.
                resize(hwnd, &mut self.state);
            }
        }
        if let Some(input) = self.input.borrow().as_ref() {
            input.position(hwnd);
        }
        if msg == WM_SIZE {
            invalidate(hwnd);
        }
    }

    pub(super) fn show_editor(hwnd: HWND, wp: usize) {
        let editor = edit(hwnd);
        if !editor.is_null() {
            let show = wp != 0 && !crate::pane::desktop_toggle::blocks_show(hwnd);
            unsafe {
                ShowWindow(editor, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }

    pub(super) fn restore_layout(&mut self, hwnd: HWND) -> isize {
        resize(hwnd, &mut self.state);
        invalidate(hwnd);
        0
    }

    pub(super) fn exit_size_move(&mut self, hwnd: HWND) -> Option<isize> {
        self.move_origin = None;
        resize(hwnd, &mut self.state);
        let Some(r) = common::layout_bounds(hwnd) else {
            return Some(0);
        };
        let s = scale(hwnd);
        (self.callback.borrow_mut())(Event::Geometry(RectDip::new(
            r.left as f32 / s,
            r.top as f32 / s,
            (r.right - r.left) as f32 / s,
            self.saved_height,
        )));
        None
    }

    pub(super) fn dpi_changed(&mut self, hwnd: HWND, lp: isize) {
        sync_editor(&self.input, hwnd, &self.model, self.drawing.as_ref().and_then(Drawing::resolved_light));
        if lp != 0 {
            let mut bounds = unsafe { *(lp as *const RECT) };
            bounds.bottom = bounds.top + (self.state.height() * scale(hwnd)) as i32;
            common::position(hwnd, &bounds, 0);
        }
        resize(hwnd, &mut self.state);
    }
}
