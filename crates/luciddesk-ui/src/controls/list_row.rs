use super::{Alignment, Bounds, Canvas, State, Tone};
use crate::control_style::{self as style, Palette};

/// Selectable Fluent 2 list row (e.g., font/option picker) with optional accent bar, checkmark, and tag pill.
pub struct ListRow;

impl ListRow {
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        canvas: &mut impl Canvas,
        bounds: Bounds,
        label: &str,
        show_selection_indicator: bool,
        tag: Option<(&str, f32)>,
        state: State,
        select_amount: f32,
        hover_amount: f32,
    ) {
        let hover = state.feedback(hover_amount);
        let select = select_amount.clamp(0.0, 1.0);
        let hover_only = hover * (1.0 - select);
        let select_only = select * (1.0 - hover);
        let both = select * hover;
        let palette = canvas.palette();
        let combined_alpha = hover_only * (if palette.dark { 0.05 } else { 0.032 })
            + select_only * (if palette.dark { 0.07 } else { 0.045 })
            + both * (if palette.dark { 0.09 } else { 0.060 });
        if combined_alpha > 0.001 {
            let wash = palette.neutral(combined_alpha);
            canvas.fill_rgba(bounds, style::RADIUS, wash);
        }
        if state.focused {
            canvas.stroke(bounds, style::RADIUS, style::FOCUS_STROKE, Tone::Accent);
        }
        let text_left = bounds.x + style::ROW_INSET;
        let mut text_right = bounds.x + bounds.width;
        if show_selection_indicator {
            text_right -= 36.0;
            if select > 0.01 {
                let bar_h = 6.0 + 10.0 * select;
                let bar = bounds.indicator(3.0, bar_h);
                let accent = Palette::rgba(canvas.palette().accent, select);
                canvas.fill_rgba(bar, style::PILL_RADIUS, accent);
                canvas.text(
                    bounds.icon_slot(bounds.x + bounds.width - 28.0),
                    style::CHECK_MARK,
                    Alignment::Icon,
                    Tone::Accent,
                );
            }
        }
        if let Some((tag_label, tag_text_width)) = tag {
            let tag_w = tag_text_width + 14.0;
            let tag_bounds = Bounds::new(
                text_right - tag_w,
                bounds.y + (bounds.height - 20.0) * 0.5,
                tag_w,
                20.0,
            );
            let fill = canvas.palette().specimen_fill();
            let edge = canvas.palette().divider();
            canvas.fill_rgba(tag_bounds, 10.0, fill);
            canvas.stroke_rgba(tag_bounds, 10.0, 1.0, edge);
            canvas.text(
                Bounds::new(
                    tag_bounds.x + 7.0,
                    tag_bounds.y,
                    tag_text_width.max(1.0),
                    tag_bounds.height,
                ),
                tag_label,
                Alignment::Supporting,
                Tone::Muted,
            );
            text_right = tag_bounds.x - 8.0;
        }
        canvas.text(
            Bounds::new(
                text_left,
                bounds.y,
                (text_right - text_left).max(1.0),
                bounds.height,
            ),
            label,
            Alignment::Leading,
            state.text(),
        );
    }
}
