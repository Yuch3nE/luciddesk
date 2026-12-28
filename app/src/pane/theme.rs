//! Neutral desktop selection; folder-view themes use a different, blue selection.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use luciddesk_core::PanelTheme;
use luciddesk_window::control_style::relative_luminance_f32 as luminance;
pub(super) mod readability;

/// Local surfaces only: never fill the pane body with these colors.
pub(super) struct MaterialChrome {
    pub tab_active: windows_canvas::ColorF,
    pub tab_hover: windows_canvas::ColorF,
    pub tab_inactive: windows_canvas::ColorF,
    pub tab_incoming: windows_canvas::ColorF,
    pub tab_border: luciddesk_window::control_style::ElevationGradient,
    pub card: windows_canvas::ColorF,
    pub card_border: windows_canvas::ColorF,
}

/// Neutral state fills for desktop/folder grid icons and list rows, calibrated
/// to the effective material, theme polarity, text contrast and strength.
#[derive(Clone, Copy)]
pub(super) struct ItemSelection {
    pub hover: windows_canvas::ColorF,
    pub inactive: windows_canvas::ColorF,
    pub selected: windows_canvas::ColorF,
    pub hot_selected: windows_canvas::ColorF,
}

/// Neutral state fills and optional crisp hairline for search result rows.
#[derive(Clone, Copy)]
pub(super) struct SearchSelection {
    pub hover: windows_canvas::ColorF,
    pub selected: windows_canvas::ColorF,
    pub hot_selected: windows_canvas::ColorF,
    pub border: Option<windows_canvas::ColorF>,
    pub action_hover: windows_canvas::ColorF,
}

/// Inner selection corner radius linked smoothly to the outer panel corner
/// radius so square, default, and large-radius panels stay geometrically cohesive.
pub(super) fn selection_radius(panel_radius: f32, compact: bool) -> f32 {
    let r = panel_radius.max(0.0);
    let max_r = if compact { 6.0 } else { 8.0 };
    if r <= 4.0 {
        r * if compact { 0.625 } else { 0.75 }
    } else if r <= 8.0 {
        let low = if compact { 2.5 } else { 3.0 };
        let mid = if compact { 4.0 } else { 5.0 };
        low + (mid - low) * ((r - 4.0) / 4.0)
    } else {
        let mid = if compact { 4.0 } else { 5.0 };
        (mid + (r - 8.0) * if compact { 0.25 } else { 0.375 }).min(max_r)
    }
}

pub(super) fn item_selection(
    backdrop: luciddesk_core::Backdrop,
    dark: bool,
    light_text: bool,
    list: bool,
    native: bool,
) -> ItemSelection {
    use luciddesk_core::Backdrop;
    use windows_canvas::ColorF;
    let fill = |ch: f32, a: f32| ColorF::new(ch, ch, ch, a);
    let (ch, levels) = if !native {
        let ch = if light_text { 1.0 } else { 0.0 };
        let levels = if light_text {
            [0.095, 0.160, 0.198, 0.228]
        } else if list {
            [0.058, 0.106, 0.142, 0.170]
        } else {
            [0.062, 0.138, 0.175, 0.205]
        };
        (ch, levels)
    } else {
        match backdrop.base() {
            Backdrop::MicaAlt if !dark && !light_text => {
                // Light MicaAlt (#DADADA) is deep enough for crisp elevated white highlights.
                (1.0, [0.28, 0.42, 0.56, 0.66])
            }
            Backdrop::LiquidGlass => {
                let s = f32::from(backdrop.strength().unwrap_or(50)) / 100.0;
                // Dual-tone neutral wash stays readable over shifting wallpaper,
                // tightening slightly as the glass frost increases.
                let ch = if light_text {
                    0.78 + 0.16 * s
                } else {
                    0.34 - 0.24 * s
                };
                let levels = if light_text {
                    [0.115 - 0.015 * s, 0.180 - 0.020 * s, 0.230 - 0.030 * s, 0.260 - 0.030 * s]
                } else if list {
                    [0.088 - 0.010 * s, 0.140 - 0.015 * s, 0.185 - 0.025 * s, 0.215 - 0.025 * s]
                } else {
                    [0.095 - 0.010 * s, 0.175 - 0.020 * s, 0.220 - 0.030 * s, 0.255 - 0.030 * s]
                };
                (ch, levels)
            }
            Backdrop::Acrylic | Backdrop::Mica | Backdrop::MicaAlt => {
                let base = backdrop.base();
                let s = if base == Backdrop::MicaAlt {
                    0.5
                } else {
                    f32::from(backdrop.strength().unwrap_or(50)) / 100.0
                };
                let low_boost = 1.0 + 0.12 * (1.0 - (s / 0.5).min(1.0));
                let mat_scale = match base {
                    Backdrop::Acrylic => 1.07,
                    Backdrop::MicaAlt => 1.10,
                    _ => 1.0,
                };
                let (ch, raw) = if light_text {
                    let ch = 0.88 + 0.12 * (s / 0.45).min(1.0);
                    (ch, [0.098, 0.165, 0.205, 0.235])
                } else {
                    let ch = 0.14 * (1.0 - (s / 0.30).min(1.0));
                    let raw = if list {
                        [0.060, 0.110, 0.148, 0.176]
                    } else {
                        [0.064, 0.142, 0.180, 0.212]
                    };
                    (ch, raw)
                };
                (ch, raw.map(|v| (v * mat_scale * low_boost).min(0.32)))
            }
            Backdrop::Solid { color, opacity } => {
                let op = opacity.clamp(0.0, 1.0);
                let luma = luminance(luciddesk_window::control_style::Palette::unpack_rgb(color));
                let mid = 1.0 - ((luma - 0.18).abs() / 0.22).min(1.0);
                let mid_boost = 1.0 + 0.30 * mid * op;
                let low_boost = 1.0 + 0.14 * (1.0 - (op / 0.5).min(1.0));
                let ch = if light_text { 1.0 } else { 0.0 };
                let raw = if light_text {
                    [0.095, 0.160, 0.198, 0.228]
                } else if list {
                    [0.058, 0.106, 0.142, 0.170]
                } else {
                    [0.062, 0.138, 0.175, 0.205]
                };
                (ch, raw.map(|v| (v * low_boost * mid_boost).min(0.32)))
            }
            Backdrop::Translucent { .. } | Backdrop::Tuned { .. } => {
                let op = match backdrop {
                    Backdrop::Translucent { opacity } => opacity.clamp(0.0, 1.0),
                    _ => f32::from(backdrop.strength().unwrap_or(50)) / 100.0,
                };
                let low_boost = 1.0 + 0.14 * (1.0 - (op / 0.5).min(1.0));
                let ch = if light_text { 1.0 } else { 0.0 };
                let raw = if light_text {
                    [0.095, 0.160, 0.198, 0.228]
                } else if list {
                    [0.058, 0.106, 0.142, 0.170]
                } else {
                    [0.062, 0.138, 0.175, 0.205]
                };
                (ch, raw.map(|v| (v * low_boost).min(0.32)))
            }
        }
    };
    let [hover, inactive, selected, hot_selected] = levels.map(|a| fill(ch, a));
    ItemSelection { hover, inactive, selected, hot_selected }
}

