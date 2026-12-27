//! Small shared wallpaper samples. Static images are reduced on the decoder
//! thread. A live host supplies one existing mip, never a full-size readback.
use super::shader::{Params, Pipeline};
use super::wallpaper::Region;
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

#[inline]
fn luminance(rgb: [f32; 3]) -> f32 {
    luciddesk_window::control_style::relative_luminance_f32(rgb)
}

// Perceptual ink-polarity brightness: saturated midtones (such as vivid emerald
// green or bright cyan ribbons) stay far more legible and visually coherent in
// crisp white text with subtle shadow than flipping to patchy dark text.
fn effective_luminance(rgb: [f32; 3]) -> (f32, f32, f32) {
    let luma = luminance(rgb);
    let max_c = rgb[0].max(rgb[1]).max(rgb[2]);
    let min_c = rgb[0].min(rgb[1]).min(rgb[2]);
    let chroma = (max_c - min_c).clamp(0.0, 1.0);
    let effective = luma * (1.0 - 0.38 * chroma);
    (effective, luma, chroma)
}

const INK_CROSSOVER: f32 = 0.36;
const INK_CROSSOVER_OFFSET: f32 = INK_CROSSOVER + 0.05;

static INK_LOG_LUT: std::sync::LazyLock<[f32; 514]> = std::sync::LazyLock::new(|| {
    let mut lut = [0.0f32; 514];
    for (i, slot) in lut.iter_mut().take(513).enumerate() {
        let l = i as f32 / 512.0;
        *slot = ((l + 0.05) / INK_CROSSOVER_OFFSET).ln();
    }
    lut[513] = lut[512];
    lut
});

