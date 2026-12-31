use super::*;
use crate::pane::native_graphics::GpuDevice;
use windows::Win32::Graphics::Direct2D::ID2D1Image;

#[test]
fn windows_text_failure_preserves_the_directwrite_error() {
    let native = c::TextFormat::new("Segoe UI", -1.0).err().unwrap();
    let error = glyph_format("Segoe UI", -1.0, c::TextAlignment::Center)
        .err()
        .unwrap();
    assert_eq!(error.code(), native.code());
}

#[test]
fn shadow_alpha_scale_suppresses_bleed_through_dim_icons() {
    assert!((shadow_alpha_scale(1.0) - 1.0).abs() < 1e-6);
    assert!(shadow_alpha_scale(0.85) > 0.5 && shadow_alpha_scale(0.85) < 0.75);
    assert!(shadow_alpha_scale(0.48) < 0.10);
    assert!(shadow_alpha_scale(0.36) < 0.02);
    assert_eq!(shadow_alpha_scale(0.25), 0.0);
}

#[test]
fn shadow_styles_are_unified_across_modes_and_weaker_for_dark_ink() {
    use luciddesk_core::TextShadowStyle;
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let format = c::TextFormat::new("Segoe UI", 14.0).unwrap();
    let layout = c::TextLayout::new("Design resources", &format, 180.0, 30.0).unwrap();
    for scale in [1.0, 1.5, 2.0] {
        let width = (200.0 * scale) as u32;
        let height = (48.0 * scale) as u32;
        let surface = Offscreen::new(&device, width, height).unwrap();
        let render = |light_text: bool, ink: f32, local: Option<f32>, style: TextShadowStyle| {
            draw(&surface.target, scale, |frame| {
                frame.clear(c::ColorF::default());
                frame.set_text_shadow(light_text, 0.6, style);
                frame.select_text_shadow(ink, local);
                frame.shadow_layout(&layout, 10.0, 8.0);
                Ok(())
            })
            .unwrap();
            surface
                .pixels()
                .unwrap()
                .into_iter()
                .skip(3)
                .step_by(4)
                .collect::<Vec<_>>()
        };
        let sum = |a: &[u8]| a.iter().map(|&v| u64::from(v)).sum::<u64>();
        let centroid_y = |a: &[u8]| {
            let (mut sy, mut sw) = (0.0_f64, 0.0_f64);
            for (i, &v) in a.iter().enumerate() {
                let y = (i / width as usize) as f64;
                sy += y * f64::from(v);
                sw += f64::from(v);
            }
            sy / sw
        };
        for style in [TextShadowStyle::Windows, TextShadowStyle::Soft] {
            // Fixed (On) and local (Auto) at equal opacity render identically.
            let fixed = render(true, 1.0, None, style);
            let local = render(true, 1.0, Some(0.6), style);
            assert_eq!(fixed, local, "style={style:?} scale={scale}");
            assert_eq!(sum(&render(true, 1.0, Some(0.0), style)), 0);
            // The adaptive sample may still be held during a polarity flip.
            assert_eq!(sum(&render(true, 0.0, Some(0.6), style)), 0);
            assert_eq!(sum(&render(true, 0.5, Some(0.6), style)), 0);
            assert_eq!(render(false, 1.0, Some(0.6), style), fixed);
            // Manual mode still draws a softer white shadow.
            let dark_ink = render(true, 0.0, None, style);
            assert!(sum(&dark_ink) > 0);
            assert!(sum(&dark_ink) * 2 < sum(&fixed), "dark ink shadow too strong: style={style:?} scale={scale}");
        }
        // Windows drop shadow sits noticeably lower than the Soft halo.
        let win = render(true, 1.0, None, TextShadowStyle::Windows);
        let soft = render(true, 1.0, None, TextShadowStyle::Soft);
        assert_ne!(win, soft);
        assert!(centroid_y(&win) > centroid_y(&soft), "Windows shadow should drop lower at scale {scale}");
    }
}

