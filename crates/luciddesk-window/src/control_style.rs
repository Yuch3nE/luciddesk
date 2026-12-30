//! Shared metrics and colors for the canvas controls and native dialogs.
use std::cell::Cell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

pub const HEIGHT: f32 = 32.0;
pub const TEXT: f32 = 14.0;
pub const RADIUS: f32 = 4.0;
pub const WINDOW_RADIUS: f32 = 8.0;
pub const CARD_RADIUS: f32 = 8.0;
pub const FOCUS_STROKE: f32 = 2.0;
pub const PRIMARY_FOCUS_INSET: f32 = 2.0;
pub const BUTTON_GAP: f32 = 8.0;
pub const BUTTON_PADDING: f32 = 16.0;
pub const ICON_SLOT: f32 = 16.0;
pub const ICON_SIZE: f32 = 12.0;
pub const ICON_GAP: f32 = 8.0;
pub const ROW_INSET: f32 = 16.0;
/// WinUI ComboBox: ComboBoxPadding left, chevron 12px inset 14, focus ring 4px out.
pub const COMBO_TEXT_INSET: f32 = 12.0;
pub const COMBO_CHEVRON_INSET: f32 = 14.0;
pub const COMBO_FOCUS_INSET: f32 = 4.0;
pub const COMBO_FOCUS_RADIUS: f32 = 7.0;
/// ComboBoxItemPill and the item geometry from ComboBoxItemThemePadding.
pub const PILL_WIDTH: f32 = 3.0;
pub const PILL_HEIGHT: f32 = 16.0;
pub const PILL_RADIUS: f32 = 1.5;
pub const ITEM_RADIUS: f32 = 4.0;
pub const ITEM_INSET: f32 = 5.0;
pub const ITEM_TEXT_INSET: f32 = 11.0;
pub const CAPTION_HEIGHT: f32 = 40.0;
pub const CAPTION_BUTTON_WIDTH: f32 = 46.0;
pub const CAPTION_CLOSE_HOVER: u32 = 0xc42b1c;
pub const CHEVRON_UP: &str = "\u{e70e}";
pub const CHEVRON_DOWN: &str = "\u{e70d}";
pub const CHEVRON_RIGHT: &str = "\u{e76c}";
pub const CHECK_MARK: &str = "\u{e73e}";
pub const ARROW_UP: &str = "\u{e74a}";
pub const ARROW_DOWN: &str = "\u{e74b}";
pub const DELETE: &str = "\u{e74d}";
pub const INFO: &str = "\u{e946}";
pub const WARNING: &str = "\u{e7ba}";
pub const ERROR_BADGE: &str = "\u{ea39}";
pub const RADIO_OFF: &str = "\u{ea3a}";
pub const RADIO_ON: &str = "\u{ea3f}";
pub const FOLDER: &str = "\u{e8b7}";
pub const DOCUMENT: &str = "\u{e8a5}";
pub const PHOTO: &str = "\u{e91b}";
pub const BACK_ARROW: &str = "\u{e72b}";
pub const RESET_ICON: &str = "\u{e777}";
pub const PIN_ICON: &str = "\u{e718}";
pub const EXTERNAL_LINK: &str = "\u{e8a7}";
pub const SEARCH_ICON: &str = "\u{e721}";
pub const CLEAR_ICON: &str = "\u{e711}";
pub const SYNC_ICON: &str = "\u{e895}";
pub const DOWNLOAD_ICON: &str = "\u{e896}";
pub const MONITOR_ICON: &str = "\u{e7f4}";
pub const GLOBE_ICON: &str = "\u{e774}";
pub const BOOK_ICON: &str = "\u{e736}";
pub const SHIELD_ICON: &str = "\u{ea18}";
pub const CODE_ICON: &str = "\u{e943}";
pub const HISTORY_ICON: &str = "\u{e81c}";
pub const FEEDBACK_ICON: &str = "\u{ed15}";
pub const COPY_ICON: &str = "\u{e8c8}";
pub const MORE_ICON: &str = "\u{e712}";
pub const EXPORT_ICON: &str = "\u{ede1}";
pub const FLUENT_ICON_FONT: &str = "Segoe Fluent Icons";
pub const MDL2_ICON_FONT: &str = "Segoe MDL2 Assets";

/// Fluent 2 vertical elevation border style, independent of renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElevationKind {
    Control,
    Accent,
    TextField,
}

/// Three-stop vertical gradient for a 1px inset Fluent 2 rounded stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElevationGradient {
    pub top: [f32; 4],
    pub mid: [f32; 4],
    pub bottom: [f32; 4],
    pub stop: f32,
}

