//! Appearance value conversion, validation and saved style lookup.
use super::*;

/// A view of the two saved preferences. Never infer a preset from today's
/// resolved colors: the system palette and wallpaper can change independently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ThemePreset {
    Unified(PanelTheme),
    WallpaperPanels,
    Custom,
}

impl ThemePreset {
    pub(super) fn current(app: PanelTheme, panel: Option<PanelTheme>) -> Self {
        match panel {
            None => Self::Unified(app),
            Some(mode) if mode == app => Self::Unified(app),
            Some(PanelTheme::Wallpaper) if app == PanelTheme::System => Self::WallpaperPanels,
            Some(_) => Self::Custom,
        }
    }

    pub(super) fn select(
        self, state: &Rc<RefCell<PaneApp>>, selected: PanelId, editing: &mut bool,
    ) -> Result<(), String> {
        let current = {
            let app = state.borrow();
            Self::current(app.workspace.appearance_or_default().0, app.workspace.panel_theme_override())
        };
        // Opening the editor or reselecting an equivalent preset must not
        // silently drop an explicit panel override.
        if self != current {
            let event = match self {
                Self::Unified(theme) => Some(Event::SetThemes(theme, None)),
                Self::WallpaperPanels => Some(Event::SetThemes(PanelTheme::System, Some(PanelTheme::Wallpaper))),
                Self::Custom => None,
            };
            if let Some(event) = event {
                handle(state, selected, event)?;
            }
        }
        *editing = self == Self::Custom;
        Ok(())
    }
}

pub(super) fn grid_range() -> (f32, f32) {
    luciddesk_core::PaneOptions::GRID_SCALE_RANGE
}

pub(super) fn grid_slider_position(value: f32) -> f32 {
    let (min, max) = grid_range();
    let value = value.clamp(min, max);
    if value <= 100.0 {
        0.5 * (value - min) / (100.0 - min)
    } else {
        0.5 + 0.5 * (value - 100.0) / (max - 100.0)
    }
}

pub(super) fn grid_slider_value(position: f32) -> f32 {
    let (min, max) = grid_range();
    let position = position.clamp(0.0, 1.0);
    if position <= 0.5 {
        (min + position * 2.0 * (100.0 - min)).round()
    } else {
        (100.0 + (position - 0.5) * 2.0 * (max - 100.0)).round()
    }
}

pub(super) fn radius_from_pointer(bounds: Rect, x: f32) -> f32 {
    let progress = controls::slider_fraction(bounds, x);
    progress * luciddesk_core::PaneOptions::MAX_CORNER_RADIUS
}

pub(super) fn solid_style(store: &luciddesk_storage::WorkspaceStore, dark: bool) -> Backdrop {
    if let Ok(Some(value)) = store.preference("solid_style") {
        if let Some((color, opacity)) = value.split_once('|') {
            if let (Ok(color), Ok(opacity)) = (color.parse::<u32>(), opacity.parse::<f32>()) {
                if color <= 0xffffff && (0.0..=1.0).contains(&opacity) {
                    return Backdrop::Solid { color, opacity };
                }
            }
        }
    }
    Backdrop::solid_default(dark)
}

pub(super) fn edit_style_char(text: &mut String, key: usize) {
    if key == 8 {
        text.pop();
    } else if let Some(c) = char::from_u32(key as u32)
        && (c.is_ascii_hexdigit() || c == '#' || c == '%') && text.len() < 8
    {
        text.push(c);
    }
}

pub(super) fn show_style_input(scene: &mut Scene, percentage: bool, text: &str) {
    for control in &mut scene.controls {
        if matches!(control.action, Action::StyleInput(p) if p == percentage) {
            control.label = format!("{text}|");
        }
    }
}

pub(super) fn edited_solid(backdrop: Backdrop, percentage: bool, text: &str) -> Option<Backdrop> {
    let Backdrop::Solid {
        mut color,
        mut opacity,
    } = backdrop
    else {
        return None;
    };
    if percentage {
        let value = text.trim().trim_end_matches('%').parse::<u8>().ok()?;
        if value > 100 {
            return None;
        }
        opacity = f32::from(value) / 100.0;
    } else {
        let text = text.trim().trim_prefix('#');
        if text.len() != 6 || !text.is_ascii() {
            return None;
        }
        color = u32::from_str_radix(text, 16).ok()?;
    }
    Some(Backdrop::Solid { color, opacity })
}

pub(super) fn settings_backdrop(backdrop: Backdrop, dark: bool) -> Backdrop {
    backdrop.kind().window_backdrop(dark)
}

pub(super) fn supports_mica() -> bool {
    let version = windows_version::OsVersion::current();
    version.major > 10 || (version.major == 10 && version.build >= 22000)
}

pub(super) fn visible_material(backdrop: Backdrop, mica_supported: bool) -> Backdrop {
    if !mica_supported && matches!(backdrop.base(), Backdrop::Mica | Backdrop::MicaAlt) {
        Backdrop::Acrylic.with_strength(backdrop.strength().unwrap_or(50))
    } else {
        backdrop
    }
}

pub(super) fn material_style(
    store: &luciddesk_storage::WorkspaceStore,
    backdrop: Backdrop,
) -> Backdrop {
    backdrop
        .strength_key()
        .and_then(|key| store.preference(key).ok().flatten())
        .and_then(|value| value.parse::<u8>().ok())
        .filter(|value| *value <= 100)
        .map_or(backdrop, |value| backdrop.with_strength(value))
}

pub(super) fn color_channel(color: u32, channel: u8, value: u8) -> u32 {
    let shift = (2 - u32::from(channel.min(2))) * 8;
    (color & !(255 << shift)) | (u32::from(value) << shift)
}