pub(super) fn search_selection(
    backdrop: luciddesk_core::Backdrop,
    dark: bool,
    light_text: bool,
    native: bool,
) -> SearchSelection {
    use luciddesk_core::Backdrop;
    use windows_canvas::ColorF;
    let fill = |ch: f32, a: f32| ColorF::new(ch, ch, ch, a);
    let ink = if light_text { 1.0 } else { 0.0 };
    if !native {
        let (hover_a, sel_a, hot_a, act_a) = if light_text {
            (0.068, 0.125, 0.155, 0.115)
        } else {
            (0.052, 0.098, 0.124, 0.082)
        };
        return SearchSelection {
            hover: fill(ink, hover_a),
            selected: fill(ink, sel_a),
            hot_selected: fill(ink, hot_a),
            border: None,
            action_hover: fill(ink, act_a),
        };
    }
    match backdrop.base() {
        Backdrop::MicaAlt if !dark && !light_text => SearchSelection {
            hover: fill(1.0, 0.30),
            selected: fill(1.0, 0.58),
            hot_selected: fill(1.0, 0.68),
            border: Some(fill(0.0, 0.09)),
            action_hover: fill(0.0, 0.085),
        },
        Backdrop::LiquidGlass => {
            let s = f32::from(backdrop.strength().unwrap_or(50)) / 100.0;
            let ch = if light_text { 0.78 + 0.16 * s } else { 0.34 - 0.24 * s };
            let (hover_a, sel_a, hot_a, rim_ch, rim_a, act_a) = if light_text {
                (0.105 - 0.015 * s, 0.195 - 0.030 * s, 0.230 - 0.030 * s, 1.0, 0.16 - 0.03 * s, 0.145 - 0.015 * s)
            } else {
                (0.085 - 0.010 * s, 0.165 - 0.025 * s, 0.197 - 0.025 * s, 0.0, 0.13 - 0.02 * s, 0.115 - 0.015 * s)
            };
            SearchSelection {
                hover: fill(ch, hover_a),
                selected: fill(ch, sel_a),
                hot_selected: fill(ch, hot_a),
                border: Some(fill(rim_ch, rim_a)),
                action_hover: fill(ink, act_a),
            }
        }
        Backdrop::Acrylic | Backdrop::Mica | Backdrop::MicaAlt => {
            let base = backdrop.base();
            let s = if base == Backdrop::MicaAlt {
                0.5
            } else {
                f32::from(backdrop.strength().unwrap_or(50)) / 100.0
            };
            let low = 1.0 - (s / 0.5).min(1.0);
            let low_boost = 1.0 + 0.18 * low;
            let mat_scale = match base {
                Backdrop::Acrylic => 1.08,
                Backdrop::MicaAlt => 1.14,
                _ => 1.0,
            };
            let (ch, hover_b, sel_b, hot_b, act_b, rim_cutoff, rim_max) = if light_text {
                (0.88 + 0.12 * (s / 0.45).min(1.0), 0.072, 0.130, 0.162, 0.115, 0.45, 0.11)
            } else {
                (0.14 * (1.0 - (s / 0.30).min(1.0)), 0.056, 0.102, 0.128, 0.082, 0.35, 0.10)
            };
            let border = (s < rim_cutoff).then(|| {
                let t = 1.0 - s / rim_cutoff;
                fill(ink, rim_max * (0.45 + 0.55 * t))
            });
            SearchSelection {
                hover: fill(ch, (hover_b * mat_scale * low_boost).min(0.24)),
                selected: fill(ch, (sel_b * mat_scale * low_boost).min(0.28)),
                hot_selected: fill(ch, (hot_b * mat_scale * low_boost).min(0.32)),
                border,
                action_hover: fill(ink, (act_b * (1.0 + 0.12 * low)).min(0.18)),
            }
        }
        Backdrop::Solid { color, opacity } => {
            let op = opacity.clamp(0.0, 1.0);
            let luma = luminance(luciddesk_window::control_style::Palette::unpack_rgb(color));
            let mid = 1.0 - ((luma - 0.18).abs() / 0.22).min(1.0);
            let mid_boost = 1.0 + 0.30 * mid * op;
            let low = 1.0 - (op / 0.5).min(1.0);
            let low_boost = 1.0 + 0.18 * low;
            let (hover_b, sel_b, hot_b, act_b, rim_max) = if light_text {
                (0.068, 0.125, 0.155, 0.112, 0.11)
            } else {
                (0.052, 0.098, 0.124, 0.080, 0.095)
            };
            let border = (op < 0.45).then(|| fill(ink, rim_max * (0.45 + 0.55 * (1.0 - op / 0.45))));
            SearchSelection {
                hover: fill(ink, (hover_b * low_boost * mid_boost).min(0.24)),
                selected: fill(ink, (sel_b * low_boost * mid_boost).min(0.28)),
                hot_selected: fill(ink, (hot_b * low_boost * mid_boost).min(0.32)),
                border,
                action_hover: fill(ink, (act_b * (1.0 + 0.12 * low)).min(0.18)),
            }
        }
        Backdrop::Translucent { .. } | Backdrop::Tuned { .. } => {
            let op = match backdrop {
                Backdrop::Translucent { opacity } => opacity.clamp(0.0, 1.0),
                _ => f32::from(backdrop.strength().unwrap_or(50)) / 100.0,
            };
            let low = 1.0 - (op / 0.5).min(1.0);
            let low_boost = 1.0 + 0.18 * low;
            let (hover_b, sel_b, hot_b, act_b, rim_max) = if light_text {
                (0.068, 0.125, 0.155, 0.112, 0.11)
            } else {
                (0.052, 0.098, 0.124, 0.080, 0.095)
            };
            let border = (op < 0.45).then(|| fill(ink, rim_max * (0.45 + 0.55 * (1.0 - op / 0.45))));
            SearchSelection {
                hover: fill(ink, (hover_b * low_boost).min(0.24)),
                selected: fill(ink, (sel_b * low_boost).min(0.28)),
                hot_selected: fill(ink, (hot_b * low_boost).min(0.32)),
                border,
                action_hover: fill(ink, (act_b * (1.0 + 0.12 * low)).min(0.18)),
            }
        }
    }
}