#[test]
fn cached_gpu_shadow_bitmap_reuses_bake_and_matches_direct_taps() {
    use luciddesk_core::TextShadowStyle;
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let format = c::TextFormat::new("Segoe UI", 14.0).unwrap();
    let layout = c::TextLayout::new("Design resources", &format, 180.0, 30.0).unwrap();

    for scale in [1.0_f32, 1.5, 2.0] {
        let width = (200.0 * scale) as u32;
        let height = (48.0 * scale) as u32;
        let surface = Offscreen::new(&device, width, height).unwrap();
        let cache = std::cell::RefCell::new(FrameCache::default());

        for style in [TextShadowStyle::Windows, TextShadowStyle::Soft] {
            draw(&surface.target, scale, |frame| {
                frame.clear(c::ColorF::default());
                frame.set_text_shadow(true, 0.6, style);
                frame.shadow_layout(&layout, 10.0, 8.0);
                Ok(())
            })
            .unwrap();
            let direct = surface.pixels().unwrap();

            let bakes_before = cache.borrow().shadow_bakes;
            let mut cached_pixels = Vec::new();
            for _ in 0..3 {
                draw_cached(&surface.target, scale, &cache, |frame| {
                    frame.clear(c::ColorF::default());
                    frame.set_text_shadow(true, 0.6, style);
                    frame.shadow_layout(&layout, 10.0, 8.0);
                    Ok(())
                })
                .unwrap();
                cached_pixels = surface.pixels().unwrap();
            }
            assert_eq!(
                cache.borrow().shadow_bakes,
                bakes_before + 1,
                "shadow bitmap must be baked once and reused across frames (style={style:?} scale={scale})"
            );
            assert_eq!(direct.len(), cached_pixels.len());
            let max_diff = direct
                .iter()
                .zip(&cached_pixels)
                .map(|(&a, &b)| a.abs_diff(b))
                .max()
                .unwrap_or(0);
            assert!(
                max_diff <= 4,
                "cached shadow bitmap diverged from direct taps: max_diff={max_diff} style={style:?} scale={scale}"
            );
        }
    }
}

#[test]
fn shadow_cache_tracks_layout_size_and_fractional_pixel_origin() {
    use luciddesk_core::TextShadowStyle;
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let surface = Offscreen::new(&device, 520, 120).unwrap();
    let format = label_format(
        "Segoe UI", 14.0, 400, c::TextAlignment::Leading, c::WordWrapping::NoWrap, None,
    )
    .unwrap();
    let layout =
        c::TextLayout::new("Design resources and archived files", &format, 64.0, 30.0).unwrap();
    for scale in [1.0, 1.25, 1.5, 1.75] {
        for style in [TextShadowStyle::Windows, TextShadowStyle::Soft] {
            let cache = std::cell::RefCell::new(FrameCache::default());
            for (width, height, x, y, dy) in [
                (64.0, 30.0, 8.0, 8.0, 0.0),
                (240.0, 30.0, 8.0, 8.0, 0.0),
                (240.0, 40.0, 8.0, 8.0, 0.0),
                (240.0, 30.0, 10.0, 8.0, 0.0),
                (240.0, 30.0, 10.0, 10.0, 0.0),
                (240.0, 30.0, 10.0, 9.0, 0.0),
                (240.0, 30.0, 8.0, 8.0, 1.0),
                (64.0, 30.0, 12.0, 8.0, 0.0),
            ] {
                layout.set_max_size(width, height);
                let paint = |frame: &mut DrawPass| {
                    frame.clear(c::ColorF::default());
                    frame.set_text_shadow(true, 0.6, style);
                    let _shift = frame.translated(0.0, dy);
                    frame.shadow_layout(&layout, x, y);
                    Ok(())
                };
                draw(&surface.target, scale, paint).unwrap();
                let direct = surface.pixels().unwrap();
                draw_cached(&surface.target, scale, &cache, paint).unwrap();
                let cached = surface.pixels().unwrap();
                let diff = direct
                    .iter()
                    .zip(cached)
                    .map(|(a, b)| a.abs_diff(b))
                    .max()
                    .unwrap();
                assert!(
                    diff <= 4,
                    "diff={diff} style={style:?} scale={scale} size={width}x{height} x={x} y={y} dy={dy}"
                );
            }
            // Only the three distinct sizes should produce bitmaps.
            assert_eq!(cache.borrow().shadow_bakes, 3, "scale={scale}");
        }
    }
}

