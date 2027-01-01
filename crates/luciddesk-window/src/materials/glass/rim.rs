//! Directional highlights and scalable edge textures shared by glass plates.
use super::{GlassStyle, smoothstep};
use crate::{composition::NineGridTexture, materials::palette::channel};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, Weak},
};
use windows::{UI::Composition::Compositor, core::Result};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct RimKey {
    cap: u32,
    radius: u32,
    scale: u32,
    frosted: bool,
    dark: bool,
}

impl RimKey {
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "physical window dimensions fit f32 and the rounded tile inset is capped at 256"
    )]
    pub(super) fn new(
        [width, height]: [u32; 2],
        radius: f32,
        scale: f32,
        style: GlassStyle,
    ) -> Self {
        let limit = width.min(height).saturating_sub(2) / 2;
        let radius = radius.clamp(0., limit as f32);
        let frosted = style.veil.is_some();
        let min_cap = if frosted { 22.0 * scale } else { 10.0 * scale };
        Self {
            cap: (radius.max(min_cap).ceil() as u32).min(limit).clamp(1, 256),
            radius: radius.to_bits(),
            scale: scale.to_bits(),
            frosted,
            // The narrow desktop profile is independent of the theme.
            dark: frosted && style.dark,
        }
    }

    pub(super) fn themed(self, dark: bool) -> Self {
        Self {
            dark: self.frosted && dark,
            ..self
        }
    }
}

#[derive(Default)]
pub(in crate::materials) struct RimCache {
    tiles: RefCell<HashMap<RimKey, Weak<NineGridTexture>>>,
}

struct EdgeGeometry {
    depth: f32,
    nx: f32,
    ny: f32,
    key: f32,
    back: f32,
}

// Shared corner-continuous SDF normal & 45-degree directional lighting for both
// desktop and floating Liquid Glass NineGrid optical rims.
fn edge_geometry(
    x: f32,
    y: f32,
    half: [f32; 2],
    radius: f32,
    scale: f32,
    band: f32,
    corner_ratio: f32,
) -> Option<EdgeGeometry> {
    let qx = x.abs() - half[0] + radius;
    let qy = y.abs() - half[1] + radius;
    let norm = qx.max(0.).hypot(qy.max(0.));
    let depth = (radius - norm - qx.max(qy).min(0.)).max(0.) / scale;
    if depth >= band {
        return None;
    }
    let (horizontal, vertical) = (qx / scale, qy / scale);
    let norm_dip = norm / scale;
    let blend = smoothstep(-band, band, horizontal - vertical);
    let (cx, cy) = if norm_dip > 1e-4 {
        (horizontal.max(0.) / norm_dip, vertical.max(0.) / norm_dip)
    } else {
        (blend, 1. - blend)
    };
    let corner_w = smoothstep(0., band * corner_ratio, norm_dip);
    let (dx, dy) = (
        blend + (cx - blend) * corner_w,
        (1. - blend) + (cy - (1. - blend)) * corner_w,
    );
    let nlen = dx.hypot(dy).max(1e-4);
    let (nx, ny) = (dx / nlen, dy / nlen);
    let light = -0.64 * nx * x.signum() - 0.77 * ny * y.signum();
    Some(EdgeGeometry {
        depth,
        nx,
        ny,
        key: light.max(0.),
        back: (-light).max(0.),
    })
}

/// Premultiplied BGRA8 at a desktop rim pixel, relative to the rectangle center.
/// All lengths are in physical pixels. The scale converts DIPs to pixels.
#[must_use]
pub(super) fn profile(x: f32, y: f32, half: [f32; 2], radius: f32, scale: f32) -> u32 {
    let Some(EdgeGeometry {
        depth, key, back, ..
    }) = edge_geometry(x, y, half, radius, scale, 6.0, 0.7)
    else {
        return 0;
    };
    // Razor-sharp 1px Apple dual-arc specular rim: crisp cut-crystal highlight
    // concentrated on the 45-degree top-left & bottom-right arcs, with a
    // whisper-thin neutral edge and minimal dark recess (no thick plastic bevel).
    let dual_arc = key.powi(3) + 0.58 * back.powi(4);
    let crest = (0.07 + 0.54 * dual_arc + 0.22 * key) * (-((depth - 0.50) / 0.56).powi(2)).exp();
    let inner = (0.025 * key.powi(2) + 0.015 * back.powi(3)) * (-(depth / 1.3).powi(2)).exp();
    let recess = (0.016 + 0.032 * (1. - key) * (1. - 0.5 * back.powi(2)))
        * (-((depth - 1.8) / 1.1).powi(2)).exp();
    let brightness = crest + inner - recess;
    let alpha = channel(brightness.abs() * 255.);
    if brightness > 0. {
        u32::from_be_bytes([alpha; 4])
    } else {
        u32::from(alpha) << 24
    }
}

