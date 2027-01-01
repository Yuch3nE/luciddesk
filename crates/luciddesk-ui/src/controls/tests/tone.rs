use super::*;

#[test]
fn control_elevation_gradient_reverses_with_theme() {
    let light =
        Palette::for_theme(false).elevation_gradient(style::ElevationKind::Control, 0.0, 0.0);
    let dark = Palette::for_theme(true).elevation_gradient(style::ElevationKind::Control, 0.0, 0.0);
    assert!(light.bottom[3] > light.top[3]);
    assert!(dark.top[3] > dark.bottom[3]);
}

#[test]
fn solid_brush_slots_and_glass_overlays_resolve_consistently() {
    for dark in [false, true] {
        let palette = Palette::defaults(dark);
        for (slot, tone) in Tone::ALL.into_iter().enumerate() {
            assert_eq!(tone as usize, slot);
            let opaque = Palette::rgba(tone.rgb(&palette), 1.0);
            assert_eq!(tone.rgba(&palette, false), opaque);
            let glass = tone.rgba(&palette, true);
            assert!(glass.iter().all(|c| (0.0..=1.0).contains(c)));
            match tone {
                Tone::Surface => {
                    assert_eq!(glass, [1.0, 1.0, 1.0, if dark { 0.065 } else { 0.74 }]);
                }
                Tone::Hover
                | Tone::Border
                | Tone::Selection
                | Tone::DisabledSurface
                | Tone::HoverBorder
                | Tone::DisabledBorder => assert!(glass[3] < 1.0),
                _ => assert_eq!(glass, opaque),
            }
        }
    }
}

#[test]
fn animated_brush_blends_opacity_and_clamps_at_endpoints() {
    let p = Palette::defaults(false);
    let blend = |value| Tone::Surface.blend(Tone::Hover, &p, true, value);
    for (t, expected) in [
        (-0.5, [1.0, 1.0, 1.0, 0.74]),
        (0.5, [0.9825, 0.9865, 0.99, 0.80]),
        (1.5, [0.965, 0.973, 0.98, 0.86]),
    ] {
        for (actual, channel) in blend(t).into_iter().zip(expected) {
            assert!((actual - channel).abs() < 0.0001);
        }
    }
}
