use super::{Alignment, Bounds, Canvas, LinkIcon, NeutralPill, State, Tone};
use crate::control_style::{self as style, Palette};

/// Interactive accent-tinted capsule with a leading reset glyph to restore global inheritance.
pub struct ResetPill;

impl ResetPill {
    pub const HEIGHT: f32 = NeutralPill::HEIGHT;
    pub const ICON_WIDTH: f32 = 12.0;
    pub const ICON_GAP: f32 = 3.0;
    const TEXT_START: f32 = NeutralPill::PADDING_X + Self::ICON_WIDTH + Self::ICON_GAP;
    pub const HORIZONTAL_SPACE: f32 = Self::TEXT_START + NeutralPill::PADDING_X;

    #[must_use]
    pub fn width(text_width: f32) -> f32 {
        text_width + Self::HORIZONTAL_SPACE
    }

    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        hover: f32,
        press: f32,
    ) {
        let hover = state.feedback(hover);
        let press = state.feedback(press);
        let palette = canvas.palette();
        let radius = bounds.height * 0.5;
        let fill = if state.enabled {
            let alpha = if palette.dark {
                0.13 + 0.08 * hover - 0.04 * press
            } else {
                0.09 + 0.06 * hover - 0.03 * press
            };
            Palette::rgba(palette.accent, alpha.clamp(0.0, 1.0))
        } else {
            palette.neutral(if palette.dark { 0.042 } else { 0.032 })
        };
        canvas.fill_rgba(bounds, radius, fill);
        if state.enabled && state.focused {
            canvas.stroke(bounds, radius, style::FOCUS_STROKE, Tone::Accent);
        }
        let tone = state.tone(Tone::AccentInk);
        let slot = Bounds::new(
            bounds.x + NeutralPill::PADDING_X,
            bounds.y,
            Self::ICON_WIDTH,
            bounds.height,
        );
        LinkIcon::Reset.paint(canvas, slot, tone, hover);
        let text_w = (bounds.width - Self::HORIZONTAL_SPACE + 2.0).max(1.0);
        canvas.text(
            Bounds::new(
                bounds.x + Self::TEXT_START - 1.0,
                bounds.y,
                text_w,
                bounds.height,
            ),
            label,
            Alignment::Pill,
            tone,
        );
    }
}
