//! Reusable settings layout primitives; pages supply values and actions, never coordinates.
use super::*;
use super::super::control_style as style;
pub(super) use super::super::control_style::Palette;
use luciddesk_window::controls::{Bounds, NeutralPill, ResetPill, Scrollbar};

pub(super) fn widget_bounds(rect: Rect) -> Bounds {
    Bounds::new(rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top)
}

pub(super) struct Tokens;
impl Tokens {
    pub fn content_x() -> f32 {
        let entries = super::layout::navigation();
        Self::navigation_width(entries.iter().map(|entry| (entry.label.as_str(), entry.section)))
    }
    pub fn navigation_width<'a>(items: impl Iterator<Item = (&'a str, Option<&'a str>)>) -> f32 {
        let weight = windows::canvas::FontWeight(600);
        items
            .map(|(label, section)| (text_width_with_weight(label, Style::TEXT_SIZE, weight) + Self::NAV_LEFT + Self::NAV_RIGHT_GAP
                + NavigationItem::SIDEBAR_LABEL_INSET + NavigationItem::END_INSET)
                .max(section.map_or(0.0, |title| text_width_with_weight(title, Style::NAV_HEADING, weight) + Self::NAV_LEADING + Self::MARGIN)))
            .fold(244.0_f32, f32::max)
            .min(344.0)
    }
    pub const MARGIN: f32 = 24.0;
    pub const NAV_LEFT: f32 = 8.0;
    pub const NAV_LEADING: f32 = Self::NAV_LEFT + NavigationItem::SIDEBAR_ICON_INSET;
    pub const NAV_RIGHT_GAP: f32 = Self::MARGIN + Self::NAV_LEFT;
    pub const GAP: f32 = 8.0;
    pub const INSET: f32 = 16.0;
    pub const CARD_RADIUS: f32 = luciddesk_window::control_style::CARD_RADIUS;
    pub const CONTROL_HEIGHT: f32 = Style::CONTROL_HEIGHT;
    pub const CHECKBOX_INSET: f32 = 40.0;
    pub const ROW_HEIGHT: f32 = 38.0;
    pub const SEARCH_HEIGHT: f32 = 36.0;
    pub const MAX_WIDTH: f32 = 1000.0;
    const MIN_LABEL_WIDTH: f32 = 96.0;
    const DESCRIPTION_HEIGHT: f32 = 18.0;
    const INLINE_DESCRIPTION: usize = 0;
    pub(super) const SUPPORTING_TEXT: usize = 6;
    pub const VALUE_TEXT: usize = 7;
    pub const CONTROL_TEXT: usize = 9;
    pub const STATUS_GOOD: usize = 10;
    pub const STATUS_ERROR: usize = 11;
    pub const NEUTRAL_BADGE: usize = 12;
    pub const CAPTION_TEXT: usize = 13;
    pub const CAPTION_ICON: usize = 14;
    pub const SECTION_TITLE: usize = 15;
    pub const SECTION_TITLE_SIZE: f32 = 16.0;
    pub const SECONDARY_VALUE: usize = 16;
    pub const GROUP_TITLE: usize = 17;
    pub const FORM_SECTION: usize = 18;
    pub const FONT_SPECIMEN: usize = 19;
    pub const STATUS_GOOD_SMALL: usize = 20;
    pub const STATUS_ERROR_SMALL: usize = 21;
    pub const STATUS_ACCENT_SMALL: usize = 22;
    pub const MONO_BADGE: usize = 23;
    pub const STATUS_PILL_GOOD: usize = 24;
    pub const STATUS_PILL_ACCENT: usize = 25;
    pub const STATUS_PILL_ERROR: usize = 26;
    pub const STATUS_PILL_NEUTRAL: usize = 27;
}

struct RowNote<'a> {
    label: &'a str,
    width: f32,
    reset: Option<Action>,
}

impl<'a> RowNote<'a> {
    fn new(label: &'a str, reset: Option<Action>) -> Self {
        let text = text_width_with_weight(
            label, NeutralPill::TEXT_SIZE, windows::canvas::FontWeight(NeutralPill::TEXT_WEIGHT),
        ).ceil();
        let width = if reset.is_some() { ResetPill::width(text) } else { NeutralPill::width(text) };
        Self { label, width, reset }
    }
}

pub(super) struct SettingsForm<'a> {
    scene: &'a mut Scene,
    note: Option<RowNote<'a>>,
    combo_width: f32,
    in_group: bool,
    scroll_descriptions: bool,
    x: f32,
    width: f32,
    y: f32,
}

