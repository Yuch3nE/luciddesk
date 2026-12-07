//! Repair the light outline left on some Explorer-owned dark classic menus.
use std::{
    cell::Cell,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{
        Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute},
        Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
            DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetObjectType, GetPixel, GetWindowDC,
            HDC, OBJ_MEMDC, ReleaseDC, SRCCOPY, SelectObject,
        },
    },
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{GetWindowRect, IsWindowVisible, KillTimer, SetTimer},
    },
};

const LIGHT_EDGE: u32 = 0x00f9_f9f9;
pub(super) const REVEAL_TIMER: usize = 0x4c504552;
const REVEAL_LIMIT: Duration = Duration::from_millis(120);

#[derive(Default)]
pub(super) struct FirstPaint {
    started: Cell<bool>,
    cloaked_since: Cell<Option<Instant>>,
}

impl FirstPaint {
    pub(super) fn begin(&self, hwnd: HWND) {
        // Explorer can expose an initial light surface before the dark paint
        // arrives. Keep composing the popup without presenting that surface.
        if self.started.replace(true) || !set_cloak(hwnd, true) {
            return;
        }
        self.cloaked_since.set(Some(Instant::now()));
        if unsafe { SetTimer(hwnd, REVEAL_TIMER, 10, None) } == 0 {
            self.release(hwnd);
        }
    }

    pub(super) fn check(&self, hwnd: HWND) {
        // Bound the delay if a third-party extension leaves the menu light
        // or the window DC cannot be sampled.
        if let Some(since) = self.cloaked_since.get() {
            if repaint_window(hwnd) {
                self.after_paint(hwnd, true);
            }
            if since.elapsed() >= REVEAL_LIMIT {
                self.release(hwnd);
            }
        }
    }

    pub(super) fn after_paint(&self, hwnd: HWND, ready: bool) {
        if ready && self.cloaked_since.get().is_some() && unsafe { GdiFlush() } != 0 {
            self.release(hwnd);
        }
    }

    pub(super) fn release(&self, hwnd: HWND) {
        if self.cloaked_since.get().is_some() && set_cloak(hwnd, false) {
            self.cloaked_since.set(None);
            unsafe { KillTimer(hwnd, REVEAL_TIMER) };
        }
    }
}

fn set_cloak(hwnd: HWND, enabled: bool) -> bool {
    let enabled = i32::from(enabled);
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK as u32,
            (&raw const enabled).cast(),
            size_of::<i32>() as u32,
        ) >= 0
    }
}

pub(super) fn repaint_window(hwnd: HWND) -> bool {
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            return false;
        }
        let window = GetWindowDC(hwnd);
        if window.is_null() {
            return false;
        }
        let ready = repaint(hwnd, window);
        ReleaseDC(hwnd, window);
        ready
    }
}

pub(super) fn repaint_buffer(hwnd: HWND, buffer: HDC) {
    unsafe {
        if !buffer.is_null() && GetObjectType(buffer) == OBJ_MEMDC as u32 {
            repaint(hwnd, buffer);
        }
    }
}

unsafe fn repaint(hwnd: HWND, surface: HDC) -> bool {
    unsafe {
        let mut bounds = RECT::default();
        if GetWindowRect(hwnd, &raw mut bounds) == 0 {
            return false;
        }
        let width = bounds.right - bounds.left;
        let height = bounds.bottom - bounds.top;
        // The pale outline straddles the client boundary at 150% DPI.
        let band = (4 * GetDpiForWindow(hwnd).max(96)).div_ceil(96) as i32;
        if width <= 2 * band || height <= 2 * band {
            return false;
        }
        let edges = [
            (0, 0, band, height, 0, height / 2, 1, 0),
            (width - band, 0, band, height, width - 1, height / 2, -1, 0),
            (0, 0, width, band, width / 2, 0, 0, 1),
            (0, height - band, width, band, width / 2, height - 1, 0, -1),
        ];
        let mut memory: HDC = null_mut();
        let mut ready = true;
        for (left, top, width, height, x, y, dx, dy) in edges {
            let fill = GetPixel(surface, x + dx * band, y + dy * band);
            // Require a dark face next to a continuous pale line. A light
            // menu, native border, and isolated item pixels keep their colors.
            if fill > 0x00ff_ffff
                || [0, 8, 16]
                    .into_iter()
                    .any(|shift| (fill >> shift) & 0xff >= 0x80)
            {
                ready = false;
                continue;
            }
            // Zeroed pixels can precede the first paint of a cloaked window.
            ready &= fill & 0x00ff_ffff != 0;
            if !(0..band - 1).any(|i| {
                GetPixel(surface, x + dx * i, y + dy * i) == LIGHT_EDGE
                    && GetPixel(surface, x + dx * (i + 1), y + dy * (i + 1)) == LIGHT_EDGE
            }) {
                continue;
            }
            if memory.is_null() {
                memory = CreateCompatibleDC(surface);
                if memory.is_null() {
                    ready = false;
                    break;
                }
            }
            ready &= repair_strip(surface, memory, left, top, width, height, fill);
        }
        if !memory.is_null() {
            ready &= GdiFlush() != 0;
            DeleteDC(memory);
        }
        ready
    }
}

unsafe fn repair_strip(
    surface: HDC,
    memory: HDC,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    fill: u32,
) -> bool {
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = null_mut();
        let bitmap = CreateDIBSection(
            surface,
            &raw const info,
            DIB_RGB_COLORS,
            &raw mut pixels,
            null_mut(),
            0,
        );
        if bitmap.is_null() {
            return false;
        }
        let previous = SelectObject(memory, bitmap);
        let mut painted = false;
        if !previous.is_null() {
            if BitBlt(memory, 0, 0, width, height, surface, left, top, SRCCOPY) != 0
                && GdiFlush() != 0
            {
                let rgb = (fill & 0xff00) | ((fill & 0xff) << 16) | (fill >> 16);
                let pixels = std::slice::from_raw_parts_mut(
                    pixels.cast::<u32>(),
                    width as usize * height as usize,
                );
                for pixel in pixels {
                    if *pixel & 0x00ff_ffff == LIGHT_EDGE {
                        *pixel = (*pixel & 0xff00_0000) | rgb;
                    }
                }
                painted = BitBlt(surface, left, top, width, height, memory, 0, 0, SRCCOPY) != 0;
            }
            SelectObject(memory, previous);
        }
        DeleteObject(bitmap);
        painted
    }
}
