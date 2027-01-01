use super::{Dialog, POINTER_TIMER};
use crate::control_style::{self as style, Palette};
use crate::controls::{
    Bounds, Canvas as _, Scrollbar,
    motion::{PointerMotion, animations_enabled},
};
use std::{
    cell::{Cell, RefCell},
    ptr::null,
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    UI::{Controls::*, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

fn pointer_feedback(hwnd: HWND, motion: &mut PointerMotion, hovered: bool, pressed: bool) -> f32 {
    let now = Instant::now();
    let (amount, playing) = motion.frame(hovered, pressed, now, animations_enabled());
    unsafe {
        if !playing {
            KillTimer(hwnd, POINTER_TIMER);
        } else if SetTimer(hwnd, POINTER_TIMER, USER_TIMER_MINIMUM, None) == 0 {
            return motion.frame(hovered, pressed, now, false).0;
        }
    }
    amount
}

const EM_LINESCROLL: u32 = 0x00b6;
pub(super) const SB_PAGEUP: i32 = 2;
const SPI_GETWHEELSCROLLLINES: u32 = 0x0068;
const WHEEL_DELTA: i32 = 120;

#[derive(Default)]
pub(super) struct BodyScrollbar {
    line_height: Cell<i32>,
    max_line: Cell<isize>,
    wheel_delta: Cell<i32>,
    grab: Cell<Option<f32>>,
    hovered: Cell<bool>,
    motion: RefCell<PointerMotion>,
}

impl BodyScrollbar {
    pub fn measure(&self, edit: HWND, line_height: i32, rich_edit: bool) -> bool {
        self.line_height.set(line_height);
        let max_line = if rich_edit {
            // Let RichEdit account for wrapped lines, headings and paragraph spacing.
            unsafe {
                let first = SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
                let lines = SendMessageW(edit, EM_GETLINECOUNT, 0, 0);
                SendMessageW(edit, EM_LINESCROLL, 0, lines);
                let bottom = SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
                SendMessageW(edit, EM_LINESCROLL, 0, first - bottom);
                bottom
            }
        } else {
            let lines = unsafe { SendMessageW(edit, EM_GETLINECOUNT, 0, 0) };
            (lines - self.visible_lines(edit) as isize).max(0)
        };
        self.max_line.set(max_line);
        max_line > 0
    }

    fn visible_lines(&self, edit: HWND) -> i32 {
        let mut format = RECT::default();
        unsafe {
            SendMessageW(edit, EM_GETRECT, 0, (&raw mut format) as isize);
        }
        ((format.bottom - format.top) / self.line_height.get().max(1)).max(1)
    }

    fn scroll_to(&self, bar: HWND, edit: HWND, target: isize) {
        let clamped = target.clamp(0, self.max_line.get().max(0));
        unsafe {
            let first = SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
            if clamped != first {
                SendMessageW(edit, EM_LINESCROLL, 0, clamped - first);
            }
            InvalidateRect(bar, null(), 0);
        }
    }

    pub fn vscroll(&self, bar: HWND, edit: HWND, command: i32) {
        let first = unsafe { SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0) };
        let page = self.visible_lines(edit) as isize;
        let max = self.max_line.get().max(0);
        let target = match command {
            SB_LINEUP => first - 1,
            SB_LINEDOWN => first + 1,
            SB_PAGEUP => first - page,
            SB_PAGEDOWN => first + page,
            SB_TOP => 0,
            SB_BOTTOM => max,
            _ => return,
        };
        self.scroll_to(bar, edit, target);
    }

    fn geometry(&self, bar: HWND, edit: HWND, scale: f32) -> Option<Scrollbar> {
        let mut rect = RECT::default();
        unsafe {
            GetClientRect(bar, &raw mut rect);
        }
        let line = self.line_height.get().max(1) as f32 / scale;
        let first = unsafe { SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0) } as f32;
        Scrollbar::new(
            Bounds::new(
                0.0,
                0.0,
                rect.right as f32 / scale,
                rect.bottom as f32 / scale,
            ),
            self.max_line.get() as f32 * line,
            first * line,
        )
    }

    pub fn wheel(&self, bar: HWND, edit: HWND, wp: usize) {
        if self.max_line.get() <= 0
            || unsafe { GetWindowLongW(bar, GWL_STYLE) as u32 & WS_VISIBLE == 0 }
        {
            return;
        }
        let delta = self.wheel_delta.get() + (wp >> 16) as i16 as i32;
        self.wheel_delta.set(delta % WHEEL_DELTA);
        let ticks = delta / WHEEL_DELTA;
        if ticks == 0 {
            return;
        }
        let mut lines = 3u32;
        unsafe {
            SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, (&raw mut lines).cast(), 0);
            let lines = if lines == u32::MAX {
                self.visible_lines(edit)
            } else {
                lines.min(i32::MAX as u32) as i32
            };
            let first = SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
            let target =
                first.saturating_add(ticks.saturating_neg().saturating_mul(lines) as isize);
            self.scroll_to(bar, edit, target);
        }
    }

    pub fn message(
        &self,
        bar: HWND,
        edit: HWND,
        dialog: &Dialog<'_>,
        msg: u32,
        wp: usize,
        lp: isize,
    ) -> Option<isize> {
        unsafe {
            let scale = GetDpiForWindow(bar).max(96) as f32 / 96.0;
            let y = ((lp >> 16) as i16) as f32 / scale;
            match msg {
                WM_NCHITTEST => return Some(HTCLIENT as isize),
                WM_ERASEBKGND => return Some(1),
                WM_TIMER if wp == POINTER_TIMER => {}
                WM_PAINT => {
                    let mut paint = PAINTSTRUCT::default();
                    let dc = BeginPaint(bar, &raw mut paint);
                    self.paint(bar, edit, dc, dialog, scale);
                    EndPaint(bar, &paint);
                    return Some(0);
                }
                WM_PRINTCLIENT => {
                    self.paint(bar, edit, wp as HDC, dialog, scale);
                    return Some(0);
                }
                WM_MOUSEWHEEL => {
                    self.wheel(bar, edit, wp);
                    return Some(0);
                }
                WM_LBUTTONDOWN => {
                    if let Some(geometry) = self.geometry(bar, edit, scale) {
                        self.grab.set(Some(geometry.grab(y)));
                        SetCapture(bar);
                        self.drag(bar, edit, y, scale);
                    }
                }
                WM_MOUSEMOVE => {
                    if !self.hovered.replace(true) {
                        crate::input::track_leave(bar);
                    }
                    self.drag(bar, edit, y, scale);
                }
                WM_LBUTTONUP if self.grab.get().is_some() => {
                    self.drag(bar, edit, y, scale);
                    crate::input::release_capture(bar);
                }
                WM_CAPTURECHANGED => self.grab.set(None),
                WM_MOUSELEAVE => self.hovered.set(false),
                WM_NCDESTROY => {
                    KillTimer(bar, POINTER_TIMER);
                    return None;
                }
                _ => return None,
            }
            InvalidateRect(bar, null(), 0);
            Some(0)
        }
    }

    fn drag(&self, bar: HWND, edit: HWND, y: f32, scale: f32) {
        if let (Some(grab), Some(geometry)) = (self.grab.get(), self.geometry(bar, edit, scale)) {
            let target = (geometry.drag_to(y, grab) * scale / self.line_height.get().max(1) as f32)
                .round() as isize;
            self.scroll_to(bar, edit, target);
        }
    }

    fn paint(&self, bar: HWND, edit: HWND, dc: HDC, dialog: &Dialog<'_>, scale: f32) {
        unsafe {
            let palette = dialog.card_palette();
            let mut rect = RECT::default();
            GetClientRect(bar, &raw mut rect);
            let geometry = self.geometry(bar, edit, scale);
            dialog.paint(
                dc,
                rect,
                &palette,
                dialog.details_card_surface(),
                |canvas, _| {
                    if let Some(geometry) = geometry {
                        let mut thumb = geometry.thumb;
                        let dragging = self.grab.get().is_some();
                        let hover = pointer_feedback(
                            bar,
                            &mut self.motion.borrow_mut(),
                            self.hovered.get() || dragging,
                            dragging,
                        );
                        let growth = Scrollbar::thumb_growth(hover);
                        thumb.x -= growth / 2.0;
                        thumb.width += growth;
                        canvas.fill_rgba(
                            thumb,
                            thumb.width / 2.0,
                            thumb_rgba(
                                dialog.card_rgb(),
                                palette.scroll_thumb,
                                dialog.dark,
                                hover,
                                dragging,
                            ),
                        );
                    }
                },
            );
        }
    }
}

