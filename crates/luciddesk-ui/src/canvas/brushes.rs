//! Fixed per-renderer palettes: reuse GPU brushes and recolor only changed slots.
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::canvas::{Brush, ColorF, DrawingSession};

pub struct Brushes<const N: usize> {
    cached: Option<(ID2D1DeviceContext, [ColorF; N], [Brush; N])>,
}

impl<const N: usize> Default for Brushes<N> {
    fn default() -> Self {
        Self { cached: None }
    }
}

impl<const N: usize> Brushes<N> {
    /// Recolor the palette or recreate it when the drawing context changes.
    ///
    /// # Errors
    /// Returns a Direct2D error if a brush cannot be created.
    pub fn get(
        &mut self,
        context: &ID2D1DeviceContext,
        session: &DrawingSession<'_>,
        colors: [ColorF; N],
    ) -> windows::core::Result<&[Brush; N]> {
        if self
            .cached
            .as_ref()
            .is_none_or(|(old, _, _)| old != context)
        {
            // Release device-dependent resources before creating replacements.
            self.cached = None;
            let brushes: Vec<_> = colors
                .iter()
                .map(|color| session.create_solid_brush(*color))
                .collect::<windows::core::Result<_>>()?;
            let palette = brushes
                .try_into()
                .map_err(|_| windows::Win32::Foundation::E_FAIL)?;
            self.cached = Some((context.clone(), colors, palette));
        }
        let (_, previous, brushes) = self
            .cached
            .as_mut()
            .ok_or(windows::Win32::Foundation::E_FAIL)?;
        for ((brush, old), color) in brushes.iter().zip(previous).zip(colors) {
            if *old != color {
                brush.set_color(color);
                *old = color;
            }
        }
        Ok(brushes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas;
    use windows::canvas::{Paint, Rect};

    #[test]
    fn palette_reuses_brushes_recolors_pixels_and_rebuilds_for_a_new_context() {
        let _sta = luciddesk_window::composition::ComApartment::enter();
        let device = luciddesk_window::composition::GpuDevice::new_warp().unwrap();
        let first = canvas::Offscreen::new(&device, 4, 4).unwrap();
        let second = canvas::Offscreen::new(&device, 4, 4).unwrap();
        let mut palette = Brushes::<1>::default();
        let mut draw = |surface: &canvas::Offscreen, color| {
            canvas::draw(&surface.target, 1.0, |frame| {
                let [brush] = palette.get(&surface.target, frame, [color])?;
                let identity = brush.as_raw_brush().clone();
                frame.fill_rect(&Rect::from_xywh(0.0, 0.0, 4.0, 4.0), brush);
                Ok(identity)
            })
            .unwrap()
        };
        let red = ColorF::new(1.0, 0.0, 0.0, 1.0);
        let blue = ColorF::new(0.0, 0.0, 1.0, 1.0);
        let identity = draw(&first, red);
        assert!(
            first
                .pixels()
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [0, 0, 255, 255])
        );
        assert_eq!(draw(&first, red), identity);
        assert_eq!(draw(&first, blue), identity);
        assert!(
            first
                .pixels()
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [255, 0, 0, 255])
        );
        assert_ne!(draw(&second, red), identity);
        assert!(
            second
                .pixels()
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [0, 0, 255, 255])
        );
    }
}
