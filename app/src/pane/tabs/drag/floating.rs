//! A drag-only composition window. It never enters PaneApp::views, takes
//! focus, registers an OLE target, or participates in desktop persistence.
use super::*;
use crate::pane::{composition::Surface, render::Renderer};
use luciddesk_ui::controls::motion::animations_enabled;
use std::time::Duration;
use windows_window::Window;

const FLOAT_OPACITY: f32 = 0.92;
const DOCK_OPACITY: f32 = 0.78;
const SHOW_FADE: Duration = Duration::from_millis(120);
const DOCK_FADE: Duration = Duration::from_millis(110);

pub(super) struct Pane {
    surface: Surface,
    window: Window,
    model: RefCell<GroupModel>,
    size: (u32, u32, f32),
    visible: bool,
    docking: bool,
}

impl Drop for Pane {
    fn drop(&mut self) {
        self.hide();
    }
}

impl Pane {
    #[cfg(test)]
    pub(super) fn inspect(&self) -> (HWND, PanelId, usize) {
        let model = self.model.borrow();
        (self.window.hwnd().cast(), model.active_tab, model.items.len())
    }

    pub(super) fn new(model: GroupModel, rect: RectDip, scale: f32) -> Option<Self> {
        let ready = Rc::new(std::cell::Cell::new(false));
        let prepared = ready.clone();
        let window = Window::new("LucidDesk")
            .quit_on_close(false)
            .style(WS_POPUP)
            .ex_style(
                WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST,
            )
            .on_message(move |_, msg, _, lp| {
                if unsafe { luciddesk_window::visibility::defer_show(msg, lp, prepared.get()) } {
                    return Some(0);
                }
                match msg {
                    WM_NCHITTEST => Some(HTTRANSPARENT as isize),
                    WM_MOUSEACTIVATE => Some(MA_NOACTIVATE as isize),
                    WM_ERASEBKGND => Some(1),
                    _ => None,
                }
            })
            .create()
            .ok()?;
        let hwnd = window.hwnd().cast();
        let size = dimensions(&model, rect, scale);
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                rect.x as i32,
                rect.y as i32,
                size.0 as i32,
                size.1 as i32,
                SWP_NOACTIVATE,
            );
        }
        let initial = if animations_enabled() { 0.0 } else { FLOAT_OPACITY };
        let surface = Surface::new_pane_with_opacity(windows::Win32::Foundation::HWND(hwnd), initial).ok()?;
        let mut pane = Self {
            surface,
            window,
            model: RefCell::new(model),
            size,
            visible: false,
            docking: false,
        };
        pane.paint(size).ok()?;
        ready.set(true);
        Some(pane)
    }

    fn paint(&mut self, size: (u32, u32, f32)) -> windows::core::Result<()> {
        let hwnd = windows::Win32::Foundation::HWND(self.window.hwnd().cast());
        let (width, height, scale) = size;
        self.surface.apply_pane(hwnd, &self.model)?;
        let target = self.surface.begin_frame(width, height)?;
        let mut renderer = Renderer::new()?;
        renderer.sync_ink(&self.surface);
        renderer.paint(&target, width, height, scale, &self.model.borrow())?;
        if self.surface.end_frame()? {
            self.size = size;
        } else {
            // A busy swap chain must retry even when the pointer stays on this screen.
            self.size = (0, 0, 0.0);
        }
        Ok(())
    }

    /// Reuse the rendered content as the window moves. Only a change in
    /// monitor scale or work area requires another layout and draw.
    pub(super) fn follow(&mut self, rect: RectDip, scale: f32, docking: bool) {
        let size = dimensions(&self.model.borrow(), rect, scale);
        let resize = self.size != size;
        let flags = SWP_NOACTIVATE | SWP_NOZORDER | if resize { 0 } else { SWP_NOSIZE };
        let hwnd = self.window.hwnd().cast();
        unsafe {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                rect.x as i32,
                rect.y as i32,
                size.0 as i32,
                size.1 as i32,
                flags,
            );
        }
        if resize {
            let _ = self.paint(size);
        } else if self.surface.uses_glass() {
            let _ = self.surface.refresh_refraction(interface_flags::refract_wallpaper());
        }
        let target_opacity = if docking { DOCK_OPACITY } else { FLOAT_OPACITY };
        let animate = animations_enabled();
        if !self.visible {
            unsafe {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            self.visible = true;
            self.docking = docking;
            if animate {
                let _ = self.surface.animate_opacity(Some(0.0), target_opacity, SHOW_FADE);
            } else {
                let _ = self.surface.opacity(target_opacity);
            }
        } else if self.docking != docking {
            self.docking = docking;
            if animate {
                let _ = self.surface.animate_opacity(None, target_opacity, DOCK_FADE);
            } else {
                let _ = self.surface.opacity(target_opacity);
            }
        }
    }

    pub(super) fn hide(&mut self) {
        if self.visible {
            unsafe {
                ShowWindow(self.window.hwnd().cast(), SW_HIDE);
            }
            self.visible = false;
            self.docking = false;
            let _ = self.surface.opacity(if animations_enabled() { 0.0 } else { FLOAT_OPACITY });
        }
    }
}

fn dimensions(model: &GroupModel, rect: RectDip, scale: f32) -> (u32, u32, f32) {
    let height = if model.collapsed { (layout::HEADER * scale).round() } else { rect.height };
    (rect.width as u32, height as u32, scale)
}
