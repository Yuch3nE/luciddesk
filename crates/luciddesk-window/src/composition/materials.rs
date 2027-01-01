//! Shared GPU luminosity/tint graph following the public WinUI 2.8 material recipes.
//! <https://github.com/microsoft/microsoft-ui-xaml/blob/v2.8.0/dev/Materials/Backdrop/SystemBackdropBrushFactory.cpp>
//! <https://github.com/microsoft/microsoft-ui-xaml/blob/v2.8.0/dev/Materials/Acrylic/AcrylicBrush.cpp>
use std::sync::{Mutex, PoisonError};
use windows::{
    Foundation::{IPropertyValue, PropertyValue},
    Graphics::Effects::{
        IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl,
    },
    UI::{
        Color,
        Composition::{
            CompositionBrush, CompositionEffectFactory, CompositionEffectSourceParameter,
            Compositor,
        },
    },
    Win32::{
        Foundation::{E_INVALIDARG, E_NOTIMPL},
        Graphics::Direct2D::{
            CLSID_D2D1Blend, CLSID_D2D1Composite,
            Common::{
                D2D1_BLEND_MODE_COLOR, D2D1_BLEND_MODE_LUMINOSITY,
                D2D1_COMPOSITE_MODE_DESTINATION_IN,
            },
        },
        System::WinRT::Graphics::Direct2D::{
            GRAPHICS_EFFECT_PROPERTY_MAPPING, IGraphicsEffectD2D1Interop,
            IGraphicsEffectD2D1Interop_Impl,
        },
    },
    core::{AgileReference, GUID, HSTRING, Interface, PCWSTR, Result, implement},
};

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Effect {
    name: Mutex<HSTRING>,
    id: GUID,
    properties: Vec<AgileReference<IPropertyValue>>,
    sources: Vec<AgileReference<IGraphicsEffectSource>>,
}
impl IGraphicsEffectSource_Impl for Effect_Impl {}
impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.name.lock().unwrap_or_else(PoisonError::into_inner).clone())
    }
    fn SetName(&self, name: &HSTRING) -> Result<()> {
        *self.name.lock().unwrap_or_else(PoisonError::into_inner) = name.clone();
        Ok(())
    }
}
impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        if self.id == windows::Win32::Graphics::Direct2D::CLSID_D2D1CrossFade
            && !index.is_null()
            && !mapping.is_null()
            && unsafe { name.to_string()? } == "Weight"
        {
            unsafe {
                *index = 0;
                *mapping = windows::Win32::System::WinRT::Graphics::Direct2D::GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
            }
            Ok(())
        } else {
            Err(E_NOTIMPL.into())
        }
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.properties.len() as u32)
    }
    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        self.properties
            .get(index as usize)
            .ok_or(E_INVALIDARG)?
            .resolve()
    }

    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        self.sources
            .get(index as usize)
            .ok_or(E_INVALIDARG)?
            .resolve()
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(self.sources.len() as u32)
    }
}
/// Build a composition effect graph node with fixed properties and sources.
pub fn graph(
    name: HSTRING,
    id: GUID,
    properties: Vec<IPropertyValue>,
    sources: Vec<IGraphicsEffectSource>,
) -> Result<IGraphicsEffect> {
    Ok(Effect {
        name: Mutex::new(name),
        id,
        properties: properties.iter().map(AgileReference::new).collect::<Result<_>>()?,
        sources: sources.iter().map(AgileReference::new).collect::<Result<_>>()?,
    }
    .into())
}

fn blend(
    mode: u32,
    background: IGraphicsEffectSource,
    foreground: IGraphicsEffectSource,
) -> Result<IGraphicsEffect> {
    graph(
        HSTRING::new(),
        CLSID_D2D1Blend,
        vec![PropertyValue::CreateUInt32(mode)?.cast()?],
        vec![background, foreground],
    )
}
pub fn mask(
    source: IGraphicsEffectSource,
    alpha_mask: IGraphicsEffectSource,
) -> Result<IGraphicsEffect> {
    graph(
        HSTRING::new(),
        CLSID_D2D1Composite,
        vec![
            PropertyValue::CreateUInt32(D2D1_COMPOSITE_MODE_DESTINATION_IN.0 as u32)?.cast()?,
        ],
        vec![source, alpha_mask],
    )
}

fn material_graph() -> Result<IGraphicsEffect> {
    let source = |name: &str| -> Result<IGraphicsEffectSource> {
        CompositionEffectSourceParameter::Create(&HSTRING::from(name))?.cast()
    };
    // Preserve the native modes used by WinUI: its implementation explicitly
    // notes that the Color/Luminosity mode names are swapped in this pipeline.
    let luminosity = blend(
        D2D1_BLEND_MODE_COLOR.0 as u32,
        source("Backdrop")?,
        source("Luminosity")?,
    )?;
    blend(
        D2D1_BLEND_MODE_LUMINOSITY.0 as u32,
        luminosity.cast()?,
        source("Tint")?,
    )
}

pub fn factory(compositor: &Compositor) -> Result<CompositionEffectFactory> {
    compositor.CreateEffectFactory(&material_graph()?)
}

