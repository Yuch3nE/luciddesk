use super::*;
use crate::canvas;
use luciddesk_window::composition::GpuDevice;
use std::cell::RefCell;

fn frame(
    surface: &canvas::Offscreen,
    cache: Option<&RefCell<FrameCache>>,
    format: &c::TextFormat,
    scale: f32,
    phase: u16,
) {
    let paint = |pass: &mut canvas::DrawPass<'_>| {
        pass.clear(c::ColorF::new(0.0, 0.0, 0.0, 0.0));
        for index in 0..16 {
            let brush = pass.cached_solid_brush(c::ColorF::new(
                f32::from(phase % 10) / 10.0,
                f32::from(index) / 16.0,
                0.7,
                0.8,
            ))?;
            let rect = c::Rect::from_xywh(
                f32::from(index % 8 * 30 + phase % 3),
                f32::from(index / 8 * 30),
                28.0,
                28.0,
            );
            pass.fill_rect(&rect, &*brush);
            pass.clipped_icon("\u{e712}", format, &rect, &brush);
        }
        Ok(())
    };
    match cache {
        Some(cache) => canvas::draw_cached(&surface.target, scale, cache, paint),
        None => canvas::draw(&surface.target, scale, paint),
    }
    .unwrap();
}

#[test]
fn large_high_dpi_shadows_stay_bounded_without_rebaking_hot_layouts() {
    let _sta = luciddesk_window::composition::ComApartment::enter();
    let device = GpuDevice::new_warp().unwrap();
    let surface = canvas::Offscreen::new(&device, 640, 192).unwrap();
    let format = c::TextFormat::new("Segoe UI", 60.0).unwrap();
    let layouts: Vec<_> = (0..32)
        .map(|i| {
            c::TextLayout::new(&format!("Large text shadow {i:02}"), &format, 880.0, 120.0).unwrap()
        })
        .collect();
    let cache = RefCell::new(FrameCache::default());
    let paint = |pass: &mut canvas::DrawPass<'_>| {
        pass.clear(c::ColorF::default());
        pass.set_text_shadow(true, 0.6, luciddesk_core::TextShadowStyle::Windows);
        for layout in &layouts {
            pass.shadow_layout(layout, 4.0, 4.0);
        }
        Ok(())
    };
    canvas::draw_cached(&surface.target, 2.0, &cache, paint).unwrap();
    let bakes = cache.borrow().shadow_bakes;
    assert!(bakes > 0 && bakes < layouts.len());
    assert!(cache.borrow().shadow_bytes <= SHADOW_BYTES);
    assert_eq!(cache.borrow().shadows.len(), bakes);
    let pixels = surface.pixels().unwrap();
    canvas::draw_cached(&surface.target, 2.0, &cache, paint).unwrap();
    assert_eq!(cache.borrow().shadow_bakes, bakes);
    assert_eq!(pixels, surface.pixels().unwrap());
    for _ in 0..=STALE_SHADOW_FRAMES {
        canvas::draw_cached(&surface.target, 2.0, &cache, |_| Ok(())).unwrap();
    }
    assert!(cache.borrow().shadows.is_empty());
    assert_eq!(cache.borrow().shadow_bytes, 0);
    canvas::draw_cached(&surface.target, 2.0, &cache, paint).unwrap();
    assert!(cache.borrow().shadow_bytes > 0);
    cache.borrow_mut().clear_text();
    assert_eq!(cache.borrow().shadow_bytes, 0);
}

#[test]
fn cached_frames_match_pixels_and_reuse_objects_across_animation() {
    let _sta = luciddesk_window::composition::ComApartment::enter();
    let device = GpuDevice::new_warp().unwrap();
    let surface = canvas::Offscreen::new(&device, 480, 120).unwrap();
    let format = c::TextFormat::new("Segoe Fluent Icons", 16.0).unwrap();
    let cache = RefCell::new(FrameCache::default());
    for (iteration, scale) in [1.0, 1.25, 1.5, 2.0].into_iter().enumerate() {
        for phase in 0..12 {
            frame(&surface, None, &format, scale, phase);
            let expected = surface.pixels().unwrap();
            frame(&surface, Some(&cache), &format, scale, phase);
            assert_eq!(expected, surface.pixels().unwrap());
            assert!(cache.borrow().creations.0 <= BRUSH_LIMIT);
            assert_eq!(cache.borrow().creations.1, iteration + 1);
        }
    }
    assert_eq!(cache.borrow().creations, (BRUSH_LIMIT, 4));
    let weak = Rc::downgrade(&cache.borrow().brushes[0].1);
    let other = canvas::Offscreen::new(&device, 480, 120).unwrap();
    frame(&other, Some(&cache), &format, 2.0, 0);
    assert!(
        weak.upgrade().is_none(),
        "old-context brushes must be released"
    );
    assert_eq!(cache.borrow().creations, (BRUSH_LIMIT + 16, 5));
    let weak = Rc::downgrade(&cache.borrow().brushes[0].1);
    drop(cache);
    assert!(
        weak.upgrade().is_none(),
        "renderer destruction releases cached brushes"
    );
}

