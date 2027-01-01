//! CPU-only thumbnail optics. Sample the scene once and recolor it on slider
//! changes without capturing a desktop or acquiring a compositor.
use super::{coverage, optics_scale, rim::profile, smoothstep, tint_alpha};
use crate::materials::palette::channel;

/// Cached refraction and directional rim of a single sample.
#[derive(Clone, Copy, Default)]
pub struct PreviewPixel {
    ray: [u8; 3],
    alpha: u8,
    highlight: bool,
}

impl PreviewPixel {
    /// All coordinates are in DIPs. The caller supplies both the image-space
    /// point and its offset from the center of the glass. The sampler receives
    /// absolute image coordinates and an illustrative blur radius.
    pub fn sample(
        point: [f32; 2],
        offset: [f32; 2],
        half: [f32; 2],
        radius: f32,
        background: [u8; 3],
        scene: impl Fn(f32, f32, f32) -> [u8; 3],
    ) -> Self {
        let rim = profile(offset[0], offset[1], half, radius, 1.);
        Self {
            ray: refract(point, offset, half, radius, background, scene),
            alpha: (rim >> 24) as u8,
            highlight: rim & 255 != 0,
        }
    }
}

/// Fixed per-frame settings for a deterministic preview of the glass material.
pub struct GlassPreview {
    alpha: f32,
    optics: f32,
    tint_alpha: f32,
    tint: [f32; 3],
}

impl GlassPreview {
    #[must_use]
    pub fn new(strength: u8, dark: bool) -> Self {
        Self {
            alpha: f32::from(coverage(strength)) / 255.,
            optics: (optics_scale(strength) / 1.30).clamp(0., 1.),
            tint_alpha: tint_alpha(strength, dark),
            tint: if dark {
                [12., 15., 22.]
            } else {
                [249., 251., 255.]
            },
        }
    }

    /// Composite a cached sample in 0–255 sRGB, before outer edge coverage.
    #[must_use]
    pub fn shade(&self, background: [f32; 3], sample: PreviewPixel) -> [f32; 3] {
        let refracted = mix(background, sample.ray.map(f32::from), self.optics);
        let body = mix(refracted, self.tint, self.tint_alpha);
        let highlight = if sample.highlight { 255. } else { 0. };
        mix(
            body,
            [highlight; 3],
            f32::from(sample.alpha) / 255. * self.alpha,
        )
    }
}

fn mix(a: [f32; 3], b: [f32; 3], amount: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * amount)
}

fn circle_map(t: f32) -> f32 {
    1.0 - (1.0 - t * t).max(0.0).sqrt()
}

