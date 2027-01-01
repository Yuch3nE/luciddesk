//! Geometry shared by the GPU renderer and CPU contrast sampler.

pub(super) fn valid_size([width, height]: [u32; 2]) -> bool {
    (1..=16_384).contains(&width) && (1..=16_384).contains(&height)
}

/// A viewport in physical pixels [left, top, right, bottom] and its image mapping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub bounds: [f32; 4],
    pub mapping: [f32; 4],
}

/// Describes one surface in physical pixels. The shader packs its own uniform
/// buffer so callers can use the same geometry without a D3D device.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassFrame {
    pub size: [u32; 2],
    pub radius: f32,
    /// Physical pixels per DIP.
    pub scale: f32,
    /// Image origin relative to the viewport and scaled image dimensions.
    pub mapping: [f32; 4],
    /// RGB outside the image, in the interval [0, 1].
    pub outside: [f32; 3],
    pub tile: bool,
    pub lod: f32,
    /// Zero disables refraction.
    pub optics: f32,
    /// Negative for dark glass, positive for light glass and zero for clear glass.
    pub theme_tint: f32,
}

impl GlassFrame {
    #[must_use]
    pub const fn new(size: [u32; 2], radius: f32, scale: f32, mapping: [f32; 4]) -> Self {
        Self {
            size,
            radius,
            scale,
            mapping,
            outside: [0.; 3],
            tile: false,
            lod: 0.,
            optics: 0.,
            theme_tint: 0.,
        }
    }

    /// The texture limit of 16384 is exactly representable as a float.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn dimensions(&self) -> [f32; 2] {
        self.size.map(|v| v as f32)
    }

    /// Scale from physical coordinates to normalized texture coordinates.
    #[must_use]
    pub fn inverse_image_size(&self) -> [f32; 2] {
        [self.mapping[2], self.mapping[3]].map(|size| if size == 0. { 0. } else { 1. / size })
    }

    /// Width of the optical edge in physical pixels.
    #[must_use]
    pub fn bevel_width(&self) -> f32 {
        let [w, h] = self.dimensions();
        let dpi = self.scale.max(0.);
        (self.radius * 2.1)
            .clamp(14. * dpi, 22. * dpi)
            .min(w.min(h) * 0.36)
    }

    pub(super) fn drawable(&self, regions: &[Region]) -> bool {
        fn valid_image(mapping: [f32; 4]) -> bool {
            mapping[2] > 0. && mapping[3] > 0. && mapping.iter().all(|v| v.is_finite())
        }
        valid_size(self.size)
            && self.scale.is_finite()
            && self.scale > 0.
            && self.radius.is_finite()
            && self.radius >= 0.
            && self.lod.is_finite()
            && self.optics.is_finite()
            && self.theme_tint.is_finite()
            && self.outside.iter().all(|v| v.is_finite())
            && valid_image(self.mapping)
            && regions.iter().all(|r| {
                let [left, top, right, bottom] = r.bounds;
                r.bounds.iter().all(|v| v.is_finite())
                    && left < right
                    && top < bottom
                    && valid_image(r.mapping)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_frames_are_rejected_before_resizing_or_recording() {
        let frame = GlassFrame::new([192, 108], 8., 1.5, [-20., 0., 320., 180.]);
        assert!(frame.drawable(&[]));
        assert!(
            !GlassFrame {
                size: [0, 108],
                ..frame
            }
            .drawable(&[])
        );
        assert!(
            !GlassFrame {
                size: [16_385, 108],
                ..frame
            }
            .drawable(&[])
        );
        assert!(
            !GlassFrame {
                scale: f32::NAN,
                ..frame
            }
            .drawable(&[])
        );
        assert!(
            !GlassFrame {
                mapping: [0.; 4],
                ..frame
            }
            .drawable(&[])
        );
        let region = Region {
            bounds: [0., 0., 96., 108.],
            mapping: frame.mapping,
        };
        assert!(frame.drawable(&[region]));
        assert!(!frame.drawable(&[Region {
            bounds: [4., 0., 2., 10.],
            ..region
        }]));
        assert!(!frame.drawable(&[Region {
            mapping: [0.; 4],
            ..region
        }]));
    }
}
