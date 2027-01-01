use super::{Alignment, Bounds, Canvas, State, Tone};
use crate::control_style as style;

pub struct ComboBox;

impl ComboBox {
    pub fn paint(canvas: &mut impl Canvas, bounds: Bounds, label: &str, state: State, open: bool) {
        Self::paint_animated(canvas, bounds, label, state, open, state.hover(), 0.0);
    }

    pub fn paint_animated(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        open: bool,
        hover: f32,
        press: f32,
    ) {
        let hover = hover.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        if !state.enabled {
            canvas.fill(bounds, style::RADIUS, Tone::DisabledSurface);
            canvas.stroke(bounds, style::RADIUS, 1.0, Tone::DisabledBorder);
        } else {
            // The open popup keeps the resting fill; only hover and press lighten it.
            canvas.fill_between(
                bounds,
                style::RADIUS,
                Tone::Surface,
                Tone::Hover,
                hover.max(press),
            );
            canvas.elevation_border(
                bounds,
                style::RADIUS,
                style::ElevationKind::Control,
                hover,
                press,
            );
            // Keyboard focus only: WinUI's PointerFocused state has no highlight ring.
            if state.focused {
                let ring = style::COMBO_FOCUS_INSET;
                canvas.stroke(
                    bounds.inset(-ring, -ring),
                    style::COMBO_FOCUS_RADIUS,
                    style::FOCUS_STROKE,
                    Tone::Ink,
                );
                let accent = style::Palette::rgba(canvas.palette().accent, 1.0);
                canvas.fill_rgba(
                    bounds.indicator(1.0, style::PILL_HEIGHT),
                    style::PILL_RADIUS,
                    accent,
                );
            }
        }
        let inset = if bounds.width < 112.0 {
            8.0
        } else {
            style::COMBO_TEXT_INSET
        };
        let icon_width = style::ICON_SIZE;
        let label_width =
            (bounds.width - inset - style::COMBO_CHEVRON_INSET - icon_width - style::ICON_GAP)
                .max(1.0);
        canvas.text(
            Bounds::new(bounds.x + inset, bounds.y, label_width, bounds.height),
            label,
            Alignment::Leading,
            state.text(),
        );
        let nudge = if state.enabled && !open {
            hover + 0.75 * press
        } else {
            0.0
        };
        canvas.text(
            Bounds::new(
                bounds.x + bounds.width - style::COMBO_CHEVRON_INSET - icon_width,
                bounds.y + nudge,
                icon_width,
                bounds.height,
            ),
            if open {
                style::CHEVRON_UP
            } else {
                style::CHEVRON_DOWN
            },
            Alignment::Icon,
            if !state.enabled {
                Tone::Disabled
            } else if state.focused {
                Tone::Ink
            } else {
                Tone::Muted
            },
        );
    }
}