#[test]
fn rounded_clip_follows_shape_scale_and_context() {
    let _sta = luciddesk_window::composition::ComApartment::enter();
    let device = GpuDevice::new_warp().unwrap();
    let surface = canvas::Offscreen::new(&device, 80, 50).unwrap();
    let other = canvas::Offscreen::new(&device, 80, 50).unwrap();
    let cache = RefCell::new(FrameCache::default());
    let draw = |surface: &canvas::Offscreen, scale: f32, radius: f32| {
        canvas::draw_cached(&surface.target, scale, &cache, |pass| {
            let shape = c::RoundedRect {
                rect: c::Rect::from_xywh(0.0, 0.0, 60.0, 34.0),
                radius_x: radius,
                radius_y: radius,
            };
            let _layer = pass.rounded_clip_layer(&shape).unwrap();
            Ok(())
        })
        .unwrap();
        cache.borrow().rounded_clip.as_ref().unwrap().1.clone()
    };
    let initial = draw(&surface, 1.0, 6.0);
    assert_eq!(draw(&surface, 1.0, 6.0), initial);
    let larger = draw(&surface, 1.0, 9.0);
    assert_ne!(larger, initial);
    let scaled = draw(&surface, 1.25, 9.0);
    assert_ne!(scaled, larger);
    assert_ne!(draw(&other, 1.25, 9.0), scaled);
}

