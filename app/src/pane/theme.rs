//! Neutral desktop selection; folder-view themes use a different, blue selection.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

/// Local surfaces only: never fill the pane body with these colors.
pub(super) struct MaterialChrome {
    pub tab_active: windows_canvas::ColorF,
    pub tab_hover: windows_canvas::ColorF,
    pub tab_inactive: windows_canvas::ColorF,
    pub tab_incoming: windows_canvas::ColorF,
    pub card: windows_canvas::ColorF,
    pub card_border: windows_canvas::ColorF,
}

pub(super) fn tab_surface_dark(backdrop: luciddesk_core::Backdrop, dark: bool) -> bool {
    if let luciddesk_core::Backdrop::Solid { color, .. } = backdrop {
        luminance(luciddesk_window::control_style::Palette::unpack_rgb(color)) < 0.179
    } else {
        dark
    }
}

pub(super) fn material_chrome(backdrop: luciddesk_core::Backdrop, dark: bool) -> MaterialChrome {
    use luciddesk_core::Backdrop;
    use windows_canvas::ColorF;
    let strength = f32::from(backdrop.strength().unwrap_or(50)) / 100.0;
    // Retain a modest local surface at minimum strength for text and selection;
    // borders may fade completely. At 50 the material's reference alpha is used.
    let surface = |reference: f32| {
        if strength <= 0.5 {
            reference * (0.3 + 1.4 * strength)
        } else {
            reference + (1.0 - reference) * (strength - 0.5) * 0.5
        }
    };
    let (card, edge) = match backdrop.base() {
        Backdrop::Acrylic | Backdrop::LiquidGlass => (if dark { 0.22 } else { 0.44 }, if dark { 0.18 } else { 0.16 }),
        Backdrop::Mica => (if dark { 0.30 } else { 0.50 }, 0.10),
        Backdrop::MicaAlt => (if dark { 0.45 } else { 0.70 }, if dark { 0.13 } else { 0.12 }),
        _ => (if dark { 0.65 } else { 0.72 }, if dark { 0.14 } else { 0.16 }),
    };
    let channel = if dark { 58.0 / 255.0 } else { 1.0 };
    let fill = |alpha| ColorF::new(channel, channel, channel, alpha);
    let coverage = match backdrop {
        Backdrop::Solid { opacity, .. } | Backdrop::Translucent { opacity } => {
            opacity.clamp(0.0, 1.0)
        }
        _ => strength * 2.0,
    };
    let edge_channel = if dark { 0.6 } else { 0.0 };
    // Use one subtle selection baseline with small material-specific corrections.
    // Material strength changes the cue gently; transparent panels still retain it.
    let tab_dark = tab_surface_dark(backdrop, dark);
    let tab_base = if tab_dark { 0.10 } else { 0.068 };
    let tab_peak = match backdrop.base() {
        Backdrop::LiquidGlass => if tab_dark { 0.13 } else { 0.16 },
        Backdrop::Acrylic => tab_base * 1.08,
        Backdrop::Mica => tab_base,
        Backdrop::MicaAlt => tab_base * 1.04,
        Backdrop::Translucent { .. } => tab_base * 1.12,
        _ => tab_base * 0.96,
    };
    let strength_weight = match backdrop {
        Backdrop::Solid { opacity, .. } | Backdrop::Translucent { opacity } => {
            0.9 + opacity.clamp(0.0, 1.0) * 0.1
        }
        _ if backdrop.strength().is_some() => 0.9 + strength * 0.2,
        _ => 1.0,
    };
    let tab_alpha = tab_peak * strength_weight;
    // A single gray wash lifts dark wallpaper and shades bright wallpaper,
    // even when the glass theme and the photo have opposite tones.
    let tab_channel = match (backdrop.base(), tab_dark) {
        (Backdrop::LiquidGlass, true) => 0.72,
        (Backdrop::LiquidGlass, false) => 0.58,
        (_, true) => 1.0,
        (_, false) => 0.0,
    };
    let tab_fill = |alpha| ColorF::new(tab_channel, tab_channel, tab_channel, alpha);
    MaterialChrome {
        tab_active: tab_fill(tab_alpha),
        tab_hover: tab_fill(tab_alpha * 0.4),
        tab_inactive: tab_fill(tab_alpha * 0.12),
        tab_incoming: tab_fill(tab_alpha * 0.65),
        card: fill(surface(card)),
        card_border: ColorF::new(
            edge_channel,
            edge_channel,
            edge_channel,
            edge * (0.35 + 0.65 * coverage),
        ),
    }
}

