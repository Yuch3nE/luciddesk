use windows::UI::Color;

// Neutral theme colors keep the public API limited to material strength.
// WinUI 2.8 AcrylicBrush_19h1_themeresources.xaml and
// dev/dll/XamlControlsResources.cpp (explicit luminosity 0.96 / 0.85).
// HostBackdrop already supplies blur, so this graph adds no Gaussian blur.
#[must_use]
pub(super) fn acrylic_palette(dark: bool) -> (Color, Color) {
    // WinUI AcrylicBackgroundFillColorDefaultBrush, explicit luminosity opacity.
    // Unlike the implicit recipe, explicit luminosity does not modify tint alpha.
    let channel = if dark { 44 } else { 252 };
    let luminosity = Color {
        A: if dark { 245 } else { 217 },
        R: channel,
        G: channel,
        B: channel,
    };
    let tint = Color {
        A: if dark { 38 } else { 0 },
        ..luminosity
    };
    (luminosity, tint)
}
