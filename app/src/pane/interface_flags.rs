//! Process-wide display preferences, persisted before their cached value changes.
use luciddesk_core::PanelTabStyle;
use luciddesk_storage::WorkspaceStore;
use luciddesk_ui::control_style::accent_color;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) static TITLE_EMOJI: Flag = Flag::new("pane_title_emoji_color", true);
pub(super) static SHORTCUT_ARROWS: Flag = Flag::new("pane_shortcut_arrows", false);
static PANE_TITLE_BOLD: Flag = Flag::new("pane_title_bold", true);
static FOLDER_TITLE_BOLD: Flag = Flag::new("folder_title_bold", true);
pub(super) static FOLDER_TITLE_ICON_COLOR: Flag = Flag::new("folder_title_icon_color", false);
pub(super) static COMPACT_MENU: LazyLock<Flag> =
    LazyLock::new(|| Flag::new("pane_compact_menu", compact_menu_default()));
pub(super) fn compact_menu_default() -> bool {
    !luciddesk_window::composition::windows_before_11()
}
pub(super) static LIVE_REFRACTION: Flag = Flag::new("pane_live_refraction", true);
pub(super) fn refract_wallpaper() -> bool {
    LIVE_REFRACTION.get() || WALLPAPER_REFRACTION.get()
}
pub(super) static WALLPAPER_REFRACTION: Flag = Flag::new("pane_wallpaper_refraction", true);
// Keep the existing key so backups load without a rewrite. The former
// "true" meant bounded following, never an opt-in to immersive rendering.
pub(super) const MENU_APPEARANCE_KEY: &str = "pane_menu_follows_strength";
static IMMERSIVE_MENU: AtomicBool = AtomicBool::new(false);

pub(super) fn immersive_menu() -> bool {
    IMMERSIVE_MENU.load(Ordering::Relaxed)
}

pub(super) fn read_immersive_menu(store: &WorkspaceStore) -> Result<bool, String> {
    let value = store.preference(MENU_APPEARANCE_KEY).map_err(|e| e.to_string())?;
    Ok(value.as_deref() == Some("immersive"))
}

pub(super) fn stored_menu_appearance(enabled: bool) -> &'static str {
    if enabled { "immersive" } else { "false" }
}

pub(super) fn save_immersive_menu(store: &WorkspaceStore, enabled: bool) -> Result<(), String> {
    store.save_preference(MENU_APPEARANCE_KEY, stored_menu_appearance(enabled))
        .map_err(|e| e.to_string())?;
    IMMERSIVE_MENU.store(enabled, Ordering::Relaxed);
    Ok(())
}
// Shared by all panels that inherit the corresponding icon setting.
pub(super) static ICON_ONLY: Flag = Flag::new("pane_icon_only", false);
pub(super) static TAB_LEFT_ALIGNED: Flag = Flag::new("pane_tab_left_aligned", false);
pub(super) static TAB_UNDERLINE_ACCENT: Flag = Flag::new("pane_tab_underline_accent", false);
static TAB_STYLE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(PanelTabStyle::Tab as u8);
pub(super) static HEADER_DIVIDER: Flag = Flag::new("pane_header_divider", true);

pub(super) fn tab_style() -> PanelTabStyle {
    if TAB_STYLE.load(Ordering::Relaxed) == PanelTabStyle::Button as u8 {
        PanelTabStyle::Button
    } else {
        PanelTabStyle::Tab
    }
}
pub(super) fn panel_tab_style(value: Option<PanelTabStyle>) -> PanelTabStyle {
    value.unwrap_or_else(tab_style)
}
pub(super) fn read_tab_style(store: &WorkspaceStore) -> Result<PanelTabStyle, String> {
    Ok(store.preference("pane_tab_style").map_err(|e| e.to_string())?
        .as_deref().and_then(PanelTabStyle::parse).unwrap_or(PanelTabStyle::Tab))
}
fn load_tab_style(store: &WorkspaceStore) -> Result<(), String> {
    TAB_STYLE.store(read_tab_style(store)? as u8, Ordering::Relaxed);
    Ok(())
}
pub(super) fn save_tab_style(store: &WorkspaceStore, value: PanelTabStyle) -> Result<(), String> {
    store.save_preference("pane_tab_style", value.name()).map_err(|e| e.to_string())?;
    TAB_STYLE.store(value as u8, Ordering::Relaxed);
    Ok(())
}

pub(super) static PANEL_SHADOW: Flag = Flag::new("pane_shadow", false);
pub(super) static AUTO_HIDE_HOVER: Flag = Flag::new("pane_auto_hide_hover", true);
pub(super) fn panel_auto_hide_hover(value: Option<bool>) -> bool {
    value.unwrap_or_else(|| AUTO_HIDE_HOVER.get())
}

pub(super) fn title_bold(folder: bool) -> &'static Flag {
    if folder { &FOLDER_TITLE_BOLD } else { &PANE_TITLE_BOLD }
}

static LAST_CUSTOM_ACCENT: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(u32::MAX);

pub(super) fn last_custom_accent() -> u32 {
    if let luciddesk_core::AccentColor::Custom(rgb) = accent_color() {
        return rgb;
    }
    let stored = LAST_CUSTOM_ACCENT.load(Ordering::Relaxed);
    if stored != u32::MAX {
        return stored;
    }
    luciddesk_ui::control_style::system_accent_rgb()
}

pub(super) fn read_accent_color(store: &WorkspaceStore) -> Result<luciddesk_core::AccentColor, String> {
    Ok(store
        .preference("accent_color")
        .map_err(|e| e.to_string())?
        .as_deref()
        .and_then(luciddesk_core::AccentColor::parse)
        .unwrap_or_default())
}

pub(in crate::pane) fn load_accent_color(store: &WorkspaceStore) -> Result<(), String> {
    let value = read_accent_color(store)?;
    if let luciddesk_core::AccentColor::Custom(rgb) = value {
        LAST_CUSTOM_ACCENT.store(rgb & 0x00ff_ffff, Ordering::Relaxed);
    }
    luciddesk_ui::control_style::set_accent_color(value);
    Ok(())
}

pub(super) fn preview_accent_color(value: luciddesk_core::AccentColor) {
    if let luciddesk_core::AccentColor::Custom(rgb) = value {
        LAST_CUSTOM_ACCENT.store(rgb & 0x00ff_ffff, Ordering::Relaxed);
    }
    luciddesk_ui::control_style::set_accent_color(value);
}

pub(super) fn save_accent_color(
    store: &WorkspaceStore,
    value: luciddesk_core::AccentColor,
) -> Result<(), String> {
    store
        .save_preference("accent_color", &value.encode())
        .map_err(|e| e.to_string())?;
    preview_accent_color(value);
    Ok(())
}

pub(super) fn load(store: &WorkspaceStore) -> Result<(), String> {
    HEADER_DIVIDER.load(store)?;
    TAB_LEFT_ALIGNED.load(store)?;
    TAB_UNDERLINE_ACCENT.load(store)?;
    load_tab_style(store)?;
    PANE_TITLE_BOLD.load(store)?;
    FOLDER_TITLE_BOLD.load(store)?;
    ICON_ONLY.load(store)?;
    load_icon_size(store)?;
    PANEL_SHADOW.load(store)?;
    AUTO_HIDE_HOVER.load(store)?;
    load_system_corners(store)?;
    load_accent_color(store)?;
    super::snap::load_gap(store)?;
    COMPACT_MENU.load(store)?;
    IMMERSIVE_MENU.store(read_immersive_menu(store)?, Ordering::Relaxed);
    WALLPAPER_REFRACTION.load(store)?;
    LIVE_REFRACTION.load(store)?;
    TITLE_EMOJI.load(store)?;
    SHORTCUT_ARROWS.load(store)?;
    FOLDER_TITLE_ICON_COLOR.load(store)
}

