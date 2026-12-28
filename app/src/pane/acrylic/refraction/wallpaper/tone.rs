//! Application theme from the visible Windows wallpaper, independent of panel tint and ink.
use super::{DWPOS_TILE, Monitor, RECT};
use luciddesk_window::control_style::{relative_luminance, relative_luminance_f32};
use windows::core::Result;

pub(super) const SIDE: u32 = 128;
const HOLD: f64 = 0.10;

/// Area-weighted lightness, from -1 (dark) to 1 (light).
#[derive(Clone, Copy, Debug)]
pub(super) struct Tone(f64);

impl Tone {
    pub(super) fn color(rgb: [f32; 3]) -> Self {
        Self::from_luminance(relative_luminance_f32(rgb))
    }

    fn from_luminance(luminance: f32) -> Self {
        // Keep the old midpoint for neutral gray (sRGB 0.5), but compare colors
        // in CIE L*. Bound each pixel's influence at +/-20 L* so a small light
        // source or deep shadow cannot dominate the rest of the wallpaper.
        const MID_GRAY: f32 = 53.389;
        const RANGE: f32 = 20.;
        // Skip the cube root for colors that would saturate at either end.
        const LOW: f32 = (MID_GRAY - RANGE + 16.) / 116.;
        const HIGH: f32 = (MID_GRAY + RANGE + 16.) / 116.;
        if luminance < LOW * LOW * LOW - 1e-6 {
            return Self(-1.);
        }
        if luminance > HIGH * HIGH * HIGH + 1e-6 {
            return Self(1.);
        }
        // The near-black linear branch of L* falls entirely below the clamp.
        let lightness = 116. * luminance.cbrt() - 16.;
        Self(f64::from(((lightness - MID_GRAY) / RANGE).clamp(-1., 1.)))
    }

    pub(super) fn is_dark(self, previous: Option<bool>) -> bool {
        // Two L* either side of mid-gray, or a 55:45 split of strong tones.
        // Only a previously accepted wallpaper can break a near tie.
        if self.0.abs() < HOLD
            && let Some(dark) = previous
        {
            return dark;
        }
        // At startup an exact split keeps the old light tie-break. Ignore
        // floating-point residue from partially covered pixels.
        self.0 < -1e-9
    }

    pub(super) fn sample(
        screen: RECT,
        monitor: &Monitor,
        original: [f32; 2],
        [width, height]: [u32; 2],
        base: [f32; 3],
        mut read: impl FnMut(u32, u32, &mut [u8]) -> Result<()>,
    ) -> Result<Self> {
        const BAND: u32 = 4;
        let [left, top, w, h] = monitor.mapping(screen.left, screen.top, original);
        let tile = monitor.placement == DWPOS_TILE;
        let cols = coverage(left, w, screen.right - screen.left, width, tile);
        let rows = coverage(top, h, screen.bottom - screen.top, height, tile);
        let column_weights = &cols[..width as usize];
        let covered_width: f64 = column_weights.iter().sum();
        let mut remaining = covered_width * rows.iter().sum::<f64>();
        let Self(background) = Self::color(base);
        let mut score = background;
        let stride = width as usize * 4;
        let mut buffer = [0; (SIDE * BAND * 4) as usize];
        for first in (0..height).step_by(BAND as usize) {
            // Unread pixels can contribute at most +/- their share of the
            // screen. Stop only if both extremes lie beyond the same threshold.
            let known = score - remaining * background;
            if known.abs() > remaining + HOLD + 1e-9 {
                return Ok(Self(known.signum()));
            }
            let count = BAND.min(height - first);
            let weights = &rows[first as usize..(first + count) as usize];
            if weights.iter().all(|&weight| weight == 0.) {
                continue;
            }
            let bytes = &mut buffer[..stride * count as usize];
            read(first, count, bytes)?;
            for (row, &dy) in bytes.chunks_exact(stride).zip(weights) {
                if dy == 0. {
                    continue;
                }
                for (pixel, &dx) in row.as_chunks::<4>().0.iter().zip(column_weights) {
                    if dx == 0. || pixel[3] == 0 {
                        continue;
                    }
                    let tone = if pixel[3] == 255 {
                        // Opaque BGRA maps directly to the existing 8-bit sRGB table.
                        Self::from_luminance(relative_luminance(u32::from_le_bytes(*pixel)))
                    } else {
                        let uncovered = f32::from(255 - pixel[3]);
                        Self::color(std::array::from_fn(|i| {
                            (f32::from(pixel[2 - i]) + base[i] * uncovered) / 255.
                        }))
                    };
                    score += (tone.0 - background) * dx * dy;
                }
                remaining -= covered_width * dy;
            }
        }
        Ok(Self(score))
    }