#[test]
fn clipped_window_border_keeps_coverage_at_the_round_outline() {
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let color = [1.0; 4];
    let gradient = ElevationGradient {
        top: color,
        mid: color,
        bottom: color,
        stop: 0.5,
    };
    let outline = c::RoundedRect {
        rect: c::Rect::from_xywh(0.0, 0.0, 64.0, 48.0),
        radius_x: 8.0,
        radius_y: 8.0,
    };
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let width = (64.0 * scale) as usize;
        let surface = Offscreen::new(&device, width as u32, (48.0 * scale) as u32).unwrap();
        let paint = |clipped| {
            draw(&surface.target, scale, |frame| {
                frame.clear(c::ColorF::default());
                if clipped {
                    frame.draw_clipped_elevation_border(&outline, gradient, 1.0 / scale);
                } else {
                    frame.draw_elevation_border(&outline, gradient, true, 1.0 / scale);
                }
                Ok(())
            })
            .unwrap();
            surface.pixels().unwrap()
        };
        let inset = paint(false);
        let clipped = paint(true);
        let alpha = |pixels: &[u8], x, y| pixels[(y * width + x) * 4 + 3];
        let radius = 8.0 * scale;
        let mut samples = 0;
        for y in 0..radius.ceil() as usize {
            for x in 0..radius.ceil() as usize {
                let distance = (radius - x as f32 - 0.5).hypot(radius - y as f32 - 0.5) - radius;
                if distance.abs() <= 0.15 {
                    assert!(alpha(&inset, x, y) < 220);
                    assert!(alpha(&clipped, x, y) >= 240);
                    samples += 1;
                }
            }
        }
        assert!(samples > 0, "missing samples at scale {scale}");
        assert_eq!(alpha(&clipped, width / 2, 0), 255);
        assert_eq!(alpha(&clipped, width / 2, 1), 0);
    }
}

#[test]
fn rounded_clip_layer_clips_interior_content_with_antialiased_corners() {
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let surface = Offscreen::new(&device, 64, 48).unwrap();
    let outline = c::RoundedRect {
        rect: c::Rect::from_xywh(0.0, 0.0, 64.0, 48.0),
        radius_x: 12.0,
        radius_y: 12.0,
    };
    draw(&surface.target, 1.0, |frame| {
        frame.clear(c::ColorF::default());
        let fill = frame.create_solid_brush(c::ColorF::new(1.0, 1.0, 1.0, 1.0))?;
        let _clip = frame
            .rounded_clip_layer(&outline)
            .expect("rounded clip layer");
        frame.fill_rect(&outline.rect, &fill);
        Ok(())
    })
    .unwrap();
    let pixels = surface.pixels().unwrap();
    let alpha = |x: usize, y: usize| pixels[(y * 64 + x) * 4 + 3];
    assert_eq!(alpha(0, 0), 0);
    assert_eq!(alpha(63, 0), 0);
    assert_eq!(alpha(0, 47), 0);
    assert_eq!(alpha(63, 47), 0);
    assert_eq!(alpha(32, 24), 255);
    assert!(
        (1..255).contains(&alpha(3, 3)),
        "expected anti-aliased corner pixel, got {}",
        alpha(3, 3)
    );
}

