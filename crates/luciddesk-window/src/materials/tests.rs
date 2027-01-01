mod rendering;

use super::*;
use super::{glass::optics_scale, graph::blend, palette::adjust_strength};
use luciddesk_core::Backdrop;
use windows::{
    Graphics::Effects::IGraphicsEffectSource,
    UI::Composition::{CompositionBrush, CompositionEffectSourceParameter},
    Win32::{
        Graphics::Direct2D::{CLSID_D2D1Blend, Common::D2D1_BLEND_MODE_COLOR},
        System::WinRT::Graphics::Direct2D::IGraphicsEffectD2D1Interop,
    },
    core::{HSTRING, Interface},
};

#[test]
fn native_blend_interop_exposes_the_expected_properties_and_sources() {
    let _apartment = crate::composition::ComApartment::enter();
    let background: IGraphicsEffectSource =
        CompositionEffectSourceParameter::Create(&HSTRING::from("Background"))
            .unwrap()
            .cast()
            .unwrap();
    let foreground: IGraphicsEffectSource =
        CompositionEffectSourceParameter::Create(&HSTRING::from("Foreground"))
            .unwrap()
            .cast()
            .unwrap();
    let graph = blend(
        D2D1_BLEND_MODE_COLOR.0 as u32,
        background.clone(),
        foreground.clone(),
    )
    .unwrap();
    let interop: IGraphicsEffectD2D1Interop = graph.cast().unwrap();
    unsafe {
        assert_eq!(interop.GetEffectId().unwrap(), CLSID_D2D1Blend);
        assert_eq!(interop.GetPropertyCount().unwrap(), 1);
        assert_eq!(interop.GetProperty(0).unwrap().GetUInt32().unwrap(), 22);
        assert!(interop.GetProperty(1).is_err());
        assert_eq!(interop.GetSourceCount().unwrap(), 2);
        assert_eq!(interop.GetSource(0).unwrap(), background);
        assert_eq!(interop.GetSource(1).unwrap(), foreground);
        assert!(interop.GetSource(2).is_err());
    }
}

#[test]
fn masked_material_graph_accepts_nine_grid_mask_and_host_backdrop() {
    let _apartment = crate::composition::ComApartment::enter();
    let resources = crate::composition::material_resources().unwrap();
    let compositor = resources.compositor();
    let mut rounded = crate::composition::RoundedMask::default();
    rounded.update(compositor, 240, 160, 12.0).unwrap();
    let mask_brush = rounded.mask_brush().unwrap();
    let backdrop: CompositionBrush = compositor
        .CreateHostBackdropBrush()
        .unwrap()
        .cast()
        .unwrap();
    let (luminosity, tint) = acrylic_palette(true);
    let built = resources
        .tinted_brush(&backdrop, luminosity, tint, Some(&mask_brush))
        .unwrap();
    let effect: windows::UI::Composition::CompositionEffectBrush = built.cast().unwrap();
    assert_eq!(
        effect.GetSourceParameter(&HSTRING::from("Mask")).unwrap(),
        mask_brush
    );
    let visual = compositor.CreateSpriteVisual().unwrap();
    visual.SetBrush(&built).unwrap();
    rounded.detach();
}

#[test]
fn material_palettes_and_strength() {
    for dark in [false, true] {
        let (base, tint) = mica_palette(dark, false);
        let (alt_base, alt) = mica_palette(dark, true);
        assert!(alt_base.R < base.R);
        assert_eq!(base.A, 255);
        assert_eq!(base.R, if dark { 32 } else { 243 });
        assert_eq!((base.R, base.G), (base.G, base.B));
        assert_eq!(tint.A, if dark { 204 } else { 128 });
        assert_eq!(alt.A, if dark { 0 } else { 128 });
        assert_eq!(alt_base.R, if dark { 10 } else { 218 });
    }
    let (dark_luminosity, dark_tint) = acrylic_palette(true);
    let (light_luminosity, light_tint) = acrylic_palette(false);
    assert_eq!(dark_luminosity.A, 245);
    assert_eq!(light_luminosity.A, 217);
    assert_eq!(dark_tint.A, 38);
    assert_eq!(light_tint.A, 0);
    assert_eq!(dark_tint.R, 44);
    assert_eq!(light_tint.R, 252);
    assert!(dark_luminosity.A < mica_palette(true, false).0.A);
    for (luminosity, tint) in [
        mica_palette(true, false),
        mica_palette(false, true),
        acrylic_palette(true),
        acrylic_palette(false),
    ] {
        assert_eq!(adjust_strength(luminosity, tint, 50), (luminosity, tint));
        let low = adjust_strength(luminosity, tint, 0);
        let high = adjust_strength(luminosity, tint, 100);
        assert_eq!((low.0.A, low.1.A), (0, 0));
        assert_eq!((high.0.A, high.1.A), (255, 255));
        assert_eq!((low.0.R, high.0.R), (luminosity.R, luminosity.R));
        for value in 1..=100 {
            let before = adjust_strength(luminosity, tint, value - 1);
            let after = adjust_strength(luminosity, tint, value);
            assert!(before.0.A <= after.0.A && before.1.A <= after.1.A);
        }
    }
}

