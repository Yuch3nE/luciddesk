use super::tone::mix_channels;
use super::{Bounds, Canvas, State, Tone};
use crate::control_style::Palette;
use windows::canvas::Rect;

pub struct Toggle {
    pub selected: bool,
    pub progress: f32,
}

impl Toggle {
    pub const WIDTH: f32 = 46.0;
    pub const HEIGHT: f32 = 24.0;

    /// Place the full hit target against the right edge of a row or action slot.
    #[must_use]
    pub fn hit_bounds(slot: Rect) -> Rect {
        Rect::from_xywh(
            slot.right - Self::WIDTH,
            slot.top + (slot.height() - Self::HEIGHT) * 0.5,
            Self::WIDTH,
            Self::HEIGHT,
        )
    }

    // Keep the host's hit target intact, with room for an outer focus ring.
    pub(super) fn track(hit: Bounds) -> Bounds {
        hit.inset(
            (hit.width - 40.0).max(0.0) * 0.5,
            (hit.height - 20.0).max(0.0) * 0.5,
        )
    }

    pub fn thumb(track: Bounds, progress: f32) -> Bounds {
        Self::thumb_with_feedback(track, progress, 0.0, 0.0)
    }

    pub fn thumb_with_feedback(track: Bounds, progress: f32, hover: f32, press: f32) -> Bounds {
        let progress = progress.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        let inset = 4.0 - hover.clamp(0.0, 1.0).max(press);
        let diameter = (track.height - 2.0 * inset).max(0.0);
        // Stretch toward the other end on press, keeping the outer edge anchored.
        let width = (diameter + 4.0 * press).min((track.width - 2.0 * inset).max(0.0));
        let travel = (track.width - 2.0 * inset - width).max(0.0);
        Bounds::new(
            track.x + inset + travel * progress,
            track.y + (track.height - diameter) * 0.5,
            width,
            diameter,
        )
    }

    pub fn paint_animated<C: Canvas>(
        self,
        canvas: &mut C,
        bounds: Bounds,
        state: State,
        hover: f32,
        press: f32,
    ) -> Result<(), C::Error> {
        let track = Self::track(bounds);
        let radius = track.height * 0.5;
        let palette = canvas.palette();
        let on_accent = Palette::unpack_rgb(palette.on_accent);
        if !state.enabled {
            let thumb = Self::thumb(track, if self.selected { 1.0 } else { 0.0 });
            if self.selected {
                canvas.fill_rgba(track, radius, Palette::rgba(palette.accent, 0.38));
                canvas.fill_rgb(thumb, thumb.height * 0.5, on_accent)?;
            } else {
                canvas.stroke(track, radius, 1.0, Tone::DisabledBorder);
                canvas.fill(thumb, thumb.height * 0.5, Tone::Disabled);
            }
            return Ok(());
        }

        let progress = self.progress.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        let feedback = hover.clamp(0.0, 1.0).max(press);
        let accent = super::mix_tones(
            Tone::Accent,
            Tone::AccentHover,
            palette,
            feedback * (1.0 - press),
        );
        let color = mix_channels(
            Palette::unpack_rgb(palette.toggle_off_thumb),
            on_accent,
            progress,
        );
        // The host has already painted its material. Leave it untouched when
        // off and fade in only the accent tint, including on solid cards.
        if progress > 0.0 {
            canvas.fill_rgba(
                track,
                radius,
                [accent[0], accent[1], accent[2], 0.84 * progress],
            );
        }
        if progress < 1.0 {
            let palette = canvas.palette();
            let edge = if canvas.translucent_fills() {
                let opacity = if palette.dark { 0.48 } else { 0.46 };
                palette.neutral((opacity + 0.16 * feedback) * (1.0 - progress))
            } else {
                let [r, g, b] = mix_channels(
                    Palette::unpack_rgb(palette.toggle_off_border),
                    Palette::unpack_rgb(palette.toggle_off_border_hover),
                    feedback,
                );
                [r, g, b, 1.0 - progress]
            };
            canvas.stroke_rgba(track, radius, 1.0, edge);
        }

        let thumb = Self::thumb_with_feedback(track, progress, feedback, press);
        canvas.fill_rgb(thumb, thumb.height * 0.5, color)?;
        if state.focused {
            canvas.stroke(track.inset(-2.0, -2.0), radius + 2.0, 1.0, Tone::Accent);
        }
        Ok(())
    }
}
