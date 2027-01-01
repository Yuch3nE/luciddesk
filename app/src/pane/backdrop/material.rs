//! Pane-specific material selection, preview and refraction readiness.
use super::PaneBackdrop;
use luciddesk_core::Backdrop;
use luciddesk_window::materials::{self, Background, MaterialTarget, solid_backdrop};
use windows::{UI::Color, core::Result};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::pane) enum MaterialChange {
    Apply,
    Preview,
    Refract,
}

impl PaneBackdrop {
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
                        materials::acrylic_fallback(material)
                    }
                })
            }
            _ => Some(material),
        };
        effective.unwrap_or_else(|| solid_backdrop(materials::fallback_color(material, dark)))
    }

    pub(in crate::pane) fn set_material(
        &self,
        material: Backdrop,
        dark: bool,
        change: MaterialChange,
    ) -> Result<()> {
        #[cfg(test)]
        if self.fail_material_once.replace(false) {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        let preview = change == MaterialChange::Preview;
        let animate = !preview && self.animate_material();
        let background = if let Backdrop::Solid { color, opacity } = material {
            if preview && self.tree.transition().preview_solid(color, opacity)? {
                self.glass.borrow_mut().take();
                self.material_host.clear_tint();
                return self.visible(true);
            }
            self.solid_color(materials::solid_color(color, opacity))?
        } else {
            self.material_or_fallback(material, dark, animate)?
        };
        let keep_glass = if let Some(glass) = self.glass.borrow_mut().as_mut()
            && glass.plate.brush() == &background.brush
        {
            // On a cold start keep the whole pane hidden. During a switch keep
            // the previous material and its host guard until the lens is ready.
            let entering = change == MaterialChange::Refract
                && self
                    .tree
                    .transition()
                    .target_brush()
                    .is_none_or(|old| animate && old != background.brush);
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

    pub(super) fn animate_material(&self) -> bool {
        if self.tree.transition().target_material().is_none()
            || !self.effects_enabled()
            || self.disable_backdrop
        {
            return false;
        }
        #[cfg(test)]
        if let Some(enabled) = self.animations_override.get() {
            return enabled;
        }
        self.ui_settings
            .as_ref()
            .is_some_and(|settings| settings.AnimationsEnabled().unwrap_or(false))
    }

    pub(super) fn replace_background(
        &self,
        next: Background,
        material: Backdrop,
        animate: bool,
    ) -> Result<()> {
        let rim = self
            .glass
            .borrow()
            .as_ref()
            .filter(|glass| {
                animate
                    && self.tree.transition().target_brush().as_ref() == Some(glass.plate.brush())
            })
            .map(|glass| glass.plate.rim().clone());
        self.tree
            .transition()
            .replace(next, material, animate, rim, |error| {
                crate::pane::render_trace(format_args!("material transition unavailable: {error}"));
            })
    }

    fn solid_color(&self, color: Color) -> Result<Background> {
        self.material_host.clear_tint();
        self.tree.resources().solid(color)
    }

    fn material_or_fallback(
        &self,
        material: Backdrop,
        dark: bool,
        animate: bool,
    ) -> Result<Background> {
        let result = if self.disable_backdrop || !self.effects_enabled() {
            Err(windows::Win32::Foundation::E_NOTIMPL.into())
        } else {
            materials::try_effect(material, MaterialTarget::Pane, |candidate| {
                self.effect_brush(candidate, dark, animate)
            })
        };
        match result {
            Ok(brush) => Ok(brush),
            Err(error) => {
                crate::pane::render_trace(format_args!(
                    "hwnd={:?} opaque fallback: {error}",
                    self.hwnd
                ));
                // An unavailable backdrop/effect must remain opaque and legible.
                self.solid_color(materials::fallback_color(material, dark))
            }
        }
    }

    fn effect_brush(&self, material: Backdrop, dark: bool, animate: bool) -> Result<Background> {
        if material.base() == Backdrop::LiquidGlass {
            let glass = || self.glass_brush(material.strength().unwrap_or(50), dark);
            return if self.floating_glass.is_some() {
                self.material_host.with_host_backdrop(glass)
            } else {
                glass().map(Background::plain)
            };
        }
        #[cfg(test)]
        if if materials::uses_wallpaper(material) {
            self.unavailable_backdrops.get().0
        } else {
            self.unavailable_backdrops.get().1
        } {
            return Err(windows::Win32::Foundation::E_NOTIMPL.into());
        }
        self.material_host.tinted(
            material,
            dark,
            self.tree.transition().mask_in_effect(),
            animate,
        )
    }
}
