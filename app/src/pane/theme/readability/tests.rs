use super::*;
use crate::pane::acrylic::{refraction::Sample, tone::MaterialTone};
use crate::pane::theme::{ProtectionScrim, panel_contrast};
use luciddesk_core::{Backdrop, PanelText};

// WCAG relative luminance from the rounded output channels, independent of
// the renderer's interpolated sRGB lookup table and contrast implementation.
fn ratio(rgb: [f32; 3], light: bool, alpha: f32) -> f64 {
    let luminance = |rgb: [f32; 3]| {
        let [r, g, b] = rgb.map(|v| {
            let c = f64::from((v * 255.).round()) / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        });
        r * 0.2126 + g * 0.7152 + b * 0.0722
    };
    let bg = luminance(rgb);
    // The premultiplied text layer stores its alpha before composition.
    let stored = (alpha * 255.).round() / 255.;
    let fg = luminance(blend(rgb, light, stored));
    (bg.max(fg) + 0.05) / (bg.min(fg) + 0.05)
}

const WALLPAPERS: [u32; 20] = [
    0x00_0000, 0x11_1111, 0x74_7474, 0x75_7575, 0x76_7676, 0x77_7777, 0x80_8080, 0xd0_d0d0,
    0xf8_f8f8, 0xff_ffff, 0xff_0000, 0x00_ff00, 0x00_00ff, 0x00_ffff, 0xff_ff00, 0xff_00ff,
    0xff_9000, 0x64_1552, 0x48_80ce, 0x05_cc91,
];

#[test]
fn both_themes_all_strengths_and_solid_opacities_meet_contrast_on_uniform_wallpapers() {
    let panel = [0., 0., 512., 256.];
    let mut count = 0;
    for wallpaper in WALLPAPERS {
        let [_, r, g, b] = wallpaper.to_be_bytes();
        let source = Sample::uniform([r, g, b]);
        for dark in [false, true] {
            let mut check = |material: Backdrop| {
                count += 1;
                let tone = MaterialTone::new(material, dark);
                let sample = source.clone().through(material, dark);
                let grid = sample.panel_grid(panel);
                let style = panel_contrast(material, dark, PanelText::Auto, true);
                let uniform = sample.evaluate_panel(panel, Some(dark));
                let sensitive = tone.needs_wallpaper(style.light_text);
                let mut fixed = panel_contrast(material, dark, PanelText::Auto, true);
                fixed.scrim = 0.;
                let fixed_alpha = if sensitive {
                    1.
                } else {
                    ProtectionScrim::default().min_alpha(&fixed, material, dark)
                };
                let diagnostic = || format!("{wallpaper:06x}, {material:?}, dark={dark}");
                let guarded = Backing::for_backgrounds(&grid, style.light_text);
                // Uniform wallpaper can still produce a vertical gradient on glass.
                let mut passes = [true; 2];
                for (row, line) in grid.as_chunks::<7>().0.iter().enumerate() {
                    let bg = line[3];
                    let y = 256. * (row as f32 + 0.5) / 5.;
                    let crate::pane::acrylic::refraction::LabelInk { light, min_alpha: alpha, .. } =
                        sample.label([20., y, 80., 0.], Some(dark), true, None, true);
                    let cr = ratio(bg, light, alpha);
                    assert!(
                        cr >= 4.5,
                        "local {} y={y} {bg:?} light={light} alpha={alpha} cr={cr}",
                        diagnostic()
                    );
                    for ink in [false, true] {
                        passes[usize::from(ink)] &= ratio(bg, ink, 1.) >= 4.5;
                    }
                    if !sensitive {
                        let cr = ratio(bg, style.light_text, fixed_alpha);
                        assert!(
                            cr >= 4.5,
                            "skipped {} alpha={fixed_alpha} cr={cr}",
                            diagnostic()
                        );
                    }
                    let protected = blend(bg, !style.light_text, guarded.scrim);
                    let cr = ratio(protected, style.light_text, guarded.min_alpha);
                    assert!(
                        cr >= 4.5,
                        "protected {} {bg:?} scrim={} alpha={} cr={cr}",
                        diagnostic(),
                        guarded.scrim,
                        guarded.min_alpha
                    );
                    let fallback = blend(bg, !style.light_text, style.scrim);
                    assert!(
                        ratio(fallback, style.light_text, 1.) >= 4.5,
                        "fallback {}",
                        diagnostic()
                    );
                }
                // Mixed vertical gradients can make both choices miss in some
                // rows. Whenever one color passes everywhere it must be chosen.
                assert!(
                    passes[usize::from(uniform)] || passes == [false; 2],
                    "panel {} light={uniform}",
                    diagnostic()
                );
            };
            check(Backdrop::MicaAlt);
            for strength in 0..=100 {
                for material in [Backdrop::Acrylic, Backdrop::Mica, Backdrop::LiquidGlass] {
                    check(material.with_strength(strength));
                }
                for color in [
                    0x00_0000, 0xff_ffff, 0x77_7777, 0xe3_3b21, 0x14_a980, 0x35_54bc,
                ] {
                    check(Backdrop::Solid {
                        color,
                        opacity: f32::from(strength) / 100.,
                    });
                }
            }
        }
    }
    assert_eq!(count, 36_400);
}

