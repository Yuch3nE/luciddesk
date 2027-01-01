//! Per-window brushes and the lifetime of their HWND backdrop policy.
use super::{
    MaterialResources, MaterialTarget, cache::effect_brush, glass::window_glass_veil,
    graph::material_factory, material_colors, try_effect, uses_wallpaper,
};
use crate::composition::host::HostBackdrop;
use luciddesk_core::{Backdrop, BackdropKind};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Weak},
};
use windows::{
    UI::{
        Color,
        Composition::{CompositionBrush, CompositionColorBrush},
    },
    Win32::Foundation::{E_INVALIDARG, HWND},
    core::{HSTRING, Interface, Result},
};

/// Cloning a live brush retains the window policy through a crossfade.
#[derive(Clone)]
pub struct Background {
    pub brush: CompositionBrush,
    _host: Option<Arc<HostBackdrop>>,
}

impl Background {
    #[must_use]
    pub fn plain(brush: CompositionBrush) -> Self {
        Self { brush, _host: None }
    }
}

struct TintedBrush {
    wallpaper: bool,
    masked: bool,
    brush: CompositionBrush,
}

/// A window may reuse its own mutable tint sources. Sharing them across
/// windows would also share previews, strength changes and animations.
pub struct MaterialHost {
    hwnd: HWND,
    resources: Rc<MaterialResources>,
    live: RefCell<Weak<HostBackdrop>>,
    tint: RefCell<Option<TintedBrush>>,
}

impl MaterialHost {
    #[must_use]
    pub fn new(hwnd: HWND, resources: Rc<MaterialResources>) -> Self {
        Self {
            hwnd,
            resources,
            live: RefCell::new(Weak::new()),
            tint: RefCell::new(None),
        }
    }

    #[must_use]
    pub fn has_host_backdrop(&self) -> bool {
        self.live.borrow().strong_count() > 0
    }

    #[must_use]
    pub fn effect_uses_wallpaper(&self) -> Option<bool> {
        self.tint.borrow().as_ref().map(|tint| tint.wallpaper)
    }

    pub fn clear_tint(&self) {
        self.tint.take();
    }

    /// Enable the HWND before creating its live brush. Only installed
    /// backgrounds and outstanding fades keep this setting alive.
    ///
    /// # Errors
    /// Propagates errors from enabling the window policy or building the brush.
    pub fn with_host_backdrop(
        &self,
        build: impl FnOnce() -> Result<CompositionBrush>,
    ) -> Result<Background> {
        let existing = self.live.borrow().upgrade();
        let host = if let Some(host) = existing {
            host
        } else {
            let host = Arc::new(HostBackdrop::enable(self.hwnd)?);
            self.live.replace(Arc::downgrade(&host));
            host
        };
        Ok(Background {
            brush: build()?,
            _host: Some(host),
        })
    }

    /// Build a Mica or acrylic brush, reusing compatible color sources on this window.
    ///
    /// # Errors
    /// Rejects other materials and propagates errors creating or updating the effect.
    pub fn tinted(
        &self,
        material: Backdrop,
        dark: bool,
        masked: bool,
        animate: bool,
    ) -> Result<Background> {
        let wallpaper = uses_wallpaper(material);
        if !wallpaper && material.base() != Backdrop::Acrylic {
            return Err(E_INVALIDARG.into());
        }
        let build = || {
            let previous = self
                .tint
                .borrow()
                .as_ref()
                .filter(|entry| entry.wallpaper == wallpaper && entry.masked == masked)
                .map(|entry| entry.brush.clone());
            let (luminosity, tint) = material_colors(material, dark);
            if let Some(brush) = previous {
                update_colors(&brush, luminosity, tint, animate)?;
                return Ok(brush);
            }
            let source = if wallpaper {
                self.resources.wallpaper_backdrop()?
            } else {
                self.resources
                    .compositor()
                    .CreateHostBackdropBrush()?
                    .cast()?
            };
            let mask = masked.then(|| self.resources.opaque_mask()).transpose()?;
            let brush = self
                .resources
                .tinted_brush(&source, luminosity, tint, mask.as_ref())?;
            self.tint.replace(Some(TintedBrush {
                wallpaper,
                masked,
                brush: brush.clone(),
            }));
            Ok(brush)
        };
        if wallpaper {
            build().map(Background::plain)
        } else {
            self.with_host_backdrop(build)
        }
    }

    /// Dialogs inherit the base kind and theme only, and clip outside the graph.
    ///
    /// # Errors
    /// Returns an error if no live brush is available. The dialog then paints an opaque fill.
    pub fn dialog_background(&self, kind: BackdropKind, dark: bool) -> Result<Background> {
        try_effect(
            kind.window_backdrop(dark),
            MaterialTarget::Dialog,
            |material| {
                if material == Backdrop::LiquidGlass {
                    self.with_host_backdrop(|| {
                        self.resources
                            .frosted_glass(window_glass_veil(dark))
                            .map(|(brush, _)| brush)
                    })
                } else {
                    self.tinted(material, dark, false, false)
                }
            },
        )
    }
}

impl MaterialResources {
    /// Create a color brush without enabling the host backdrop.
    ///
    /// # Errors
    /// Returns the compositor error if a color brush cannot be created.
    pub fn solid(&self, color: Color) -> Result<Background> {
        self.compositor()
            .CreateColorBrushWithColor(color)?
            .cast()
            .map(Background::plain)
    }

    pub(super) fn tinted_brush(
        &self,
        backdrop: &CompositionBrush,
        luminosity: Color,
        tint: Color,
        mask: Option<&CompositionBrush>,
    ) -> Result<CompositionBrush> {
        let compositor = self.compositor();
        let effect = effect_brush(compositor, &self.tints, material_factory, mask)?;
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
}

fn update_colors(
    brush: &CompositionBrush,
    luminosity: Color,
    tint: Color,
    animate: bool,
) -> Result<()> {
    let effect: windows::UI::Composition::CompositionEffectBrush = brush.cast()?;
    let property = HSTRING::from("Color");
    for (name, color) in [("Luminosity", luminosity), ("Tint", tint)] {
        let source: CompositionColorBrush =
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
        animation.SetDuration(crate::composition::time_span(super::transition::DURATION))?;
        source.SetColor(color)?;
        source.StartAnimation(&property, &animation)?;
    }
    Ok(())
}