/// WinUI 3 Common_themeresources_any.xaml semantic stroke resources.
/// Self-drawn desktop panes use SurfaceStrokeColorDefault, not a second DWM frame.
fn stroke_color(argb: u32, opacity: f32) -> windows_canvas::ColorF {
    windows_canvas::ColorF::new(
        ((argb >> 16) & 255) as f32 / 255.0,
        ((argb >> 8) & 255) as f32 / 255.0,
        (argb & 255) as f32 / 255.0,
        ((argb >> 24) & 255) as f32 / 255.0 * opacity,
    )
}

fn stroke_opacity(backdrop: luciddesk_core::Backdrop) -> f32 {
    use luciddesk_core::Backdrop;
    match backdrop {
        // Preserve a crisp hairline on low-opacity Solid/Translucent panels when
        // the user explicitly keeps borders enabled, while still reaching 0 at 0%.
        Backdrop::Solid { opacity, .. } | Backdrop::Translucent { opacity } => {
            opacity.clamp(0.0, 1.0).powf(0.55)
        }
        _ => (f32::from(backdrop.strength().unwrap_or(50)) / 50.0).min(1.0),
    }
}

/// Keep adjacent pane edges close in contrast. Only the stroke opacity
/// varies vertically, with a slightly lighter top in dark mode and firmer
/// separation in light mode so bright panels stay crisp over light wallpapers.
pub(super) fn panel_border_gradient(
    light_text: bool,
    backdrop: luciddesk_core::Backdrop,
) -> luciddesk_window::control_style::ElevationGradient {
    // Liquid Glass renders its own razor-sharp 1px specular edge rim; keep the
    // D2D fallback hairline whisper-light so it never doubles up on the crest.
    let glass_scale = if backdrop.base() == luciddesk_core::Backdrop::LiquidGlass {
        0.15
    } else {
        1.0
    };
    let opacity = stroke_opacity(backdrop) * glass_scale;
    let (ink, top, mid, bottom) = if light_text {
        (1.0, 0.14, 0.10, 0.09)
    } else {
        (0.0, 0.13, 0.15, 0.18)
    };
    let stroke = |alpha: f32| [ink, ink, ink, alpha * opacity];
    luciddesk_window::control_style::ElevationGradient {
        top: stroke(top),
        mid: stroke(mid),
        bottom: stroke(bottom),
        stop: 0.5,
    }
}

pub(super) fn settings_border_gradient(
    dark: bool,
    backdrop: luciddesk_core::Backdrop,
) -> luciddesk_window::control_style::ElevationGradient {
    // Floating Liquid Glass draws its own 1px crystal rim in glass.rs;
    // keep the D2D fallback stroke whisper-light to avoid double borders.
    let glass_scale = if backdrop.base() == luciddesk_core::Backdrop::LiquidGlass {
        0.15
    } else {
        1.0
    };
    luciddesk_window::control_style::panel_border_gradient(
        dark,
        stroke_opacity(backdrop) * glass_scale,
    )
}

pub(super) fn panel_divider(
    dark: bool,
    backdrop: luciddesk_core::Backdrop,
) -> windows_canvas::ColorF {
    let argb = if backdrop.base() == luciddesk_core::Backdrop::LiquidGlass {
        if dark { 0x1cffffff } else { 0x18000000 }
    } else if dark {
        0x15ffffff
    } else {
        0x0f000000
    };
    stroke_color(argb, stroke_opacity(backdrop))
}

/// Attenuation factor for adaptive text shadows when a D2D contrast scrim is
/// already drawn on top of the backdrop (the refraction readback does not see
/// the D2D scrim, so scale down to avoid piling heavy shadows onto a dark veil).
pub(super) fn adaptive_shadow_scale(text_protection: bool, scrim: f32) -> f32 {
    if text_protection && scrim > 0.0 {
        (1.0 - scrim * 1.4).clamp(0.45, 1.0)
    } else {
        1.0
    }
}

/// Neutral black coverage for text drawn directly on a light surface.
/// The secondary level matches the control palette's #434343 on white.
pub(super) const DARK_INK_SECONDARY_ALPHA: f32 = 0.74;
pub(super) const DARK_INK_HINT_ALPHA: f32 = 0.68;

/// Keep secondary text readable over the shifting colors behind Liquid Glass.
pub(super) const GLASS_SECONDARY_ALPHA: f32 = 0.80;
pub(super) const GLASS_HINT_ALPHA: f32 = 0.74;

/// Manual shadows stay softer behind dark ink.
pub(in crate::pane) const DARK_INK_SHADOW_SCALE: f32 = 0.34;

