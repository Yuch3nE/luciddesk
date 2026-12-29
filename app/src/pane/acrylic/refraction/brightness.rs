//! Small shared wallpaper samples. Static images are reduced on the decoder
//! thread. A live host supplies one existing mip, never a full-size readback.
use super::shader::{Params, Pipeline};
use super::wallpaper::Region;
use super::super::tone::MaterialTone;
use crate::pane::theme::readability::{TEXT_CONTRAST, TextOpacity, painted, ratios};
use luciddesk_window::control_style::relative_luminance_f32 as luminance;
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
    // Sixteen 8-bit samples have an exact sum in 0..=4080. Retain that
    // sum instead of three floats for every cell in the wallpaper.
    sums: [u16; 3],
    detail: bool,
    // Fits in the padding after detail. Avoid decoding each live neighbour
    // again for both horizontal and vertical contrast checks.
    band: LumaBand,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LumaBand {
    Dark,
    Mid,
    Bright,
}

impl Patch {
    const OFFSETS: [usize; 4] = [1, 6, 9, 14];
    const TAPS: u16 = 16;
    const MAX: u16 = Self::TAPS * 255;

    fn live(rgb: [u8; 3]) -> Self {
        let [r, g, b] = rgb.map(|v| f32::from(v) / 255.);
        let gray = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        Self {
            sums: rgb.map(|value| u16::from(value) * Self::TAPS),
            detail: false,
            band: if gray < 0.37 {
                LumaBand::Dark
            } else if gray > 0.63 {
                LumaBand::Bright
            } else {
                LumaBand::Mid
            },
        }
    }

    fn rgb(self) -> [f32; 3] {
        self.sums.map(|sum| f32::from(sum) / f32::from(Self::MAX))
    }

    fn matches_live(self, rgb: [u8; 3]) -> bool {
        self.sums.into_iter().zip(rgb).all(|(sum, value)| {
            sum.abs_diff(u16::from(value) * Self::TAPS) <= 3 * Self::TAPS
        })
    }
}

fn mark_live_detail(values: &mut [Patch], width: usize) {
    for i in 0..values.len() {
        let opposite = match values[i].band {
            LumaBand::Mid => continue,
            LumaBand::Bright => LumaBand::Dark,
            LumaBand::Dark => LumaBand::Bright,
        };
        let alternating = |step: usize| {
            values[i - step].band == opposite && values[i + step].band == opposite
        };
        let x = i % width;
        values[i].detail = (x > 0 && x + 1 < width && alternating(1))
            || (i >= width && i + width < values.len() && alternating(width));
    }
}

// Black and white have equal contrast at sqrt(21):1 (relative luminance ~0.179).
// Cap the reward there so excellent contrast in one spot cannot hide poor contrast elsewhere.
const EQUAL_CONTRAST: f32 = 4.582_576;
const INK_CROSSOVER: f32 = (EQUAL_CONTRAST - 1.) * 0.05;

#[derive(Default)]
struct Deficits {
    sum: f32,
    worst: f32,
    second: f32,
}

impl Deficits {
    fn record(&mut self, value: f32) {
        self.sum += value;
        self.second = self.second.max(self.worst.min(value));
        self.worst = self.worst.max(value);
    }
}

#[derive(Default)]
struct InkContrast {
    white: Deficits,
    black: Deficits,
}

impl InkContrast {
    fn record(&mut self, (white, black): (f32, f32)) {
        self.white.record((EQUAL_CONTRAST - white).max(0.));
        self.black.record((EQUAL_CONTRAST - black).max(0.));
    }

    fn light(&self, count: f32, previous: Option<bool>, margin: f32) -> bool {
        // Hysteresis must never keep a failing color when the other meets AA
        // throughout the measured region. Do not round ratios at the boundary.
        let clears = |loss: &Deficits| loss.worst <= EQUAL_CONTRAST - TEXT_CONTRAST;
        match (clears(&self.white), clears(&self.black), previous) {
            (true, false, _) => return true,
            (false, true, _) => return false,
            (true, true, Some(light)) => return light,
            _ => {}
        }
        // Add the second-worst point's shortfall below 3:1. A single stray
        // highlight or dark speck contributes only to the average.
        let cost = |loss: &Deficits| {
            loss.sum / count + (loss.second - (EQUAL_CONTRAST - 3.)).max(0.)
        };
        let difference = cost(&self.white) - cost(&self.black);
        match previous {
            Some(light) if difference.abs() <= margin => light,
            _ => difference < 0.,
        }
    }
}

