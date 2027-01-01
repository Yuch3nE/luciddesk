use super::{Alignment, Bounds, Canvas, State, Tone};
use crate::control_style as style;

/// A destination in a sidebar or a horizontal navigation row.
pub struct NavigationItem<'a> {
    pub icon: &'a str,
    pub selected: bool,
}

impl NavigationItem<'_> {
    pub const HEIGHT: f32 = 36.0;
    pub const LABEL_INSET: f32 = 48.0;
    pub const END_INSET: f32 = 12.0;
    pub const SIDEBAR_ICON_INSET: f32 = 12.0;
    pub const SIDEBAR_LABEL_INSET: f32 = 40.0;

    pub fn paint(self, canvas: &mut impl Canvas, bounds: Bounds, label: &str, state: State) {
        self.paint_insets(
            canvas,
            bounds,
            label,
            state,
            [18.0, Self::LABEL_INSET],
            true,
        );
    }

    pub fn paint_sidebar_with_indicator(
        self,
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        draw_indicator: bool,
    ) {
        self.paint_insets(
            canvas,
            bounds,
            label,
            state,
            [Self::SIDEBAR_ICON_INSET, Self::SIDEBAR_LABEL_INSET],
            draw_indicator,
        );
    }

    fn paint_insets(
        self,
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        state: State,
        [icon_inset, label_inset]: [f32; 2],
        draw_indicator: bool,
    ) {
        let selected = state.enabled && self.selected;
        if selected || (state.enabled && state.active) {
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
        if selected && draw_indicator {
            canvas.fill(
                bounds.indicator(3.0, style::PILL_HEIGHT),
                style::PILL_RADIUS,
                Tone::Accent,
            );
        }
        state.focus(canvas, bounds);
        let tone = if selected {
            Tone::AccentInk
        } else {
            state.text()
        };
        canvas.text(
            Bounds::new(bounds.x + icon_inset, bounds.y, 20.0, bounds.height),
            self.icon,
            Alignment::ActionIcon,
            tone,
        );
        canvas.text(
            bounds.label(label_inset, Self::END_INSET),
            label,
            Alignment::Leading,
            tone,
        );
    }
}
