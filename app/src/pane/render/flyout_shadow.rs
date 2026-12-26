use super::canvas;
use windows::canvas::{Bitmap, Brush, ColorF, Rect};

/// One instance per popup. Its rows, scale and surface stay fixed until dismissal.
/// Hover and keyboard selection change the background, never the glyph mask.
#[derive(Default)]
pub(in crate::pane) struct FlyoutShadow {
    opacity: f32,
    cached: Option<(bool, Bitmap)>,
}

impl FlyoutShadow {
    pub(in crate::pane) fn new(opacity: f32) -> Self {
        Self { opacity, cached: None }
    }

    pub(super) fn draw(
        &mut self,
        target: &canvas::DrawPass<'_>,
        bounds: &Rect,
        dark: bool,
        draw_ink: impl FnOnce(&Brush, &Brush, &Brush),
    ) {
        if self.opacity <= 0.0 { return; }
        if self.cached.as_ref().is_none_or(|(theme, _)| *theme != dark) {
            // A shadow is optional. A failed allocation must not close the menu.
            self.cached = Self::prepare(target, bounds, dark, draw_ink).ok().map(|mask| (dark, mask));
            if self.cached.is_none() { self.opacity = 0.0; }
        }
        if let Some((_, mask)) = &self.cached {
            // Light mode dark ink needs a subtler white halo than dark mode
            // white ink needs a black drop shadow.
            let effective = if dark { self.opacity } else { self.opacity * 0.62 };
            target.draw_bitmap(mask, bounds, effective);
        }
    }

    fn prepare(
        target: &canvas::DrawPass<'_>,
        bounds: &Rect,
        dark: bool,
        draw_ink: impl FnOnce(&Brush, &Brush, &Brush),
    ) -> windows_core::Result<Bitmap> {
        let mask = target.create_bitmap_target()?;
        let scratch = target.create_bitmap_target()?;
        let tone = if dark { 0.0 } else { 1.0 };
        let ink = target.cached_solid_brush(ColorF::new(tone, tone, tone, 1.0))?;
        let disabled = target.cached_solid_brush(ColorF::new(tone, tone, tone, 0.25))?;
        let clear = ColorF::new(0.0, 0.0, 0.0, 0.0);
        target.with_target(&mask, || {
            target.clear(clear);
            draw_ink(&ink, &ink, &disabled);
        });

        // Two-pass DIP blur with a gentle downward drop-shadow bias keeps menu
        // captions grounded at every DPI without a top-heavy outline.
        let soften = |src: &Bitmap, dst: &Bitmap, dx: f32, dy: f32, taps: &[(f32, f32)]| {
            target.with_target(dst, || {
                target.clear(clear);
                for &(offset, alpha) in taps {
                    let rect = Rect::from_xywh(dx * offset, dy * offset, bounds.width(), bounds.height());
                    target.draw_bitmap(src, &rect, alpha);
                }
            });
        };
        soften(
            &mask,
            &scratch,
            1.0,
            0.0,
            &[(-1.0, 0.35), (-0.5, 0.55), (0.0, 0.88), (0.5, 0.55), (1.0, 0.35)],
        );
        soften(
            &scratch,
            &mask,
            0.0,
            1.0,
            &[(-0.8, 0.30), (-0.3, 0.55), (0.2, 0.88), (0.7, 0.60), (1.2, 0.36)],
        );
        Ok(mask)
    }
}
