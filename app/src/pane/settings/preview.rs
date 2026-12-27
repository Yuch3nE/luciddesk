//! Deterministic wallpaper study; illustrative, not a capture of the DWM backdrop.
use super::*;
use std::sync::{Arc, Mutex, Weak};

fn mix(a: [f32; 3], b: [f32; 3], amount: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * amount)
}
fn rgb(value: u32) -> [f32; 3] {
    [
        ((value >> 16) & 255) as f32,
        ((value >> 8) & 255) as f32,
        (value & 255) as f32,
    ]
}
// Non-separable luminosity/color blend, with gamut clipping preserving luminance.
fn luminance(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}
fn set_luminance(c: [f32; 3], value: f32) -> [f32; 3] {
    let delta = value - luminance(c);
    let mut result = c.map(|v| v + delta);
    let min = result.into_iter().fold(f32::INFINITY, f32::min);
    if min < 0.0 {
        result = result.map(|v| value + (v - value) * value / (value - min));
    }
    let max = result.into_iter().fold(f32::NEG_INFINITY, f32::max);
    if max > 255.0 {
        result = result.map(|v| value + (v - value) * (255.0 - value) / (max - value));
    }
    result
}

// Layout and bitmap sampling share the same logical coordinates.
pub(super) const WIDTH: f32 = 240.0;
pub(super) const HEIGHT: f32 = 136.0;
pub(super) const PANEL_X: f32 = 14.0;
pub(super) const PANEL_Y: f32 = 16.0;
pub(super) const PANEL_WIDTH: f32 = 172.0;
pub(super) const PANEL_HEIGHT: f32 = HEIGHT - 2.0 * PANEL_Y;
pub(super) const RADIUS: f32 = 6.0;
const SCALE: f32 = 2.0;
pub(super) const BITMAP_WIDTH: u32 = (WIDTH * SCALE) as u32;
pub(super) const BITMAP_HEIGHT: u32 = (HEIGHT * SCALE) as u32;

