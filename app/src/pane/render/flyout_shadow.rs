use super::canvas;
use luciddesk_core::{TextShadow, TextShadowStyle};
use windows::canvas::{Bitmap, Brush, ColorF, Rect};

/// One instance per popup. Its rows, scale and surface stay fixed until dismissal.
/// Hover and keyboard selection change the background, never the glyph mask.
#[derive(Default)]
pub(in crate::pane) struct FlyoutShadow {
    mode: TextShadow,
    opacity: f32,
    style: TextShadowStyle,
    cached: Option<(bool, TextShadowStyle, Bitmap)>,
}

impl FlyoutShadow {
    pub(in crate::pane) fn new(mode: TextShadow, opacity: f32, style: TextShadowStyle) -> Self {
        Self {
            mode,
            opacity,
            style,
            cached: None,
        }
    }

    pub(super) fn draw(
        &mut self,
        target: &canvas::DrawPass<'_>,
        bounds: &Rect,
        dark: bool,
        draw_ink: impl FnOnce(&Brush, &Brush, &Brush),
    ) {
        // Resolve against the actual foreground on each paint. A solid
        // background or a theme change can reverse it while the popup is open.
        if self.opacity <= 0.0 || self.mode == TextShadow::Off || (self.mode == TextShadow::Auto && !dark) {
            return;
        }
        if self
            .cached
            .as_ref()
            .is_none_or(|(theme, style, _)| *theme != dark || *style != self.style)
        {
            // A shadow is optional. A failed allocation must not close the menu.
            self.cached = Self::prepare(target, bounds, dark, self.style, draw_ink)
                .ok()
                .map(|mask| (dark, self.style, mask));
            if self.cached.is_none() {
                self.opacity = 0.0;
            }
        }
        if let Some((_, _, mask)) = &self.cached {
            // Dark ink reaches this branch only for manually enabled shadows.
            let effective = if dark {
                self.opacity
            } else {
                self.opacity * crate::pane::theme::DARK_INK_SHADOW_SCALE
            };
            target.draw_bitmap(mask, bounds, effective);
        }
    }

    fn prepare(
        target: &canvas::DrawPass<'_>,
        bounds: &Rect,
        dark: bool,
        style: TextShadowStyle,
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

        // Two-pass separable DIP blur aligned with the panel's TextShadowStyle.
        let soften = |src: &Bitmap, dst: &Bitmap, dx: f32, dy: f32, taps: &[(f32, f32)]| {
            target.with_target(dst, || {
                target.clear(clear);
                for &(offset, alpha) in taps {
                    let rect = Rect::from_xywh(
                        dx * offset,
                        dy * offset,
                        bounds.width(),
                        bounds.height(),
                    );
                    target.draw_bitmap(src, &rect, alpha);
                }
            });
        };
        let (horizontal, vertical): (&[(f32, f32)], &[(f32, f32)]) = match style {
            TextShadowStyle::Windows => (
                // Centered at +0.5 DIP horizontally, +1.0 DIP vertically.
                &[(-1.0, 0.25), (-0.25, 0.55), (0.5, 0.90), (1.25, 0.55), (2.0, 0.25)],
                &[(-0.5, 0.20), (0.25, 0.55), (1.0, 0.92), (1.75, 0.55), (2.5, 0.22)],
            ),
            TextShadowStyle::Soft => (
                // Centered horizontally with gentle +0.45 DIP downward bias.
                &[(-1.4, 0.30), (-0.7, 0.52), (0.0, 0.82), (0.7, 0.52), (1.4, 0.30)],
                &[(-0.95, 0.26), (-0.25, 0.50), (0.45, 0.82), (1.15, 0.52), (1.85, 0.28)],
            ),
        };
        soften(&mask, &scratch, 1.0, 0.0, horizontal);
        soften(&scratch, &mask, 0.0, 1.0, vertical);
        Ok(mask)
    }
}
