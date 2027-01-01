use super::*;
use crate::pane::native_graphics::GpuDevice;
use windows::canvas as c;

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
        })
        .unwrap();
        let pixels = surface.pixels().unwrap();
        let (x, y) = crate::pane::test_support::ink_center(&pixels, size, 0..size, 0..size);
        let center = size as f32 * 0.5;
        assert!(
            (x - center).abs() <= 0.5 && (y - center).abs() <= 0.5,
            "{scale}x: ({x}, {y})"
        );
    }
}

#[test]
fn icon_ink_stays_centered_for_mdl2_and_fluent_at_multiple_scales() {
    let device = GpuDevice::new_warp().unwrap();
    use luciddesk_ui::control_style as style;
    for family in [
        style::MDL2_ICON_FONT,
        super::super::fonts::icon_family(),
        style::ICON_FONT_FAMILY,
    ] {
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
                if !embedded && glyph == style::DRAG_HANDLE_ICON {
                    continue;
                }
                let glyph = luciddesk_ui::icon_font::menu_glyph(family, glyph);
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
                assert_eq!(
                    pixels,
                    paint(&native, false),
                    "{family} {glyph} scale={scale}"
                );
                let (x, y) = crate::pane::test_support::ink_center(&pixels, size, 0..size, 0..size);
                let center = size as f32 * 0.5;
                assert!(
                    (x - center).abs() <= 0.5 && (y - center).abs() <= 0.5,
                    "{family} U+{code:X} scale={scale}: ({x}, {y})"
                );
            }
        }
    }
}

#[test]
fn application_teardown_clears_font_fallback_without_detaching_live_formats() {
    use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat1;
    use windows::core::Interface;
    let _sta = crate::pane::test_support::apartment();
    let format = c::TextFormat::new("Segoe UI", 14.).unwrap();
    apply_fallback(&format).unwrap();
    let native: IDWriteTextFormat1 = format.raw().cast().unwrap();
    let before = unsafe { native.GetFontFallback() }.unwrap();
    apply_fallback(&format).unwrap();
    assert_eq!(before, unsafe { native.GetFontFallback() }.unwrap());
    drop(crate::pane::native_graphics::GraphicsLifetime);
    assert_eq!(before, unsafe { native.GetFontFallback() }.unwrap());
    apply_fallback(&format).unwrap();
    assert_ne!(before, unsafe { native.GetFontFallback() }.unwrap());
}
