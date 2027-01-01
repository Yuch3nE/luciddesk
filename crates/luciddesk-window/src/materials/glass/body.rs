//! Interior optics used by shader constants and by the text contrast sampler.
use super::{body_opacity, strength_ramp};

/// Shared with the glass shader's constant buffer. Sampling models the
/// interior of the lens, excluding the narrow refracting rim.
#[derive(Clone, Copy, PartialEq)]
pub struct GlassBody {
    pub blur: f32,
    pub saturation: f32,
    pub tint: [f32; 3],
    pub opacity: f32,
    pub gradient: f32,
    pub sheen: f32,
    pub ambient: f32,
}

impl GlassBody {
    /// The shader passes a negative theme for dark, a positive theme for
    /// light and zero for an untinted view. Zero optics disables refraction.
    #[must_use]
    pub fn new(optics: f32, theme: f32) -> Self {
        let dark = theme < 0.;
        let enabled = optics > 0.;
        let u = if optics <= 1. {
            ((optics - 0.30) / 0.70).clamp(0., 1.) * 0.5
        } else {
            0.5 + ((optics - 1.) / 0.30).clamp(0., 1.) * 0.5
        };
        let span = 0.025 * (0.5 + 0.5 * u);
        let (opacity, gradient) = if !enabled || theme == 0. {
            (0., 0.)
        } else if dark {
            (body_opacity(u, true), span)
        } else {
            (body_opacity(u, false), -span)
        };
        let weight = if enabled { 0.45 + 0.55 * u } else { 0. };
        Self {
            blur: if enabled {
                strength_ramp(u, 1.2, 3., 4.4)
            } else {
                0.
            },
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

    #[must_use]
    pub fn color(self, source: [f32; 3], height_fraction: f32) -> [f32; 3] {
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
