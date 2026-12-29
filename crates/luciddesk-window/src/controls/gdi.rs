use super::{Alignment, Bounds, Canvas, Tone};
use super::motion::{PointerMotion, animations_enabled};
use crate::control_style::{self as style, Palette, colorref};
use std::{
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::*,
};

mod shapes;
pub(crate) use shapes::Antialiasing;

pub(crate) const POINTER_TIMER: usize = 0x4c47;

/// Offscreen 32-bit DIB paint that stamps `alpha = 255` on every pixel before blitting,
/// preventing DWM extended-frame glass from additively blending GDI controls (`alpha = 0`).
pub(crate) unsafe fn paint_opaque_buffered(dc: HDC, rect: RECT, paint: impl FnOnce(HDC, RECT)) {
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width <= 0 || height <= 0 {
        return;
    }
    let info = BITMAPINFO::top_down_rgb32(width, height);
    unsafe {
        let mem_dc = CreateCompatibleDC(dc);
        let mut bits = null_mut();
        let bitmap = if !mem_dc.is_null() {
            CreateDIBSection(mem_dc, &info, DIB_RGB_COLORS, &raw mut bits, null_mut(), 0)
        } else {
            null_mut()
        };
        if !mem_dc.is_null() && !bitmap.is_null() && !bits.is_null() {
            let old_bitmap = SelectObject(mem_dc, bitmap);
            let local = RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            };
            paint(mem_dc, local);
            GdiFlush();
            let length = width as usize * height as usize * 4;
            for pixel in std::slice::from_raw_parts_mut(bits.cast::<u8>(), length).chunks_exact_mut(4) {
                pixel[3] = 255;
            }
            BitBlt(dc, rect.left, rect.top, width, height, mem_dc, 0, 0, SRCCOPY);
            SelectObject(mem_dc, old_bitmap);
        } else {
            paint(dc, rect);
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        if !mem_dc.is_null() {
            DeleteDC(mem_dc);
        }
    }
}

pub(crate) fn pointer_feedback(hwnd: HWND, motion: &mut PointerMotion, hovered: bool, pressed: bool) -> f32 {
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

pub(crate) struct GdiCanvas<'a> {
    pub dc: HDC,
    pub scale: f32,
    pub palette: &'a Palette,
}

