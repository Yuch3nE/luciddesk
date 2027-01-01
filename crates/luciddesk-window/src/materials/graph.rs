//! Shared GPU luminosity/tint graph following the public `WinUI` 2.8 material recipes.
//! <https://github.com/microsoft/microsoft-ui-xaml/blob/v2.8.0/dev/Materials/Backdrop/SystemBackdropBrushFactory.cpp>
//! <https://github.com/microsoft/microsoft-ui-xaml/blob/v2.8.0/dev/Materials/Acrylic/AcrylicBrush.cpp>
use std::sync::{Mutex, PoisonError};
use windows::{
    Foundation::{IPropertyValue, PropertyValue},
    Graphics::Effects::{
        IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl,
    },
    UI::Composition::{CompositionEffectFactory, CompositionEffectSourceParameter, Compositor},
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
        Ok(self
            .name
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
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
            && !name.is_null()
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
        u32::try_from(self.properties.len()).map_err(|_| E_INVALIDARG.into())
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
        u32::try_from(self.sources.len()).map_err(|_| E_INVALIDARG.into())
    }
}

/// Build a composition effect graph node with fixed properties and sources.
pub(super) fn graph(
    name: HSTRING,
    id: GUID,
    properties: &[IPropertyValue],
    sources: &[IGraphicsEffectSource],
) -> Result<IGraphicsEffect> {
    Ok(Effect {
        name: Mutex::new(name),
        id,
        properties: properties
            .iter()
            .map(AgileReference::new)
            .collect::<Result<_>>()?,
        sources: sources
            .iter()
            .map(AgileReference::new)
            .collect::<Result<_>>()?,
    }
    .into())
}

pub(super) fn blend(
    mode: u32,
    background: IGraphicsEffectSource,
    foreground: IGraphicsEffectSource,
) -> Result<IGraphicsEffect> {
    graph(
        HSTRING::new(),
        CLSID_D2D1Blend,
        &[PropertyValue::CreateUInt32(mode)?.cast()?],
        &[background, foreground],
    )
}

pub(super) fn mask(
    source: IGraphicsEffectSource,
    alpha_mask: IGraphicsEffectSource,
) -> Result<IGraphicsEffect> {
    graph(
        HSTRING::new(),
        CLSID_D2D1Composite,
        &[PropertyValue::CreateUInt32(D2D1_COMPOSITE_MODE_DESTINATION_IN.0 as u32)?.cast()?],
        &[source, alpha_mask],
    )
}

fn material_graph() -> Result<IGraphicsEffect> {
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

pub(super) fn source(name: &str) -> Result<IGraphicsEffectSource> {
    CompositionEffectSourceParameter::Create(&HSTRING::from(name))?.cast()
}

/// A trailing `DestinationIn` lets Windows 10 apply a nine-grid alpha mask
/// directly to a host backdrop without an enclosing `CompositionMaskBrush`.
pub(super) fn material_factory(
    compositor: &Compositor,
    masked: bool,
) -> Result<CompositionEffectFactory> {
    let mut effect = material_graph()?;
    if masked {
        effect = mask(effect.cast()?, source("Mask")?)?;
    }
    compositor.CreateEffectFactory(&effect)
}

pub(super) fn fade_factory(
    compositor: &Compositor,
    masked: bool,
) -> Result<CompositionEffectFactory> {
    let mut fade = graph(
        HSTRING::from("Fade"),
        windows::Win32::Graphics::Direct2D::CLSID_D2D1CrossFade,
        &[PropertyValue::CreateSingle(0.0)?.cast()?],
        &[source("From")?, source("To")?],
    )?;
    if masked {
        fade = mask(fade.cast()?, source("Mask")?)?;
    }
    let properties: windows_collections::IIterable<HSTRING> =
        vec![HSTRING::from("Fade.Weight")].into();
    compositor.CreateEffectFactoryWithProperties(
        &fade,
        &properties.cast::<windows::Foundation::Collections::IIterable<HSTRING>>()?,
    )
}
