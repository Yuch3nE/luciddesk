use super::tone::mix_channels;
use super::{Alignment, Bounds, Canvas, LinkIcon, State, Tone};
use crate::control_style::{self as style, Palette};

/// Tactile external-resource link tile with leading icon well and gliding arrow.
pub struct ResourceTile;

impl ResourceTile {
    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        icon: &str,
        label: &str,
        state: State,
        hover: f32,
        press: f32,
    ) {
        let hover = state.feedback(hover);
        let press = state.feedback(press);
        let (wash, well_fill) = {
            let palette = canvas.palette();
            let dark = palette.dark;
            let wash_alpha = hover * (if dark { 0.055 } else { 0.032 })
                + press * (if dark { 0.04 } else { 0.025 });
            let wash = (wash_alpha > 0.001).then(|| palette.neutral(wash_alpha));
            let well_fill = if hover > 0.01 {
                let base = palette.specimen_fill();
                let tint = Palette::rgba(palette.accent, if dark { 0.15 } else { 0.10 });
                mix_channels(base, tint, hover)
            } else {
                palette.specimen_fill()
            };
            (wash, well_fill)
        };
        let radius = 8.0;
        if let Some(wash) = wash {
            canvas.fill_rgba(bounds, radius, wash);
        }
        if state.focused {
            canvas.stroke(bounds, radius, style::FOCUS_STROKE, Tone::Accent);
        } else if hover > 0.01 || press > 0.01 {
            canvas.elevation_border(bounds, radius, style::ElevationKind::Control, hover, press);
        }
        let well_size = 28.0;
        let well = Bounds::new(
            bounds.x + 10.0,
            bounds.y + (bounds.height - well_size) * 0.5,
            well_size,
            well_size,
        );
        canvas.fill_rgba(well, 6.0, well_fill);
        let icon_tone = if !state.enabled {
            Tone::Disabled
        } else if hover > 0.35 {
            Tone::AccentInk
        } else {
            Tone::Muted
        };
        canvas.text(
            well,
            icon,
            Alignment::ActionIcon,
            state.tone(Tone::AccentInk),
        );
        let arrow_slot = bounds.icon_slot(bounds.x + bounds.width - 26.0);
        LinkIcon::External.paint(canvas, arrow_slot, icon_tone, hover);
        let text_left = well.x + well.width + 10.0;
        let text_right = (arrow_slot.x - 8.0).max(text_left + 1.0);
        canvas.text(
            Bounds::new(text_left, bounds.y, text_right - text_left, bounds.height),
            label,
            Alignment::Leading,
            state.text(),
        );
    }
}