/// Top-lit, one-pixel rim shared by panels and dialog windows.
pub fn panel_border_gradient(dark: bool, opacity: f32) -> ElevationGradient {
    let opacity = opacity.clamp(0.0, 1.0);
    if dark {
        ElevationGradient {
            top: [1.0, 1.0, 1.0, 0.16 * opacity],
            mid: [0.78, 0.78, 0.80, 0.11 * opacity],
            bottom: [0.46, 0.46, 0.48, 0.22 * opacity],
            stop: 0.18,
        }
    } else {
        ElevationGradient {
            top: [0.46, 0.46, 0.48, 0.15 * opacity],
            mid: [0.46, 0.46, 0.48, 0.21 * opacity],
            bottom: [0.22, 0.22, 0.25, 0.29 * opacity],
            stop: 0.82,
        }
    }
}

/// Fluent 2 subtle elevation rim shared by dropdown pickers and overlay flyouts.
pub fn flyout_stroke(dark: bool, opacity: f32) -> ElevationGradient {
    let opacity = opacity.clamp(0.0, 1.0);
    if dark {
        ElevationGradient {
            top: [1.0, 1.0, 1.0, 0.12 * opacity],
            mid: [1.0, 1.0, 1.0, 0.08 * opacity],
            bottom: [0.0, 0.0, 0.0, 0.18 * opacity],
            stop: 0.20,
        }
    } else {
        ElevationGradient {
            top: [0.0, 0.0, 0.0, 0.09 * opacity],
            mid: [0.0, 0.0, 0.0, 0.11 * opacity],
            bottom: [0.0, 0.0, 0.0, 0.17 * opacity],
            stop: 0.80,
        }
    }
}

#[derive(Clone, Copy)]
struct AccentPalette {
    base: u32,
    dark_accent: u32,
    dark_ink: u32,
    dark_hover: u32,
    dark_on_accent: u32,
    light_accent: u32,
    light_ink: u32,
    light_hover: u32,
    light_on_accent: u32,
}

#[derive(Default)]
struct SystemAccentCache {
    palette: Mutex<Option<AccentPalette>>,
    version: AtomicU64,
}

static SYSTEM_ACCENT: SystemAccentCache = SystemAccentCache {
    palette: Mutex::new(None),
    version: AtomicU64::new(0),
};
static ACCENT_OVERRIDE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