#[test]
fn caches_are_bounded_and_icon_keys_include_format_and_bounds() {
    let _sta = luciddesk_window::composition::ComApartment::enter();
    let device = GpuDevice::new_warp().unwrap();
    let surface = canvas::Offscreen::new(&device, 4, 4).unwrap();
    let format = c::TextFormat::new("Segoe Fluent Icons", 16.0).unwrap();
    let other = c::TextFormat::new("Segoe MDL2 Assets", 20.0).unwrap();
    let cache = RefCell::new(FrameCache::default());
    canvas::draw_cached(&surface.target, 1.0, &cache, |pass| {
        let first = pass.cached_solid_brush(c::ColorF::new(1.0, 0.0, 0.0, 1.0))?;
        for _ in 0..100 {
            let same = pass.cached_solid_brush(c::ColorF::new(1.0, 0.0, 0.0, 1.0))?;
            assert!(Rc::ptr_eq(&first, &same));
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(cache.borrow().brushes.len(), 1);
    assert_eq!(cache.borrow().creations.0, 1);
    canvas::draw_cached(&surface.target, 1.0, &cache, |pass| {
        let pinned = pass.cached_solid_brush(c::ColorF::new(1.0, 0.0, 0.0, 1.0))?;
        for index in 1u16..=100 {
            pass.cached_solid_brush(c::ColorF::new(f32::from(index) / 100.0, 0.5, 0.25, 1.0))?;
        }
        assert!(
            cache
                .borrow()
                .brushes
                .iter()
                .any(|(color, brush)| Rc::ptr_eq(brush, &pinned)
                    && *color == c::ColorF::new(1.0, 0.0, 0.0, 1.0))
                || Rc::strong_count(&pinned) == 1,
            "a brush still borrowed in the current pass must never be recolored"
        );
        drop(pinned);
        Ok(())
    })
    .unwrap();
    let mut cache = cache.borrow_mut();
    assert_eq!(cache.brushes.len(), BRUSH_LIMIT);
    assert_eq!(cache.creations.0, BRUSH_LIMIT);
    for width in 1u16..=100 {
        cache
            .icon("\u{e712}", &format, (f32::from(width), 28.0))
            .unwrap();
    }
    assert_eq!(cache.icons.len(), ICON_LIMIT);
    let before = cache.creations;
    cache.icon("\u{e712}", &format, (100.0, 28.0)).unwrap();
    assert_eq!(cache.creations, before);
    cache.icon("\u{e712}", &other, (100.0, 28.0)).unwrap();
    cache.icon("\u{e711}", &format, (100.0, 28.0)).unwrap();
    cache.icon("\u{e712}", &format, (100.0, 29.0)).unwrap();
    assert_eq!(cache.creations.1, before.1 + 3);
    cache.begin(&surface.target, 1.5);
    assert!(cache.icons.is_empty());
}

#[test]
fn cached_row_text_matches_draw_text_at_fractional_dpi() {
    let _sta = luciddesk_window::composition::ComApartment::enter();
    let device = GpuDevice::new_warp().unwrap();
    let surface = canvas::Offscreen::new(&device, 360, 150).unwrap();
    let cache = RefCell::new(FrameCache::default());
    for alignment in [c::TextAlignment::Leading, c::TextAlignment::Trailing] {
        let format = c::TextFormat::new("Segoe UI", 12.0)
            .unwrap()
            .with_alignment(alignment)
            .with_paragraph_alignment(c::ParagraphAlignment::Center)
            .with_word_wrapping(c::WordWrapping::NoWrap);
        canvas::ellipsis(
            &format,
            canvas::FontFallback {
                family: "Segoe UI",
                revision: 0,
            },
        )
        .unwrap();
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let draw = |cached| {
                canvas::draw_cached(&surface.target, scale, &cache, |pass| {
                    pass.clear(c::ColorF::new(0.0, 0.0, 0.0, 0.0));
                    let ink = pass.cached_solid_brush(c::ColorF::new(1.0, 1.0, 1.0, 1.0))?;
                    for (row, text) in [
                        "A long document name · 项目资料",
                        "مرحبا · Project",
                        "12.5 MB",
                    ]
                    .iter()
                    .enumerate()
                    {
                        let bounds = c::Rect::from_xywh(
                            3.5,
                            f32::from(u16::try_from(row).unwrap()) * 23.0 + 2.5,
                            101.25,
                            22.0,
                        );
                        if cached {
                            pass.clipped_cached_text(text, &format, &bounds, &ink);
                        } else {
                            pass.clipped_text(text, &format, &bounds, &ink);
                        }
                    }
                    Ok(())
                })
                .unwrap();
                surface.pixels().unwrap()
            };
            let original = draw(false);
            assert!(original.iter().any(|&channel| channel != 0));
            assert_eq!(
                draw(true),
                original,
                "alignment={alignment:?}, scale={scale}"
            );
            assert_eq!(draw(true), original);
        }
    }
}

#[test]
fn text_cache_keys_content_format_and_bounds_and_releases_on_scale_change() {
    let _sta = luciddesk_window::composition::ComApartment::enter();
    let device = GpuDevice::new_warp().unwrap();
    let surface = canvas::Offscreen::new(&device, 4, 4).unwrap();
    let mut cache = FrameCache::default();
    cache.begin(&surface.target, 1.0);
    let format = c::TextFormat::new("Segoe UI", 12.0).unwrap();
    let other = c::TextFormat::new("Segoe UI", 14.0).unwrap();
    let title = cache.color_text("📁 Title", &format, (80.0, 28.0)).unwrap();
    assert!(Rc::ptr_eq(
        &title,
        &cache.color_text("📁 Title", &format, (80.0, 28.0)).unwrap()
    ));
    assert!(!Rc::ptr_eq(
        &title,
        &cache.color_text("📁 Title", &other, (80.0, 28.0)).unwrap()
    ));
    assert!(!Rc::ptr_eq(
        &title,
        &cache
            .color_text("📁 Titles", &format, (80.0, 28.0))
            .unwrap()
    ));
    assert!(!Rc::ptr_eq(
        &title,
        &cache.color_text("📁 Title", &format, (81.0, 28.0)).unwrap()
    ));
    // Fill to exact capacity (4 entries above + TEXT_LIMIT - 4), touch the hot
    // title, then overflow by one to verify LRU keeps the hot entry alive.
    for width in 1..=u16::try_from(TEXT_LIMIT - 4).unwrap() {
        cache
            .text_layout("row", &format, (f32::from(width), 24.0), false)
            .unwrap();
    }
    assert_eq!(cache.text.len(), TEXT_LIMIT);
    assert!(Rc::ptr_eq(
        &title,
        &cache.color_text("📁 Title", &format, (80.0, 28.0)).unwrap()
    ));
    cache
        .text_layout(
            "row",
            &format,
            (f32::from(u16::try_from(TEXT_LIMIT + 1).unwrap()), 24.0),
            false,
        )
        .unwrap();
    assert_eq!(cache.text.len(), TEXT_LIMIT);
    assert!(Rc::ptr_eq(
        &title,
        &cache.color_text("📁 Title", &format, (80.0, 28.0)).unwrap()
    ));
    // Advancing past STALE_TEXT_FRAMES prunes idle resize entries while keeping active ones.
    for _ in 0..=STALE_TEXT_FRAMES {
        cache.begin(&surface.target, 1.0);
        assert!(Rc::ptr_eq(
            &title,
            &cache.color_text("📁 Title", &format, (80.0, 28.0)).unwrap()
        ));
    }
    assert_eq!(cache.text.len(), 1);
    cache.begin(&surface.target, 1.25);
    assert!(cache.text.is_empty());
    assert_eq!(Rc::strong_count(&title), 1);
}

#[test]
fn tabular_figures_equalize_digit_widths() {
    let _sta = luciddesk_window::composition::ComApartment::enter();
    let device = GpuDevice::new_warp().unwrap();
    let surface = canvas::Offscreen::new(&device, 4, 4).unwrap();
    let mut cache = FrameCache::default();
    cache.begin(&surface.target, 1.0);
    let format = c::TextFormat::new("Segoe UI", 12.0).unwrap();
    let narrow = cache
        .text_layout("1111", &format, (200.0, 24.0), true)
        .unwrap();
    let wide = cache
        .text_layout("8888", &format, (200.0, 24.0), true)
        .unwrap();
    let w1 = narrow.metrics().width_including_trailing_whitespace;
    let w8 = wide.metrics().width_including_trailing_whitespace;
    assert!(
        (w1 - w8).abs() < 0.25,
        "tabular figures must give equal width to digits (1111={w1}, 8888={w8})"
    );
}

#[test]
fn reused_elevation_gradient_renders_each_border_with_its_own_bounds() {
    use crate::control_style::{ElevationKind, Palette};

    let _sta = luciddesk_window::composition::ComApartment::enter();
    let device = GpuDevice::new_warp().unwrap();
    let surface = canvas::Offscreen::new(&device, 220, 170).unwrap();
    let cache = RefCell::new(FrameCache::default());
    let stops = Palette::for_theme(false).elevation_gradient(ElevationKind::Control, 0.0, 0.0);
    let draw = |stable| {
        canvas::draw_cached(&surface.target, 1.25, &cache, |pass| {
            pass.clear(c::ColorF::new(1.0, 1.0, 1.0, 1.0));
            for (left, top, width, height) in [(10.0, 10.0, 85.0, 25.0), (55.0, 45.0, 115.0, 65.0)]
            {
                let shape = c::RoundedRect {
                    rect: c::Rect::from_xywh(left, top, width, height),
                    radius_x: 5.0,
                    radius_y: 5.0,
                };
                pass.draw_elevation_border(&shape, stops, stable, 1.0);
            }
            Ok(())
        })
        .unwrap();
        surface.pixels().unwrap()
    };
    let original = draw(false);
    assert!(original.iter().any(|&channel| channel < 255));
    assert_eq!(draw(true), original);
    let gradient = cache.borrow().gradients[0].1.clone();
    assert_eq!(draw(true), original);
    assert_eq!(cache.borrow().gradients.len(), 1);
    assert_eq!(cache.borrow().gradients[0].1, gradient);
}

#[test]
fn drawing_with_a_borrowed_cache_returns_an_error_before_begin_draw() {
    let _sta = luciddesk_window::composition::ComApartment::enter();
    let device = GpuDevice::new_warp().unwrap();
    let surface = canvas::Offscreen::new(&device, 32, 32).unwrap();
    let cache = RefCell::new(FrameCache::default());
    let held = cache.borrow();
    assert!(canvas::draw_cached(&surface.target, 1.0, &cache, |_| Ok(())).is_err());
    drop(held);
    canvas::draw_cached(&surface.target, 1.0, &cache, |_| Ok(())).unwrap();
}
