//! Encoding and validation of persisted appearance preferences.
use crate::StoreError;
use luciddesk_core::{Backdrop, Workspace};

fn encode_panel_text(text: luciddesk_core::PanelText) -> &'static str {
    match text {
        luciddesk_core::PanelText::Auto => "auto",
        luciddesk_core::PanelText::Light => "light",
        luciddesk_core::PanelText::Dark => "dark",
    }
}

pub(super) fn encode_pane_options(options: luciddesk_core::PaneOptions) -> String {
    use luciddesk_core::{AdaptiveText, TextShadow, TextShadowStyle};
    let shadow = match options.text_shadow {
        TextShadow::Auto => "auto",
        TextShadow::On => "on",
        TextShadow::Off => "off",
    };
    let shadow_style = match options.text_shadow_style {
        TextShadowStyle::Windows => "windows",
        TextShadowStyle::Soft => "soft",
    };
    let adaptive = match options.adaptive_text {
        AdaptiveText::Off => "off",
        AdaptiveText::Panel => "panel",
        AdaptiveText::Local => "local",
    };
    format!(
        "{}|{}|{}|{}|{}|{}|{shadow}|{adaptive}|{shadow_style}",
        options.corner_radius, options.border, options.snap,
        encode_panel_text(options.text), options.text_protection, options.grid_scale
    )
}

pub(super) fn workspace_preferences(
    workspace: &Workspace,
) -> Result<Vec<(&'static str, String)>, StoreError> {
    let mut values = vec![("pane_options", encode_pane_options(workspace.pane_options()))];
    if let Some((theme, backdrop)) = workspace.appearance() {
        let theme = match theme {
            luciddesk_core::PanelTheme::System => "system",
            luciddesk_core::PanelTheme::Light => "light",
            luciddesk_core::PanelTheme::Dark => "dark",
        };
        validate_backdrop(backdrop)?;
        let (kind, opacity, color) = encode_backdrop(backdrop);
        if let (Some(key), Some(strength)) = (backdrop.strength_key(), backdrop.strength()) {
            values.push((key, strength.to_string()));
        }
        if let Backdrop::Solid { color, opacity } = backdrop {
            values.push(("solid_style", format!("{color}|{opacity}")));
        }
        values.push((
            "appearance",
            format!(
                "{theme}|{kind}|{}|{}",
                opacity.unwrap_or(1.0),
                color.map(|v| v.to_string()).unwrap_or_default()
            ),
        ));
    }
    Ok(values)
}

pub(super) fn encode_backdrop(backdrop: Backdrop) -> (&'static str, Option<f32>, Option<u32>) {
    match backdrop {
        Backdrop::Tuned { material, strength } => (
            match material {
                luciddesk_core::TunableMaterial::LiquidGlass => "liquid_glass_tuned",
                luciddesk_core::TunableMaterial::Acrylic => "acrylic_tuned",
                luciddesk_core::TunableMaterial::Mica => "mica_tuned",
            },
            Some(f32::from(strength) / 100.0),
            None,
        ),
        Backdrop::Mica => ("mica", None, None),
        Backdrop::MicaAlt => ("mica_alt", None, None),
        Backdrop::LiquidGlass => ("liquid_glass", None, None),
        Backdrop::Acrylic => ("acrylic", None, None),
        Backdrop::Translucent { opacity } => ("translucent", Some(opacity), None),
        Backdrop::Solid { color, opacity } => ("solid", Some(opacity), Some(color)),
    }
}

fn validate_backdrop(backdrop: Backdrop) -> Result<(), StoreError> {
    match backdrop {
        Backdrop::Translucent { opacity } if !(0.0..=1.0).contains(&opacity) => {
            Err(StoreError::InvalidData("invalid backdrop opacity".into()))
        }
        Backdrop::Solid { opacity, .. } if !(0.0..=1.0).contains(&opacity) => {
            Err(StoreError::InvalidData("invalid backdrop opacity".into()))
        }
        Backdrop::Solid { color, .. } if color > 0xffffff => {
            Err(StoreError::InvalidData("invalid solid color".into()))
        }
        _ => Ok(()),
    }
}

pub(super) fn decode_backdrop(
    kind: &str,
    opacity: Option<f32>,
    color: Option<u32>,
) -> Result<Backdrop, StoreError> {
    let opacity = opacity.unwrap_or(0.86);
    if !(0.0..=1.0).contains(&opacity) {
        return Err(StoreError::InvalidData("invalid backdrop opacity".into()));
    }
    Ok(match kind {
        "liquid_glass_tuned" => Backdrop::LiquidGlass.with_strength((opacity * 100.0).round() as u8),
        "liquid_glass" => Backdrop::LiquidGlass,
        "acrylic_tuned" => Backdrop::Acrylic.with_strength((opacity * 100.0).round() as u8),
        "mica_tuned" => Backdrop::Mica.with_strength((opacity * 100.0).round() as u8),
        "mica" => Backdrop::Mica,
        "mica_alt" => Backdrop::MicaAlt,
        "acrylic" => Backdrop::Acrylic,
        "translucent" => Backdrop::Translucent { opacity },
        "solid" => {
            let color = color
                .filter(|v| *v <= 0xffffff)
                .ok_or_else(|| StoreError::InvalidData("invalid solid color".into()))?;
            Backdrop::Solid { color, opacity }
        }
        _ => return Err(StoreError::InvalidData(format!("unknown backdrop {kind}"))),
    })
}
