use super::{Bounds, Canvas, Tone};

/// One-dimensional geometry shared by vertical and horizontal scrollbars.
/// The track and pointer are in DIPs. The content can be measured in rows or DIPs.
#[derive(Clone, Copy, Debug)]
pub struct ScrollTrack {
    pub start: f32,
    pub length: f32,
    pub thumb_start: f32,
    pub thumb_length: f32,
}

impl ScrollTrack {
    /// Discrete ranges may reach `usize::MAX`. Normalize in floating point
    /// before multiplying by the track length so no integer sum can overflow.
    #[must_use]
    #[allow(
        clippy::cast_precision_loss,
        reason = "Only the visual position is in DIPs. Drag endpoints keep the original integer range."
    )]
    pub fn for_items(
        start: f32,
        length: f32,
        visible: usize,
        maximum: usize,
        offset: f32,
        minimum: f32,
    ) -> Option<Self> {
        Self::new(
            start,
            length,
            visible as f32,
            maximum as f32,
            offset,
            minimum,
        )
    }

    #[must_use]
    pub fn new(
        start: f32,
        length: f32,
        visible: f32,
        maximum: f32,
        offset: f32,
        minimum: f32,
    ) -> Option<Self> {
        if length <= 0.0
            || visible <= 0.0
            || maximum <= 0.0
            || minimum < 0.0
            || ![start + length, visible, maximum, offset, minimum]
                .into_iter()
                .all(f32::is_finite)
        {
            return None;
        }
        let thumb_length = (length / (1.0 + maximum / visible)).clamp(minimum.min(length), length);
        let thumb_start = start + (length - thumb_length) * (offset / maximum).clamp(0.0, 1.0);
        Some(Self {
            start,
            length,
            thumb_start,
            thumb_length,
        })
    }

    #[must_use]
    pub fn contains(self, position: f32) -> bool {
        (self.start..self.start + self.length).contains(&position)
    }

    #[must_use]
    pub fn on_thumb(self, position: f32) -> bool {
        (self.thumb_start..self.thumb_start + self.thumb_length).contains(&position)
    }

    /// A track click outside the thumb centers it under the pointer.
    #[must_use]
    pub fn grab(self, position: f32) -> f32 {
        if self.on_thumb(position) {
            position - self.thumb_start
        } else {
            self.thumb_length / 2.0
        }
    }

    fn drag_fraction(self, position: f32, grab: f32) -> f32 {
        let travel = self.length - self.thumb_length;
        if travel <= 0.0 {
            return 0.0;
        }
        ((position - grab - self.start) / travel).clamp(0.0, 1.0)
    }

    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "The fraction is clamped to the track and the end returns the exact maximum."
    )]
    pub fn drag_index(self, position: f32, grab: f32, maximum: usize) -> usize {
        let fraction = self.drag_fraction(position, grab);
        if fraction >= 1.0 {
            return maximum;
        }
        (f64::from(fraction) * maximum as f64).round() as usize
    }

    #[must_use]
    pub fn page_to(self, position: f32, current: usize, page: usize, maximum: usize) -> usize {
        if position < self.thumb_start {
            current.saturating_sub(page)
        } else {
            current.saturating_add(page).min(maximum)
        }
    }
}

#[derive(Clone, Copy)]
pub struct Scrollbar {
    pub thumb: Bounds,
    gutter: Bounds,
    track: ScrollTrack,
    maximum: f32,
}

impl Scrollbar {
    pub const GUTTER: f32 = 16.0;
    pub const THUMB_WIDTH: f32 = 4.0;

    #[must_use]
    pub fn new(viewport: Bounds, maximum: f32, offset: f32) -> Option<Self> {
        if viewport.width < Self::GUTTER || !(viewport.x + viewport.width).is_finite() {
            return None;
        }
        let length = viewport.height - Self::GUTTER;
        let track = ScrollTrack::new(
            viewport.y + Self::GUTTER / 2.0,
            length,
            length,
            maximum,
            offset,
            28.0,
        )?;
        let thumb = Bounds::new(
            viewport.x + viewport.width - 10.0,
            track.thumb_start,
            Self::THUMB_WIDTH,
            track.thumb_length,
        );
        Some(Self {
            thumb,
            gutter: Bounds::new(
                viewport.x + viewport.width - Self::GUTTER,
                viewport.y,
                Self::GUTTER,
                viewport.height,
            ),
            track,
            maximum,
        })
    }

    /// The gutter is interactive over its full height, including above and below the thumb.
    #[must_use]
    pub fn hit_test(self, x: f32, y: f32) -> bool {
        let g = self.gutter;
        (g.x..g.x + g.width).contains(&x) && (g.y..g.y + g.height).contains(&y)
    }

    #[must_use]
    pub fn grab(self, y: f32) -> f32 {
        self.track.grab(y)
    }

    #[must_use]
    pub fn drag_to(self, y: f32, grab: f32) -> f32 {
        self.track.drag_fraction(y, grab) * self.maximum
    }

    pub fn paint_thumb(canvas: &mut impl Canvas, bounds: Bounds) {
        canvas.fill(bounds, bounds.width / 2.0, Tone::ScrollThumb);
    }

    #[must_use]
    pub fn thumb_growth(hover: f32) -> f32 {
        3.0 * hover
    }
}