/// Resolve after the ink animation and separately for each half of a split
/// label. Only Auto supplies a sample. A held or fading sample must never
/// turn into a white halo when the glyphs switch to dark ink.
pub(super) fn glyph_shadow_opacity(
    default_light: bool,
    default_opacity: f32,
    ink: f32,
    sampled: Option<f32>,
) -> f32 {
    if let Some(local) = sampled {
        return local * (2.0 * ink - 1.0).clamp(0.0, 1.0);
    }
    let scale = |tone: f32| DARK_INK_SHADOW_SCALE + (1.0 - DARK_INK_SHADOW_SCALE) * tone;
    let base = if default_light { default_opacity } else { default_opacity / DARK_INK_SHADOW_SCALE };
    base * scale(ink.clamp(0.0, 1.0))
}

/// Coordinated non-adaptive / fallback text shadow opacity for panels and search:
/// - Scales with backdrop density via [`TextShadow::opacity`].
/// - Attenuates automatic shadow when contrast backing (`text_protection`) is active.
/// - Reserve white shadows behind dark ink for explicit On mode.
pub(super) fn panel_shadow_opacity(
    mode: luciddesk_core::TextShadow,
    backdrop: luciddesk_core::Backdrop,
    light_text: bool,
    text_protection: bool,
    scrim: f32,
) -> f32 {
    if mode == luciddesk_core::TextShadow::Auto && !light_text {
        return 0.0;
    }
    let base = mode.opacity(backdrop);
    if base <= 0.0 {
        return 0.0;
    }
    let polarity = if light_text { 1.0 } else { DARK_INK_SHADOW_SCALE };
    let backing = if mode == luciddesk_core::TextShadow::Auto && text_protection && scrim > 0.0 {
        (1.0 - scrim * 1.65).clamp(0.35, 1.0)
    } else {
        1.0
    };
    base * polarity * backing
}

/// Content-only colors. Never changes the material's theme or samples the desktop.
pub struct PanelContrast {
    pub light_text: bool,
    pub scrim: f32,
}

impl PanelContrast {
    pub(super) fn detail_alpha(&self, glass: bool) -> f32 {
        match (self.light_text, glass) {
            (true, true) => 0.78,
            (true, false) => 0.64,
            (false, true) => GLASS_SECONDARY_ALPHA,
            (false, false) => DARK_INK_SECONDARY_ALPHA,
        }
    }

    pub fn ink(&self) -> f32 {
        if self.light_text { 1.0 } else { 0.0 }
    }
    pub fn base(&self) -> f32 {
        if self.light_text { 0.0 } else { 1.0 }
    }

    /// Only an opaque, visible solid has a known color independent of the wallpaper.
    /// Include the protection scrim at its current animation opacity.
    pub(super) fn control_palette(
        &self,
        surface: Option<luciddesk_core::Backdrop>,
    ) -> luciddesk_window::control_style::Palette {
        use luciddesk_window::control_style::{Palette, mix_rgb};
        let palette = Palette::for_theme(self.light_text);
        if let Some(luciddesk_core::Backdrop::Solid { color, opacity }) = surface
            && opacity >= 1.0
        {
            let scrim = if self.light_text { 0x000000 } else { 0xffffff };
            palette.with_background(mix_rgb(color, scrim, self.scrim))
        } else {
            palette
        }
    }
}

/// The last painted area and target, shared by desktop and search panes.
/// Compare incoming samples with that target, not with an in-flight fade.
#[derive(Default)]
pub(super) struct ProtectionScrim {
    bounds: [f32; 4],
    light_text: bool,
    base: f32,
    target: f32,
}

impl ProtectionScrim {
    pub(super) fn target(&self) -> f32 {
        self.target
    }

    fn resolve(&self, sample: Option<&super::acrylic::refraction::Sample>) -> f32 {
        if self.base > 0.0 && let Some(sample) = sample {
            let worst = sample.worst_rgb(self.bounds, self.light_text);
            return protect_glass_scrim(self.base, worst, self.light_text);
        }
        self.base
    }

    pub(super) fn update(
        &mut self,
        enabled: bool,
        contrast: &PanelContrast,
        bounds: [f32; 4],
        sample: Option<&super::acrylic::refraction::Sample>,
    ) -> f32 {
        self.bounds = bounds;
        self.light_text = contrast.light_text;
        self.base = if enabled { contrast.scrim } else { 0.0 };
        self.target = self.resolve(sample);
        self.target
    }

    pub(super) fn needs_repaint(&self, sample: Option<&super::acrylic::refraction::Sample>) -> bool {
        (self.resolve(sample) - self.target).abs() > 0.015
    }
}

#[inline]
fn luminance(rgb: [f32; 3]) -> f32 {
    luciddesk_window::control_style::relative_luminance_f32(rgb)
}

