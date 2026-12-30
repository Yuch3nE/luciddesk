//! Pane state and presentation.
use crate::{Backdrop, PaneOptionsOverride, PanelId, PanelTheme, RectDip};
use std::path::{Path, PathBuf};

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
enum PanelSource {
    Desktop,
    Folder(PathBuf),
    Search,
    Monitor,
}

/// Icon artwork size at 100% scale; cell spacing is independent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum IconSize { Small, Medium, Large }
impl IconSize {
    pub fn name(self) -> &'static str {
        match self { Self::Small => "small", Self::Medium => "medium", Self::Large => "large" }
    }
    pub fn pixels(self) -> f32 {
        match self { Self::Small => 48.0, Self::Medium => 56.0, Self::Large => 64.0 }
    }
    pub fn parse(value: &str) -> Option<Self> {
        match value { "small" => Some(Self::Small), "medium" => Some(Self::Medium), "large" => Some(Self::Large), _ => None }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct IconDisplay {
    pub icon_only: bool,
    pub size: IconSize,
}
impl IconDisplay {
    pub const DEFAULT: Self = Self { icon_only: false, size: IconSize::Large };
}
impl Default for IconDisplay { fn default() -> Self { Self::DEFAULT } }

/// View, icon size and arrangement can each be pinned independently.
/// Raw snapshots without a marker keep their values until the store can
/// compare them with the defaults saved alongside that workspace.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ViewInheritance {
    pub mode: bool,
    pub icon_size: bool,
    pub arrangement: bool,
}

impl ViewInheritance {
    pub const GLOBAL: Self = Self { mode: true, icon_size: true, arrangement: true };
}

/// Tab appearance shared by the global preference and per-panel overrides.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelTabStyle { Tab, Button }
impl PanelTabStyle {
    pub fn name(self) -> &'static str { match self { Self::Tab => "tab", Self::Button => "button" } }
    pub fn parse(value: &str) -> Option<Self> { match value { "tab" => Some(Self::Tab), "button" => Some(Self::Button), _ => None } }
}

/// A pane with a mutually exclusive desktop, folder, search, or monitor source.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
// These flags are independent UI preferences, not mutually exclusive states.
#[allow(clippy::struct_excessive_bools)]
pub struct Panel {
    source: PanelSource,
    list_view: bool,
    #[serde(default)]
    icon_display: IconDisplay,
    #[serde(default)]
    view_inheritance: ViewInheritance,
    fixed_grid: bool,
    free_layout: bool,
    theme: PanelTheme,
    // Keep the effective values available to window code. Equality with the
    // current default does not imply that a user chose to follow it.
    #[serde(default)]
    inherit_theme: bool,
    #[serde(default)]
    inherit_backdrop: bool,
    always_on_top: bool,
    auto_hide: bool,
    id: PanelId,
    title: String,
    rect: RectDip,
    collapsed: bool,
    locked: bool,
    backdrop: Backdrop,
    #[serde(default)]
    pane_options: Option<PaneOptionsOverride>,
    #[serde(default)]
    tab_style: Option<PanelTabStyle>,
    #[serde(default)]
    tab_left_aligned: Option<bool>,
    #[serde(default)]
    header_divider: Option<bool>,
    #[serde(default = "default_show_background")]
    show_background: bool,
    #[serde(default)]
    auto_hide_hover: Option<bool>,
}

const fn default_show_background() -> bool { true }

#[cfg(test)]
mod monitor_tests {
    use super::*;
    #[test]
    fn monitor_source_is_exclusive_and_cannot_share_tabs_or_icon_layout() {
        let mut panel = Panel::new(PanelId::new(1), "Monitor", RectDip::default());
        panel.set_folder(Some("C:/test".into()));
        panel.set_monitor(true);
        assert!(panel.is_monitor());
        assert!(panel.folder().is_none());
        assert!(!panel.is_search());
        assert!(!panel.supports_tabs());
        assert!(!panel.list_view());
        panel.set_fixed_grid(true);
        assert!(!panel.fixed_grid());
        panel.set_search(true);
        assert!(!panel.is_monitor());
        panel.set_monitor(true);
        panel.set_monitor(false);
        assert!(panel.supports_tabs());
    }
}

impl Panel {
    /// Creates a desktop pane, using the initial pane minimum size.
    #[must_use]
    pub fn new(id: PanelId, title: impl Into<String>, rect: RectDip) -> Self {
        Self {
            id,
            source: PanelSource::Desktop,
            list_view: false,
            icon_display: IconDisplay::DEFAULT,
            view_inheritance: ViewInheritance::GLOBAL,
            fixed_grid: false,
            free_layout: false,
            title: title.into(),
            rect: RectDip::new(rect.x, rect.y, rect.width, rect.height),
            collapsed: false,
            auto_hide: false,
            theme: PanelTheme::System,
            inherit_theme: true,
            inherit_backdrop: true,
            always_on_top: false,
            locked: false,
            backdrop: Backdrop::DEFAULT,
            pane_options: None,
            tab_style: None,
            tab_left_aligned: None,
            header_divider: None,
            show_background: true,
            auto_hide_hover: None,
        }
    }