    #[cfg(test)]
    fn screen(
        screen: RECT,
        monitor: &Monitor,
        original: [f32; 2],
        pixels: &super::Pixels,
        base: [f32; 3],
    ) -> Self {
        let stride = pixels.width as usize * 4;
        Self::sample(
            screen,
            monitor,
            original,
            [pixels.width, pixels.height],
            base,
            |first, _, bytes| {
                let start = first as usize * stride;
                bytes.copy_from_slice(&pixels.data[start..start + bytes.len()]);
                Ok(())
            },
        )
        .unwrap()
    }
}

/// Fraction of the screen covered by each thumbnail column (or row). Integrate
/// at both viewport edges so even narrow stripes and partial tiles count once.
fn coverage(
    offset: f32,
    length: f32,
    viewport: i32,
    count: u32,
    tile: bool,
) -> [f64; SIDE as usize] {
    let scale = f64::from(count) / f64::from(length);
    let start = f64::from(offset) * scale;
    let extent = f64::from(viewport) * scale;
    let edge = |position: f64| {
        if tile {
            let repeats = (position / f64::from(count)).floor();
            (repeats, position - repeats * f64::from(count))
        } else {
            (0., position)
        }
    };
    let (before, left) = edge(start);
    let (after, right) = edge(start + extent);
    let mut weights = [0.; SIDE as usize];
    for i in 0..count {
        let covered = |end: f64| (end - f64::from(i)).clamp(0., 1.);
        weights[i as usize] = (after - before + covered(right) - covered(left)) / extent;
    }
    weights
}

#[cfg(test)]
mod tests {
    use super::super::{Pixels, background};
    use super::*;
    use windows::Win32::UI::Shell::{
        DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH,
    };

    const SCREEN: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    const BLACK: [f32; 3] = [0.; 3];
    const WHITE: [f32; 3] = [1.; 3];

    fn strip(values: &[u8]) -> Pixels {
        Pixels {
            width: u32::try_from(values.len()).unwrap(),
            height: 1,
            data: values.iter().flat_map(|&v| [v, v, v, 255]).collect(),
        }
    }

    fn stretched(gray: &[u8]) -> Tone {
        let monitor = Monitor {
            bounds: SCREEN,
            image: 0,
            placement: DWPOS_STRETCH,
        };
        Tone::screen(SCREEN, &monitor, [1920., 1080.], &strip(gray), BLACK)
    }

    #[test]
    fn early_exit_bounds_include_unread_pixels_and_the_hold_interval() {
        let monitor = Monitor {
            bounds: SCREEN,
            placement: DWPOS_STRETCH,
            image: 0,
        };
        for dark_rows in 0..=101 {
            let mut rows_read = 0;
            let tone = Tone::sample(
                SCREEN,
                &monitor,
                [1., 101.],
                [1, 101],
                WHITE,
                |first, count, data| {
                    assert_eq!(first, rows_read);
                    assert!(data.len() <= 2048);
                    for (row, pixel) in (first..first + count).zip(data.as_chunks_mut::<4>().0) {
                        let c = if row < dark_rows { 0 } else { 255 };
                        pixel.copy_from_slice(&[c, c, c, 255]);
                    }
                    rows_read += count;
                    Ok(())
                },
            )
            .unwrap();
            let full = Tone(1. - 2. * f64::from(dark_rows) / 101.);
            for previous in [None, Some(false), Some(true)] {
                assert_eq!(
                    tone.is_dark(previous),
                    full.is_dark(previous),
                    "{dark_rows} dark rows"
                );
            }
            if dark_rows == 0 || dark_rows == 101 {
                assert!(rows_read <= 60);
            }
            if (46..=55).contains(&dark_rows) {
                assert_eq!(rows_read, 101);
            }
        }
    }