impl Grid {
    pub(super) fn still(pixels: &crate::pane::assets::Pixels) -> Arc<Self> {
        let (w, h) = (pixels.width as usize, pixels.height as usize);
        let (width, height) = (w.div_ceil(16), h.div_ceil(16));
        let mut values = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let mut sums = [0u16; 3];
                let mut dark = 0;
                let mut bright = 0;
                // Stagger taps so regular fine stripes cannot all land between samples.
                for dy in Patch::OFFSETS {
                    for dx in Patch::OFFSETS {
                        let i = ((y * 16 + dy).min(h - 1) * w + (x * 16 + dx).min(w - 1)) * 4;
                        // Keep within-tile contrast that would disappear in the mean.
                        let p = &pixels.data[i..i + 3];
                        let gray =
                            (19 * u32::from(p[0]) + 183 * u32::from(p[1]) + 54 * u32::from(p[2]))
                                >> 8;
                        dark += i32::from(gray < 95);
                        bright += i32::from(gray > 160);
                        for (c, sum) in sums.iter_mut().enumerate() {
                            *sum += u16::from(p[2 - c]);
                        }
                    }
                }
                values.push(Patch {
                    sums,
                    detail: dark >= 3 && bright >= 3,
                    band: LumaBand::Mid,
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
    material: MaterialTone,
    inv_height: f32,
    size: [f32; 2],
    bevel: f32,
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
            material: MaterialTone::CLEAR,
            inv_height: scale / params[0][1].max(1.),
            size: [params[0][0] / scale, params[0][1] / scale],
            bevel: super::shader::bevel_width(params) / scale,
        }
    }
    pub(in crate::pane) fn is_glass(&self) -> bool {
        matches!(self.material, MaterialTone::Glass(_))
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
        self.material = MaterialTone::new(material, dark);
        self
    }

    pub(in crate::pane) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.grid, &other.grid)
            && self.mapping == other.mapping
            && self.regions == other.regions
            && self.scale == other.scale
            && self.tile == other.tile
            && self.outside == other.outside
            && self.material == other.material
            && self.inv_height == other.inv_height
            && self.size.map(f32::to_bits) == other.size.map(f32::to_bits)
            && self.bevel.to_bits() == other.bevel.to_bits()
    }

    #[inline]
    fn at_uv(&self, mut u: f32, mut v: f32) -> ([f32; 3], bool) {
        if self.tile {
            u = u.rem_euclid(1.);
            v = v.rem_euclid(1.);
        } else if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return (self.outside, false);
        }
        let grid = &self.grid;
        let x = ((u * grid.width as f32) as usize).min(grid.width - 1);
        let y = ((v * grid.height as f32) as usize).min(grid.height - 1);
        let patch = grid.values[y * grid.width + x];
        (patch.rgb(), patch.detail)
    }

    #[inline]
    fn at(&self, x: f32, y: f32) -> ([f32; 3], bool) {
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
        let (center, detail) = self.at(x, y);
        let mut rgb = center;
        let radius = self.material.blur();
        if radius > 0. {
            // Use the same rotated ring and center weight as sampleSoft in
            // glass.hlsl. The Windows blur is approximated by an axial cross.
            let (a, b, weight) = if self.is_glass() {
                (0.7206 * radius, 0.2985 * radius, 0.18)
            } else {
                (radius, 0., 0.20)
            };
            // Mica diffuses beyond the first ring. A wider, diagonal ring
            // suppresses small local reversals without a full convolution.
            let wide = radius > 16.;
            let weight = if wide { 0.12 } else { weight };
            for (dx, dy) in [(a, b), (-b, a), (-a, -b), (b, -a)] {
                let (tap, _) = self.at(x + dx, y + dy);
                for (i, channel) in rgb.iter_mut().enumerate() {
                    *channel += (tap[i] - center[i]) * weight;
                }
                if wide {
                    let (outer, _) = self.at(x + 2. * (dx - dy), y + 2. * (dy + dx));
                    for (i, channel) in rgb.iter_mut().enumerate() {
                        *channel += (outer[i] - center[i]) * 0.10;
                    }
                }
            }
        }
        let detailed = detail && self.material.retains_detail();
        (painted(self.material.color(rgb, y * self.inv_height)), detailed)
    }

    /// Shared grid for a uniform panel ink and the optional contrast backing.
    /// Keep the RGB samples: tinting a colorful background is nonlinear in luma.
    pub(in crate::pane) fn panel_grid(&self, [x, y, w, h]: [f32; 4]) -> [[f32; 3]; 35] {
        std::array::from_fn(|i| {
            let px = x + w * ((i % 7) as f32 + 0.5) / 7.;
            let py = y + h * ((i / 7) as f32 + 0.5) / 5.;
            self.background_rgb(px, py).0
        })
    }

    // Bound the rim highlight for light ink and the silhouette for dark
    // ink. This is a margin, not an attempt to reconstruct the refracted ray.
    fn rim_margin(&self, x: f32, y: f32) -> f32 {
        let MaterialTone::Glass(body) = self.material else { return 0. };
        let d = x.min(self.size[0] - x).min(y.min(self.size[1] - y));
        if d >= self.bevel || d < 0. || self.bevel <= 0. {
            return 0.;
        }
        let t = 1. - d / self.bevel;
        let t3 = t * t * t;
        let strength = (body.saturation - 1.) / 0.40;
        t3 * (0.16 * body.opacity + 0.36 * strength * t3 * t.sqrt())
    }

    /// Include a narrow perimeter in the protection calculation. Do not let
    /// highlight estimates change the polarity chosen for the whole panel.
    pub(in crate::pane) fn protection_grid(&self, bounds: [f32; 4], light: bool) -> [[f32; 3]; 59] {
        let mut colors = [[0.; 3]; 59];
        colors[..35].copy_from_slice(&self.panel_grid(bounds));
        let [x, y, w, h] = bounds;
        let inset = 4_f32.min(w.min(h) * 0.5);
        for (i, color) in colors[35..].iter_mut().enumerate() {
            let (px, py) = if i < 14 {
                (x + w * ((i % 7) as f32 + 0.5) / 7., y + if i < 7 { inset } else { h - inset })
            } else {
                (x + if i < 19 { inset } else { w - inset }, y + h * (((i - 14) % 5) as f32 + 0.5) / 5.)
            };
            let margin = self.rim_margin(px, py);
            *color = crate::pane::theme::readability::blend(self.background_rgb(px, py).0, light, margin);
        }
        colors
    }

    // Look for one stark dark-to-light boundary along the glyphs. Ignore
    // subtle transitions so filenames and dates normally keep a single ink.
    fn split(&self, [x, y, w, h]: [f32; 4]) -> Option<(f32, bool)> {
        if w < 24. {
            return None;
        }
        let luma = |px| {
            let [a, b, c] = [0.36, 0.5, 0.64]
                .map(|row| luminance(self.background_rgb(px, y + h * row).0));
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
            if (INK_CROSSOVER..=0.52).contains(&l) {
                continue;
            }
            let light = l < INK_CROSSOVER;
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
        if self.regions.is_none() && tile <= 24. && self.material.blur() == 0. {
            let [a, b, c, d] = [-1.5, -0.5, 0.5, 1.5].map(|t| luma(edge + tile * t).sqrt());
            if (a - d).abs() > 0.35 && (a < d) == light {
                let fraction = |v: f32| ((v - d) / (a - d)).clamp(0., 1.);
                edge += tile * (fraction(b) + fraction(c) - 1.);
            }
        }
        let edge = edge.round();
        (edge >= x + 7. && edge <= x + w - 7.).then_some((edge, light))
    }

    fn sample_grid(&self, [x, y, w, h]: [f32; 4], uniform: Option<bool>, dim: bool) -> GridStats {
        let mut stats = GridStats::default();
        let mut last = [0.0_f32; 7];
        for row in 0..3 {
            let py = y + h * (row as f32 + 0.5) / 3.0;
            for col in 0..7 {
                let px = x + w * (col as f32 + 0.5) / 7.0;
                let (rgb, textured) = self.background_rgb(px, py);
                let l = luminance(rgb);
                if dim {
                    let margin = self.rim_margin(px, py);
                    if margin > 0. {
                        for light in [false, true] {
                            if uniform != Some(!light) {
                                let bg = crate::pane::theme::readability::blend(rgb, light, margin);
                                stats.opacity.record(bg, luminance(bg), Some(light));
                            }
                        }
                    } else {
                        stats.opacity.record(rgb, l, uniform);
                    }
                }
                if uniform == Some(false) {
                    continue;
                }
                stats.detail += i32::from(textured);
                let edge = |a: f32, b: f32| a.min(b) < INK_CROSSOVER && a.max(b) > 0.52;
                if row > 0 && edge(last[col], l) {
                    stats.edges += 1;
                }
                if col > 0 && edge(last[col - 1], l) {
                    stats.edges += 1;
                }
                last[col] = l;
                stats.strong_low += i32::from(l < INK_CROSSOVER);
                stats.strong_high += i32::from(l > 0.52);
                let ratios = ratios(l);
                if uniform.is_none() {
                    stats.contrast.record(ratios);
                }
                // Saturation can strengthen a white glyph's shadow, never bias ink selection.
                let chroma = rgb[0].max(rgb[1]).max(rgb[2]) - rgb[0].min(rgb[1]).min(rgb[2]);
                let white_base = contrast_deficit(ratios.0);
                let vivid_boost = ((chroma - 0.35) / 0.40).clamp(0.0, 1.0)
                    * ((l - 0.32) / 0.20).clamp(0.0, 1.0);
                let white_deficit = (white_base + 0.58 * vivid_boost).clamp(0.0, 1.0);
                stats.shadow_deficits.record(white_deficit);
            }
        }
        stats
    }

    // Keep the previous ink near equal contrast so moving detail doesn't flicker.
    pub(in crate::pane) fn evaluate(
        &self,
        area: [f32; 4],
        previous: Option<bool>,
        text: bool,
    ) -> (bool, f32, Option<(f32, bool)>) {
        let ink = self.label(area, previous, text, None, false);
        (ink.light, ink.shadow, ink.split)
    }

    /// A single pass supplies local ink, shadow, split and the minimum label
    /// opacity. Uniform panel ink still needs opacity over each dim label.
    pub(in crate::pane) fn label(
        &self,
        area: [f32; 4],
        previous: Option<bool>,
        text: bool,
        uniform: Option<bool>,
        dim: bool,
    ) -> LabelInk {
        let stats = self.sample_grid(area, uniform, dim);
        let light = uniform.unwrap_or_else(|| stats.contrast.light(21., previous, 0.24));
        let busy = stats.busy();
        let split = if uniform.is_none() && text && !busy && stats.strong_low > 0 && stats.strong_high > 0 {
            self.split(area)
        } else {
            None
        };
        // The renderer applies a split label's shadow only on its light side.
        let shadow = if split.is_some() {
            0.30
        } else if light {
            stats.shadow()
        } else {
            0.0
        };
        LabelInk { light, shadow, split, min_alpha: stats.opacity.minimum(light) }
    }

    /// Use the same comparison on a 7x5 grid, with a wider margin before
    /// switching every label on a panel at once.
    pub(in crate::pane) fn evaluate_panel(
        &self,
        bounds: [f32; 4],
        previous: Option<bool>,
    ) -> bool {
        let mut contrast = InkContrast::default();
        for rgb in self.panel_grid(bounds) {
            contrast.record(ratios(luminance(rgb)));
        }
        contrast.light(35., previous, 0.28)
    }

    /// Compute local adaptive shadow strength for an individual label/icon
    /// when text polarity (`light`) is unified at the panel level. Keeps
    /// typography cohesive across the panel while protecting rows crossing
    /// bright ribbons or busy texture.
    pub(in crate::pane) fn evaluate_shadow_for_ink(&self, area: [f32; 4], light: bool) -> f32 {
        if light { self.sample_grid(area, Some(true), false).shadow() } else { 0.0 }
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
pub(in crate::pane) struct LabelInk {
    pub light: bool,
    pub shadow: f32,
    pub split: Option<(f32, bool)>,
    pub min_alpha: f32,
}

#[derive(Default)]
struct GridStats {
    contrast: InkContrast,
    opacity: TextOpacity,
    shadow_deficits: Deficits,
    strong_low: i32,
    strong_high: i32,
    detail: i32,
    edges: i32,
}

impl GridStats {
    fn busy(&self) -> bool {
        self.edges >= 8 || self.detail >= 6
    }

    // Smooth, continuous adaptive shadow strength driven by real contrast deficit
    // (quantized to 0.05 steps). Keeps calm medium-dark skies clean without heavy
    // shadows, ignores single stray bright specks (uses 2nd-highest sample), and
    // scales smoothly over bright suns, vivid ribbons, and high-frequency detail.
    fn shadow(&self) -> f32 {
        let mean = self.shadow_deficits.sum / 21.0;
        let contrast_p = (0.55 * mean + 0.45 * self.shadow_deficits.second).clamp(0.0, 1.0);
        let detail_p = ((self.detail - 2).max(0) as f32 / 12.0).clamp(0.0, 1.0);
        let edge_p = ((self.edges - 4).max(0) as f32 / 7.0).clamp(0.0, 1.0);
        let pressure = (contrast_p + detail_p * 0.65 + edge_p * 0.40).clamp(0.0, 1.0);
        let raw = if self.busy() {
            (0.55 + 0.30 * pressure).clamp(0.0, 0.85)
        } else {
            pressure * 0.68
        };
        if raw < 0.08 {
            0.0
        } else {
            (raw * 20.0).round() / 20.0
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
            // Compare against the previous grid before allocating a replacement
            // (~63 KiB at 1080p). Unchanged frames keep the same Arc for
            // Sample::same() and do not allocate.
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
                            row.chunks_exact(4)
                                .zip(prev_row)
                                .all(|(p, a)| a.matches_live([p[2], p[1], p[0]]))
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
                        // The mip has lost sub-texel detail. Detect alternating
                        // neighbours in either direction, without a second readback.
                        for p in row.as_chunks::<4>().0 {
                            values.push(Patch::live([p[2], p[1], p[0]]));
                        }
                    }
                }
                mark_live_detail(&mut values, w_usize);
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

    fn patch(rgb: [f32; 3]) -> Patch {
        Patch {
            sums: rgb.map(|channel| (channel * f32::from(Patch::MAX)).round() as u16),
            detail: false,
            band: LumaBand::Mid,
        }
    }

    #[test]
    fn compact_grid_preserves_every_channel_and_live_threshold() {
        assert_eq!(size_of::<Patch>(), 8);
        assert_eq!(Patch::OFFSETS.len().pow(2), usize::from(Patch::TAPS));
        for sum in 0..=Patch::MAX {
            let stored = Patch { sums: [sum; 3], detail: false, band: LumaBand::Mid };
            assert_eq!(stored.rgb()[0].to_bits(), (f32::from(sum) / (16. * 255.)).to_bits());
        }
        for level in 0..=u8::MAX {
            let stored = Patch::live([level; 3]);
            let previous = f32::from(level) / 255.;
            assert_eq!(stored.rgb()[0].to_bits(), previous.to_bits());
            for current in 0..=u8::MAX {
                assert_eq!(
                    stored.matches_live([level, current, level]),
                    (f32::from(current) - previous * 255.).abs() <= 3.
                );
            }
        }
    }

    #[test]
    fn live_bands_match_the_original_contrast_test_in_both_axes() {
        for level in 0..=u8::MAX {
            let gray = f32::from(level) / 255.;
            let luma = 0.2126 * gray + 0.7152 * gray + 0.0722 * gray;
            for (outer, expected) in [(0, luma > 0.63), (255, luma < 0.37)] {
                for width in [1, 3] {
                    let mut row = [outer, level, outer].map(|v| Patch::live([v; 3]));
                    mark_live_detail(&mut row, width);
                    assert_eq!(row[1].detail, expected);
                    assert!(!row[0].detail && !row[2].detail);
                }
            }
        }
    }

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
        pub(in crate::pane) fn uniform([r, g, b]: [u8; 3]) -> Self {
            let patch = Patch::live([r, g, b]);
            Self::new(
                Arc::new(Grid { width: 1, height: 1, values: vec![patch] }),
                &[[512., 256., 0., 1.], [64., 64., 640., 384.], [0.; 4], [0.; 4]],
            )
        }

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
    fn thin_materials_preserve_detail_and_glass_reserves_edge_contrast() {
        use luciddesk_core::Backdrop;
        let mut patches = [0, 255, 0, 255, 255].map(|v| Patch::live([v; 3]));
        mark_live_detail(&mut patches, 5);
        assert!(patches[1].detail && patches[2].detail && !patches[3].detail);
        let mut sample = Sample::uniform([118; 3]);
        Arc::get_mut(&mut sample.grid).unwrap().values[0].detail = true;
        for base in [Backdrop::Acrylic, Backdrop::LiquidGlass] {
            let clear = sample.clone().through(base.with_strength(0), true);
            let dense = sample.clone().through(base.with_strength(100), true);
            assert!(clear.background_rgb(64., 40.).1);
            assert!(!dense.background_rgb(64., 40.).1);
        }
        let glass = sample.through(Backdrop::LiquidGlass, true);
        assert!(glass.rim_margin(80., 2.) > 0.05);
        assert_eq!(glass.rim_margin(80., 64.), 0.);
        assert!(glass.rim_margin(2., 80.) > glass.rim_margin(6., 80.));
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
                    .map(|&v| Patch::live([v; 3]))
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
        let edge = split.evaluate_shadow_for_ink([0., 0., 96., 24.], true);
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
            .evaluate_shadow_for_ink([0., 0., 32., 16.], true);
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
    fn glass_ink_invalidates_on_resize_theme_and_strength_even_with_the_same_grid() {
        use luciddesk_core::Backdrop;
        let source = Sample::uniform([118; 3]);
        let glass = Backdrop::LiquidGlass;
        let base = source.clone().through(glass, false);
        assert!(base.same(&source.clone().through(glass, false)));
        assert!(!base.same(&source.clone().through(glass, true)));
        assert!(!base.same(&source.through(glass.with_strength(75), false)));
        let mut taller = base.clone();
        taller.inv_height *= 0.5;
        assert!(!base.same(&taller));
        assert_ne!(base.background_rgb(60., 225.).0, taller.background_rgb(60., 225.).0);
    }

    #[test]
    fn near_equal_contrast_keeps_previous_ink() {
        let params = [[32., 16., 0., 1.], [0., 0., 32., 16.], [0.; 4], [0.; 4]];
        let sample = Sample::new(halves(117, 118), &params);
        for (x, initial) in [(0., true), (16., false)] {
            let area = [x, 0., 16., 16.];
            assert_eq!(sample.light(area, None), initial);
            assert!(sample.light(area, Some(true)));
            assert!(!sample.light(area, Some(false)));
            assert_eq!(sample.evaluate_panel(area, None), initial);
            assert!(sample.evaluate_panel(area, Some(true)));
            assert!(!sample.evaluate_panel(area, Some(false)));
        }
        // Only one color passes at #747474 and #777777. The previous
        // color must yield even inside the usual hysteresis band.
        let sample = Sample::new(halves(116, 119), &params);
        assert!(sample.light([0., 0., 16., 16.], Some(false)));
        assert!(!sample.light([16., 0., 16., 16.], Some(true)));
        assert!(sample.evaluate_panel([0., 0., 16., 16.], Some(false)));
        assert!(!sample.evaluate_panel([16., 0., 16., 16.], Some(true)));
    }

    #[test]
    fn vivid_green_uses_dark_ink_but_mixed_labels_keep_shadow_support() {
        let grid = Grid {
            width: 4,
            height: 1,
            values: vec![
                patch([0.08, 0.84, 0.37]),
                patch([0.08, 0.84, 0.37]),
                patch([0.04, 0.12, 0.36]),
                patch([0.04, 0.12, 0.36]),
            ],
        };
        let params = [[64., 16., 0., 1.], [0., 0., 64., 16.], [0.; 4], [0.; 4]];
        let sample = Sample::new(Arc::new(grid), &params);
        let green = [0., 0., 32., 16.];
        assert_eq!(sample.evaluate(green, Some(true), true), (false, 0., None));
        assert!(!sample.evaluate_panel(green, Some(true)));
        let (light, shadow, split) = sample.evaluate([0., 0., 64., 16.], None, true);
        assert!(light, "the navy side would be unreadable with dark ink");
        assert!(shadow >= 0.45, "vivid green ribbon should get shadow support, got {shadow}");
        assert_eq!(split, None, "vivid green ribbon must not slice a filename in half");
    }

    #[test]
    fn panel_mode_unifies_polarity_and_protects_local_bright_bands() {
        // Predominantly dark panel with a bright white band in one row.
        let mut values = vec![patch([0.05, 0.08, 0.16]); 16];
        for col in 0..4 {
            values[4 + col] = patch([0.95, 0.95, 0.95]);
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
                values: vec![patch(rgb); 4],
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
            values: vec![patch([0.62, 0.62, 0.62]); 4],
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
    fn uniform_backgrounds_choose_the_higher_contrast_ink_in_both_modes() {
        use luciddesk_window::control_style::contrast_ratio;
        let params = [[32., 16., 0., 1.], [0., 0., 32., 16.], [0.; 4], [0.; 4]];
        let area = [0., 0., 32., 16.];
        for gray in 0..=255u8 {
            let sample = Sample::new(halves(gray, gray), &params);
            let bg = u32::from(gray) * 0x0001_0101;
            let white = contrast_ratio(bg, 0x00ff_ffff);
            let black = contrast_ratio(bg, 0);
            assert_eq!(sample.light(area, None), white > black, "local gray {gray}");
            assert_eq!(sample.evaluate_panel(area, None), white > black, "panel gray {gray}");
        }
    }

    #[test]
    fn glass_tint_changes_ink_on_the_same_wallpaper() {
        use luciddesk_core::Backdrop;
        let params = [[32., 16., 0., 1.], [0., 0., 32., 16.], [0.; 4], [0.; 4]];
        let area = [4., 4., 24., 8.];
        let wallpaper = Sample::new(halves(96, 96), &params);
        for dark in [false, true] {
            let glass = wallpaper.clone().through(Backdrop::LiquidGlass, dark);
            assert_eq!(glass.evaluate_panel(area, Some(!dark)), dark);
            assert_eq!(glass.light(area, Some(!dark)), dark);
        }
    }

    #[test]
    fn repeated_poor_contrast_outweighs_marginal_gains_but_a_speck_does_not() {
        // Each gray mildly favors one ink, but the spots would bring that ink
        // below 2:1. The other ink clears 3:1 across the entire area.
        for (base, spot, initial) in [(0.42, 0.80, true), (0.50, 0.15, false)] {
            for rows in [3, 5] {
                let h = rows as f32 * 16.;
                let params = [[112., h, 0., 1.], [0., 0., 112., h], [0.; 4], [0.; 4]];
                let area = [0., 0., 112., h];
                for spots in 1..=2 {
                    let mut values = vec![patch([base; 3]); 7 * rows];
                    values[..spots].fill(patch([spot; 3]));
                    let grid = Grid { width: 7, height: rows, values };
                    let sample = Sample::new(Arc::new(grid), &params);
                    for previous in [None, Some(initial)] {
                        let light = if rows == 3 {
                            sample.light(area, previous)
                        } else {
                            sample.evaluate_panel(area, previous)
                        };
                        assert_eq!(light, if spots == 1 { initial } else { !initial });
                    }
                }
            }
        }
    }
}
