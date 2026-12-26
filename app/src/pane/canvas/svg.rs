//! Menu SVGs use the current D2D context. Keep parsed documents local to
//! that context and let unsupported systems use the existing glyph fallback.
use super::{DrawPass, TransformGuard, c};
use std::{collections::VecDeque, sync::Arc};
use windows::{
    Win32::{
        Graphics::Direct2D::{
            Common::D2D_SIZE_F, ID2D1DeviceContext, ID2D1DeviceContext5, ID2D1SvgDocument,
        },
        UI::Shell::SHCreateMemStream,
    },
    core::Interface,
};

const DOCUMENT_LIMIT: usize = 32;

struct Document {
    source: Arc<[u8]>,
    viewport: D2D_SIZE_F,
    svg: ID2D1SvgDocument,
}

pub(super) struct Cache {
    context: Option<ID2D1DeviceContext5>,
    documents: VecDeque<Document>,
}

impl Cache {
    fn new(context: &ID2D1DeviceContext) -> Self {
        Self {
            context: context.cast().ok(),
            documents: VecDeque::new(),
        }
    }

    fn document(
        &mut self,
        source: &Arc<[u8]>,
        viewport: D2D_SIZE_F,
    ) -> Option<(ID2D1DeviceContext5, ID2D1SvgDocument)> {
        let context = self.context.as_ref()?;
        // The loader reuses an Arc per asset and theme. Holding that Arc
        // keeps its identity stable without hashing XML during every paint.
        if let Some(entry) = self
            .documents
            .iter()
            .find(|doc| doc.viewport == viewport && Arc::ptr_eq(source, &doc.source))
        {
            return Some((context.clone(), entry.svg.clone()));
        }
        let stream = unsafe { SHCreateMemStream(Some(source)) }?;
        let svg = unsafe { context.CreateSvgDocument(&stream, viewport) }.ok()?;
        if self.documents.len() == DOCUMENT_LIMIT {
            self.documents.pop_front();
        }
        self.documents.push_back(Document {
            source: source.clone(),
            viewport,
            svg: svg.clone(),
        });
        Some((context.clone(), svg))
    }
}

impl DrawPass<'_> {
    pub(in crate::pane) fn draw_svg_bytes(
        &self,
        source: &Arc<[u8]>,
        dest: &c::Rect,
        opacity: f32,
    ) -> bool {
        let viewport = D2D_SIZE_F {
            width: dest.width(),
            height: dest.height(),
        };
        if source.is_empty()
            || u32::try_from(source.len()).is_err()
            || viewport.width <= 0.0
            || viewport.height <= 0.0
        {
            return false;
        }
        let prepared = match self.cache {
            Some(cache) => cache
                .borrow_mut()
                .svg
                .get_or_insert_with(|| Box::new(Cache::new(self.native)))
                .document(source, viewport),
            None => Cache::new(self.native).document(source, viewport),
        };
        let Some((context, document)) = prepared else {
            return false;
        };

        // Translate in local coordinates before applying a parent transform.
        let mut previous = windows_numerics::Matrix3x2::default();
        unsafe { self.native.GetTransform(&raw mut previous) };
        let mut next = previous;
        next.m31 += dest.left * previous.m11 + dest.top * previous.m21;
        next.m32 += dest.left * previous.m12 + dest.top * previous.m22;
        unsafe { self.native.SetTransform(&raw const next) };
        let _restore = TransformGuard {
            native: self.native,
            previous,
        };
        let _layer = if opacity < 0.999 {
            self.opacity_layer(
                &c::Rect::from_xywh(0.0, 0.0, viewport.width, viewport.height),
                opacity,
            )
        } else {
            None
        };
        unsafe { context.DrawSvgDocument(&document) };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::canvas;
    use std::cell::RefCell;

    const SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><rect width="8" height="8" fill="#ff0000"/></svg>"##;

    #[test]
    fn svg_cache_releases_evicted_sources() {
        let _sta = crate::pane::test_support::apartment();
        let device = crate::pane::native_graphics::GpuDevice::new_warp().unwrap();
        let surface = canvas::Offscreen::new(&device, 8, 8).unwrap();
        let mut cache = Cache::new(&surface.target);
        if cache.context.is_none() {
            return;
        }
        let size = D2D_SIZE_F {
            width: 8.0,
            height: 8.0,
        };
        let oldest = {
            let icon = Arc::from(SVG);
            cache.document(&icon, size).unwrap();
            Arc::downgrade(&icon)
        };
        for _ in 1..DOCUMENT_LIMIT {
            cache.document(&Arc::from(SVG), size).unwrap();
        }
        assert!(oldest.upgrade().is_some());
        cache.document(&Arc::from(SVG), size).unwrap();
        assert_eq!(cache.documents.len(), DOCUMENT_LIMIT);
        assert!(oldest.upgrade().is_none());
    }

    #[test]
    fn cached_svg_respects_transform_opacity_size_and_context() {
        let _sta = crate::pane::test_support::apartment();
        let device = crate::pane::native_graphics::GpuDevice::new_warp().unwrap();
        let first = canvas::Offscreen::new(&device, 48, 32).unwrap();
        let second = canvas::Offscreen::new(&device, 48, 32).unwrap();
        let cache = RefCell::new(canvas::FrameCache::default());
        let icon = Arc::from(SVG);
        let draw = |surface: &canvas::Offscreen, size: f32, opacity: f32| {
            canvas::draw_cached(&surface.target, 1.0, &cache, |pass| {
                pass.clear(c::ColorF::new(0.0, 0.0, 0.0, 0.0));
                let slot = c::Rect::from_xywh(5.0, 4.0, size, size);
                assert!(!pass.draw_svg_bytes(&Arc::from([]), &slot, opacity));
                let drawn = {
                    let _shift = pass.translated(8.0, 4.0);
                    pass.draw_svg_bytes(&icon, &slot, opacity)
                };
                let brush = super::super::canvas_result(pass.create_solid_brush(c::ColorF::WHITE))?;
                pass.fill_rect(&c::Rect::from_xywh(0.0, 0.0, 2.0, 2.0), &brush);
                Ok(drawn)
            })
            .unwrap()
        };
        if first.target.cast::<ID2D1DeviceContext5>().is_err() {
            assert!(!draw(&first, 8.0, 1.0));
            return;
        }
        assert!(draw(&first, 8.0, 1.0));
        let cached = || {
            cache
                .borrow()
                .svg
                .as_ref()
                .unwrap()
                .documents
                .back()
                .unwrap()
                .svg
                .clone()
        };
        let document = cached();
        let pixels = first.pixels().unwrap();
        let offset = (12 * 48 + 17) * 4;
        assert_eq!(&pixels[offset..offset + 4], &[0, 0, 255, 255]);
        assert_eq!(&pixels[..4], &[255; 4]);
        assert!(draw(&first, 8.0, 0.5));
        assert_eq!(cached(), document);
        assert!(first.pixels().unwrap()[offset + 3].abs_diff(128) <= 1);
        assert!(draw(&first, 12.0, 1.0));
        assert_ne!(cached(), document);
        assert!(draw(&second, 8.0, 1.0));
        assert_ne!(cached(), document);
        assert_eq!(cache.borrow().svg.as_ref().unwrap().documents.len(), 1);
        assert!(second.pixels().unwrap() == pixels);
    }
}