#[test]
fn title_folder_emoji_and_latin_text_have_aligned_visual_centers() {
    use windows::Win32::Graphics::DirectWrite::DWRITE_HIT_TEST_METRICS;
    let device = GpuDevice::new_warp().unwrap();
    for family in ["Segoe UI", "Microsoft YaHei UI"] {
        for scale in [1.0, 1.5, 2.0] {
            let format = c::TextFormat::new(family, 14.0)
                .unwrap()
                .with_paragraph_alignment(c::ParagraphAlignment::Center)
                .with_word_wrapping(c::WordWrapping::NoWrap);
            apply_fallback(&format).unwrap();
            let layout = c::TextLayout::new("📁AI", &format, 100.0, 40.0).unwrap();
            let (mut caret_x, mut caret_y) = (0.0, 0.0);
            let mut hit = DWRITE_HIT_TEST_METRICS::default();
            unsafe {
                layout.raw().HitTestTextPosition(
                    2, false, &raw mut caret_x, &raw mut caret_y, &raw mut hit,
                ).unwrap();
            }
            let boundary = (caret_x * scale).round() as usize;
            let width = (100.0 * scale) as u32;
            let height = (40.0 * scale) as u32;
            let surface = Offscreen::new(&device, width, height).unwrap();
            draw(&surface.target, scale, |frame| {
                frame.clear(c::ColorF::default());
                let ink = frame.create_solid_brush(WHITE)?;
                let title = ColorLayout::new("📁AI", &layout, scale)?;
                frame.draw_color_layout(&title, 0.0, 0.0, &ink);
                Ok(())
            })
            .unwrap();
            let pixels = surface.pixels().unwrap();
            let center = |emoji: bool| {
                let rows: Vec<_> = (0..height as usize)
                    .filter(|y| {
                        pixels[*y * width as usize * 4..(*y + 1) * width as usize * 4]
                            .chunks_exact(4)
                            .enumerate()
                            .any(|(x, p)| {
                                p[3] > 100
                                    && if emoji {
                                        x < boundary
                                            && p[..3].iter().max().unwrap()
                                                - p[..3].iter().min().unwrap()
                                                > 40
                                    } else {
                                        x >= boundary && p[0] == p[1] && p[1] == p[2]
                                    }
                            })
                    })
                    .collect();
                (*rows.first().unwrap() + *rows.last().unwrap()) as f32 / 2.0
            };
            let (emoji, text) = (center(true), center(false));
            assert!(
                (emoji - text).abs() <= 1.0,
                "{family} scale={scale}: emoji center={emoji}, text center={text}"
            );
        }
    }
}

#[test]
fn text_uses_grayscale_on_both_opaque_and_transparent_surfaces() {
    let device = GpuDevice::new().unwrap();
    let target = Offscreen::new(&device, 220, 50).unwrap();
    let format = c::TextFormat::new(super::super::assets::UI_FONT, 17.0).unwrap();
    for alpha in [0.0, 1.0] {
        draw(&target.target, 1.0, |frame| {
            frame.clear(c::ColorF {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: alpha,
            });
            let ink = frame.create_solid_brush(WHITE)?;
            frame.clipped_text(
                "Grayscale ABC 123",
                &format,
                &bounds(4.0, 4.0, 216.0, 46.0),
                &ink,
            );
            Ok(())
        })
        .unwrap();
        let pixels = target.pixels().unwrap();
        assert!(pixels.chunks_exact(4).any(|p| p[0] > 0));
        assert!(
            pixels
                .chunks_exact(4)
                .all(|p| p[0] == p[1] && p[1] == p[2] && p[0] <= p[3])
        );
    }
}

fn bounds(left: f32, top: f32, right: f32, bottom: f32) -> c::Rect {
    c::Rect {
        left,
        top,
        right,
        bottom,
    }
}
const WHITE: c::ColorF = c::ColorF {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};

#[test]
fn fixed_drag_handle_layout_centers_in_a_wider_slot() {
    let device = GpuDevice::new_warp().unwrap();
    let layout = crate::pane::fonts::drag_handle_layout(20.0).unwrap();
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let size = (64.0 * scale) as u32;
        let surface = Offscreen::new(&device, size, size).unwrap();
        draw(&surface.target, scale, |frame| {
            frame.clear(c::ColorF::new(0.0, 0.0, 0.0, 0.0));
            let ink = frame.create_solid_brush(WHITE)?;
            frame.clipped_native_icon(&layout, &bounds(8., 12., 56., 52.), &ink)
        }).unwrap();
        let pixels = surface.pixels().unwrap();
        let (x, y) = crate::pane::test_support::ink_center(&pixels, size, 0..size, 0..size);
        let center = size as f32 * 0.5;
        assert!((x - center).abs() <= 0.5 && (y - center).abs() <= 0.5, "{scale}x: ({x}, {y})");
    }
}