#[test]
fn dark_acrylic_keeps_secondary_labels_distinct_on_a_stable_brush() {
    let material = Backdrop::Acrylic;
    let style = panel_contrast(material, true, PanelText::Auto, true);
    let alpha = ProtectionScrim::default().min_alpha(&style, material, true);
    assert!(alpha <= 0.80, "excessive opacity {alpha}");
    let tone = MaterialTone::new(material, true);
    for r in 0_u8..=12 {
        for g in 0..=12 {
            for b in 0..=12 {
                let source = [r, g, b].map(|v| f32::from(v) / 12.);
                let bg = painted(tone.color(source, 0.5));
                assert!(ratio(bg, true, alpha) >= 4.5, "{source:?} {bg:?}");
            }
        }
    }
}

#[test]
fn protection_strengthens_immediately_and_releases_without_following_every_frame() {
    use std::time::{Duration, Instant};
    let start = Instant::now();
    let bounds = [0., 0., 360., 190.];
    for dark in [false, true] {
        let mut protection = ProtectionScrim::default();
        let mut style = panel_contrast(
            Backdrop::Acrylic.with_strength(0),
            dark,
            PanelText::Auto,
            true,
        );
        let easy = Sample::uniform([if dark { 0 } else { 255 }; 3]);
        let hard = Sample::uniform([if dark { 255 } else { 0 }; 3]);
        assert!(!protection.paint(true, &mut style, bounds, Some(&easy), Some(start)));
        assert!(style.scrim <= 0.);
        assert!(protection.needs_repaint(Some(&hard)));
        assert!(!protection.paint(true, &mut style, bounds, Some(&hard), Some(start)));
        let high = style.scrim;
        assert!(high > 0.4);
        assert!(!protection.needs_repaint(Some(&hard)));
        assert!(protection.paint(true, &mut style, bounds, Some(&easy), Some(start)));
        assert!(!protection.needs_repaint(Some(&easy)));
        assert!(protection.paint(
            true,
            &mut style,
            bounds,
            Some(&easy),
            Some(start + Duration::from_millis(75))
        ));
        assert!(style.scrim > 0. && style.scrim < high);
        assert!(!protection.paint(
            true,
            &mut style,
            bounds,
            Some(&easy),
            Some(start + Duration::from_secs(1))
        ));
        assert!(style.scrim <= 0.);
    }
}

#[test]
fn unchanged_protection_keeps_only_the_latest_checked_grid() {
    let mut protection = ProtectionScrim::default();
    let style = panel_contrast(Backdrop::LiquidGlass, false, PanelText::Auto, true);
    let bounds = [0., 0., 288., 190.];
    let old = Sample::uniform([255; 3]);
    let new = Sample::uniform([248; 3]);
    protection.update(true, &style, bounds, Some(&old));
    assert!(!old.same(&new));
    assert!(!protection.needs_repaint(Some(&new)));
    assert!(protection.sample.as_ref().unwrap().same(&new));
    assert!(!protection.needs_repaint(Some(&new)));
    assert!(protection.needs_repaint(Some(&Sample::uniform([20; 3]))));
    assert!(protection.target() <= 0.);
}

