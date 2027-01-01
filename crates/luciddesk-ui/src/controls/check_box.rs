use super::{Alignment, Bounds, Canvas, State, Tone, mix_tones};
use crate::control_style as style;

pub struct CheckBox;

impl CheckBox {
    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        checked: bool,
    ) {
        Self::paint_animated(canvas, bounds, label, state, checked, state.hover(), 0.0);
    }

    pub fn paint_animated(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        checked: bool,
        hover: f32,
        press: f32,
    ) {
        let hover = hover.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        if state.enabled && state.active {
            canvas.fill(bounds, style::RADIUS, Tone::Hover);
        }
        state.focus(canvas, bounds);
        let shrink = if state.enabled { 0.8 * press } else { 0.0 };
        let mark = Bounds::new(
            bounds.x + 4.0 + shrink,
            bounds.y + (bounds.height - 18.0) / 2.0 + shrink,
            18.0 - 2.0 * shrink,
            18.0 - 2.0 * shrink,
        );
        if checked {
            if state.enabled {
                canvas.fill_between(
                    mark,
                    4.0,
                    Tone::Accent,
                    Tone::AccentHover,
                    hover * (1.0 - 0.6 * press),
                );
            } else {
                canvas.fill(mark, 4.0, Tone::Disabled);
            }
            canvas.text(mark, style::CHECK_MARK, Alignment::Icon, Tone::OnAccent);
        } else {
            canvas.fill(mark, 4.0, state.surface());
            if state.enabled {
                let mix = mix_tones(
                    Tone::Border,
                    Tone::Muted,
                    canvas.palette(),
                    (0.55 + 0.35 * hover.max(press)).clamp(0.0, 1.0),
                );
                if canvas.stroke_rgb(mark, 4.0, 1.0, mix).is_err() {
                    canvas.stroke_between(
                        mark,
                        4.0,
                        1.0,
                        Tone::Border,
                        Tone::HoverBorder,
                        hover.max(press),
                    );
                }
            } else {
                canvas.stroke(mark, 4.0, 1.0, Tone::DisabledBorder);
            }
        }
        canvas.text(
            bounds.label(30.0, 4.0),
            label,
            Alignment::Leading,
            state.text(),
        );
    }
}