pub(super) fn tab_surface_dark(backdrop: luciddesk_core::Backdrop, dark: bool) -> bool {
    if let luciddesk_core::Backdrop::Solid { color, .. } = backdrop {
        luminance(luciddesk_window::control_style::Palette::unpack_rgb(color)) < 0.179
    } else {
        dark
    }
}

pub(super) fn effective_tab_dark(
    backdrop: luciddesk_core::Backdrop,
    dark: bool,
    light_text: bool,
) -> bool {
    match backdrop {
        luciddesk_core::Backdrop::MicaAlt => dark,
        luciddesk_core::Backdrop::Solid { color, opacity } if opacity >= 0.70 => {
            luminance(luciddesk_window::control_style::Palette::unpack_rgb(color)) < 0.179
        }
        _ => light_text,
    }
}

pub(super) fn material_chrome(backdrop: luciddesk_core::Backdrop, dark: bool) -> MaterialChrome {
    material_chrome_with_tab_polarity(backdrop, dark, tab_surface_dark(backdrop, dark))
}

pub(super) fn tab_material_chrome(
    backdrop: luciddesk_core::Backdrop,
    dark: bool,
    light_text: bool,
) -> MaterialChrome {
    material_chrome_with_tab_polarity(backdrop, dark, effective_tab_dark(backdrop, dark, light_text))
}

