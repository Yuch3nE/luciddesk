use super::{acrylic_palette, mica_palette};
use luciddesk_core::Backdrop;
use windows::UI::Color;

// The clamped integral value is representable as a byte. As with the native
// brush conversion, a non-finite NaN maps to zero.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to the byte range"
)]
pub(super) fn channel(value: f32) -> u8 {
    value.round().clamp(0., 255.) as u8
}

// 50 preserves the recommended recipe. Below it, reveal more backdrop;
// above it, converge smoothly on the opaque theme color.
pub(super) fn adjust_strength(luminosity: Color, tint: Color, strength: u8) -> (Color, Color) {
    let value = f32::from(strength.min(100)) / 100.0;
    let alpha = |a: u8| -> u8 {
        let a = f32::from(a);
        channel(if value <= 0.5 {
            a * value * 2.0
        } else {
            a + (255.0 - a) * (value - 0.5) * 2.0
        })
    };
    (
        Color {
            A: alpha(luminosity.A),
            ..luminosity
        },
        Color {
            A: alpha(tint.A),
            ..tint
        },
    )
}

/// Luminosity and tint for a native Acrylic or Mica brush, in source order.
#[must_use]
pub fn material_colors(material: Backdrop, dark: bool) -> (Color, Color) {
    let colors = if super::uses_wallpaper(material) {
        mica_palette(dark, material.base() == Backdrop::MicaAlt)
    } else {
        acrylic_palette(dark)
    };
    adjust_strength(colors.0, colors.1, material.strength().unwrap_or(50))
}
