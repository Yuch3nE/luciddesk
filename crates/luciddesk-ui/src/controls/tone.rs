use crate::control_style::Palette;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Tone {
    Surface,
    Hover,
    Border,
    Ink,
    Disabled,
    Accent,
    OnAccent,
    AccentHover,
    ScrollThumb,
    Muted,
    DisabledSurface,
    DisabledBorder,
    HoverBorder,
    AccentInk,
    Selection,
    Success,
    Danger,
    Info,
}

impl Tone {
    pub const ALL: [Self; 18] = [
        Self::Surface,
        Self::Hover,
        Self::Border,
        Self::Ink,
        Self::Disabled,
        Self::Accent,
        Self::OnAccent,
        Self::AccentHover,
        Self::ScrollThumb,
        Self::Muted,
        Self::DisabledSurface,
        Self::DisabledBorder,
        Self::HoverBorder,
        Self::AccentInk,
        Self::Selection,
        Self::Success,
        Self::Danger,
        Self::Info,
    ];

    #[must_use]
    pub const fn rgb(self, palette: &Palette) -> u32 {
        match self {
            Self::Surface => palette.button,
            Self::Hover => palette.button_hover,
            Self::Border => palette.border,
            Self::Ink => palette.ink,
            Self::Disabled => palette.disabled,
            Self::Accent => palette.accent,
            Self::OnAccent => palette.on_accent,
            Self::AccentHover => palette.primary_hover,
            Self::ScrollThumb => palette.scroll_thumb,
            Self::Muted => palette.muted,
            Self::DisabledSurface => palette.disabled_surface,
            Self::DisabledBorder => palette.disabled_border,
            Self::HoverBorder => palette.hover_border,
            Self::AccentInk => palette.accent_ink,
            Self::Selection => palette.selection,
            Self::Success => palette.success,
            Self::Danger => palette.danger,
            Self::Info => palette.info,
        }
    }

    /// Resolve the control color over an opaque surface or a native backdrop.
    #[must_use]
    pub fn rgba(self, palette: &Palette, glass: bool) -> [f32; 4] {
        let opaque = || Palette::rgba(self.rgb(palette), 1.0);
        if !glass {
            return opaque();
        }
        let dark = palette.dark;
        match self {
            Self::Surface => [1.0, 1.0, 1.0, if dark { 0.065 } else { 0.74 }],
            Self::Hover if dark => palette.neutral(0.095),
            // In light mode the hover fill must stay legible over dark wallpaper.
            Self::Hover => [0.965, 0.973, 0.980, 0.86],
            Self::Selection => palette.neutral(if dark { 0.088 } else { 0.06 }),
            Self::DisabledSurface if dark => palette.neutral(0.043),
            Self::DisabledSurface => [0.976, 0.976, 0.976, 0.42],
            Self::Border => palette.neutral(0.08),
            Self::HoverBorder => palette.neutral(if dark { 0.13 } else { 0.15 }),
            Self::DisabledBorder => palette.neutral(0.05),
            _ => opaque(),
        }
    }

    /// Interpolate all four channels, including the backdrop's contribution.
    #[must_use]
    pub fn blend(self, to: Self, palette: &Palette, glass: bool, progress: f32) -> [f32; 4] {
        mix_channels(
            self.rgba(palette, glass),
            to.rgba(palette, glass),
            progress.clamp(0.0, 1.0),
        )
    }
}

/// Opaque fills use the palette colors even when drawn over glass.
#[must_use]
pub fn mix_tones(from: Tone, to: Tone, palette: &Palette, progress: f32) -> [f32; 3] {
    let [r, g, b, _] = from.blend(to, palette, false, progress);
    [r, g, b]
}

pub(super) fn mix_channels<const N: usize>(from: [f32; N], to: [f32; N], t: f32) -> [f32; N] {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * t)
}
