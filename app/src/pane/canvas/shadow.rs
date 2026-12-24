//! Small, premultiplied shadow bitmaps for the retained text layer. The mask
//! includes the entire glyph run, never the dirty rect or a split-color clip.
use super::{DrawPass, ShadowBrushes, c};
use std::collections::VecDeque;
use windows::Win32::Graphics::Direct2D::{
    Common::{D2D_RECT_F, D2D_RECT_U, D2D_SIZE_U},
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_PROPERTIES1, D2D1_INTERPOLATION_MODE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1Bitmap, ID2D1DeviceContext,
};
use windows::core::{Interface, Result};

const LIMIT: usize = 16;
const MAX_PIXELS: u32 = 64 * 1024;

struct Mask {
    // Own the layout so another allocation cannot reuse its pointer.
    layout: c::TextLayout,
    key: [u32; 4],
    bitmap: ID2D1Bitmap,
    bounds: D2D_RECT_F,
    used: u64,
}

#[derive(Default)]
pub(super) struct Cache {
    masks: VecDeque<Mask>,
    // Direct2D device-context creation is expensive. Share a scratch surface
    // across misses in this scene. It is never sampled by the live compositor.
    scratch: Option<ID2D1DeviceContext>,
    disabled: bool,
    pub(super) reuse_only: bool,
    frame: u64,
    builds: u8,
    #[cfg(test)]
    pub(super) hits: usize,
}

impl Cache {
    pub(super) fn begin(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        self.builds = 0;
        self.reuse_only = false;
    }

    fn lookup(
        &mut self,
        pass: &DrawPass<'_>,
        layout: &c::TextLayout,
        x: f32,
        y: f32,
        brushes: &ShadowBrushes,
    ) -> Result<Option<(ID2D1Bitmap, D2D_RECT_F)>> {
        if self.disabled {
            return Ok(None);
        }
        let (tone, opacity, adaptive) = pass.shadow_style.get();
        // Transient animation values would evict reusable masks every tick.
        if (tone != 0. && tone != 1.) || adaptive && !matches!(opacity, 0.36 | 0.61 | 0.92) {
            return Ok(None);
        }
        // Light and dark brushes give different DirectWrite coverage.
        // Remember each independently, including the original pixel phase.
        let key = [
            x.to_bits(),
            y.to_bits(),
            opacity.to_bits(),
            u32::from(adaptive) | (tone as u32) << 1,
        ];
        if let Some(index) = self
            .masks
            .iter()
            .position(|m| m.key == key && m.layout.raw().as_raw() == layout.raw().as_raw())
        {
            #[cfg(test)]
            {
                self.hits += 1;
            }
            let mut mask = self.masks.remove(index).unwrap();
            mask.used = self.frame;
            self.masks.push_front(mask);
        } else {
            // Limit setup work on scroll. A pane with more than LIMIT runs
            // keeps its hot set rather than recycling every bitmap every frame.
            if self.reuse_only
                || self.builds >= 2
                || (self.masks.len() == LIMIT
                    && self.frame.wrapping_sub(self.masks.back().unwrap().used) < 8)
            {
                return Ok(None);
            }
            let scale = pass.scale;
            let (w, h) = layout.max_size();
            let size = unsafe { pass.native.GetPixelSize() };
            if size.width.saturating_mul(size.height) > 1024 * 1024 {
                return Ok(None);
            }
            let pad = (2. * scale).ceil() + 1.;
            let rect = D2D_RECT_U {
                left: ((x * scale).floor() - pad) as u32,
                top: ((y * scale).floor() - pad) as u32,
                right: (((x + w) * scale).ceil() + pad).min(size.width as f32) as u32,
                bottom: (((y + h) * scale).ceil() + pad).min(size.height as f32) as u32,
            };
            let width = rect.right.saturating_sub(rect.left);
            let height = rect.bottom.saturating_sub(rect.top);
            if width == 0 || height == 0 || width.saturating_mul(height) > MAX_PIXELS {
                return Ok(None);
            }
            let bounds = D2D_RECT_F {
                left: rect.left as f32 / scale,
                top: rect.top as f32 / scale,
                right: rect.right as f32 / scale,
                bottom: rect.bottom as f32 / scale,
            };
            let bitmap = build(&mut self.scratch, pass, layout, x, y, brushes, bounds, rect)?;
            self.builds += 1;
            if self.masks.len() >= LIMIT {
                self.masks.pop_back();
            }
            self.masks.push_front(Mask {
                layout: layout.clone(),
                used: self.frame,
                key,
                bitmap,
                bounds,
            });
        }
        let head = &self.masks[0];
        Ok(Some((head.bitmap.clone(), head.bounds)))
    }
}