    #[test]
    fn isolated_highlights_and_shadows_do_not_reverse_the_dominant_tone() {
        // Arithmetic means of 130 and 121 would reverse both decisions.
        assert!(stretched(&[99, 99, 255, 99, 99]).is_dark(Some(false)));
        assert!(!stretched(&[151, 0, 151, 151, 151]).is_dark(Some(true)));
        assert!(stretched(&[0, 255, 0]).is_dark(Some(false)));
        assert!(!stretched(&[255, 0, 255]).is_dark(Some(true)));
    }

    #[test]
    fn near_mid_gray_preserves_a_previous_choice_but_clear_changes_switch() {
        assert!(stretched(&[127]).is_dark(None));
        assert!(!stretched(&[128]).is_dark(None));
        for previous in [true, false] {
            for gray in 123..=132 {
                assert_eq!(stretched(&[gray]).is_dark(Some(previous)), previous);
            }
            assert!(stretched(&[122]).is_dark(Some(previous)));
            assert!(!stretched(&[133]).is_dark(Some(previous)));
        }
    }

    #[test]
    fn perceived_brightness_respects_srgb_and_windows_color_order() {
        assert!(Tone::color(background(0x0000_00ff)).is_dark(None));
        assert!(!Tone::color(background(0x0000_ff00)).is_dark(None));
        assert!(Tone::color(background(0x00ff_0000)).is_dark(None));
        assert!(!Tone::color(background(0x0000_64ff)).is_dark(Some(true)));
        assert!(Tone::color(background(0x00ff_6400)).is_dark(Some(false)));
    }

    #[test]
    fn stripes_do_not_alias_and_partial_tile_repeats_contribute() {
        for pair in [[0, 255], [255, 0]] {
            let stripes = stretched(&pair.repeat(64));
            assert!(stripes.0.abs() < 1e-9);
            assert!(!stripes.is_dark(None));
            assert!(stripes.is_dark(Some(true)));
            assert!(!stripes.is_dark(Some(false)));
        }
        let monitor = Monitor {
            bounds: SCREEN,
            image: 0,
            placement: DWPOS_TILE,
        };
        let sample = |original| Tone::screen(SCREEN, &monitor, original, &strip(&[0, 255]), BLACK);
        assert!(sample([2., 1.]).0.abs() < 1e-9);
        // One full tile plus the dark half of the next tile.
        assert!((sample([1280., 720.]).0 + 1. / 3.).abs() < 1e-9);
    }

    #[test]
    fn crop_margins_and_span_count_only_the_visible_part_of_the_image() {
        let mut monitor = Monitor {
            bounds: SCREEN,
            image: 0,
            placement: DWPOS_CENTER,
        };
        let white = strip(&[255]);
        let small = Tone::screen(SCREEN, &monitor, [120., 80.], &white, BLACK);
        assert!(small.0 < -0.95);
        monitor.placement = DWPOS_FIT;
        assert!(Tone::screen(SCREEN, &monitor, [400., 1080.], &white, BLACK).is_dark(None));
        monitor.placement = DWPOS_FILL;
        let wide = strip(&[0, 255, 0]);
        assert!(Tone::screen(SCREEN, &monitor, [5760., 1080.], &wide, BLACK).0 > 0.99);
        let split = strip(&[0, 255]);
        monitor.placement = DWPOS_SPAN;
        monitor.bounds.left = -1920;
        assert!(Tone::screen(SCREEN, &monitor, [3840., 1080.], &split, BLACK).0 > 0.99);
        monitor.bounds = RECT {
            right: 3840,
            ..SCREEN
        };
        assert!(Tone::screen(SCREEN, &monitor, [3840., 1080.], &split, WHITE).0 < -0.99);
    }

    #[test]
    fn premultiplied_pixels_are_composited_before_measuring_lightness() {
        let monitor = Monitor {
            bounds: SCREEN,
            image: 0,
            placement: DWPOS_STRETCH,
        };
        let pixel = |data| {
            let pixels = Pixels {
                width: 1,
                height: 1,
                data,
            };
            Tone::screen(SCREEN, &monitor, [1., 1.], &pixels, WHITE)
        };
        assert!(pixel(vec![0; 4]).0 > 0.99);
        assert!(
            (pixel(vec![25, 50, 100, 192]).0 - Tone::color([163., 113., 88.].map(|v| v / 255.)).0)
                .abs()
                < 1e-5
        );
    }
}