impl GdiCanvas<'_> {
    pub fn bounds(&self, rect: RECT) -> Bounds {
        Bounds::new(
            rect.left as f32 / self.scale,
            rect.top as f32 / self.scale,
            (rect.right - rect.left) as f32 / self.scale,
            (rect.bottom - rect.top) as f32 / self.scale,
        )
    }

    fn px(&self, dip: f32) -> i32 {
        (dip * self.scale).round() as i32
    }

    fn rect(&self, bounds: Bounds) -> RECT {
        RECT {
            left: self.px(bounds.x),
            top: self.px(bounds.y),
            right: self.px(bounds.x + bounds.width),
            bottom: self.px(bounds.y + bounds.height),
        }
    }

    fn round_rect(&self, bounds: Bounds, radius: f32, brush: HGDIOBJ, pen: HGDIOBJ) {
        let rect = self.rect(bounds);
        let diameter = self.px(radius * 2.0);
        unsafe {
            let old_brush = SelectObject(self.dc, brush);
            let old_pen = SelectObject(self.dc, pen);
            RoundRect(
                self.dc,
                rect.left,
                rect.top,
                rect.right,
                rect.bottom,
                diameter,
                diameter,
            );
            SelectObject(self.dc, old_pen);
            SelectObject(self.dc, old_brush);
        }
    }

    fn fill_color(&self, bounds: Bounds, radius: f32, rgb: u32) {
        if shapes::paint(self.dc, self.rect(bounds), radius * self.scale, rgb, 0.0) {
            return;
        }
        unsafe {
            let brush = CreateSolidBrush(colorref(rgb));
            self.round_rect(bounds, radius, brush, GetStockObject(NULL_PEN));
            DeleteObject(brush);
        }
    }

    pub(crate) fn icons<const N: usize>(&self, size: f32, icons: [(RECT, &str, u32); N]) {
        let characters = icons.map(|(_, icon, _)| icon.encode_utf16().next().unwrap());
        for family in [style::FLUENT_ICON_FONT, style::MDL2_ICON_FONT] {
            let face = windows_sys::wide(family);
            unsafe {
                let font = CreateFontW(
                    -self.px(size),
                    0,
                    0,
                    0,
                    FW_NORMAL as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    ANTIALIASED_QUALITY as u32,
                    0,
                    face.as_ptr(),
                );
                if font.is_null() {
                    continue;
                }
                let old_font = SelectObject(self.dc, font);
                let mut glyphs = [0; N];
                let found = GetGlyphIndicesW(
                    self.dc,
                    characters.as_ptr(),
                    N as i32,
                    glyphs.as_mut_ptr(),
                    GGI_MARK_NONEXISTING_GLYPHS,
                ) != GDI_ERROR as u32
                    && !glyphs.contains(&u16::MAX);
                if found {
                    let old_mode = SetBkMode(self.dc, TRANSPARENT as i32);
                    let old_align = SetTextAlign(self.dc, TA_LEFT | TA_BASELINE);
                    for ((slot, _, rgb), glyph) in icons.into_iter().zip(glyphs) {
                        self.center_glyph(slot, glyph, rgb, family == style::MDL2_ICON_FONT);
                    }
                    SetTextAlign(self.dc, old_align);
                    SetBkMode(self.dc, old_mode);
                }
                SelectObject(self.dc, old_font);
                DeleteObject(font);
                if found {
                    break;
                }
            }
        }
    }

    // MDL2's hinted black box can include a blank row on either edge.
    // Measure the visible ink at this DPI, keeping the original GDI baseline.
    fn mdl2_ink(&self, glyph: u16, transform: &MAT2) -> Option<GLYPHMETRICS> {
        const MASK_BYTES: u32 = 64 * 64;
        let mut metrics = GLYPHMETRICS::default();
        let mut mask = [0u8; MASK_BYTES as usize];
        let size = unsafe {
            GetGlyphOutlineW(self.dc, u32::from(glyph), GGO_GLYPH_INDEX | GGO_GRAY8_BITMAP,
                &raw mut metrics, MASK_BYTES, mask.as_mut_ptr().cast(), transform)
        } as usize;
        if size == 0 || size > mask.len() || metrics.gmBlackBoxX == 0 {
            return None;
        }
        let width = metrics.gmBlackBoxX as usize;
        let stride = width.next_multiple_of(4);
        let (mut left, mut top, mut right, mut bottom) = (width, metrics.gmBlackBoxY as usize, 0, 0);
        for (y, row) in mask[..size].chunks_exact(stride).enumerate() {
            for (x, &coverage) in row[..width].iter().enumerate() {
                // GGO_GRAY8_BITMAP represents full coverage as 64.
                if coverage <= 4 { continue; }
                left = left.min(x);
                right = right.max(x + 1);
                top = top.min(y);
                bottom = y + 1;
            }
        }
        if bottom == 0 { return None; }
        metrics.gmptGlyphOrigin.x += i32::try_from(left).ok()?;
        metrics.gmptGlyphOrigin.y -= i32::try_from(top).ok()?;
        metrics.gmBlackBoxX = u32::try_from(right - left).ok()?;
        metrics.gmBlackBoxY = u32::try_from(bottom - top).ok()?;
        Some(metrics)
    }

    fn center_glyph(&self, bounds: RECT, glyph: u16, rgb: u32, mdl2: bool) {
        let mut metrics = GLYPHMETRICS::default();
        let one = FIXED { fract: 0, value: 1 };
        let transform = MAT2 {
            eM11: one,
            eM22: one,
            ..Default::default()
        };
        unsafe {
            if let Some(ink) = mdl2.then(|| self.mdl2_ink(glyph, &transform)).flatten() {
                metrics = ink;
            } else if GetGlyphOutlineW(
                self.dc,
                u32::from(glyph),
                GGO_GLYPH_INDEX | GGO_METRICS,
                &raw mut metrics,
                0,
                null_mut(),
                &transform,
            ) == GDI_ERROR as u32
            {
                return;
            }
            let x = bounds.left + (bounds.right - bounds.left - metrics.gmBlackBoxX as i32) / 2
                - metrics.gmptGlyphOrigin.x;
            let y = bounds.top
                + (bounds.bottom - bounds.top - metrics.gmBlackBoxY as i32) / 2
                + metrics.gmptGlyphOrigin.y;
            let old_color = SetTextColor(self.dc, colorref(rgb));
            ExtTextOutW(
                self.dc,
                x,
                y,
                ETO_CLIPPED | ETO_GLYPH_INDEX,
                &bounds,
                &glyph,
                1,
                null(),
            );
            SetTextColor(self.dc, old_color);
        }
    }
}

