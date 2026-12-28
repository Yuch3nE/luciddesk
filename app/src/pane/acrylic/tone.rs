//! Model the material in encoded sRGB first. Relative luminance for text
//! contrast is computed only after the wallpaper, material and overlays mix.
use luciddesk_core::Backdrop;

#[derive(Clone, Copy, PartialEq)]
pub(in crate::pane) enum MaterialTone {
    Flat {
        rgb: [f32; 3],
        alpha: f32,
    },
    Native {
        channel: f32,
        luminosity: f32,
        tint: f32,
        blur: f32,
    },
    Glass(GlassBody),
}

impl MaterialTone {
    pub const CLEAR: Self = Self::Flat {
        rgb: [0.; 3],
        alpha: 0.,
    };

    pub fn new(material: Backdrop, dark: bool) -> Self {
        match material.base() {
            Backdrop::Solid { color, opacity } => {
                let [_, r, g, b] = color.to_be_bytes();
                Self::Flat {
                    rgb: [r, g, b].map(|c| f32::from(c) / 255.),
                    // CompositionColorBrush stores the opacity in a byte.
                    alpha: (opacity.clamp(0., 1.) * 255.).round() / 255.,
                }
            }
            Backdrop::Acrylic | Backdrop::Mica | Backdrop::MicaAlt => {
                let (base, tint) = super::material_colors(material, dark);
                Self::Native {
                    channel: f32::from(base.R) / 255.,
                    luminosity: f32::from(base.A) / 255.,
                    tint: f32::from(tint.A) / 255.,
                    blur: if material.base() == Backdrop::Acrylic {
                        12.
                    } else {
                        32.
                    },
                }
            }
            Backdrop::LiquidGlass => Self::Glass(GlassBody::new(
                super::glass_optics_scale(material.strength().unwrap_or(50)),
                if dark { -1. } else { 1. },
            )),
            _ => Self::CLEAR,
        }
    }

    pub fn retains_detail(self) -> bool {
        match self {
            Self::Flat { alpha, .. } => alpha < 0.35,
            Self::Glass(body) => body.opacity < 0.35 && body.blur < 2.5,
            Self::Native { blur, luminosity, .. } => blur <= 12. && luminosity < 0.20,
        }
    }

    pub fn blur(self) -> f32 {
        match self {
            Self::Flat { .. } => 0.,
            Self::Native { blur, .. } => blur,
            Self::Glass(glass) => glass.blur,
        }
    }

    /// Conservative background when a wallpaper grid is unavailable. The two
    /// extrema are also useful for deciding whether sampling can change ink.
    pub fn limit(self, light_ink: bool) -> [f32; 3] {
        let behind = if light_ink { 1. } else { 0. };
        let limit = match self {
            Self::Flat { .. } => self.color([behind; 3], 0.),
            Self::Native {
                channel,
                luminosity,
                tint,
                ..
            } => {
                // After SetLum, each channel is bounded by its share of the
                // luminosity budget. Include saturated wallpaper, not just gray.
                let budget = if light_ink { channel } else { 1. - channel };
                [0.30, 0.59, 0.11].map(|weight| {
                    let peak = (budget / weight).min(1.);
                    let bound = 1. - luminosity + luminosity * (peak + (budget - peak) * tint);
                    if light_ink { bound } else { 1. - bound }
                })
            }
            Self::Glass(glass) => {
                let alpha = (glass.opacity - glass.gradient.abs()).max(0.);
                let sheen = if light_ink {
                    glass.sheen + glass.ambient
                } else {
                    0.
                };
                glass.tint.map(|v| {
                    let base = behind + (v - behind) * alpha;
                    base + (1. - base) * sheen
                })
            }
        };
        // The material can be written to an intermediate 8-bit target before
        // the foreground scrim is blended. Bound both composition paths.
        crate::pane::theme::readability::worst_rounding(limit, light_ink)
    }

    /// A tightly bounded dark native brush can keep white text without
    /// sampling or a fallback overlay. Both decisions must use the same bound.
    pub fn white_is_safe(self) -> bool {
        use crate::pane::theme::readability::{TEXT_CONTRAST, ratios};
        self.dark_native_ceiling().is_some_and(|peak| ratios(peak).0 >= TEXT_CONTRAST)
    }

    pub fn needs_wallpaper(self, light_text: bool) -> bool {
        use crate::pane::theme::readability::{TEXT_CONTRAST, ratios};
        use luciddesk_window::control_style::relative_luminance_f32;
        match self {
            Self::Flat { alpha, .. } => alpha < 1.,
            Self::Glass(_) => true,
            Self::Native { luminosity, tint, .. } => {
                if (luminosity >= 1. && tint >= 1.) || (light_text && self.white_is_safe()) {
                    return false;
                }
                let (white, black) = ratios(relative_luminance_f32(self.limit(light_text)));
                (if light_text { white } else { black }) < TEXT_CONTRAST
            }
        }
    }

