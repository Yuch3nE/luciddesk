//! Single-selection list state independent of native popup ownership and menu commands.
use super::{ScrollTrack, motion::PointerMotion};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct DropdownScroll {
    pub hovered: bool,
    pub grab: Option<f32>,
    motion: PointerMotion,
    expansion: f32,
}

impl DropdownScroll {
    pub fn frame(&mut self, now: Instant, animate: bool) -> bool {
        let (amount, moving) =
            self.motion
                .frame(self.hovered || self.grab.is_some(), false, now, animate);
        self.expansion = amount;
        moving
    }

    #[must_use]
    pub fn width(&self) -> f32 {
        3.0 + 3.0 * self.expansion
    }
}

/// Selection is committed by the host. Navigation and scrolling only move focus or the viewport.
pub struct DropdownModel {
    pub current: Option<usize>,
    pub focus: Option<usize>,
    pub first: usize,
    pub visible: usize,
    pub scroll: DropdownScroll,
    enabled: Vec<usize>,
    labels: Vec<String>,
    search: String,
    typed_at: Option<Instant>,
    wheel_remainder: i32,
}
impl DropdownModel {
    pub const ROW_HEIGHT: f32 = crate::control_style::HEIGHT;
    pub const PADDING: f32 = 4.0;
    pub const SCROLL_HIT_WIDTH: f32 = 10.0;

    /// Accept labels and enabled flags in display order. Only the folded
    /// labels and selectable indices are retained for keyboard navigation.
    pub fn new<'a>(
        rows: impl IntoIterator<Item = (&'a str, bool)>,
        current: Option<usize>,
        visible: usize,
    ) -> Self {
        let mut enabled = Vec::new();
        let labels: Vec<_> = rows
            .into_iter()
            .enumerate()
            .map(|(i, (label, selectable))| {
                if selectable {
                    enabled.push(i);
                }
                label.trim().to_lowercase()
            })
            .collect();
        let current = current.filter(|i| enabled.binary_search(i).is_ok());
        let mut value = Self {
            current,
            focus: current.or_else(|| enabled.first().copied()),
            first: current.unwrap_or(0).saturating_sub(visible / 2),
            visible: visible.max(1),
            scroll: DropdownScroll::default(),
            enabled,
            labels,
            search: String::new(),
            typed_at: None,
            wheel_remainder: 0,
        };
        value.reveal();
        value
    }
    #[must_use]
    pub fn range(&self) -> std::ops::Range<usize> {
        self.first..(self.first.saturating_add(self.visible)).min(self.labels.len())
    }
    fn reveal(&mut self) {
        if let Some(index) = self.focus {
            if index < self.first {
                self.first = index;
            } else if index >= self.first.saturating_add(self.visible) {
                self.first = index + 1 - self.visible;
            }
        }
        self.first = self
            .first
            .min(self.labels.len().saturating_sub(self.visible));
    }
    pub fn step(&mut self, delta: i32) {
        if self.enabled.is_empty() {
            return;
        }
        let index = self.focus.and_then(|i| self.enabled.binary_search(&i).ok());
        let next = index.map_or_else(
            || {
                if delta < 0 {
                    self.enabled.len() - 1
                } else {
                    let first = self.enabled.partition_point(|&i| i < self.first);
                    if first == self.enabled.len() {
                        0
                    } else {
                        first
                    }
                }
            },
            |i| {
                i.saturating_add_signed(delta as isize)
                    .min(self.enabled.len() - 1)
            },
        );
        self.focus = Some(self.enabled[next]);
        self.reveal();
    }
    pub fn edge(&mut self, end: bool) {
        self.focus = if end {
            self.enabled.last()
        } else {
            self.enabled.first()
        }
        .copied();
        self.reveal();
    }
    pub fn wheel(&mut self, delta: i32) -> bool {
        self.wheel_remainder = self.wheel_remainder.saturating_add(delta);
        let rows = self.wheel_remainder / 120 * 3;
        self.wheel_remainder %= 120;
        let old = self.first;
        self.first = self
            .first
            .saturating_add_signed(-(rows as isize))
            .min(self.labels.len().saturating_sub(self.visible));
        old != self.first
    }

    #[must_use]
    #[allow(
        clippy::cast_precision_loss,
        reason = "Row offsets are converted to visual coordinates in DIPs."
    )]
    pub fn scrollbar(&self, height: f32) -> Option<ScrollTrack> {
        ScrollTrack::for_items(
            8.0,
            height - 16.0,
            self.visible,
            self.labels.len().saturating_sub(self.visible),
            self.first as f32,
            18.0,
        )
    }

    #[must_use]
    pub fn over_scrollbar(&self, x: f32, width: f32) -> bool {
        self.labels.len() > self.visible && (width - Self::SCROLL_HIT_WIDTH..width).contains(&x)
    }

    pub fn drag_scrollbar(&mut self, y: f32, grab: f32, height: f32) {
        if let Some(track) = self.scrollbar(height) {
            self.first = track.drag_index(y, grab, self.labels.len().saturating_sub(self.visible));
        }
    }
    pub fn type_char(&mut self, ch: char, now: Instant) {
        if ch.is_control() || self.labels.is_empty() {
            return;
        }
        if self
            .typed_at
            .is_none_or(|at| now.saturating_duration_since(at) > Duration::from_millis(900))
        {
            self.search.clear();
        }
        self.typed_at = Some(now);
        let text = ch.to_lowercase().collect::<String>();
        let cycling = self.search == text;
        if !cycling && self.search.len() < 128 {
            self.search.push_str(&text);
        }
        let start = self.focus.unwrap_or(0);
        let find = |prefix: &str, skip_current: bool| {
            (0..self.labels.len())
                .map(|step| (start + step + usize::from(skip_current)) % self.labels.len())
                .find(|i| {
                    self.enabled.binary_search(i).is_ok() && self.labels[*i].starts_with(prefix)
                })
        };
        let matched = find(&self.search, cycling).or_else(|| find(&text, true));
        if let Some(index) = matched {
            if !self.labels[index].starts_with(&self.search) {
                self.search = text;
            }
            self.focus = Some(index);
            self.reveal();
        }
    }
    #[must_use]
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Finite, in-bounds pointer coordinates map to a nonnegative row."
    )]
    pub fn hit(&self, x: f32, y: f32, width: f32) -> Option<usize> {
        let trailing = if self.labels.len() > self.visible {
            Self::SCROLL_HIT_WIDTH
        } else {
            Self::PADDING
        };
        if ![x, y, width].into_iter().all(f32::is_finite)
            || x < Self::PADDING
            || x >= width - trailing
            || y < Self::PADDING
            || y >= Self::PADDING + self.visible as f32 * Self::ROW_HEIGHT
        {
            return None;
        }
        let index = self
            .first
            .checked_add(((y - Self::PADDING) / Self::ROW_HEIGHT) as usize)?;
        self.enabled.binary_search(&index).is_ok().then_some(index)
    }
}
