use super::{Alignment, Bounds, Canvas, State, Tone};
use crate::control_style as style;

/// Low-emphasis actions share the same frame and icon grid.
#[derive(Clone, Copy)]
pub enum InlineControl<'a> {
    Quiet(&'a str),
    Icon { glyph: &'a str, selected: bool },
    Disclosure { expanded: bool, tinted: bool },
    SectionDisclosure { expanded: bool },
    Link(&'a str),
}

impl InlineControl<'_> {
    const COMPACT_INSET: f32 = 4.0;
    pub const DISCLOSURE_LABEL_INSET: f32 =
        Self::COMPACT_INSET + style::ICON_SLOT + style::ICON_GAP;
    pub const SECTION_DISCLOSURE_PADDING: f32 = style::BUTTON_GAP;

    pub fn paint<C: Canvas>(self, canvas: &mut C, bounds: Bounds, label: &str, state: State) {
        let selected = state.enabled
            && matches!(
                self,
                Self::Icon { selected: true, .. }
                    | Self::Disclosure {
                        expanded: true,
                        tinted: true
                    }
            );
        let plain_disclosure = matches!(self, Self::Disclosure { tinted: false, .. });
        if selected || state.enabled && state.active && !plain_disclosure {
            canvas.fill(
                bounds,
                style::RADIUS,
                if selected {
                    Tone::Selection
                } else {
                    Tone::Hover
                },
            );
        }
        if matches!(self, Self::SectionDisclosure { .. }) {
            if state.enabled && state.focused {
                canvas.stroke(bounds, style::RADIUS, 1.0, Tone::Accent);
            }
        } else {
            state.focus(canvas, bounds);
        }
        let accent = state.tone(Tone::AccentInk);
        let leading = |canvas: &mut C, icon: &str, inset: f32, text: Tone| {
            let label_inset = inset + style::ICON_SLOT + style::ICON_GAP;
            canvas.text(
                bounds.icon_slot(bounds.x + inset),
                icon,
                Alignment::Icon,
                text,
            );
            canvas.text(
                bounds.label(label_inset, style::ICON_GAP),
                label,
                Alignment::Leading,
                text,
            );
        };
        match self {
            Self::Quiet(icon) => leading(canvas, icon, 12.0, accent),
            Self::Icon { glyph, .. } => canvas.text(
                bounds,
                glyph,
                Alignment::ActionIcon,
                if selected { accent } else { state.text() },
            ),
            Self::Disclosure { expanded, tinted } => leading(
                canvas,
                if expanded {
                    style::CHEVRON_DOWN
                } else {
                    style::CHEVRON_RIGHT
                },
                Self::COMPACT_INSET,
                if !tinted && state.active {
                    accent
                } else {
                    state.text()
                },
            ),
            Self::SectionDisclosure { expanded } => leading(
                canvas,
                if expanded {
                    style::CHEVRON_DOWN
                } else {
                    style::CHEVRON_RIGHT
                },
                Self::COMPACT_INSET + Self::SECTION_DISCLOSURE_PADDING,
                state.text(),
            ),
            Self::Link(glyph) => {
                let (text, icon) = bounds.link_parts();
                canvas.text(text, label, Alignment::Supporting, accent);
                canvas.text(icon, glyph, Alignment::Icon, accent);
            }
        }
    }
}