/// Interpolate two packed sRGB colors (`0xRRGGBB`), clamping `t` to [0, 1].
pub fn mix_rgb(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |shift: u32| {
        let ca = ((a >> shift) & 255) as f32;
        let cb = ((b >> shift) & 255) as f32;
        (ca + (cb - ca) * t).round().clamp(0.0, 255.0) as u32
    };
    (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

static SRGB_LINEAR_LUT: std::sync::LazyLock<[f32; 257]> = std::sync::LazyLock::new(|| {
    let mut lut = [0.0f32; 257];
    for (i, slot) in lut.iter_mut().take(256).enumerate() {
        let v = i as f32 / 255.0;
        *slot = if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        };
    }
    lut[256] = 1.0;
    lut
});

/// Fast WCAG sRGB-to-linear transfer via a 1 KB L1-resident LUT (exact for
/// 8-bit inputs, < 1e-5 error for interpolated floats, zero `powf` calls).
#[inline]
pub fn srgb_channel_to_linear(c: f32) -> f32 {
    let lut = &*SRGB_LINEAR_LUT;
    let scaled = c.clamp(0.0, 1.0) * 255.0;
    let i = scaled as usize;
    let frac = scaled - i as f32;
    lut[i] + (lut[i + 1] - lut[i]) * frac
}

/// WCAG 2.1 relative luminance for normalized sRGB `[r, g, b]` in `0.0..=1.0`.
#[inline]
pub fn relative_luminance_f32([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * srgb_channel_to_linear(r)
        + 0.7152 * srgb_channel_to_linear(g)
        + 0.0722 * srgb_channel_to_linear(b)
}

/// Exact WCAG 2.1 relative luminance for packed `0xRRGGBB`.
#[inline]
pub fn relative_luminance(rgb: u32) -> f32 {
    let lut = &*SRGB_LINEAR_LUT;
    0.2126 * lut[((rgb >> 16) & 255) as usize]
        + 0.7152 * lut[((rgb >> 8) & 255) as usize]
        + 0.0722 * lut[(rgb & 255) as usize]
}

/// WCAG 2.1 contrast ratio (`1.0..=21.0`) between two packed `0xRRGGBB` colors.
#[inline]
pub fn contrast_ratio(a: u32, b: u32) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Choose a WCAG >= 4.5:1 checkmark color for a color swatch of `0xRRGGBB`.
pub fn swatch_checkmark_color(rgb: u32) -> u32 {
    const WHITE: u32 = 0xffffff;
    const DARK: u32 = 0x1b222c;
    if contrast_ratio(rgb, WHITE) >= 4.5 {
        WHITE
    } else if contrast_ratio(rgb, DARK) >= 4.5 {
        DARK
    } else {
        0x000000
    }
}

/// Blend `color` toward `toward` by the smallest factor needed to reach at
/// least `min_ratio` WCAG 2.1 contrast against `background`.
pub fn ensure_contrast(color: u32, background: u32, toward: u32, min_ratio: f32) -> u32 {
    if contrast_ratio(color, background) >= min_ratio {
        return color;
    }
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..10 {
        let mid = (lo + hi) * 0.5;
        if contrast_ratio(mix_rgb(color, toward, mid), background) >= min_ratio {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    mix_rgb(color, toward, hi)
}

fn ramp_meets_contrast(fill: u32, hover: u32, ink: u32, min_ratio: f32) -> bool {
    [0.0, 0.5, 1.0]
        .into_iter()
        .all(|t| contrast_ratio(mix_rgb(fill, hover, t), ink) >= min_ratio)
}

// The foreground stays fixed throughout the hover animation. Verify both
// endpoints and midpoint so custom and Windows system accents keep >= 4.5:1
// contrast across the entire ramp, and avoid zero-feedback hover on #000/#FFF.
fn accent_hover_and_ink(fill: u32, candidate_hover: u32) -> (u32, u32) {
    const MIN_RATIO: f32 = 4.5;
    const WHITE: u32 = 0xffffff;
    const DARK: u32 = 0x0b141c;
    const BLACK: u32 = 0x000000;

    if contrast_ratio(fill, WHITE) >= MIN_RATIO {
        let hover = if candidate_hover != fill
            && ramp_meets_contrast(fill, candidate_hover, WHITE, MIN_RATIO)
        {
            candidate_hover
        } else {
            let darkened = mix_rgb(fill, BLACK, 0.10);
            if darkened != fill && ramp_meets_contrast(fill, darkened, WHITE, MIN_RATIO) {
                darkened
            } else {
                let lifted = mix_rgb(fill, WHITE, 0.14);
                if ramp_meets_contrast(fill, lifted, WHITE, MIN_RATIO) {
                    lifted
                } else {
                    fill
                }
            }
        };
        return (hover, WHITE);
    }

    let preferred_ink = if contrast_ratio(fill, DARK) >= MIN_RATIO {
        DARK
    } else {
        BLACK
    };
    if candidate_hover != fill {
        if ramp_meets_contrast(fill, candidate_hover, preferred_ink, MIN_RATIO) {
            return (candidate_hover, preferred_ink);
        }
        if preferred_ink != BLACK
            && ramp_meets_contrast(fill, candidate_hover, BLACK, MIN_RATIO)
        {
            return (candidate_hover, BLACK);
        }
    }
    let lifted = mix_rgb(fill, WHITE, 0.14);
    if lifted != fill && ramp_meets_contrast(fill, lifted, preferred_ink, MIN_RATIO) {
        return (lifted, preferred_ink);
    }
    let darkened = mix_rgb(fill, BLACK, 0.10);
    if darkened != fill && ramp_meets_contrast(fill, darkened, preferred_ink, MIN_RATIO) {
        return (darkened, preferred_ink);
    }
    (fill, preferred_ink)
}

fn custom_accent_palette(rgb: u32) -> AccentPalette {
    const DARK_CARD: u32 = Palette::defaults(true).card;
    const LIGHT_CARD: u32 = Palette::defaults(false).card;
    let base = rgb & 0x00ff_ffff;
    let luma = relative_luminance(base).sqrt();
    // Keep custom dark-theme accents luminous enough (>= 3:1 UI, >= 4.5:1 ink) over dark cards.
    let dark_lift = if luma < 0.44 {
        ((0.44 - luma) / (1.0 - luma).max(0.05)).clamp(0.18, 0.62)
    } else {
        0.12
    };
    let dark_accent = ensure_contrast(
        mix_rgb(base, 0xffffff, dark_lift),
        DARK_CARD,
        0xffffff,
        3.0,
    );
    let (dark_hover, dark_on_accent) =
        accent_hover_and_ink(dark_accent, mix_rgb(dark_accent, 0xffffff, 0.14));
    let dark_ink = ensure_contrast(
        mix_rgb(dark_accent, 0xffffff, 0.28),
        DARK_CARD,
        0xffffff,
        4.5,
    );

    // Keep custom light-theme accents grounded enough (>= 3:1 UI, >= 4.5:1 ink) over white cards.
    let light_darken = if luma > 0.36 {
        ((luma - 0.32) / luma.max(0.05)).clamp(0.14, 0.52)
    } else {
        0.08
    };
    let light_accent = ensure_contrast(
        mix_rgb(base, 0x000000, light_darken),
        LIGHT_CARD,
        0x000000,
        3.0,
    );
    let light_ink = ensure_contrast(
        mix_rgb(light_accent, 0x000000, 0.16),
        LIGHT_CARD,
        0x000000,
        4.5,
    );
    let (light_hover, light_on_accent) =
        accent_hover_and_ink(light_accent, mix_rgb(light_accent, base, 0.55));

    AccentPalette {
        base,
        dark_accent,
        dark_ink,
        dark_hover,
        dark_on_accent,
        light_accent,
        light_ink,
        light_hover,
        light_on_accent,
    }
}

fn system_accent_palette(
    base: u32,
    light1: u32,
    light2: u32,
    light3: u32,
    dark1: u32,
    dark2: u32,
) -> AccentPalette {
    const DARK_CARD: u32 = Palette::defaults(true).card;
    const LIGHT_CARD: u32 = Palette::defaults(false).card;
    let dark_accent = ensure_contrast(light2, DARK_CARD, 0xffffff, 3.0);
    let dark_ink = ensure_contrast(light3, DARK_CARD, 0xffffff, 4.5);
    let (dark_hover, dark_on_accent) = accent_hover_and_ink(dark_accent, light1);
    let light_accent = ensure_contrast(dark1, LIGHT_CARD, 0x000000, 3.0);
    let light_ink = ensure_contrast(dark2, LIGHT_CARD, 0x000000, 4.5);
    let (light_hover, light_on_accent) = accent_hover_and_ink(light_accent, base);
    AccentPalette {
        base,
        dark_accent,
        dark_ink,
        dark_hover,
        dark_on_accent,
        light_accent,
        light_ink,
        light_hover,
        light_on_accent,
    }
}

fn query_system_accent() -> Option<AccentPalette> {
    use windows::UI::ViewManagement::{UIColorType, UISettings};
    let settings = UISettings::new().ok()?;
    let color = |kind| -> Option<u32> {
        let c = settings.GetColorValue(kind).ok()?;
        Some((u32::from(c.R) << 16) | (u32::from(c.G) << 8) | u32::from(c.B))
    };
    let base = color(UIColorType::Accent)?;
    let light1 = color(UIColorType::AccentLight1).unwrap_or(base);
    let light2 = color(UIColorType::AccentLight2).unwrap_or(light1);
    let light3 = color(UIColorType::AccentLight3).unwrap_or(light2);
    let dark1 = color(UIColorType::AccentDark1).unwrap_or(base);
    let dark2 = color(UIColorType::AccentDark2).unwrap_or(dark1);
    Some(system_accent_palette(base, light1, light2, light3, dark1, dark2))
}

impl SystemAccentCache {
    fn refresh(&self, palette: Option<AccentPalette>) {
        if let Ok(mut guard) = self.palette.lock() {
            *guard = palette;
            self.version.fetch_add(1, Ordering::Release);
        }
    }

    fn get(
        &self,
        local: &Cell<Option<(u64, AccentPalette)>>,
        query: impl FnOnce() -> Option<AccentPalette>,
    ) -> Option<AccentPalette> {
        let version = self.version.load(Ordering::Acquire);
        if let Some((cached_version, palette)) = local.get()
            && cached_version == version
        {
            return Some(palette);
        }
        let mut guard = self.palette.lock().ok()?;
        if guard.is_none() {
            // Query Windows outside the lock. A concurrent refresh or successful
            // lookup takes precedence over this potentially stale result.
            drop(guard);
            let queried = query();
            guard = self.palette.lock().ok()?;
            if guard.is_none() && self.version.load(Ordering::Relaxed) == version {
                *guard = queried;
            }
        }
        // A transient failure must leave the next call free to retry.
        let palette = (*guard)?;
        local.set(Some((self.version.load(Ordering::Relaxed), palette)));
        Some(palette)
    }
}

/// Re-read the Windows system accent color after `WM_SETTINGCHANGE` / `WM_THEMECHANGED`.
pub fn refresh_system_accent() {
    SYSTEM_ACCENT.refresh(query_system_accent());
}

/// Active global accent policy (`System` follows Windows; `Custom` derives dark/light shades).
pub fn accent_color() -> luciddesk_core::AccentColor {
    let raw = ACCENT_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed);
    if raw == u32::MAX {
        luciddesk_core::AccentColor::System
    } else {
        luciddesk_core::AccentColor::Custom(raw & 0x00ff_ffff)
    }
}

pub fn set_accent_color(value: luciddesk_core::AccentColor) {
    let raw = match value {
        luciddesk_core::AccentColor::System => u32::MAX,
        luciddesk_core::AccentColor::Custom(rgb) => rgb & 0x00ff_ffff,
    };
    ACCENT_OVERRIDE.store(raw, std::sync::atomic::Ordering::Relaxed);
}

/// Current Windows system base accent RGB (falling back to Win11 default blue).
pub fn system_accent_rgb() -> u32 {
    system_accent().map_or(luciddesk_core::AccentColor::DEFAULT_CUSTOM, |a| a.base)
}

fn system_accent() -> Option<AccentPalette> {
    thread_local! {
        static LOCAL: Cell<Option<(u64, AccentPalette)>> = const { Cell::new(None) };
    }
    LOCAL.with(|local| SYSTEM_ACCENT.get(local, query_system_accent))
}

fn active_accent() -> Option<AccentPalette> {
    match accent_color() {
        luciddesk_core::AccentColor::System => system_accent(),
        luciddesk_core::AccentColor::Custom(rgb) => {
            // Palette lookup runs for every control. Recompute only on color changes.
            thread_local! {
                static CUSTOM: std::cell::Cell<Option<AccentPalette>> = const { std::cell::Cell::new(None) };
            }
            if let Some(palette) = CUSTOM.get().filter(|p| p.base == rgb) {
                return Some(palette);
            }
            let palette = custom_accent_palette(rgb);
            CUSTOM.set(Some(palette));
            Some(palette)
        }
    }
}

/// Colors are stored as 0xRRGGBB, independent of either renderer.
pub struct Palette {
    pub dark: bool,
    pub background: u32,
    pub page_background: u32,
    pub card: u32,
    pub card_border: u32,
    pub flyout: u32,
    pub ink: u32,
    pub muted: u32,
    pub disabled: u32,
    pub disabled_surface: u32,
    pub disabled_border: u32,
    pub border: u32,
    pub hover_border: u32,
    pub accent: u32,
    pub accent_ink: u32,
    pub selection: u32,
    pub on_accent: u32,
    pub button: u32,
    pub button_hover: u32,
    pub primary_hover: u32,
    pub scroll_thumb: u32,
    pub success: u32,
    pub danger: u32,
    pub info: u32,
    pub toggle_off_border: u32,
    pub toggle_off_border_hover: u32,
    pub toggle_off_thumb: u32,
    pub segment_active: u32,
    pub slider_thumb: u32,
}

impl Palette {
    /// Static Win11 baseline palette used as fallback when system accent lookup is unavailable.
    pub const fn defaults(dark: bool) -> Self {
        if dark {
            Self {
                dark: true,
                background: 0x202020,
                page_background: 0x242424,
                card: 0x2c2c2c,
                card_border: 0x373737,
                flyout: 0x2c2c2c,
                ink: 0xf7f7f7,
                muted: 0xbababa,
                disabled: 0x808080,
                disabled_surface: 0x2e2e2e,
                disabled_border: 0x404040,
                border: 0x4a4a4a,
                hover_border: 0x606060,
                accent: 0x4fb3f6,
                accent_ink: 0x7ccbff,
                selection: 0x343434,
                on_accent: 0x0b141c,
                button: 0x363636,
                button_hover: 0x3f3f3f,
                primary_hover: 0x62bdf8,
                scroll_thumb: 0x9c9c9c,
                success: 0x6ccb5f,
                danger: 0xf4868e,
                info: 0x7ccbff,
                toggle_off_border: 0x8c8c8c,
                toggle_off_border_hover: 0xb2b2b2,
                toggle_off_thumb: 0xcacaca,
                segment_active: 0x3e3e3e,
                slider_thumb: 0x454545,
            }
        } else {
            Self {
                dark: false,
                background: 0xf2f2f2,
                page_background: 0xf7f7f7,
                card: 0xffffff,
                card_border: 0xe4e4e4,
                flyout: 0xfcfcfc,
                ink: 0x1a1a1a,
                // Keep secondary labels legible on both tinted glass and white
                // cards, with a distinct quieter tone for unavailable actions.
                muted: 0x43_43_43,
                disabled: 0x6e_6e_6e,
                disabled_surface: 0xf3f3f3,
                disabled_border: 0xe2e2e2,
                border: 0xd4d4d4,
                hover_border: 0xb8b8b8,
                accent: 0x005fb8,
                accent_ink: 0x004c99,
                selection: 0xeaeaea,
                on_accent: 0xffffff,
                button: 0xfcfcfc,
                button_hover: 0xf5f5f5,
                primary_hover: 0x146bc0,
                scroll_thumb: 0x888888,
                success: 0x0f7b0f,
                danger: 0xc42b1c,
                info: 0x005fb8,
                toggle_off_border: 0x7e7e7e,
                toggle_off_border_hover: 0x5c5c5c,
                toggle_off_thumb: 0x5e5e5e,
                segment_active: 0xffffff,
                slider_thumb: 0xffffff,
            }
        }
    }

    pub fn for_theme(dark: bool) -> Self {
        let mut palette = Self::defaults(dark);
        if let Some(sys) = active_accent() {
            if dark {
                palette.accent = sys.dark_accent;
                palette.accent_ink = sys.dark_ink;
                palette.primary_hover = sys.dark_hover;
                palette.on_accent = sys.dark_on_accent;
                palette.info = sys.dark_ink;
            } else {
                palette.accent = sys.light_accent;
                palette.accent_ink = sys.light_ink;
                palette.primary_hover = sys.light_hover;
                palette.on_accent = sys.light_on_accent;
                palette.info = sys.light_accent;
            }
        }
        palette
    }

    /// Ensure text, accent and semantic tokens maintain WCAG contrast against a
    /// custom solid surface (`0xRRGGBB`), leaving non-clashing tokens untouched.
    pub fn with_background(mut self, background: u32) -> Self {
        let background = background & 0x00ff_ffff;
        let toward = if contrast_ratio(background, 0xffffff) >= contrast_ratio(background, 0x000000) {
            0xffffff
        } else {
            0x000000
        };
        let adapted_accent = ensure_contrast(self.accent, background, toward, 3.0);
        if adapted_accent != self.accent {
            self.accent = adapted_accent;
            let (hover, on_accent) = accent_hover_and_ink(adapted_accent, self.primary_hover);
            self.primary_hover = hover;
            self.on_accent = on_accent;
        }
        self.ink = ensure_contrast(self.ink, background, toward, 4.5);
        self.muted = ensure_contrast(self.muted, background, toward, 4.5);
        self.disabled = ensure_contrast(self.disabled, background, toward, 3.0);
        self.scroll_thumb = ensure_contrast(self.scroll_thumb, background, toward, 3.0);
        self.accent_ink = ensure_contrast(self.accent_ink, background, toward, 4.5);
        self.info = ensure_contrast(self.info, background, toward, 4.5);
        self.success = ensure_contrast(self.success, background, toward, 4.5);
        self.danger = ensure_contrast(self.danger, background, toward, 4.5);
        self
    }

    pub const fn unpack_rgb(rgb: u32) -> [f32; 3] {
        [
            ((rgb >> 16) & 255) as f32 / 255.0,
            ((rgb >> 8) & 255) as f32 / 255.0,
            (rgb & 255) as f32 / 255.0,
        ]
    }

    pub const fn rgba(rgb: u32, alpha: f32) -> [f32; 4] {
        let [r, g, b] = Self::unpack_rgb(rgb);
        [r, g, b, alpha]
    }

    pub fn neutral(&self, alpha: f32) -> [f32; 4] {
        let channel = if self.dark { 1.0 } else { 0.0 };
        [channel, channel, channel, alpha]
    }

    pub fn divider(&self) -> [f32; 4] {
        self.neutral(if self.dark { 0.072 } else { 0.065 })
    }

    pub fn page_border(&self) -> [f32; 4] {
        self.neutral(if self.dark { 0.065 } else { 0.075 })
    }

    pub fn specimen_fill(&self) -> [f32; 4] {
        self.neutral(if self.dark { 0.036 } else { 0.032 })
    }

    pub fn card_border_rgba(&self, native: bool) -> [f32; 4] {
        if native {
            self.neutral(if self.dark { 0.068 } else { 0.075 })
        } else {
            Self::rgba(self.card_border, 1.0)
        }
    }

    pub fn flyout_hover(&self, progress: f32) -> [f32; 4] {
        self.neutral((if self.dark { 0.075 } else { 0.045 }) * progress.clamp(0.0, 1.0))
    }

    pub fn subtle_hover(&self, progress: f32) -> [f32; 4] {
        self.neutral((if self.dark { 0.05 } else { 0.032 }) * progress.clamp(0.0, 1.0))
    }

    pub fn elevation_gradient(
        &self,
        kind: ElevationKind,
        hover: f32,
        press: f32,
    ) -> ElevationGradient {
        let hover = hover.clamp(0.0, 1.0);
        let press = press.clamp(0.0, 1.0);
        let relief = (1.0 - press).clamp(0.0, 1.0);
        match kind {
            ElevationKind::Accent if self.dark => ElevationGradient {
                top: [1.0, 1.0, 1.0, 0.10 * relief + 0.04 * press],
                mid: [1.0, 1.0, 1.0, 0.06 * relief + 0.04 * press],
                bottom: [0.0, 0.0, 0.0, 0.18 * relief],
                stop: 0.86,
            },
            ElevationKind::Accent => {
                let top = [1.0, 1.0, 1.0, 0.08 * relief];
                ElevationGradient {
                    top,
                    mid: top,
                    bottom: [0.0, 0.0, 0.0, 0.36 * relief + 0.08 * press],
                    stop: 0.86,
                }
            }
            ElevationKind::TextField => {
                let side = self.neutral(if self.dark { 0.08 } else { 0.06 });
                let bottom = self.neutral(if self.dark { 0.44 } else { 0.40 });
                ElevationGradient {
                    top: side,
                    mid: side,
                    bottom,
                    stop: 0.90,
                }
            }
            ElevationKind::Control if self.dark => {
                let rest = 0.082 + 0.028 * hover * relief;
                let highlight = rest + 0.040 * relief;
                let side = [1.0, 1.0, 1.0, rest];
                ElevationGradient {
                    top: [1.0, 1.0, 1.0, highlight],
                    mid: side,
                    bottom: side,
                    stop: 0.16,
                }
            }
            ElevationKind::Control => {
                let rest = 0.088 + 0.028 * hover * relief;
                let shadow = rest + 0.105 * relief;
                let side = [0.0, 0.0, 0.0, rest];
                ElevationGradient {
                    top: side,
                    mid: side,
                    bottom: [0.0, 0.0, 0.0, shadow],
                    stop: 0.84,
                }
            }
        }
    }
}

pub const fn colorref(rgb: u32) -> u32 {
    ((rgb & 0xff) << 16) | (rgb & 0xff00) | (rgb >> 16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use luciddesk_core::AccentColor;

    #[test]
    fn light_text_roles_remain_distinct_on_cards_and_on_glass_over_black() {
        let palette = Palette::defaults(false);
        let veil = crate::composition::materials::window_glass_veil(false);
        let channel = |v: u8| (u32::from(v) * u32::from(veil.A) + 127) / 255;
        let glass = channel(veil.R) << 16 | channel(veil.G) << 8 | channel(veil.B);
        for bg in [glass, palette.page_background, palette.card, palette.flyout] {
            let primary = contrast_ratio(palette.ink, bg);
            let secondary = contrast_ratio(palette.muted, bg);
            let disabled = contrast_ratio(palette.disabled, bg);
            assert!(primary > secondary && secondary > disabled);
            assert!(secondary >= 4.5 && disabled >= 3.0, "background #{bg:06x}");
        }
    }

    struct RestoreAccent(AccentColor);
    impl Drop for RestoreAccent {
        fn drop(&mut self) {
            set_accent_color(self.0);
        }
    }

    #[test]
    fn system_accent_retries_failures_and_respects_refresh_during_query() {
        let cache = SystemAccentCache::default();
        let local = Cell::new(None);
        let blue = custom_accent_palette(0x0078d4);
        let orange = custom_accent_palette(0xd87a00);
        assert!(cache.get(&local, || None).is_none());
        assert_eq!(cache.get(&local, || Some(blue)).unwrap().base, blue.base);
        assert_eq!(cache.get(&local, || panic!("cache miss")).unwrap().base, blue.base);

        cache.refresh(None);
        let current = cache.get(&local, || {
            cache.refresh(Some(orange));
            Some(blue)
        });
        assert_eq!(current.unwrap().base, orange.base);
        let other = Cell::new(None);
        assert_eq!(cache.get(&other, || panic!("cache miss")).unwrap().base, orange.base);
    }

    #[test]
    fn custom_accent_keeps_text_legible_across_hover_in_both_themes() {
        let dark_card = Palette::defaults(true).card;
        let light_card = Palette::defaults(false).card;
        for rgb in [0x00ffff, 0x00ff00, 0xffff00, 0xff00ff, 0x0078d4, 0xd87a00, 0, 0xffffff] {
            let p = custom_accent_palette(rgb);
            assert!(
                contrast_ratio(p.dark_accent, dark_card) >= 3.0,
                "dark accent #{rgb:06X} UI contrast"
            );
            assert!(
                contrast_ratio(p.dark_ink, dark_card) >= 4.5,
                "dark ink #{rgb:06X} text contrast"
            );
            assert!(
                contrast_ratio(p.light_accent, light_card) >= 3.0,
                "light accent #{rgb:06X} UI contrast"
            );
            assert!(
                contrast_ratio(p.light_ink, light_card) >= 4.5,
                "light ink #{rgb:06X} text contrast"
            );
            assert!(
                contrast_ratio(rgb, swatch_checkmark_color(rgb)) >= 4.5,
                "swatch checkmark #{rgb:06X} contrast"
            );
            for (fill, hover, ink) in [
                (p.light_accent, p.light_hover, p.light_on_accent),
                (p.dark_accent, p.dark_hover, p.dark_on_accent),
            ] {
                assert_ne!(fill, hover, "accent #{rgb:06X} must keep visible hover feedback");
                for step in 0..=10 {
                    let ratio = contrast_ratio(mix_rgb(fill, hover, step as f32 / 10.0), ink);
                    assert!(ratio >= 4.5, "accent #{rgb:06X}, step {step}, ratio {ratio}");
                }
            }
        }
    }

    #[test]
    fn srgb_lut_matches_exact_wcag_transfer_function() {
        let exact = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        for i in 0..=255u32 {
            let v = i as f32 / 255.0;
            assert!((srgb_channel_to_linear(v) - exact(v)).abs() < 1e-6);
        }
        for i in 0..=1000u32 {
            let v = i as f32 / 1000.0;
            assert!(
                (srgb_channel_to_linear(v) - exact(v)).abs() < 2e-5,
                "interpolated LUT error too large at {v}"
            );
        }
    }

    #[test]
    fn system_accent_keeps_text_legible_across_darkening_and_brightening_hover() {
        // Representative Windows UISettings accent ramps, including bright greens,
        // oranges, cyans, and border-luminance blues where Light2 -> Light1 darkens
        // in dark mode and Dark1 -> Base brightens in light mode.
        let ramps = [
            // (base, light1, light2, light3, dark1, dark2)
            (0x0078d4, 0x2b88d8, 0x71afe5, 0xc7e0f4, 0x005a9e, 0x004578),
            (0x107c10, 0x2b9e2b, 0x6ccb5f, 0x9fd89f, 0x0b5a0b, 0x074007),
            (0xf7630c, 0xff8c00, 0xffb900, 0xffe499, 0xca5010, 0x8e380b),
            (0x00b7c3, 0x2dd4df, 0x7ee9f0, 0xc4f6f9, 0x008b94, 0x00646b),
            (0x881798, 0xb146c2, 0xd88ce3, 0xf2ccf8, 0x6b1078, 0x4f0b59),
        ];
        for (base, l1, l2, l3, d1, d2) in ramps {
            let p = system_accent_palette(base, l1, l2, l3, d1, d2);
            for (fill, hover, ink) in [
                (p.light_accent, p.light_hover, p.light_on_accent),
                (p.dark_accent, p.dark_hover, p.dark_on_accent),
            ] {
                assert_ne!(fill, hover, "system accent #{base:06X} must keep visible hover feedback");
                for step in 0..=10 {
                    let ratio = contrast_ratio(mix_rgb(fill, hover, step as f32 / 10.0), ink);
                    assert!(ratio >= 4.5, "system accent #{base:06X}, step {step}, ratio {ratio}");
                }
            }
        }
    }

    #[test]
    fn custom_accent_color_derives_dark_and_light_palettes_with_contrast() {
        let _restore = RestoreAccent(accent_color());

        set_accent_color(AccentColor::Custom(0xE3008C));
        assert_eq!(accent_color(), AccentColor::Custom(0xE3008C));
        let dark = Palette::for_theme(true);
        let light = Palette::for_theme(false);
        assert_ne!(dark.accent, light.accent);
        assert!(relative_luminance(dark.accent) > relative_luminance(light.accent));
        assert_eq!(dark.info, dark.accent_ink);
        assert_eq!(light.info, light.accent);

        // Bright yellow custom accent should use dark ink on accent surfaces.
        set_accent_color(AccentColor::Custom(0xF7D748));
        let bright_dark = Palette::for_theme(true);
        assert_eq!(bright_dark.on_accent, 0x0b141c);

        // Deep navy custom accent should use light ink on light-theme accent surfaces.
        set_accent_color(AccentColor::Custom(0x102060));
        let deep_light = Palette::for_theme(false);
        assert_eq!(deep_light.on_accent, 0xffffff);

        set_accent_color(AccentColor::System);
        assert_eq!(accent_color(), AccentColor::System);
    }

    #[test]
    fn with_background_resolves_custom_solid_accent_clashes() {
        let _restore = RestoreAccent(accent_color());
        set_accent_color(AccentColor::Custom(0x0078D4));
        for (dark, solid_bg) in [
            (true, 0x0078D4),
            (false, 0x0078D4),
            (true, 0x102060),
            (false, 0xFFE066),
            (true, 0x882222),
            (false, 0xC42B1C),
            (false, 0x777777),
            (true, 0x727272),
        ] {
            let adapted = Palette::for_theme(dark).with_background(solid_bg);
            assert!(
                contrast_ratio(adapted.accent, solid_bg) >= 3.0,
                "accent clash on #{solid_bg:06X} (dark={dark})"
            );
            assert!(
                contrast_ratio(adapted.ink, solid_bg) >= 4.5,
                "ink clash on #{solid_bg:06X} (dark={dark})"
            );
            assert!(
                contrast_ratio(adapted.muted, solid_bg) >= 4.5,
                "muted clash on #{solid_bg:06X} (dark={dark})"
            );
            assert!(
                contrast_ratio(adapted.disabled, solid_bg) >= 3.0,
                "disabled clash on #{solid_bg:06X} (dark={dark})"
            );
            assert!(
                contrast_ratio(adapted.scroll_thumb, solid_bg) >= 3.0,
                "scroll_thumb clash on #{solid_bg:06X} (dark={dark})"
            );
            assert!(
                contrast_ratio(adapted.success, solid_bg) >= 4.5,
                "success clash on #{solid_bg:06X} (dark={dark})"
            );
            assert!(
                contrast_ratio(adapted.accent_ink, solid_bg) >= 4.5,
                "accent_ink clash on #{solid_bg:06X} (dark={dark})"
            );
            assert!(
                contrast_ratio(adapted.info, solid_bg) >= 4.5,
                "info clash on #{solid_bg:06X} (dark={dark})"
            );
            assert!(
                contrast_ratio(adapted.danger, solid_bg) >= 4.5,
                "danger clash on #{solid_bg:06X} (dark={dark})"
            );
            assert!(
                contrast_ratio(adapted.accent, adapted.on_accent) >= 4.5,
                "on_accent legibility after adaptation on #{solid_bg:06X} (dark={dark})"
            );
        }
        // Standard dark/light card surfaces already satisfy WCAG and remain unchanged.
        for dark in [true, false] {
            let base = Palette::for_theme(dark);
            let same = Palette::for_theme(dark).with_background(base.card);
            assert_eq!(same.accent, base.accent);
            assert_eq!(same.accent_ink, base.accent_ink);
            assert_eq!(same.danger, base.danger);
        }
    }
}