#[test]
fn mixed_wallpaper_uses_the_smallest_byte_backing_for_either_manual_ink() {
    let colors = WALLPAPERS.map(|rgb| {
        let [_, r, g, b] = rgb.to_be_bytes();
        [r, g, b].map(|v| f32::from(v) / 255.)
    });
    for light in [false, true] {
        let backing = Backing::for_backgrounds(&colors, light);
        let works = |scrim, alpha| {
            colors
                .iter()
                .all(|&rgb| ratio(blend(rgb, !light, scrim), light, alpha) >= 4.5)
        };
        assert!(works(backing.scrim, backing.min_alpha));
        assert!(!works(backing.scrim - 1. / 255., 1.));
    }
}

#[test]
fn opposite_manual_ink_preserves_sampling_across_auto_cutoffs() {
    let bounds = [0., 0., 512., 256.];
    for (base, dark, start) in [
        (Backdrop::Acrylic, false, 27), (Backdrop::Mica, false, 25),
        (Backdrop::Acrylic, true, 47), (Backdrop::Mica, true, 34),
        (Backdrop::Acrylic, true, 35), (Backdrop::Mica, true, 31),
    ] {
        let scrim = |strength| {
            let material = base.with_strength(strength);
            let mode = if dark { PanelText::Dark } else { PanelText::Light };
            let contrast = panel_contrast(material, dark, mode, true);
            let tone = MaterialTone::new(material, dark);
            assert!(tone.needs_wallpaper(contrast.light_text));
            let sample = Sample::uniform([if dark { 255 } else { 0 }; 3]).through(material, dark);
            ProtectionScrim::default().update(true, &contrast, bounds, Some(&sample))
        };
        assert!((scrim(start) - scrim(start + 1)).abs() < 0.06, "{base:?} {dark} {start}");
    }
    let solid = |opacity| Backdrop::Solid { color: 0x00ff_ffff, opacity };
    let contrast = panel_contrast(solid(1.), false, PanelText::Light, true);
    let sample = Sample::uniform([0; 3]).through(solid(0.99), false);
    let alpha = ProtectionScrim::default().update(true, &contrast, bounds, Some(&sample));
    assert!((contrast.scrim - alpha).abs() < 0.01);
}

#[test]
fn auto_shadow_fades_smoothly_to_the_native_white_ink_cutoff() {
    use luciddesk_core::TextShadow;
    for base in [Backdrop::Acrylic, Backdrop::Mica] {
        let mut previous = 0.6;
        for strength in 0..=100 {
            let material = base.with_strength(strength);
            let alpha = TextShadow::Auto.opacity(material);
            assert!((0.0..0.021).contains(&(previous - alpha)));
            let tone = MaterialTone::new(material, true);
            assert_eq!(alpha > 0., tone.needs_wallpaper(true), "{base:?} {strength}");
            previous = alpha;
        }
    }
    let solid = |opacity| Backdrop::Solid { color: 0, opacity };
    assert!(TextShadow::Auto.opacity(solid(0.52)) > 0.);
    assert_eq!(TextShadow::Auto.opacity(solid(1.)), 0.);
    assert_eq!(TextShadow::On.opacity(solid(1.)), 0.6);
}

#[test]
fn secondary_ink_survives_bgra8_alpha_storage() {
    for (bytes, light) in [([0xba, 0x31, 0xc4], true), ([0xce, 0x46, 0x5b], false)] {
        let rgb = bytes.map(|v: u8| f32::from(v) / 255.);
        let alpha = required_alpha(rgb, luminance(rgb), light, 0.);
        assert!(ratio(rgb, light, alpha) >= 4.5);
    }
}