fn solve_scrim(worst: [f32; 3], light: bool, target_contrast: f32) -> f32 {
    let contrast = |alpha: f32| {
        let background =
            luminance(worst.map(|c| c * (1.0 - alpha) + if light { 0.0 } else { alpha }));
        if light {
            1.05 / (background + 0.05)
        } else {
            (background + 0.05) / 0.05
        }
    };
    if contrast(0.0) >= target_contrast {
        return 0.0;
    }
    let (mut lower, mut upper) = (0.0, 1.0);
    for _ in 0..16 {
        let mid = (lower + upper) * 0.5;
        if contrast(mid) >= target_contrast {
            upper = mid;
        } else {
            lower = mid;
        }
    }
    upper
}

/// Keep Liquid Glass's light frosted veil on ordinary wallpapers while ensuring
/// WCAG AA (4.5:1) minimum contrast when a panel sits over an extreme opposite
/// wallpaper patch (e.g. Dark theme + clear glass over pure white wallpaper).
pub(super) fn protect_glass_scrim(base_scrim: f32, worst_rgb: [f32; 3], light_text: bool) -> f32 {
    base_scrim.max(solve_scrim(worst_rgb, light_text, 4.5))
}

pub fn panel_contrast(
    backdrop: luciddesk_core::Backdrop,
    dark: bool,
    mode: luciddesk_core::PanelText,
    native: bool,
) -> PanelContrast {
    use luciddesk_core::{Backdrop, PanelText};
    let forced = match mode {
        PanelText::Auto => None,
        PanelText::Light => Some(true),
        PanelText::Dark => Some(false),
    };
    // Standard material recipes already provide a stable theme-colored base.
    // Add protection for custom transparency/strength and manual overrides.
    if !native
        || (backdrop.base() != Backdrop::LiquidGlass && !matches!(
            backdrop,
            Backdrop::Solid { .. } | Backdrop::Translucent { .. }
        ) && backdrop.strength().unwrap_or(50) >= 50
            && forced.is_none_or(|light| light == dark))
    {
        return PanelContrast {
            light_text: forced.unwrap_or(dark),
            scrim: 0.0,
        };
    }
    if backdrop.base() == Backdrop::LiquidGlass {
        let light = forced.unwrap_or(dark);
        let strength = backdrop.strength().unwrap_or(50);
        // When the user explicitly forces opposite-polarity text (e.g. white text
        // on a Light glass theme), thicker glass tint works *against* the text
        // instead of helping it. Solve against the actual worst-case glass tint.
        if light != dark {
            let alpha = super::acrylic::glass_tint_alpha(strength, dark);
            let tint = if dark {
                [0.048, 0.060, 0.088]
            } else {
                [0.976, 0.984, 0.998]
            };
            let worst = if light {
                tint.map(|c| c * alpha + 1.0 - alpha)
            } else {
                tint.map(|c| c * alpha)
            };
            return PanelContrast {
                light_text: light,
                scrim: solve_scrim(worst, light, 7.0),
            };
        }
        // Higher Liquid Glass strength already carries a thicker same-polarity
        // base tint, so keep the baseline backing translucent and let
        // `protect_glass_scrim` deepen it dynamically only over extreme wallpapers.
        let scrim = if light {
            super::acrylic::glass_strength_ramp(strength, 0.32, 0.22, 0.10)
        } else {
            super::acrylic::glass_strength_ramp(strength, 0.36, 0.26, 0.12)
        };
        return PanelContrast { light_text: light, scrim };
    }
    let (low, high, nominal) = if let Backdrop::Solid { color, opacity } = backdrop {
        let rgb = [
            (color >> 16 & 255) as f32 / 255.0,
            (color >> 8 & 255) as f32 / 255.0,
            (color & 255) as f32 / 255.0,
        ];
        let alpha = opacity.clamp(0.0, 1.0);
        (
            rgb.map(|c| c * alpha),
            rgb.map(|c| c * alpha + 1.0 - alpha),
            rgb,
        )
    } else {
        // Estimate how far a weakened native recipe can depart from its theme
        // base. This changes continuously with strength, rather than jumping
        // from a full scrim to none at the default value. Solid colors above
        // use exact compositing bounds; native effects remain an estimate.
        let base = if dark { 32.0 / 255.0 } else { 243.0 / 255.0 };
        let coverage = (f32::from(backdrop.strength().unwrap_or(0)) / 50.0).min(1.0);
        (
            [base * coverage; 3],
            [base * coverage + 1.0 - coverage; 3],
            [base; 3],
        )
    };
    let light = forced.unwrap_or_else(|| luminance(nominal) < 0.179);
    let worst = if light { high } else { low };
    // Leave contrast headroom for secondary text and selection fills, including
    // black/white content behind a transparent solid material.
    PanelContrast {
        light_text: light,
        scrim: solve_scrim(worst, light, 7.0),
    }
}

