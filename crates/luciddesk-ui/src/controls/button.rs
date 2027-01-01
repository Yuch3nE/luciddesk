use super::tone::mix_channels;
use super::{Alignment, Bounds, Canvas, State, Tone, mix_tones};
use crate::control_style as style;

#[derive(Clone, Copy)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Selected,
}

impl ButtonKind {
    pub fn paint(self, canvas: &mut impl Canvas, bounds: Bounds, label: &str, state: State) {
        self.paint_with_hover(canvas, bounds, label, state, state.hover());
    }

    pub fn paint_with_hover(
        self,
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        hover: f32,
    ) {
        self.paint_animated(canvas, bounds, label, state, hover, 0.0);
    }

    pub fn paint_animated(
        self,
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        hover: f32,
        press: f32,
    ) {
        let primary = matches!(self, Self::Primary);
        let selected = state.enabled && matches!(self, Self::Selected);
        let hover = hover.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        let text = match (self, state.enabled) {
            (Self::Primary, true) => {
                let effective = (hover * (1.0 - 0.65 * press)).clamp(0.0, 1.0);
                if press > 0.0 {
                    let base =
                        mix_tones(Tone::Accent, Tone::AccentHover, canvas.palette(), effective);
                    let darkened =
                        base.map(|channel| (channel * (1.0 - 0.12 * press)).clamp(0.0, 1.0));
                    if canvas.fill_rgb(bounds, style::RADIUS, darkened).is_err() {
                        canvas.fill(bounds, style::RADIUS, Tone::Accent);
                    }
                } else {
                    canvas.fill_between(
                        bounds,
                        style::RADIUS,
                        Tone::Accent,
                        Tone::AccentHover,
                        effective,
                    );
                }
                Tone::OnAccent
            }
            (Self::Secondary, true) => {
                if press > 0.0 {
                    let hovered =
                        mix_tones(Tone::Surface, Tone::Hover, canvas.palette(), hover.max(0.5));
                    let edge = mix_tones(Tone::Hover, Tone::Border, canvas.palette(), 0.28);
                    let pressed = mix_channels(hovered, edge, press);
                    if canvas.fill_rgb(bounds, style::RADIUS, pressed).is_err() {
                        canvas.fill(bounds, style::RADIUS, Tone::Hover);
                    }
                } else {
                    canvas.fill_between(bounds, style::RADIUS, Tone::Surface, Tone::Hover, hover);
                }
                Tone::Ink
            }
            (Self::Selected, true) => {
                if press > 0.0 {
                    canvas.fill_between(
                        bounds,
                        style::RADIUS,
                        Tone::Selection,
                        Tone::Accent,
                        0.10 * press,
                    );
                } else {
                    canvas.fill_between(
                        bounds,
                        style::RADIUS,
                        Tone::Selection,
                        Tone::Selection,
                        0.0,
                    );
                }
                Tone::AccentInk
            }
            (_, false) => {
                canvas.fill_between(
                    bounds,
                    style::RADIUS,
                    Tone::DisabledSurface,
                    Tone::DisabledSurface,
                    0.0,
                );
                Tone::Disabled
            }
        };
        if primary && state.enabled {
            if state.focused {
                let inset = style::PRIMARY_FOCUS_INSET;
                canvas.stroke(
                    bounds.inset(inset, inset),
                    style::RADIUS - inset,
                    style::FOCUS_STROKE,
                    Tone::OnAccent,
                );
            } else {
                canvas.elevation_border(
                    bounds,
                    style::RADIUS,
                    style::ElevationKind::Accent,
                    hover,
                    press,
                );
            }
        } else if selected && !state.focused {
            canvas.stroke(bounds, style::RADIUS, 1.0, Tone::Accent);
        } else {
            state.elevated_border(canvas, bounds, style::ElevationKind::Control, hover, press);
        }
        canvas.text(
            bounds.inset(style::BUTTON_PADDING / 2.0, 0.0),
            label,
            Alignment::Center,
            text,
        );
    }

    /// RGBA for the secondary button surface on a translucent background.
    pub(crate) fn material_fill(dark: bool, enabled: bool, hover: f32, press: f32) -> [f32; 4] {
        let hover = hover.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        if !enabled {
            if dark {
                [1.0, 1.0, 1.0, 0.0419]
            } else {
                [0.976, 0.976, 0.976, 0.30]
            }
        } else if dark {
            let base = 0.0605 + (0.0837 - 0.0605) * hover;
            let alpha = base + (0.0326 - base) * press;
            [1.0, 1.0, 1.0, alpha]
        } else {
            let base = 0.70 + (0.52 - 0.70) * hover;
            let alpha = base + (0.32 - base) * press;
            [1.0, 1.0, 1.0, alpha]
        }
    }

    /// Paint a button over a material supplied by the host.
    pub(crate) fn paint_on_material(
        self,
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        hover: f32,
        press: f32,
    ) {
        let hover = hover.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        let dark = canvas.palette().dark;
        let primary = matches!(self, Self::Primary);
        if primary && state.enabled {
            // WinUI 3 AccentFillColorDefault: crisp opaque fill on material surfaces.
            self.paint_animated(canvas, bounds, label, state, hover, press);
            return;
        }
        // WinUI 3 ControlFillColorDefault / Secondary / Tertiary / Disabled on Mica/Acrylic/Glass.
        let fill = Self::material_fill(dark, state.enabled, hover, press);
        canvas.fill_rgba(bounds, style::RADIUS, fill);
        if !state.enabled {
            canvas.stroke_rgba(
                bounds,
                style::RADIUS,
                1.0,
                canvas.palette().neutral(if dark { 0.0698 } else { 0.0578 }),
            );
        } else {
            state.elevated_border(canvas, bounds, style::ElevationKind::Control, hover, press);
        }
        let text = state.text();
        let text_bounds = Bounds {
            y: bounds.y + 0.5 * press,
            ..bounds
        };
        canvas.text(text_bounds, label, Alignment::Center, text);
    }
}