pub(super) use luciddesk_core::IconSize;
static ICON_SIZE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);
pub(super) fn icon_size() -> IconSize {
    match ICON_SIZE.load(Ordering::Relaxed) { 0 => IconSize::Small, 1 => IconSize::Medium, _ => IconSize::Large }
}
pub(super) fn read_icon_size(store: &WorkspaceStore) -> Result<IconSize, String> {
    Ok(store.preference("pane_icon_size").map_err(|e| e.to_string())?
        .as_deref().and_then(IconSize::parse).unwrap_or(IconSize::Large))
}
pub(super) fn load_icon_size(store: &WorkspaceStore) -> Result<(), String> {
    ICON_SIZE.store(read_icon_size(store)? as u8, Ordering::Relaxed);
    Ok(())
}
pub(super) fn save_icon_size(store: &WorkspaceStore, value: IconSize) -> Result<(), String> {
    store.save_preference("pane_icon_size", value.name()).map_err(|e| e.to_string())?;
    ICON_SIZE.store(value as u8, Ordering::Relaxed);
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum SystemCorners { Square, Round, Small }
impl SystemCorners {
    pub fn name(self) -> &'static str {
        match self { Self::Square => "square", Self::Round => "round", Self::Small => "small" }
    }
    pub fn parse(value: &str) -> Option<Self> {
        match value { "square" => Some(Self::Square), "round" => Some(Self::Round), "small" => Some(Self::Small), _ => None }
    }
}
static SYSTEM_CORNERS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);
pub(super) fn system_corners() -> SystemCorners {
    match SYSTEM_CORNERS.load(Ordering::Relaxed) { 0 => SystemCorners::Square, 2 => SystemCorners::Small, _ => SystemCorners::Round }
}
pub(super) fn read_system_corners(store: &WorkspaceStore) -> Result<SystemCorners, String> {
    Ok(store
        .preference("pane_system_corners")
        .map_err(|e| e.to_string())?
        .as_deref()
        .and_then(SystemCorners::parse)
        .unwrap_or(SystemCorners::Round))
}
pub(super) fn load_system_corners(store: &WorkspaceStore) -> Result<(), String> {
    SYSTEM_CORNERS.store(read_system_corners(store)? as u8, Ordering::Relaxed);
    Ok(())
}
pub(super) fn save_system_corners(store: &WorkspaceStore, value: SystemCorners) -> Result<(), String> {
    store.save_preference("pane_system_corners", value.name()).map_err(|e| e.to_string())?;
    SYSTEM_CORNERS.store(value as u8, Ordering::Relaxed);
    Ok(())
}

/// All cached display preferences read by settings pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DisplayPreferences {
    title_emoji: bool,
    pane_title_bold: bool,
    folder_title_bold: bool,
    folder_title_icon_color: bool,
    shortcut_arrows: bool,
    compact_menu: bool,
    immersive_menu: bool,
    header_divider: bool,
    tab_left_aligned: bool,
    tab_underline_accent: bool,
    tab_style: PanelTabStyle,
    panel_shadow: bool,
    icon_only: bool,
    icon_size: IconSize,
    system_corners: SystemCorners,
    accent_color: luciddesk_core::AccentColor,
}
pub(super) fn display_preferences() -> DisplayPreferences {
    DisplayPreferences {
        title_emoji: TITLE_EMOJI.get(),
        pane_title_bold: PANE_TITLE_BOLD.get(),
        folder_title_bold: FOLDER_TITLE_BOLD.get(),
        folder_title_icon_color: FOLDER_TITLE_ICON_COLOR.get(),
        shortcut_arrows: SHORTCUT_ARROWS.get(),
        compact_menu: COMPACT_MENU.get(),
        immersive_menu: immersive_menu(),
        header_divider: HEADER_DIVIDER.get(),
        tab_left_aligned: TAB_LEFT_ALIGNED.get(),
        tab_underline_accent: TAB_UNDERLINE_ACCENT.get(),
        tab_style: tab_style(),
        panel_shadow: PANEL_SHADOW.get(),
        icon_only: ICON_ONLY.get(),
        icon_size: icon_size(),
        system_corners: system_corners(),
        accent_color: accent_color(),
    }
}

// Windows 10 lacks DWM corner preferences and border colors; keep custom
// rendering active at runtime without rewriting a portable Windows 11 profile.
pub(super) fn effective_panel_shadow() -> bool {
    !luciddesk_window::composition::windows_before_11() && PANEL_SHADOW.get()
}

// In shadow mode DWM clips the whole HWND; fill rectangular content underneath
// so a saved custom radius cannot leave holes inside the system's rounded edge.
pub(super) fn pane_corner_radius(custom: f32) -> f32 {
    if effective_panel_shadow() { 0.0 } else { custom }
}

/// Visual outer corner radius of a desktop panel in DIPs, including the active
/// Windows 11 system shadow rounding when `pane_corner_radius` fills square.
pub(super) fn effective_panel_radius(custom: f32) -> f32 {
    if effective_panel_shadow() {
        match system_corners() {
            SystemCorners::Round => 8.0,
            SystemCorners::Small => 4.0,
            SystemCorners::Square => 0.0,
        }
    } else {
        custom.clamp(0.0, luciddesk_core::PaneOptions::MAX_CORNER_RADIUS)
    }
}

