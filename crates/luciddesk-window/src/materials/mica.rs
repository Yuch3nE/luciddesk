use luciddesk_core::Backdrop;
use windows::UI::Color;

#[must_use]
pub(super) fn mica_palette(dark: bool, alt: bool) -> (Color, Color) {
    // Verified against MicaController Base/BaseAlt on Windows App Runtime
    // 1.6.618 (CBS 6000.900.156.100); see docs/development/mica-materials.md.
    // Tint colors are not fallback colors. Dark BaseAlt deliberately has no tint.
    // Alphas are the rounded byte values of 80%, 50%, 0% and 50%.
    let (channel, alpha) = match (dark, alt) {
        (true, false) => (32, 204),
        (false, false) => (243, 128),
        (true, true) => (10, 0),
        (false, true) => (218, 128),
    };
    let luminosity = Color {
        A: 255,
        R: channel,
        G: channel,
        B: channel,
    };
    (
        luminosity,
        Color {
            A: alpha,
            ..luminosity
        },
    )
}

/// Opaque system fallback colors are not the tint colors in the effect graph.
#[must_use]
pub fn mica_fallback_channel(backdrop: Backdrop, dark: bool) -> Option<u8> {
    match (backdrop.base(), dark) {
        (Backdrop::Mica | Backdrop::MicaAlt, true) => Some(32),
        (Backdrop::Mica, false) => Some(243),
        (Backdrop::MicaAlt, false) => Some(232),
        _ => None,
    }
}