    /// A tighter ceiling for white secondary text on stable dark native
    /// brushes. Independent per-channel maxima would turn nearly every gray
    /// caption white. `SetLum` constrains 0.30 R + 0.59 G + 0.11 B to `channel`.
    /// Below 0.30 only blue can saturate. Since linearized sRGB is convex, its
    /// maximum occurs at one of the four vertices of that clipped plane.
    pub fn dark_native_ceiling(self) -> Option<f32> {
        let Self::Native {
            channel,
            luminosity,
            tint,
            ..
        } = self
        else {
            return None;
        };
        if channel >= 0.30 {
            return None;
        }
        let base = 1. - luminosity + luminosity * channel * tint;
        let gain = luminosity * (1. - tint);
        let mut peak = 0.0_f32;
        for blue in [0., (channel / 0.11).min(1.)] {
            let remaining = (channel - 0.11 * blue).max(0.);
            for rgb in [[remaining / 0.30, 0., blue], [0., remaining / 0.59, blue]] {
                let upper = rgb.map(|v| base + gain * v + 0.5 / 255.);
                peak = peak.max(luciddesk_window::control_style::relative_luminance_f32(
                    upper,
                ));
            }
        }
        Some(peak)
    }

    pub fn color(self, source: [f32; 3], height_fraction: f32) -> [f32; 3] {
        match self {
            Self::Flat { rgb, alpha } => {
                std::array::from_fn(|i| source[i] + (rgb[i] - source[i]) * alpha)
            }
            Self::Native {
                channel,
                luminosity,
                tint,
                ..
            } => {
                // The composition graph first sets luminosity (with gamut clipping)
                // and then blends in a neutral tint at the resulting luminosity.
                // These are the non-separable blend coefficients, not WCAG weights.
                let l = 0.30 * source[0] + 0.59 * source[1] + 0.11 * source[2];
                let [r, g, b] = source.map(|v| v - l);
                let low = r.min(g).min(b);
                let high = r.max(g).max(b);
                let mut scale = 1.0_f32;
                if channel + low < 0. {
                    scale = -channel / low;
                }
                if channel + high > 1. {
                    scale = scale.min((1. - channel) / high);
                }
                let level = l + (channel - l) * luminosity;
                let chroma = (1. + (scale - 1.) * luminosity) * (1. - tint);
                [r, g, b].map(|v| (level + v * chroma).clamp(0., 1.))
            }
            Self::Glass(glass) => glass.color(source, height_fraction),
        }
    }
}

/// Shared with the glass shader's constant buffer. Sampling models the
/// interior of the lens, excluding the narrow refracting rim.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::pane) struct GlassBody {
    pub blur: f32,
    pub saturation: f32,
    pub tint: [f32; 3],
    pub opacity: f32,
    pub gradient: f32,
    pub sheen: f32,
    pub ambient: f32,
}

impl GlassBody {
    pub fn new(optics: f32, theme: f32) -> Self {
        let dark = theme < 0.;
        let enabled = optics > 0.;
        let u = if optics <= 1. {
            ((optics - 0.30) / 0.70).clamp(0., 1.) * 0.5
        } else {
            0.5 + ((optics - 1.) / 0.30).clamp(0., 1.) * 0.5
        };
        let ramp = |low: f32, mid: f32, high: f32| {
            if u <= 0.5 {
                low + (mid - low) * (u * 2.)
            } else {
                mid + (high - mid) * ((u - 0.5) * 2.)
            }
        };
        let span = 0.025 * (0.5 + 0.5 * u);
        let (opacity, gradient) = if !enabled || theme == 0. {
            (0., 0.)
        } else if dark {
            (ramp(0.08, 0.28, 0.52), span)
        } else {
            (ramp(0.10, 0.30, 0.54), -span)
        };
        let weight = if enabled { 0.45 + 0.55 * u } else { 0. };
        Self {
            blur: if enabled { ramp(1.2, 3., 4.4) } else { 0. },
            saturation: 1. + 0.40 * optics.clamp(0., 1.),
            tint: if dark {
                [0.048, 0.060, 0.088]
            } else {
                [0.976, 0.984, 0.998]
            },
            opacity,
            gradient,
            sheen: (if dark { 0.038 } else { 0.058 }) * weight,
            ambient: if theme == 0. { 0.018 * weight } else { 0. },
        }
    }

    fn color(self, source: [f32; 3], height_fraction: f32) -> [f32; 3] {
        let y = height_fraction.clamp(0., 1.);
        let l = 0.2126 * source[0] + 0.7152 * source[1] + 0.0722 * source[2];
        let alpha = (self.opacity + self.gradient * (2. * y - 1.)).clamp(0., 1.);
        let sheen = self.sheen * (1. - y) * (1. - y) + self.ambient;
        std::array::from_fn(|i| {
            let vibrant = (l + (source[i] - l) * self.saturation).clamp(0., 1.);
            let tinted = vibrant + (self.tint[i] - vibrant) * alpha;
            tinted + (1. - tinted) * sheen
        })
    }
}
