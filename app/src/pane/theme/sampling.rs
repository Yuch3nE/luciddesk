//! Small shared wallpaper samples. Static images are reduced on the decoder
//! thread. A live host supplies one existing mip, never a full-size readback.
use super::MaterialTone;
use crate::pane::theme::readability::{TEXT_CONTRAST, TextOpacity, painted, ratios};
use luciddesk_ui::control_style::relative_luminance_f32 as luminance;
use luciddesk_window::{
    composition::BgraReadback,
    materials::glass::{GlassFrame, Region, shader::Image},
};
use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use windows::core::Result;

pub(in crate::pane) struct Grid {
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
        self.sums
            .into_iter()
            .zip(rgb)
            .all(|(sum, value)| sum.abs_diff(u16::from(value) * Self::TAPS) <= 3 * Self::TAPS)
    }
}

fn mark_live_detail(values: &mut [Patch], width: usize) {
    for i in 0..values.len() {
        let opposite = match values[i].band {
            LumaBand::Mid => continue,
            LumaBand::Bright => LumaBand::Dark,
            LumaBand::Dark => LumaBand::Bright,
        };
        let alternating =
            |step: usize| values[i - step].band == opposite && values[i + step].band == opposite;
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
        let cost =
            |loss: &Deficits| loss.sum / count + (loss.second - (EQUAL_CONTRAST - 3.)).max(0.);
        let difference = cost(&self.white) - cost(&self.black);
        match previous {
            Some(light) if difference.abs() <= margin => light,
            _ => difference < 0.,
        }
    }
}