/// Material graph with a trailing `Composite(DestinationIn)` alpha mask parameter
/// (`"Mask"`), allowing downlevel Windows 10 `HostBackdropBrush` materials to use
/// a `CompositionNineGridBrush` mask without `CompositionMaskBrush`.
pub fn masked_factory(compositor: &Compositor) -> Result<CompositionEffectFactory> {
    let alpha_mask: IGraphicsEffectSource =
        CompositionEffectSourceParameter::Create(&HSTRING::from("Mask"))?.cast()?;
    let masked = mask(material_graph()?.cast()?, alpha_mask)?;
    compositor.CreateEffectFactory(&masked)
}

/// Fixed tint over HostBackdrop for settings, their pickers and message dialogs.
/// Keep this identical to the surface used for dialog text contrast.
#[must_use]
pub const fn window_glass_veil(dark: bool) -> Color {
    if dark {
        Color { A: 199, R: 15, G: 19, B: 27 }
    } else {
        Color { A: 204, R: 249, G: 251, B: 255 }
    }
}

pub fn mica_palette(dark: bool, alt: bool) -> (Color, Color) {
    // Verified against MicaController Base/BaseAlt on Windows App Runtime
    // 1.6.618 (CBS 6000.900.156.100); see docs/development/mica-materials.md.
    // Tint colors are not fallback colors. Dark BaseAlt deliberately has no tint.
    let channel = match (dark, alt) {
        (true, false) => 32,
        (false, false) => 243,
        (true, true) => 10,
        (false, true) => 218,
    };
    let opacity: f32 = match (dark, alt) {
        (true, false) => 0.8,
        (false, false) => 0.5,
        (true, true) => 0.0,
        (false, true) => 0.5,
    };
    let luminosity = Color {
        A: 255,
        R: channel,
        G: channel,
        B: channel,
    };
    (
        luminosity,
        Color {
            A: (opacity * 255.0).round() as u8,
            ..luminosity
        },
    )
}
// Neutral theme colors keep the public API limited to material strength.
// WinUI 2.8 AcrylicBrush_19h1_themeresources.xaml and
// dev/dll/XamlControlsResources.cpp (explicit luminosity 0.96 / 0.85).
// HostBackdrop already supplies blur, so this graph adds no Gaussian blur.
pub fn acrylic_palette(dark: bool) -> (Color, Color) {
    // WinUI AcrylicBackgroundFillColorDefaultBrush, explicit luminosity opacity.
    // Unlike the implicit recipe, explicit luminosity does not modify tint alpha.
    let channel = if dark { 44 } else { 252 };
    let luminosity = Color {
        A: if dark { 245 } else { 217 },
        R: channel,
        G: channel,
        B: channel,
    };
    let tint = Color {
        A: if dark { 38 } else { 0 },
        ..luminosity
    };
    (luminosity, tint)
}

pub fn brush(
    compositor: &Compositor,
    factory: &CompositionEffectFactory,
    backdrop: &CompositionBrush,
    luminosity: Color,
    tint: Color,
) -> Result<CompositionBrush> {
    let effect = factory.CreateBrush()?;
    effect.SetSourceParameter(&HSTRING::from("Backdrop"), backdrop)?;
    effect.SetSourceParameter(
        &HSTRING::from("Luminosity"),
        &compositor.CreateColorBrushWithColor(luminosity)?,
    )?;
    effect.SetSourceParameter(
        &HSTRING::from("Tint"),
        &compositor.CreateColorBrushWithColor(tint)?,
    )?;
    effect.cast()
}

pub fn masked_brush(
    compositor: &Compositor,
    factory: &CompositionEffectFactory,
    backdrop: &CompositionBrush,
    luminosity: Color,
    tint: Color,
    alpha_mask: &CompositionBrush,
) -> Result<CompositionBrush> {
    let effect = factory.CreateBrush()?;
    effect.SetSourceParameter(&HSTRING::from("Backdrop"), backdrop)?;
    effect.SetSourceParameter(
        &HSTRING::from("Luminosity"),
        &compositor.CreateColorBrushWithColor(luminosity)?,
    )?;
    effect.SetSourceParameter(
        &HSTRING::from("Tint"),
        &compositor.CreateColorBrushWithColor(tint)?,
    )?;
    effect.SetSourceParameter(&HSTRING::from("Mask"), alpha_mask)?;
    effect.cast()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let compositor = crate::composition::compositor().unwrap();
        let effect_factory = masked_factory(&compositor).unwrap();
        let mut rounded = crate::composition::RoundedMask::default();
        rounded.update(&compositor, 240, 160, 12.0).unwrap();
        let mask_brush = rounded.mask_brush().unwrap();
        let backdrop: CompositionBrush = compositor.CreateHostBackdropBrush().unwrap().cast().unwrap();
        let (luminosity, tint) = acrylic_palette(true);
        let built = masked_brush(
            &compositor,
            &effect_factory,
            &backdrop,
            luminosity,
            tint,
            &mask_brush,
        )
        .unwrap();
        let effect: windows::UI::Composition::CompositionEffectBrush = built.cast().unwrap();
        assert_eq!(effect.GetSourceParameter(&HSTRING::from("Mask")).unwrap(), mask_brush);
        let visual = compositor.CreateSpriteVisual().unwrap();
        visual.SetBrush(&built).unwrap();
        rounded.detach();
    }
}
