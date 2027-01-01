//! Visibility, GPU resources and paint recovery.
use super::*;

impl<F: FnMut(Event) -> bool + 'static> SearchWindow<F> {
    pub(super) fn prepare_frame(&mut self, hwnd: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        crate::pane::shell_menu::press::observe(hwnd, msg, wp);
        if unsafe { common::defer_pane_show(hwnd, msg, lp, self.show_prepared.get()) } {
            return Some(0);
        }
        if let Some(visible) = crate::pane::visibility::from_message(hwnd, msg, wp) {
            self.gpu.visibility_changed(hwnd, visible, self.show_prepared.get());
            if msg == crate::pane::visibility::RECHECK_VISIBILITY && !visible && !edit(hwnd).is_null() {
                unsafe {
                    ShowWindow(edit(hwnd), SW_HIDE);
                }
            }
        }
        if msg == crate::pane::window::PREVIEW_MATERIAL {
            if let Some(drawing) = &mut self.drawing {
                drawing.surface.preview_pane(&self.model);
            }
            return Some(0);
        }
        if self.gpu.message(hwnd, msg, wp, || {
            self.control_redraw.sync(hwnd, false);
            self.paint_recovery.cancel(hwnd);
            if let Some(drawing) = self.drawing.take() {
                drawing.retire();
            }
        }) {
            return Some(0);
        }
        if msg == crate::i18n::CHANGED {
            unsafe {
                SetWindowTextW(hwnd, crate::i18n::wide("ui-everything-search"));
            }
            if self.state.busy {
                self.state.status = Some(crate::i18n::text("ui-searching").into());
            }
            invalidate(hwnd);
            return Some(0);
        }
        #[cfg(test)]
        if msg == crate::pane::window::TEST_SURFACE_OPACITY {
            return Some(self.drawing.as_ref().map_or(-1, |d| (d.surface.current_opacity() * 1000.0) as isize));
        }
        #[cfg(test)]
        if msg == crate::pane::window::TEST_HOST_BACKDROP {
            return Some(self.drawing.as_ref().is_some_and(|d| d.surface.has_host_backdrop()) as isize);
        }
        if msg == WM_DESTROY || (msg == WM_SHOWWINDOW && wp == 0) {
            self.control_redraw.sync(hwnd, false);
            if let Some(drawing) = self.drawing.as_mut() {
                drawing.clear_icons();
            }
        }
        let surface = self.drawing.as_ref().map(|d| &d.surface);
        if self.visibility.message(hwnd, msg, wp, lp, surface.filter(|_| self.gpu.active()), |opacity| {
            if let Some(editor) = self.input.borrow_mut().as_mut() {
                editor.opacity(if self.gpu.active() { opacity } else { 0.0 });
            }
        }) {
            return Some(0);
        }
        if let Some(result) = crate::pane::theme::handle_pane_message(hwnd, msg, surface, &self.model) {
            return Some(result);
        }
        let refract = crate::pane::interface_flags::refract_wallpaper();
        if refract || surface.is_some_and(|s| s.auto_ink || s.protect_text) {
            use crate::pane::wallpaper::{FRAME, WATCH};
            let live_update = crate::pane::interface_flags::LIVE_REFRACTION.get()
                && (msg == FRAME || (msg == WM_TIMER && wp == WATCH));
            if live_update && !self.gpu.active() && surface.is_some_and(|s| s.awaiting_first_glass()) {
                invalidate(hwnd);
            } else if (msg == WM_MOVE || live_update)
                && self.gpu.active()
                && let Some(drawing) = self.drawing.as_mut()
                && drawing.refresh_wallpaper(refract)
            {
                invalidate(hwnd);
            }
        }
        None
    }

    pub(super) fn paint(&mut self, hwnd: HWND) -> isize {
        let mut ps = PAINTSTRUCT::default();
        unsafe {
            BeginPaint(hwnd, &raw mut ps);
            EndPaint(hwnd, &ps);
        }
        if !self.gpu.can_paint(hwnd) {
            sync_editor(&self.input, hwnd, &self.model, self.drawing.as_ref().and_then(Drawing::resolved_light));
            return 0;
        }
        self.paint_recovery.paint(hwnd, &mut self.drawing, "pane.search", |drawing| {
            if let Some(old) = drawing.take_if(|d| !d.surface.is_current()) {
                old.retire();
            }
            if drawing.is_none() {
                *drawing = Some(Drawing::create(hwnd, &mut self.gpu)?);
            }
            let drawing = drawing.as_mut().unwrap();
            let presented = drawing.paint(hwnd, &self.model, &self.state)?;
            if !presented {
                self.gpu.defer_glass(&drawing.surface).map_err(|e| e.to_string())?;
            }
            sync_editor(&self.input, hwnd, &self.model, drawing.resolved_light());
            if presented && !self.gpu.active() {
                self.gpu
                    .presented(hwnd, &drawing.surface, &mut self.visibility, animations_enabled())
                    .map_err(|e| e.to_string())?;
                if let Some(editor) = self.input.borrow_mut().as_mut() {
                    editor.opacity(self.visibility.opacity());
                }
            }
            Ok::<_, String>(presented)
        });
        self.control_redraw.sync(hwnd, self.drawing.as_ref().is_some_and(|drawing| drawing.controls_playing));
        0
    }
}