/// Both pane hosts keep the resolved theme in the model between paints.
pub(super) fn handle_pane_message(
    hwnd: windows_sys::Win32::Foundation::HWND,
    message: u32,
    surface: Option<&super::composition::Surface>,
    model: &std::cell::RefCell<super::GroupModel>,
) -> Option<isize> {
    handle_system_message(hwnd, message, surface, || {
        super::assets::invalidate_font();
        model.borrow_mut().refresh_theme();
    })
}

pub(super) fn handle_system_message(
    hwnd: windows_sys::Win32::Foundation::HWND,
    message: u32,
    surface: Option<&super::composition::Surface>,
    refresh_theme: impl FnOnce(),
) -> Option<isize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        WM_FONTCHANGE, WM_POWERBROADCAST, WM_SETTINGCHANGE, WM_THEMECHANGED,
    };

    match message {
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_FONTCHANGE => {
            if message == WM_SETTINGCHANGE {
                luciddesk_window::controls::motion::refresh_animations_enabled();
            }
            if matches!(message, WM_SETTINGCHANGE | WM_THEMECHANGED) {
                luciddesk_window::control_style::refresh_system_accent();
            }
            refresh_theme();
        }
        WM_POWERBROADCAST | super::composition::SYSTEM_EFFECTS_CHANGED => {}
        _ => return None,
    }
    if let Some(surface) = surface {
        surface.effects_changed();
    }
    super::window::common::invalidate(hwnd);
    Some(isize::from(message == WM_POWERBROADCAST))
}

pub(super) fn set_message_appearance(theme: luciddesk_core::PanelTheme, backdrop: luciddesk_core::Backdrop) {
    use luciddesk_core::PanelTheme;
    luciddesk_window::set_message_theme(match theme {
        PanelTheme::System => None,
        PanelTheme::Dark => Some(true),
        PanelTheme::Light => Some(false),
    });
    luciddesk_window::set_message_backdrop(backdrop.kind());
}

pub fn is_dark(theme: luciddesk_core::PanelTheme) -> bool {
    match theme {
        luciddesk_core::PanelTheme::Dark => true,
        luciddesk_core::PanelTheme::Light => false,
        luciddesk_core::PanelTheme::System => {
            use windows::UI::ViewManagement::{UIColorType, UISettings};
            UISettings::new()
                .and_then(|s| s.GetColorValue(UIColorType::Foreground))
                .map_or(true, |c| {
                    u32::from(c.R) + u32::from(c.G) + u32::from(c.B) > 384
                })
        }
    }
}

