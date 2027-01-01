use super::{GAP, INSET};
use crate::{control_style as style, controls::NeutralPill};
use windows::canvas::Rect;

/// Text, optional badge, busy indicator and action slot on a settings card.
pub struct SettingsCard<'a> {
    pub title: &'a str,
    pub description: &'a str,
    pub wrap_description: bool,
    pub badge_width: Option<f32>,
    pub action_width: f32,
    pub activity: bool,
}

pub struct CardLayout {
    pub bounds: Rect,
    pub title: Rect,
    pub description: Option<Rect>,
    pub badge: Option<Rect>,
    pub activity: Option<Rect>,
    pub action: Rect,
}

impl SettingsCard<'_> {
    pub const MIN_LABEL_WIDTH: f32 = 96.0;
    pub const DESCRIPTION_HEIGHT: f32 = 18.0;

    fn text_column(&self, width: f32, title_width: f32) -> (f32, bool) {
        let inner = width - 2.0 * INSET;
        let available_inline = inner - self.action_width - INSET;
        // A short title such as "Theme" can share a row with all five choices.
        let label_min =
            if self.description.is_empty() && self.badge_width.is_none() && !self.activity {
                title_width.ceil().min(Self::MIN_LABEL_WIDTH)
            } else {
                Self::MIN_LABEL_WIDTH
            };
        let stacked = self.action_width > 0.0 && available_inline < label_min;
        let text_width = if stacked || self.action_width == 0.0 {
            inner
        } else {
            available_inline.max(1.0)
        };
        (text_width, stacked)
    }

    /// The host measures text with the same fonts it uses for painting.
    pub fn layout(
        self,
        x: f32,
        y: f32,
        width: f32,
        measure_width: impl Fn(&str, f32) -> f32,
        measure_height: impl Fn(&str, f32, f32) -> f32,
    ) -> CardLayout {
        let Self {
            title,
            description,
            wrap_description,
            badge_width,
            action_width,
            activity,
        } = self;
        let has_note = badge_width.is_some();
        let title_width = measure_width(title, style::TEXT);
        let badge_natural = badge_width.unwrap_or_default();
        let (text_width, stacked) = self.text_column(width, title_width);
        let indicator_width = if activity { 28.0 } else { 0.0 };
        let title_text_width = (text_width - indicator_width).max(1.0);
        let badge_width = badge_natural.min(title_text_width);
        let badge_inline = title_width + GAP + badge_width <= title_text_width;
        let badge_height = if has_note { NeutralPill::HEIGHT } else { 0.0 };
        let title_line_height = measure_height(title, style::TEXT, title_text_width)
            .max(20.0)
            .max(if badge_inline { badge_height } else { 0.0 });
        let title_height = title_line_height
            + if has_note && !badge_inline {
                badge_height + 4.0
            } else {
                0.0
            };
        let description_height = if description.is_empty() {
            0.0
        } else if action_width > 0.0 && !wrap_description {
            Self::DESCRIPTION_HEIGHT
        } else {
            measure_height(description, 12.0, text_width).max(Self::DESCRIPTION_HEIGHT)
        };
        let text_height = title_height
            + if description.is_empty() {
                0.0
            } else {
                3.0 + description_height
            };
        let (pad_y, min_height) = if description.is_empty() && !stacked {
            (12.0, 54.0)
        } else {
            (14.0, 64.0)
        };
        let action_height = if stacked { 12.0 + style::HEIGHT } else { 0.0 };
        let height = (text_height + 2.0 * pad_y + action_height).max(min_height);

        let top = if stacked {
            y + pad_y
        } else {
            y + (height - text_height) / 2.0
        };
        let left = x + INSET;
        let badge = has_note.then(|| {
            Rect::from_xywh(
                left + if badge_inline { title_width + GAP } else { 0.0 },
                top + if badge_inline {
                    (title_line_height - badge_height) / 2.0
                } else {
                    title_line_height + 4.0
                },
                badge_width,
                badge_height,
            )
        });
        let action_x = if stacked {
            left
        } else {
            x + width - INSET - action_width
        };
        let action_y = y + if stacked {
            height - pad_y - style::HEIGHT
        } else {
            (height - style::HEIGHT) / 2.0
        };
        CardLayout {
            bounds: Rect::from_xywh(x, y, width, height),
            title: Rect::from_xywh(left, top, title_text_width, title_line_height),
            description: (!description.is_empty()).then(|| {
                Rect::from_xywh(
                    left,
                    top + title_height + 3.0,
                    text_width,
                    description_height,
                )
            }),
            badge,
            activity: activity.then(|| {
                Rect::from_xywh(
                    left + title_text_width,
                    top,
                    indicator_width,
                    title_line_height,
                )
            }),
            action: Rect::from_xywh(action_x, action_y, action_width, style::HEIGHT),
        }
    }
}