struct Sample {
    background: [u8; 3],
    acrylic: [u8; 3],
    mica: [u8; 3],
    glass: [u8; 3],
    coverage: f32,
    rim: u32,
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn circle_map(t: f32) -> f32 {
    1.0 - (1.0 - t * t).max(0.0).sqrt()
}

// Mirror glass.hlsl's Apple Regular Liquid Glass pipeline (vibrancy + subtle
// optical softness + circleMap convex wrap refraction + 7-band corner-focused
// spectral dispersion + colored glare) while leaving the center pixel pure for
// contrast invariance tests.
fn glass_landscape(x: f32, y: f32, px: f32, py: f32, background: [u8; 3]) -> [u8; 3] {
    let half_w = PANEL_WIDTH * 0.5;
    let half_h = PANEL_HEIGHT * 0.5;
    let qx = px.abs() - half_w + RADIUS;
    let qy = py.abs() - half_h + RADIUS;
    let cx = qx.max(0.0);
    let cy = qy.max(0.0);
    let len = cx.hypot(cy);
    let depth = RADIUS - len - qx.max(qy).min(0.0);
    let bevel = 20.0_f32;
    let t = (1.0 - depth / bevel).clamp(0.0, 1.0);
    if t <= 0.0 {
        return background;
    }
    let clear = smoothstep(0.02, 0.96, t);
    let grad_r = (RADIUS * 1.5).max(8.0).min(half_w.min(half_h));
    let qgx = px.abs() - half_w + grad_r;
    let qgy = py.abs() - half_h + grad_r;
    let cgx = qgx.max(0.0);
    let cgy = qgy.max(0.0);
    let lg = cgx.hypot(cgy);
    let blend = smoothstep(-bevel, bevel, qgx - qgy);
    let corner_w = smoothstep(0.0, grad_r, lg);
    let (cur_x, cur_y) = if lg > 1e-3 { (cgx / lg, cgy / lg) } else { (0.0, 0.0) };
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
    let sample_bg = |sx: f32, sy: f32, blur: f32| {
        landscape(sx.clamp(0.0, WIDTH), sy.clamp(0.0, HEIGHT), blur).map(f32::from)
    };
    let c_red = sample_bg(rx + gx * disp, ry + gy * disp, 1.0);
    let c_orange = sample_bg(rx + gx * disp * (2.0 / 3.0), ry + gy * disp * (2.0 / 3.0), 1.0);
    let c_yellow = sample_bg(rx + gx * disp * (1.0 / 3.0), ry + gy * disp * (1.0 / 3.0), 1.0);
    let c_green = sample_bg(rx, ry, 1.0);
    let c_cyan = sample_bg(rx - gx * disp * (1.0 / 3.0), ry - gy * disp * (1.0 / 3.0), 1.0);
    let c_blue = sample_bg(rx - gx * disp * (2.0 / 3.0), ry - gy * disp * (2.0 / 3.0), 1.0);
    let c_purple = sample_bg(rx - gx * disp, ry - gy * disp, 1.0);
    let mut ray = [
        (c_red[0] + c_orange[0] + c_yellow[0]) / 3.5 + c_purple[0] / 7.0,
        c_orange[1] / 7.0 + (c_yellow[1] + c_green[1] + c_cyan[1]) / 3.5,
        (c_cyan[2] + c_blue[2] + c_purple[2]) / 3.0,
    ];
    let luma = 0.2126 * ray[0] + 0.7152 * ray[1] + 0.0722 * ray[2];
    ray = ray.map(|c| (luma + (c - luma) * (1.0 + 0.45 * clear)).clamp(0.0, 255.0));
    let env = sample_bg(x + gx * 2.0 * depth.max(0.0), y + gy * 2.0 * depth.max(0.0), 3.5);
    let fresnel = 0.05 + 0.42 * t.powf(3.5);
    let mut color = mix(ray, env, clear * fresnel);
    let light_dot = -0.64 * gx - 0.77 * gy;
    let glare_w = (light_dot.max(0.0).powi(3) + (-light_dot).max(0.0).powi(4) * 0.62)
        * t.powf(4.5)
        * 0.42;
    let glare_color = ray.map(|c| ((c * 1.65 + 71.0).min(255.0) * 0.55 + 255.0 * 0.45).min(255.0));
    color = mix(color, glare_color, glare_w);
    color.map(|v| v.clamp(0.0, 255.0).round() as u8)
}

// Keep the sun and the exposed end of each ridge visible beside the panel.
// Softening the same contours gives glass and Mica different blur scales.
fn landscape(x: f32, y: f32, blur: f32) -> [u8; 3] {
    let edge = |d: f32| {
        let t = (0.5 + d / (0.5 + blur)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let sun = (x - 210.0).hypot(y - 38.0);
    let mut c = mix(rgb(0x4766ba), rgb(0xf2abd0), (y / 79.0).min(1.0));
    c = mix(c, rgb(0xffbf84), (1.0 - sun / 135.0).max(0.0).powi(2));
    c = mix(c, rgb(0xfff4ce), edge(10.0 - sun));

    let detail = ((x * 0.35).sin() + (x * 0.93).sin() * 0.55) / (1.0 + blur);
    let ridge = 60.0 + 8.0 * (x * 0.04 - 2.9).sin() + 3.0 * (x * 0.14).sin();
    let haze = mix(rgb(0x656aca), rgb(0xdc8ca9), x / WIDTH);
    c = mix(c, haze, edge(y - ridge - detail));
    let hills = 73.0 + 14.0 * (x * 0.044 - 0.6).cos() + 3.0 * (x * 0.16).cos();
    c = mix(c, rgb(0x675daa), edge(y - hills - detail));
    let water = mix(
        rgb(0xbba4df),
        rgb(0x3959a9),
        ((y - 90.0) / 46.0).clamp(0.0, 1.0),
    );
    let glint = (1.0 - (x - 210.0).abs() / (18.0 + 6.0 * (y * 3.4).sin())).max(0.0);
    c = mix(c, mix(water, rgb(0xffcaa3), glint * 0.9), edge(y - 90.0));
    let shore = 111.0 - 0.82 * (x - 202.0).max(0.0) + 2.0 * (0.24 * x).sin();
    c = mix(c, rgb(0x34478d), edge(y - shore - detail));
    let foreground = 130.0 + 5.0 * (x * 0.06).sin() - 0.84 * (x - 201.0).max(0.0);
    mix(c, rgb(0x1c3067), edge(y - foreground - detail)).map(|v| v.round() as u8)
}

fn sample(x: f32, y: f32) -> Sample {
    let dx = (x - PANEL_X - PANEL_WIDTH * 0.5).abs() - PANEL_WIDTH * 0.5 + RADIUS;
    let dy = (y - PANEL_Y - PANEL_HEIGHT * 0.5).abs() - PANEL_HEIGHT * 0.5 + RADIUS;
    let distance = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - RADIUS;
    let coverage = (0.5 - distance * SCALE).clamp(0.0, 1.0);
    let background = landscape(x, y, 0.0);
    if coverage == 0.0 {
        let shadow = 0.23 * (1.0 - distance / 10.0).max(0.0).powi(2);
        return Sample {
            background: background.map(|v| (v as f32 * (1.0 - shadow)).round() as u8),
            acrylic: [0; 3],
            mica: [0; 3],
            glass: [0; 3],
            rim: 0,
            coverage,
        };
    }
    let px = x - PANEL_X - PANEL_WIDTH * 0.5;
    let py = y - PANEL_Y - PANEL_HEIGHT * 0.5;
    let rim = super::super::acrylic::glass_profile(
        px,
        py,
        [PANEL_WIDTH * 0.5, PANEL_HEIGHT * 0.5],
        RADIUS,
        1.0,
    );
    Sample {
        background,
        acrylic: landscape(x, y, 38.0),
        mica: landscape(x, y, 98.0),
        glass: glass_landscape(x, y, px, py, background),
        rim,
        coverage,
    }
}

pub(super) struct Wallpaper(Vec<Sample>);

pub(super) fn wallpaper() -> Arc<Wallpaper> {
    // Painters share samples while open. The cache alone cannot keep them alive.
    static WALLPAPER: Mutex<Weak<Wallpaper>> = Mutex::new(Weak::new());
    cached_wallpaper(&WALLPAPER)
}

fn cached_wallpaper(cache: &Mutex<Weak<Wallpaper>>) -> Arc<Wallpaper> {
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(cached) = guard.upgrade() {
        return cached;
    }
    let built = Arc::new(Wallpaper(
        (0..BITMAP_HEIGHT)
            .flat_map(|y| {
                (0..BITMAP_WIDTH)
                    .map(move |x| sample((x as f32 + 0.5) / SCALE, (y as f32 + 0.5) / SCALE))
            })
            .collect(),
    ));
    *guard = Arc::downgrade(&built);
    built
}

#[cfg(test)]
pub(super) fn pixels(material: Backdrop, dark: bool) -> Vec<u8> {
    pixels_with(&wallpaper(), material, dark)
}

#[cfg(test)]
fn pixels_with(wallpaper: &Wallpaper, material: Backdrop, dark: bool) -> Vec<u8> {
    let mut pixels = Vec::new();
    fill_pixels_with(wallpaper, material, dark, &mut pixels);
    pixels
}

/// Render the preview image into a reusable BGRA8 buffer. On the first call
/// (when `pixels` is uninitialized), fills the entire bitmap and returns `None`;
/// on subsequent calls (e.g. dragging strength/opacity sliders), updates only
/// the inner panel rectangle in place and returns its dirty pixel rect
/// `(left, top, right, bottom)`.
pub(super) fn fill_pixels_with(
    wallpaper: &Wallpaper,
    material: Backdrop,
    dark: bool,
    pixels: &mut Vec<u8>,
) -> Option<(u32, u32, u32, u32)> {
    let (luminosity, tint) = if material.base() == Backdrop::LiquidGlass {
        Default::default()
    } else {
        super::super::acrylic::material_colors(material, dark)
    };
    let lum = luminance([
        luminosity.R as f32,
        luminosity.G as f32,
        luminosity.B as f32,
    ]);
    let neutral = [tint.R as f32, tint.G as f32, tint.B as f32];
    let base = material.base();
    let strength = material.strength().unwrap_or(50);
    let glass_alpha = f32::from(super::super::acrylic::glass_coverage(strength)) / 255.;
    let glass_scale = super::super::acrylic::glass_optics_scale(strength);
    let glass_optics = (glass_scale / 1.30).clamp(0.0, 1.0);
    let glass_tint_alpha = super::super::acrylic::glass_tint_alpha(strength, dark);
    let glass_tint = if dark {
        [12.0, 15.0, 22.0]
    } else {
        [249.0, 251.0, 255.0]
    };
    let shade = |sample: &Sample| -> [u8; 4] {
        let [r, g, b] = sample.background;
        if sample.coverage == 0.0 {
            return [b, g, r, 255];
        }
        let background = sample.background.map(f32::from);
        let color = if let Backdrop::Solid { color, opacity } = material {
            mix(background, rgb(color), opacity)
        } else if base == Backdrop::LiquidGlass {
            let refracted = mix(background, sample.glass.map(f32::from), glass_optics);
            let body = mix(refracted, glass_tint, glass_tint_alpha);
            let rim = sample.rim;
            let highlight = if rim & 255 == 0 { 0. } else { 255. };
            mix(body, [highlight; 3], (rim >> 24) as f32 / 255. * glass_alpha)
        } else {
            let source = if base == Backdrop::Acrylic {
                sample.acrylic
            } else {
                sample.mica
            }
            .map(f32::from);
            // Same luminosity and tint blend as the native composition graph.
            let toned = set_luminance(source, lum);
            let result = mix(source, toned, luminosity.A as f32 / 255.0);
            mix(
                result,
                set_luminance(neutral, luminance(result)),
                tint.A as f32 / 255.0,
            )
        };
        let [r, g, b] = mix(background, color, sample.coverage).map(|v| v.round() as u8);
        [b, g, r, 255]
    };

    let samples = &wallpaper.0;
    let total_bytes = samples.len() * 4;
    if pixels.len() != total_bytes {
        pixels.clear();
        pixels.reserve(total_bytes);
        for sample in samples {
            pixels.extend_from_slice(&shade(sample));
        }
        return None;
    }

    // Outer background pixels have coverage == 0 and never depend on material/theme.
    // Update only the inner rounded panel bounding box (+2px AA safety margin).
    let left = ((PANEL_X * SCALE).floor() as u32).saturating_sub(2);
    let top = ((PANEL_Y * SCALE).floor() as u32).saturating_sub(2);
    let right = (((PANEL_X + PANEL_WIDTH) * SCALE).ceil() as u32 + 2).min(BITMAP_WIDTH);
    let bottom = (((PANEL_Y + PANEL_HEIGHT) * SCALE).ceil() as u32 + 2).min(BITMAP_HEIGHT);
    let stride = BITMAP_WIDTH as usize;
    for y in top..bottom {
        let row_start = y as usize * stride;
        for x in left..right {
            let idx = row_start + x as usize;
            let dst = idx * 4;
            pixels[dst..dst + 4].copy_from_slice(&shade(&samples[idx]));
        }
    }
    Some((left, top, right, bottom))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_keeps_the_wallpaper_visible_outside_the_rounded_panel() {
        let solid = |opacity| {
            pixels(
                Backdrop::Solid {
                    color: 0xffffff,
                    opacity,
                },
                true,
            )
        };
        let transparent = solid(0.0);
        let opaque = solid(1.0);
        let index = |x: f32, y: f32| {
            ((y * SCALE) as usize * BITMAP_WIDTH as usize + (x * SCALE) as usize) * 4
        };
        for i in [
            index(PANEL_X, PANEL_Y),
            index(PANEL_X + PANEL_WIDTH + 4.0, HEIGHT / 2.0),
        ] {
            assert_eq!(&transparent[i..i + 4], &opaque[i..i + 4]);
        }
        let i = index(PANEL_X + RADIUS, PANEL_Y + RADIUS);
        assert_ne!(&transparent[i..i + 4], &opaque[i..i + 4]);
        let half = solid(0.5);
        for channel in i..i + 3 {
            let expected = (u16::from(transparent[channel]) + 255).div_ceil(2);
            assert_eq!(u16::from(half[channel]), expected);
        }
    }

    #[test]
    fn preview_wallpaper_shares_while_open_and_releases_when_dropped() {
        // Other preview tests may still own the process-wide wallpaper.
        let cache = Mutex::new(Weak::new());
        let first = cached_wallpaper(&cache);
        let weak = Arc::downgrade(&first);
        let second = cached_wallpaper(&cache);
        assert!(Arc::ptr_eq(&first, &second));
        drop(second);
        assert!(weak.upgrade().is_some());
        drop(first);
        assert!(weak.upgrade().is_none(), "preview wallpaper should free RAM once Settings closes");
    }

    #[test]
    fn liquid_glass_adapts_to_light_and_dark_themes_and_strength() {
        let dark = pixels(Backdrop::LiquidGlass, true);
        let light = pixels(Backdrop::LiquidGlass, false);
        assert_ne!(dark, light);
        let middle = (BITMAP_HEIGHT / 2 * BITMAP_WIDTH + BITMAP_WIDTH / 2) as usize * 4;
        let luma = |p: &[u8]| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]);
        assert!(luma(&dark[middle..middle + 3]) < luma(&light[middle..middle + 3]));
        assert_ne!(dark, pixels(Backdrop::LiquidGlass.with_strength(0), true));
        assert_ne!(dark, pixels(Backdrop::LiquidGlass.with_strength(100), true));
    }

    #[test]
    fn material_previews_distinguish_modes_and_follow_strength_and_theme() {
        for dark in [false, true] {
            let mica = pixels(Backdrop::Mica, dark);
            let alt = pixels(Backdrop::MicaAlt, dark);
            assert_ne!(mica, alt);
            let center = ((BITMAP_HEIGHT / 2 * BITMAP_WIDTH + BITMAP_WIDTH / 2) * 4) as usize;
            let brightness = |p: &[u8]| p[..3].iter().map(|v| u32::from(*v)).sum::<u32>();
            assert!(brightness(&alt[center..]) < brightness(&mica[center..]));
            assert_ne!(mica, pixels(Backdrop::Acrylic, dark));
            assert_ne!(pixels(Backdrop::LiquidGlass, dark), pixels(Backdrop::Acrylic, dark));
            assert_ne!(mica, pixels(Backdrop::Mica.with_strength(0), dark));
            assert_ne!(mica, pixels(Backdrop::Mica.with_strength(100), dark));
            assert!(mica.chunks_exact(4).all(|p| p[3] == 255));
            let solid = pixels(
                Backdrop::Solid {
                    color: 0x123456,
                    opacity: 1.0,
                },
                dark,
            );
            assert_eq!(solid.len(), (BITMAP_WIDTH * BITMAP_HEIGHT * 4) as usize);
            assert_eq!(&solid[center..center + 4], &[0x56, 0x34, 0x12, 255]);
        }
        assert_ne!(pixels(Backdrop::Mica, true), pixels(Backdrop::Mica, false));
    }

    #[test]
    fn incremental_fill_reuses_buffer_and_matches_full_render_exactly() {
        let wp = wallpaper();
        let mut reused = Vec::new();
        assert_eq!(fill_pixels_with(&wp, Backdrop::Acrylic, true, &mut reused), None);
        assert_eq!(reused, pixels_with(&wp, Backdrop::Acrylic, true));

        let ptr = reused.as_ptr();
        for (material, dark) in [
            (Backdrop::LiquidGlass.with_strength(20), true),
            (Backdrop::LiquidGlass.with_strength(80), false),
            (Backdrop::MicaAlt.with_strength(65), false),
            (Backdrop::Solid { color: 0x336699, opacity: 0.75 }, true),
        ] {
            let dirty = fill_pixels_with(&wp, material, dark, &mut reused)
                .expect("subsequent update should return dirty sub-rect");
            let (l, t, r, b) = dirty;
            assert!(
                (r - l) * (b - t) < BITMAP_WIDTH * BITMAP_HEIGHT,
                "dirty rect must be strictly smaller than full bitmap: {dirty:?}"
            );
            assert_eq!(reused.as_ptr(), ptr, "buffer must be reused with zero reallocation");
            assert_eq!(reused, pixels_with(&wp, material, dark));
        }
    }
}