// 20 DIP Apple Liquid Glass optical bevel for floating windows (Menus & Settings):
// combines a crisp 45-degree dual-arc specular crest, curved Fresnel bevel sheen,
// subtle corner prismatic dispersion caustics, and a tight glass-thickness recess.
fn floating_profile(x: f32, y: f32, half: [f32; 2], radius: f32, scale: f32, dark: bool) -> u32 {
    let band = 20.0_f32;
    let Some(EdgeGeometry {
        depth,
        nx,
        ny,
        key,
        back,
    }) = edge_geometry(x, y, half, radius, scale, band, 0.65)
    else {
        return 0;
    };
    let dual_arc = key.powi(3) + 0.62 * back.powi(4);

    // 1) Razor-sharp 1px luminous crystal crest at the outer lip.
    let crest_scale = if dark { 1.0 } else { 0.88 };
    let crest = crest_scale
        * (0.08 + 0.56 * dual_arc + 0.22 * key)
        * (-((depth - 0.50) / 0.56).powi(2)).exp();

    // 2) Apple circleMap convex bevel sheen across the curved rim.
    let t = (1.0 - depth / band).clamp(0.0, 1.0);
    let curve = 1.0 - (1.0 - t * t).sqrt();
    let bevel = (if dark { 0.065 } else { 0.10 }) * curve * (0.28 + 0.72 * key + 0.32 * back);

    // 3) Subtle Fresnel prismatic corner dispersion (cool cyan-sapphire outer
    // fringe transitioning to warm champagne/rose inner caustic).
    let corner = (nx.abs() * ny.abs() * 4.0).clamp(0.0, 1.0);
    let prism_env = (-((depth - 3.2) / 3.2).powi(2)).exp() * (0.20 + 0.80 * corner);
    let prism_strength = if dark { 0.12 } else { 0.09 };
    let outer_w = smoothstep(5.2, 0.9, depth);
    let inner_w = smoothstep(1.8, 6.2, depth);
    let cool = prism_strength * prism_env * (0.35 + 0.65 * key) * outer_w;
    let warm = prism_strength * prism_env * (0.30 + 0.70 * (back + 0.4 * key).min(1.0)) * inner_w;

    let lit_r = (crest + bevel + cool * 0.35 + warm * 1.00).clamp(0.0, 1.0);
    let lit_g = (crest + bevel + cool * 0.86 + warm * 0.68).clamp(0.0, 1.0);
    let lit_b = (crest + bevel + cool * 1.00 + warm * 0.88).clamp(0.0, 1.0);
    let lit_a = lit_r.max(lit_g).max(lit_b).clamp(0.0, 1.0);

    // 4) Delicate glass-thickness recess inside the neutral/shadowed lip, plus a
    // whisper-thin cool-slate outer silhouette in Light mode so floating menus and
    // settings remain cleanly separated even over bright white wallpapers.
    let recess_a = (if dark { 0.035 } else { 0.055 })
        * (1.0 - 0.65 * key)
        * (-((depth - 2.6) / 1.8).powi(2)).exp();
    let light_outline_a = if dark {
        0.0
    } else {
        0.14 * (1.0 - 0.55 * key) * (-((depth - 0.55) / 0.52).powi(2)).exp()
    };
    let dark_a = (recess_a + light_outline_a * (1.0 - recess_a)).clamp(0.0, 1.0);

    let out_a = (lit_a + dark_a * (1.0 - lit_a)).clamp(0.0, 1.0);
    let dark_w = dark_a * (1.0 - lit_a);
    u32::from_be_bytes([
        channel(out_a * 255.0),
        channel((lit_r + dark_w * 0.08).min(out_a) * 255.0),
        channel((lit_g + dark_w * 0.12).min(out_a) * 255.0),
        channel((lit_b + dark_w * 0.20).min(out_a) * 255.0),
    ])
}

