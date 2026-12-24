//! Small shared wallpaper samples. Static images are reduced on the decoder
//! thread. A live host supplies one existing mip, never a full-size readback.
use super::shader::{Params, Pipeline};
use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::E_FAIL,
    Graphics::{
        Direct3D11::*,
        Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ERROR_WAS_STILL_DRAWING},
    },
};
use windows::core::Result;

pub(super) struct Grid {
    width: usize,
    height: usize,
    values: Vec<Patch>,
}

#[derive(Clone, Copy)]
struct Patch {
    rgb: [f32; 3],
    detail: bool,
}

fn luminance([r, g, b]: [f32; 3]) -> f32 {
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

impl Grid {
    pub(super) fn still(pixels: &crate::pane::assets::Pixels) -> Arc<Self> {
        let (w, h) = (pixels.width as usize, pixels.height as usize);
        let (width, height) = (w.div_ceil(16), h.div_ceil(16));
        let mut values = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let mut rgb = [0u32; 3];
                let mut dark = 0;
                let mut bright = 0;
                // Stagger taps so regular fine stripes cannot all land between samples.
                for dy in [1, 6, 9, 14] {
                    for dx in [1, 6, 9, 14] {
                        let i = ((y * 16 + dy).min(h - 1) * w + (x * 16 + dx).min(w - 1)) * 4;
                        // Keep within-tile contrast that would disappear in the mean.
                        let p = &pixels.data[i..i + 3];
                        let gray =
                            (19 * u32::from(p[0]) + 183 * u32::from(p[1]) + 54 * u32::from(p[2]))
                                >> 8;
                        dark += i32::from(gray < 95);
                        bright += i32::from(gray > 160);
                        for (c, sum) in rgb.iter_mut().enumerate() {
                            *sum += pixels.data[i + 2 - c] as u32;
                        }
                    }
                }
                values.push(Patch {
                    rgb: rgb.map(|v| v as f32 / (16. * 255.)),
                    detail: dark >= 3 && bright >= 3,
                });
            }
        }
        Arc::new(Self {
            width,
            height,
            values,
        })
    }
}

#[derive(Clone)]
pub(in crate::pane) struct Sample {
    grid: Arc<Grid>,
    activity: Option<Rc<Cell<Option<Instant>>>>,
    mapping: [f32; 4],
    scale: f32,
    tile: bool,
    outside: [f32; 3],
    // Approximate the material over the wallpaper without reading the composed desktop.
    tint: [f32; 4],
    blur: f32,
}

impl Sample {
    pub(super) fn new(grid: Arc<Grid>, params: &Params) -> Self {
        let [r, g, b, tile] = params[2];
        Self {
            grid,
            activity: None,
            mapping: params[1],
            scale: params[0][3],
            tile: tile > 0.,
            outside: [r, g, b],
            tint: [0.; 4],
            blur: 0.,
        }
    }
    // Only capture-backed samples change continuously. A still wallpaper
    // doesn't justify keeping another swap chain alive for each pane.
    pub(in crate::pane) fn is_live(&self) -> bool {
        self.activity.is_some()
    }

    // Live panes sharing a capture stream vote for fast sampling together.
    pub(in crate::pane) fn ink_changed(&self) {
        if let Some(activity) = &self.activity {
            activity.set(Some(Instant::now()));
        }
    }

    pub(in crate::pane) fn through(
        mut self,
        material: luciddesk_core::Backdrop,
        dark: bool,
    ) -> Self {
        use luciddesk_core::Backdrop;
        match material.base() {
            Backdrop::Solid { color, opacity } => {
                let [_, r, g, b] = color.to_be_bytes();
                self.tint = [
                    r as f32 / 255.,
                    g as f32 / 255.,
                    b as f32 / 255.,
                    opacity.clamp(0., 1.),
                ];
            }
            Backdrop::Acrylic | Backdrop::Mica | Backdrop::MicaAlt => {
                let (base, tint) = crate::pane::acrylic::material_colors(material, dark);
                // Both layers in these recipes use the same neutral channel.
                let coverage = 1. - (1. - base.A as f32 / 255.) * (1. - tint.A as f32 / 255.);
                let c = tint.R as f32 / 255.;
                self.tint = [c, c, c, coverage];
                self.blur = if material.base() == Backdrop::Acrylic {
                    12.
                } else {
                    32.
                };
            }
            _ => {}
        }
        self
    }

