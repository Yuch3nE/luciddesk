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
        let panel_theme = workspace.panel_theme_override().map_or("app", luciddesk_core::PanelTheme::as_str);
        values.push(("panel_theme", panel_theme.to_owned()));
        let theme = theme.as_str();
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
                color.map_or_else(String::new, |v| v.to_string())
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

const MAX_RGB: u32 = 0x00ff_ffff;

fn validate_backdrop(backdrop: Backdrop) -> Result<(), StoreError> {
    match backdrop {
        Backdrop::Translucent { opacity } if !(0.0..=1.0).contains(&opacity) => {
            Err(StoreError::InvalidData("invalid backdrop opacity".into()))
        }
        Backdrop::Solid { opacity, .. } if !(0.0..=1.0).contains(&opacity) => {
            Err(StoreError::InvalidData("invalid backdrop opacity".into()))
        }
        Backdrop::Solid { color, .. } if color > MAX_RGB => {
            Err(StoreError::InvalidData("invalid solid color".into()))
        }
        _ => Ok(()),
    }
}

/// The database stores a fraction, while the workspace and TOML use whole percentages.
pub(super) fn rounded_strength(percent: f64) -> Result<u8, StoreError> {
    if !(0.0..=100.0).contains(&percent) {
        return Err(StoreError::InvalidData("invalid material strength".into()));
    }
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "rounded value is in 0..=100")]
    let strength = percent.round() as u8;
    Ok(strength)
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
    let tuned = |material: Backdrop| {
        rounded_strength(f64::from(opacity * 100.0)).map(|strength| material.with_strength(strength))
    };
    Ok(match kind {
        "liquid_glass_tuned" => tuned(Backdrop::LiquidGlass)?,
        "liquid_glass" => Backdrop::LiquidGlass,
        "acrylic_tuned" => tuned(Backdrop::Acrylic)?,
        "mica_tuned" => tuned(Backdrop::Mica)?,
        "mica" => Backdrop::Mica,
        "mica_alt" => Backdrop::MicaAlt,
        "acrylic" => Backdrop::Acrylic,
        "translucent" => Backdrop::Translucent { opacity },
        "solid" => {
            let color = color
                .filter(|v| *v <= MAX_RGB)
                .ok_or_else(|| StoreError::InvalidData("invalid solid color".into()))?;
            Backdrop::Solid { color, opacity }
        }
        _ => return Err(StoreError::InvalidData(format!("unknown backdrop {kind}"))),
    })
}