// Sidebar interaction surfaces follow Windows 11 Fluent 2 subtle neutral fills,
// letting the gliding accent pill carry the active indicator cleanly.
pub(super) fn navigation_colors(material: Backdrop, dark: bool) -> [ColorF; 3] {
    let (selected, hovered, selected_hovered) = match (material.base(), dark) {
        (Backdrop::LiquidGlass, true) => (0.10, 0.065, 0.13),
        (Backdrop::Acrylic, true) => (0.08, 0.055, 0.105),
        (Backdrop::Mica, true) => (0.065, 0.045, 0.085),
        (Backdrop::MicaAlt, true) => (0.075, 0.05, 0.095),
        (_, true) => (0.07, 0.05, 0.09),
        (Backdrop::LiquidGlass, false) => (0.075, 0.050, 0.095),
        (Backdrop::Acrylic, false) => (0.055, 0.038, 0.072),
        (Backdrop::Mica, false) => (0.042, 0.028, 0.058),
        (Backdrop::MicaAlt, false) => (0.048, 0.034, 0.064),
        (_, false) => (0.045, 0.032, 0.060),
    };
    let tint = if dark { 1.0 } else { 0.0 };
    let fill = |alpha: f32| ColorF::new(tint, tint, tint, alpha);
    [
        fill(selected),
        fill(hovered),
        fill(selected_hovered),
    ]
}
impl<'a> SettingsForm<'a> {
    pub fn continuation(scene: &'a mut Scene, width: f32, y: f32) -> Self {
        Self::continuation_with_margin(scene, width, y, Tokens::MARGIN)
    }
    pub fn continuation_with_margin(scene: &'a mut Scene, width: f32, y: f32, right_margin: f32) -> Self {
        let x = scene.content_left;
        Self {
            scene,
            note: None,
            combo_width: 232.0,
            in_group: false,
            scroll_descriptions: false,
            x,
            width: (width - x - right_margin).clamp(0.0, Tokens::MAX_WIDTH),
            y,
        }
    }
    pub fn new(scene: &'a mut Scene, width: f32, description: &str) -> Self {
        let mut form = Self::continuation(scene, width, 68.0);
        if !description.is_empty() {
            let height = text_height(description, 12.0, form.width).max(20.0);
            form.scene.text(
                Rect::from_xywh(form.x, 60.0, form.width, height),
                description,
                Tokens::SUPPORTING_TEXT,
            );
            form.y = 60.0 + height + 16.0;
        }
        form
    }
    /// Panel forms share the standard global settings control metrics.
    pub fn panel(scene: &'a mut Scene, width: f32) -> Self {
        Self { scroll_descriptions: true, ..Self::new(scene, width, "") }
    }
    fn row_gap(&self) -> f32 {
        if self.in_group { 0.0 } else { Tokens::GAP }
    }
    /// Show a quiet "Use global" pill beside the title while inheriting, or a
    /// clickable reset pill in the same spot once customized.
    pub fn global_state(&mut self, follows: bool, reset: Event) {
        let label = crate::i18n::text("ui-follow-global");
        self.note = Some(RowNote::new(label, (!follows).then_some(Action::Change(reset))));
    }
    /// Prepend "Use global" as an option and show the current global value in
    /// a quiet soft pill beside the title while inheriting.
    pub fn add_global_choice<'label: 'a>(
        &mut self, choices: &mut Vec<(&'label str, Action, bool)>, event: Event, follows: bool,
    ) {
        if follows && let Some((label, _, selected)) = choices.iter_mut().find(|choice| choice.2) {
            self.note = Some(RowNote::new(label, None));
            *selected = false;
        }
        choices.insert(0, (crate::i18n::text("ui-follow-global"), Action::Change(event), follows));
    }
    /// Group related setting rows in one card with inset separators.
    pub fn group(&mut self, content: impl FnOnce(&mut Self)) {
        let start = self.scene.cards.len();
        let was_grouped = self.in_group;
        self.in_group = true;
        content(self);
        self.in_group = was_grouped;
        if self.scene.cards.len() <= start {
            return;
        }
        let bottom = self.scene.cards.last().unwrap().bottom;
        for card in &self.scene.cards[start + 1..] {
            self.scene.separators.push(Rect::from_xywh(
                card.left + Tokens::INSET,
                card.top,
                card.right - card.left - 2.0 * Tokens::INSET,
                1.0,
            ));
        }
        self.scene.cards.truncate(start + 1);
        self.scene.cards[start].bottom = bottom;
        if !was_grouped {
            self.y = bottom + Tokens::GAP;
        }
    }
    /// Conditionally reveal one or more rows with smooth height, clip, and fade.
    pub fn reveal(
        &mut self,
        key: &'static str,
        visible: bool,
        content: impl FnOnce(&mut Self),
    ) {
        let progress = motions::RevealMotions::progress(key, visible).clamp(0.0, 1.0);
        if progress <= 0.001 {
            return;
        }
        if visible && progress >= 0.999 {
            content(self);
            return;
        }
        let top = self.y;
        let cards_start = self.scene.cards.len();
        let controls_start = self.scene.controls.len();
        let text_start = self.scene.text.len();
        let separators_start = self.scene.separators.len();
        let tracks_start = self.scene.segment_tracks.len();
        let pills_start = self.scene.status_pills.len();
        let badges_start = self.scene.icon_badges.len();
        content(self);
        let full_height = (self.y - top).max(0.0);
        if full_height <= 0.0 {
            return;
        }
        let visible_height = full_height * progress;
        let slide_y = -(1.0 - progress) * full_height.min(8.0);
        let shift = |r: &mut Rect| {
            r.top += slide_y;
            r.bottom += slide_y;
        };
        if self.in_group {
            // Convert internal multi-row borders into clipped separators inside this reveal.
            if self.scene.cards.len() > cards_start {
                for card in &self.scene.cards[cards_start + 1..] {
                    self.scene.separators.push(Rect::from_xywh(
                        card.left + Tokens::INSET,
                        card.top,
                        card.right - card.left - 2.0 * Tokens::INSET,
                        1.0,
                    ));
                }
                self.scene.cards.truncate(cards_start + 1);
                self.scene.cards[cards_start].top = top;
                self.scene.cards[cards_start].bottom = top + visible_height;
            }
        } else {
            for card in &mut self.scene.cards[cards_start..] {
                shift(card);
            }
        }
        for control in &mut self.scene.controls[controls_start..] {
            shift(&mut control.bounds);
        }
        for (bounds, _, _) in &mut self.scene.text[text_start..] {
            shift(bounds);
        }
        for separator in &mut self.scene.separators[separators_start..] {
            shift(separator);
        }
        for track in &mut self.scene.segment_tracks[tracks_start..] {
            shift(&mut track.bounds);
        }
        for (bounds, _) in &mut self.scene.status_pills[pills_start..] {
            shift(bounds);
        }
        for (bounds, _, _) in &mut self.scene.icon_badges[badges_start..] {
            shift(bounds);
        }
        self.y = top + visible_height;
        let opacity = ((progress - 0.06) / 0.94).clamp(0.0, 1.0);
        let cards_range = if self.in_group {
            0..0
        } else {
            cards_start..self.scene.cards.len()
        };
        self.scene.reveal_regions.push(RevealRegion {
            bounds: Rect::from_xywh(self.x, top, self.width, visible_height),
            opacity,
            leaving: !visible,
            cards: cards_range,
            controls: controls_start..self.scene.controls.len(),
            text: text_start..self.scene.text.len(),
            separators: separators_start..self.scene.separators.len(),
            segment_tracks: tracks_start..self.scene.segment_tracks.len(),
        });
    }
    /// A secondary link belongs to the preceding setting, without another card.
    pub fn footer_link(&mut self, label: &str, action: Action) {
        let card = self.scene.cards.last_mut().unwrap();
        let height = text_height(label, 12.0, self.width - 64.0).max(32.0);
        let divider_y = card.bottom;
        let top = divider_y + 6.0;
        card.bottom = top + height + 6.0;
        self.y = card.bottom + self.row_gap();
        self.scene.separators.push(Rect::from_xywh(
            self.x + Tokens::INSET,
            divider_y,
            self.width - 2.0 * Tokens::INSET,
            1.0,
        ));
        self.scene.control(ControlKind::FooterLink,
            Rect::from_xywh(self.x + 8.0, top, self.width - 16.0, height),
            label, action, false);
    }
    fn inner_width(&self) -> f32 {
        (self.width - 2.0 * Tokens::INSET).max(0.0)
    }
    fn button_width(&self, label: &str) -> f32 {
        (text_width(label, style::TEXT) + 2.0 * style::BUTTON_PADDING).max(112.0).min(self.inner_width())
    }
    pub fn footer_button(&mut self, label: &str, action: Action) {
        let width = self.button_width(label);
        let card = self.scene.cards.last_mut().unwrap();
        let button = Rect::from_xywh(
            card.right - Tokens::INSET - width, card.bottom + 6.0, width, Tokens::CONTROL_HEIGHT,
        );
        card.bottom = button.bottom + 6.0;
        self.y = card.bottom + self.row_gap();
        self.scene.button(button, label, action, false);
    }
    pub fn section(&mut self, title: &str) {
        if self.y > 100.0 {
            self.y += 16.0;
        }
        self.scene
            .text(Rect::from_xywh(self.x, self.y, self.width, 22.0), title, Tokens::FORM_SECTION);
        self.y += 28.0;
    }
    /// Only the space needed by the controls can force a second row.
    fn card(&mut self, title: &str, description: &str, action_width: f32) -> Rect {
        self.card_layout(title, description, action_width, false)
    }
    fn card_layout(
        &mut self,
        title: &str,
        description: &str,
        action_width: f32,
        activity: bool,
    ) -> Rect {
        let note = self.note.take();
        let has_note = note.is_some();
        let title_width = super::components::text_width(title, 14.0);
        let badge_natural = note.as_ref().map_or(0.0, |n| n.width);
        let inner = self.width - 2.0 * Tokens::INSET;
        let available_inline = inner - action_width - Tokens::INSET;
        // A short title such as "Theme" can share a row with all five choices.
        let label_min = if description.is_empty() && !has_note && !activity {
            title_width.ceil().min(Tokens::MIN_LABEL_WIDTH)
        } else {
            Tokens::MIN_LABEL_WIDTH
        };
        let stacked = action_width > 0.0 && available_inline < label_min;
        let text_width = if stacked || action_width == 0.0 {
            inner
        } else {
            available_inline.max(1.0)
        };
        let indicator_width = if activity { 28.0 } else { 0.0 };
        let title_text_width = (text_width - indicator_width).max(1.0);
        let badge_width = badge_natural.min(title_text_width);
        let badge_inline = title_width + Tokens::GAP + badge_width <= title_text_width;
        let badge_height = if has_note { NeutralPill::HEIGHT } else { 0.0 };
        let title_line_height = text_height(title, 14.0, title_text_width)
            .max(20.0)
            .max(if badge_inline { badge_height } else { 0.0 });
        let title_height = title_line_height + if has_note && !badge_inline {
            badge_height + 4.0
        } else { 0.0 };
        let description_height = if description.is_empty() {
            0.0
        } else if action_width > 0.0 {
            Tokens::DESCRIPTION_HEIGHT
        } else {
            text_height(description, 12.0, text_width).max(Tokens::DESCRIPTION_HEIGHT)
        };
        let text_height = title_height
            + if description.is_empty() {
                0.0
            } else {
                3.0 + description_height
            };
        let pad_y = if description.is_empty() && !stacked { 12.0 } else { 14.0 };
        let min_height = if description.is_empty() && !stacked { 54.0 } else { 64.0 };
        let height = (text_height
            + 2.0 * pad_y
            + if stacked && action_width > 0.0 {
                12.0 + Tokens::CONTROL_HEIGHT
            } else {
                0.0
            })
        .max(min_height);
        self.scene
            .cards
            .push(Rect::from_xywh(self.x, self.y, self.width, height));
        let title_top = self.y + if !stacked {
            (height - text_height) / 2.0
        } else {
            pad_y
        };
        self.scene.text(
            Rect::from_xywh(
                self.x + Tokens::INSET,
                title_top,
                title_text_width,
                title_line_height,
            ),
            title,
            1,
        );
        if activity {
            self.scene.activity = Some(Rect::from_xywh(self.x + self.width - Tokens::INSET - indicator_width,
                title_top, indicator_width, title_line_height));
        }
        if let Some(note) = note {
            let bounds = Rect::from_xywh(
                self.x + Tokens::INSET + if badge_inline { title_width + Tokens::GAP } else { 0.0 },
                title_top + if badge_inline { (title_line_height - badge_height) / 2.0 } else { title_line_height + 4.0 },
                badge_width,
                badge_height,
            );
            if let Some(action) = note.reset {
                self.scene.control(ControlKind::ResetPill, bounds, note.label, action, false);
            } else {
                self.scene.text(bounds, note.label, Tokens::NEUTRAL_BADGE);
            }
        }
        if !description.is_empty() {
            let bounds = Rect::from_xywh(
                self.x + Tokens::INSET,
                title_top + title_height + 3.0,
                text_width,
                description_height,
            );
            if action_width > 0.0 {
                self.scene.card_description(bounds, description, Tokens::INLINE_DESCRIPTION, self.scroll_descriptions);
            } else {
                self.scene.text(bounds, description, Tokens::SUPPORTING_TEXT);
            }
        }
        let action_left = if stacked {
            self.x + Tokens::INSET
        } else {
            self.x + self.width - Tokens::INSET - action_width
        };
        let action = Rect::from_xywh(
            action_left,
            self.y
                + if stacked {
                    height - pad_y - Tokens::CONTROL_HEIGHT
                } else {
                    (height - Tokens::CONTROL_HEIGHT) / 2.0
                },
            action_width,
            Tokens::CONTROL_HEIGHT,
        );
        self.y += height + self.row_gap();
        action
    }
    pub fn info(&mut self, title: &str, description: &str) {
        self.card(title, description, 0.0);
    }
    pub fn busy(&mut self, title: &str, description: &str) {
        self.card_layout(title, description, 0.0, true);
    }
    pub fn toggle_enabled(
        &mut self,
        title: &str,
        description: &str,
        selected: bool,
        enabled: bool,
        action: Action,
    ) {
        self.toggle(title, description, selected, action);
        self.scene.controls.last_mut().unwrap().enabled = enabled;
    }
    pub fn primary_actions(
        &mut self,
        title: &str,
        description: &str,
        secondary: (&str, Action),
        primary: (&str, Action),
        enabled: bool,
    ) {
        let start = self.scene.controls.len();
        self.actions(title, description, vec![secondary, primary]);
        for control in &mut self.scene.controls[start..] {
            control.enabled = enabled;
            if matches!(control.action, Action::Dropdown(_)) {
                control.kind = ControlKind::Combo;
            } else {
                control.kind = ControlKind::PrimaryButton;
            }
        }
    }
    pub fn status(&mut self, message: &str, style: usize, action: Option<(&str, Action)>) {
        let title = self.scene.text.len();
        if let Some(action) = action {
            self.actions(message, "", vec![action]);
        } else {
            self.info(message, "");
        }
        self.scene.text[title].2 = style;
    }
    fn compact_about(&self) -> bool {
        self.width < 600.0
    }
    fn about_button_width<'label>(&self, labels: impl Iterator<Item = &'label str>) -> f32 {
        let padding = if self.compact_about() { 22.0 } else { 2.0 * style::BUTTON_PADDING };
        labels.map(|label| text_width(label, style::TEXT).ceil()).fold(84.0_f32, f32::max) + padding
    }
    pub fn about_section(&mut self, title: &str) {
        self.y += if self.compact_about() { 2.0 } else { 6.0 };
        self.scene
            .text(Rect::from_xywh(self.x, self.y, self.width, 18.0), title, Tokens::FORM_SECTION);
        self.y += 22.0;
    }
    pub fn desktop_connection(&mut self, desktop: runtime::DesktopStatus, copied: bool) {
        use luciddesk_window::controls::BadgeTone;
        use runtime::DesktopStatus;

        let top = self.y;
        let left = self.x + Tokens::INSET;
        let inner = self.width - 2.0 * Tokens::INSET;
        let badge_size = 36.0;
        let badge_advance = badge_size + 12.0;
        let text_left = left + badge_advance;

        let title = crate::i18n::text("ui-desktop-connection");
        let reconnecting = desktop == DesktopStatus::Reconnecting;
        let (status_key, description_key, tone, pill_style) = match desktop {
            DesktopStatus::Connected => ("desktop-status-connected", "desktop-status-connected-description",
                BadgeTone::Success, Tokens::STATUS_PILL_GOOD),
            DesktopStatus::Reconnecting => ("desktop-status-reconnecting", "desktop-status-reconnecting-description",
                BadgeTone::Accent, Tokens::STATUS_PILL_ACCENT),
            DesktopStatus::Unavailable | DesktopStatus::Failure { .. } => (
                "desktop-status-unavailable", "desktop-status-unavailable-description", BadgeTone::Danger, Tokens::STATUS_PILL_ERROR,
            ),
        };
        let status = crate::i18n::text(status_key);
        let description = desktop.guidance().unwrap_or_else(|| crate::i18n::text(description_key).to_owned());

        let retry = crate::i18n::text("ui-reconnect");
        let retry_w = self.about_button_width([retry].into_iter()).min(inner);
        let title_w = text_width(title, 14.0).ceil() + 2.0;
        let pill_h = 22.0;
        let status_w = text_width_with_weight(status, 12.0, windows::canvas::FontWeight(600)).ceil() + 28.0;
        let heading_w = title_w + 8.0 + status_w;
        let text_area = (inner - badge_advance).max(1.0);
        let available_inline = inner - badge_advance - Tokens::INSET - retry_w;
        let stacked = available_inline < Tokens::MIN_LABEL_WIDTH.max(heading_w.min(220.0));
        let available = if stacked { text_area } else { available_inline };
        let inline_pill = heading_w <= available;
        let title_h = text_height(title, 14.0, available).max(pill_h);
        let heading_h = if inline_pill { title_h } else { title_h + 4.0 + pill_h };
        let desc_h = text_height(&description, 12.0, available).max(18.0);
        let text_block_h = heading_h + 2.0 + desc_h;
        let pad_y = if self.compact_about() { 8.0 } else { 10.0 };

        let (upper_h, title_top, badge_top, retry_bounds) = if stacked {
            let header_h = text_block_h.max(badge_size);
            let title_top = top + pad_y + ((header_h - text_block_h) * 0.5).max(0.0);
            let badge_top = top + pad_y + ((header_h - badge_size) * 0.5).max(0.0);
            let btn_top = top + pad_y + header_h + 10.0;
            let bounds = Rect::from_xywh(left, btn_top, retry_w, Tokens::CONTROL_HEIGHT);
            (bounds.bottom + pad_y - top, title_top, badge_top, bounds)
        } else {
            let height = (text_block_h.max(badge_size) + 2.0 * pad_y).max(if self.compact_about() { 56.0 } else { 60.0 });
            let title_top = top + (height - text_block_h) * 0.5;
            let badge_top = top + (height - badge_size) * 0.5;
            let bounds = Rect::from_xywh(
                left + inner - retry_w,
                top + (height - Tokens::CONTROL_HEIGHT) * 0.5,
                retry_w,
                Tokens::CONTROL_HEIGHT,
            );
            (height, title_top, badge_top, bounds)
        };

        let badge_rect = Rect::from_xywh(left, badge_top, badge_size, badge_size);
        // The update card can already own the scene's activity indicator.
        let badge_glyph = if reconnecting && self.scene.activity.is_none() {
            self.scene.activity = Some(badge_rect);
            ""
        } else if reconnecting {
            style::SYNC_ICON
        } else {
            style::MONITOR_ICON
        };
        self.scene.icon_badges.push((badge_rect, badge_glyph, tone));

        self.scene.text(Rect::from_xywh(text_left, title_top, title_w.min(available), title_h), title, 1);
        let pill_top = if inline_pill { title_top + (title_h - pill_h) * 0.5 } else { title_top + title_h + 4.0 };
        let pill_left = if inline_pill { text_left + title_w + 8.0 } else { text_left };
        let pill = Rect::from_xywh(pill_left, pill_top, status_w.min(available), pill_h);
        self.scene.status_pills.push((pill, tone));
        self.scene.text(
            Rect::from_xywh(pill.left + 19.0, pill.top, (pill.right - pill.left - 27.0).max(1.0), pill_h),
            status,
            pill_style,
        );
        self.scene.text(
            Rect::from_xywh(text_left, title_top + heading_h + 2.0, available, desc_h),
            description,
            Tokens::SUPPORTING_TEXT,
        );

        let can_retry = matches!(desktop, DesktopStatus::Unavailable | DesktopStatus::Failure { .. });
        self.scene.control(
            if can_retry { ControlKind::PrimaryButton } else { ControlKind::Button },
            retry_bounds,
            retry,
            Action::Change(Event::RetryDesktop),
            false,
        );
        self.scene.controls.last_mut().unwrap().enabled = can_retry;

        let bottom = self.system_info_row(left, top + upper_h, inner, copied);
        self.scene.cards.push(Rect::from_xywh(self.x, top, self.width, bottom - top));
        self.y = bottom + self.row_gap();
    }

