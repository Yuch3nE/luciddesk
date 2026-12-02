//! Pane material strength and transitions using the shared backdrop effects.
use luciddesk_window::composition::materials::{graph, mask};
pub(super) use luciddesk_window::composition::materials::{
    acrylic_palette, brush, factory, masked_brush, masked_factory, mica_palette,
};
use windows::{
    Foundation::PropertyValue,
    UI::{Color, Composition::{CompositionBrush, CompositionEffectFactory, CompositionEffectSourceParameter, Compositor}},
    core::{HSTRING, Interface, Result},
};

fn crossfade_graph() -> Result<windows::Graphics::Effects::IGraphicsEffect> {
    Ok(graph(
        HSTRING::from("Fade"),
        windows::Win32::Graphics::Direct2D::CLSID_D2D1CrossFade,
        vec![PropertyValue::CreateSingle(1.0)?.cast()?],
        vec![
            CompositionEffectSourceParameter::Create(&HSTRING::from("From"))?.cast()?,
            CompositionEffectSourceParameter::Create(&HSTRING::from("To"))?.cast()?,
        ],
    ))
}

pub(super) fn transition_factory(compositor: &Compositor) -> Result<CompositionEffectFactory> {
    let properties: windows_collections::IIterable<HSTRING> =
        vec![HSTRING::from("Fade.Weight")].into();
    compositor.CreateEffectFactoryWithProperties(
        &crossfade_graph()?,
        &properties.cast::<windows::Foundation::Collections::IIterable<HSTRING>>()?,
    )
}

pub(super) fn masked_transition_factory(compositor: &Compositor) -> Result<CompositionEffectFactory> {
    let alpha_mask: windows::Graphics::Effects::IGraphicsEffectSource =
        CompositionEffectSourceParameter::Create(&HSTRING::from("Mask"))?.cast()?;
    let masked = mask(crossfade_graph()?.cast()?, alpha_mask)?;
    let properties: windows_collections::IIterable<HSTRING> =
        vec![HSTRING::from("Fade.Weight")].into();
    compositor.CreateEffectFactoryWithProperties(
        &masked,
        &properties.cast::<windows::Foundation::Collections::IIterable<HSTRING>>()?,
    )
}

pub(super) fn set_mask(brush: &CompositionBrush, alpha_mask: &CompositionBrush) -> Result<()> {
    let effect: windows::UI::Composition::CompositionEffectBrush = brush.cast()?;
    effect.SetSourceParameter(&HSTRING::from("Mask"), alpha_mask)
}

pub(super) fn fallback_color(material: luciddesk_core::Backdrop, dark: bool) -> Color {
    let channel = super::super::theme::mica_fallback_channel(material, dark)
        .unwrap_or(if dark { 44 } else { 249 });
    Color {
        A: 255,
        R: channel,
        G: channel,
        B: channel,
    }
}

// 50 preserves the recommended recipe. Below it, reveal more backdrop;
// above it, converge smoothly on the opaque theme color.
pub(super) fn adjust_strength(luminosity: Color, tint: Color, strength: u8) -> (Color, Color) {
    let value = f32::from(strength.min(100)) / 100.0;
    let alpha = |a: u8| -> u8 {
        let a = f32::from(a);
        (if value <= 0.5 {
            a * value * 2.0
        } else {
            a + (255.0 - a) * (value - 0.5) * 2.0
        })
        .round() as u8
    };
    (
        Color {
            A: alpha(luminosity.A),
            ..luminosity
        },
        Color {
            A: alpha(tint.A),
            ..tint
        },
    )
}

pub(super) fn update_colors(
    brush: &CompositionBrush,
    luminosity: Color,
    tint: Color,
    animate: bool,
) -> Result<()> {
    let effect: windows::UI::Composition::CompositionEffectBrush = brush.cast()?;
    let property = HSTRING::from("Color");
    for (name, color) in [("Luminosity", luminosity), ("Tint", tint)] {
        let source: windows::UI::Composition::CompositionColorBrush =
            effect.GetSourceParameter(&HSTRING::from(name))?.cast()?;
        if !animate {
            source.StopAnimation(&property)?;
            source.SetColor(color)?;
            continue;
        }
        let before = source.Color()?;
        if before == color {
            continue;
        }
        let compositor = source.Compositor()?;
        let animation = compositor.CreateColorKeyFrameAnimation()?;
        animation.InsertKeyFrame(0.0, before)?;
        let easing = super::transition::ease_out(&compositor)?;
        animation.InsertKeyFrameWithEasingFunction(1.0, color, &easing)?;
        animation.SetDuration(super::transition::DURATION)?;
        source.SetColor(color)?;
        source.StartAnimation(&property, &animation)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
