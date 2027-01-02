//! Glass optics, edge textures and per-window brushes.
mod body;
mod frame;
mod plate;
mod preview;
mod rim;
pub mod shader;
pub use body::GlassBody;
pub use frame::{GlassFrame, Region};
pub use plate::{GlassPlate, GlassStyle};
pub use preview::{GlassPreview, PreviewPixel};
pub(super) use rim::RimCache;

use super::{
    MaterialResources,
    graph::{graph, mask, source},
};
use windows::{
    Foundation::PropertyValue,
    Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource},
    UI::{
        Color,
        Composition::{
            CompositionBrush, CompositionColorBrush, CompositionEffectBrush,
            CompositionEffectFactory, CompositionSurfaceBrush, Compositor,
        },
    },
    Win32::Graphics::Direct2D::CLSID_D2D1Composite,
    core::{GUID, HSTRING, Interface, Result},
};

/// Fixed tint over `HostBackdrop` for settings, their pickers and message dialogs.
/// Keep this identical to the surface used for dialog text contrast.
#[must_use]
pub const fn window_glass_veil(dark: bool) -> Color {
    if dark {
        Color {
            A: 199,
            R: 15,
            G: 19,
            B: 27,
        }
    } else {
        Color {
            A: 204,
            R: 249,
            G: 251,
            B: 255,
        }
    }
}

/// Piecewise-linear 3-point curve mapping UI strength `0 (-50)` / `50 (0)` / `100 (+50)`
/// to `low` / `mid` / `high`. Shared across desktop glass, floating glass, and contrast backing.
fn strength_ramp(u: f32, low: f32, mid: f32, high: f32) -> f32 {
    if u <= 0.5 {
        low + (mid - low) * (u * 2.0)
    } else {
        mid + (high - mid) * ((u - 0.5) * 2.0)
    }
}

// Shared desktop Liquid Glass base tint alpha across -50 (0), 0 (50), and +50 (100):
// Dark: 8% -> 28% -> 52%; Light: 10% -> 30% -> 54%.
#[must_use]
pub fn tint_alpha(strength: u8, dark: bool) -> f32 {
    body_opacity(normalized(strength), dark)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn normalized(strength: u8) -> f32 {
    f32::from(strength.min(100)) * 0.01
}

fn body_opacity(u: f32, dark: bool) -> f32 {
    if dark {
        strength_ramp(u, 0.08, 0.28, 0.52)
    } else {
        strength_ramp(u, 0.10, 0.30, 0.54)
    }
}

#[must_use]
pub fn menu_veil(dark: bool) -> Color {
    // Standard menus keep their default tint even across a panel edge.
    let mut veil = window_glass_veil(dark);
    veil.A = if dark { 222 } else { 204 };
    veil
}

#[must_use]
pub fn fallback_tint(dark: bool, strength: u8) -> Color {
    let alpha = super::palette::channel(tint_alpha(strength, dark) * 255.).clamp(18, 150);
    if dark {
        Color {
            A: alpha,
            R: 14,
            G: 17,
            B: 24,
        }
    } else {
        Color {
            A: alpha,
            R: 247,
            G: 249,
            B: 254,
        }
    }
}

// Change the amount of visible optics, never the wallpaper's color.
#[must_use]
pub fn coverage(strength: u8) -> u8 {
    let s = normalized(strength);
    super::palette::channel(255. * (0.14 + 0.86 * s * (2. - s)))
}

// Scale shader refraction, dispersion, blur and Fresnel continuously with
// strength. 50 matches the reference Apple Regular lens (1.0).
#[must_use]
pub fn optics_scale(strength: u8) -> f32 {
    strength_ramp(normalized(strength), 0.30, 1.00, 1.30)
}

// D2D1 SaturationEffect CLSID ({5CB2D9CF-327D-459F-A0CE-40C0B2086BF7}).
const CLSID_D2D1_SATURATION: GUID = GUID::from_u128(0x5cb2_d9cf_327d_459f_a0ce_40c0_b208_6bf7);

fn over(bottom: IGraphicsEffectSource, top: IGraphicsEffectSource) -> Result<IGraphicsEffect> {
    graph(
        HSTRING::new(),
        CLSID_D2D1Composite,
        &[PropertyValue::CreateUInt32(0)?.cast()?],
        &[bottom, top],
    )
}

const FROSTED_SATURATION: f32 = 1.55;

// Vibrant frosted glass body for floating windows (Settings, flyouts) that
// overlap other windows and cannot rely on wallpaper-only refraction.
fn frosted_factory(compositor: &Compositor) -> Result<CompositionEffectFactory> {
    let vibrant = graph(
        HSTRING::new(),
        CLSID_D2D1_SATURATION,
        &[PropertyValue::CreateSingle(FROSTED_SATURATION)?.cast()?],
        &[source("Backdrop")?],
    )?;
    let veiled = over(vibrant.cast()?, source("Veil")?)?;
    compositor.CreateEffectFactory(&veiled)
}

// A plate can switch between its tint and a swap chain in place. Only the
// wallpaper shader supplies an opaque body suitable for a source-over fade.
pub(super) fn has_refracted_body(brush: &CompositionBrush) -> bool {
    brush
        .cast::<CompositionEffectBrush>()
        .and_then(|plate| plate.GetSourceParameter(&HSTRING::from("Body")))
        .is_ok_and(|body| body.cast::<CompositionSurfaceBrush>().is_ok())
}

// Single <=4-source Composition graph: Strength scales only the specular rim so
// an opaque refracted wallpaper body never ghosts against the desktop behind it.
fn plate_factory(compositor: &Compositor, masked: bool) -> Result<CompositionEffectFactory> {
    let lit_rim = mask(source("Rim")?, source("Strength")?)?;
    let plate = over(source("Body")?, lit_rim.cast()?)?;
    if masked {
        return compositor.CreateEffectFactory(&mask(plate.cast()?, source("Mask")?)?);
    }
    compositor.CreateEffectFactory(&plate)
}

impl MaterialResources {
    /// Frosted floating windows and dialogs share the graph. Each window owns
    /// its veil so a theme change cannot recolor another window.
    ///
    /// # Errors
    /// Propagates errors creating the host backdrop, veil or saturation effect.
    pub fn frosted_glass(&self, color: Color) -> Result<(CompositionBrush, CompositionColorBrush)> {
        let factory = super::cache::cached(&self.frosted, || frosted_factory(self.compositor()))?;
        let veil = self.compositor().CreateColorBrushWithColor(color)?;
        let body = factory.CreateBrush()?;
        body.SetSourceParameter(
            &HSTRING::from("Backdrop"),
            &self.compositor().CreateHostBackdropBrush()?,
        )?;
        body.SetSourceParameter(&HSTRING::from("Veil"), &veil)?;
        Ok((body.cast()?, veil))
    }

    /// Compose the body and the strength-controlled rim. The host binds its
    /// size-dependent Rim texture before installing the plate.
    ///
    /// # Errors
    /// Returns a composition error if the plate or a required input cannot be bound.
    pub fn glass_plate(
        &self,
        body: &CompositionBrush,
        coverage: &CompositionColorBrush,
        mask: Option<&CompositionBrush>,
    ) -> Result<CompositionEffectBrush> {
        let plate =
            super::cache::effect_brush(self.compositor(), &self.plates, plate_factory, mask)?;
        plate.SetSourceParameter(&HSTRING::from("Body"), body)?;
        plate.SetSourceParameter(&HSTRING::from("Strength"), coverage)?;
        Ok(plate)
    }
}