#[test]
fn icon_ink_stays_centered_for_mdl2_and_fluent_at_multiple_scales() {
    let device = GpuDevice::new_warp().unwrap();
    use luciddesk_window::control_style as style;
    for family in [style::MDL2_ICON_FONT, super::super::fonts::icon_family(), style::ICON_FONT_FAMILY] {
        let embedded = family == style::ICON_FONT_FAMILY;
        let format = if embedded {
            super::super::fonts::icon_format(20.0).unwrap()
        } else {
            glyph_format(family, 20.0, c::TextAlignment::Center).unwrap()
        };
        let native = if embedded {
            format.clone()
        } else {
            c::TextFormat::new(family, 20.0)
                .unwrap()
                .with_alignment(c::TextAlignment::Center)
                .with_paragraph_alignment(c::ParagraphAlignment::Center)
                .with_word_wrapping(c::WordWrapping::NoWrap)
        };
        let cache = std::cell::RefCell::new(FrameCache::default());
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let size = (64.0 * scale) as u32;
            let surface = Offscreen::new(&device, size, size).unwrap();
            for &glyph in style::ICON_GLYPHS {
                if !embedded && glyph == style::DRAG_HANDLE_ICON { continue; }
                let glyph = luciddesk_window::icon_font::menu_glyph(family, glyph);
                let code = glyph.chars().next().unwrap() as u32;
                let paint = |format, cached| {
                    let render = |frame: &mut DrawPass<'_>| {
                        frame.clear(c::ColorF::new(0.0, 0.0, 0.0, 0.0));
                        let ink = frame.create_solid_brush(WHITE)?;
                        frame.clipped_icon(glyph, format, &bounds(8.0, 12.0, 56.0, 52.0), &ink);
                        Ok(())
                    };
                    if cached {
                        draw_cached(&surface.target, scale, &cache, render).unwrap();
                    } else {
                        draw(&surface.target, scale, render).unwrap();
                    }
                    surface.pixels().unwrap()
                };
                let pixels = paint(&format, true);
                assert_eq!(pixels, paint(&native, false), "{family} {glyph} scale={scale}");
                let (x, y) = crate::pane::test_support::ink_center(&pixels, size, 0..size, 0..size);
                let center = size as f32 * 0.5;
                assert!((x - center).abs() <= 0.5 && (y - center).abs() <= 0.5,
                    "{family} U+{code:X} scale={scale}: ({x}, {y})");
            }
        }
    }
}

#[test]
fn draw_reports_deferred_errors_and_recovers_on_the_next_frame() {
    let device = GpuDevice::new_warp().unwrap();
    let surface = Offscreen::new(&device, 4, 4).unwrap();
    let clear = || {
        draw(&surface.target, 1.0, |frame| {
            frame.clear(c::ColorF::default());
            Ok(())
        })
    };
    // Clear has no return value. A missing target is reported by EndDraw.
    unsafe { surface.target.SetTarget(None::<&ID2D1Image>) };
    assert!(clear().is_err());
    unsafe { surface.target.SetTarget(&surface.image) };
    clear().unwrap();
}

#[test]
fn failed_bitmap_upload_unwinds_clip_and_draw_before_next_frame() {
    let device = GpuDevice::new_warp().unwrap();
    let surface = Offscreen::new(&device, 64, 64).unwrap();
    let failed = draw(&surface.target, 1.0, |frame| {
        let _clip = frame.clip(&bounds(0.0, 0.0, 8.0, 8.0));
        frame.create_bitmap(&[0; 4], 4, 4)?;
        Ok(())
    });
    assert!(failed.is_err());
    draw(&surface.target, 1.0, |frame| {
        frame.clear(c::ColorF::default());
        let brush = frame.create_solid_brush(WHITE)?;
        frame.fill_rect(&bounds(0.0, 0.0, 64.0, 64.0), &brush);
        Ok(())
    })
    .unwrap();
    assert!(
        surface
            .pixels()
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [255; 4])
    );
}

