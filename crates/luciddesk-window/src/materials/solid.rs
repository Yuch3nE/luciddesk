use luciddesk_core::Backdrop;
use windows::UI::Color;

/// Convert the stored sRGB and opacity into the exact bytes used by the brush.
#[must_use]
pub fn solid_color(rgb: u32, opacity: f32) -> Color {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color {
        A: super::palette::channel(opacity * 255.),
        R: r,
        G: g,
        B: b,
    }
}

/// Effective material used when calculating the contrast of an installed brush.
#[must_use]
pub fn solid_backdrop(tint: Color) -> Backdrop {
    Backdrop::Solid {
        color: u32::from_be_bytes([0, tint.R, tint.G, tint.B]),
        opacity: f32::from(tint.A) / 255.,
    }
}