// Sample seven wavelengths along the curved bevel. Flat areas keep the
// original scene color until the per-frame tint is applied.
fn refract(
    [x, y]: [f32; 2],
    [px, py]: [f32; 2],
    [half_w, half_h]: [f32; 2],
    radius: f32,
    background: [u8; 3],
    scene: impl Fn(f32, f32, f32) -> [u8; 3],
) -> [u8; 3] {
    let qx = px.abs() - half_w + radius;
    let qy = py.abs() - half_h + radius;
    let cx = qx.max(0.0);
    let cy = qy.max(0.0);
    let len = cx.hypot(cy);
    let depth = radius - len - qx.max(qy).min(0.0);
    let bevel = 20.0_f32;
    let t = (1.0 - depth / bevel).clamp(0.0, 1.0);
    if t <= 0.0 {
        return background;
    }
    let clear = smoothstep(0.02, 0.96, t);
    let grad_r = (radius * 1.5).max(8.0).min(half_w.min(half_h));
    let qgx = px.abs() - half_w + grad_r;
    let qgy = py.abs() - half_h + grad_r;
    let cgx = qgx.max(0.0);
    let cgy = qgy.max(0.0);
    let lg = cgx.hypot(cgy);
    let blend = smoothstep(-bevel, bevel, qgx - qgy);
    let corner_w = smoothstep(0.0, grad_r, lg);
    let (cur_x, cur_y) = if lg > 1e-3 {
        (cgx / lg, cgy / lg)
    } else {
        (0.0, 0.0)
    };
    let sx = px.signum() * (blend + (cur_x - blend) * corner_w);
    let sy = py.signum() * ((1.0 - blend) + (cur_y - (1.0 - blend)) * corner_w);
    let plen = px.hypot(py).max(1.0);
    let gx = sx + 0.22 * px / plen;
    let gy = sy + 0.22 * py / plen;
    let glen = gx.hypot(gy).max(1e-4);
    let (gx, gy) = (gx / glen, gy / glen);

    let d = circle_map(t) * bevel * 1.18;
    let rx = x + gx * d;
    let ry = y + gy * d;
    let quadrant = (px * py).abs() / (half_w * half_h).max(1.0);
    let disp = d * (0.14 + 0.34 * quadrant);
    let sample_bg = |sx, sy, blur| scene(sx, sy, blur).map(f32::from);
    let c_red = sample_bg(rx + gx * disp, ry + gy * disp, 1.0);
    let c_orange = sample_bg(
        rx + gx * disp * (2.0 / 3.0),
        ry + gy * disp * (2.0 / 3.0),
        1.0,
    );
    let c_yellow = sample_bg(
        rx + gx * disp * (1.0 / 3.0),
        ry + gy * disp * (1.0 / 3.0),
        1.0,
    );
    let c_green = sample_bg(rx, ry, 1.0);
    let c_cyan = sample_bg(
        rx - gx * disp * (1.0 / 3.0),
        ry - gy * disp * (1.0 / 3.0),
        1.0,
    );
    let c_blue = sample_bg(
        rx - gx * disp * (2.0 / 3.0),
        ry - gy * disp * (2.0 / 3.0),
        1.0,
    );
    let c_purple = sample_bg(rx - gx * disp, ry - gy * disp, 1.0);
    let mut ray = [
        (c_red[0] + c_orange[0] + c_yellow[0]) / 3.5 + c_purple[0] / 7.0,
        c_orange[1] / 7.0 + (c_yellow[1] + c_green[1] + c_cyan[1]) / 3.5,
        (c_cyan[2] + c_blue[2] + c_purple[2]) / 3.0,
    ];
    let luma = 0.2126 * ray[0] + 0.7152 * ray[1] + 0.0722 * ray[2];
    ray = ray.map(|c| (luma + (c - luma) * (1.0 + 0.45 * clear)).clamp(0.0, 255.0));
    let env = sample_bg(
        x + gx * 2.0 * depth.max(0.0),
        y + gy * 2.0 * depth.max(0.0),
        3.5,
    );
    let fresnel = 0.05 + 0.42 * t.powf(3.5);
    let mut color = mix(ray, env, clear * fresnel);
    let light_dot = -0.64 * gx - 0.77 * gy;
    let glare_w =
        (light_dot.max(0.0).powi(3) + (-light_dot).max(0.0).powi(4) * 0.62) * t.powf(4.5) * 0.42;
    let glare_color = ray.map(|c| ((c * 1.65 + 71.0).min(255.0) * 0.55 + 255.0 * 0.45).min(255.0));
    color = mix(color, glare_color, glare_w);
    color.map(channel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_keeps_the_scene_and_recoloring_never_resamples_the_edges() {
        let background = [61, 134, 231];
        let center = PreviewPixel::sample(
            [100., 80.],
            [0., 0.],
            [90., 60.],
            8.,
            background,
            |_, _, _| panic!("no refraction in the center"),
        );
        assert_eq!(center.ray, background);
        assert_eq!(center.alpha, 0);
        let calls = std::cell::Cell::new(0);
        let edge = PreviewPixel::sample(
            [100., 20.5],
            [0., -59.5],
            [90., 60.],
            8.,
            background,
            |_, _, _| {
                calls.set(calls.get() + 1);
                background
            },
        );
        assert!(edge.alpha > 0);
        for dark in [false, true] {
            for strength in [0, 50, 100] {
                let preview = GlassPreview::new(strength, dark);
                let bg = background.map(f32::from);
                assert_ne!(preview.shade(bg, edge), preview.shade(bg, center));
            }
        }
        assert_eq!(calls.get(), 8);
    }
}