/// Fits the highlight to icon and measured label, excluding the inter-row gap.
pub fn selection_height(icon_size: f32, text_height: f32, cell_height: f32) -> f32 {
    (icon_size + super::layout::LABEL_OFFSET + 1.0 + text_height).min(cell_height - 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_tab_fill_follows_color_instead_of_application_theme() {
        use luciddesk_core::Backdrop;
        for (color, light_fill) in [(0x000000, true), (0x202020, true),
            (0x24364b, true), (0x0000ff, true), (0xffffff, false),
            (0xe9edf2, false), (0xffff00, false), (0x808080, false)] {
            for opacity in [0.0, 0.5, 0.85, 1.0] {
                let material = Backdrop::Solid { color, opacity };
                let light = material_chrome(material, false);
                let dark = material_chrome(material, true);
                for (a, b) in [(light.tab_active, dark.tab_active), (light.tab_hover, dark.tab_hover),
                    (light.tab_incoming, dark.tab_incoming)] {
                    assert_eq!([a.r, a.g, a.b, a.a], [b.r, b.g, b.b, b.a]);
                    assert_eq!(a.r, if light_fill { 1.0 } else { 0.0 });
                }
                assert!(light.tab_active.a > light.tab_hover.a);
            }
        }
    }

    #[test]
    fn tab_material_changes_keep_selection_weight_consistent() {
        use luciddesk_core::Backdrop;
        for dark in [false, true] {
            for strength in [0, 50, 100] {
                let alphas: Vec<_> = [Backdrop::Acrylic, Backdrop::Mica,
                    Backdrop::MicaAlt, Backdrop::solid_default(dark)]
                    .into_iter().map(|material| material_chrome(material.with_strength(strength), dark).tab_active.a)
                    .collect();
                let low = alphas.iter().copied().fold(f32::INFINITY, f32::min);
                let high = alphas.iter().copied().fold(0.0_f32, f32::max);
                assert!(high / low < 1.3, "switching materials should not change selection weight abruptly");
            }
            for opacity in [0.0, 0.25, 0.5, 0.85, 1.0] {
                let selected = material_chrome(Backdrop::Solid {
                    color: if dark { 0x202020 } else { 0xe9edf2 }, opacity,
                }, dark).tab_active;
                let range = if dark { 0.086..=0.10 } else { 0.058..=0.068 };
                assert!(range.contains(&selected.a));
            }
        }
    }

    #[test]
    fn tab_selection_contrasts_with_light_and_dark_materials() {
        use luciddesk_core::Backdrop;
        for dark in [false, true] {
            for material in [Backdrop::Acrylic, Backdrop::Mica, Backdrop::MicaAlt,
                Backdrop::solid_default(dark), Backdrop::Translucent { opacity: 0.86 }] {
                for strength in [0, 50, 100] {
                    let chrome = material_chrome(material.with_strength(strength), dark);
                    let background = if dark { 0.14 } else { 0.94 };
                    let composite = |color: windows_canvas::ColorF| color.r * color.a + background * (1.0 - color.a);
                    let selected = composite(chrome.tab_active);
                    let hovered = composite(chrome.tab_hover);
                    assert!((selected - background).abs() > 0.05);
                    assert!((selected - hovered).abs() > 0.03);
                    assert_eq!(selected > background, dark);
                }
            }
        }
    }

    #[test]
    fn chrome_keeps_selection_visible_and_adapts_to_material_strength() {
        use luciddesk_core::Backdrop;
        for dark in [false, true] {
            let mica = material_chrome(Backdrop::Mica, dark);
            let alt = material_chrome(Backdrop::MicaAlt, dark);
            assert!(alt.tab_active.a > mica.tab_active.a);
            assert!(alt.card.a > mica.card.a);
            for material in [Backdrop::Acrylic, Backdrop::Mica] {
                let mut previous = None;
                for strength in 0..=100 {
                    let chrome = material_chrome(material.with_strength(strength), dark);
                    assert!(chrome.tab_active.a > chrome.tab_incoming.a);
                    assert!(chrome.tab_incoming.a > chrome.tab_inactive.a);
                    assert!(chrome.tab_active.a > chrome.tab_hover.a);
                    assert!(chrome.tab_hover.a > chrome.tab_inactive.a);
                    assert!(chrome.card_border.a > 0.0);
                    let current = [chrome.tab_active.a, chrome.card.a];
                    assert!(current.iter().all(|a| (0.0..=1.0).contains(a)));
                    if let Some(previous) = previous {
                        for (now, before) in current.into_iter().zip(previous) {
                            assert!(now >= before);
                        }
                    }
                    previous = Some(current);
                }
            }
        }
    }

    #[test]
    fn border_follows_background_opacity_and_material_strength() {
        use luciddesk_core::Backdrop;
        let full = panel_border_gradient(
            true,
            Backdrop::Solid {
                color: 0x123456,
                opacity: 1.0,
            },
        );
        for opacity in [0.0_f32, 0.25, 0.5, 1.0] {
            let border = panel_border_gradient(
                true,
                Backdrop::Solid {
                    color: 0x123456,
                    opacity,
                },
            );
            assert!((border.top[3] - full.top[3] * opacity.powf(0.55)).abs() < 0.00001);
            assert_eq!(&border.top[..3], &full.top[..3]);
        }
        for material in [Backdrop::Acrylic, Backdrop::Mica] {
            let alphas: Vec<_> = (0..=100)
                .map(|strength| panel_border_gradient(true, material.with_strength(strength)).top[3])
                .collect();
            assert!(alphas.iter().all(|alpha| (0.0..=1.0).contains(alpha)));
            assert!(alphas.is_sorted());
            assert_eq!(alphas[0], 0.0);
            assert_eq!(alphas[50], panel_border_gradient(true, material).top[3]);
        }
    }

    #[test]
    fn solid_text_remains_readable_over_extreme_desktop_colors() {
        use luciddesk_core::{Backdrop, PanelText};
        for color in [0, 0xffffff, 0x808080, 0xff0000, 0x00ff00, 0x0000ff] {
            for opacity in [0.0, 0.1, 0.5, 0.9, 1.0] {
                for mode in [PanelText::Auto, PanelText::Light, PanelText::Dark] {
                    let style =
                        panel_contrast(Backdrop::Solid { color, opacity }, true, mode, true);
                    for behind in [0.0, 1.0] {
                        let rgb = [16, 8, 0].map(|shift| {
                            let c = ((color >> shift) & 255) as f32 / 255.0;
                            (c * opacity + behind * (1.0 - opacity)) * (1.0 - style.scrim)
                                + style.base() * style.scrim
                        });
                        let l = luminance(rgb);
                        let ratio = if style.light_text {
                            1.05 / (l + 0.05)
                        } else {
                            (l + 0.05) / 0.05
                        };
                        assert!(ratio >= 4.499, "{color:x} {opacity} {mode:?}: {ratio}");
                    }
                }
            }
        }
        for (color, light) in [(0xffffff, false), (0, true)] {
            let style = panel_contrast(
                Backdrop::Solid {
                    color,
                    opacity: 1.0,
                },
                !light,
                PanelText::Auto,
                true,
            );
            assert_eq!(style.light_text, light);
            assert_eq!(
                style.scrim, 0.0,
                "Opaque readable colors need no protection"
            );
        }
    }

    #[test]
    fn transparent_materials_and_manual_overrides_are_protected() {
        use luciddesk_core::{Backdrop, PanelText};
        for dark in [false, true] {
            let standard = panel_contrast(Backdrop::Acrylic, dark, PanelText::Auto, true);
            assert_eq!(standard.light_text, dark);
            assert_eq!(standard.scrim, 0.0);
            let clear = panel_contrast(
                Backdrop::Acrylic.with_strength(0),
                dark,
                PanelText::Auto,
                true,
            );
            assert!(clear.scrim > 0.0);
            let forced = panel_contrast(
                Backdrop::Mica,
                dark,
                if dark {
                    PanelText::Dark
                } else {
                    PanelText::Light
                },
                true,
            );
            assert_eq!(forced.light_text, !dark);
            assert!(forced.scrim > 0.0);
            let glass = panel_contrast(Backdrop::LiquidGlass, dark, PanelText::Auto, true);
            assert_eq!(glass.light_text, dark);
            assert!(
                (0.20..=0.30).contains(&glass.scrim),
                "default Liquid Glass backing should stay a translucent frosted veil, got {}",
                glass.scrim
            );
            let light_glass =
                panel_contrast(Backdrop::LiquidGlass.with_strength(0), dark, PanelText::Auto, true);
            let dense_glass = panel_contrast(
                Backdrop::LiquidGlass.with_strength(100),
                dark,
                PanelText::Auto,
                true,
            );
            assert!(light_glass.scrim > glass.scrim && glass.scrim > dense_glass.scrim);
        }
    }

    #[test]
    fn liquid_glass_contrast_protects_opposite_manual_ink_and_extreme_wallpapers() {
        use luciddesk_core::{Backdrop, PanelText};
        let contrast_ratio = |bg: [f32; 3], scrim: f32, light_text: bool| {
            let composited = bg.map(|c| c * (1.0 - scrim) + if light_text { 0.0 } else { scrim });
            let l = luminance(composited);
            if light_text {
                1.05 / (l + 0.05)
            } else {
                (l + 0.05) / 0.05
            }
        };

        // 1. Opposite-polarity manual text (Light theme + +50 glass + manual white text over pure white).
        let white_on_light = panel_contrast(
            Backdrop::LiquidGlass.with_strength(100),
            false,
            PanelText::Light,
            true,
        );
        assert!(white_on_light.light_text);
        let light_tint_white_wall = [0.976, 0.984, 0.998].map(|c| c * 0.54 + 0.46);
        assert!(
            contrast_ratio(light_tint_white_wall, white_on_light.scrim, true) >= 6.95,
            "manual white text on dense light glass must reach ~7:1, got scrim={}",
            white_on_light.scrim
        );

        // Opposite mirror: Dark theme + +50 glass + manual dark text over pure black.
        let dark_on_dark = panel_contrast(
            Backdrop::LiquidGlass.with_strength(100),
            true,
            PanelText::Dark,
            true,
        );
        assert!(!dark_on_dark.light_text);
        let dark_tint_black_wall = [0.048, 0.060, 0.088].map(|c| c * 0.52);
        assert!(
            contrast_ratio(dark_tint_black_wall, dark_on_dark.scrim, false) >= 6.95,
            "manual dark text on dense dark glass must reach ~7:1, got scrim={}",
            dark_on_dark.scrim
        );

        // 2. Same-polarity Liquid Glass keeps light veil on normal wallpapers,
        //    and dynamically lifts to >= 4.5:1 (WCAG AA) over extreme pure-white/black wallpapers.
        let clear_dark = panel_contrast(Backdrop::LiquidGlass.with_strength(0), true, PanelText::Auto, true);
        let normal_dark_bg = [0.25 * 0.92 + 0.06 * 0.08; 3];
        assert_eq!(
            protect_glass_scrim(clear_dark.scrim, normal_dark_bg, true),
            clear_dark.scrim,
            "ordinary dark/mid wallpapers must preserve the light translucent glass veil"
        );
        let white_wall_clear_dark = [0.048, 0.060, 0.088].map(|c| c * 0.08 + 0.92);
        let lifted = protect_glass_scrim(clear_dark.scrim, white_wall_clear_dark, true);
        assert!(lifted > clear_dark.scrim);
        assert!(
            contrast_ratio(white_wall_clear_dark, lifted, true) >= 4.49,
            "clear dark glass over pure white wallpaper must reach WCAG AA 4.5:1, got scrim={lifted}"
        );

        let clear_light = panel_contrast(Backdrop::LiquidGlass.with_strength(0), false, PanelText::Auto, true);
        let black_wall_clear_light = [0.976, 0.984, 0.998].map(|c| c * 0.10);
        let lifted_light = protect_glass_scrim(clear_light.scrim, black_wall_clear_light, false);
        assert!(lifted_light > clear_light.scrim);
        assert!(
            contrast_ratio(black_wall_clear_light, lifted_light, false) >= 4.49,
            "clear light glass over pure black wallpaper must reach WCAG AA 4.5:1, got scrim={lifted_light}"
        );
    }

    #[test]
    fn liquid_glass_auto_shadow_adapts_to_strength_backing_and_polarity() {
        use luciddesk_core::{Backdrop, TextShadow};
        let clear = TextShadow::Auto.opacity(Backdrop::LiquidGlass.with_strength(0));
        let default = TextShadow::Auto.opacity(Backdrop::LiquidGlass);
        let dense = TextShadow::Auto.opacity(Backdrop::LiquidGlass.with_strength(100));
        assert!(clear > default && default > dense && dense > 0.1);

        let dark_plain = panel_shadow_opacity(TextShadow::Auto, Backdrop::LiquidGlass, true, false, 0.22);
        let light_plain = panel_shadow_opacity(TextShadow::Auto, Backdrop::LiquidGlass, false, false, 0.26);
        let dark_backed = panel_shadow_opacity(TextShadow::Auto, Backdrop::LiquidGlass, true, true, 0.22);
        let dark_on = panel_shadow_opacity(TextShadow::On, Backdrop::LiquidGlass, true, false, 0.22);
        let light_on = panel_shadow_opacity(TextShadow::On, Backdrop::LiquidGlass, false, false, 0.26);
        assert_eq!(light_plain, 0.0);
        assert!(light_on > 0.0 && light_on < dark_on * 0.4);
        assert!(dark_backed < dark_plain, "contrast backing should attenuate auto shadow: {dark_backed} vs {dark_plain}");
        assert!((adaptive_shadow_scale(false, 0.25) - 1.0).abs() < 1e-6);
        assert!(adaptive_shadow_scale(true, 0.25) < 0.8);
    }

    #[test]
    fn desktop_selection_fits_text_instead_of_grid_spacing() {
        assert!((selection_height(48.0, 16.0, 98.0) - 71.0).abs() < f32::EPSILON);
        assert!((selection_height(48.0, 32.0, 98.0) - 87.0).abs() < f32::EPSILON);
        assert!(selection_height(48.0, 64.0, 98.0) < 98.0);
    }

    #[test]
    fn panel_palette_adapts_only_for_opaque_solid_surfaces() {
        use luciddesk_core::Backdrop;
        use luciddesk_window::control_style::{Palette, contrast_ratio};
        let solid = |color, opacity| Some(Backdrop::Solid { color, opacity });
        for light_text in [true, false] {
            let contrast = PanelContrast { light_text, scrim: 0.0 };
            let base = Palette::for_theme(light_text);
            let clashing = base.accent;
            let adapted = contrast.control_palette(solid(clashing, 1.0));
            assert!(contrast_ratio(adapted.accent, clashing) >= 3.0);
            assert!(contrast_ratio(adapted.accent_ink, clashing) >= 4.5);

            for surface in [
                None,
                Some(Backdrop::Acrylic),
                solid(0xa0a0a0, 0.35),
                solid(clashing, 0.15),
                solid(clashing, 0.85),
                solid(clashing, 0.99),
            ] {
                let unchanged = contrast.control_palette(surface);
                assert_eq!(unchanged.accent, base.accent);
                assert_eq!(unchanged.accent_ink, base.accent_ink);
            }

            let protected = PanelContrast { light_text, scrim: 0.5 };
            let color = if light_text { 0xffffff } else { 0x000000 };
            let adapted = protected.control_palette(solid(color, 1.0));
            assert!(contrast_ratio(adapted.accent, 0x808080) >= 3.0);
            assert!(contrast_ratio(adapted.accent_ink, 0x808080) >= 4.5);
        }
    }
}

pub(super) fn mica_fallback_channel(backdrop: luciddesk_core::Backdrop, dark: bool) -> Option<u8> {
    use luciddesk_core::Backdrop;
    match (backdrop.base(), dark) {
        (Backdrop::Mica | Backdrop::MicaAlt, true) => Some(32),
        (Backdrop::Mica, false) => Some(243),
        (Backdrop::MicaAlt, false) => Some(232),
        _ => None,
    }
}

pub(super) fn mica_fallback(
    backdrop: luciddesk_core::Backdrop,
    dark: bool,
) -> Option<windows_canvas::ColorF> {
    let c = f32::from(mica_fallback_channel(backdrop, dark)?) / 255.0;
    Some(windows_canvas::ColorF::new(c, c, c, 1.0))
}
