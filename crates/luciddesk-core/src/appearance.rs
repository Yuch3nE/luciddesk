//! Panel materials, themes, and presentation options.

/// Global rendering policy. Automatic mode respects low-refresh window defaults.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RenderMode {
    #[default]
    Auto,
    Hardware,
    Software,
}

impl RenderMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Hardware => "hardware",
            Self::Software => "software",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        [Self::Auto, Self::Hardware, Self::Software]
            .into_iter()
            .find(|mode| mode.as_str() == value)
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphicsPreferences {
    pub mode: RenderMode,
    /// Empty selects the system GPU. Remember the choice even in automatic or software mode.
    pub adapter: String,
}

/// Materials that support a strength adjustment in [`Backdrop::Tuned`].
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum TunableMaterial {
    Acrylic,
    LiquidGlass,
    Mica,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Backdrop {
    Tuned {
        material: TunableMaterial,
        strength: u8,
    },
    Translucent {
        opacity: f32,
    },
    Solid {
        color: u32,
        opacity: f32,
    },
    Mica,
    MicaAlt,
    Acrylic,
    LiquidGlass,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelTheme {
    #[default]
    System,
    Light,
    Dark,
    Wallpaper,
}

impl PanelTheme {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Wallpaper => "wallpaper",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            "wallpaper" => Some(Self::Wallpaper),
            _ => None,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccentColor {
    #[default]
    System,
    Custom(u32),
}

impl AccentColor {
    pub const DEFAULT_CUSTOM: u32 = 0x0078D4;

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("system") {
            return Some(Self::System);
        }
        Self::parse_rgb(trimmed.strip_prefix('#')?)
    }

    /// Six RGB digits without a prefix or sign.
    #[must_use]
    pub fn parse_rgb(hex: &str) -> Option<Self> {
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(hex, 16).ok().map(Self::Custom)
    }

    #[must_use]
    pub fn encode(self) -> String {
        match self {
            Self::System => "system".to_owned(),
            Self::Custom(color) => format!("#{:06X}", color & 0x00ff_ffff),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelText {
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AdaptiveText {
    Off,
    #[default]
    Panel,
    Local,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TextShadow {
    #[default]
    Auto,
    On,
    Off,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TextShadowStyle {
    #[default]
    Windows,
    Soft,
}

impl TextShadow {
    #[must_use]
    pub fn opacity(self, material: Backdrop) -> f32 {
        match self {
            Self::Off => 0.0,
            Self::On => 0.6,
            // Scale automatic Liquid Glass text shadow inversely with glass thickness:
            // -50 (clear crystal): 0.54 -> 0 (default frost): 0.36 -> +50 (dense frost): 0.18.
            Self::Auto if material.base() == Backdrop::LiquidGlass => {
                let u = f32::from(material.strength().unwrap_or(50).min(100)) * 0.01;
                0.54 - 0.36 * u
            }
            // White on black tint over white clears AA at ~54% coverage.
            // Native ramps end at the conservative white-ink cutoffs.
            Self::Auto => {
                let progress = match material.base() {
                    Backdrop::Solid { opacity, .. } | Backdrop::Translucent { opacity } => opacity / 0.54,
                    Backdrop::Acrylic => f32::from(material.strength().unwrap_or(50)) / 36.,
                    Backdrop::Mica => f32::from(material.strength().unwrap_or(50)) / 32.,
                    _ => 1.,
                };
                0.6 * (1.0 - progress.clamp(0., 1.))
            }
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct PaneOptions {
    pub corner_radius: f32,
    pub grid_scale: f32,
    pub border: bool,
    pub snap: bool,
    pub text: PanelText,
    #[serde(default)]
    pub adaptive_text: AdaptiveText,
    pub text_protection: bool,
    #[serde(default)]
    pub text_shadow: TextShadow,
    #[serde(default)]
    pub text_shadow_style: TextShadowStyle,
}

impl PaneOptions {
    pub const GRID_SCALE_RANGE: (f32, f32) = (50.0, 200.0);
    pub const MAX_CORNER_RADIUS: f32 = 24.0;
    pub const DEFAULT: Self = Self {
        corner_radius: 6.0,
        grid_scale: 100.0,
        border: true,
        snap: true,
        text: PanelText::Auto,
        adaptive_text: AdaptiveText::Panel,
        text_protection: false,
        text_shadow: TextShadow::Auto,
        text_shadow_style: TextShadowStyle::Windows,
    };
}

impl Default for PaneOptions {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Sparse display and browsing preferences. Keep these separate from retired
/// `panel_header_divider` and `text_shadow_style` overrides in older workspaces.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PanelDisplayOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcut_arrows: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header_divider: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_title_icon_color: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_subfolders_in_explorer: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_shadow_style: Option<TextShadowStyle>,
}

impl PanelDisplayOverrides {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.shortcut_arrows.is_none()
            && self.title_bold.is_none()
            && self.header_divider.is_none()
            && self.folder_title_icon_color.is_none()
            && self.open_subfolders_in_explorer.is_none()
            && self.text_shadow_style.is_none()
    }
}

/// Per-panel sparse overrides for [`PaneOptions`]. `None` fields inherit the
/// workspace global value. Text color and its adaptive mode form one choice.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct PaneOptionsOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_scale: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snap: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<PanelText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adaptive_text: Option<AdaptiveText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_protection: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_shadow: Option<TextShadow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_shadow_style: Option<TextShadowStyle>,
    #[serde(default, skip_serializing_if = "PanelDisplayOverrides::is_empty")]
    pub display: PanelDisplayOverrides,
}

impl PaneOptionsOverride {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.display.is_empty()
            && self.corner_radius.is_none()
            && self.grid_scale.is_none()
            && self.border.is_none()
            && self.snap.is_none()
            && self.text.is_none()
            && self.adaptive_text.is_none()
            && self.text_protection.is_none()
            && self.text_shadow.is_none()
            && self.text_shadow_style.is_none()
    }

    #[must_use]
    pub const fn inherits_text(&self) -> bool {
        self.text.is_none() && self.adaptive_text.is_none()
    }

    #[must_use]
    pub fn apply(self, base: PaneOptions) -> PaneOptions {
        // Older panels could store just the adaptive mode when Auto matched the
        // global text color. Keep that choice intact if the global color changes.
        let text = match (self.text, self.adaptive_text) {
            (Some(text), _) => text,
            (None, Some(_)) => PanelText::Auto,
            (None, None) => base.text,
        };
        PaneOptions {
            grid_scale: self.grid_scale.unwrap_or(base.grid_scale),
            border: self.border.unwrap_or(base.border),
            text,
            adaptive_text: self.adaptive_text.unwrap_or(base.adaptive_text),
            text_protection: self.text_protection.unwrap_or(base.text_protection),
            text_shadow: self.text_shadow.unwrap_or(base.text_shadow),
            text_shadow_style: self.display.text_shadow_style.unwrap_or(base.text_shadow_style),
            // Keep legacy radius, snap and shadow style in storage only.
            ..base
        }
    }

    /// Clear fields matching `base` (used when migrating legacy full-snapshot panel rows).
    pub fn prune_matching(&mut self, base: PaneOptions) {
        if self.corner_radius == Some(base.corner_radius) {
            self.corner_radius = None;
        }
        if self.grid_scale == Some(base.grid_scale) {
            self.grid_scale = None;
        }
        if self.border == Some(base.border) {
            self.border = None;
        }
        if self.snap == Some(base.snap) {
            self.snap = None;
        }
        if self.text.is_none_or(|v| v == base.text)
            && self.adaptive_text.is_none_or(|v| v == base.adaptive_text)
        {
            self.text = None;
            self.adaptive_text = None;
        }
        if self.text_protection == Some(base.text_protection) {
            self.text_protection = None;
        }
        if self.text_shadow == Some(base.text_shadow) {
            self.text_shadow = None;
        }
        if self.text_shadow_style == Some(base.text_shadow_style) {
            self.text_shadow_style = None;
        }
    }
}

impl From<PaneOptions> for PaneOptionsOverride {
    fn from(options: PaneOptions) -> Self {
        Self {
            corner_radius: Some(options.corner_radius),
            grid_scale: Some(options.grid_scale),
            border: Some(options.border),
            snap: Some(options.snap),
            text: Some(options.text),
            adaptive_text: Some(options.adaptive_text),
            text_protection: Some(options.text_protection),
            text_shadow: Some(options.text_shadow),
            text_shadow_style: Some(options.text_shadow_style),
            display: PanelDisplayOverrides::default(),
        }
    }
}

impl Backdrop {
    pub const DEFAULT: Self = Self::Acrylic;

    pub const fn solid_default(dark: bool) -> Self {
        Self::Solid {
            color: if dark { 0x202020 } else { 0xe9edf2 },
            opacity: 0.85,
        }
    }

    #[must_use]
    pub const fn base(self) -> Self {
        match self {
            Self::Tuned { material, .. } => match material {
                TunableMaterial::Acrylic => Self::Acrylic,
                TunableMaterial::LiquidGlass => Self::LiquidGlass,
                TunableMaterial::Mica => Self::Mica,
            },
            other => other,
        }
    }

    #[must_use]
    pub const fn strength(self) -> Option<u8> {
        match self {
            Self::Tuned { strength, .. } => Some(strength),
            Self::Acrylic | Self::LiquidGlass | Self::Mica => Some(50),
            _ => None,
        }
    }

    #[must_use]
    pub fn with_strength(self, strength: u8) -> Self {
        let material = match self.base() {
            Self::Acrylic => TunableMaterial::Acrylic,
            Self::LiquidGlass => TunableMaterial::LiquidGlass,
            Self::Mica => TunableMaterial::Mica,
            _ => return self,
        };
        if strength == 50 {
            self.base()
        } else {
            Self::Tuned {
                material,
                strength: strength.min(100),
            }
        }
    }

    #[must_use]
    pub const fn strength_key(self) -> Option<&'static str> {
        match self.base() {
            Self::Acrylic => Some("material_strength_acrylic"),
            Self::LiquidGlass => Some("material_strength_liquid_glass"),
            Self::Mica => Some("material_strength_mica"),
            _ => None,
        }
    }

    #[must_use]
    pub const fn kind(self) -> BackdropKind {
        match self {
            Self::Tuned { .. } => self.base().kind(),
            Self::Translucent { .. } => BackdropKind::Translucent,
            Self::Solid { .. } => BackdropKind::Solid,
            Self::Mica => BackdropKind::Mica,
            Self::MicaAlt => BackdropKind::MicaAlt,
            Self::Acrylic => BackdropKind::Acrylic,
            Self::LiquidGlass => BackdropKind::LiquidGlass,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        self.kind().label()
    }
}

impl Default for Backdrop {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackdropKind {
    Mica,
    MicaAlt,
    Acrylic,
    LiquidGlass,
    Translucent,
    Solid,
}

impl BackdropKind {
    /// Settings and dialogs inherit the material kind and theme only.
    /// Panel tint, opacity and strength stay local to the panel and its preview.
    #[must_use]
    pub const fn window_backdrop(self, dark: bool) -> Backdrop {
        match self {
            Self::Mica => Backdrop::Mica,
            Self::MicaAlt => Backdrop::MicaAlt,
            Self::Acrylic => Backdrop::Acrylic,
            Self::LiquidGlass => Backdrop::LiquidGlass,
            Self::Translucent => Backdrop::Translucent { opacity: 1.0 },
            Self::Solid => Backdrop::Solid {
                color: if dark { 0x202020 } else { 0xf3f3f3 },
                opacity: 1.0,
            },
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mica => "Mica",
            Self::MicaAlt => "Mica Alt",
            Self::Acrylic => "Desktop Acrylic",
            Self::LiquidGlass => "Liquid Glass",
            Self::Translucent => "Translucent",
            Self::Solid => "Solid",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AccentColor;

    #[test]
    fn accent_color_parses_and_encodes_system_and_hex() {
        assert_eq!(AccentColor::parse("system"), Some(AccentColor::System));
        assert_eq!(AccentColor::parse(" SYSTEM "), Some(AccentColor::System));
        assert_eq!(AccentColor::System.encode(), "system");

        assert_eq!(
            AccentColor::parse("#0078d4"),
            Some(AccentColor::Custom(0x0078D4))
        );
        assert_eq!(
            AccentColor::parse(" #E3008C "),
            Some(AccentColor::Custom(0xE3008C))
        );
        assert_eq!(AccentColor::Custom(0x0078D4).encode(), "#0078D4");
        assert_eq!(AccentColor::Custom(0xFF123456).encode(), "#123456");

        for invalid in ["", "auto", "0078D4", "#0078D", "#0078D44", "#ZZZZZZ", "#0078d😀", "#+12345", "##123456"] {
            assert_eq!(AccentColor::parse(invalid), None, "invalid={invalid:?}");
        }
    }
}
