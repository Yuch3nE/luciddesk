use super::{Bounds, Canvas, Tone};

#[derive(Clone, Copy)]
pub struct Scrollbar {
    pub thumb: Bounds,
    gutter: Bounds,
    travel: f32,
    maximum: f32,
}

impl Scrollbar {
    pub const GUTTER: f32 = 16.0;
    pub const THUMB_WIDTH: f32 = 4.0;

    pub fn new(viewport: Bounds, maximum: f32, offset: f32) -> Option<Self> {
        let track = viewport.height - Self::GUTTER;
        if viewport.width < Self::GUTTER
            || maximum <= 0.0
            || track <= 0.0
            || ![
                viewport.x + viewport.width,
                viewport.y + viewport.height,
                maximum,
                offset,
            ]
            .into_iter()
            .all(f32::is_finite)
        {
            return None;
        }
        let height = (track / (1.0 + maximum / track)).clamp(28.0_f32.min(track), track);
        let travel = track - height;
        let top = viewport.y + Self::GUTTER / 2.0;
        let thumb = Bounds::new(
            viewport.x + viewport.width - 10.0,
            top + travel * (offset / maximum).clamp(0.0, 1.0),
            Self::THUMB_WIDTH,
            height,
        );
        Some(Self {
            thumb,
            gutter: Bounds::new(
                viewport.x + viewport.width - Self::GUTTER,
                viewport.y,
                Self::GUTTER,
                viewport.height,
            ),
            travel,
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
        let delta = y - self.thumb.y;
        if (0.0..=self.thumb.height).contains(&delta) {
            delta
        } else {
            self.thumb.height / 2.0
        }
    }

    #[must_use]
    pub fn drag_to(self, y: f32, grab: f32) -> f32 {
        let top = self.gutter.y + Self::GUTTER * 0.5;
        ((y - grab - top) / self.travel.max(1.0) * self.maximum).clamp(0.0, self.maximum)
    }

    pub fn paint_thumb(canvas: &mut impl Canvas, bounds: Bounds) {
        canvas.fill(bounds, bounds.width / 2.0, Tone::ScrollThumb);
    }

    #[must_use]
    pub fn thumb_growth(hover: f32) -> f32 {
        3.0 * hover
    }
}