    fn system_info_row(&mut self, left: f32, footer_top: f32, inner: f32, copied: bool) -> f32 {
        self.scene.separators.push(Rect::from_xywh(left, footer_top, inner, 1.0));

        let sys_summary = crate::system_info::system().summary();
        let sys_label = crate::i18n::text("ui-operating-system");
        let labeled_sys = format!("{sys_label}  ·  {sys_summary}");
        let arch = crate::system_info::display_arch();
        let arch_w = NeutralPill::width(
            text_width_with_weight(arch, NeutralPill::TEXT_SIZE, windows::canvas::FontWeight(NeutralPill::TEXT_WEIGHT)).ceil(),
        );
        let arch_h = NeutralPill::HEIGHT;
        let copy_default = crate::i18n::text("ui-copy-diagnostics");
        let copy_done = crate::i18n::text("ui-copied");
        let copy_label = if copied { copy_done } else { copy_default };
        let copy_text_w = text_width(copy_default, style::TEXT).max(text_width(copy_done, style::TEXT)).ceil();
        let copy_w = (copy_text_w + 48.0).min(inner);
        let copy_icon = if copied { style::CHECK_MARK } else { style::COPY_ICON };

        let gap_chip = 8.0;
        let footer_avail = inner - copy_w - 12.0;
        let labeled_w = text_width(&labeled_sys, 12.0).ceil() + 2.0;
        let summary_w = text_width(&sys_summary, 12.0).ceil() + 2.0;
        let (meta_text, meta_w, footer_stacked) = if labeled_w + gap_chip + arch_w <= footer_avail {
            (labeled_sys, labeled_w, false)
        } else if summary_w + gap_chip + arch_w <= footer_avail {
            (sys_summary, summary_w, false)
        } else {
            let text = if labeled_w + gap_chip + arch_w <= inner { labeled_sys } else { sys_summary };
            let max_w = (inner - gap_chip - arch_w).max(1.0);
            let measured = text_width(&text, 12.0).ceil() + 2.0;
            (text, measured.min(max_w), true)
        };

        let (meta_y, meta_h, copy_bounds, bottom) = if footer_stacked {
            let meta_h = text_height(&meta_text, 12.0, meta_w).max(20.0);
            let meta_y = footer_top + 8.0;
            let copy = Rect::from_xywh(left, meta_y + meta_h + 6.0, copy_w, 28.0);
            (meta_y, meta_h, copy, copy.bottom + 8.0)
        } else {
            let footer_h = if self.compact_about() { 36.0 } else { 40.0 };
            let copy_h = if self.compact_about() { 26.0 } else { 28.0 };
            let copy = Rect::from_xywh(left + inner - copy_w, footer_top + (footer_h - copy_h) * 0.5, copy_w, copy_h);
            (footer_top + (footer_h - 18.0) * 0.5, 18.0, copy, footer_top + footer_h)
        };
        self.scene.text(Rect::from_xywh(left, meta_y, meta_w, meta_h), meta_text, Tokens::SUPPORTING_TEXT);
        let arch_rect = Rect::from_xywh(left + meta_w + gap_chip, meta_y + (meta_h - arch_h) * 0.5, arch_w, arch_h);
        self.scene.text(arch_rect, arch, Tokens::NEUTRAL_BADGE);
        self.scene.control(ControlKind::QuietButton(copy_icon), copy_bounds, copy_label, Action::CopyDiagnostics, false);
        bottom
    }
    /// Two-tier backup protection overview card with semantic badge, quick actions, and scope footer.
    pub fn backup_overview(&mut self, view: &recovery::View, policy: recovery::Policy) {
        use luciddesk_window::controls::BadgeTone;
        use recovery::Status;

        let top = self.y;
        let left = self.x + Tokens::INSET;
        let inner = self.inner_width();
        let badge_size = 36.0;
        let badge_advance = badge_size + 12.0;
        let text_left = left + badge_advance;

        let failed = matches!(view.status, Status::Failed(_));
        let (pill_key, tone, pill_style, icon) = if view.busy {
            ("backup-status-busy", BadgeTone::Accent, Tokens::STATUS_PILL_ACCENT, style::SYNC_ICON)
        } else if failed {
            ("backup-status-failed", BadgeTone::Danger, Tokens::STATUS_PILL_ERROR, style::WARNING)
        } else if policy.enabled {
            ("backup-status-protected", BadgeTone::Success, Tokens::STATUS_PILL_GOOD, style::SHIELD_ICON)
        } else {
            ("backup-status-manual-only", BadgeTone::Neutral, Tokens::STATUS_PILL_NEUTRAL, style::SHIELD_ICON)
        };
        let title = crate::i18n::text("backup-protection-title");
        let pill_label = crate::i18n::text(pill_key);
        let description = Self::backup_summary(view);

        let button = |key, action, kind| {
            let label = crate::i18n::text(key);
            let width = (text_width(label, style::TEXT).ceil() + 2.0 * style::BUTTON_PADDING).max(84.0).min(inner);
            (label, action, kind, width)
        };
        let details = failed.then(|| button("ui-view-details", Action::BackupStatus, ControlKind::Button));
        let create = button("ui-back-up-now", Action::Change(Event::CreateBackup), ControlKind::PrimaryButton);
        let gap = style::BUTTON_GAP;
        let actions_total_w = create.3 + details.as_ref().map_or(0.0, |button| gap + button.3);

        let title_w = text_width(title, 14.0).ceil() + 2.0;
        let pill_h = 22.0;
        let pill_w = text_width_with_weight(pill_label, 12.0, windows::canvas::FontWeight(600)).ceil() + 28.0;
        let heading_w = title_w + 8.0 + pill_w;
        let text_area = (inner - badge_advance).max(1.0);
        let available_inline = inner - badge_advance - Tokens::INSET - actions_total_w;
        let stacked = available_inline < Tokens::MIN_LABEL_WIDTH.max(heading_w.min(220.0));
        let available = if stacked { text_area } else { available_inline };
        let inline_pill = heading_w <= available;
        let title_h = text_height(title, 14.0, available).max(pill_h);
        let heading_h = if inline_pill { title_h } else { title_h + 4.0 + pill_h };
        let desc_h = text_height(&description, 12.0, available).max(18.0);
        let text_block_h = heading_h + 3.0 + desc_h;
        let pad_y = 14.0;

        let (upper_h, title_top, badge_top, btn_top, btn_start_x) = if stacked {
            let header_h = text_block_h.max(badge_size);
            let title_top = top + pad_y + ((header_h - text_block_h) * 0.5).max(0.0);
            let badge_top = top + pad_y + ((header_h - badge_size) * 0.5).max(0.0);
            let btn_top = top + pad_y + header_h + 10.0;
            (btn_top + Tokens::CONTROL_HEIGHT + pad_y - top, title_top, badge_top, btn_top, left)
        } else {
            let height = (text_block_h.max(badge_size) + 2.0 * pad_y).max(68.0);
            let title_top = top + (height - text_block_h) * 0.5;
            let badge_top = top + (height - badge_size) * 0.5;
            let btn_top = top + (height - Tokens::CONTROL_HEIGHT) * 0.5;
            (height, title_top, badge_top, btn_top, left + inner - actions_total_w)
        };

        let badge_rect = Rect::from_xywh(left, badge_top, badge_size, badge_size);
        let use_spinner = view.busy && self.scene.activity.is_none();
        self.scene.icon_badges.push((badge_rect, if use_spinner { "" } else { icon }, tone));
        if use_spinner {
            self.scene.activity = Some(badge_rect);
        }

        self.scene.text(Rect::from_xywh(text_left, title_top, title_w.min(available), title_h), title, 1);
        let pill_top = if inline_pill { title_top + (title_h - pill_h) * 0.5 } else { title_top + title_h + 4.0 };
        let pill_left = if inline_pill { text_left + title_w + 8.0 } else { text_left };
        let pill = Rect::from_xywh(pill_left, pill_top, pill_w.min(available), pill_h);
        self.scene.status_pills.push((pill, tone));
        self.scene.text(
            Rect::from_xywh(pill.left + 19.0, pill.top, (pill.right - pill.left - 27.0).max(1.0), pill_h),
            pill_label,
            pill_style,
        );
        self.scene.text(
            Rect::from_xywh(text_left, title_top + heading_h + 3.0, available, desc_h),
            description,
            Tokens::SUPPORTING_TEXT,
        );

        let mut bx = btn_start_x;
        let mut by = btn_top;
        for (label, action, kind, bw) in details.into_iter().chain([create]) {
            if stacked && bx > left && bx + bw > left + inner {
                bx = left;
                by += Tokens::CONTROL_HEIGHT + gap;
            }
            self.scene.control(kind, Rect::from_xywh(bx, by, bw, Tokens::CONTROL_HEIGHT), label, action, false);
            bx += bw + gap;
        }
        let upper_bottom = (top + upper_h).max(by + Tokens::CONTROL_HEIGHT + pad_y);

        let bottom = self.backup_footer(left, upper_bottom, inner);
        self.scene.cards.push(Rect::from_xywh(self.x, top, self.width, bottom - top));
        self.y = bottom + self.row_gap();
    }

    fn backup_summary(view: &recovery::View) -> String {
        if view.busy || !matches!(view.status, recovery::Status::Pending) {
            view.status.render()
        } else if let Some(latest) = view.records.first() {
            crate::i18n::format(
                "backup-latest-summary",
                &[
                    ("date", latest.date.clone()),
                    ("kind", latest.kind.label().to_owned()),
                    ("count", view.records.len().to_string()),
                ],
            )
        } else {
            crate::i18n::text("backup-empty-summary").to_owned()
        }
    }

    fn backup_footer(&mut self, left: f32, upper_bottom: f32, inner: f32) -> f32 {
        self.scene.separators.push(Rect::from_xywh(left, upper_bottom, inner, 1.0));
        let scope = crate::i18n::text("ui-backups-contain-settings-and-layouts-not-your-actual-files");
        let export_label = crate::i18n::text("backup-export-short");
        let folder_label = crate::i18n::text("ui-backup-folder");
        let export_w = (text_width(export_label, style::TEXT).ceil() + 44.0).min(inner);
        let folder_w = (text_width(folder_label, style::TEXT).ceil() + 44.0).min(inner);
        let footer_btns_w = export_w + 4.0 + folder_w;
        let scope_w = text_width(scope, 12.0).ceil() + 2.0;
        let footer_stacked = scope_w + 12.0 + footer_btns_w > inner;
        let q_h = 28.0;

        let (scope_y, scope_width, scope_h, export_x, btn_y) = if footer_stacked {
            let height = text_height(scope, 12.0, inner).max(18.0);
            (upper_bottom + 9.0, inner, height, left, upper_bottom + 15.0 + height)
        } else {
            (upper_bottom + 13.0, scope_w, 18.0, left + inner - footer_btns_w, upper_bottom + 8.0)
        };
        self.scene.text(Rect::from_xywh(left, scope_y, scope_width, scope_h), scope, Tokens::SUPPORTING_TEXT);
        self.scene.control(
            ControlKind::QuietButton(style::EXPORT_ICON),
            Rect::from_xywh(export_x, btn_y, export_w, q_h),
            export_label,
            Action::Change(Event::ExportBackup),
            false,
        );
        let (folder_x, folder_y) = if footer_btns_w <= inner {
            (export_x + export_w + 4.0, btn_y)
        } else {
            (left, btn_y + q_h + 4.0)
        };
        self.scene.control(
            ControlKind::QuietButton(style::FOLDER),
            Rect::from_xywh(folder_x, folder_y, folder_w, q_h),
            folder_label,
            Action::Change(Event::OpenBackups),
            false,
        );
        folder_y + q_h + if footer_stacked { 9.0 } else { 8.0 }
    }

