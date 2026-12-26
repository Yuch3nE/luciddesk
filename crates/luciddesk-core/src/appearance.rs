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
pub enum TextShadow {
    #[default]
    Auto,
    On,
    Off,
}

impl TextShadow {
    #[must_use]
    pub fn opacity(self, material: Backdrop) -> f32 {
        match self {
            Self::Off => 0.0,
            Self::On => 0.6,
            // A clear lens leaves the underlying image unchanged beneath captions.
            Self::Auto if material.base() == Backdrop::LiquidGlass => 0.55,
            // Stored 20 is slider -30.
            Self::Auto => match material.strength() {
                Some(value) if value < 20 => 0.6 * f32::from(50 - value) / 50.0,
                _ => 0.0,
            },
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
    pub text_protection: bool,
    #[serde(default)]
    pub text_shadow: TextShadow,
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
        text_protection: false,
        text_shadow: TextShadow::Auto,
    };
}

impl Default for PaneOptions {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Backdrop {
    pub const DEFAULT: Self = Self::Mica;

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