impl Grid {
    pub(in crate::pane) fn still(pixels: &crate::pane::assets::Pixels) -> Arc<Self> {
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
    pub(in crate::pane) regions: Option<Rc<[Region]>>,
    scale: f32,
    tile: bool,
    outside: [f32; 3],
    material: MaterialTone,
    inv_height: f32,
    size: [f32; 2],
    bevel: f32,
}

impl Sample {
    pub(in crate::pane) fn new(grid: Arc<Grid>, params: &GlassFrame) -> Self {
        let mapping = params.mapping;
        let scale = params.scale;
        let [width, height] = params.dimensions();
        let [inv_w, inv_h] = params.inverse_image_size();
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
            tile: params.tile,
            outside: params.outside,
            material: MaterialTone::CLEAR,
            inv_height: scale / height.max(1.),
            size: [width / scale, height / scale],
            bevel: params.bevel_width() / scale,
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

    // This is cache identity. Even a subpixel shift can cross a glyph boundary.
    #[expect(
        clippy::float_cmp,
        reason = "the cached sample must match the exact image mapping"
    )]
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
            self.at_uv(
                self.offset_u + x * self.scale_u,
                self.offset_v + y * self.scale_v,
            )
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
        (
            painted(self.material.color(rgb, y * self.inv_height)),
            detailed,
        )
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
        let MaterialTone::Glass(body) = self.material else {
            return 0.;
        };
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
                (
                    x + w * ((i % 7) as f32 + 0.5) / 7.,
                    y + if i < 7 { inset } else { h - inset },
                )
            } else {
                (
                    x + if i < 19 { inset } else { w - inset },
                    y + h * (((i - 14) % 5) as f32 + 0.5) / 5.,
                )
            };
            let margin = self.rim_margin(px, py);
            *color = crate::pane::theme::readability::blend(
                self.background_rgb(px, py).0,
                light,
                margin,
            );
        }
        colors
    }

    // Look for one stark dark-to-light boundary along the glyphs. Ignore
    // subtle transitions so filenames and dates normally keep a single ink.
    fn split(&self, [x, y, width, height]: [f32; 4]) -> Option<(f32, bool)> {
        if width < 24. {
            return None;
        }
        let luma = |px| {
            let [top, middle, bottom] =
                [0.36, 0.5, 0.64].map(|row| luminance(self.background_rgb(px, y + height * row).0));
            top.min(middle).max(top.max(middle).min(bottom))
        };
        let columns = ((width / 4.).ceil() as usize).clamp(8, 96);
        let step = width / columns as f32;
        let mut first = None;
        let mut left = x;
        let mut right = None;
        for col in 0..columns {
            let px = x + (col as f32 + 0.5) * step;
            let brightness = luma(px);
            if (INK_CROSSOVER..=0.52).contains(&brightness) {
                continue;
            }
            let light = brightness < INK_CROSSOVER;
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
            let middle = f32::midpoint(left, right);
            if (luma(middle) < INK_CROSSOVER) == light {
                left = middle;
            } else {
                right = middle;
            }
        }
        let mut edge = f32::midpoint(left, right);
        // A moving high-contrast edge blends into a mip texel before crossing it.
        // Estimate the fraction of each adjacent texel occupied by the left field
        // in approximate sRGB, so the split does not jump one whole tile at a time.
        let tile = self.mapping[2] / (self.grid.width as f32 * self.scale);
        if self.regions.is_none() && tile <= 24. && self.material.blur() == 0. {
            let [outer_left, inner_left, inner_right, outer_right] =
                [-1.5, -0.5, 0.5, 1.5].map(|t| luma(edge + tile * t).sqrt());
            let span = outer_left - outer_right;
            if span.abs() > 0.35 && (outer_left < outer_right) == light {
                let fraction = |value: f32| ((value - outer_right) / span).clamp(0., 1.);
                edge += tile * (fraction(inner_left) + fraction(inner_right) - 1.);
            }
        }
        let edge = edge.round();
        (edge >= x + 7. && edge <= x + width - 7.).then_some((edge, light))
    }

    fn sample_grid(
        &self,
        [x, y, width, height]: [f32; 4],
        uniform: Option<bool>,
        dim: bool,
    ) -> GridStats {
        let mut stats = GridStats::default();
        let mut last = [0.0_f32; 7];
        for row in 0..3 {
            let py = y + height * (row as f32 + 0.5) / 3.0;
            for col in 0..7 {
                let px = x + width * (col as f32 + 0.5) / 7.0;
                let (rgb, textured) = self.background_rgb(px, py);
                let brightness = luminance(rgb);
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
                        stats.opacity.record(rgb, brightness, uniform);
                    }
                }
                if uniform == Some(false) {
                    continue;
                }
                stats.detail += i32::from(textured);
                let edge = |a: f32, b: f32| a.min(b) < INK_CROSSOVER && a.max(b) > 0.52;
                if row > 0 && edge(last[col], brightness) {
                    stats.edges += 1;
                }
                if col > 0 && edge(last[col - 1], brightness) {
                    stats.edges += 1;
                }
                last[col] = brightness;
                stats.strong_low += i32::from(brightness < INK_CROSSOVER);
                stats.strong_high += i32::from(brightness > 0.52);
                let ratios = ratios(brightness);
                if uniform.is_none() {
                    stats.contrast.record(ratios);
                }
                // Saturation can strengthen a white glyph's shadow, never bias ink selection.
                let chroma = rgb[0].max(rgb[1]).max(rgb[2]) - rgb[0].min(rgb[1]).min(rgb[2]);
                let white_base = contrast_deficit(ratios.0);
                let vivid_boost = ((chroma - 0.35) / 0.40).clamp(0.0, 1.0)
                    * ((brightness - 0.32) / 0.20).clamp(0.0, 1.0);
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
        let split = if uniform.is_none()
            && text
            && !busy
            && stats.strong_low > 0
            && stats.strong_high > 0
        {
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
        LabelInk {
            light,
            shadow,
            split,
            min_alpha: stats.opacity.minimum(light),
        }
    }

    /// Use the same comparison on a 7x5 grid, with a wider margin before
    /// switching every label on a panel at once.
    pub(in crate::pane) fn evaluate_panel(&self, bounds: [f32; 4], previous: Option<bool>) -> bool {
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
        if light {
            self.sample_grid(area, Some(true), false).shadow()
        } else {
            0.0
        }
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
pub(in crate::pane) struct Readback {
    activity: Rc<Cell<Option<Instant>>>,
    staging: Option<BgraReadback>,
    requested: Option<Instant>,
    last_version: usize,
    grid: Option<Arc<Grid>>,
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
    pub(in crate::pane) fn sample(
        &mut self,
        image: &Image,
        version: usize,
        params: &GlassFrame,
    ) -> Option<Sample> {
        // Failure to read brightness must never interrupt capture or refraction.
        let _ = self.poll(image, version);
        let mut sample = Sample::new(self.grid.clone()?, params);
        sample.activity = Some(self.activity.clone());
        Some(sample)
    }

    fn poll(&mut self, image: &Image, version: usize) -> Result<()> {
        let staging = match &mut self.staging {
            Some(staging) => staging,
            slot @ None => slot.insert(image.readback()?),
        };
        if staging.pending() {
            let Some(rows) = staging.poll()? else {
                return Ok(());
            };
            let [width, height] = rows.size();
            // Do not allocate another grid when a stream delivers identical
            // pixels. Arc identity also keeps Sample::same cheap.
            let unchanged = self.grid.as_ref().is_some_and(|prev| {
                prev.width == width
                    && prev.height == height
                    && rows
                        .rows()
                        .flatten()
                        .zip(&prev.values)
                        .all(|(p, a)| a.matches_live([p[2], p[1], p[0]]))
            });
            if !unchanged {
                let mut values = Vec::with_capacity(width * height);
                values.extend(
                    rows.rows()
                        .flatten()
                        .map(|p| Patch::live([p[2], p[1], p[0]])),
                );
                mark_live_detail(&mut values, width);
                self.grid = Some(Arc::new(Grid {
                    width,
                    height,
                    values,
                }));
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
            staging.request();
            self.last_version = version;
            self.requested = Some(Instant::now());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