    /// Offer the rollback snapshot while it is still available.
    pub fn backup_undo_banner(&mut self, undo_path: std::path::PathBuf) {
        use luciddesk_window::controls::BadgeTone;

        let top = self.y;
        let left = self.x + Tokens::INSET;
        let inner = self.inner_width();
        let badge_size = 32.0;
        let badge_advance = badge_size + 12.0;
        let text_left = left + badge_advance;

        let title = crate::i18n::text("ui-undo-this-restore");
        let desc = crate::i18n::text("ui-return-to-the-configuration-before-this-restore");
        let btn_label = crate::i18n::text("ui-undo-restore");
        let btn_w = (text_width(btn_label, style::TEXT).ceil() + 2.0 * style::BUTTON_PADDING).max(84.0).min(inner);
        let available_inline = inner - badge_advance - Tokens::INSET - btn_w;
        let stacked = available_inline < Tokens::MIN_LABEL_WIDTH;
        let available = if stacked { (inner - badge_advance).max(1.0) } else { available_inline };
        let title_h = text_height(title, 14.0, available).max(20.0);
        let desc_h = text_height(desc, 12.0, available).max(18.0);
        let text_block_h = title_h + 2.0 + desc_h;
        let pad_y = 11.0;

        let (height, title_top, badge_top, btn_bounds) = if stacked {
            let header_h = text_block_h.max(badge_size);
            let title_top = top + pad_y + ((header_h - text_block_h) * 0.5).max(0.0);
            let badge_top = top + pad_y + ((header_h - badge_size) * 0.5).max(0.0);
            let btn_top = top + pad_y + header_h + 10.0;
            let bounds = Rect::from_xywh(left, btn_top, btn_w, Tokens::CONTROL_HEIGHT);
            (bounds.bottom + pad_y - top, title_top, badge_top, bounds)
        } else {
            let height = (text_block_h.max(badge_size) + 2.0 * pad_y).max(60.0);
            let title_top = top + (height - text_block_h) * 0.5;
            let badge_top = top + (height - badge_size) * 0.5;
            let bounds = Rect::from_xywh(
                left + inner - btn_w,
                top + (height - Tokens::CONTROL_HEIGHT) * 0.5,
                btn_w,
                Tokens::CONTROL_HEIGHT,
            );
            (height, title_top, badge_top, bounds)
        };

        self.scene.icon_badges.push((
            Rect::from_xywh(left, badge_top, badge_size, badge_size),
            style::RESET_ICON,
            BadgeTone::Accent,
        ));
        self.scene.text(Rect::from_xywh(text_left, title_top, available, title_h), title, 1);
        self.scene.text(Rect::from_xywh(text_left, title_top + title_h + 2.0, available, desc_h), desc, Tokens::SUPPORTING_TEXT);
        self.scene.control(
            ControlKind::PrimaryButton,
            btn_bounds,
            btn_label,
            Action::Change(Event::RestoreBackupPath(undo_path)),
            false,
        );
        self.scene.cards.push(Rect::from_xywh(self.x, top, self.width, height));
        self.y = top + height + self.row_gap();
    }
    /// Section heading with optional neutral count badge and right-aligned quiet action buttons.
    pub fn backup_section_header(
        &mut self,
        title: &str,
        count_badge: Option<&str>,
        actions: Vec<(&'static str, &str, Action, bool)>,
    ) {
        self.y += 10.0;
        let title_w = text_width_with_weight(title, 14.0, windows::canvas::FontWeight(600)).ceil() + 2.0;
        let pill_w = count_badge.map_or(0.0, |badge| {
            NeutralPill::width(
                text_width_with_weight(badge, NeutralPill::TEXT_SIZE, windows::canvas::FontWeight(NeutralPill::TEXT_WEIGHT)).ceil(),
            )
        });
        let heading_w = title_w + if count_badge.is_some() { 8.0 + pill_w } else { 0.0 };
        let q_h = 28.0;
        let action_widths: Vec<f32> = actions
            .iter()
            .map(|(_, label, _, _)| (text_width(label, style::TEXT).ceil() + 44.0).min(self.width))
            .collect();
        let actions_w = action_widths.iter().sum::<f32>() + 4.0 * (actions.len().saturating_sub(1) as f32);
        let stacked = !actions.is_empty() && heading_w + 12.0 + actions_w > self.width;
        let row_h = 28.0;

        self.scene.text(Rect::from_xywh(self.x, self.y, title_w.min(self.width), row_h), title, Tokens::FORM_SECTION);
        if let Some(badge) = count_badge {
            let bx = self.x + title_w + 8.0;
            if bx + pill_w <= self.x + self.width {
                self.scene.text(
                    Rect::from_xywh(bx, self.y + (row_h - NeutralPill::HEIGHT) * 0.5, pill_w, NeutralPill::HEIGHT),
                    badge,
                    Tokens::NEUTRAL_BADGE,
                );
            }
        }
        if actions.is_empty() {
            self.y += row_h + 4.0;
        } else {
            let mut ax = if stacked { self.x } else { self.x + self.width - actions_w };
            let mut ay = if stacked { self.y + row_h + 2.0 } else { self.y };
            for ((icon, label, action, enabled), aw) in actions.into_iter().zip(action_widths) {
                if stacked && ax > self.x && ax + aw > self.x + self.width {
                    ax = self.x;
                    ay += q_h + 4.0;
                }
                self.scene.control(
                    ControlKind::QuietButton(icon),
                    Rect::from_xywh(ax, ay, aw, q_h),
                    label,
                    action,
                    false,
                );
                self.scene.controls.last_mut().unwrap().enabled = enabled;
                ax += aw + 4.0;
            }
            self.y = ay + q_h + 6.0;
        }
    }
    /// Single backup history row with kind pill, size metadata, direct Restore button, and overflow menu.
    pub fn backup_record_row(&mut self, record: &recovery::Record) {
        let top = self.y;
        let left = self.x + Tokens::INSET;
        let inner = self.inner_width();

        let restore_label = crate::i18n::text("ui-restore-06f9");
        let restore_w = (text_width(restore_label, style::TEXT).ceil() + 24.0).max(72.0).min(inner);
        let more_w = 32.0;
        let btn_h = 30.0;
        let gap = 6.0;
        let actions_w = restore_w + gap + more_w;

        let kind_label = record.kind.label();
        let is_manual = record.kind == recovery::BackupKind::Manual;
        let kind_w = if is_manual {
            text_width_with_weight(kind_label, 12.0, windows::canvas::FontWeight(500)).ceil() + 16.0
        } else {
            NeutralPill::width(
                text_width_with_weight(kind_label, NeutralPill::TEXT_SIZE, windows::canvas::FontWeight(NeutralPill::TEXT_WEIGHT)).ceil(),
            )
        };
        let kind_h = if is_manual { 20.0 } else { NeutralPill::HEIGHT };
        let date_w = text_width(&record.date, 14.0).ceil() + 2.0;
        let size = folder::size_text(Some(record.bytes), false);
        let available = (inner - actions_w - Tokens::INSET).max(1.0);
        let inline_kind = date_w + 8.0 + kind_w <= available;
        let date_h = 20.0;
        let meta_h = 18.0;
        let text_h = if inline_kind { date_h + 2.0 + meta_h } else { date_h + 4.0 + kind_h + 2.0 + meta_h };
        let pad_y = 10.0;
        let height = (text_h + 2.0 * pad_y).max(58.0);
        let text_top = top + (height - text_h) * 0.5;

        self.scene.text(Rect::from_xywh(left, text_top, date_w.min(available), date_h), &record.date, 1);
        let kind_rect = if inline_kind {
            Rect::from_xywh(left + date_w + 8.0, text_top + (date_h - kind_h) * 0.5, kind_w, kind_h)
        } else {
            Rect::from_xywh(left, text_top + date_h + 4.0, kind_w.min(available), kind_h)
        };
        if is_manual {
            self.scene.meta_pills.push((kind_rect, true));
            self.scene.text(
                Rect::from_xywh(kind_rect.left + 7.0, kind_rect.top, (kind_rect.right - kind_rect.left - 14.0).max(1.0), kind_h),
                kind_label,
                Tokens::MONO_BADGE,
            );
        } else {
            self.scene.text(kind_rect, kind_label, Tokens::NEUTRAL_BADGE);
        }
        let size_top = if inline_kind { text_top + date_h + 2.0 } else { kind_rect.bottom + 2.0 };
        self.scene.text(Rect::from_xywh(left, size_top, available, meta_h), size, Tokens::SUPPORTING_TEXT);

        let btn_y = top + (height - btn_h) * 0.5;
        let more_x = left + inner - more_w;
        let restore_x = more_x - gap - restore_w;
        self.scene.control(
            ControlKind::Button,
            Rect::from_xywh(restore_x, btn_y, restore_w, btn_h),
            restore_label,
            Action::Change(Event::RestoreBackupPath(record.path.clone())),
            false,
        );
        self.scene.control(
            ControlKind::IconButton(style::MORE_ICON),
            Rect::from_xywh(more_x, btn_y, more_w, btn_h),
            crate::i18n::text("ui-manage"),
            Action::BackupRecord(record.path.clone()),
            false,
        );

        self.scene.cards.push(Rect::from_xywh(self.x, top, self.width, height));
        self.y = top + height + self.row_gap();
    }
    /// Collapsible section disclosure header matching the Fluent organizer disclosure style.
    pub fn section_disclosure(&mut self, title: &str, summary: &str, expanded: bool, action: Action) {
        use luciddesk_window::controls::InlineControl;

        self.y += 10.0;
        let summary_w = if summary.is_empty() {
            0.0
        } else {
            (text_width(summary, 12.0).ceil() + 4.0).min((self.width * 0.55).max(80.0))
        };
        let pad = InlineControl::SECTION_DISCLOSURE_PADDING;
        let row_h = Tokens::CONTROL_HEIGHT;
        self.scene.control(
            ControlKind::SectionDisclosure { summary_width: summary_w },
            Rect::from_xywh(self.x - pad, self.y, self.width + 2.0 * pad, row_h),
            title,
            action,
            expanded,
        );
        if !summary.is_empty() {
            self.scene.text(
                Rect::from_xywh(self.x + self.width - summary_w, self.y, summary_w, row_h),
                summary,
                Tokens::SECONDARY_VALUE,
            );
        }
        self.y += row_h + 6.0;
    }
    /// Two-tier classification overview card with semantic status, primary Organize button, and auto-organize switch.
    pub fn classification_overview(
        &mut self,
        auto_organize: bool,
        enabled_rules: usize,
        total_rules: usize,
        missing_targets: usize,
        has_targets: bool,
    ) {
        use luciddesk_window::controls::BadgeTone;

        let top = self.y;
        let left = self.x + Tokens::INSET;
        let inner = self.inner_width();
        let badge_size = 36.0;
        let badge_advance = badge_size + 12.0;
        let text_left = left + badge_advance;

        let (tone, pill_style, icon, pill_label) = if missing_targets > 0 {
            (
                BadgeTone::Danger,
                Tokens::STATUS_PILL_ERROR,
                style::WARNING,
                crate::i18n::format(
                    "classification-status-missing",
                    &[("count", missing_targets.to_string())],
                ),
            )
        } else if auto_organize && total_rules > 0 {
            (
                BadgeTone::Success,
                Tokens::STATUS_PILL_GOOD,
                style::RULES_ICON,
                crate::i18n::text("classification-status-enabled").to_owned(),
            )
        } else if auto_organize {
            (
                BadgeTone::Accent,
                Tokens::STATUS_PILL_ACCENT,
                style::RULES_ICON,
                crate::i18n::text("classification-status-enabled").to_owned(),
            )
        } else {
            (
                BadgeTone::Neutral,
                Tokens::STATUS_PILL_NEUTRAL,
                style::RULES_ICON,
                crate::i18n::text("classification-status-manual").to_owned(),
            )
        };
        let title = crate::i18n::text("classification-overview-title");
        let description = if total_rules == 0 && !has_targets {
            crate::i18n::text("classification-description").to_owned()
        } else if total_rules == 0 {
            crate::i18n::text("classification-empty-overview").to_owned()
        } else {
            crate::i18n::format(
                "classification-overview-summary",
                &[
                    ("enabled", enabled_rules.to_string()),
                    ("total", total_rules.to_string()),
                ],
            )
        };

        let run_label = crate::i18n::text("classification-run");
        let run_w = (text_width(run_label, style::TEXT).ceil() + 2.0 * style::BUTTON_PADDING).max(84.0).min(inner);
        let title_w = text_width(title, 14.0).ceil() + 2.0;
        let pill_h = 22.0;
        let pill_w = text_width_with_weight(&pill_label, 12.0, windows::canvas::FontWeight(600)).ceil() + 28.0;
        let heading_w = title_w + 8.0 + pill_w;
        let text_area = (inner - badge_advance).max(1.0);
        let available_inline = inner - badge_advance - Tokens::INSET - run_w;
        let stacked = available_inline < Tokens::MIN_LABEL_WIDTH.max(heading_w.min(220.0));
        let available = if stacked { text_area } else { available_inline };
        let inline_pill = heading_w <= available;
        let title_h = text_height(title, 14.0, available).max(pill_h);
        let heading_h = if inline_pill { title_h } else { title_h + 4.0 + pill_h };
        let desc_h = text_height(&description, 12.0, available).max(18.0);
        let text_block_h = heading_h + 3.0 + desc_h;
        let pad_y = 14.0;

        let (upper_h, title_top, badge_top, btn_bounds) = if stacked {
            let header_h = text_block_h.max(badge_size);
            let title_top = top + pad_y + ((header_h - text_block_h) * 0.5).max(0.0);
            let badge_top = top + pad_y + ((header_h - badge_size) * 0.5).max(0.0);
            let btn_top = top + pad_y + header_h + 10.0;
            let bounds = Rect::from_xywh(left, btn_top, run_w, Tokens::CONTROL_HEIGHT);
            (bounds.bottom + pad_y - top, title_top, badge_top, bounds)
        } else {
            let height = (text_block_h.max(badge_size) + 2.0 * pad_y).max(68.0);
            let title_top = top + (height - text_block_h) * 0.5;
            let badge_top = top + (height - badge_size) * 0.5;
            let bounds = Rect::from_xywh(
                left + inner - run_w,
                top + (height - Tokens::CONTROL_HEIGHT) * 0.5,
                run_w,
                Tokens::CONTROL_HEIGHT,
            );
            (height, title_top, badge_top, bounds)
        };

        self.scene.icon_badges.push((
            Rect::from_xywh(left, badge_top, badge_size, badge_size),
            icon,
            tone,
        ));
        self.scene.text(Rect::from_xywh(text_left, title_top, title_w.min(available), title_h), title, 1);
        let pill_top = if inline_pill { title_top + (title_h - pill_h) * 0.5 } else { title_top + title_h + 4.0 };
        let pill_left = if inline_pill { text_left + title_w + 8.0 } else { text_left };
        let pill = Rect::from_xywh(pill_left, pill_top, pill_w.min(available), pill_h);
        self.scene.status_pills.push((pill, tone));
        self.scene.text(
            Rect::from_xywh(pill.left + 19.0, pill.top, (pill.right - pill.left - 27.0).max(1.0), pill_h),
            pill_label,
            pill_style,
        );
        self.scene.text(
            Rect::from_xywh(text_left, title_top + heading_h + 3.0, available, desc_h),
            description,
            Tokens::SUPPORTING_TEXT,
        );
        self.scene.control(
            ControlKind::PrimaryButton,
            btn_bounds,
            run_label,
            Action::OpenOrganizer,
            false,
        );

        let upper_bottom = top + upper_h;
        self.scene.separators.push(Rect::from_xywh(left, upper_bottom, inner, 1.0));

        // Lower tier: Auto-organize new icons toggle.
        let toggle_title = crate::i18n::text("classification-auto");
        let toggle_desc = crate::i18n::text("classification-auto-description");
        let toggle_w = 46.0;
        let toggle_h = 24.0;
        let label_avail = (inner - toggle_w - Tokens::INSET).max(1.0);
        let t_h = text_height(toggle_title, 14.0, label_avail).max(20.0);
        let d_h = text_height(toggle_desc, 12.0, label_avail).max(18.0);
        let lower_text_h = t_h + 2.0 + d_h;
        let lower_h = (lower_text_h + 22.0).max(56.0);
        let lower_text_top = upper_bottom + (lower_h - lower_text_h) * 0.5;
        self.scene.text(Rect::from_xywh(left, lower_text_top, label_avail, t_h), toggle_title, 1);
        self.scene.text(Rect::from_xywh(left, lower_text_top + t_h + 2.0, label_avail, d_h), toggle_desc, Tokens::SUPPORTING_TEXT);
        self.scene.toggle(
            Rect::from_xywh(left + inner - toggle_w, upper_bottom + (lower_h - toggle_h) * 0.5, toggle_w, toggle_h),
            Action::ClassificationAuto(!auto_organize),
            auto_organize,
            true,
        );

        let bottom = upper_bottom + lower_h;
        self.scene.cards.push(Rect::from_xywh(self.x, top, self.width, bottom - top));
        self.y = bottom + self.row_gap();
    }
    /// Titled template-picker card shown when no classification rules exist yet.
    pub fn classification_template_grid(
        &mut self,
        title: &str,
        description: &str,
        items: Vec<(&'static str, &str, Action)>,
    ) {
        if items.is_empty() {
            return;
        }
        let top = self.y;
        let left = self.x + Tokens::INSET;
        let inner = self.width - 2.0 * Tokens::INSET;
        let title_h = text_height(title, 14.0, inner).max(20.0);
        let desc_h = text_height(description, 12.0, inner).max(18.0);
        let head_top = top + 13.0;
        self.scene.text(Rect::from_xywh(left, head_top, inner, title_h), title, 1);
        self.scene.text(Rect::from_xywh(left, head_top + title_h + 2.0, inner, desc_h), description, Tokens::SUPPORTING_TEXT);
        let grid_top = head_top + title_h + 2.0 + desc_h + 10.0;
        self.scene.separators.push(Rect::from_xywh(left, grid_top - 4.0, inner, 1.0));

        let inset = 8.0;
        let grid_inner = self.width - 2.0 * inset;
        let min_tile = items
            .iter()
            .map(|(_, label, _)| 76.0 + text_width(label, 14.0).ceil())
            .fold(148.0_f32, f32::max);
        let columns = (1..=items.len().min(3))
            .rev()
            .find(|&n| n as f32 * (min_tile + Tokens::GAP) <= grid_inner + Tokens::GAP)
            .unwrap_or(1);
        let tile_w = (grid_inner - Tokens::GAP * (columns - 1) as f32) / columns as f32;
        let tile_h = 38.0;
        let row_gap = 6.0;
        let rows = items.len().div_ceil(columns);
        let bottom = grid_top + rows as f32 * (tile_h + row_gap) - row_gap + inset;

        self.scene.cards.push(Rect::from_xywh(self.x, top, self.width, bottom - top));
        for (index, (icon, label, action)) in items.into_iter().enumerate() {
            let col = index % columns;
            let row = index / columns;
            let rect = Rect::from_xywh(
                self.x + inset + col as f32 * (tile_w + Tokens::GAP),
                grid_top + row as f32 * (tile_h + row_gap),
                tile_w,
                tile_h,
            );
            self.scene.control(ControlKind::ResourceTile(icon), rect, label, action, false);
        }
        self.y = bottom + self.row_gap();
    }
    /// Inline undo banner shown after deleting one or more classification rules.
    pub fn undo_delete_bar(&mut self, message: &str, button_label: &str, action: Action, enabled: bool) {
        let top = self.y;
        let left = self.x + Tokens::INSET;
        let inner = self.inner_width();
        let btn_w = (text_width(button_label, style::TEXT).ceil() + 2.0 * style::BUTTON_PADDING).max(80.0).min(inner);
        let text_w = (inner - btn_w - Tokens::INSET).max(1.0);
        let text_h = text_height(message, 13.0, text_w).max(20.0);
        let height = (text_h + 22.0).max(48.0);
        self.scene.text(
            Rect::from_xywh(left, top + (height - text_h) * 0.5, text_w, text_h),
            message,
            Tokens::SUPPORTING_TEXT,
        );
        self.scene.control(
            ControlKind::PrimaryButton,
            Rect::from_xywh(left + inner - btn_w, top + (height - Tokens::CONTROL_HEIGHT) * 0.5, btn_w, Tokens::CONTROL_HEIGHT),
            button_label,
            action,
            false,
        );
        if !enabled && let Some(control) = self.scene.controls.last_mut() {
            control.enabled = false;
        }
        self.scene.cards.push(Rect::from_xywh(self.x, top, self.width, height));
        self.y = top + height + self.row_gap();
    }
    /// Fit up to three resource links per row without clipping translated labels.
    pub fn resource_grid(&mut self, items: Vec<(&'static str, &str, Action)>) {
        if items.is_empty() {
            return;
        }
        let min_tile = items
            .iter()
            .map(|(_, label, _)| 82.0 + text_width(label, 14.0).ceil())
            .fold(156.0_f32, f32::max);
        let inset = 6.0;
        let inner = self.width - 2.0 * inset;
        let columns = (1..=items.len().min(3)).rev()
            .find(|&n| n as f32 * (min_tile + Tokens::GAP) <= inner + Tokens::GAP).unwrap_or(1);
        let tile_w = (inner - Tokens::GAP * (columns - 1) as f32) / columns as f32;
        let tile_h = if self.compact_about() { 34.0 } else { 40.0 };
        let row_gap = 6.0;
        let rows = items.len().div_ceil(columns);
        let height = 2.0 * inset + rows as f32 * (tile_h + row_gap) - row_gap;
        self.scene.cards.push(Rect::from_xywh(self.x, self.y, self.width, height));
        for row in 1..rows {
            let y = self.y + inset + row as f32 * (tile_h + row_gap) - row_gap * 0.5;
            self.scene.separators.push(Rect::from_xywh(self.x + Tokens::INSET, y, self.width - 2.0 * Tokens::INSET, 1.0));
        }
        for (index, (icon, label, action)) in items.into_iter().enumerate() {
            let col = index % columns;
            let row = index / columns;
            let rect = Rect::from_xywh(
                self.x + inset + col as f32 * (tile_w + Tokens::GAP),
                self.y + inset + row as f32 * (tile_h + row_gap),
                tile_w,
                tile_h,
            );
            self.scene.control(ControlKind::ResourceTile(icon), rect, label, action, false);
        }
        self.y += height + self.row_gap();
    }
    /// Software updates card with semantic status badge, activity indicator, actions and auto-check switch.
    #[allow(clippy::too_many_arguments)]
    pub fn update_card(
        &mut self,
        title: &str,
        description: &str,
        last_checked: Option<String>,
        description_style: usize,
        badge_icon: &'static str,
        badge_tone: luciddesk_window::controls::BadgeTone,
        busy: bool,
        actions: Vec<(&str, Action)>,
        toggle: (&str, Action, bool),
        route: (&str, Action, bool),
        emphasize_first: bool,
        first_enabled: bool,
    ) {
        let top = self.y;
        let left = self.x + Tokens::INSET;
        let inner = self.width - 2.0 * Tokens::INSET;
        let route_width = (text_width(route.0, style::TEXT).ceil() + style::COMBO_TEXT_INSET
            + style::COMBO_CHEVRON_INSET + style::ICON_SIZE + style::ICON_GAP).clamp(144.0, inner.max(144.0));
        let toggle_width = text_width(toggle.0, 14.0).ceil();
        let badge_size = 36.0;
        let badge_advance = badge_size + 12.0;
        let text_left = left + badge_advance;
        let gap = style::BUTTON_GAP;
        let cell = self.about_button_width(actions.iter().map(|(label, _)| *label)).min(inner);
        let action_width = if actions.is_empty() {
            0.0
        } else {
            (cell + gap) * actions.len() as f32 - gap
        };
        let available_inline = inner - badge_advance - action_width - Tokens::INSET;
        let stacked = available_inline < Tokens::MIN_LABEL_WIDTH;
        let text_width = if stacked {
            (inner - badge_advance).max(1.0)
        } else {
            available_inline.max(1.0)
        };
        let title_h = text_height(title, 14.0, text_width).max(20.0);
        let desc_h = if description.is_empty() { 0.0 } else { Tokens::DESCRIPTION_HEIGHT };
        let text_block_h = title_h + if desc_h > 0.0 { 3.0 + desc_h } else { 0.0 };
        let pad_y = if self.compact_about() { 10.0 } else { 12.0 };
        let (top_height, title_top, badge_top) = if stacked {
            let header_h = text_block_h.max(badge_size);
            let title_top = top + pad_y + ((header_h - text_block_h) * 0.5).max(0.0);
            let badge_top = top + pad_y + ((header_h - badge_size) * 0.5).max(0.0);
            let columns = ((inner + gap) / (cell + gap)).floor().max(1.0) as usize;
            let columns = columns.min(actions.len().max(1));
            let rows = actions.len().div_ceil(columns);
            let buttons_h = if actions.is_empty() {
                0.0
            } else {
                12.0 + rows as f32 * (Tokens::CONTROL_HEIGHT + gap) - gap
            };
            (pad_y + header_h + buttons_h + pad_y, title_top, badge_top)
        } else {
            let height = (text_block_h.max(badge_size) + 2.0 * pad_y).max(if self.compact_about() { 58.0 } else { 64.0 });
            (
                height,
                top + (height - text_block_h) * 0.5,
                top + (height - badge_size) * 0.5,
            )
        };
        let badge_rect = Rect::from_xywh(left, badge_top, badge_size, badge_size);
        self.scene.icon_badges.push((
            badge_rect,
            if busy { "" } else { badge_icon },
            badge_tone,
        ));
        if busy {
            self.scene.activity = Some(badge_rect);
        }
        self.scene.text(Rect::from_xywh(text_left, title_top, text_width, title_h), title, 1);
        if desc_h > 0.0 {
            self.scene.inline_description(
                Rect::from_xywh(text_left, title_top + title_h + 3.0, text_width, desc_h),
                description,
                if description_style == 6 { Tokens::INLINE_DESCRIPTION } else { description_style },
            );
        }
        let first_control = self.scene.controls.len();
        if stacked {
            let header_bottom = (title_top + text_block_h).max(badge_top + badge_size);
            let columns = ((inner + gap) / (cell + gap)).floor().max(1.0) as usize;
            let columns = columns.min(actions.len().max(1));
            let btn_w = if action_width > inner {
                (inner - gap * (columns - 1) as f32) / columns as f32
            } else {
                cell
            };
            let btn_top = header_bottom + 12.0;
            for (index, (label, action)) in actions.into_iter().enumerate() {
                let col = index % columns;
                let row = index / columns;
                self.scene.button(
                    Rect::from_xywh(
                        left + col as f32 * (btn_w + gap),
                        btn_top + row as f32 * (Tokens::CONTROL_HEIGHT + gap),
                        btn_w,
                        Tokens::CONTROL_HEIGHT,
                    ),
                    label,
                    action,
                    false,
                );
            }
        } else {
            let btn_left = left + inner - action_width;
            let btn_top = top + (top_height - Tokens::CONTROL_HEIGHT) * 0.5;
            for (index, (label, action)) in actions.into_iter().enumerate() {
                self.scene.button(
                    Rect::from_xywh(
                        btn_left + index as f32 * (cell + gap),
                        btn_top,
                        cell,
                        Tokens::CONTROL_HEIGHT,
                    ),
                    label,
                    action,
                    false,
                );
            }
        }
        if let Some(control) = self.scene.controls.get_mut(first_control) {
            if emphasize_first {
                control.kind = ControlKind::PrimaryButton;
            }
            control.enabled = first_enabled;
        }
        let footer_top = top + top_height;
        let label_width = (inner - 46.0 - 12.0 - 24.0 - route_width).max(1.0).min(toggle_width + 2.0);
        let label_height = text_height(toggle.0, 14.0, label_width).max(20.0);
        let controls_height = (label_height + 20.0).max(if self.compact_about() { 40.0 } else { 46.0 });
        let time_left = left + label_width + 12.0 + 46.0 + 16.0;
        let time_width = left + inner - route_width - 12.0 - time_left;
        let mut footer_height = controls_height;
        if let Some(time) = last_checked {
            let bounds = if super::components::text_width(&time, 12.0).ceil() <= time_width {
                Rect::from_xywh(time_left, footer_top + (controls_height - 20.0) / 2.0, time_width, 20.0)
            } else {
                footer_height += 24.0;
                Rect::from_xywh(left, footer_top + controls_height - 4.0, inner, 20.0)
            };
            self.scene.inline_description(bounds, &time, Tokens::INLINE_DESCRIPTION);
        }
        self.scene.cards.push(Rect::from_xywh(
            self.x,
            top,
            self.width,
            footer_top + footer_height - top,
        ));
        self.scene.separators.push(Rect::from_xywh(
            self.x + Tokens::INSET,
            footer_top,
            self.width - 2.0 * Tokens::INSET,
            1.0,
        ));
        self.scene.text(
            Rect::from_xywh(
                self.x + Tokens::INSET,
                footer_top + (controls_height - label_height) / 2.0,
                label_width,
                label_height,
            ),
            toggle.0,
            1,
        );
        self.scene.toggle(
            Rect::from_xywh(
                left + label_width + 12.0,
                footer_top + (controls_height - 24.0) / 2.0,
                46.0,
                24.0,
            ),
            toggle.1,
            toggle.2,
            true,
        );
        let combo = Rect::from_xywh(left + inner - route_width,
            footer_top + (controls_height - Tokens::CONTROL_HEIGHT) / 2.0, route_width, Tokens::CONTROL_HEIGHT);
        self.scene.control(ControlKind::Combo, combo, route.0, route.1, false);
        self.scene.controls.last_mut().unwrap().enabled = route.2;
        self.y = footer_top + footer_height + self.row_gap();
    }
    pub fn actions(&mut self, title: &str, description: &str, actions: Vec<(&str, Action)>) {
        let cell = actions
            .iter()
            .map(|(label, action)| {
                let arrow = if matches!(action, Action::Dropdown(_)) { 20.0 } else { 0.0 };
                text_width(label, style::TEXT) + 2.0 * style::BUTTON_PADDING + arrow
            })
            .fold(112.0_f32, f32::max);
        let gap = style::BUTTON_GAP;
        let width = (cell + gap) * actions.len() as f32 - gap;
        if width > self.width - 32.0 {
            self.info(title, description);
            for (label, action) in actions {
                self.option(label, action, false);
            }
            return;
        }
        let r = self.card(title, description, width);
        let count = actions.len();
        let cell = (width - gap * (count - 1) as f32) / count as f32;
        for (i, (label, action)) in actions.into_iter().enumerate() {
            self.scene.button(
                Rect::from_xywh(
                    r.left + i as f32 * (cell + gap),
                    r.top,
                    cell,
                    Tokens::CONTROL_HEIGHT,
                ),
                label,
                action,
                false,
            );
        }
    }
    pub fn shortcut(
        &mut self,
        title: &str,
        description: &str,
        label: &str,
        action: Action,
        reset: Action,
    ) {
        let r = self.card(title, description, 352.0);
        self.scene.button(
            Rect::from_xywh(r.left, r.top, 232.0, 32.0),
            label,
            action,
            false,
        );
        self.scene.button(
            Rect::from_xywh(r.left + 240.0, r.top, 112.0, 32.0),
            crate::i18n::text("ui-reset"),
            reset,
            false,
        );
    }
    pub fn combo(&mut self, title: &str, description: &str, label: &str, action: Action) {
        let padding = style::COMBO_TEXT_INSET + style::COMBO_CHEVRON_INSET
            + style::ICON_SIZE + style::ICON_GAP;
        let available = (self.width - 2.0 * Tokens::INSET).max(1.0);
        let width = (text_width(label, style::TEXT).ceil() + padding).max(self.combo_width).min(available);
        let r = self.card(title, description, width);
        self.scene.control(ControlKind::Combo, r, label, action, false);
    }
    pub fn into_content(self) -> (&'a mut Scene, Rect) {
        (self.scene, Rect::from_xywh(self.x, self.y, self.width, 0.0))
    }
    pub fn dropdown(&mut self, title: &str, description: &str, options: Vec<(&str, Action, bool)>) {
        let fallback = options.first().map_or("", |(label, _, _)| *label);
        self.dropdown_with_placeholder(title, description, options, fallback);
    }
    pub fn dropdown_with_placeholder(
        &mut self, title: &str, description: &str, options: Vec<(&str, Action, bool)>, placeholder: &str,
    ) {
        let label = options
            .iter()
            .find(|(_, _, selected)| *selected)
            .map_or(placeholder, |(label, _, _)| *label);
        let enabled = !options.is_empty();
        let action = Action::Dropdown(
            options
                .into_iter()
                .map(|(label, action, selected)| (label.to_owned(), action, selected))
                .collect(),
        );
        self.combo(title, description, label, action);
        self.scene.controls.last_mut().unwrap().enabled = enabled;
    }
    pub fn reorder(&mut self, title: &str, values: Vec<(String, Option<Action>, Option<Action>)>) {
        if values.is_empty() {
            return;
        }
        self.section(title);
        let height = values.len() as f32 * 44.0 + 16.0;
        self.scene
            .cards
            .push(Rect::from_xywh(self.x, self.y, self.width, height));
        for (index, (label, up, down)) in values.into_iter().enumerate() {
            let top = self.y + 8.0 + index as f32 * 44.0;
            self.scene.text(
                Rect::from_xywh(self.x + 16.0, top, self.width - 112.0, 36.0),
                format!("{} · {label}", index + 1),
                1,
            );
            for (offset, glyph, label, action) in [
                (84.0, style::ARROW_UP, "classification-up", up),
                (44.0, style::ARROW_DOWN, "classification-down", down),
            ] {
                let enabled = action.is_some();
                self.scene.icon_button(
                    Rect::from_xywh(self.x + self.width - offset, top + 2.0, 32.0, 32.0),
                    glyph,
                    crate::i18n::text(label),
                    action.unwrap_or(Action::Page(15)),
                    false,
                    enabled,
                );
            }
        }
        self.y += height + Tokens::GAP;
    }
    pub fn back(&mut self, action: Action) {
        let label = crate::i18n::text("ui-back");
        let width = (text_width(label, 14.0).ceil() + Style::ICON_SLOT + Style::ICON_GAP + 28.0)
            .max(88.0)
            .min(180.0);
        self.scene.control(
            ControlKind::BackButton,
            Rect::from_xywh(self.x + self.width - width, 22.0, width, 32.0),
            label,
            action,
            false,
        );
    }
    pub fn option(&mut self, label: &str, action: Action, selected: bool) {
        self.scene.row(self.x, self.y, self.width, label, action);
        let control = self.scene.controls.last_mut().unwrap();
        control.selected = selected;
        control.bounds.bottom = self.y + Tokens::ROW_HEIGHT;
        self.y += Tokens::ROW_HEIGHT + Tokens::GAP;
    }
    pub fn font_summary(&mut self, selected: &str) {
        self.button(crate::i18n::text("ui-current-font"), selected,
            crate::i18n::text("ui-reset-font"), Action::Font(crate::i18n::default_font().into()));
        self.scene.controls.last_mut().unwrap().enabled = selected != crate::i18n::default_font();
        let card = self.scene.cards.last_mut().unwrap();
        let box_top = card.bottom - 4.0;
        let inner = self.width - 2.0 * Tokens::INSET;
        let box_pad_x = 14.0;
        let box_pad_y = 9.0;
        let text_w = (inner - 2.0 * box_pad_x).max(1.0);
        let sample = crate::i18n::text("font-preview");
        let fallback = crate::i18n::format("font-fallback", &[("font", crate::i18n::default_font().to_owned())]);
        let sample_w = text_width(sample, 18.0).ceil();
        let fallback_w = text_width(&fallback, 12.0).ceil();
        let inline = sample_w + 16.0 + fallback_w <= text_w;
        let sample_height = if inline {
            26.0
        } else {
            text_height(sample, 18.0, text_w).max(26.0)
        };
        let fallback_height = if inline {
            26.0
        } else {
            text_height(&fallback, 12.0, text_w).max(18.0)
        };
        let box_height = if inline {
            sample_height + 2.0 * box_pad_y
        } else {
            sample_height + 4.0 + fallback_height + 2.0 * box_pad_y
        };
        card.bottom = box_top + box_height + 12.0;
        self.y = card.bottom + self.row_gap();
        self.scene.specimen_boxes.push(Rect::from_xywh(self.x + Tokens::INSET, box_top, inner, box_height));
        let text_left = self.x + Tokens::INSET + box_pad_x;
        let text_top = box_top + box_pad_y;
        if inline {
            let sample_box_w = (text_w - fallback_w - 16.0).max(1.0);
            self.scene.text(Rect::from_xywh(text_left, text_top, sample_box_w, sample_height), sample, Tokens::FONT_SPECIMEN);
            self.scene.text(Rect::from_xywh(text_left + text_w - fallback_w, text_top, fallback_w, fallback_height), fallback, Tokens::SECONDARY_VALUE);
        } else {
            self.scene.text(Rect::from_xywh(text_left, text_top, text_w, sample_height), sample, Tokens::FONT_SPECIMEN);
            self.scene.text(Rect::from_xywh(text_left, text_top + sample_height + 4.0, text_w, fallback_height), fallback, 6);
        }
    }
    pub fn font_section(&mut self, title: &str, hint: &str) {
        if self.y > 100.0 {
            self.y += 10.0;
        }
        let title_w = text_width_with_weight(title, 14.0, windows::canvas::FontWeight(600)).ceil();
        let hint_w = text_width(hint, 12.0).ceil();
        if title_w + 16.0 + hint_w <= self.width {
            self.scene.text(Rect::from_xywh(self.x, self.y, title_w, 22.0), title, Tokens::FORM_SECTION);
            self.scene.text(
                Rect::from_xywh(self.x + self.width - hint_w, self.y, hint_w, 22.0),
                hint,
                Tokens::SECONDARY_VALUE,
            );
            self.y += 28.0;
        } else {
            self.scene.text(Rect::from_xywh(self.x, self.y, self.width, 22.0), title, Tokens::FORM_SECTION);
            self.y += 24.0;
            let height = text_height(hint, 12.0, self.width).max(18.0);
            self.scene.text(Rect::from_xywh(self.x, self.y, self.width, height), hint, 6);
            self.y += height + 8.0;
        }
    }
    pub fn font_search(&mut self, placeholder: &str) {
        self.scene.row(self.x, self.y, self.width, placeholder, Action::FontSearch);
        let control = self.scene.controls.last_mut().unwrap();
        control.selected = false;
        control.bounds.bottom = self.y + Tokens::SEARCH_HEIGHT;
        self.y += Tokens::SEARCH_HEIGHT + Tokens::GAP;
    }
    pub fn font_option(&mut self, name: &str, selected: bool) {
        self.option(name, Action::Font(name.into()), selected);
        self.y -= 6.0;
    }
    pub fn pager(&mut self, label: &str, previous: (Action, bool), next: (Action, bool)) {
        let r = self.card(crate::i18n::text("ui-pages"), label, 232.0);
        for (i, (label, (action, enabled))) in [
            (crate::i18n::text("ui-previous"), previous),
            (crate::i18n::text("ui-next"), next),
        ]
        .into_iter()
        .enumerate()
        {
            self.scene.button(
                Rect::from_xywh(r.left + i as f32 * 120.0, r.top, 112.0, 32.0),
                label,
                action,
                false,
            );
            self.scene.controls.last_mut().unwrap().enabled = enabled;
        }
    }
    pub fn brand(&mut self, edition: &str) {
        let height = if self.compact_about() { 76.0 } else { 92.0 };
        let card = Rect::from_xywh(self.x, self.y, self.width, height);
        self.scene.cards.push(card);
        self.scene.hero_banner = Some(card);
        let size = if self.compact_about() { 52.0 } else { 64.0 };
        let center = self.y + height * 0.5;
        self.scene.app_icon = Some(Rect::from_xywh(self.x + 16.0, center - size * 0.5, size, size));
        let left = self.x + 28.0 + size;
        let available = (card.right - Tokens::INSET - left).max(1.0);
        let title = "LucidDesk";
        let title_w = text_width_with_weight(title, 20.0, windows::canvas::FontWeight(600)).ceil() + 2.0;
        self.scene.text(Rect::from_xywh(left, center - 29.0, title_w, 28.0), title, 2);
        let mut text_right = left + title_w;
        if !edition.is_empty() {
            let width = text_width_with_weight(edition, 12.0, windows::canvas::FontWeight(500)).ceil() + 20.0;
            let pill = Rect::from_xywh(left + title_w + 10.0, center - 26.0, width, 22.0);
            self.scene.meta_pills.push((pill, true));
            text_right = pill.right;
            self.scene.text(Rect::from_xywh(pill.left + 9.0, pill.top, width - 18.0, 22.0), edition, Tokens::MONO_BADGE);
        }
        let details = concat!("v", env!("CARGO_PKG_VERSION"), " (", env!("LUCIDDESK_BUILD_REVISION"), ")   ·   ",
            env!("CARGO_PKG_AUTHORS"), "   ·   ", env!("CARGO_PKG_LICENSE"));
        let width = (text_width(details, 12.0).ceil() + 4.0).min(available);
        self.scene.inline_description(Rect::from_xywh(left, center + 4.0, width, 20.0), details, Tokens::INLINE_DESCRIPTION);
        let space = card.right - text_right.max(left + width) - 18.0;
        self.scene.brand_art_width = if space >= 130.0 { space.min(310.0) } else { 0.0 };
        self.y = card.bottom + self.row_gap();
    }
    pub fn colors(&mut self, color: u32) {
        let r = self.card(
            crate::i18n::text("ui-color-presets"),
            "",
            352.0,
        );
        for (i, value) in [
            0x181b20, 0xf5f6f8, 0x24364b, 0x32463d, 0x51405c, 0x5b3838, 0x745839, 0x416c78,
        ]
        .into_iter()
        .enumerate()
        {
            self.scene.button(
                Rect::from_xywh(r.left + i as f32 * 45.0, r.top, 37.0, 32.0),
                "",
                Action::ColorPreset(value),
                color == value,
            );
        }
    }
    pub fn accent_presets(&mut self, color: u32) {
        let r = self.card(
            crate::i18n::text("ui-color-presets"),
            "",
            352.0,
        );
        for (i, value) in [
            0x0078d4, 0x008b8b, 0x107c10, 0xd87a00, 0xd13438, 0xc239b3, 0x744da9, 0x515c6b,
        ]
        .into_iter()
        .enumerate()
        {
            self.scene.button(
                Rect::from_xywh(r.left + i as f32 * 45.0, r.top, 37.0, 32.0),
                "",
                Action::AccentPreset(value),
                color == value,
            );
        }
    }
    pub fn toggle(&mut self, title: &str, description: &str, selected: bool, action: Action) {
        let r = self.card(title, description, 46.0);
        self.scene.toggle(
            Rect::from_xywh(r.left, r.top + 4.0, 46.0, 24.0),
            action,
            selected,
            true,
        );
    }
    pub fn toggle_group(&mut self, title: &str, items: Vec<(&str, Action, bool)>) {
        let min_width = items
            .iter()
            .map(|(label, _, _)| text_width(label, 14.0) + 94.0)
            .fold(180.0_f32, f32::max);
        let columns = if self.width >= min_width * 2.0 + Tokens::GAP {
            2
        } else {
            1
        };
        let cell = (self.width - Tokens::GAP * (columns - 1) as f32) / columns as f32;
        self.scene.text(
            Rect::from_xywh(self.x, self.y + 8.0, self.width, 28.0),
            title,
            1,
        );
        self.y += 44.0;
        let rows = items.len().div_ceil(columns);
        for (index, (label, action, selected)) in items.into_iter().enumerate() {
            let x = self.x + (index % columns) as f32 * (cell + Tokens::GAP);
            let y = self.y + (index / columns) as f32 * 56.0;
            self.scene.cards.push(Rect::from_xywh(x, y, cell, 48.0));
            self.scene.text(
                Rect::from_xywh(x + 16.0, y + 12.0, cell - 94.0, 24.0),
                label,
                1,
            );
            self.scene.toggle(
                Rect::from_xywh(x + cell - 62.0, y + 12.0, 46.0, 24.0),
                action,
                selected,
                true,
            );
        }
        self.y += rows as f32 * 56.0;
    }
    pub fn diagnostics(&mut self) {
        use luciddesk_diagnostics::{Level, level};
        let current = level();
        self.section(crate::i18n::text("diagnostics-section"));
        self.dropdown(
            crate::i18n::text("diagnostics-level"),
            "",
            [
                Level::Error,
                Level::Warn,
                Level::Info,
                Level::Debug,
                Level::Trace,
            ]
            .into_iter()
            .map(|value| (crate::i18n::text(match value {
                Level::Error => "log-level-error", Level::Warn => "log-level-warn",
                Level::Info => "log-level-info", Level::Debug => "log-level-debug",
                Level::Trace => "log-level-trace",
            }), Action::LogLevel(value), value == current))
            .collect(),
        );
    }
    /// Independent checkboxes share a card and wrap on narrow windows.
    pub fn checkboxes(&mut self, title: &str, description: &str, options: Vec<(&str, Action, bool)>) {
        if options.is_empty() { return; }
        self.card(title, description, 0.0);
        let card = *self.scene.cards.last().unwrap();
        let inner = self.width - 2.0 * Tokens::INSET + 4.0;
        let min_cell = options.iter().map(|(label, _, _)| text_width(label, 14.0) + Tokens::CHECKBOX_INSET)
            .fold(144.0_f32, f32::max);
        let columns = ((inner + Tokens::GAP) / (min_cell + Tokens::GAP)).floor().max(1.0) as usize;
        let columns = columns.min(options.len());
        let cell = (inner - Tokens::GAP * (columns - 1) as f32) / columns as f32;
        let rows = options.len().div_ceil(columns);
        let top = card.bottom - 6.0;
        for (index, (label, action, selected)) in options.into_iter().enumerate() {
            let x = self.x + Tokens::INSET - 4.0 + (index % columns) as f32 * (cell + Tokens::GAP);
            let y = top + (index / columns) as f32 * 36.0;
            self.scene.checkbox(Rect::from_xywh(x, y, cell, 32.0), label, action, selected, true);
        }
        let bottom = top + rows as f32 * 36.0 + 8.0;
        self.scene.cards.last_mut().unwrap().bottom = bottom;
        self.y = bottom + self.row_gap();
    }
    pub fn choices(&mut self, title: &str, description: &str, choices: Vec<(&str, Action, bool)>) {
        self.choices_enabled(title, description, choices, true);
    }
    pub fn choices_enabled(
        &mut self,
        title: &str,
        description: &str,
        choices: Vec<(&str, Action, bool)>,
        enabled: bool,
    ) {
        let track_pad = 3.0;
        let segment_gap = 2.0;
        let chrome = segment_gap * choices.len().saturating_sub(1) as f32 + 2.0 * track_pad;
        let inner = self.width - 2.0 * Tokens::INSET;
        let cell = choices
            .iter()
            .map(|(label, _, _)| {
                text_width_with_weight(label, 14.0, windows::canvas::FontWeight(500)) + 26.0
            })
            .fold(72.0_f32, f32::max);
        let uniform_needed = cell * choices.len() as f32 + chrome;
        let title_budget = (text_width(title, 14.0).ceil()
            + self.note.as_ref().map_or(0.0, |note| Tokens::GAP + note.width))
        .max(Tokens::MIN_LABEL_WIDTH);
        let inline_budget = inner - Tokens::INSET - title_budget;
        let widths: Vec<f32> = if uniform_needed <= inline_budget {
            vec![cell; choices.len()]
        } else {
            // Fit each segment to its label before wrapping the title note or stacking the row.
            choices
                .iter()
                .map(|(label, _, _)| {
                    (text_width_with_weight(label, 14.0, windows::canvas::FontWeight(500)).ceil() + 16.0)
                        .max(56.0)
                })
                .collect()
        };
        let needed = widths.iter().sum::<f32>() + chrome;
        if needed > inner {
            let start = self.scene.controls.len();
            self.dropdown_with_placeholder(title, description, choices, "—");
            for control in &mut self.scene.controls[start..] {
                control.enabled = enabled;
            }
            return;
        }
        let r = self.card(title, description, needed);
        let first = self.scene.controls.len();
        let height = Tokens::CONTROL_HEIGHT - 2.0 * track_pad;
        let mut x = r.left + track_pad;
        for ((label, action, selected), width) in choices.into_iter().zip(widths) {
            self.scene.segment(
                Rect::from_xywh(x, r.top + track_pad, width, height),
                label,
                action,
                selected,
            );
            self.scene.controls.last_mut().unwrap().enabled = enabled;
            x += width + segment_gap;
        }
        self.scene.segment_tracks.push(SegmentTrack {
            bounds: r,
            members: first..self.scene.controls.len(),
        });
    }
    pub fn slider(
        &mut self,
        title: &str,
        description: &str,
        mut value: Slider,
        label: &str,
        action: Action,
    ) {
        // Reserve the localized default even when displaying a number, so
        // crossing the midpoint never moves the rail under the pointer.
        if matches!(action, Action::Strength(_)) {
            let width = text_width_with_weight(
                crate::i18n::text("ui-default"), Slider::VALUE_SIZE, Slider::VALUE_WEIGHT,
            );
            value.readout_width = value.readout_width.max(width.ceil() + 12.0);
        }
        let r = self.card(title, description, Slider::TRACK_WIDTH + Tokens::GAP + value.readout_width);
        self.scene.slider(
            Rect::from_xywh(r.left, r.top, Slider::TRACK_WIDTH, Tokens::CONTROL_HEIGHT),
            value,
            label,
            action,
        );
    }
    pub fn button(&mut self, title: &str, description: &str, label: &str, action: Action) {
        self.button_enabled(title, description, label, action, true);
    }
    pub fn button_enabled(&mut self, title: &str, description: &str, label: &str, action: Action, enabled: bool) {
        let r = self.card(title, description, self.button_width(label));
        self.scene.button(r, label, action, false);
        self.scene.controls.last_mut().unwrap().enabled = enabled;
    }
    pub fn primary_button(&mut self, title: &str, description: &str, label: &str, action: Action) {
        self.button(title, description, label, action);
        self.scene.controls.last_mut().unwrap().kind = ControlKind::PrimaryButton;
    }
    pub fn preview(&mut self, name: &str, color: u32, opacity: f32) {
        self.material_preview(name, Backdrop::Solid { color, opacity });
    }
    pub fn color_button(&mut self, title: &str, value: u32) {
        let r = self.card(title, &format!("#{value:06X}"), 212.0);
        self.scene.control(ControlKind::Button,
            Rect::from_xywh(r.left, r.top + 2.0, 28.0, 28.0),
            "", Action::SolidColor, false);
        self.scene.button(
            Rect::from_xywh(r.left + 36.0, r.top, r.right - r.left - 36.0, Tokens::CONTROL_HEIGHT),
            crate::i18n::text("ui-edit-colors"), Action::SolidColor, false,
        );
    }
    pub fn accent_color_button(&mut self, title: &str, value: u32) {
        let r = self.card(title, &format!("#{value:06X}"), 212.0);
        self.scene.control(ControlKind::Button,
            Rect::from_xywh(r.left, r.top + 2.0, 28.0, 28.0),
            "", Action::AccentColorEdit, false);
        self.scene.button(
            Rect::from_xywh(r.left + 36.0, r.top, r.right - r.left - 36.0, Tokens::CONTROL_HEIGHT),
            crate::i18n::text("ui-edit-colors"), Action::AccentColorEdit, false,
        );
    }
    pub fn material_preview(&mut self, name: &str, material: Backdrop) {
        let gap = 16.0;
        let inner = (self.width - 2.0 * Tokens::INSET).max(1.0);
        let image_w = inner.min(preview::WIDTH);
        let image_h = image_w * preview::HEIGHT / preview::WIDTH;
        let stacked = inner - image_w - gap < 200.0;
        let offset = if stacked { 0.0 } else { image_w + gap };
        let text_left = self.x + Tokens::INSET + offset;
        let text_width = inner - offset;
        let description = match material.base() {
            Backdrop::Mica => crate::i18n::text("ui-soft-wallpaper-tones-keep-content-clear"),
            Backdrop::MicaAlt => {
                crate::i18n::text("ui-stronger-wallpaper-tones-with-a-deeper-base")
            }
            Backdrop::Solid { .. } => crate::i18n::text("ui-choose-a-color-and-opacity"),
            Backdrop::LiquidGlass => crate::i18n::text("ui-liquid-glass-preview-description"),
            _ => crate::i18n::text("ui-frosted-glass-reveals-depth-in-the-background"),
        };
        let note = crate::i18n::text("ui-illustration-actual-appearance-depends-on-your-wallpaper");
        let title_h = text_height_with_weight(
            name,
            14.0,
            text_width,
            windows::canvas::FontWeight(600),
        )
        .max(22.0);
        let desc_h = text_height(description, 12.0, text_width).max(18.0);
        let note_h = text_height(note, 12.0, text_width).max(18.0);
        let total_h = title_h + 6.0 + desc_h + 10.0 + note_h;
        let height = if stacked {
            image_h + gap + total_h
        } else {
            image_h.max(total_h)
        };
        let card_height = height + 28.0;
        self.scene.cards.push(Rect::from_xywh(self.x, self.y, self.width, card_height));
        let top = self.y + 14.0;
        let image_left = if stacked { (inner - image_w) * 0.5 } else { 0.0 };
        let image_top = if stacked { 0.0 } else { (height - image_h) * 0.5 };
        self.scene.previews.push((
            Rect::from_xywh(self.x + Tokens::INSET + image_left, top + image_top, image_w, image_h),
            material,
        ));
        let top = top + if stacked { image_h + gap } else { (height - total_h) * 0.5 };
        self.scene.text(
            Rect::from_xywh(text_left, top, text_width, title_h),
            name,
            Tokens::FORM_SECTION,
        );
        self.scene.text(
            Rect::from_xywh(text_left, top + title_h + 6.0, text_width, desc_h),
            description,
            6,
        );
        self.scene.text(
            Rect::from_xywh(text_left, top + title_h + 6.0 + desc_h + 10.0, text_width, note_h),
            note,
            6,
        );
        self.y += card_height + self.row_gap();
    }
}

impl Scene {
    // Register just before adding the owning control, after any inline reset pill.
    pub fn scroll_label(&mut self, text: Option<usize>, measured: f32, available: f32) {
        if measured > available {
            let width = measured.ceil() + 1.0;
            self.scroll_labels.push(ScrollLabel {
                control: self.controls.len(), text, width, travel: width - available, offset: 0.0,
            });
        }
    }

    fn inline_description(&mut self, bounds: Rect, text: &str, style: usize) {
        self.card_description(bounds, text, style, false);
    }

    fn card_description(&mut self, bounds: Rect, text: &str, style: usize, scroll: bool) {
        use windows::canvas::FontWeight;
        let weight = if style == Tokens::STATUS_ACCENT_SMALL { FontWeight(500) } else { FontWeight::NORMAL };
        let breaks = ['\r', '\n', '\u{2028}', '\u{2029}'];
        let line = if text.contains(breaks) { text.replace(breaks, " ") } else { text.to_owned() };
        let measured = text_width_with_weight(&line, 12.0, weight);
        if scroll {
            self.scroll_label(Some(self.text.len()), measured, bounds.width());
        } else if measured > bounds.width() {
            self.description_tips.push((self.text.len(), text.to_owned()));
        }
        self.text(bounds, line, style);
    }

    pub fn page_title(&mut self, width: f32, label: impl Into<String>) {
        let available = (width - self.content_left - Tokens::MARGIN).clamp(0.0, Tokens::MAX_WIDTH);
        self.text(Rect::from_xywh(self.content_left, 20.0, available, 36.0), label, 3);
    }

    pub fn reveal_navigation(&self, offset: &mut f32) {
        if let (Some(viewport), Some(control)) = (self.navigation_viewport,
            self.controls.iter().find(|c| matches!(c.kind, ControlKind::Navigation(_)) && c.selected)) {
            if control.bounds.top - *offset < viewport.top { *offset = control.bounds.top - viewport.top; }
            if control.bounds.bottom - *offset > viewport.bottom { *offset = control.bounds.bottom - viewport.bottom; }
        }
    }
    pub fn scroll_navigation(&mut self, offset: &mut f32) {
        let Some(viewport) = self.navigation_viewport else { return; };
        let bottom = self.controls.iter().filter(|c| matches!(c.kind, ControlKind::Navigation(_)))
            .map(|c| c.bounds.bottom).fold(viewport.top, f32::max);
        self.navigation_max = (bottom + 8.0 - viewport.bottom).max(0.0);
        *offset = offset.clamp(0.0, self.navigation_max);
        self.navigation_offset = *offset;
        for c in &mut self.controls {
            if matches!(c.kind, ControlKind::Navigation(_)) { c.bounds.top -= *offset; c.bounds.bottom -= *offset; }
        }
        for index in self.navigation_text.clone() {
            self.text[index].0.top -= *offset;
            self.text[index].0.bottom -= *offset;
        }
    }
    pub fn navigation_scrollbar(&self) -> Option<Scrollbar> {
        Scrollbar::new(widget_bounds(self.navigation_viewport?), self.navigation_max, self.navigation_offset)
    }
    pub fn fixed_list(&self) -> bool {
        self.controls
            .iter()
            .any(|c| matches!(c.action, Action::FontSearch))
    }
    pub fn has_fixed_list_rows(&self) -> bool {
        self.fixed_list() && self.controls.iter().any(Self::list_row)
    }
    pub fn list_row(c: &Control) -> bool {
        matches!(c.action, Action::Font(_)) && c.kind.is_row()
    }
    fn fixed_control_with_footer(c: &Control, has_footer: bool) -> bool {
        matches!(c.kind, ControlKind::Navigation(_) | ControlKind::Caption)
            || matches!(c.action, Action::OrganizeTab(_))
            || (has_footer && matches!(c.action, Action::Classification(command) if command.is_footer()))
    }
    pub fn fixed_control(&self, c: &Control) -> bool {
        Self::fixed_control_with_footer(c, self.footer_height > 0.0)
    }
    pub fn content_bottom(&self) -> f32 {
        let text_bottom = self.text.iter().enumerate()
            .filter(|(_, (bounds, _, style))| *style != Tokens::CAPTION_TEXT && bounds.left >= self.content_left)
            .map(|(index, (bounds, _, _))| {
                let bottom = self.disclosure_text_clip(index).map_or(bounds.bottom, |clip| bounds.bottom.min(clip.bottom));
                let bottom = self.reveal_region(index, |region| &region.text)
                    .map_or(bottom, |region| bottom.min(region.bounds.bottom));
                self.rule_transition(index, |row| &row.text)
                    .map_or(bottom, |transition| bottom.min(transition.row.bounds.bottom))
            })
            .fold(self.content_top, f32::max);
        let cards_bottom = self.cards.iter().enumerate()
            .filter(|(_, r)| r.left >= self.content_left)
            .map(|(index, r)| {
                self.reveal_region(index, |region| &region.cards)
                    .map_or(r.bottom, |region| r.bottom.min(region.bounds.bottom))
            })
            .fold(text_bottom, f32::max);
        self.section_headers.iter().map(|header| &header.bounds)
            .chain(self.destination_changes.iter().map(|change| &change.bounds))
            .chain(self.controls.iter().enumerate().filter(|(index, control)| !self.fixed_control(control)
                && self.rule_transition(*index, |row| &row.controls).is_none()
                && self.reveal_region(*index, |region| &region.controls).is_none())
                .map(|(_, control)| &control.bounds))
            .chain(self.reveal_regions.iter().map(|region| &region.bounds))
            .filter(|r| r.left >= self.content_left)
            .map(|r| r.bottom)
            .chain(self.app_icon.iter().map(|r| r.bottom))
            .fold(cards_bottom, f32::max)
    }

    pub fn disclosure_text_clip(&self, index: usize) -> Option<&Rect> {
        self.disclosure_clips.iter().find(|clip| clip.text.contains(&index)).map(|clip| &clip.bounds)
    }
    pub fn disclosure_separator_clip(&self, index: usize) -> Option<&Rect> {
        self.disclosure_clips.iter().find(|clip| clip.separators.contains(&index)).map(|clip| &clip.bounds)
    }
    pub fn scroll_to(&mut self, width: f32, height: f32, offset: &mut f32) {
        if self.fixed_list() {
            if !self.has_fixed_list_rows() {
                self.viewport = None;
                self.scroll_max = 0.0;
                *offset = 0.0;
                self.scroll_offset = 0.0;
                return;
            }
            let pad = 4.0;
            let top = self
                .controls
                .iter()
                .filter(|c| Self::list_row(c))
                .map(|c| c.bounds.top)
                .fold(height - Tokens::MARGIN, f32::min);
            let bottom = (height - Tokens::MARGIN).max(top + Tokens::ROW_HEIGHT + 2.0 * pad);
            let content_bottom = self
                .controls
                .iter()
                .filter(|c| Self::list_row(c))
                .map(|c| c.bounds.bottom)
                .fold(top, f32::max);
            self.viewport = Some(Rect::from_xywh(
                self.content_left,
                top,
                (width - self.content_left - Tokens::MARGIN).clamp(0.0, Tokens::MAX_WIDTH),
                bottom - top,
            ));
            self.scroll_max = (content_bottom + 2.0 * pad - bottom).max(0.0);
            *offset = offset.clamp(0.0, self.scroll_max);
            self.scroll_offset = *offset;
            let right_inset = if self.scroll_max > 0.0 { 16.0 } else { 4.0 };
            for c in self.controls.iter_mut().filter(|c| Self::list_row(c)) {
                c.bounds.left += 4.0;
                c.bounds.right -= right_inset;
                c.bounds.top += pad - *offset;
                c.bounds.bottom += pad - *offset;
            }
            return;
        }
        let left = self.content_left;
        let viewport = Rect::from_xywh(left, self.content_top, (width - left).max(0.0),
            (height - self.footer_height - self.content_top).max(0.0));
        let bottom = self.content_bottom();
        self.scroll_max = (bottom + Tokens::MARGIN - viewport.bottom).max(0.0);
        *offset = offset.clamp(0.0, self.scroll_max);
        self.scroll_offset = *offset;
        self.viewport = Some(viewport);
        let translate = |r: &mut Rect| {
            if r.left >= left {
                r.top -= *offset;
                r.bottom -= *offset;
            }
        };
        for (r, _, style) in &mut self.text {
            if *style != Tokens::CAPTION_TEXT { translate(r); }
        }
        for r in self.cards.iter_mut().chain(&mut self.separators)
            .chain(self.segment_tracks.iter_mut().map(|track| &mut track.bounds))
            .chain(self.status_pills.iter_mut().map(|(bounds, _)| bounds))
            .chain(self.hero_banner.iter_mut())
            .chain(self.icon_badges.iter_mut().map(|(bounds, _, _)| bounds))
            .chain(self.meta_pills.iter_mut().map(|(bounds, _)| bounds))
            .chain(&mut self.specimen_boxes)
            .chain(self.section_headers.iter_mut().map(|header| &mut header.bounds))
            .chain(self.destination_changes.iter_mut().map(|change| &mut change.bounds))
            .chain(self.rule_rows.iter_mut().map(|row| &mut row.bounds))
            .chain(self.rule_transitions.iter_mut().map(|transition| &mut transition.row.bounds))
            .chain(self.disclosure_clips.iter_mut().map(|clip| &mut clip.bounds))
            .chain(self.reveal_regions.iter_mut().map(|region| &mut region.bounds))
            .chain(self.activity.iter_mut())
        {
            translate(r);
        }
        for (r, _) in &mut self.previews {
            translate(r);
        }
        if let Some(r) = &mut self.app_icon {
            translate(r);
        }
        let has_footer = self.footer_height > 0.0;
        for c in &mut self.controls {
            if !Self::fixed_control_with_footer(c, has_footer) {
                translate(&mut c.bounds);
            }
        }
    }
    pub fn scrollbar(&self) -> Option<Scrollbar> {
        Scrollbar::new(widget_bounds(self.viewport?), self.scroll_max, self.scroll_offset)
    }
    pub fn accepts_pointer(&self, c: &Control, x: f32, y: f32) -> bool {
        if matches!(c.kind, ControlKind::Navigation(_)) {
            return contains(&c.bounds, x, y) && self.navigation_viewport.is_none_or(|v| contains(&v, x, y));
        }
        contains(&c.bounds, x, y)
            && (self.fixed_control(c)
                || c.bounds.left < self.content_left
                || (self.fixed_list() && !Self::list_row(c))
                || self.viewport.is_none_or(|v| contains(&v, x, y)))
    }
}

pub(super) fn text_width(text: &str, size: f32) -> f32 {
    text_width_with_weight(text, size, windows::canvas::FontWeight::NORMAL)
}
pub(super) fn text_width_with_weight(text: &str, size: f32, weight: windows::canvas::FontWeight) -> f32 {
    measured_text(text, size, 10000.0, weight).0
}
pub(super) fn text_height(text: &str, size: f32, width: f32) -> f32 {
    text_height_with_weight(text, size, width, windows::canvas::FontWeight::NORMAL)
}
pub(super) fn text_height_with_weight(text: &str, size: f32, width: f32, weight: windows::canvas::FontWeight) -> f32 {
    measured_text(text, size, width, weight).1.ceil()
}
type MetricsKey = (String, String, String, u32, u32, i32);
thread_local! { static METRICS: std::cell::RefCell<std::collections::HashMap<MetricsKey, (f32, f32)>> = std::cell::RefCell::new(std::collections::HashMap::new()); }

pub(super) fn release_text_metrics() {
    // Replace rather than clear: closing settings also returns the map's capacity.
    let _ = METRICS.try_with(|cache| *cache.borrow_mut() = std::collections::HashMap::new());
}

fn measured_text(text: &str, size: f32, width: f32, weight: windows::canvas::FontWeight) -> (f32, f32) {
    let family = super::super::fonts::family();
    let key = (
        family.clone(),
        crate::i18n::default_font().into(),
        text.to_owned(),
        size.to_bits(),
        width.to_bits(),
        weight.0,
    );
    if let Some(metrics) = METRICS.with(|cache| cache.borrow().get(&key).copied()) {
        return metrics;
    }
    let Ok(format) = windows::canvas::TextFormat::with_weight(&family, size, weight) else {
        return (text.chars().count() as f32 * size, size * 2.0);
    };
    let _ = super::super::canvas::apply_fallback(&format);
    let format = format.with_word_wrapping(windows::canvas::WordWrapping::Wrap);
    let Ok(layout) = windows::canvas::TextLayout::new(text, &format, width.max(1.0), 10000.0) else {
        return (text.chars().count() as f32 * size, size * 2.0);
    };
    let metrics = layout.metrics();
    let metrics = (metrics.width, metrics.height);
    METRICS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() >= 2048 {
            cache.clear();
        }
        cache.insert(key, metrics);
    });
    metrics
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    #[test]
    fn dropping_settings_painter_releases_text_metrics_and_capacity() {
        let _sta = crate::pane::test_support::apartment();
        let painter = super::super::Painter::new().unwrap();
        text_width("Settings cache lifetime", 14.0);
        assert!(METRICS.with(|cache| !cache.borrow().is_empty()));
        drop(painter);
        METRICS.with(|cache| {
            let cache = cache.borrow();
            assert!(cache.is_empty());
            assert_eq!(cache.capacity(), 0);
        });
        assert!(text_width("Reopened settings", 14.0) > 0.0);
        release_text_metrics();
    }
}