    pub fn pane_options(&self) -> Option<PaneOptionsOverride> { self.pane_options }
    #[must_use]
    pub fn display_overrides(&self) -> crate::PanelDisplayOverrides {
        self.pane_options.unwrap_or_default().display
    }
    pub fn set_pane_options(&mut self, value: Option<PaneOptionsOverride>) {
        self.pane_options = value.filter(|v| !v.is_empty());
    }
    pub fn tab_style(&self) -> Option<PanelTabStyle> { self.tab_style }
    pub fn set_tab_style(&mut self, value: Option<PanelTabStyle>) { self.tab_style = value; }
    pub fn tab_left_aligned(&self) -> Option<bool> { self.tab_left_aligned }
    pub fn set_tab_left_aligned(&mut self, value: Option<bool>) { self.tab_left_aligned = value; }
    pub fn header_divider(&self) -> Option<bool> { self.header_divider }
    pub fn set_header_divider(&mut self, value: Option<bool>) { self.header_divider = value; }
    pub const fn show_background(&self) -> bool { self.show_background }
    pub fn set_show_background(&mut self, value: bool) { self.show_background = value; }
    pub fn auto_hide_hover(&self) -> Option<bool> { self.auto_hide_hover }
    pub fn set_auto_hide_hover(&mut self, value: Option<bool>) { self.auto_hide_hover = value; }

    #[must_use]
    pub const fn id(&self) -> PanelId {
        self.id
    }

    /// A folder pane displays live children, independently of desktop membership.
    #[must_use]
    pub fn folder(&self) -> Option<&Path> {
        match &self.source {
            PanelSource::Folder(path) => Some(path),
            PanelSource::Desktop | PanelSource::Search | PanelSource::Monitor => None,
        }
    }

    /// Selects a folder, replacing search content when a path is supplied.
    /// Clearing a folder returns to desktop content; search content is unaffected.
    pub fn set_folder(&mut self, path: Option<PathBuf>) {
        match path {
            Some(path) => {
                if self.folder().is_none() {
                    self.list_view = true;
                }
                self.fixed_grid = false;
                self.free_layout = false;
                self.source = PanelSource::Folder(path);
            },
            None if matches!(self.source, PanelSource::Folder(_)) => {
                self.source = PanelSource::Desktop;
            }
            None => {}
        }
    }

    /// Only ordinary desktop panels can share a tabbed window.
    #[must_use]
    pub const fn supports_tabs(&self) -> bool {
        matches!(self.source, PanelSource::Desktop)
    }

    #[must_use]
    pub const fn is_search(&self) -> bool {
        matches!(self.source, PanelSource::Search)
    }

    /// A system monitor contains live metrics, never Shell items or tabs.
    #[must_use]
    pub const fn is_monitor(&self) -> bool {
        matches!(self.source, PanelSource::Monitor)
    }

    pub fn set_monitor(&mut self, enabled: bool) {
        if enabled {
            self.source = PanelSource::Monitor;
            self.list_view = false;
            self.fixed_grid = false;
            self.free_layout = false;
        } else if self.is_monitor() {
            self.source = PanelSource::Desktop;
        }
    }

    /// Enables search and clears the folder, list view, collapsed state, and auto-hide flag.
    /// Disabling search returns to desktop content without changing a folder pane.
    pub fn set_search(&mut self, enabled: bool) {
        if enabled {
            self.fixed_grid = false;
            self.free_layout = false;
            self.source = PanelSource::Search;
            self.list_view = false;
            self.collapsed = false;
            self.auto_hide = false;
        } else if self.is_search() {
            self.source = PanelSource::Desktop;
        }
    }

    /// Preserve ordinary pane icon cells, including empty cells.
    #[must_use]
    pub const fn fixed_grid(&self) -> bool { self.supports_tabs() && self.fixed_grid }
    pub const fn free_layout(&self) -> bool { self.fixed_grid() && self.free_layout }
    pub const fn set_free_layout(&mut self, enabled: bool) {
        self.view_inheritance.arrangement = false;
        self.free_layout = enabled;
    }
    pub const fn set_fixed_grid(&mut self, enabled: bool) {
        self.view_inheritance.arrangement = false;
        self.fixed_grid = enabled;
        if !enabled { self.free_layout = false; }
    }
    pub const fn inherit_arrangement(&mut self, fixed: bool, free: bool) {
        self.view_inheritance.arrangement = true;
        self.fixed_grid = fixed;
        self.free_layout = fixed && free;
    }