    pub(in crate::pane) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.grid, &other.grid)
            && self.mapping == other.mapping
            && self.scale == other.scale
            && self.tile == other.tile
            && self.outside == other.outside
            && self.tint == other.tint
            && self.blur == other.blur
    }

    fn at(&self, x: f32, y: f32) -> Patch {
        let [ox, oy, w, h] = self.mapping;
        let (mut u, mut v) = ((ox + x * self.scale) / w, (oy + y * self.scale) / h);
        if self.tile {
            u = u.rem_euclid(1.);
            v = v.rem_euclid(1.);
        } else if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return Patch {
                rgb: self.outside,
                detail: false,
            };
        }
        let grid = &self.grid;
        let x = ((u * grid.width as f32) as usize).min(grid.width - 1);
        let y = ((v * grid.height as f32) as usize).min(grid.height - 1);
        grid.values[y * grid.width + x]
    }

    fn background(&self, x: f32, y: f32) -> (f32, bool) {
        let patch = self.at(x, y);
        let mut rgb = patch.rgb;
        let r = self.blur;
        if r > 0. {
            for (dx, dy) in [(r, 0.), (-r, 0.), (0., r), (0., -r)] {
                let other = self.at(x + dx, y + dy);
                for (c, v) in rgb.iter_mut().zip(other.rgb) {
                    *c += v;
                }
            }
            rgb = rgb.map(|v| v * 0.2);
        }
        let alpha = self.tint[3];
        for (c, tint) in rgb.iter_mut().zip(self.tint) {
            *c += (tint - *c) * alpha;
        }
        (luminance(rgb), patch.detail && alpha < 0.35 && r == 0.)
    }

    // Look for one sustained change along the glyphs. Ignore ambiguous midtones,
    // and keep a single ink on stripes or other alternating backgrounds.
    fn split(&self, [x, y, w, h]: [f32; 4]) -> Option<(f32, bool)> {
        if w < 24. {
            return None;
        }
        let luma = |px| {
            let [a, b, c] = [0.36, 0.5, 0.64].map(|row| self.background(px, y + h * row).0);
            a.min(b).max(a.max(b).min(c))
        };
        let columns = ((w / 4.).ceil() as usize).clamp(8, 96);
        let step = w / columns as f32;
        let mut first = None;
        let mut left = x;
        let mut right = None;
        for col in 0..columns {
            let px = x + (col as f32 + 0.5) * step;
            let l = luma(px);
            if (0.14..=0.24).contains(&l) {
                continue;
            }
            let light = l < 0.14;
            if *first.get_or_insert(light) == light {
                if right.is_some() {
                    return None;
                }
                left = px;
            } else {
                right.get_or_insert(px);
            }
        }
        let mut right = right?;
        let light = first?;
        // Refine the equal-contrast crossing to a fraction of a DIP.
        while right - left > 0.5 {
            let middle = (left + right) * 0.5;
            if (luma(middle) < 0.179) == light {
                left = middle;
            } else {
                right = middle;
            }
        }
        let mut edge = (left + right) * 0.5;
        // A moving high-contrast edge blends into a mip texel before crossing it.
        // Estimate the fraction of each adjacent texel occupied by the left field
        // in approximate sRGB, so the split does not jump one whole tile at a time.
        let tile = self.mapping[2] / (self.grid.width as f32 * self.scale);
        if tile <= 24. && self.blur == 0. {
            let [a, b, c, d] = [-1.5, -0.5, 0.5, 1.5].map(|t| luma(edge + tile * t).sqrt());
            if (a - d).abs() > 0.35 && (a < d) == light {
                let fraction = |v: f32| ((v - d) / (a - d)).clamp(0., 1.);
                edge += tile * (fraction(b) + fraction(c) - 1.);
            }
        }
        let edge = edge.round();
        (edge >= x + 7. && edge <= x + w - 7.).then_some((edge, light))
    }

    // Compare average log contrast for white and black over the text area.
    // Keep the previous ink near equal contrast so moving detail doesn't flicker.
    pub(in crate::pane) fn evaluate(
        &self,
        [x, y, w, h]: [f32; 4],
        previous: Option<bool>,
        text: bool,
    ) -> (bool, f32, Option<(f32, bool)>) {
        let mut score = 0.;
        let mut low = 0;
        let mut high = 0;
        let mut detail = 0;
        let mut edges = 0;
        let mut last = [0.0_f32; 7];
        for row in 0..3 {
            for col in 0..7 {
                let (l, textured) = self.background(
                    x + w * (col as f32 + 0.5) / 7.,
                    y + h * (row as f32 + 0.5) / 3.,
                );
                detail += i32::from(textured);
                // Count strong transitions across the label separately from a single split.
                let edge = |a: f32, b: f32| a.min(b) < 0.14 && a.max(b) > 0.26;
                if row > 0 && edge(last[col], l) {
                    edges += 1;
                }
                if col > 0 && edge(last[col - 1], l) {
                    edges += 1;
                }
                last[col] = l;
                low += i32::from(l < 0.15);
                high += i32::from(l > 0.20);
                score += ((l + 0.05) / 0.22913).ln();
            }
        }
        let threshold = match previous {
            Some(true) => 0.16,
            Some(false) => -0.16,
            None => 0.,
        };
        let light = score < 21. * threshold;
        let weak = if light { high } else { low };
        let busy = edges >= 8 || detail >= 6;
        let split = if text && !busy && low > 0 && high > 0 {
            self.split([x, y, w, h])
        } else {
            None
        };
        let shadow = if split.is_some() {
            0.36
        } else if busy {
            0.92
        } else if weak >= 3 || detail >= 2 {
            0.61
        } else if weak > 0 || detail > 0 {
            0.36
        } else {
            0.0
        };
        (light, shadow, split)
    }

    #[cfg(test)]
    fn assess(&self, area: [f32; 4], previous: Option<bool>) -> (bool, f32) {
        let (light, shadow, _) = self.evaluate(area, previous, false);
        (light, shadow)
    }

    #[cfg(test)]
    fn light(&self, area: [f32; 4], previous: Option<bool>) -> bool {
        self.assess(area, previous).0
    }
}

