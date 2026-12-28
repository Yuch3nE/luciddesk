//! Shared contrast policy for normal-sized panel text, including secondary labels.
//! All colors are encoded sRGB. Composite before converting to relative luminance.
use super::luminance;

#[cfg(test)]
mod tests;

pub(in crate::pane) const TEXT_CONTRAST: f32 = 4.5;

/// Match the BGRA8 surface. Rounding 116.3 down to 116, for example, moves
/// black text from just above 4.5:1 to just below it.
#[inline]
pub(in crate::pane) fn painted(rgb: [f32; 3]) -> [f32; 3] {
    rgb.map(|v| (v * 255.).round() / 255.)
}

pub(in crate::pane) fn worst_rounding(rgb: [f32; 3], light: bool) -> [f32; 3] {
    let byte = painted(rgb);
    std::array::from_fn(|i| {
        if light {
            rgb[i].max(byte[i])
        } else {
            rgb[i].min(byte[i])
        }
    })
}

pub(in crate::pane) fn ratios(luma: f32) -> (f32, f32) {
    let offset = luma + 0.05;
    (1.05 / offset, offset * 20.)
}

#[inline]
pub(in crate::pane) fn blend(rgb: [f32; 3], white: bool, opacity: f32) -> [f32; 3] {
    let target = if white { 1. } else { 0. };
    rgb.map(|c| c + (target - c) * opacity)
}

/// Raise only active labels that need it. A dim caption and an opaque caption
/// can share a sample. Disabled buttons and decorative marks keep their alpha.
#[derive(Default)]
pub(in crate::pane) struct TextOpacity {
    white: f32,
    black: f32,
}

impl TextOpacity {
    pub fn record(&mut self, rgb: [f32; 3], luma: f32, uniform: Option<bool>) {
        if uniform != Some(false) {
            self.white = required_alpha(rgb, luma, true, self.white);
        }
        if uniform != Some(true) {
            self.black = required_alpha(rgb, luma, false, self.black);
        }
    }

    pub fn minimum(&self, light: bool) -> f32 {
        if light { self.white } else { self.black }
    }
}

/// Quantize upward in 5% steps. The common case only checks the previous
/// bound. A whole grid shares one monotonic search per candidate ink.
pub(in crate::pane) fn required_alpha(rgb: [f32; 3], luma: f32, light: bool, previous: f32) -> f32 {
    if previous >= 1. {
        return 1.;
    }
    let required = if light {
        (luma + 0.05) * TEXT_CONTRAST - 0.05
    } else {
        (luma + 0.05) / TEXT_CONTRAST - 0.05
    };
    if required <= 0. || required >= 1. {
        return 1.;
    }
    // The foreground is stored in a premultiplied BGRA8 surface first.
    // Allow the less opaque byte and then the final channel rounding.
    let enough = |alpha: f32| {
        let rounding = if light { -0.5 / 255. } else { 0.5 / 255. };
        let stored = (alpha * 255.).floor() / 255.;
        let fg = luminance(blend(rgb, light, stored).map(|c| c + rounding));
        if light {
            fg >= required
        } else {
            fg <= required
        }
    };
    let floor = previous.max(0.5);
    if enough(floor) {
        return floor;
    }
    let mut lo = (floor * 20.).round() as u8;
    let mut hi = 20;
    while hi - lo > 1 {
        let mid = u8::midpoint(lo, hi);
        if enough(f32::from(mid) / 20.) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    f32::from(hi) / 20.
}

/// Minimum backing in units representable by the BGRA8 foreground surface.
/// For a colored wallpaper the hardest patch can change as the backing
/// increases, so test each patch against the best bound found so far.
pub(in crate::pane) fn solve_scrim(rgb: [f32; 3], light: bool, target: f32, floor: f32) -> f32 {
    let enough = |alpha: f32| {
        let background = blend(rgb, !light, alpha);
        // Include the less favorable of the predicted color and its final
        // channel rounding. Never round the contrast ratio to pass a threshold.
        let worst = worst_rounding(background, light);
        let (white, black) = ratios(luminance(worst));
        (if light { white } else { black }) >= target
    };
    if enough(floor) {
        return floor;
    }
    let mut lower = (floor * 255.).floor() as u16;
    let mut upper = 255;
    while upper - lower > 1 {
        let mid = u16::midpoint(lower, upper);
        if enough(f32::from(mid) / 255.) {
            upper = mid;
        } else {
            lower = mid;
        }
    }
    f32::from(upper) / 255.
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Backing {
    pub scrim: f32,
    pub min_alpha: f32,
}

impl Backing {
    pub fn for_backgrounds(colors: &[[f32; 3]], light: bool) -> Self {
        let scrim = colors.iter().fold(0., |floor, &rgb| {
            solve_scrim(rgb, light, TEXT_CONTRAST, floor)
        });
        let mut min_alpha = 0.;
        for &rgb in colors {
            let bg = blend(rgb, !light, scrim);
            min_alpha = required_alpha(bg, luminance(painted(bg)), light, min_alpha);
            if min_alpha >= 1. {
                break;
            }
        }
        Self { scrim, min_alpha }
    }
}