    #[must_use]
    pub const fn view_inheritance(&self) -> ViewInheritance { self.view_inheritance }
    pub const fn set_view_inheritance(&mut self, value: ViewInheritance) {
        self.view_inheritance = value;
    }

    #[must_use]
    pub fn icon_display(&self) -> IconDisplay { self.icon_display }
    pub fn set_icon_display(&mut self, value: IconDisplay) {
        self.set_icon_only(value.icon_only);
        self.set_icon_size(value.size);
    }
    pub fn set_icon_only(&mut self, value: bool) {
        self.view_inheritance.mode = false;
        self.icon_display.icon_only = value;
    }
    pub fn set_icon_size(&mut self, value: IconSize) {
        self.view_inheritance.icon_size = false;
        self.icon_display.size = value;
    }
    pub fn inherit_view(&mut self, list: bool, icon_only: bool) {
        self.view_inheritance.mode = true;
        self.list_view = list;
        self.icon_display.icon_only = icon_only;
    }
    pub fn inherit_icon_size(&mut self, size: IconSize) {
        self.view_inheritance.icon_size = true;
        self.icon_display.size = size;
    }
    pub(crate) fn apply_icon_defaults(&mut self, defaults: IconDisplay) {
        if self.view_inheritance.mode {
            self.icon_display.icon_only = defaults.icon_only;
        }
        if self.view_inheritance.icon_size {
            self.icon_display.size = defaults.size;
        }
    }

    /// Whether desktop or folder items use rows instead of an icon grid.
    #[must_use]
    pub const fn list_view(&self) -> bool {
        self.list_view
    }
    pub const fn set_list_view(&mut self, enabled: bool) {
        self.view_inheritance.mode = false;
        self.list_view = enabled;
    }

    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    #[must_use]
    pub const fn rect(&self) -> RectDip {
        self.rect
    }

    #[must_use]
    pub const fn collapsed(&self) -> bool {
        self.collapsed
    }

    #[must_use]
    pub const fn auto_hide(&self) -> bool {
        self.auto_hide
    }

    #[must_use]
    pub const fn always_on_top(&self) -> bool {
        self.always_on_top
    }

    #[must_use]
    pub const fn theme(&self) -> PanelTheme {
        self.theme
    }
    pub const fn set_theme(&mut self, theme: PanelTheme) {
        self.theme = theme;
        self.inherit_theme = false;
    }

    #[must_use]
    pub const fn inherits_theme(&self) -> bool {
        self.inherit_theme
    }

    pub const fn inherit_theme(&mut self, theme: PanelTheme) {
        self.theme = theme;
        self.inherit_theme = true;
    }

    pub const fn set_always_on_top(&mut self, enabled: bool) {
        self.always_on_top = enabled;
    }

    pub const fn set_auto_hide(&mut self, enabled: bool) {
        self.auto_hide = enabled;
    }

    #[must_use]
    /// Protects window position, size, and title; content organization remains available.
    pub const fn locked(&self) -> bool {
        self.locked
    }

    #[must_use]
    pub const fn backdrop(&self) -> Backdrop {
        self.backdrop
    }

    pub fn set_title(&mut self, title: impl Into<String>) {
        self.title = title.into();
    }

    pub fn set_rect(&mut self, rect: RectDip) {
        self.rect = RectDip::from_bounds(rect.x, rect.y, rect.width, rect.height);
    }

    pub const fn set_collapsed(&mut self, collapsed: bool) {
        self.collapsed = collapsed;
    }

    pub const fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    pub const fn set_backdrop(&mut self, backdrop: Backdrop) {
        self.backdrop = backdrop;
        self.inherit_backdrop = false;
    }

    #[must_use]
    pub const fn inherits_backdrop(&self) -> bool {
        self.inherit_backdrop
    }

    pub const fn inherit_backdrop(&mut self, backdrop: Backdrop) {
        self.backdrop = backdrop;
        self.inherit_backdrop = true;
    }

    pub(crate) fn apply_appearance_defaults(&mut self, theme: PanelTheme, backdrop: Backdrop) {
        if self.inherit_theme {
            self.theme = theme;
        }
        if self.inherit_backdrop {
            self.backdrop = backdrop;
        }
    }

    pub fn copy_appearance_from(&mut self, other: &Self) {
        self.theme = other.theme;
        self.inherit_theme = other.inherit_theme;
        self.backdrop = other.backdrop;
        self.inherit_backdrop = other.inherit_backdrop;
    }
}
