//! System policy and ordered live-material fallback. The final opaque fill
//! belongs to the host (a color brush for a pane, a painted surface for a dialog).
use super::mica_fallback_channel;
use luciddesk_core::{Backdrop, BackdropKind};
use windows::UI::Color;
use windows::{UI::ViewManagement::UISettings, core::Result};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

/// Transient windows use opaque theme backgrounds on Windows 10.
#[must_use]
pub fn transient_backdrop_enabled() -> bool {
    !crate::composition::windows_before_11()
}

#[must_use]
pub fn is_live_material(kind: BackdropKind) -> bool {
    matches!(
        kind,
        BackdropKind::Mica
            | BackdropKind::MicaAlt
            | BackdropKind::Acrylic
            | BackdropKind::LiquidGlass
    )
}

/// Callers with change notifications may cache this until the next effects or
/// power change. A missing API is not evidence that the user disabled effects.
#[must_use]
pub fn effects_enabled(settings: Option<&UISettings>) -> bool {
    let advanced = settings.and_then(|settings| settings.AdvancedEffectsEnabled().ok());
    let mut power = SYSTEM_POWER_STATUS::default();
    let saver = unsafe { GetSystemPowerStatus(&raw mut power) != 0 && power.SystemStatusFlag == 1 };
    allow_effects(advanced, saver)
}

fn allow_effects(advanced: Option<bool>, saver: bool) -> bool {
    advanced.unwrap_or(true) && !saver
}

#[must_use]
pub fn uses_wallpaper(material: Backdrop) -> bool {
    matches!(material.base(), Backdrop::Mica | Backdrop::MicaAlt)
}

#[must_use]
pub fn acrylic_fallback(material: Backdrop) -> Backdrop {
    Backdrop::Acrylic.with_strength(material.strength().unwrap_or(50))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MaterialTarget {
    Pane,
    Dialog,
}

/// Only dialogs substitute acrylic for failed glass. Panes handle missing
/// refraction frames on the glass plate itself, without changing the selection.
///
/// # Errors
/// Propagates the last effect error when the host must paint its opaque fallback.
pub fn try_effect<T>(
    requested: Backdrop,
    target: MaterialTarget,
    mut build: impl FnMut(Backdrop) -> Result<T>,
) -> Result<T> {
    match build(requested) {
        Err(_)
            if uses_wallpaper(requested)
                || (target == MaterialTarget::Dialog
                    && requested.base() == Backdrop::LiquidGlass) =>
        {
            build(acrylic_fallback(requested))
        }
        result => result,
    }
}

/// Choose the opaque color for the original request even after a failed acrylic retry.
#[must_use]
pub fn fallback_color(material: Backdrop, dark: bool) -> Color {
    let channel = mica_fallback_channel(material, dark).unwrap_or(if dark { 44 } else { 249 });
    Color {
        A: 255,
        R: channel,
        G: channel,
        B: channel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL};

    #[test]
    fn advanced_effects_and_energy_saver_use_the_same_gate() {
        for advanced in [None, Some(true), Some(false)] {
            assert!(!allow_effects(advanced, true));
            assert_eq!(allow_effects(advanced, false), advanced != Some(false));
        }
        assert!(!is_live_material(BackdropKind::Solid));
        assert!(!is_live_material(BackdropKind::Translucent));
    }

    #[test]
    fn fallback_is_ordered_preserves_strength_and_never_retries_acrylic() {
        use MaterialTarget::{Dialog, Pane};
        let mica = Backdrop::Mica.with_strength(27);
        for target in [Pane, Dialog] {
            let mut attempts = Vec::new();
            let result = try_effect(mica, target, |material| {
                attempts.push(material);
                if material == mica {
                    Err(E_NOTIMPL.into())
                } else {
                    Ok(material)
                }
            })
            .unwrap();
            assert_eq!(result, Backdrop::Acrylic.with_strength(27));
            assert_eq!(attempts, [mica, result]);
            assert_eq!(try_effect(mica, target, Ok).unwrap(), mica);
        }
        for (requested, target, retry) in [
            (Backdrop::MicaAlt, Pane, true),
            (Backdrop::MicaAlt, Dialog, true),
            (Backdrop::LiquidGlass, Pane, false),
            (Backdrop::LiquidGlass, Dialog, true),
            (Backdrop::Acrylic, Pane, false),
            (Backdrop::Acrylic, Dialog, false),
        ] {
            let mut attempts = Vec::new();
            let result: Result<()> = try_effect(requested, target, |material| {
                attempts.push(material);
                Err(if attempts.len() == 1 {
                    E_NOTIMPL
                } else {
                    E_FAIL
                }
                .into())
            });
            assert_eq!(
                result.unwrap_err().code(),
                if retry { E_FAIL } else { E_NOTIMPL }
            );
            if retry {
                assert_eq!(attempts, [requested, Backdrop::Acrylic]);
            } else {
                assert_eq!(attempts, [requested]);
            }
        }
    }
}
