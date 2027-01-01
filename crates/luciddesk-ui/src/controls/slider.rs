use super::{Bounds, Canvas, State, motion};
use crate::control_style::Palette;

/// Fluent 2 slider with optional RGB channel rail tint and radial hover/press halo.
#[derive(Clone, Copy)]
pub struct SliderControl {
    pub value: f32,
    pub max: f32,
    pub centered: bool,
    pub channel: Option<u8>,
    pub inset: f32,
}

impl SliderControl {
    pub const DEFAULT_INSET: f32 = 8.0;

    /// Return the new value for a horizontal slider key. Other keys stay with the host.
    #[must_use]
    pub fn key_step(key: u16, value: f32, (min, max): (f32, f32), increment: f32) -> Option<f32> {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_END, VK_HOME, VK_LEFT, VK_RIGHT};
        match key {
            VK_LEFT => Some((value - increment).max(min)),
            VK_RIGHT => Some((value + increment).min(max)),
            VK_HOME => Some(min),
            VK_END => Some(max),
            _ => None,
        }
    }

    fn rail(bounds: Bounds, inset: f32) -> (f32, f32) {
        let inset = inset.clamp(0.0, bounds.width.max(0.0) * 0.5);
        (bounds.x + inset, bounds.x + bounds.width - inset)
    }

    /// Map a pointer position to the same rail used for the thumb.
    #[must_use]
    pub fn fraction_at(bounds: Bounds, x: f32, inset: f32) -> f32 {
        let (left, right) = Self::rail(bounds, inset);
        if right <= left {
            return 0.0;
        }
        ((x - left) / (right - left)).clamp(0.0, 1.0)
    }

    pub fn paint(
        self,
        canvas: &mut impl Canvas,
        bounds: Bounds,
        state: State,
        thumb: motion::SliderThumb,
        hover: f32,
        press: f32,
    ) {
        let palette = canvas.palette();
        let dark = palette.dark;
        let track_color = palette.neutral(if dark { 0.22 } else { 0.16 });
        let thumb_border = palette.neutral(if dark { 0.16 } else { 0.15 });
        let thumb_fill = Palette::rgba(palette.slider_thumb, if dark { 0.94 } else { 0.96 });
        let edge = palette.neutral(if dark { 0.08 } else { 0.05 });
        let ink_rgb = match self.channel {
            Some(0) => palette.danger,
            Some(1) => palette.success,
            Some(_) => palette.info,
            None => palette.accent,
        };
        let muted = palette.muted;
        let ink = Palette::rgba(ink_rgb, 1.0);
        let cy = bounds.y + bounds.height * 0.5;
        let (left, right) = Self::rail(bounds, self.inset);
        let fraction = if self.max > 0.0 {
            (self.value / self.max).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let cx = left + (right - left) * fraction;
        // Leave a half-DIP overlap at the rim to hide rounding at the join
        // without showing a stripe through the translucent thumb.
        let gap = thumb.outer - 0.5;
        let before = cx - gap;
        let after = cx + gap;
        let rail = |start: f32, end: f32| {
            (end > start).then(|| Bounds::new(start, cy - 2.0, end - start, 4.0))
        };
        for segment in [rail(left, before), rail(after, right)]
            .into_iter()
            .flatten()
        {
            canvas.fill_rgba(segment, 2.0, track_color);
            if self.channel.is_some() {
                canvas.fill_rgba(
                    segment,
                    2.0,
                    Palette::rgba(ink_rgb, if dark { 0.22 } else { 0.16 }),
                );
            }
        }
        let origin = if self.centered {
            f32::midpoint(left, right)
        } else {
            left
        };
        if self.centered {
            let visibility = ((cx - origin).abs() - gap).clamp(0.0, 1.0);
            if visibility > 0.0 {
                canvas.fill_rgba(
                    Bounds::new(origin - 0.5, cy - 5.0, 1.0, 10.0),
                    0.0,
                    Palette::rgba(muted, visibility),
                );
            }
        }
        let active = if cx < origin {
            rail(after, origin)
        } else {
            rail(origin, before)
        };
        if let Some(active) = active {
            canvas.fill_rgba(active, 2.0, ink);
        }

        // Feather the edge and hover halo over the existing material without
        // copying the background or blurring the solid value indicator.
        let mut feather = |radius: f32, [r, g, b, a]: [f32; 4]| {
            for (offset, weight) in [(1.0, 0.16), (0.0, 0.32), (-1.0, 0.52)] {
                canvas.fill_circle(cx, cy, radius + offset, [r, g, b, a * weight]);
            }
        };
        let halo = 0.12 * hover.clamp(0.0, 1.0) + 0.10 * press.clamp(0.0, 1.0);
        if state.enabled && halo > 0.01 {
            feather(thumb.outer + 3.0, Palette::rgba(ink_rgb, halo));
        }
        feather(thumb.outer + 1.25, edge);
        canvas.fill_circle(cx, cy, thumb.outer, thumb_fill);
        canvas.stroke_circle(cx, cy, thumb.outer, 1.0, thumb_border);
        canvas.fill_circle(cx, cy, thumb.inner, ink);
        state.focus(canvas, bounds);
    }
}