#[derive(Default)]
pub(super) struct Readback {
    activity: Rc<Cell<Option<Instant>>>,
    staging: Option<ID3D11Texture2D>,
    requested: Option<Instant>,
    pending: bool,
    grid: Option<Arc<Grid>>,
}

pub(super) fn grid_level(w: u32, h: u32) -> u32 {
    4.min(w.max(h).ilog2())
}

fn sample_period(quiet: Duration) -> Duration {
    Duration::from_millis(if quiet < Duration::from_millis(500) {
        50
    } else if quiet < Duration::from_secs(2) {
        83
    } else {
        125
    })
}

impl Readback {
    pub(super) fn sample(
        &mut self,
        shader: &Pipeline,
        source: &ID3D11Texture2D,
        size: windows::Graphics::SizeInt32,
        params: &Params,
    ) -> Option<Sample> {
        // Failure to read brightness must never interrupt capture or refraction.
        let _ = self.poll(shader, source, size.Width as u32, size.Height as u32);
        let mut sample = Sample::new(self.grid.clone()?, params);
        sample.activity = Some(self.activity.clone());
        Some(sample)
    }

    fn poll(&mut self, shader: &Pipeline, source: &ID3D11Texture2D, w: u32, h: u32) -> Result<()> {
        let level = grid_level(w, h);
        let (width, height) = ((w >> level).max(1), (h >> level).max(1));
        if self.staging.is_none() {
            let mut desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..Default::default()
            };
            desc.SampleDesc.Count = 1;
            unsafe {
                shader
                    .device
                    .CreateTexture2D(&desc, None, Some(&raw mut self.staging))?;
            }
        }
        let staging = self.staging.as_ref().ok_or(E_FAIL)?;
        let ctx = &shader.immediate;
        if self.pending {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            let result = unsafe {
                ctx.Map(
                    staging,
                    0,
                    D3D11_MAP_READ,
                    D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32,
                    Some(&raw mut mapped),
                )
            };
            if matches!(&result,Err(err) if err.code()==DXGI_ERROR_WAS_STILL_DRAWING) {
                return Ok(());
            }
            self.pending = false;
            result?;
            let mut values = Vec::with_capacity((width * height) as usize);
            // The staging texture is BGRA8; row pitch includes any driver padding.
            unsafe {
                for y in 0..height {
                    let row = std::slice::from_raw_parts(
                        mapped
                            .pData
                            .cast::<u8>()
                            .add((y * mapped.RowPitch) as usize),
                        width as usize * 4,
                    );
                    values.extend(row.chunks_exact(4).map(|p| Patch {
                        rgb: [p[2], p[1], p[0]].map(|v| v as f32 / 255.),
                        detail: false,
                    }));
                }
                ctx.Unmap(staging, 0);
            }
            self.grid = Some(Arc::new(Grid {
                width: width as usize,
                height: height as usize,
                values,
            }));
        }
        let quiet = self
            .activity
            .get()
            .map_or(Duration::ZERO, |at| at.elapsed());
        if self
            .requested
            .is_none_or(|at| at.elapsed() >= sample_period(quiet))
        {
            unsafe {
                ctx.CopySubresourceRegion(staging, 0, 0, 0, 0, source, level, None);
            }
            self.pending = true;
            self.requested = Some(Instant::now());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn halves(left: u8, right: u8) -> Arc<Grid> {
        let pixels = crate::pane::assets::Pixels {
            width: 32,
            height: 16,
            data: (0..32 * 16)
                .flat_map(|i| {
                    let c = if i % 32 < 16 { left } else { right };
                    [c, c, c, 255]
                })
                .collect(),
        };
        Grid::still(&pixels)
    }

    impl Sample {
        pub(in crate::pane) fn live_split_at(x: f32) -> Self {
            let mut sample = Self::split_at(x);
            sample.activity = Some(Default::default());
            sample
        }

        /// Dark on the left and bright on the right, in client DIPs.
        pub(in crate::pane) fn split_at(x: f32) -> Self {
            let params = [
                [1024., 512., 0., 1.],
                [512. - x, 0., 1024., 512.],
                [1., 1., 1., 0.],
                [0.; 4],
            ];
            Self::new(halves(0, 255), &params)
        }
    }

    #[test]
    fn live_sampling_slows_only_when_all_subscribers_are_quiet() {
        let ms = Duration::from_millis;
        assert_eq!(sample_period(ms(499)), ms(50));
        assert_eq!(sample_period(ms(500)), ms(83));
        assert_eq!(sample_period(ms(2000)), ms(125));
        let host = Readback::default();
        let mut a = Sample::split_at(100.);
        a.activity = Some(host.activity.clone());
        let b = a.clone();
        let old = Instant::now() - Duration::from_secs(3);
        host.activity.set(Some(old));
        b.ink_changed();
        assert!(host.activity.get().unwrap() > old);
        assert_eq!(host.activity.get(), a.activity.as_ref().unwrap().get());
    }

    #[test]
    fn local_ink_tracks_origin_dpi_tile_and_letterbox() {
        let grid = halves(0, 255);
        let mut params = [
            [48., 16., 0., 2.],
            [0., 0., 64., 32.],
            [1., 1., 1., 0.],
            [0.; 4],
        ];
        let sample = Sample::new(grid.clone(), &params);
        let area = [0., 0., 16., 16.];
        assert!(sample.light(area, None));
        assert!(!sample.light([16., 0., 16., 16.], None));
        assert!(sample.same(&Sample::new(grid.clone(), &params)));
        params[1][0] = 32.;
        let shifted = Sample::new(grid.clone(), &params);
        assert!(!sample.same(&shifted));
        assert!(!shifted.light(area, Some(true)));
        params[1][0] = -64.;
        assert!(!Sample::new(grid.clone(), &params).light(area, None));
        params[2][3] = 1.;
        assert!(Sample::new(grid, &params).light(area, None));
    }

    #[test]
    fn text_split_resolves_mixed_tiles_and_rejects_alternating_stripes() {
        let sample = |values: &[u8]| {
            let width = values.len() as f32 * 16.;
            let grid = Grid {
                width: values.len(),
                height: 1,
                values: values
                    .iter()
                    .map(|&v| Patch {
                        rgb: [v as f32 / 255.; 3],
                        detail: false,
                    })
                    .collect(),
            };
            let params = [[width, 16., 0., 1.], [0., 0., width, 16.], [0.; 4], [0.; 4]];
            Sample::new(Arc::new(grid), &params)
        };
        let area = [0., 0., 80., 16.];
        for (gray, x) in [(0, 32.), (128, 40.), (255, 48.)] {
            let bright_left = sample(&[255, 255, gray, 0, 0]);
            let (edge, light) = bright_left.evaluate(area, None, true).2.unwrap();
            assert!(!light && (edge - x).abs() <= 1., "{edge}");
            assert_eq!(bright_left.evaluate(area, None, false).2, None);
        }
        let stripes = sample(&[255, 0, 255, 0, 255]);
        assert_eq!(stripes.evaluate(area, None, true).2, None);
        assert_eq!(
            sample(&[100, 100, 118, 130, 130])
                .evaluate(area, None, true)
                .2,
            None
        );
    }

    #[test]
    fn shadows_are_local_and_busy_texture_gets_more_support_than_one_edge() {
        let split = Sample::split_at(48.);
        assert_eq!(split.assess([0., 0., 32., 24.], None), (true, 0.));
        assert_eq!(split.assess([60., 0., 32., 24.], None), (false, 0.));
        let edge = split.assess([0., 0., 96., 24.], None).1;
        let pixels = crate::pane::assets::Pixels {
            width: 32,
            height: 16,
            data: (0..512)
                .flat_map(|i| {
                    let c = if i % 2 == 0 { 0 } else { 255 };
                    [c, c, c, 255]
                })
                .collect(),
        };
        let params = [[32., 16., 0., 1.], [0., 0., 32., 16.], [0.; 4], [0.; 4]];
        let busy = Sample::new(Grid::still(&pixels), &params)
            .assess([0., 0., 32., 16.], None)
            .1;
        assert!(0. < edge && edge < busy);
    }

    #[test]
    fn translucent_tint_and_material_strength_affect_ink() {
        use luciddesk_core::Backdrop;
        let area = [0., 0., 100., 24.];
        let black = Sample::split_at(200.);
        let white = Sample::split_at(-100.);
        assert!(
            !black
                .clone()
                .through(
                    Backdrop::Solid {
                        color: 0xffffff,
                        opacity: 0.8
                    },
                    false
                )
                .light(area, None)
        );
        assert!(
            white
                .clone()
                .through(
                    Backdrop::Solid {
                        color: 0,
                        opacity: 0.8
                    },
                    false
                )
                .light(area, None)
        );
        for material in [Backdrop::Acrylic, Backdrop::Mica] {
            assert!(
                white
                    .clone()
                    .through(material.with_strength(45), true)
                    .light(area, None)
            );
            assert!(
                !white
                    .clone()
                    .through(material.with_strength(2), true)
                    .light(area, None)
            );
            assert!(
                !black
                    .clone()
                    .through(material.with_strength(45), false)
                    .light(area, None)
            );
        }
    }

    #[test]
    fn near_equal_contrast_keeps_previous_ink() {
        let params = [[32., 16., 0., 1.], [0., 0., 32., 16.], [0.; 4], [0.; 4]];
        let sample = Sample::new(halves(115, 120), &params);
        for (x, initial) in [(0., true), (16., false)] {
            let area = [x, 0., 16., 16.];
            assert_eq!(sample.light(area, None), initial);
            assert!(sample.light(area, Some(true)));
            assert!(!sample.light(area, Some(false)));
        }
        let sample = Sample::new(halves(75, 165), &params);
        assert!(sample.light([0., 0., 16., 16.], Some(false)));
        assert!(!sample.light([16., 0., 16., 16.], Some(true)));
    }
}