pub(super) struct Flag { key: &'static str, default: bool, value: AtomicBool }
impl Flag {
    const fn new(key: &'static str, default: bool) -> Self { Self { key, default, value: AtomicBool::new(default) } }
    pub fn get(&self) -> bool { self.value.load(Ordering::Relaxed) }
    pub fn resolve(&self, local: Option<bool>) -> bool { local.unwrap_or_else(|| self.get()) }
    pub fn load(&self, store: &WorkspaceStore) -> Result<(), String> {
        let value = store.preference(self.key).map_err(|e| e.to_string())?;
        self.value.store(value.as_deref().map_or(self.default, |value| value != "false"), Ordering::Relaxed);
        Ok(())
    }
    pub fn save(&self, store: &WorkspaceStore, value: bool) -> Result<(), String> {
        store.save_preference(self.key, if value { "true" } else { "false" }).map_err(|e| e.to_string())?;
        self.value.store(value, Ordering::Relaxed);
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn shortcut_arrows_guard() -> impl Drop {
    use std::sync::{Mutex, MutexGuard, PoisonError};
    static LOCK: Mutex<()> = Mutex::new(());
    struct Restore {
        previous: bool,
        _lock: MutexGuard<'static, ()>,
    }
    impl Drop for Restore {
        fn drop(&mut self) {
            SHORTCUT_ARROWS.value.store(self.previous, Ordering::Relaxed);
        }
    }
    let lock = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    Restore { previous: SHORTCUT_ARROWS.get(), _lock: lock }
}

#[cfg(test)]
mod event_tests {
    use super::*;
    use crate::pane::{Event, PanelId, events, tests::test_state};
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn shortcut_arrows_are_opt_in_and_only_change_the_lower_left_of_links() {
        use crate::pane::{GroupModel, Item, ItemDetails, assets::Pixels, render::Renderer, tests::test_model};
        use std::sync::Arc;

        let _sta = crate::pane::test_support::apartment();
        let _restore = shortcut_arrows_guard();
        let state = Rc::new(RefCell::new(test_state()));
        let apply = |event| events::handle(&state, PanelId::new(1), event).unwrap();
        SHORTCUT_ARROWS.load(&state.borrow().store).unwrap();
        assert!(!SHORTCUT_ARROWS.get());
        let mut model = test_model("Links");
        model.options.text_protection = false;
        model.items.push(Item {
            identity: luciddesk_core::ShellIdentity::from_path(r"C:\App.lnk"),
            label: "App".into(),
            details: ItemDetails::default(),
            image: Some(Arc::new(Pixels {
                width: 16, height: 16, data: [80, 100, 200, 255].repeat(16 * 16),
            })),
        });
        let mut renderer = Renderer::new().unwrap();
        for (list, scale) in [(false, 1.0), (false, 1.25), (true, 1.5), (true, 2.0)] {
            model.list_view = list;
            model.folder = list.then(|| r"C:\Apps".into());
            model.items[0].details.shortcut = true;
            let mut pixels = |model: &GroupModel| renderer.pixels(640, 420, scale, model).unwrap();
            let before = pixels(&model);
            apply(Event::SetShortcutArrows(true));
            SHORTCUT_ARROWS.value.store(false, Ordering::Relaxed);
            SHORTCUT_ARROWS.load(&state.borrow().store).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while crate::pane::shortcut::pixels(32).is_none() {
                crate::pane::shortcut::sync(&state.borrow());
                assert!(std::time::Instant::now() < deadline, "system overlay wasn't loaded");
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let after = pixels(&model);
            let mut changed = 0;
            let original = before.as_chunks::<4>().0;
            let mut base = original.iter().enumerate()
                .filter(|(_, p)| **p == [80, 100, 200, 255]).map(|(i, _)| i);
            let left = base.next().unwrap() % 640;
            let bottom = base.next_back().unwrap() / 640;
            let side = (model.grid(640.0 / scale, 420.0 / scale).icon_size * scale).round() as usize;
            for (i, (a, b)) in original.iter().zip(after.as_chunks::<4>().0).enumerate() {
                if a != b {
                    assert!((left..=left + side / 2).contains(&(i % 640)));
                    assert!((bottom - side / 2..=bottom).contains(&(i / 640)));
                    changed += 1;
                }
            }
            assert!(changed > 20);
            model.display.shortcut_arrows = Some(false);
            assert!(pixels(&model) == before, "panel opt-out must beat global arrows");
            model.display.shortcut_arrows = None;
            model.items[0].details.shortcut = false;
            assert!(pixels(&model) == before, "the same icon on a non-link must be unchanged");
            apply(Event::SetShortcutArrows(false));
            crate::pane::shortcut::sync(&state.borrow());
            assert!(crate::pane::shortcut::pixels(32).is_none());
        }
        // The global flag is off and the last texture was released. A single
        // opt-in must start the loader and keep the overlay until reset.
        let id = PanelId::new(1);
        apply(Event::PanelOptions(id, crate::pane::PanelOption::ShortcutArrows(Some(true))));
        assert!(!SHORTCUT_ARROWS.get());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while crate::pane::shortcut::pixels(32).is_none() {
            crate::pane::shortcut::poll(&state.borrow());
            assert!(std::time::Instant::now() < deadline, "local shortcut overlay wasn't loaded");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        model.display = state.borrow().workspace.panel(id).unwrap().display_overrides();
        model.items[0].details.shortcut = true;
        let explicit = renderer.pixels(640, 420, 2.0, &model).unwrap();
        model.display = state.borrow().workspace.panel(PanelId::new(2)).unwrap().display_overrides();
        assert!(renderer.pixels(640, 420, 2.0, &model).unwrap() != explicit);
        apply(Event::PanelResetSettings(id));
        assert!(crate::pane::shortcut::pixels(32).is_none());

        apply(Event::SetShortcutArrows(true));
        apply(Event::ResetPaneOptions);
        assert!(!SHORTCUT_ARROWS.get());
        crate::pane::shortcut::sync(&state.borrow());
        assert!(crate::pane::shortcut::pixels(32).is_none());
    }

    #[test]
    fn folder_title_icon_uses_color_emoji_independently_of_title_emoji_setting() {
        let _sta = crate::pane::test_support::apartment();
        struct Restore(bool, bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                FOLDER_TITLE_ICON_COLOR.value.store(self.0, Ordering::Relaxed);
                TITLE_EMOJI.value.store(self.1, Ordering::Relaxed);
            }
        }
        let flag = &FOLDER_TITLE_ICON_COLOR;
        let _restore = Restore(flag.get(), TITLE_EMOJI.get());
        let state = Rc::new(RefCell::new(test_state()));
        flag.load(&state.borrow().store).unwrap();
        assert!(!flag.get());
        TITLE_EMOJI.value.store(false, Ordering::Relaxed);

        let id = PanelId::new(1);
        let apply = |color| {
            events::handle(&state, id, Event::SetFolderTitleIconColor(color)).unwrap();
            let expected = if color { "true" } else { "false" };
            assert_eq!(state.borrow().store.preference(flag.key).unwrap().as_deref(), Some(expected));
            assert_eq!(flag.get(), color);
        };
        let mut renderer = crate::pane::render::Renderer::new().unwrap();
        for dark in [false, true] {
            let mut ordinary = crate::pane::tests::test_model("Downloads");
            ordinary.dark = dark;
            ordinary.native_material = true;
            ordinary.options.text_protection = false;
            ordinary.options.border = false;
            let mut folder = ordinary.clone();
            folder.folder = Some(std::path::PathBuf::from(r"C:\Downloads"));

            apply(false);
            let monochrome = renderer.pixels(360, 160, 1.0, &folder).unwrap();
            let desktop = renderer.pixels(360, 160, 1.0, &ordinary).unwrap();
            apply(true);
            let colored = renderer.pixels(360, 160, 1.0, &folder).unwrap();
            folder.display.folder_title_icon_color = Some(false);
            assert!(renderer.pixels(360, 160, 1.0, &folder).unwrap() == monochrome);
            assert_eq!(desktop, renderer.pixels(360, 160, 1.0, &ordinary).unwrap());

            let changed: Vec<_> = monochrome.chunks_exact(4).zip(colored.chunks_exact(4))
                .enumerate().filter(|(_, (before, after))| before != after).collect();
            let colors: std::collections::HashSet<_> = changed.iter()
                .map(|(_, (_, pixel))| *pixel)
                .filter(|pixel| pixel[3] == 255 && pixel[2].saturating_sub(pixel[0]) > 20)
                .collect();
            assert!(colors.len() > 1, "the folder emoji must use its native colors");
            assert!(changed.iter().all(|(i, _)| i / 360 < crate::pane::layout::HEADER as usize));
        }
        flag.value.store(false, Ordering::Relaxed);
        flag.load(&state.borrow().store).unwrap();
        assert!(flag.get());
        assert!(!TITLE_EMOJI.get());
        assert_eq!(state.borrow().store.preference(TITLE_EMOJI.key).unwrap(), None);
    }

    #[test]
    fn immersive_menu_requires_explicit_opt_in_and_survives_reload() {
        use crate::pane::{backdrop::FloatingGlass, menu::FlyoutMaterial};
        use luciddesk_core::Backdrop;
        struct Restore(bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                IMMERSIVE_MENU.store(self.0, Ordering::Relaxed);
            }
        }
        let _restore = Restore(immersive_menu());
        let state = Rc::new(RefCell::new(test_state()));
        let mut model = crate::pane::tests::test_model("Immersive menu");
        load(&state.borrow().store).unwrap();
        assert!(!immersive_menu());
        for raw in ["immersive", "false", "follow", "standard", "unknown", "true"] {
            let app = state.borrow();
            app.store.save_preference(MENU_APPEARANCE_KEY, raw).unwrap();
            load(&app.store).unwrap();
            assert_eq!(immersive_menu(), raw == "immersive");
        }
        for enabled in [true, false] {
            events::handle(&state, model.active_tab, Event::SetImmersiveMenu(enabled)).unwrap();
            events::handle(&state, model.active_tab, Event::SetImmersiveMenu(enabled)).unwrap();
            assert_eq!(immersive_menu(), enabled);
            IMMERSIVE_MENU.store(!enabled, Ordering::Relaxed);
            load(&state.borrow().store).unwrap();
            assert_eq!(immersive_menu(), enabled);
            for base in [Backdrop::Mica, Backdrop::Acrylic, Backdrop::LiquidGlass] {
                for strength in [0, 19, 50, 100] {
                    let tuned = base.with_strength(strength);
                    model.backdrop = tuned;
                    for monitor in [false, true] {
                        model.monitor = monitor.then(Default::default);
                        let menu = FlyoutMaterial::panel(&model, || {
                            assert!(enabled, "standard menus do not sample panel ink");
                            crate::pane::menu::MenuInk::default()
                        });
                        if enabled {
                            assert!(matches!(menu, FlyoutMaterial::Immersive { material, .. } if material == tuned));
                            assert_eq!(menu.floating_glass(), FloatingGlass::Immersive);
                        } else {
                            assert!(matches!(menu, FlyoutMaterial::Panel { material, .. } if material == base));
                            assert_eq!(menu.floating_glass(), FloatingGlass::Menu);
                        }
                        assert_eq!(model.backdrop, tuned);
                    }
                }
            }
        }
    }

    #[test]
    fn settings_events_persist_flags_and_reset_the_same_cached_values() {
        let _sta = crate::pane::test_support::apartment();
        struct Restore([bool; 4], SystemCorners);
        impl Drop for Restore {
            fn drop(&mut self) {
                for (flag, value) in [&TITLE_EMOJI, &COMPACT_MENU, &HEADER_DIVIDER, &PANEL_SHADOW].into_iter().zip(self.0) {
                    flag.value.store(value, Ordering::Relaxed);
                }
                SYSTEM_CORNERS.store(self.1 as u8, Ordering::Relaxed);
            }
        }
        let _restore = Restore([TITLE_EMOJI.get(), COMPACT_MENU.get(), HEADER_DIVIDER.get(), PANEL_SHADOW.get()], system_corners());
        let state = Rc::new(RefCell::new(test_state()));
        let id = PanelId::new(1);
        load_system_corners(&state.borrow().store).unwrap();
        assert_eq!(system_corners(), SystemCorners::Round);
        for corners in [SystemCorners::Square, SystemCorners::Small, SystemCorners::Round] {
            events::handle(&state, id, Event::SetSystemCorners(corners)).unwrap();
            SYSTEM_CORNERS.store(99, Ordering::Relaxed);
            load_system_corners(&state.borrow().store).unwrap();
            assert_eq!(system_corners(), corners);
        }
        events::handle(&state, id, Event::SetSystemCorners(SystemCorners::Small)).unwrap();

        PANEL_SHADOW.load(&state.borrow().store).unwrap();
        assert!(!PANEL_SHADOW.get());
        for enabled in [true, false, true] {
            assert!(!events::handle(&state, id, Event::SetSystemRendering(enabled)).unwrap());
            assert_eq!(PANEL_SHADOW.get(), enabled);
            PANEL_SHADOW.value.store(!enabled, Ordering::Relaxed);
            PANEL_SHADOW.load(&state.borrow().store).unwrap();
            assert_eq!(PANEL_SHADOW.get(), enabled);
        }

        crate::pane::snap::save_gap(&state.borrow().store, 32).unwrap();
        events::handle(&state, id, Event::ResetPaneOptions).unwrap();
        assert_eq!(crate::pane::snap::gap(), crate::pane::snap::DEFAULT_GAP);
        for (event, flag) in [(Event::SetTitleEmojiColor(false), &TITLE_EMOJI),
            (Event::ToggleCompactMenu, &COMPACT_MENU), (Event::ToggleHeaderDivider, &HEADER_DIVIDER)] {
            assert!(!events::handle(&state, id, event).unwrap());
            assert_ne!(flag.get(), flag.default);
            assert_eq!(state.borrow().store.preference(flag.key).unwrap(), Some((!flag.default).to_string()));
        }
        crate::pane::snap::save_gap(&state.borrow().store, 32).unwrap();
        events::handle(&state, id, Event::ResetPaneOptions).unwrap();
        assert_eq!(crate::pane::snap::gap(), crate::pane::snap::DEFAULT_GAP);
        assert!(PANEL_SHADOW.get());
        assert_eq!(system_corners(), SystemCorners::Round);
        assert_eq!(state.borrow().store.preference("pane_shadow").unwrap().as_deref(), Some("true"));
        for flag in [&TITLE_EMOJI, &COMPACT_MENU, &HEADER_DIVIDER] {
            assert_eq!(flag.get(), flag.default);
            assert_eq!(state.borrow().store.preference(flag.key).unwrap(), Some(flag.default.to_string()));
        }
    }

    #[test]
    fn panel_and_folder_title_weights_persist_independently() {
        struct Restore([bool; 2]);
        impl Drop for Restore {
            fn drop(&mut self) {
                for (flag, value) in [&PANE_TITLE_BOLD, &FOLDER_TITLE_BOLD].into_iter().zip(self.0) {
                    flag.value.store(value, Ordering::Relaxed);
                }
            }
        }
        let _restore = Restore([PANE_TITLE_BOLD.get(), FOLDER_TITLE_BOLD.get()]);
        let state = Rc::new(RefCell::new(test_state()));
        let id = PanelId::new(1);
        for flag in [title_bold(false), title_bold(true)] {
            flag.load(&state.borrow().store).unwrap();
        }
        assert!(title_bold(false).get() && title_bold(true).get());

        events::handle(&state, id, Event::SetTitleBold { folder: false, bold: false }).unwrap();
        assert!(!title_bold(false).get() && title_bold(true).get());
        events::handle(&state, id, Event::SetTitleBold { folder: true, bold: false }).unwrap();
        assert_eq!(state.borrow().store.preference("pane_title_bold").unwrap().as_deref(), Some("false"));
        assert_eq!(state.borrow().store.preference("folder_title_bold").unwrap().as_deref(), Some("false"));

        events::handle(&state, id, Event::SetTitleBold { folder: false, bold: true }).unwrap();
        PANE_TITLE_BOLD.value.store(false, Ordering::Relaxed);
        FOLDER_TITLE_BOLD.value.store(true, Ordering::Relaxed);
        for flag in [title_bold(false), title_bold(true)] {
            flag.load(&state.borrow().store).unwrap();
        }
        assert!(title_bold(false).get() && !title_bold(true).get());
    }
}

#[cfg(test)]
mod title_emoji_tests {
    use super::*;
    use super::TITLE_EMOJI as FLAG;

    #[test]
    fn title_emoji_mode_persists_and_changes_rendered_pixels() {
        use crate::pane::canvas;
        use crate::pane::native_graphics::GpuDevice;
        use windows::canvas::{ColorF, ParagraphAlignment, TextFormat, TextLayout};
        struct Restore(bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                FLAG.value.store(self.0, Ordering::Relaxed);
            }
        }
        let _restore = Restore(FLAG.get());
        let store = luciddesk_storage::WorkspaceStore::open_in_memory().unwrap();
        FLAG.load(&store).unwrap();
        assert!(FLAG.get());
        let device = GpuDevice::new_warp().unwrap();
        let format = TextFormat::new("Segoe UI", 16.0)
            .unwrap()
            .with_paragraph_alignment(ParagraphAlignment::Center);
        canvas::apply_fallback(&format).unwrap();
        let layout = TextLayout::new("📁 AI", &format, 140.0, 40.0).unwrap();
        let prepared = canvas::ColorLayout::new("📁 AI", &layout, 1.0).unwrap();
        let surface = canvas::Offscreen::new(&device, 140, 40).unwrap();
        for enabled in [true, false] {
            FLAG.save(&store, enabled).unwrap();
            FLAG.value.store(!enabled, Ordering::Relaxed);
            FLAG.load(&store).unwrap();
            assert_eq!(FLAG.get(), enabled);
            canvas::draw(&surface.target, 1.0, |frame| {
                frame.clear(ColorF::default());
                let brush = frame.create_solid_brush(ColorF::WHITE)?;
                frame.draw_color_layout(&prepared, 0.0, 0.0, &brush, FLAG.get());
                Ok(())
            })
            .unwrap();
            let pixels = surface.pixels().unwrap();
            assert!(pixels.chunks_exact(4).any(|p| p[3] > 100));
            assert_eq!(
                pixels.chunks_exact(4).any(|p| p[0] != p[1] || p[1] != p[2]),
                enabled
            );
        }
        assert_eq!(
            store
                .capture_backup()
                .unwrap()
                .finish()
                .unwrap()
                .preference(FLAG.key)
                .unwrap()
                .as_deref(),
            Some("false")
        );
    }
}

#[cfg(test)]
mod compact_menu_tests {
    use super::*;
    use super::COMPACT_MENU as FLAG;
    #[test]
    fn defaults_to_the_os_menu_and_preserves_explicit_choices() {
        let original = FLAG.get();
        let store = luciddesk_storage::WorkspaceStore::open_in_memory().unwrap();
        FLAG.load(&store).unwrap();
        assert_eq!(FLAG.get(), !luciddesk_window::composition::windows_before_11());
        assert_eq!(store.preference(FLAG.key).unwrap(), None);
        for enabled in [false, true] {
            FLAG.save(&store, enabled).unwrap();
            FLAG.value.store(!enabled, Ordering::Relaxed);
            FLAG.load(&store).unwrap();
            assert_eq!(FLAG.get(), enabled);
            assert_eq!(store.preference(FLAG.key).unwrap(), Some(enabled.to_string()));
        }
        FLAG.value.store(original, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod header_divider_tests {
    use super::*;
    use super::HEADER_DIVIDER as FLAG;
    #[test]
    fn divider_setting_round_trips_and_changes_rendering_without_layout_changes() {
        let _sta = crate::pane::test_support::apartment();
        struct Restore(bool);
        impl Drop for Restore { fn drop(&mut self) { FLAG.value.store(self.0, Ordering::Relaxed); } }
        let _restore = Restore(FLAG.get());
        let store = luciddesk_storage::WorkspaceStore::open_in_memory().unwrap();
        FLAG.load(&store).unwrap(); assert!(FLAG.get());
        let mut state = super::super::tests::test_state();
        state.workspace.set_appearance(luciddesk_core::PanelTheme::Dark, luciddesk_core::Backdrop::Mica);
        let model = super::super::create_model(&state, luciddesk_core::PanelId::new(1)).unwrap();
        let mut renderer = super::super::render::Renderer::new().unwrap();
        let shown = renderer.pixels(420, 300, 1.0, &model).unwrap();
        FLAG.save(&store, false).unwrap();
        let model = super::super::create_model(&state, luciddesk_core::PanelId::new(1)).unwrap();
        assert_ne!(shown, renderer.pixels(420, 300, 1.0, &model).unwrap());
        FLAG.value.store(true, Ordering::Relaxed);
        FLAG.load(&store).unwrap(); assert!(!FLAG.get());
        assert_eq!(store.capture_backup().unwrap().finish().unwrap().preference(FLAG.key).unwrap().as_deref(), Some("false"));
    }
}

#[cfg(test)]
mod icon_only_tests {
    use super::*;
    use crate::pane::{create_model, events, layout, render::Renderer, tests::test_state, Event};
    use luciddesk_core::PanelId;
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn icon_only_persists_hides_labels_preserves_list_and_resets() {
        let _sta = crate::pane::test_support::apartment();
        struct Restore(bool);
        impl Drop for Restore {
            fn drop(&mut self) { ICON_ONLY.value.store(self.0, Ordering::Relaxed); }
        }
        let _restore = Restore(ICON_ONLY.get());
        let state = Rc::new(RefCell::new(test_state()));
        {
            let mut s = state.borrow_mut();
            let workspace = s.workspace.clone();
            s.store.save_workspace(&workspace).unwrap();
        }
        let id = PanelId::new(1);
        ICON_ONLY.load(&state.borrow().store).unwrap();
        assert!(!ICON_ONLY.get());
        let mut model = create_model(&state.borrow(), id).unwrap();
        let mut renderer = Renderer::new().unwrap();
        let grid = model.grid(420.0, 300.0);
        let cell = model.cell(grid, 0);
        let shown = renderer.pixels(420, 300, 1.0, &model).unwrap();
        let display = luciddesk_core::IconDisplay { icon_only: true, size: IconSize::Large };
        events::handle(&state, id, Event::SetViewMode(crate::pane::ViewMode::Icons { icon_only: true })).unwrap();
        assert_eq!(state.borrow().store.load_workspace().unwrap().panel(id).unwrap().icon_display(), display);
        model.icon_display = display;
        assert_eq!(cell, model.cell(model.grid(420.0, 300.0), 0));
        let grid = model.grid(420.0, 300.0);
        assert_eq!(grid.cell_width, grid.cell_height);
        assert_eq!(grid.cell_width, 104.0);
        assert_eq!(model.selection_bounds(grid, 0, 1.0).height, 100.0);
        assert_eq!(model.hit(grid, cell.0 + grid.cell_width / 2.0, cell.1 + 10.0, 1.0), Some(0));
        let hidden = renderer.pixels(420, 300, 1.0, &model).unwrap();
        assert_ne!(shown, hidden);
        let image = crate::pane::assets::Pixels { width: 1, height: 1, data: vec![20, 40, 80, 255] };
        for scale in [1.0, 1.25, 2.0] {
            let style = luciddesk_core::TextShadowStyle::Windows;
            let preview = crate::pane::drag_drop::image::item_pixels(&image, "filename", grid, scale, style).unwrap();
            let renamed = crate::pane::drag_drop::image::item_pixels(&image, "other name", grid, scale, style).unwrap();
            assert_eq!(preview.data, renamed.data);
            assert_eq!(preview.data.len(), (preview.width * preview.height * 4) as usize);
            assert_eq!(preview.height, (grid.cell_height * scale).ceil() as u32);
        }
        model.items[0].label = "A completely different filename.txt".into();
        assert_eq!(hidden, renderer.pixels(420, 300, 1.0, &model).unwrap());
        // Square cells preserve spacing while giving icon-only artwork more room.
        for percent in [50.0, 100.0, 200.0] {
            let mut many = model.clone();
            many.fixed_grid = false;
            many.free_layout = false;
            many.options.grid_scale = percent;
            many.items = vec![many.items[0].clone(); 80];
            many.icon_display.icon_only = false;
            let ordinary = many.grid(420.0, 300.0);
            many.icon_display.icon_only = true;
            let compact = many.grid(420.0, 300.0);
            assert_eq!(compact.cell_width, compact.cell_height);
            assert_eq!(compact.cell_width, 104.0);
            assert_eq!(compact.icon_size, 64.0);
            assert_eq!(compact.columns, 3);
            let index = compact.columns + 1;
            let (x, y) = many.cell(compact, index);
            assert_eq!(many.hit(compact, x + compact.cell_width / 2.0,
                y + compact.cell_height / 2.0, 1.0), Some(index));
            assert_eq!(crate::pane::layout::icon_row_height(compact,
                ["A very long name that must not affect the row height"].into_iter()), compact.cell_height);
            many.icon_display.icon_only = false;
            let restored = many.grid(420.0, 300.0);
            assert_eq!((restored.columns, restored.cell_width, restored.cell_height),
                (ordinary.columns, ordinary.cell_width, ordinary.cell_height));
        }
        // Warm the free-layout cache in both modes; stored coordinates remain untouched.
        let mut free = model.clone();
        free.fixed_grid = true;
        free.free_layout = true;
        free.items.truncate(1);
        let position = luciddesk_core::PointDip::new(500.0, 600.0);
        free.items[0].details.free_position = Some(position);
        free.icon_display.icon_only = false;
        let ordinary = free.grid(420.0, 300.0);
        let original_cell = free.cell(ordinary, 0);
        free.icon_display.icon_only = true;
        let compact = free.grid(420.0, 300.0);
        assert_eq!(free.items[0].details.free_position, Some(position));
        assert_eq!(free.cell(compact, 0), original_cell);
        assert_eq!(compact.horizontal_limit, ordinary.horizontal_limit + IconSize::Large.pixels() - layout::DESKTOP_ICON_SIZE);
        assert_ne!(compact.scroll_limit, ordinary.scroll_limit);
        free.icon_display.icon_only = false;
        let restored = free.grid(420.0, 300.0);
        assert_eq!(restored.horizontal_limit, ordinary.horizontal_limit);
        assert_eq!(restored.scroll_limit, ordinary.scroll_limit);
        model.list_view = true;
        let list = renderer.pixels(420, 300, 1.0, &model).unwrap();
        model.icon_display.icon_only = false;
        assert_eq!(list, renderer.pixels(420, 300, 1.0, &model).unwrap());
        model.icon_display.icon_only = true;
        events::handle(&state, id, Event::ResetPaneOptions).unwrap();
        assert!(!ICON_ONLY.get());
        ICON_ONLY.load(&state.borrow().store).unwrap();
        assert!(!ICON_ONLY.get());
        assert_eq!(state.borrow().workspace.panel(id).unwrap().icon_display(), display);
    }
}

#[cfg(test)]
mod icon_size_tests {
    use super::*;
    use crate::pane::{create_model, events, layout, render::Renderer, tests::test_state, Event};
    use luciddesk_core::PanelId;
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn icon_sizes_persist_scale_and_preserve_cells_and_normal_mode() {
        let _sta = crate::pane::test_support::apartment();
        struct Restore(bool, IconSize);
        impl Drop for Restore {
            fn drop(&mut self) {
                ICON_ONLY.value.store(self.0, Ordering::Relaxed);
                ICON_SIZE.store(self.1 as u8, Ordering::Relaxed);
            }
        }
        let _restore = Restore(ICON_ONLY.get(), icon_size());
        let state = Rc::new(RefCell::new(test_state()));
        {
            let mut s = state.borrow_mut();
            let workspace = s.workspace.clone();
            s.store.save_workspace(&workspace).unwrap();
        }
        let id = PanelId::new(1);
        load_icon_size(&state.borrow().store).unwrap();
        assert_eq!(icon_size(), IconSize::Large);
        ICON_ONLY.save(&state.borrow().store, true).unwrap();
        events::handle(&state, id, Event::SetViewMode(crate::pane::ViewMode::Icons { icon_only: true })).unwrap();
        let mut model = create_model(&state.borrow(), id).unwrap();
        let mut renderer = Renderer::new().unwrap();
        let mut previous = None;
        for (size, expected) in [(IconSize::Small, 48.0), (IconSize::Medium, 56.0), (IconSize::Large, 64.0)] {
            let display = luciddesk_core::IconDisplay { icon_only: true, size };
            events::handle(&state, id, Event::SetPanelIconSize(id, size)).unwrap();
            model.icon_display = display;
            assert_eq!(state.borrow().store.load_workspace().unwrap().panel(id).unwrap().icon_display(), display);
            for percent in [50.0, 100.0, 200.0] {
                let grid = layout::desktop_grid(420.0, 300.0, 48.0, percent, display);
                assert_eq!((grid.cell_width, grid.cell_height), (expected + 40.0, expected + 40.0));
                assert_eq!(grid.icon_size, expected);
                assert_eq!(grid.icon_top(), (grid.cell_height - grid.icon_size) / 2.0);
            }
            let pixels = renderer.pixels(420, 300, 1.0, &model).unwrap();
            if let Some(previous) = previous { assert_ne!(pixels, previous); }
            previous = Some(pixels);
            ICON_ONLY.save(&state.borrow().store, false).unwrap();
            let ordinary = layout::desktop_grid(420.0, 300.0, 48.0, 100.0, luciddesk_core::IconDisplay::DEFAULT);
            assert_eq!((ordinary.icon_size, ordinary.cell_width, ordinary.cell_height), (48.0, 88.0, 96.0));
            ICON_ONLY.save(&state.borrow().store, true).unwrap();
        }
        events::handle(&state, id, Event::SetIconSize(IconSize::Small)).unwrap();
        events::handle(&state, id, Event::ResetPaneOptions).unwrap();
        assert_eq!(icon_size(), IconSize::Large);
        assert!(!ICON_ONLY.get());
        assert!(IconSize::parse("invalid").is_none());
        state.borrow().store.save_preference("pane_icon_size", "invalid").unwrap();
        load_icon_size(&state.borrow().store).unwrap();
        assert_eq!(icon_size(), IconSize::Large);
    }
}

#[cfg(test)]
mod display_cache_tests {
    use super::*;

    #[test]
    fn settings_snapshot_tracks_each_display_preference() {
        let baseline = display_preferences();
        for flag in [
            &TITLE_EMOJI, &COMPACT_MENU, &HEADER_DIVIDER, &PANEL_SHADOW,
            &ICON_ONLY, &TAB_LEFT_ALIGNED, &TAB_UNDERLINE_ACCENT,
        ] {
            let original = flag.get();
            flag.value.store(!original, Ordering::Relaxed);
            let changed = display_preferences();
            flag.value.store(original, Ordering::Relaxed);
            assert_ne!(changed, baseline);
            assert_eq!(display_preferences(), baseline);
        }
        let original = immersive_menu();
        IMMERSIVE_MENU.store(!original, Ordering::Relaxed);
        let changed = display_preferences();
        IMMERSIVE_MENU.store(original, Ordering::Relaxed);
        assert_ne!(changed, baseline);
        let original = icon_size();
        let alternate = if original == IconSize::Small { IconSize::Large } else { IconSize::Small };
        ICON_SIZE.store(alternate as u8, Ordering::Relaxed);
        let changed = display_preferences();
        ICON_SIZE.store(original as u8, Ordering::Relaxed);
        assert_ne!(changed, baseline);
        let original = system_corners();
        let alternate = if original == SystemCorners::Square { SystemCorners::Round } else { SystemCorners::Square };
        SYSTEM_CORNERS.store(alternate as u8, Ordering::Relaxed);
        let changed = display_preferences();
        SYSTEM_CORNERS.store(original as u8, Ordering::Relaxed);
        assert_ne!(changed, baseline);
        assert_eq!(display_preferences(), baseline);
    }
}

#[cfg(test)]
mod panel_icon_defaults_tests {
    use super::*;
    use crate::pane::{create_model, events, tests::test_state, Event};
    use luciddesk_core::{IconDisplay, Panel, PanelId, RectDip};
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn panel_icons_follow_defaults_and_reset_unless_explicitly_pinned() {
        let _sta = crate::pane::test_support::apartment();
        struct Restore(bool, IconSize);
        impl Drop for Restore {
            fn drop(&mut self) {
                ICON_ONLY.value.store(self.0, Ordering::Relaxed);
                ICON_SIZE.store(self.1 as u8, Ordering::Relaxed);
            }
        }
        let _restore = Restore(ICON_ONLY.get(), icon_size());
        let state = Rc::new(RefCell::new(test_state()));
        {
            let mut s = state.borrow_mut();
            let workspace = s.workspace.clone();
            s.store.save_workspace(&workspace).unwrap();
        }
        let first = PanelId::new(1);
        let second = PanelId::new(101);
        state.borrow_mut().workspace.add_panel(Panel::new(second, "Second", RectDip::default())).unwrap();
        let original = state.borrow().workspace.panel(first).unwrap().icon_display();
        let custom = IconDisplay { icon_only: true, size: IconSize::Small };
        events::handle(&state, first, Event::SetViewMode(crate::pane::ViewMode::Icons { icon_only: true })).unwrap();
        assert!(state.borrow().workspace.panel(first).unwrap().view_inheritance().icon_size);
        let before = state.borrow().store.change_count();
        events::handle(&state, first, Event::SetPanelIconSize(first, custom.size)).unwrap();
        // Effective icon display and the explicit override are saved together.
        assert_eq!(state.borrow().store.change_count(), before + 2);
        assert_eq!(state.borrow().workspace.panel(second).unwrap().icon_display(), original);
        let other = create_model(&state.borrow(), second).unwrap();
        let mut model = create_model(&state.borrow(), first).unwrap();
        assert!(model.grid(420.0, 300.0).icon_only);
        assert!(!other.grid(420.0, 300.0).icon_only);
        crate::pane::tabs::decorate(&state.borrow(), second, &mut model);
        assert_eq!(model.icon_display, original);
        crate::pane::tabs::decorate(&state.borrow(), first, &mut model);
        assert_eq!(model.icon_display, custom);
        ICON_ONLY.save(&state.borrow().store, false).unwrap();
        events::handle(&state, first, Event::ToggleIconOnly).unwrap();
        events::handle(&state, first, Event::SetIconSize(IconSize::Medium)).unwrap();
        let third = PanelId::new(102);
        state.borrow_mut().workspace.add_panel(Panel::new(third, "Third", RectDip::default())).unwrap();
        for id in [second, third] {
            assert_eq!(state.borrow().workspace.panel(id).unwrap().icon_display(), IconDisplay { icon_only: true, size: IconSize::Medium });
        }
        events::handle(&state, first, Event::ResetPaneOptions).unwrap();
        assert_eq!(state.borrow().workspace.panel(first).unwrap().icon_display(), custom);
        assert_eq!(state.borrow().workspace.panel(second).unwrap().icon_display(), original);
        assert_eq!(state.borrow().workspace.panel(third).unwrap().icon_display(), IconDisplay::DEFAULT);
    }
}

#[cfg(test)]
mod tab_alignment_tests {
    use super::*;
    use crate::pane::{Event, PanelId, create_model, create_view, events, tabs, tests::test_state};
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn live_panels_inherit_tab_style_and_alignment_independently() {
        let _sta = crate::pane::test_support::apartment();
        struct Restore(PanelTabStyle, bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                TAB_STYLE.store(self.0 as u8, Ordering::Relaxed);
                TAB_LEFT_ALIGNED.value.store(self.1, Ordering::Relaxed);
            }
        }
        let _restore = Restore(tab_style(), TAB_LEFT_ALIGNED.get());
        let state = Rc::new(RefCell::new(test_state()));
        let [one, two] = [1, 2].map(PanelId::new);
        events::handle(&state, one, Event::SetTabStyle(PanelTabStyle::Tab)).unwrap();
        events::handle(&state, one, Event::SetTabLeftAligned(false)).unwrap();
        create_view(&state, one).unwrap();
        create_view(&state, two).unwrap();
        let current = |id| {
            let app = state.borrow();
            let model = app.views.iter().find(|v| v.id == id).unwrap().model.borrow();
            (model.tab_style, model.tab_left_aligned)
        };
        events::handle(&state, one, Event::PanelTabStyle(one, Some(PanelTabStyle::Tab))).unwrap();
        events::handle(&state, two, Event::PanelTabLeftAligned(two, Some(false))).unwrap();
        events::handle(&state, one, Event::SetTabStyle(PanelTabStyle::Button)).unwrap();
        events::handle(&state, one, Event::SetTabLeftAligned(true)).unwrap();
        assert_eq!(current(one), (PanelTabStyle::Tab, true));
        assert_eq!(current(two), (PanelTabStyle::Button, false));

        events::handle(&state, one, Event::PanelTabStyle(one, None)).unwrap();
        events::handle(&state, two, Event::PanelTabLeftAligned(two, None)).unwrap();
        let saved = state.borrow().store.load_workspace().unwrap();
        for id in [one, two] {
            assert_eq!(current(id), (PanelTabStyle::Button, true));
            let panel = saved.panel(id).unwrap();
            assert_eq!((panel.tab_style(), panel.tab_left_aligned()), (None, None));
        }
    }

    #[test]
    fn tab_alignment_persists_renders_and_resets_without_changing_selection() {
        let _sta = crate::pane::test_support::apartment();
        struct Restore(bool);
        impl Drop for Restore {
            fn drop(&mut self) { TAB_LEFT_ALIGNED.value.store(self.0, Ordering::Relaxed); }
        }
        let _restore = Restore(TAB_LEFT_ALIGNED.get());
        let state = Rc::new(RefCell::new(test_state()));
        TAB_LEFT_ALIGNED.load(&state.borrow().store).unwrap();
        assert!(!TAB_LEFT_ALIGNED.get());
        let mut model = create_model(&state.borrow(), PanelId::new(1)).unwrap();
        model.tabs = vec![(PanelId::new(1), "工作".into()), (PanelId::new(2), "Notes".into())];
        model.active_tab = PanelId::new(1);
        model.select_item(0, false, false);
        let selection = model.selection.clone();
        let mut renderer = crate::pane::render::Renderer::new().unwrap();
        let filled = renderer.pixels(600, 240, 1.0, &model).unwrap();
        let filled_geometry = tabs::strip(&model, 600.0);
        for button in 0..2 {
            let x = model.header_button_x(600.0, button) + 14.0;
            assert!(!model.header_button_enabled(button));
            assert_eq!(model.header_button(600.0, x, 15.0), None);
        }
        events::handle(&state, PanelId::new(1), Event::SetTabLeftAligned(true)).unwrap();
        assert!(TAB_LEFT_ALIGNED.get());
        assert_eq!(state.borrow().store.preference("pane_tab_left_aligned").unwrap().as_deref(), Some("true"));
        TAB_LEFT_ALIGNED.value.store(false, Ordering::Relaxed);
        TAB_LEFT_ALIGNED.load(&state.borrow().store).unwrap();
        assert!(TAB_LEFT_ALIGNED.get());
        tabs::sync_panel(&state.borrow(), PanelId::new(1), &mut model);
        let left = renderer.pixels(600, 240, 1.0, &model).unwrap();
        assert_ne!(filled, left);
        for collapsed in [false, true] {
            model.collapsed = collapsed;
            for width in [90.0, 260.0, 600.0] {
                for button in 0..2 {
                    let x = model.header_button_x(width, button) + 14.0;
                    assert!(model.header_button_enabled(button));
                    assert_eq!(model.header_button(width, x, 15.0), Some(button));
                    assert_eq!(tabs::hit(&model, width, x, 15.0), None);
                }
                for (_, bounds) in tabs::strip(&model, width) {
                    assert!(bounds.x + bounds.width <= model.header_button_x(width, 0));
                }
            }
        }
        model.collapsed = false;
        let geometry = tabs::strip(&model, 600.0);
        let last = geometry.last().unwrap().1;
        assert!(last.x + last.width < 400.0);
        assert_eq!(tabs::hit(&model, 600.0, 500.0, 15.0), None);
        for (id, bounds) in geometry {
            assert_eq!(tabs::hit(&model, 600.0, bounds.x + bounds.width / 2.0, 15.0), Some(id));
        }
        assert_eq!(model.selection, selection);
        assert_eq!(model.active_tab, PanelId::new(1));
        model.tabs.extend([(PanelId::new(3), "网络与远程".into()), (PanelId::new(4), "其他工具".into())]);
        for width in [260.0, 340.0, 600.0] {
            let tabs = tabs::strip(&model, width);
            assert_eq!(tabs.len(), 4);
            for (id, bounds) in tabs {
                let x = bounds.x + bounds.width / 2.0;
                assert_eq!(tabs::hit(&model, width, x, 15.0), Some(id));
                assert_eq!(model.header_button(width, x, 15.0), None);
                assert!(bounds.x + bounds.width <= model.header_button_x(width, 0));
            }
        }
        model.dark = true;
        let four_tabs = renderer.pixels(510, 360, 1.5, &model).unwrap();
        model.hovered_tab = Some(PanelId::new(3));
        let hovered = renderer.pixels(510, 360, 1.5, &model).unwrap();
        assert_ne!(four_tabs, hovered);
        model.dark = false;
        assert_ne!(renderer.pixels(510, 360, 1.5, &model).unwrap(), hovered);
        model.tabs.truncate(2);
        events::handle(&state, PanelId::new(1), Event::ResetPaneOptions).unwrap();
        assert!(!TAB_LEFT_ALIGNED.get());
        tabs::sync_panel(&state.borrow(), PanelId::new(1), &mut model);
        assert_eq!(tabs::strip(&model, 600.0), filled_geometry);
    }

    #[test]
    fn tab_underline_accent_persists_across_tab_changes_and_resets_to_neutral() {
        struct Restore(bool);
        impl Drop for Restore {
            fn drop(&mut self) { TAB_UNDERLINE_ACCENT.value.store(self.0, Ordering::Relaxed); }
        }
        let _sta = crate::pane::test_support::apartment();
        let flag = &TAB_UNDERLINE_ACCENT;
        let _restore = Restore(flag.get());
        let mut app = test_state();
        let [first, second] = [1, 2].map(PanelId::new);
        app.workspace.set_tab_groups(vec![luciddesk_core::PaneTabs {
            active: first, members: vec![first, second],
        }]).unwrap();
        app.store.save_workspace(&app.workspace).unwrap();
        flag.load(&app.store).unwrap();
        let state = Rc::new(RefCell::new(app));
        create_view(&state, first).unwrap();
        let current = || state.borrow().views[0].model.borrow().tab_underline_accent;
        assert!(!flag.get() && !current());
        events::handle(&state, first, Event::ToggleTabUnderlineAccent).unwrap();
        assert!(current());
        flag.value.store(false, Ordering::Relaxed);
        load(&state.borrow().store).unwrap();
        assert!(flag.get());
        tabs::select(&state, first, second).unwrap();
        assert!(current());
        events::handle(&state, second, Event::ToggleTabUnderlineAccent).unwrap();
        tabs::select(&state, second, first).unwrap();
        assert!(!current());
        events::handle(&state, first, Event::ToggleTabUnderlineAccent).unwrap();
        events::handle(&state, first, Event::ResetPaneOptions).unwrap();
        assert!(!flag.get() && !current());
        assert_eq!(state.borrow().store.preference(flag.key).unwrap().as_deref(), Some("false"));
    }

    #[test]
    fn tab_style_persists_switches_rendering_and_resets() {
        let _sta = crate::pane::test_support::apartment();
        struct Restore(u8);
        impl Drop for Restore {
            fn drop(&mut self) { TAB_STYLE.store(self.0, Ordering::Relaxed); }
        }
        let _restore = Restore(TAB_STYLE.load(Ordering::Relaxed));
        let state = Rc::new(RefCell::new(test_state()));
        TAB_STYLE.store(0, Ordering::Relaxed);
        let mut model = create_model(&state.borrow(), PanelId::new(1)).unwrap();
        model.tabs = vec![(PanelId::new(1), "工作".into()), (PanelId::new(2), "Notes".into())];
        model.active_tab = PanelId::new(1);
        model.select_item(0, false, false);
        let mut renderer = crate::pane::render::Renderer::new().unwrap();
        let tab = renderer.pixels(600, 240, 1.0, &model).unwrap();
        events::handle(&state, PanelId::new(1), Event::SetTabStyle(PanelTabStyle::Button)).unwrap();
        assert_eq!(tab_style(), PanelTabStyle::Button);
        assert_eq!(state.borrow().store.preference("pane_tab_style").unwrap().as_deref(), Some("button"));
        tabs::sync_panel(&state.borrow(), PanelId::new(1), &mut model);
        let button = renderer.pixels(600, 240, 1.0, &model).unwrap();
        assert_ne!(tab, button);
        events::handle(&state, PanelId::new(1), Event::ResetPaneOptions).unwrap();
        assert_eq!(tab_style(), PanelTabStyle::Tab);
        tabs::sync_panel(&state.borrow(), PanelId::new(1), &mut model);
        assert_eq!(renderer.pixels(600, 240, 1.0, &model).unwrap(), tab);
    }
}