/// Compute the final composited scrollbar thumb color over `card_rgb`, ensuring
/// >= 3:1 contrast at rest and >= 4.5:1 on hover/drag instead of letting low
/// rest opacity wash out contrast on mid-tone or extreme custom solid cards.
pub(super) fn thumb_rgba(
    card_rgb: u32,
    thumb_rgb: u32,
    dark: bool,
    hover: f32,
    dragging: bool,
) -> [f32; 4] {
    let card_rgb = card_rgb & 0x00ff_ffff;
    let hover = if dragging { 1.0 } else { hover.clamp(0.0, 1.0) };
    let rest_alpha = if dark { 0.34 } else { 0.32 };
    let hover_alpha = rest_alpha + 0.36;
    let toward =
        if style::contrast_ratio(card_rgb, 0xffffff) >= style::contrast_ratio(card_rgb, 0x000000) {
            0xffffff
        } else {
            0x000000
        };
    let rest = style::ensure_contrast(
        style::mix_rgb(card_rgb, thumb_rgb, rest_alpha),
        card_rgb,
        toward,
        3.0,
    );
    let active = style::ensure_contrast(
        style::mix_rgb(card_rgb, thumb_rgb, hover_alpha),
        card_rgb,
        toward,
        4.5,
    );
    Palette::rgba(style::mix_rgb(rest, active, hover), 1.0)
}