#[test]
fn optics_scale_is_monotonic_and_unit_at_default() {
    assert!((optics_scale(50) - 1.0).abs() < 1e-6);
    assert!(optics_scale(0) > 0.0 && optics_scale(0) < 0.5);
    assert!(optics_scale(100) > 1.2);
    for s in 1..=100 {
        assert!(optics_scale(s) >= optics_scale(s - 1));
    }
}

#[test]
fn palette_bytes_preserve_strength_and_opaque_fallbacks() {
    for (material, dark, light) in [
        (Backdrop::Mica, 32, 243),
        (Backdrop::MicaAlt, 32, 232),
        (Backdrop::Acrylic, 44, 249),
        (Backdrop::LiquidGlass, 44, 249),
    ] {
        for (is_dark, channel) in [(true, dark), (false, light)] {
            let color = fallback_color(material.with_strength(0), is_dark);
            assert_eq!(
                [color.A, color.R, color.G, color.B],
                [255, channel, channel, channel]
            );
        }
    }
    for (strength, luminosity, tint) in [
        (0, 0, 0),
        (25, 123, 19),
        (50, 245, 38),
        (75, 250, 147),
        (100, 255, 255),
    ] {
        let (base, top) = material_colors(Backdrop::Acrylic.with_strength(strength), true);
        assert_eq!((base.A, top.A, base.R, top.R), (luminosity, tint, 44, 44));
    }
    for (opacity, alpha) in [(-1., 0), (0.5, 128), (1.5, 255)] {
        let fill = solid_color(0xff12_3456, opacity);
        assert_eq!([fill.A, fill.R, fill.G, fill.B], [alpha, 0x12, 0x34, 0x56]);
        assert_eq!(
            solid_backdrop(fill),
            Backdrop::Solid {
                color: 0x0012_3456,
                opacity: f32::from(alpha) / 255.
            }
        );
    }
}

#[test]
fn shader_and_preview_share_the_glass_curve_but_keep_distinct_veils() {
    use glass::{GlassBody, coverage, fallback_tint, menu_veil, tint_alpha, window_glass_veil};
    for dark in [false, true] {
        let window = window_glass_veil(dark);
        let menu = menu_veil(dark);
        assert_eq!(window.A, if dark { 199 } else { 204 });
        assert_eq!(menu.A, if dark { 222 } else { 204 });
        assert_eq!(
            [window.R, window.G, window.B],
            if dark { [15, 19, 27] } else { [249, 251, 255] }
        );
        assert_eq!([window.R, window.G, window.B], [menu.R, menu.G, menu.B]);
        for strength in 0..=100 {
            let body = GlassBody::new(optics_scale(strength), if dark { -1. } else { 1. });
            let alpha = tint_alpha(strength, dark);
            assert!((body.opacity - alpha).abs() < 0.000_001);
            assert!((f32::from(fallback_tint(dark, strength).A) - 255. * alpha).abs() <= 0.501);
            assert_eq!(body.gradient.is_sign_positive(), dark);
        }
    }
    assert_eq!([coverage(0), coverage(50), coverage(100)], [36, 200, 255]);
    for (strength, dark, light) in [(0, 0.08, 0.10), (50, 0.28, 0.30), (100, 0.52, 0.54)] {
        assert!((tint_alpha(strength, true) - dark).abs() < 0.000_001);
        assert!((tint_alpha(strength, false) - light).abs() < 0.000_001);
    }
}

#[test]
fn failed_or_reentrant_creation_does_not_poison_the_cache() {
    use cache::cached;
    use std::cell::OnceCell;
    use windows::Win32::Foundation::E_FAIL;
    let slot = OnceCell::new();
    assert!(cached(&slot, || Err(E_FAIL.into())).is_err());
    assert!(slot.get().is_none());
    let value = cached(&slot, || {
        // A nested request may finish while the original factory call is in flight.
        assert_eq!(cached(&slot, || Ok(41))?, &41);
        Ok(42)
    })
    .unwrap();
    assert_eq!(*value, 41);
    assert_eq!(cached(&slot, || unreachable!()).unwrap(), &41);
}