#[test]
fn text_remains_inside_its_bounds_at_multiple_dpi() {
    let device = GpuDevice::new_warp().unwrap();
    let format = c::TextFormat::new("Microsoft YaHei UI", 24.0).unwrap();
    let format = format.with_word_wrapping(c::WordWrapping::NoWrap);
    for (scale, edge) in [(1.0, 32usize), (1.5, 48), (2.0, 64)] {
        let surface = Offscreen::new(&device, 192, 128).unwrap();
        draw(&surface.target, scale, |frame| {
            frame.clear(c::ColorF::default());
            let brush = frame.create_solid_brush(WHITE)?;
            frame.clipped_text(
                "中文名称 ABCDEFG",
                &format,
                &bounds(0.0, 0.0, 32.0, 32.0),
                &brush,
            );
            Ok(())
        })
        .unwrap();
        let pixels = surface.pixels().unwrap();
        assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            if index % 192 >= edge || index / 192 >= edge {
                assert_eq!(pixel[3], 0, "text escaped the clipping rectangle");
            }
        }
    }
}

#[test]
fn primitive_fade_matches_layer_alpha_and_restores_the_brush() {
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let surface = Offscreen::new(&device, 96, 64).unwrap();
    let render = |layered| {
        draw(&surface.target, 1.25, |pass| {
            pass.clear(c::ColorF::new(0.0, 0.0, 0.0, 0.0));
            let ink = pass.create_solid_brush(c::ColorF::new(0.25, 0.5, 1.0, 0.5))?;
            let shape = c::RoundedRect {
                rect: c::Rect::from_xywh(8.0, 8.0, 24.0, 24.0),
                radius_x: 6.0,
                radius_y: 6.0,
            };
            if layered {
                let _fade = pass.opacity_layer(&shape.rect, 0.5);
                pass.fill_rounded_rect(&shape, &ink);
            } else {
                pass.fill_highlight(&shape, &ink, 0.5);
            }
            pass.fill_rect(&c::Rect::from_xywh(40.0, 8.0, 24.0, 24.0), &ink);
            Ok(())
        })
        .unwrap();
        surface.pixels().unwrap()
    };
    let old = render(true);
    let new = render(false);
    let center = |x: usize| (25 * 96 + x) * 4 + 3;
    assert_eq!(new[center(25)], 64);
    assert_eq!(new[center(60)], 128);
    assert!(new.iter().zip(old).all(|(a, b)| a.abs_diff(b) <= 1));
}

#[test]
fn rounded_bitmap_brush_preserves_the_preview_mapping() {
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let surface = Offscreen::new(&device, 96, 80).unwrap();
    let pixels: Vec<u8> = (0..12)
        .flat_map(|y| (0..16).flat_map(move |x| [x * 12, y * 16, 96, 255]))
        .collect();
    let shape = c::RoundedRect {
        rect: c::Rect::from_xywh(8.0, 8.0, 48.0, 36.0),
        radius_x: 8.0,
        radius_y: 8.0,
    };
    let render = |rounded| {
        draw(&surface.target, 1.25, |pass| {
            pass.clear(c::ColorF::default());
            if rounded {
                let brush = pass.bitmap_brush(&pixels, 16, 12)?;
                pass.fill_bitmap_rounded_rect(&shape, &brush);
            } else {
                let bitmap = pass.create_bitmap(&pixels, 16, 12)?;
                pass.draw_bitmap(&bitmap, &shape.rect, 1.0);
            }
            Ok(())
        })
        .unwrap();
        surface.pixels().unwrap()
    };
    let original = render(false);
    let rounded = render(true);
    assert_eq!(rounded[(10 * 96 + 10) * 4 + 3], 0);
    for y in 20_usize..45 {
        let interior = (y * 96 + 20) * 4..(y * 96 + 60) * 4;
        assert!(
            rounded[interior.clone()]
                .iter()
                .zip(&original[interior])
                .all(|(a, b)| a.abs_diff(*b) <= 1)
        );
    }
}
