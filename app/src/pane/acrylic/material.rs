//! Material selection, brush reuse and ordered fallback.
use super::{Acrylic, effects, host, material_colors};
use luciddesk_core::Backdrop;
use std::sync::Arc;
use windows::{
    UI::{
        Color,
        Composition::{CompositionBrush, CompositionColorBrush},
    },
    core::{Interface, Result},
};

#[derive(Clone)]
pub(super) struct Background {
    pub(super) brush: CompositionBrush,
    pub(super) host: Option<Arc<host::HostBackdrop>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::pane) enum MaterialChange {
    Apply,
    Preview,
    Refract,
}

pub(super) fn solid_backdrop(tint: Color) -> Backdrop {
    Backdrop::Solid {
        color: u32::from_be_bytes([0, tint.R, tint.G, tint.B]),
        opacity: f32::from(tint.A) / 255.,
    }
}

impl Acrylic {
    /// Match what the pane actually displays, including the non-refracting
    /// glass tint, Mica's acrylic fallback and the opaque system fallback.
    pub(in crate::pane) fn ink_material(&self, material: Backdrop, dark: bool) -> Backdrop {
        let effective = match material.base() {
            Backdrop::LiquidGlass => self.glass_ink_material(),
            Backdrop::Acrylic | Backdrop::Mica | Backdrop::MicaAlt => {
                self.effect_uses_wallpaper().map(|wallpaper| {
                    if wallpaper {
                        material
                    } else {
                        Backdrop::Acrylic.with_strength(material.strength().unwrap_or(50))
                    }
                })
            }
            _ => Some(material),
        };
        effective.unwrap_or_else(|| solid_backdrop(effects::fallback_color(material, dark)))
    }

    pub(in crate::pane) fn set_material(&self, material: Backdrop, dark: bool, change: MaterialChange) -> Result<()> {
        #[cfg(test)]
        if self.fail_material_once.replace(false) {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        let preview = change == MaterialChange::Preview;
        let animate = !preview && self.animate_material();
        let background = if let Backdrop::Solid { color, opacity } = material {
            let color = Color {
                A: (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
                R: (color >> 16) as u8,
                G: (color >> 8) as u8,
                B: color as u8,
            };
            if preview {
                let current = self.target_brush.borrow().as_ref()
                    .and_then(|target| target.brush.cast::<CompositionColorBrush>().ok());
                if let Some(current) = current {
                    self.clear_transition()?;
                    current.SetColor(color)?;
                    self.target_material.set(Some(material));
                    self.glass.borrow_mut().take();
                    self.material_brush.borrow_mut().take();
                    return self.visible(true);
                }
            }
            self.solid_color(color)?
        } else {
            self.material_or_fallback(material, dark, animate)?
        };
        let keep_glass = if let Some(glass) = self.glass.borrow_mut().as_mut()
            && glass.brush == background.brush
        {
            // On a cold start keep the whole pane hidden. During a switch keep
            // the previous material and its host guard until the lens is ready.
            let entering = change == MaterialChange::Refract
                && self.target_brush.borrow().as_ref()
                    .is_none_or(|old| animate && old.brush != background.brush);
            if glass.defer_transition(self.hwnd, entering) {
                return Ok(());
            }
            true
        } else {
            false
        };
        self.replace_background(background, material.base(), animate)?;
        if !keep_glass {
            self.glass.borrow_mut().take();
        }
        self.visible(true)
    }

    fn solid_color(&self, color: Color) -> Result<Background> {
        self.material_brush.borrow_mut().take();
        Ok(Background {
            brush: self.runtime.compositor.CreateColorBrushWithColor(color)?.cast()?,
            host: None,
        })
    }

    fn material_or_fallback(&self, material: Backdrop, dark: bool, animate: bool) -> Result<Background> {
        let wallpaper = matches!(material.base(), Backdrop::Mica | Backdrop::MicaAlt);
        let requested = self.effect_brush(material, dark, wallpaper, animate);
        let result = match requested {
            Err(_) if wallpaper => {
                // Keep the requested strength without changing the persisted preference.
                self.effect_brush(
                    Backdrop::Acrylic.with_strength(material.strength().unwrap_or(50)),
                    dark,
                    false,
                    animate,
                )
            }
            result => result,
        };
        match result {
            Ok(brush) => Ok(brush),
            Err(error) => {
                crate::pane::render_trace(format_args!(
                    "hwnd={:?} opaque fallback: {error}",
                    self.hwnd
                ));
                // An unavailable backdrop/effect must remain opaque and legible.
                self.solid_color(effects::fallback_color(material, dark))
            }
        }
    }

    fn effect_brush(
        &self,
        material: Backdrop,
        dark: bool,
        wallpaper: bool,
        animate: bool,
    ) -> Result<Background> {
        if self.disable_backdrop || !self.effects_enabled() {
            return Err(windows::Win32::Foundation::E_NOTIMPL.into());
        }
        if material.base() == Backdrop::LiquidGlass {
            let strength = material.strength().unwrap_or(50);
            if self.floating_glass.is_some() {
                let mut slot = self.host_backdrop.borrow_mut();
                let host = match slot.upgrade() {
                    Some(host) => host,
                    None => {
                        let host = Arc::new(host::HostBackdrop::enable(self.hwnd)?);
                        *slot = Arc::downgrade(&host);
                        host
                    }
                };
                let brush = self.glass_brush(strength, dark)?;
                return Ok(Background {
                    brush,
                    host: Some(host),
                });
            }
            let brush = self.glass_brush(strength, dark)?;
            return Ok(Background { brush, host: None });
        }
        #[cfg(test)]
        if if wallpaper {
            self.unavailable_backdrops.get().0
        } else {
            self.unavailable_backdrops.get().1
        } {
            return Err(windows::Win32::Foundation::E_NOTIMPL.into());
        }
        let compositor = &self.runtime.compositor;
        let (luminosity, tint) = material_colors(material, dark);
        let host = if wallpaper {
            None
        } else {
            let mut slot = self.host_backdrop.borrow_mut();
            let host = match slot.upgrade() {
                Some(host) => host,
                None => {
                    let host = Arc::new(host::HostBackdrop::enable(self.hwnd)?);
                    *slot = Arc::downgrade(&host);
                    host
                }
            };
            Some(host)
        };
        let mut cached = self.material_brush.borrow_mut();
        if let Some((old_wallpaper, brush)) = cached.as_ref()
            && *old_wallpaper == wallpaper
        {
            effects::update_colors(brush, luminosity, tint, animate)?;
            return Ok(Background { brush: brush.clone(), host });
        }
        let backdrop: CompositionBrush = if wallpaper {
            self.runtime.wallpaper_backdrop()?
        } else {
            compositor.CreateHostBackdropBrush()?.cast()?
        };
        let brush = if self.mask_in_effect {
            let mut factory = self.runtime.masked_material_factory.borrow_mut();
            if factory.is_none() {
                *factory = Some(effects::masked_factory(compositor)?);
            }
            let opaque = self.runtime.opaque_mask()?;
            effects::masked_brush(
                compositor,
                factory.as_ref().unwrap(),
                &backdrop,
                luminosity,
                tint,
                &opaque,
            )?
        } else {
            let mut factory = self.runtime.material_factory.borrow_mut();
            if factory.is_none() {
                *factory = Some(effects::factory(compositor)?);
            }
            effects::brush(
                compositor,
                factory.as_ref().unwrap(),
                &backdrop,
                luminosity,
                tint,
            )?
        };
        *cached = Some((wallpaper, brush.clone()));
        Ok(Background { brush, host })
    }
}
