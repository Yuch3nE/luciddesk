//! The dispatcher thread owns its compositor and the effects built on it.
//! Only factories and immutable inputs are shared across windows.
use super::glass::RimCache;
use std::cell::OnceCell;
use windows::{
    UI::{
        Color,
        Composition::{
            CompositionBrush, CompositionEffectBrush, CompositionEffectFactory, Compositor,
        },
    },
    core::{HSTRING, Interface, Result},
};

/// Publish only successful creations. `WinRT` can reenter the caller while a
/// factory is being built, so never borrow a cache mutably across that call.
pub(super) fn cached<T>(slot: &OnceCell<T>, create: impl FnOnce() -> Result<T>) -> Result<&T> {
    if let Some(value) = slot.get() {
        return Ok(value);
    }
    let value = create()?;
    Ok(slot.get_or_init(|| value))
}

// The optional Mask input is part of the graph signature, so a masked and
// a plain brush cannot come from the same factory.
pub(super) type Factories = [OnceCell<CompositionEffectFactory>; 2];

pub(super) fn effect_brush(
    compositor: &Compositor,
    factories: &Factories,
    create: impl FnOnce(&Compositor, bool) -> Result<CompositionEffectFactory>,
    mask: Option<&CompositionBrush>,
) -> Result<CompositionEffectBrush> {
    let masked = mask.is_some();
    let factory = cached(&factories[usize::from(masked)], || {
        create(compositor, masked)
    })?;
    let effect = factory.CreateBrush()?;
    if let Some(mask) = mask {
        effect.SetSourceParameter(&HSTRING::from("Mask"), mask)?;
    }
    Ok(effect)
}

/// Obtain this thread's resources from [`crate::composition::material_resources`].
/// The brushes returned by the constructors belong to the caller.
pub struct MaterialResources {
    pub(super) rims: RimCache,
    pub(super) frosted: OnceCell<CompositionEffectFactory>,
    pub(super) plates: Factories,
    pub(super) fades: Factories,
    pub(super) tints: Factories,
    opaque: OnceCell<CompositionBrush>,
    wallpaper: OnceCell<CompositionBrush>,
    compositor: Compositor,
}

impl MaterialResources {
    pub(crate) fn new(compositor: Compositor) -> Self {
        Self {
            rims: RimCache::default(),
            frosted: OnceCell::new(),
            plates: Default::default(),
            fades: Default::default(),
            tints: Default::default(),
            opaque: OnceCell::new(),
            wallpaper: OnceCell::new(),
            compositor,
        }
    }

    /// Neutral alpha input for a masked graph without rounded corners.
    ///
    /// # Errors
    /// Returns a creation error without caching the failure.
    pub fn opaque_mask(&self) -> Result<CompositionBrush> {
        cached(&self.opaque, || {
            self.compositor
                .CreateColorBrushWithColor(Color {
                    A: 255,
                    R: 255,
                    G: 255,
                    B: 255,
                })?
                .cast()
        })
        .cloned()
    }

    pub(super) fn wallpaper_backdrop(&self) -> Result<CompositionBrush> {
        cached(&self.wallpaper, || {
            self.compositor
                .TryCreateBlurredWallpaperBackdropBrush()?
                .cast()
        })
        .cloned()
    }

    #[must_use]
    pub fn compositor(&self) -> &Compositor {
        &self.compositor
    }
}