fn build(
    scratch: &mut Option<ID2D1DeviceContext>,
    pass: &DrawPass<'_>,
    layout: &c::TextLayout,
    x: f32,
    y: f32,
    brushes: &ShadowBrushes,
    bounds: D2D_RECT_F,
    rect: D2D_RECT_U,
) -> Result<ID2D1Bitmap> {
    // Use the original coordinates: translating DirectWrite origins on a
    // fractional-DPI display can change which pixel a shadow tap snaps to.
    unsafe {
        if scratch.is_none() {
            let target = pass.native.CreateCompatibleRenderTarget(
                None,
                Some(&pass.native.GetPixelSize()),
                None,
                Default::default(),
            )?;
            let context: ID2D1DeviceContext = target.cast()?;
            context.SetDpi(pass.scale * 96., pass.scale * 96.);
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            *scratch = Some(context);
        }
        let context = scratch.as_ref().unwrap();
        let source: ID2D1Bitmap = context.GetTarget()?.cast()?;
        context.BeginDraw();
        context.PushAxisAlignedClip(&bounds, D2D1_ANTIALIAS_MODE_ALIASED);
        context.Clear(None);
        let session = c::DrawingSession::from_borrowed_context(context, c::Matrix3x2::identity());
        super::shadow_taps(&session, layout, x, y, brushes);
        context.PopAxisAlignedClip();
        context.EndDraw(None, None)?;
        let size = D2D_SIZE_U {
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
        };
        let bitmap = pass.native.CreateBitmap(
            size,
            None,
            0,
            &D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: source.GetPixelFormat(),
                dpiX: pass.scale * 96.,
                dpiY: pass.scale * 96.,
                ..Default::default()
            },
        )?;
        bitmap.CopyFromBitmap(None, &source, Some(&rect))?;
        Ok(bitmap.into())
    }
}