/// Fast 2 KB L1-resident LUT for `((l + 0.05) / INK_CROSSOVER_OFFSET).ln()`
/// over `l in [0.0, 1.0]` (< 2e-4 worst-case error at l=0, zero `ln` calls).
#[inline]
fn ink_log_contrast(l: f32) -> f32 {
    let lut = &*INK_LOG_LUT;
    let scaled = l.clamp(0.0, 1.0) * 512.0;
    let i = scaled as usize;
    let frac = scaled - i as f32;
    lut[i] + (lut[i + 1] - lut[i]) * frac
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
    // Precomputed single-region UV mapping (`u = offset_u + x * scale_u`) to
    // avoid per-tap divisions inside hot 21x5 / 35x5 sampling loops.
    offset_u: f32,
    offset_v: f32,
    scale_u: f32,
    scale_v: f32,
    pub(super) regions: Option<Rc<[Region]>>,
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
        let mapping = params[1];
        let scale = params[0][3];
        let inv_w = if mapping[2] != 0.0 { 1.0 / mapping[2] } else { 0.0 };
        let inv_h = if mapping[3] != 0.0 { 1.0 / mapping[3] } else { 0.0 };
        Self {
            grid,
            activity: None,
            mapping,
            offset_u: mapping[0] * inv_w,
            offset_v: mapping[1] * inv_h,
            scale_u: scale * inv_w,
            scale_v: scale * inv_h,
            regions: None,
            scale,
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
            Backdrop::LiquidGlass => {
                let alpha = crate::pane::acrylic::glass_tint_alpha(
                    material.strength().unwrap_or(50),
                    dark,
                );
                self.tint = if dark {
                    [0.048, 0.060, 0.088, alpha]
                } else {
                    [0.976, 0.984, 0.998, alpha]
                };
                self.blur = 3.0;
            }
            _ => {}
        }
        self
    }

    pub(in crate::pane) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.grid, &other.grid)
            && self.mapping == other.mapping
            && self.regions == other.regions
            && self.scale == other.scale
            && self.tile == other.tile
            && self.outside == other.outside
            && self.tint == other.tint
            && self.blur == other.blur
    }

    #[inline]
    fn at_uv(&self, mut u: f32, mut v: f32) -> Patch {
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

    fn at(&self, x: f32, y: f32) -> Patch {
        if let Some(regions) = &self.regions {
            let (px, py) = (x * self.scale, y * self.scale);
            let [ox, oy, w, h] = regions
                .iter()
                .find(|region| {
                    let [left, top, right, bottom] = region.bounds;
                    px >= left && px < right && py >= top && py < bottom
                })
                .map_or(self.mapping, |region| region.mapping);
            self.at_uv((ox + px) / w, (oy + py) / h)
        } else {
            self.at_uv(self.offset_u + x * self.scale_u, self.offset_v + y * self.scale_v)
        }
    }

    fn background_rgb(&self, x: f32, y: f32) -> ([f32; 3], bool) {
        let r = self.blur;
        let (patch, mut rgb) = if self.regions.is_none() {
            let u = self.offset_u + x * self.scale_u;
            let v = self.offset_v + y * self.scale_v;
            let patch = self.at_uv(u, v);
            let mut rgb = patch.rgb;
            if r > 0. {
                let du = r * self.scale_u;
                let dv = r * self.scale_v;
                for (nu, nv) in [(u + du, v), (u - du, v), (u, v + dv), (u, v - dv)] {
                    let other = self.at_uv(nu, nv);
                    rgb[0] += other.rgb[0];
                    rgb[1] += other.rgb[1];
                    rgb[2] += other.rgb[2];
                }
                rgb = rgb.map(|v| v * 0.2);
            }
            (patch, rgb)
        } else {
            let patch = self.at(x, y);
            let mut rgb = patch.rgb;
            if r > 0. {
                for (dx, dy) in [(r, 0.), (-r, 0.), (0., r), (0., -r)] {
                    let other = self.at(x + dx, y + dy);
                    rgb[0] += other.rgb[0];
                    rgb[1] += other.rgb[1];
                    rgb[2] += other.rgb[2];
                }
                rgb = rgb.map(|v| v * 0.2);
            }
            (patch, rgb)
        };
        let alpha = self.tint[3];
        for (c, tint) in rgb.iter_mut().zip(self.tint) {
            *c += (tint - *c) * alpha;
        }
        (rgb, patch.detail && alpha < 0.35 && r == 0.)
    }

    fn background(&self, x: f32, y: f32) -> (f32, f32, f32, bool) {
        let (rgb, textured) = self.background_rgb(x, y);
        let (effective, raw, chroma) = effective_luminance(rgb);
        (effective, raw, chroma, textured)
    }

    /// Sample the hardest-to-read background patch across `rect` (brightest for
    /// white text, darkest for dark text) after blending the material tint.
    pub(in crate::pane) fn worst_rgb(&self, [x, y, w, h]: [f32; 4], light_text: bool) -> [f32; 3] {
        let mut worst = self.background_rgb(x + w * 0.5, y + h * 0.5).0;
        let mut worst_luma = luminance(worst);
        for row in 0..3 {
            let py = y + h * (row as f32 + 0.5) / 3.0;
            for col in 0..5 {
                let px = x + w * (col as f32 + 0.5) / 5.0;
                let rgb = self.background_rgb(px, py).0;
                let luma = luminance(rgb);
                if (light_text && luma > worst_luma) || (!light_text && luma < worst_luma) {
                    worst = rgb;
                    worst_luma = luma;
                }
            }
        }
        worst
    }

    // Look for one stark dark-to-light boundary along the glyphs. Ignore
    // saturated midtones and subtle ribbons so filenames and dates stay a
    // single cohesive ink instead of slicing characters in half.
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
            if (0.18..=0.52).contains(&l) {
                continue;
            }
            let light = l < 0.18;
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
            if (luma(middle) < INK_CROSSOVER) == light {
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
        if self.regions.is_none() && tile <= 24. && self.blur == 0. {
            let [a, b, c, d] = [-1.5, -0.5, 0.5, 1.5].map(|t| luma(edge + tile * t).sqrt());
            if (a - d).abs() > 0.35 && (a < d) == light {
                let fraction = |v: f32| ((v - d) / (a - d)).clamp(0., 1.);
                edge += tile * (fraction(b) + fraction(c) - 1.);
            }
        }
        let edge = edge.round();
        (edge >= x + 7. && edge <= x + w - 7.).then_some((edge, light))
    }

    fn sample_grid(&self, [x, y, w, h]: [f32; 4]) -> GridStats {
        let mut stats = GridStats::default();
        let mut last = [0.0_f32; 7];
        for row in 0..3 {
            let py = y + h * (row as f32 + 0.5) / 3.0;
            for col in 0..7 {
                let (l, raw, chroma, textured) =
                    self.background(x + w * (col as f32 + 0.5) / 7.0, py);
                stats.detail += i32::from(textured);
                let edge = |a: f32, b: f32| a.min(b) < 0.18 && a.max(b) > 0.52;
                if row > 0 && edge(last[col], l) {
                    stats.edges += 1;
                }
                if col > 0 && edge(last[col - 1], l) {
                    stats.edges += 1;
                }
                last[col] = l;
                stats.strong_low += i32::from(l < 0.18);
                stats.strong_high += i32::from(l > 0.52);
                // Continuous WCAG 2.1 contrast-deficit scoring: measure real
                // contrast ratio against white/black ink and map deficits below
                // 4.5:1 (AA normal text) smoothly into [0.0, 1.0]. Avoids binary
                // luminance cliffs on calm skies and unnecessary white halos on
                // high-contrast light backgrounds, while protecting labels over
                // bright suns, clouds, or vivid saturated ribbons.
                let cr_white = 1.05 / (raw + 0.05);
                let cr_black = (raw + 0.05) * 20.0;
                let white_base = contrast_deficit(cr_white);
                let vivid_boost = ((chroma - 0.35) / 0.40).clamp(0.0, 1.0)
                    * ((raw - 0.32) / 0.20).clamp(0.0, 1.0);
                let white_deficit = (white_base + 0.58 * vivid_boost).clamp(0.0, 1.0);
                let black_deficit = contrast_deficit(cr_black);
                stats.record_deficit(white_deficit, black_deficit);
                stats.score += ink_log_contrast(l);
            }
        }
        stats
    }

    // Compare average perceptual log contrast for white and black over the text
    // area. Keep the previous ink near equal contrast so moving detail doesn't flicker.
    pub(in crate::pane) fn evaluate(
        &self,
        area: [f32; 4],
        previous: Option<bool>,
        text: bool,
    ) -> (bool, f32, Option<(f32, bool)>) {
        let stats = self.sample_grid(area);
        // Wider hysteresis (+/-0.24) prevents back-and-forth flickering when a
        // moving wallpaper hovers near the light/dark contrast crossover.
        let threshold = match previous {
            Some(true) => 0.24,
            Some(false) => -0.24,
            None => 0.,
        };
        let light = stats.score < 21. * threshold;
        let busy = stats.busy();
        let split = if text && !busy && stats.strong_low > 0 && stats.strong_high > 0 {
            self.split(area)
        } else {
            None
        };
        let shadow = stats.shadow(light, split.is_some());
        (light, shadow, split)
    }

    /// Evaluate a single cohesive text polarity for an entire panel (Apple
    /// Liquid Glass style). Uses a 7x5 grid across the panel with wider
    /// hysteresis (+/-0.28) so the whole panel transitions cleanly in unison
    /// without patchy per-row or mid-word polarity splits.
    pub(in crate::pane) fn evaluate_panel(
        &self,
        [x, y, w, h]: [f32; 4],
        previous: Option<bool>,
    ) -> bool {
        let mut score = 0.0_f32;
        for row in 0..5 {
            let py = y + h * (row as f32 + 0.5) / 5.0;
            for col in 0..7 {
                let (l, _, _, _) = self.background(x + w * (col as f32 + 0.5) / 7.0, py);
                score += ink_log_contrast(l);
            }
        }
        let threshold = match previous {
            Some(true) => 0.28,
            Some(false) => -0.28,
            None => 0.0,
        };
        score < 35.0 * threshold
    }

    /// Compute local adaptive shadow strength for an individual label/icon
    /// when text polarity (`light`) is unified at the panel level. Keeps
    /// typography cohesive across the panel while protecting rows crossing
    /// bright ribbons or busy texture.
    pub(in crate::pane) fn evaluate_shadow_for_ink(&self, area: [f32; 4], light: bool) -> f32 {
        self.sample_grid(area).shadow(light, false)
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

/// Map a WCAG 2.1 contrast ratio into a smooth `[0.0, 1.0]` shadow deficit.
/// Zero at or above AA normal text (`4.5:1`), gentle through `3.0:1` (AA large
/// text), and full strength near `1.2:1`.
#[inline]
fn contrast_deficit(cr: f32) -> f32 {
    let u = ((4.5 - cr) / 3.3).clamp(0.0, 1.0);
    u * u * (0.25 + 0.75 * u)
}

#[derive(Default)]
struct GridStats {
    score: f32,
    white_sum: f32,
    white_peak1: f32,
    white_peak2: f32,
    black_sum: f32,
    black_peak1: f32,
    black_peak2: f32,
    strong_low: i32,
    strong_high: i32,
    detail: i32,
    edges: i32,
}

impl GridStats {
    fn record_deficit(&mut self, white: f32, black: f32) {
        self.white_sum += white;
        if white >= self.white_peak1 {
            self.white_peak2 = self.white_peak1;
            self.white_peak1 = white;
        } else if white > self.white_peak2 {
            self.white_peak2 = white;
        }
        self.black_sum += black;
        if black >= self.black_peak1 {
            self.black_peak2 = self.black_peak1;
            self.black_peak1 = black;
        } else if black > self.black_peak2 {
            self.black_peak2 = black;
        }
    }

    fn busy(&self) -> bool {
        self.edges >= 8 || self.detail >= 6
    }

    // Smooth, continuous adaptive shadow strength driven by real contrast deficit
    // (quantized to 0.05 steps). Keeps calm medium-dark skies clean without heavy
    // shadows, ignores single stray bright specks (uses 2nd-highest sample), and
    // scales smoothly over bright suns, vivid ribbons, and high-frequency detail.
    fn shadow(&self, light: bool, split: bool) -> f32 {
        let (mean, peak) = if light {
            (self.white_sum / 21.0, self.white_peak2)
        } else {
            (self.black_sum / 21.0, self.black_peak2)
        };
        let raw = if split {
            0.32
        } else {
            let contrast_p = (0.55 * mean + 0.45 * peak).clamp(0.0, 1.0);
            let detail_p = ((self.detail - 2).max(0) as f32 / 12.0).clamp(0.0, 1.0);
            let edge_p = ((self.edges - 4).max(0) as f32 / 7.0).clamp(0.0, 1.0);
            let pressure = (contrast_p + detail_p * 0.65 + edge_p * 0.40).clamp(0.0, 1.0);
            if self.busy() {
                (0.55 + 0.30 * pressure).clamp(0.0, 0.85)
            } else {
                pressure * 0.68
            }
        };
        // Split labels carry both white and dark ink; polarity attenuation is
        // applied per half during drawing so white text stays anchored while
        // dark text gets a lighter shadow.
        let scaled = if split || light {
            raw
        } else {
            raw * crate::pane::theme::DARK_INK_SHADOW_SCALE
        };
        if scaled < 0.08 {
            0.0
        } else {
            (scaled * 20.0).round() / 20.0
        }
    }
}

#[derive(Default)]
pub(super) struct Readback {
    activity: Rc<Cell<Option<Instant>>>,
    staging: Option<ID3D11Texture2D>,
    requested: Option<Instant>,
    pending: bool,
    last_version: usize,
    grid: Option<Arc<Grid>>,
}

pub(super) fn grid_level(w: u32, h: u32) -> u32 {
    4.min(w.max(h).ilog2())
}

fn sample_period(quiet: Duration) -> Duration {
    Duration::from_millis(if quiet < Duration::from_millis(500) {
        60
    } else if quiet < Duration::from_secs(2) {
        100
    } else if quiet < Duration::from_secs(5) {
        160
    } else {
        250
    })
}

impl Readback {
    pub(super) fn sample(
        &mut self,
        shader: &Pipeline,
        source: &ID3D11Texture2D,
        size: windows::Graphics::SizeInt32,
        version: usize,
        params: &Params,
    ) -> Option<Sample> {
        // Failure to read brightness must never interrupt capture or refraction.
        let _ = self.poll(shader, source, size.Width as u32, size.Height as u32, version);
        let mut sample = Sample::new(self.grid.clone()?, params);
        sample.activity = Some(self.activity.clone());
        Some(sample)
    }

    fn poll(
        &mut self,
        shader: &Pipeline,
        source: &ID3D11Texture2D,
        w: u32,
        h: u32,
        version: usize,
    ) -> Result<()> {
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
            let (w_usize, h_usize) = (width as usize, height as usize);
            // Compare directly against the previous Grid in-place before
            // allocating (~130 KB at 1080p) so quiescent live frames do 0 heap
            // allocations and preserve Arc::ptr_eq for Sample::same().
            let unchanged = self.grid.as_ref().is_some_and(|prev| {
                prev.width == w_usize
                    && prev.height == h_usize
                    && unsafe {
                        (0..h_usize).all(|y| {
                            let row = std::slice::from_raw_parts(
                                mapped
                                    .pData
                                    .cast::<u8>()
                                    .add(y * mapped.RowPitch as usize),
                                w_usize * 4,
                            );
                            let prev_row = &prev.values[y * w_usize..(y + 1) * w_usize];
                            row.chunks_exact(4).zip(prev_row).all(|(p, a)| {
                                (f32::from(p[2]) - a.rgb[0] * 255.0).abs() <= 3.0
                                    && (f32::from(p[1]) - a.rgb[1] * 255.0).abs() <= 3.0
                                    && (f32::from(p[0]) - a.rgb[2] * 255.0).abs() <= 3.0
                            })
                        })
                    }
            });
            if !unchanged {
                let mut values = Vec::with_capacity(w_usize * h_usize);
                // The staging texture is BGRA8; row pitch includes any driver padding.
                unsafe {
                    for y in 0..h_usize {
                        let row = std::slice::from_raw_parts(
                            mapped
                                .pData
                                .cast::<u8>()
                                .add(y * mapped.RowPitch as usize),
                            w_usize * 4,
                        );
                        values.extend(row.chunks_exact(4).map(|p| Patch {
                            rgb: [p[2], p[1], p[0]].map(|v| f32::from(v) / 255.0),
                            detail: false,
                        }));
                    }
                }
                self.grid = Some(Arc::new(Grid {
                    width: w_usize,
                    height: h_usize,
                    values,
                }));
            }
            unsafe {
                ctx.Unmap(staging, 0);
            }
        }
        // Skip GPU->CPU staging copies completely when no new live frame arrived.
        if self.grid.is_some() && version == self.last_version {
            return Ok(());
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
            self.last_version = version;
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
        assert_eq!(sample_period(ms(499)), ms(60));
        assert_eq!(sample_period(ms(500)), ms(100));
        assert_eq!(sample_period(ms(2000)), ms(160));
        assert_eq!(sample_period(ms(5000)), ms(250));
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
        let sample = Sample::new(halves(158, 168), &params);
        for (x, initial) in [(0., true), (16., false)] {
            let area = [x, 0., 16., 16.];
            assert_eq!(sample.light(area, None), initial);
            assert!(sample.light(area, Some(true)));
            assert!(!sample.light(area, Some(false)));
        }
        let sample = Sample::new(halves(110, 210), &params);
        assert!(sample.light([0., 0., 16., 16.], Some(false)));
        assert!(!sample.light([16., 0., 16., 16.], Some(true)));
    }

    #[test]
    fn vivid_green_ribbon_keeps_unified_white_ink_with_shadow() {
        // Dark blue next to a vivid emerald green ribbon (like Windows 11 wallpapers)
        // must keep cohesive white text with protective shadow instead of slicing
        // labels half-black / half-white.
        let grid = Grid {
            width: 4,
            height: 1,
            values: vec![
                Patch { rgb: [0.08, 0.84, 0.37], detail: false },
                Patch { rgb: [0.08, 0.84, 0.37], detail: false },
                Patch { rgb: [0.04, 0.12, 0.36], detail: false },
                Patch { rgb: [0.04, 0.12, 0.36], detail: false },
            ],
        };
        let params = [[64., 16., 0., 1.], [0., 0., 64., 16.], [0.; 4], [0.; 4]];
        let sample = Sample::new(Arc::new(grid), &params);
        let (light, shadow, split) = sample.evaluate([0., 0., 64., 16.], None, true);
        assert!(light, "vivid green ribbon should stay white ink");
        assert!(shadow >= 0.45, "vivid green ribbon should get shadow support, got {shadow}");
        assert_eq!(split, None, "vivid green ribbon must not slice a filename in half");
    }

    #[test]
    fn panel_mode_unifies_polarity_and_protects_local_bright_bands() {
        // Predominantly dark panel with a bright white band in one row.
        let mut values = vec![Patch { rgb: [0.05, 0.08, 0.16], detail: false }; 16];
        for col in 0..4 {
            values[4 + col] = Patch { rgb: [0.95, 0.95, 0.95], detail: false };
        }
        let grid = Grid { width: 4, height: 4, values };
        let params = [[64., 64., 0., 1.], [0., 0., 64., 64.], [0.; 4], [0.; 4]];
        let sample = Sample::new(Arc::new(grid), &params);
        let light = sample.evaluate_panel([0., 0., 64., 64.], None);
        assert!(light, "predominantly dark panel should use unified white ink");
        let clean_shadow = sample.evaluate_shadow_for_ink([0., 0., 64., 16.], light);
        let band_shadow = sample.evaluate_shadow_for_ink([0., 16., 64., 16.], light);
        assert_eq!(clean_shadow, 0.0, "clean dark row needs no shadow");
        assert!(band_shadow >= 0.65, "row over bright band needs protective shadow, got {band_shadow}");
    }

    #[test]
    fn calm_pastel_sky_stays_subtle_and_smooth_without_binary_cliff() {
        let uniform = |rgb: [f32; 3]| {
            let grid = Grid {
                width: 2,
                height: 2,
                values: vec![Patch { rgb, detail: false }; 4],
            };
            let params = [[64., 16., 0., 1.], [0., 0., 64., 16.], [0.; 4], [0.; 4]];
            Sample::new(Arc::new(grid), &params)
        };
        let dark = uniform([0.08, 0.10, 0.16]).evaluate_shadow_for_ink([0., 0., 64., 16.], true);
        let sky_a = uniform([0.50, 0.54, 0.60]).evaluate_shadow_for_ink([0., 0., 64., 16.], true);
        let sky_b = uniform([0.55, 0.59, 0.66]).evaluate_shadow_for_ink([0., 0., 64., 16.], true);
        let sun = uniform([0.94, 0.91, 0.78]).evaluate_shadow_for_ink([0., 0., 64., 16.], true);
        assert_eq!(dark, 0.0, "clean dark background needs no shadow");
        assert!(sky_a <= 0.10 && sky_b <= 0.15, "hazy sky should stay subtle: {sky_a}, {sky_b}");
        assert!((sky_b - sky_a).abs() <= 0.10, "adjacent sky shades must not cliff: {sky_a} vs {sky_b}");
        assert!(sun >= 0.55, "bright sun still gets protective shadow: {sun}");
    }

    #[test]
    fn wcag_contrast_deficit_is_zero_above_aa_and_avoids_halo_on_light_gray() {
        assert_eq!(contrast_deficit(4.5), 0.0);
        assert_eq!(contrast_deficit(7.8), 0.0);
        assert!(contrast_deficit(3.0) > 0.0 && contrast_deficit(3.0) < 0.2);
        assert!(contrast_deficit(1.5) > 0.7);
        assert_eq!(contrast_deficit(1.0), 1.0);

        // Dark ink over a light-gray backdrop (sRGB ~0.62, L ~0.34, WCAG 7.8:1)
        // has ample contrast and must not receive a white halo shadow.
        let grid = Grid {
            width: 2,
            height: 2,
            values: vec![Patch { rgb: [0.62, 0.62, 0.62], detail: false }; 4],
        };
        let params = [[64., 16., 0., 1.], [0., 0., 64., 16.], [0.; 4], [0.; 4]];
        let sample = Sample::new(Arc::new(grid), &params);
        assert_eq!(
            sample.evaluate_shadow_for_ink([0., 0., 64., 16.], false),
            0.0,
            "high-contrast light gray needs no dark-ink halo"
        );
    }

    #[test]
    fn ink_log_lut_matches_exact_natural_log() {
        for i in 0..=1000u32 {
            let l = i as f32 / 1000.0;
            let exact = ((l + 0.05) / INK_CROSSOVER_OFFSET).ln();
            let approx = ink_log_contrast(l);
            assert!(
                (approx - exact).abs() < 2e-4,
                "LUT error too large at l={l}: approx={approx} exact={exact}"
            );
        }
    }
}
