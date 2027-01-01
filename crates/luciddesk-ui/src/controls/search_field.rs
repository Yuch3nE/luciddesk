use super::{Alignment, Bounds, Canvas, State, TextField, Tone};
use crate::control_style as style;

/// Fluent 2 search input chrome: elevated text field + search icon + optional clear glyph.
pub struct SearchField;

impl SearchField {
    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        placeholder: &str,
        has_clear: bool,
        state: State,
    ) {
        TextField::paint(canvas, bounds, state);
        if !placeholder.is_empty() {
            canvas.text(
                bounds.label(40.0, 40.0),
                placeholder,
                Alignment::Leading,
                Tone::Muted,
            );
        }
        canvas.text(
            bounds.icon_slot(bounds.x + 16.0),
            style::SEARCH_ICON,
            Alignment::Icon,
            Tone::Muted,
        );
        if has_clear {
            canvas.text(
                bounds.icon_slot(bounds.x + bounds.width - 32.0),
                style::CLEAR_ICON,
                Alignment::Icon,
                Tone::Muted,
            );
        }
    }
}