impl DrawPass<'_> {
    pub(super) fn cached_shadow(
        &self,
        layout: &c::TextLayout,
        x: f32,
        y: f32,
        brushes: &ShadowBrushes,
    ) -> bool {
        let Some(cache) = self.cache else {
            return false;
        };
        let (bitmap, bounds) = {
            let mut frame = cache.borrow_mut();
            let Some(cache) = frame.shadows.as_mut() else {
                return false;
            };
            match cache.lookup(self, layout, x, y, brushes) {
                Ok(Some(mask)) => mask,
                Ok(None) => return false,
                Err(error) => {
                    crate::pane::render_debug::render_trace(format_args!(
                        "shadow cache unavailable: {error}"
                    ));
                    cache.disabled = true;
                    return false;
                }
            }
        };
        unsafe {
            self.native.DrawBitmap(
                &bitmap,
                Some(&bounds),
                1.,
                D2D1_INTERPOLATION_MODE(0),
                None,
                None,
            );
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::canvas::{self, FrameCache};
    use std::cell::RefCell;

    #[test]
    fn masks_preserve_coverage_and_reuse_each_tone_at_fractional_dpi() {
        let _sta = crate::pane::test_support::apartment();
        let device = c::GpuDevice::new_warp().unwrap();
        let surface = canvas::Offscreen::new(&device, 480, 128).unwrap();
        let cache = RefCell::new(FrameCache::text_layer());
        let format = c::TextFormat::new("Segoe UI", 14.).unwrap();
        let layout = c::TextLayout::new("设计 · Design 123", &format, 190., 36.).unwrap();
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            let draw = |cached: bool, tone: f32, opacity: Option<f32>| {
                let paint = |mut pass: DrawPass<'_>| {
                    pass.clear(c::ColorF::new(0., 0., 0., 0.));
                    pass.set_text_shadow(true, 0.6);
                    pass.select_text_shadow(tone, opacity);
                    pass.shadow_layout(&layout, 13.25, 8.375);
                    pass.finish()
                };
                if cached {
                    canvas::draw_cached(&surface.target, scale, &cache, paint)
                } else {
                    canvas::draw(&surface.target, scale, paint)
                }
                .unwrap();
                surface.pixels().unwrap()
            };
            for opacity in [Some(0.36), Some(0.61), Some(0.92), None] {
                for tone in [0., 1., 0.5, 0., 1.] {
                    let original = draw(false, tone, opacity);
                    let masked = draw(true, tone, opacity);
                    assert!(original.iter().any(|&a| a != 0));
                    assert!(
                        original == masked,
                        "scale={scale} tone={tone} opacity={opacity:?}"
                    );
                }
            }
            let state = cache.borrow();
            let masks = state.shadows.as_ref().unwrap();
            assert!(!masks.disabled);
            assert_eq!(masks.hits, 8);
            assert_eq!(masks.masks.len(), 8);
        }
    }

    #[test]
    fn allocations_are_bounded_and_device_changes_discard_masks() {
        let _sta = crate::pane::test_support::apartment();
        let device = c::GpuDevice::new_warp().unwrap();
        let surface = canvas::Offscreen::new(&device, 320, 100).unwrap();
        let cache = RefCell::new(FrameCache::text_layer());
        let format = c::TextFormat::new("Segoe UI", 14.).unwrap();
        let layout = c::TextLayout::new("Files", &format, 100., 30.).unwrap();
        let draw = |target: &ID2D1DeviceContext, start: u32, count: u32, opacity: f32| {
            canvas::draw_cached(target, 1., &cache, |mut pass| {
                pass.clear(c::ColorF::new(0., 0., 0., 0.));
                pass.set_text_shadow(true, 0.6);
                pass.select_text_shadow(1., Some(opacity));
                for x in start..start + count {
                    pass.shadow_layout(&layout, x as f32, 8.);
                }
                pass.finish()
            })
            .unwrap();
        };
        let len = || cache.borrow().shadows.as_ref().unwrap().masks.len();
        canvas::draw_cached(&surface.target, 1., &cache, |mut pass| {
            cache.borrow_mut().reuse_shadows_only();
            pass.set_text_shadow(true, 0.6);
            pass.shadow_layout(&layout, 0., 0.);
            pass.finish()
        })
        .unwrap();
        assert_eq!(len(), 0);
        let scratch = || cache.borrow().shadows.as_ref().unwrap().scratch.clone();
        assert!(scratch().is_none());
        draw(&surface.target, 0, 4, 0.375);
        assert_eq!(len(), 0, "an intermediate fade must not allocate a bitmap");
        draw(&surface.target, 0, 5, 0.61);
        let first = scratch().unwrap();
        assert_eq!(len(), 2);
        for frame in 1..12 {
            draw(&surface.target, frame * 5, 5, 0.61);
            assert_eq!(len(), (2 * (frame as usize + 1)).min(LIMIT));
        }
        assert_eq!(scratch().as_ref(), Some(&first));
        let other = canvas::Offscreen::new(&device, 320, 100).unwrap();
        draw(&other.target, 0, 1, 0.61);
        assert_eq!(len(), 1);
        assert_ne!(scratch().as_ref(), Some(&first));
        assert_eq!(cache.borrow().shadows.as_ref().unwrap().hits, 0);
    }
}
