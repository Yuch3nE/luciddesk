//! Deterministic wallpaper study; illustrative, not a capture of the DWM backdrop.
use super::*;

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
    coverage: f32,
    bevel: (u32, u32),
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
            bevel: (0, 0),
            coverage,
        };
    }
    Sample {
        background,
        acrylic: landscape(x, y, 38.0),
        mica: landscape(x, y, 98.0),
        bevel: super::super::acrylic::glass_profile(
            x - PANEL_X - PANEL_WIDTH * 0.5, y - PANEL_Y - PANEL_HEIGHT * 0.5,
            [PANEL_WIDTH * 0.5, PANEL_HEIGHT * 0.5], RADIUS, 1.0,
        ),
        coverage,
    }
}

fn wallpaper() -> &'static [Sample] {
    // Switching themes and dragging sliders only recomposites the material.
    static WALLPAPER: std::sync::OnceLock<Vec<Sample>> = std::sync::OnceLock::new();
    WALLPAPER.get_or_init(|| {
        (0..BITMAP_HEIGHT)
            .flat_map(|y| {
                (0..BITMAP_WIDTH)
                    .map(move |x| sample((x as f32 + 0.5) / SCALE, (y as f32 + 0.5) / SCALE))
            })
            .collect()
    })
}

pub(super) fn pixels(material: Backdrop, dark: bool) -> Vec<u8> {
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
    let glass_alpha = f32::from(super::super::acrylic::glass_coverage(
        material.strength().unwrap_or(50),
    )) / 255.;
    let samples = wallpaper();
    let mut pixels = Vec::with_capacity(samples.len() * 4);
    for sample in samples {
        let [r, g, b] = sample.background;
        if sample.coverage == 0.0 {
            pixels.extend([b, g, r, 255]);
            continue;
        }
        let background = sample.background.map(f32::from);
        let color = if let Backdrop::Solid { color, opacity } = material {
            mix(background, rgb(color), opacity)
        } else if base == Backdrop::LiquidGlass {
            let (_, rim) = sample.bevel;
            let highlight = if rim & 255 == 0 { 0. } else { 255. };
            mix(background, [highlight; 3], (rim >> 24) as f32 / 255. * glass_alpha)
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
        pixels.extend([b, g, r, 255]);
    }
    pixels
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
    fn clear_glass_keeps_the_wallpaper_color_in_both_themes() {
        let clear = pixels(Backdrop::LiquidGlass, true);
        assert_eq!(clear, pixels(Backdrop::LiquidGlass, false));
        let plain = pixels(Backdrop::Solid { color: 0, opacity: 0. }, true);
        let middle = (BITMAP_HEIGHT / 2 * BITMAP_WIDTH + BITMAP_WIDTH / 2) as usize * 4;
        assert_eq!(clear[middle..middle + 4], plain[middle..middle + 4]);
        assert_ne!(clear, pixels(Backdrop::LiquidGlass.with_strength(0), true));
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
}