impl RimCache {
    #[expect(
        clippy::cast_precision_loss,
        reason = "rim textures are at most 514 pixels wide"
    )]
    pub(super) fn texture(
        &self,
        compositor: &Compositor,
        key: RimKey,
    ) -> Result<Arc<NineGridTexture>> {
        if let Some(tile) = self.tiles.borrow().get(&key).and_then(Weak::upgrade) {
            return Ok(tile);
        }
        let RimKey {
            cap,
            radius,
            scale,
            frosted,
            dark,
        } = key;
        let side = cap * 2 + 2;
        let half = side as f32 / 2.;
        let rim: Vec<u32> = (0..side * side)
            .map(|i| {
                let x = (i % side) as f32 + 0.5 - half;
                let y = (i / side) as f32 + 0.5 - half;
                if frosted {
                    floating_profile(
                        x,
                        y,
                        [half; 2],
                        f32::from_bits(radius),
                        f32::from_bits(scale),
                        dark,
                    )
                } else {
                    profile(
                        x,
                        y,
                        [half; 2],
                        f32::from_bits(radius),
                        f32::from_bits(scale),
                    )
                }
            })
            .collect();
        let tile = Arc::new(NineGridTexture::upload(compositor, cap, &rim)?);
        // A compositor call can reenter on the same thread. Borrow only to
        // look up or publish a complete texture, never during the upload.
        let mut cache = self.tiles.borrow_mut();
        if let Some(shared) = cache.get(&key).and_then(Weak::upgrade) {
            return Ok(shared);
        }
        cache.retain(|_, value| value.strong_count() > 0);
        cache.insert(key, Arc::downgrade(&tile));
        Ok(tile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lens_has_clear_center_and_directional_rim() {
        assert_eq!(profile(0., 0., [30.; 2], 18., 1.), 0);
        // Sample the 1px physical rim crest (depth = 0.5 DIP) on top vs bottom.
        let top = profile(0., -29.5, [30.; 2], 18., 1.);
        let bottom = profile(0., 29.5, [30.; 2], 18., 1.);
        assert!(
            top > bottom && (top >> 24) >= 100,
            "top={top:#x} bottom={bottom:#x}"
        );
        assert_eq!(
            profile(0., -29.5, [30.; 2], 18., 1.),
            profile(0., -59.0, [60.; 2], 36., 2.)
        );
    }

    #[test]
    fn small_radius_corner_normal_is_continuous_and_has_tight_recess() {
        // Default 6 DIP corner radius must not show a 45-degree seam across x == y.
        let a = profile(-28.2, -28.0, [30.; 2], 6., 1.);
        let b = profile(-28.0, -28.2, [30.; 2], 6., 1.);
        assert!(
            (a >> 24).abs_diff(b >> 24) <= 6,
            "diagonal seam: {a:#x} vs {b:#x}"
        );
        // Neutral inner edge (depth ~2.5 DIP) carries a subtle tight recess without milky haze.
        let shaded = profile(26.5, -26.5, [30.; 2], 6., 1.);
        assert_eq!(shaded & 0x00ff_ffff, 0);
        assert!(
            (shaded >> 24) >= 4,
            "expected tight recessed shadow, got {shaded:#x}"
        );
        // Beyond 6 DIPs from the edge the rim is completely clear (no wide cloudy halo).
        assert_eq!(profile(0., -23.0, [30.; 2], 6., 1.), 0);
    }

    #[test]
    fn floating_profile_has_20_dip_prismatic_bevel_and_clear_center() {
        assert_eq!(floating_profile(0., 0., [40.; 2], 8., 1., true), 0);
        let crest = floating_profile(0., -39.4, [40.; 2], 8., 1., true);
        let bevel = floating_profile(-36.0, -36.0, [40.; 2], 8., 1., true);
        assert!(
            (crest >> 24) >= 120,
            "expected crisp top specular crest, got {crest:#x}"
        );
        assert!(
            (bevel >> 24) >= 10,
            "expected curved corner optical bevel, got {bevel:#x}"
        );
        // Outer top-left corner caustic carries subtle cool-blue/cyan dispersion (B > R).
        let r = (bevel >> 16) & 255;
        let b = bevel & 255;
        assert!(b >= r, "expected cool corner dispersion, got r={r} b={b}");
        // Light mode floating glass adds a crisp cool-slate neutral edge silhouette.
        let dark_neutral = floating_profile(39.4, -39.4, [40.; 2], 8., 1., true);
        let light_neutral = floating_profile(39.4, -39.4, [40.; 2], 8., 1., false);
        assert!(
            (light_neutral >> 24) > (dark_neutral >> 24),
            "expected stronger light-mode outer edge separation: light={light_neutral:#x} dark={dark_neutral:#x}"
        );
    }

    #[test]
    fn normalized_keys_reuse_desktop_tiles_but_distinguish_frosted_themes() {
        let key = |size, r, scale, dark, frosted: bool| {
            RimKey::new(
                size,
                r,
                scale,
                GlassStyle {
                    strength: 50,
                    dark,
                    veil: frosted.then(windows::UI::Color::default),
                },
            )
        };
        let clear = key([180, 120], 6., 1.5, false, false);
        assert_eq!(clear, key([260, 190], 6., 1.5, true, false));
        assert_ne!(clear, key([180, 120], 6., 2., false, false));
        let floating = key([180, 120], 6., 1.5, false, true);
        assert_ne!(clear, floating);
        assert_ne!(floating, floating.themed(true));
        assert_eq!(key([1, 0], 100., 2., true, true).cap, 1);
        assert_eq!(key([4000, 3000], 900., 1., false, false).cap, 256);
    }
}
