//! GPU lifetime, visibility, redraw scheduling and `DirectComposition` frames.
use super::{PaneWindow, WindowMessage};
use crate::pane::window::{
    BeginPaint, EndPaint, Event, GetCursorPos, HWND, PAINTSTRUCT, POINT, PREVIEW_MATERIAL, Paint, RECT, Redraw,
    Surface, WM_DESTROY, WM_MOVE, WM_NCDESTROY, WM_SHOWWINDOW, WM_TIMER, animations_enabled, client, common,
    desktop_diagnostics, drawable, ink_timer, invalidate, scale, sync_pointer, update_marquee,
    update_scrollbar_animation, visibility,
};
#[cfg(test)]
use crate::pane::window::{TEST_HOST_BACKDROP, TEST_SURFACE_OPACITY};

#[derive(Default)]
struct FrameActivity {
    controls_playing: bool,
    scroll_changed: bool,
}

impl<F: FnMut(Event) -> bool + 'static> PaneWindow<F> {
    pub(super) fn prepare_graphics(&mut self, msg: WindowMessage) -> Option<isize> {
        let WindowMessage { hwnd, message, wparam, lparam } = msg;
        let model = &self.model;
        let minimizing = msg.minimizing();
        crate::pane::shell_menu::press::observe(hwnd, message, wparam);
        if unsafe { common::defer_pane_show(hwnd, message, lparam, self.show_prepared.get()) } {
            return Some(0);
        }
        if let Some(visible) = visibility::from_message(hwnd, message, wparam) {
            if let Some(client) = &mut self.graphics.monitor
                && let Ok(m) = model.try_borrow()
                && client.sync(hwnd, visible, &m, false)
            {
                invalidate(hwnd);
            }
            self.graphics.gpu.visibility_changed(hwnd, visible, self.show_prepared.get());
        }
        if message == PREVIEW_MATERIAL {
            if let Some(active_surface) = &mut self.graphics.surface {
                active_surface.preview_pane(model);
            }
            return Some(0);
        }
        if self.graphics.gpu.message(hwnd, message, wparam, || {
            self.graphics.control_redraw.sync(hwnd, false);
            self.graphics.ink_timer.cancel(hwnd);
            self.graphics.paint_recovery.cancel(hwnd);
            self.graphics.renderer.release_device_resources();
            if let Some(active_surface) = self.graphics.surface.take() {
                active_surface.retire();
            }
        }) {
            return Some(0);
        }
        if minimizing || message == WM_DESTROY || (message == WM_SHOWWINDOW && wparam == 0) {
            self.graphics.ink_timer.cancel(hwnd);
            self.graphics.control_redraw.sync(hwnd, false);
        }
        None
    }

    pub(super) fn sync_visibility(&mut self, msg: WindowMessage) -> Option<isize> {
        let WindowMessage { hwnd, message, wparam, lparam } = msg;
        let model = &self.model;
        #[cfg(test)]
        if message == TEST_SURFACE_OPACITY {
            return Some(self.graphics.surface.as_ref().map_or(-1, |s| (s.current_opacity() * 1000.0) as isize));
        }
        #[cfg(test)]
        if message == TEST_HOST_BACKDROP {
            return Some(self.graphics.surface.as_ref().is_some_and(Surface::has_host_backdrop) as isize);
        }
        // A cold restore owns its entrance fade once a frame has been submitted.
        let visible_surface = self.graphics.surface.as_ref().filter(|_| self.graphics.gpu.active());
        let visibility_handled =
            self.graphics.visibility.message(hwnd, message, wparam, lparam, visible_surface, |_| {});
        if message != WM_DESTROY && message != WM_NCDESTROY {
            desktop_diagnostics::content(
                hwnd,
                message,
                self.graphics.surface.as_ref().map(Surface::current_opacity),
                self.graphics.visibility.opacity(),
            );
        }
        if visibility_handled {
            return Some(0);
        }
        let refract = crate::pane::interface_flags::refract_wallpaper();
        if refract || visible_surface.is_some_and(|s| s.auto_ink || s.protect_text) {
            use crate::pane::wallpaper::{FRAME, WATCH};
            let live_update = crate::pane::interface_flags::LIVE_REFRACTION.get()
                && (message == FRAME || (message == WM_TIMER && wparam == WATCH));
            // The runtime refreshes the shared wallpaper once for all panes.
            if live_update
                && !self.graphics.gpu.active()
                && self.graphics.surface.as_ref().is_some_and(Surface::awaiting_first_glass)
            {
                invalidate(hwnd);
            } else if (message == WM_MOVE || live_update)
                && let Some(surface) = visible_surface
            {
                let was_switching = surface.awaiting_glass_switch();
                if let Ok(refracted) = surface.refresh_refraction(refract) {
                    if was_switching && !surface.awaiting_glass_switch() {
                        invalidate(hwnd);
                    }
                    if refracted && live_update {
                        self.graphics.ink_timer.after_refraction(hwnd, self.graphics.renderer.ink_redraw());
                    }
                    if self.graphics.renderer.sync_ink(surface) {
                        let redraw = self.graphics.renderer.ink_redraw();
                        let delay = if message == WM_MOVE {
                            std::time::Duration::ZERO
                        } else {
                            let delay = self.graphics.renderer.ink_delay(std::time::Instant::now());
                            ink_timer::wallpaper_delay(redraw, refracted, delay)
                        };
                        self.graphics.ink_timer.request(hwnd, redraw, delay);
                    } else if surface.protect_text && self.graphics.renderer.protection_scrim_changed() {
                        invalidate(hwnd);
                    }
                } else {
                    invalidate(hwnd);
                }
            }
        }
        if let Some(result) =
            crate::pane::theme::handle_pane_message(hwnd, message, self.graphics.surface.as_ref(), model)
        {
            self.scrollbar.animated = animations_enabled();
            return Some(result);
        }
        if message == visibility::CLOSED {
            return Some(self.close());
        }
        None
    }

    pub(super) fn display_changed(msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        // The runtime supervisor restores the layout after displays settle.
        invalidate(hwnd);
        0
    }

    pub(super) fn monitor_tick(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        let model = &self.model;
        if let Some(client) = &mut self.graphics.monitor
            && client.sync(hwnd, drawable(hwnd), &model.borrow(), true)
        {
            invalidate(hwnd);
        }
        0
    }

    pub(super) fn scrollbar_tick(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        let model = &self.model;
        let prev = model.borrow().scrollbar.expansion;
        update_scrollbar_animation(
            hwnd,
            model,
            &mut self.scrollbar.motion,
            self.scrollbar.animated,
            &mut self.scrollbar.timer,
        );
        if (model.borrow().scrollbar.expansion - prev).abs() > 0.0005 {
            invalidate(hwnd);
        }
        0
    }

    pub(super) fn paint(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        let model = &self.model;
        if let Some(client) = &mut self.graphics.monitor {
            client.sync(hwnd, drawable(hwnd), &model.borrow(), false);
        }
        update_scrollbar_animation(
            hwnd,
            model,
            &mut self.scrollbar.motion,
            self.scrollbar.animated,
            &mut self.scrollbar.timer,
        );
        let mut ps = PAINTSTRUCT::default();
        unsafe {
            BeginPaint(hwnd, &raw mut ps);
            EndPaint(hwnd, &raw const ps);
        }
        let FrameActivity { controls_playing, scroll_changed } = self.draw_frame(hwnd, ps.rcPaint);
        self.graphics.control_redraw.sync(hwnd, controls_playing);
        if matches!(self.graphics.next_frame, Redraw::Ink(_)) && drawable(hwnd) {
            self.graphics.ink_timer.request(
                hwnd,
                self.graphics.next_frame,
                self.graphics.renderer.ink_delay(std::time::Instant::now()),
            );
        }
        let model = &self.model;
        if scroll_changed && self.pointer.item_drag.press.is_none() && self.pointer.scrollbar_drag.is_none() {
            if let Some(selection) = &mut self.pointer.marquee {
                let mut current = POINT::default();
                if selection.rect.is_some()
                    && unsafe {
                        GetCursorPos(&raw mut current) != 0
                            && windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &raw mut current) != 0
                    }
                {
                    update_marquee(hwnd, &mut model.borrow_mut(), selection, current);
                    self.graphics.renderer.marquee = selection.rect;
                    invalidate(hwnd);
                }
            } else {
                sync_pointer(hwnd, model);
            }
        }
        0
    }

    fn draw_frame(&mut self, hwnd: HWND, dirty: RECT) -> FrameActivity {
        let model = &self.model;
        let r = client(hwnd);
        self.graphics.ink_timer.cancel(hwnd);
        let previous = self.graphics.next_frame;
        let update = previous.update(dirty, r.right, r.bottom);
        // A skipped or failed presentation must retry with a complete frame.
        self.graphics.next_frame = Redraw::Full;
        let mut activity = FrameActivity::default();
        if r.right > 0 && r.bottom > 0 && self.graphics.gpu.can_paint(hwnd) {
            let s = scale(hwnd);
            // Keep the real view and its event target intact while painting
            // the siblings left behind by a temporarily detached tab.
            let (lift, projected) = self
                .pointer
                .tab_press
                .as_ref()
                .and_then(|p| p.preview.as_ref())
                .map(|p| {
                    let p = p.borrow();
                    (p.lift, p.source())
                })
                .unwrap_or_default();
            self.graphics.renderer.lift_tab(lift);
            let drawing = projected.as_ref().unwrap_or(model);
            let radius = crate::pane::interface_flags::pane_corner_radius(drawing.borrow().options.corner_radius);
            self.graphics.paint_recovery.paint(
                hwnd,
                &mut self.graphics.surface,
                "pane.window",
                |passed_surface| {
                    if let Some(old) = passed_surface.take_if(|s| !s.is_current()) {
                        self.graphics.renderer.release_device_resources();
                        old.retire();
                    }
                    if passed_surface.is_none() {
                        *passed_surface = Some(self.graphics.gpu.new_surface(hwnd)?);
                    }
                    let surface = passed_surface.as_mut().unwrap();
                    surface.apply_pane(windows::Win32::Foundation::HWND(hwnd), drawing)?;
                    let Some(target) = surface.try_begin_frame(r.right as u32, r.bottom as u32)? else {
                        self.graphics.gpu.defer_glass(surface)?;
                        return Ok::<_, windows::core::Error>(false);
                    };
                    self.geometry.drag_clipped.update(
                        hwnd,
                        r.right,
                        r.bottom,
                        surface.fallback_corner_radius(radius),
                        s,
                    );
                    self.graphics.renderer.sync_ink(surface);
                    self.graphics.renderer.item_menu_active = crate::pane::shell_menu::owns_item_menu(hwnd);
                    let composition_clip = surface.has_composition_clip();
                    let (next, presented) = self.graphics.renderer.paint_surface(
                        surface,
                        Paint {
                            target: &target,
                            width: r.right as u32,
                            height: r.bottom as u32,
                            scale: s,
                            model: &drawing.borrow(),
                            animate: self.scrollbar.animated && projected.is_none(),
                            composition_clip,
                        },
                        self.geometry.moving_or_sizing || projected.is_some(),
                        previous,
                        update.filter(|_| self.graphics.gpu.active() && surface.partial_present()),
                    )?;
                    self.graphics.next_frame = next;
                    if presented {
                        if projected.is_none() {
                            let mut model = model.borrow_mut();
                            model.presented_light = self.graphics.renderer.frame_light;
                            if let Some(position) = self.graphics.renderer.frame_scroll() {
                                let old = model.scrollbar.presented.replace(position);
                                activity.scroll_changed = old.is_some_and(|previous| previous != position);
                            }
                        }
                        activity.controls_playing = matches!(next, Redraw::Full | Redraw::Items(_));
                        self.graphics.gpu.presented(
                            hwnd,
                            surface,
                            &mut self.graphics.visibility,
                            self.scrollbar.animated,
                        )?;
                    } else {
                        self.graphics.renderer.ink_queue_busy();
                    }
                    Ok(presented)
                },
            );
            // Recovery drops the surface on errors. Its renderer can
            // otherwise keep the failed context and textures alive.
            if self.graphics.surface.is_none() {
                self.graphics.renderer.release_device_resources();
            }
        }
        activity
    }
}