impl Canvas for GdiCanvas<'_> {
    fn palette(&self) -> &Palette {
        self.palette
    }

    type Error = std::convert::Infallible;

    fn fill(&mut self, bounds: Bounds, radius: f32, tone: Tone) {
        self.fill_color(bounds, radius, tone.rgb(self.palette));
    }

    fn fill_rgb(&mut self, bounds: Bounds, radius: f32, rgb: [f32; 3]) -> Result<(), Self::Error> {
        let [r, g, b] = rgb.map(|value| (value * 255.0).round() as u32);
        self.fill_color(bounds, radius, (r << 16) | (g << 8) | b);
        Ok(())
    }

    fn fill_rgba(&mut self, bounds: Bounds, radius: f32, rgba: [f32; 4]) {
        if !shapes::paint_rgba(self.dc, self.rect(bounds), radius * self.scale, rgba, 0.0) {
            let [r, g, b, _] = rgba;
            let _ = self.fill_rgb(bounds, radius, [r, g, b]);
        }
    }

    fn stroke(&mut self, bounds: Bounds, radius: f32, thickness: f32, tone: Tone) {
        let rgb = tone.rgb(self.palette);
        if shapes::paint(
            self.dc,
            self.rect(bounds),
            radius * self.scale,
            rgb,
            thickness * self.scale,
        ) {
            return;
        }
        unsafe {
            let pen = CreatePen(
                PS_INSIDEFRAME,
                self.px(thickness),
                colorref(rgb),
            );
            self.round_rect(bounds, radius, GetStockObject(HOLLOW_BRUSH), pen);
            DeleteObject(pen);
        }
    }

    fn stroke_rgba(&mut self, bounds: Bounds, radius: f32, thickness: f32, rgba: [f32; 4]) {
        if !shapes::paint_rgba(
            self.dc,
            self.rect(bounds),
            radius * self.scale,
            rgba,
            thickness * self.scale,
        ) {
            self.stroke(bounds, radius, thickness, Tone::Border);
        }
    }

    fn elevation_border(
        &mut self,
        bounds: Bounds,
        radius: f32,
        kind: style::ElevationKind,
        hover: f32,
        press: f32,
    ) {
        let gradient = self.palette.elevation_gradient(kind, hover, press);
        if !shapes::paint_elevation(
            self.dc,
            self.rect(bounds),
            radius * self.scale,
            1.0,
            gradient,
        ) {
            self.stroke(bounds, radius, 1.0 / self.scale, Tone::Border);
        }
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, rgba: [f32; 4]) {
        shapes::paint_circle(
            self.dc,
            cx * self.scale,
            cy * self.scale,
            radius * self.scale,
            rgba,
            0.0,
        );
    }

    fn stroke_circle(&mut self, cx: f32, cy: f32, radius: f32, thickness: f32, rgba: [f32; 4]) {
        shapes::paint_circle(
            self.dc,
            cx * self.scale,
            cy * self.scale,
            radius * self.scale,
            rgba,
            thickness * self.scale,
        );
    }

    fn text(&mut self, bounds: Bounds, label: &str, alignment: Alignment, tone: Tone) {
        if label.is_empty() {
            return;
        }
        let mut rect = self.rect(bounds);
        if matches!(alignment, Alignment::Icon | Alignment::ActionIcon) {
            let size = if matches!(alignment, Alignment::Icon) {
                style::ICON_SIZE
            } else {
                style::ICON_SLOT
            };
            self.icons(size, [(rect, label, tone.rgb(self.palette))]);
            return;
        }
        let text: Vec<_> = label.encode_utf16().collect();
        let horizontal = if matches!(alignment, Alignment::Leading | Alignment::Supporting) {
            DT_LEFT
        } else {
            DT_CENTER
        };
        unsafe {
            let old_mode = SetBkMode(self.dc, TRANSPARENT as i32);
            let old_color = SetTextColor(self.dc, colorref(tone.rgb(self.palette)));
            DrawTextW(
                self.dc,
                text.as_ptr(),
                text.len() as i32,
                &raw mut rect,
                horizontal | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            SetTextColor(self.dc, old_color);
            SetBkMode(self.dc, old_mode);
        }
    }
}