fn material_chrome_with_tab_polarity(
    backdrop: luciddesk_core::Backdrop,
    dark: bool,
    tab_dark: bool,
) -> MaterialChrome {
    use luciddesk_core::Backdrop;
    use luciddesk_window::control_style::ElevationGradient;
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
    let neutral_rim = |top: (f32, f32), mid: (f32, f32), bottom: (f32, f32), stop: f32| {
        ElevationGradient {
            top: [top.0, top.0, top.0, top.1],
            mid: [mid.0, mid.0, mid.0, mid.1],
            bottom: [bottom.0, bottom.0, bottom.0, bottom.1],
            stop,
        }
    };
    // Calibrate neutral tab pills and 1px rims to each material's optical
    // depth, theme polarity, and strength/opacity so every surface stays crisp.
    let (tab_channel, tab_alpha, hover_ratio, tab_border) = match backdrop.base() {
        Backdrop::LiquidGlass => {
            // Dual-tone neutral wash: shifts toward luminous frost as glass
            // thickens, while a top-lit crystal rim keeps edges legible on any photo.
            if tab_dark {
                let ch = 0.70 + 0.18 * strength;
                let a = 0.140 + 0.048 * strength;
                let rim = neutral_rim(
                    (1.0, 0.24 + 0.10 * strength),
                    (0.86, 0.09 + 0.04 * strength),
                    (0.0, 0.14 - 0.06 * strength),
                    0.22,
                );
                (ch, a, 0.48, rim)
            } else {
                let ch = 0.56 - 0.22 * strength;
                let a = 0.148 + 0.048 * strength;
                let rim = neutral_rim(
                    (1.0, 0.42 + 0.14 * strength),
                    (0.16, 0.07 + 0.03 * strength),
                    (0.0, 0.12 + 0.05 * strength),
                    0.24,
                );
                (ch, a, 0.48, rim)
            }
        }
        Backdrop::Acrylic => {
            if tab_dark {
                // Below stable dark Acrylic (~45), soften slightly from pure white
                // so transparent panels remain visible over bright wallpapers.
                let ch = 0.86 + 0.14 * (strength / 0.45).min(1.0);
                let a = 0.106 + 0.036 * strength;
                let rim = neutral_rim(
                    (1.0, 0.11 + 0.05 * strength),
                    (1.0, 0.055 + 0.025 * strength),
                    (1.0, 0.04 + 0.02 * strength),
                    0.22,
                );
                (ch, a, 0.48, rim)
            } else {
                let ch = 0.16 * (1.0 - (strength / 0.30).min(1.0));
                let a = 0.076 + 0.026 * strength;
                let rim = neutral_rim(
                    (0.0, 0.05 + 0.025 * strength),
                    (0.0, 0.06 + 0.03 * strength),
                    (0.0, 0.08 + 0.04 * strength),
                    0.78,
                );
                (ch, a, 0.50, rim)
            }
        }
        Backdrop::Mica => {
            if tab_dark {
                let ch = 0.88 + 0.12 * (strength / 0.35).min(1.0);
                let a = 0.096 + 0.032 * strength;
                let rim = neutral_rim(
                    (1.0, 0.08 + 0.04 * strength),
                    (1.0, 0.04 + 0.02 * strength),
                    (1.0, 0.03 + 0.02 * strength),
                    0.22,
                );
                (ch, a, 0.48, rim)
            } else {
                let ch = 0.12 * (1.0 - (strength / 0.30).min(1.0));
                let a = 0.070 + 0.022 * strength;
                let rim = neutral_rim(
                    (0.0, 0.04 + 0.02 * strength),
                    (0.0, 0.05 + 0.025 * strength),
                    (0.0, 0.07 + 0.03 * strength),
                    0.78,
                );
                (ch, a, 0.50, rim)
            }
        }
        Backdrop::MicaAlt => {
            // MicaAlt deepens the titlebar chrome (#0A0A0A dark / #DADADA light).
            // Dark lifts cleanly off obsidian; Light uses an elevated white card
            // with a subtle Fluent hairline, matching Win11 MicaAlt tab strips.
            if tab_dark {
                let rim = neutral_rim((1.0, 0.14), (1.0, 0.07), (1.0, 0.05), 0.22);
                (1.0, 0.125, 0.48, rim)
            } else {
                let rim = neutral_rim((0.0, 0.05), (0.0, 0.07), (0.0, 0.11), 0.78);
                (1.0, 0.56, 0.50, rim)
            }
        }
        Backdrop::Solid { color, opacity } => {
            let op = opacity.clamp(0.0, 1.0);
            let luma = luminance(luciddesk_window::control_style::Palette::unpack_rgb(color));
            // Mid-tone solid colors sit closer to both white and black; lift the
            // overlay alpha slightly so the active pill keeps clear separation.
            let mid = 1.0 - ((luma - 0.18).abs() / 0.22).min(1.0);
            let boost = 1.0 + 0.32 * mid * op;
            if tab_dark {
                let a = (0.092 + 0.018 * op) * boost;
                let rim = neutral_rim(
                    (1.0, 0.07 + 0.05 * op),
                    (1.0, 0.04 + 0.03 * op),
                    (1.0, 0.03 + 0.02 * op),
                    0.22,
                );
                (1.0, a, 0.50, rim)
            } else {
                let a = (0.062 + 0.016 * op) * boost;
                let rim = neutral_rim(
                    (0.0, 0.04 + 0.03 * op),
                    (0.0, 0.05 + 0.03 * op),
                    (0.0, 0.07 + 0.04 * op),
                    0.78,
                );
                (0.0, a, 0.50, rim)
            }
        }
        Backdrop::Translucent { .. } | Backdrop::Tuned { .. } => {
            let op = match backdrop {
                Backdrop::Translucent { opacity } => opacity.clamp(0.0, 1.0),
                _ => strength,
            };
            if tab_dark {
                let a = 0.096 + 0.020 * op;
                let rim = neutral_rim(
                    (1.0, 0.08 + 0.04 * op),
                    (1.0, 0.045 + 0.025 * op),
                    (1.0, 0.035 + 0.02 * op),
                    0.22,
                );
                (1.0, a, 0.50, rim)
            } else {
                let a = 0.064 + 0.018 * op;
                let rim = neutral_rim(
                    (0.0, 0.04 + 0.03 * op),
                    (0.0, 0.05 + 0.03 * op),
                    (0.0, 0.07 + 0.04 * op),
                    0.78,
                );
                (0.0, a, 0.50, rim)
            }
        }
    };
    let tab_fill = |alpha| ColorF::new(tab_channel, tab_channel, tab_channel, alpha);
    let inactive_ratio = if matches!(backdrop.base(), Backdrop::MicaAlt) && !tab_dark {
        0.22
    } else {
        0.14
    };
    let incoming_ratio = if matches!(backdrop.base(), Backdrop::MicaAlt) && !tab_dark {
        0.70
    } else {
        0.68
    };
    MaterialChrome {
        tab_active: tab_fill(tab_alpha),
        tab_hover: tab_fill(tab_alpha * hover_ratio),
        tab_inactive: tab_fill(tab_alpha * inactive_ratio),
        tab_incoming: tab_fill(tab_alpha * incoming_ratio),
        tab_border,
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
    /// A popup can extend outside its parent panel's sampled region.
    pub(super) fn unsampled_min_alpha(&self, material: luciddesk_core::Backdrop, dark: bool) -> f32 {
        let light = self.light_text;
        let tone = super::acrylic::tone::MaterialTone::new(material, dark);
        if light && self.scrim <= 0. && let Some(peak) = tone.dark_native_ceiling() {
            // White at this opacity over black is a lower bound for the glyph.
            return readability::required_alpha([0.; 3], peak, true, 0.);
        }
        let worst = tone.limit(light);
        let bg = readability::blend(worst, !light, self.scrim);
        readability::required_alpha(bg, luminance(readability::painted(bg)), light, 0.)
    }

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

/// Desktop and search panes share one backing policy. Keep the target separate
/// from its animation, so a fade never makes a static wallpaper look dirty.
#[derive(Default)]
pub(super) struct ProtectionScrim {
    bounds: [f32; 4],
    light_text: bool,
    enabled: bool,
    sample: Option<super::acrylic::refraction::Sample>,
    backing: readability::Backing,
    motion: Option<luciddesk_window::controls::motion::ScalarMotion>,
}

impl ProtectionScrim {
    pub(super) fn target(&self) -> f32 {
        self.backing.scrim
    }

    fn sampled(&self, sample: &super::acrylic::refraction::Sample) -> readability::Backing {
        if sample.is_glass() {
            readability::Backing::for_backgrounds(&sample.protection_grid(self.bounds, self.light_text), self.light_text)
        } else {
            readability::Backing::for_backgrounds(&sample.panel_grid(self.bounds), self.light_text)
        }
    }

    pub(super) fn update(
        &mut self,
        enabled: bool,
        contrast: &PanelContrast,
        bounds: [f32; 4],
        sample: Option<&super::acrylic::refraction::Sample>,
    ) -> f32 {
        let sample = sample.filter(|_| enabled);
        if let (Some(old), Some(new)) = (&self.sample, sample)
            && self.bounds.map(f32::to_bits) == bounds.map(f32::to_bits)
            && self.light_text == contrast.light_text && old.same(new)
        {
            return self.target();
        }
        self.enabled = enabled;
        self.bounds = bounds;
        self.light_text = contrast.light_text;
        self.sample = sample.cloned();
        self.backing = match sample {
            Some(s) => self.sampled(s),
            None => readability::Backing {
                scrim: if enabled { contrast.scrim } else { 0. },
                min_alpha: 0.,
            },
        };
        self.target()
    }

    pub(super) fn paint(
        &mut self,
        enabled: bool,
        contrast: &mut PanelContrast,
        bounds: [f32; 4],
        sample: Option<&super::acrylic::refraction::Sample>,
        animate: Option<std::time::Instant>,
    ) -> bool {
        use luciddesk_window::controls::motion::ScalarMotion;
        const FADE: std::time::Duration = std::time::Duration::from_millis(220);
        let was_enabled = self.enabled;
        let old = self.target();
        let target = self.update(enabled, contrast, bounds, sample);
        // Preserve the toggle animation. If the wallpaper gets harder to read
        // while protection is on, increase coverage immediately.
        let (scrim, playing) = match (&mut self.motion, animate) {
            (Some(motion), Some(now)) if !was_enabled || target <= old => {
                motion.retarget(target, now, true, FADE)
            }
            _ => {
                self.motion = Some(ScalarMotion::settled(target));
                (target, false)
            }
        };
        contrast.scrim = scrim;
        playing
    }

    /// Adaptive labels have their own probes. Fixed text and opaque materials
    /// use the effective backing, or a conservative bound for a missing sample.
    pub(super) fn min_alpha(
        &self, contrast: &PanelContrast, material: luciddesk_core::Backdrop, dark: bool,
    ) -> f32 {
        if self.sample.is_some() {
            return self.backing.min_alpha;
        }
        contrast.unsampled_min_alpha(material, dark)
    }

    pub(super) fn needs_repaint(&mut self, sample: Option<&super::acrylic::refraction::Sample>) -> bool {
        if !self.enabled {
            return false;
        }
        let (Some(old), Some(new)) = (&self.sample, sample) else {
            return self.sample.is_some() != sample.is_some();
        };
        if old.same(new) {
            return false;
        }
        let next = self.sampled(new);
        let delta = next.scrim - self.target();
        if next.min_alpha.to_bits() != self.backing.min_alpha.to_bits() || delta > 0. || delta < -0.015 {
            new.ink_changed();
            return true;
        }
        // Keep the last painted target for hysteresis, but release the old
        // grid and skip all further notifications for this checked frame.
        self.sample = Some(new.clone());
        false
    }
}

pub(super) fn text_polarity(
    backdrop: luciddesk_core::Backdrop,
    dark: bool,
    mode: luciddesk_core::PanelText,
    native: bool,
) -> bool {
    use luciddesk_core::{Backdrop, PanelText};
    use readability::ratios;
    let nominal = if native && let Backdrop::Solid { color, .. } = backdrop.base() {
        let (white, black) = ratios(luciddesk_window::control_style::relative_luminance(color));
        white > black
    } else {
        dark
    };
    match mode {
        PanelText::Auto => nominal,
        PanelText::Light => true,
        PanelText::Dark => false,
    }
}

pub fn panel_contrast(
    backdrop: luciddesk_core::Backdrop,
    dark: bool,
    mode: luciddesk_core::PanelText,
    native: bool,
) -> PanelContrast {
    use readability::{TEXT_CONTRAST, solve_scrim};
    let light_text = text_polarity(backdrop, dark, mode, native);
    // An unsampled pane needs a safe starting point. Once the grid arrives
    // the backing is solved against only the colors underneath this pane.
    let scrim = if native {
        let tone = super::acrylic::tone::MaterialTone::new(backdrop, dark);
        if light_text && tone.white_is_safe() {
            0.
        } else {
            solve_scrim(tone.limit(light_text), light_text, TEXT_CONTRAST, 0.)
        }
    } else {
        0.
    };
    PanelContrast { light_text, scrim }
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
                luciddesk_shell::refresh_process_dark_mode();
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

thread_local! {
    static MESSAGE_THEME: std::cell::Cell<PanelTheme> = const { std::cell::Cell::new(PanelTheme::System) };
}

pub(super) fn set_message_appearance(theme: PanelTheme, backdrop: luciddesk_core::Backdrop) {
    MESSAGE_THEME.set(theme);
    luciddesk_window::set_message_theme(fixed_dark(theme));
    luciddesk_window::set_message_backdrop(backdrop.kind());
}

pub(super) fn refresh_wallpaper_dialogs() {
    if MESSAGE_THEME.get() == PanelTheme::Wallpaper {
        luciddesk_window::set_message_theme(fixed_dark(PanelTheme::Wallpaper));
    }
}

fn fixed_dark(theme: PanelTheme) -> Option<bool> {
    match theme {
        PanelTheme::Dark => Some(true),
        PanelTheme::Light => Some(false),
        PanelTheme::System => None,
        PanelTheme::Wallpaper => super::runtime::wallpaper_dark(),
    }
}

/// Native popup hosts and cached settings scenes need the current palette,
/// while the workspace must keep the user's original selection.
pub(super) fn resolved(theme: PanelTheme) -> PanelTheme {
    match fixed_dark(theme) {
        Some(true) => PanelTheme::Dark,
        Some(false) => PanelTheme::Light,
        None => PanelTheme::System,
    }
}

pub fn is_dark(theme: PanelTheme) -> bool {
    fixed_dark(theme).unwrap_or_else(|| {
        use windows::UI::ViewManagement::{UIColorType, UISettings};
        UISettings::new()
            .and_then(|s| s.GetColorValue(UIColorType::Foreground))
            .map_or(true, |c| {
                u32::from(c.R) + u32::from(c.G) + u32::from(c.B) > 384
            })
    })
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
            let nominal_bg = |material: Backdrop| -> f32 {
                match (material.base(), dark) {
                    (Backdrop::Acrylic, true) => 44.0 / 255.0,
                    (Backdrop::Acrylic, false) => 252.0 / 255.0,
                    (Backdrop::Mica, true) => 32.0 / 255.0,
                    (Backdrop::Mica, false) => 243.0 / 255.0,
                    (Backdrop::MicaAlt, true) => 10.0 / 255.0,
                    (Backdrop::MicaAlt, false) => 218.0 / 255.0,
                    (_, true) => 32.0 / 255.0,
                    (_, false) => 236.0 / 255.0,
                }
            };
            for strength in [0, 50, 100] {
                let deltas: Vec<_> = [Backdrop::Acrylic, Backdrop::Mica,
                    Backdrop::MicaAlt, Backdrop::solid_default(dark)]
                    .into_iter().map(|material| {
                        let applied = material.with_strength(strength);
                        let active = material_chrome(applied, dark).tab_active;
                        let bg = nominal_bg(applied);
                        ((active.r * active.a + bg * (1.0 - active.a)) - bg).abs()
                    })
                    .collect();
                let low = deltas.iter().copied().fold(f32::INFINITY, f32::min);
                let high = deltas.iter().copied().fold(0.0_f32, f32::max);
                assert!(high / low < 1.8, "switching materials should keep balanced visual weight: {deltas:?}");
            }
            for opacity in [0.0, 0.25, 0.5, 0.85, 1.0] {
                let selected = material_chrome(Backdrop::Solid {
                    color: if dark { 0x202020 } else { 0xe9edf2 }, opacity,
                }, dark).tab_active;
                let range = if dark { 0.09..=0.125 } else { 0.06..=0.085 };
                assert!(range.contains(&selected.a), "unexpected solid alpha {}", selected.a);
            }
            // Mid-tone solid surfaces receive extra contrast lift over pure endpoints.
            let pure = material_chrome(Backdrop::Solid { color: 0xffffff, opacity: 1.0 }, dark).tab_active.a;
            let mid = material_chrome(Backdrop::Solid { color: 0x808080, opacity: 1.0 }, dark).tab_active.a;
            assert!(mid > pure);
        }
    }

    #[test]
    fn tab_selection_contrasts_with_light_and_dark_materials() {
        use luciddesk_core::Backdrop;
        for dark in [false, true] {
            for material in [Backdrop::Acrylic, Backdrop::Mica, Backdrop::MicaAlt,
                Backdrop::solid_default(dark), Backdrop::Translucent { opacity: 0.86 }] {
                let background = match (material.base(), dark) {
                    (Backdrop::MicaAlt, false) => 218.0 / 255.0,
                    (Backdrop::MicaAlt, true) => 10.0 / 255.0,
                    (_, true) => 0.14,
                    (_, false) => 0.94,
                };
                for strength in [0, 50, 100] {
                    let chrome = material_chrome(material.with_strength(strength), dark);
                    let composite = |color: windows_canvas::ColorF| color.r * color.a + background * (1.0 - color.a);
                    let selected = composite(chrome.tab_active);
                    let hovered = composite(chrome.tab_hover);
                    assert!((selected - background).abs() > 0.05, "{material:?} dark={dark} s={strength}");
                    assert!((selected - hovered).abs() > 0.025, "{material:?} dark={dark} s={strength}");
                    let elevates = dark || material.base() == Backdrop::MicaAlt;
                    assert_eq!(selected > background, elevates, "{material:?} dark={dark} s={strength}");
                    for stop in [chrome.tab_border.top, chrome.tab_border.mid, chrome.tab_border.bottom] {
                        assert_eq!([stop[0], stop[2]], [stop[1]; 2]);
                        assert!(stop[3] > 0.0 && stop[3] < 0.6);
                    }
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
                            let alpha = (opacity * 255.).round() / 255.;
                            (c * alpha + behind * (1.0 - alpha)) * (1.0 - style.scrim)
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
            let worst = super::super::acrylic::tone::MaterialTone::new(Backdrop::LiquidGlass, dark)
                .limit(dark);
            let guarded = readability::blend(worst, !dark, glass.scrim);
            let (white, black) = readability::ratios(luminance(guarded));
            assert!((if dark { white } else { black }) >= readability::TEXT_CONTRAST);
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
            contrast_ratio(light_tint_white_wall, white_on_light.scrim, true) >= readability::TEXT_CONTRAST,
            "manual white text on dense light glass must reach 4.5:1, got scrim={}",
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
            contrast_ratio(dark_tint_black_wall, dark_on_dark.scrim, false) >= readability::TEXT_CONTRAST,
            "manual dark text on dense dark glass must reach 4.5:1, got scrim={}",
            dark_on_dark.scrim
        );

        // 2. An actual sample replaces the conservative startup estimate.
        // A readable wallpaper needs no backing, even at the lowest strength.
        let clear_dark = panel_contrast(Backdrop::LiquidGlass.with_strength(0), true, PanelText::Auto, true);
        let normal_dark_bg = [0.25 * 0.92 + 0.06 * 0.08; 3];
        assert_eq!(
            readability::Backing::for_backgrounds(&[normal_dark_bg], true).scrim,
            0.,
            "ordinary dark/mid wallpapers must preserve the original material"
        );
        let white_wall_clear_dark = [0.048, 0.060, 0.088].map(|c| c * 0.08 + 0.92);
        let lifted = readability::Backing::for_backgrounds(&[white_wall_clear_dark], true).scrim;
        assert!(lifted > 0. && lifted <= clear_dark.scrim);
        assert!(
            contrast_ratio(white_wall_clear_dark, lifted, true) >= 4.49,
            "clear dark glass over pure white wallpaper must reach WCAG AA 4.5:1, got scrim={lifted}"
        );

        let clear_light = panel_contrast(Backdrop::LiquidGlass.with_strength(0), false, PanelText::Auto, true);
        let black_wall_clear_light = [0.976, 0.984, 0.998].map(|c| c * 0.10);
        let lifted_light = readability::Backing::for_backgrounds(&[black_wall_clear_light], false).scrim;
        assert!(lifted_light > 0. && lifted_light <= clear_light.scrim);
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

    #[test]
    fn selection_radius_scales_smoothly_with_panel_outer_radius() {
        assert_eq!(selection_radius(0.0, false), 0.0);
        assert_eq!(selection_radius(0.0, true), 0.0);
        assert!((selection_radius(4.0, false) - 3.0).abs() < 1e-6);
        assert!((selection_radius(4.0, true) - 2.5).abs() < 1e-6);
        assert!((selection_radius(8.0, false) - 5.0).abs() < 1e-6);
        assert!((selection_radius(8.0, true) - 4.0).abs() < 1e-6);
        assert!((selection_radius(16.0, false) - 8.0).abs() < 1e-6);
        assert!((selection_radius(16.0, true) - 6.0).abs() < 1e-6);
        assert_eq!(selection_radius(24.0, false), 8.0);
        assert_eq!(selection_radius(24.0, true), 6.0);
        let mut prev_grid = -1.0_f32;
        let mut prev_compact = -1.0_f32;
        for step in 0..=24 {
            let r = step as f32;
            let grid = selection_radius(r, false);
            let compact = selection_radius(r, true);
            assert!(grid >= prev_grid && compact >= prev_compact);
            assert!(compact <= grid);
            prev_grid = grid;
            prev_compact = compact;
        }
    }

    #[test]
    fn item_selection_scales_neutrally_across_materials_themes_and_strengths() {
        use luciddesk_core::Backdrop;
        let assert_neutral = |c: windows_canvas::ColorF| {
            assert_eq!(c.r, c.g);
            assert_eq!(c.g, c.b);
            assert!((0.0..=1.0).contains(&c.r) && (0.0..=1.0).contains(&c.a));
        };
        let materials = [
            Backdrop::Mica,
            Backdrop::Mica.with_strength(0),
            Backdrop::Mica.with_strength(100),
            Backdrop::MicaAlt,
            Backdrop::Acrylic,
            Backdrop::Acrylic.with_strength(0),
            Backdrop::Acrylic.with_strength(100),
            Backdrop::LiquidGlass,
            Backdrop::LiquidGlass.with_strength(0),
            Backdrop::LiquidGlass.with_strength(100),
            Backdrop::Solid { color: 0x0020_2020, opacity: 1.0 },
            Backdrop::Solid { color: 0x0078_7878, opacity: 1.0 },
            Backdrop::Solid { color: 0x00f5_f6f8, opacity: 0.2 },
            Backdrop::Translucent { opacity: 0.0 },
            Backdrop::Translucent { opacity: 0.6 },
        ];
        for backdrop in materials {
            for dark in [false, true] {
                for light_text in [false, true] {
                    for list in [false, true] {
                        for native in [false, true] {
                            let s = item_selection(backdrop, dark, light_text, list, native);
                            for c in [s.hover, s.inactive, s.selected, s.hot_selected] {
                                assert_neutral(c);
                            }
                            assert!(
                                s.hover.a < s.inactive.a
                                    && s.inactive.a < s.selected.a
                                    && s.selected.a < s.hot_selected.a,
                                "monotonic alphas failed for {backdrop:?} dark={dark} light_text={light_text} list={list} native={native}"
                            );
                        }
                    }
                }
            }
        }
        // Light MicaAlt uses crisp elevated white selection highlights on its #DADADA surface.
        let light_mica_alt = item_selection(Backdrop::MicaAlt, false, false, false, true);
        assert_eq!(light_mica_alt.selected.r, 1.0);
        assert!(light_mica_alt.selected.a >= 0.50);
        // Non-native fallback keeps dark ink on white background.
        let light_mica_alt_fallback = item_selection(Backdrop::MicaAlt, false, false, false, false);
        assert_eq!(light_mica_alt_fallback.selected.r, 0.0);

        // Low-strength Acrylic & LiquidGlass boost alpha relative to high strength.
        let acrylic_clear = item_selection(Backdrop::Acrylic.with_strength(0), true, true, false, true);
        let acrylic_dense = item_selection(Backdrop::Acrylic.with_strength(100), true, true, false, true);
        assert!(acrylic_clear.selected.a > acrylic_dense.selected.a);
        assert!(acrylic_clear.selected.r < acrylic_dense.selected.r);

        let glass_clear = item_selection(Backdrop::LiquidGlass.with_strength(0), false, false, false, true);
        let glass_dense = item_selection(Backdrop::LiquidGlass.with_strength(100), false, false, false, true);
        assert!(glass_clear.selected.a > glass_dense.selected.a);
        assert!(glass_clear.selected.r > glass_dense.selected.r);

        // Mid-tone solid color boosts selection alpha relative to near-black / near-white solid.
        let solid_mid = item_selection(Backdrop::Solid { color: 0x0078_7878, opacity: 1.0 }, true, true, false, true);
        let solid_dark = item_selection(Backdrop::Solid { color: 0x0018_1818, opacity: 1.0 }, true, true, false, true);
        assert!(solid_mid.selected.a > solid_dark.selected.a);
    }

    #[test]
    fn search_selection_calibrates_fills_and_borders_by_material() {
        use luciddesk_core::Backdrop;
        let materials = [
            Backdrop::Mica,
            Backdrop::Mica.with_strength(0),
            Backdrop::MicaAlt,
            Backdrop::Acrylic,
            Backdrop::Acrylic.with_strength(0),
            Backdrop::Acrylic.with_strength(100),
            Backdrop::LiquidGlass,
            Backdrop::LiquidGlass.with_strength(0),
            Backdrop::LiquidGlass.with_strength(100),
            Backdrop::Solid { color: 0x0078_7878, opacity: 1.0 },
            Backdrop::Solid { color: 0x00f5_f6f8, opacity: 0.2 },
            Backdrop::Translucent { opacity: 0.1 },
            Backdrop::Translucent { opacity: 0.8 },
        ];
        for backdrop in materials {
            for dark in [false, true] {
                for light_text in [false, true] {
                    for native in [false, true] {
                        let s = search_selection(backdrop, dark, light_text, native);
                        for c in [s.hover, s.selected, s.hot_selected, s.action_hover] {
                            assert_eq!(c.r, c.g);
                            assert_eq!(c.g, c.b);
                        }
                        if let Some(b) = s.border {
                            assert_eq!(b.r, b.g);
                            assert_eq!(b.g, b.b);
                            assert!(b.a > 0.0 && b.a <= 0.20);
                        }
                        assert!(
                            s.hover.a < s.selected.a && s.selected.a < s.hot_selected.a,
                            "monotonic search selection failed for {backdrop:?} dark={dark} light_text={light_text} native={native}"
                        );
                    }
                }
            }
        }
        // LiquidGlass and Light MicaAlt always carry a crisp neutral border for selected rows.
        assert!(search_selection(Backdrop::LiquidGlass, true, true, true).border.is_some());
        assert!(search_selection(Backdrop::LiquidGlass, false, false, true).border.is_some());
        let light_mica_alt = search_selection(Backdrop::MicaAlt, false, false, true);
        assert_eq!(light_mica_alt.selected.r, 1.0);
        assert!(light_mica_alt.border.is_some());

        // Low-strength Acrylic adds a subtle border; dense Acrylic stays borderless.
        assert!(search_selection(Backdrop::Acrylic.with_strength(0), true, true, true).border.is_some());
        assert!(search_selection(Backdrop::Acrylic.with_strength(100), true, true, true).border.is_none());
        assert!(
            search_selection(Backdrop::Acrylic.with_strength(0), true, true, true).selected.a
                > search_selection(Backdrop::Acrylic.with_strength(100), true, true, true).selected.a
        );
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
