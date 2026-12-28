//! Workspace membership and appearance defaults.
use crate::{
    Backdrop, DesktopItem, PaneOptions, Panel, PanelId, PanelTheme, ShellIdentity, ShellIdentityIndex,
};
use std::collections::HashSet;
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub struct Workspace {
    appearance: Option<(PanelTheme, Backdrop)>,
    panel_theme: Option<PanelTheme>,
    pane_options: PaneOptions,
    icon_defaults: crate::IconDisplay,
    panels: Vec<Panel>,
    desktop_items: Vec<DesktopItem>,
    tabs: Vec<PaneTabs>,
}

/// Ordered content panes sharing one window. Content IDs keep their identities.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaneTabs {
    pub members: Vec<PanelId>,
    pub active: PanelId,
}

impl Default for Workspace {
    fn default() -> Self {
        Self::new()
    }
}

impl Workspace {
    #[must_use]
    pub const fn pane_options(&self) -> PaneOptions {
        self.pane_options
    }
    #[must_use]
    pub fn panel_options(&self, id: PanelId) -> PaneOptions {
        self.panel(id)
            .and_then(Panel::pane_options)
            .map_or(self.pane_options, |overrides| overrides.apply(self.pane_options))
    }

    #[must_use]
    pub const fn icon_defaults(&self) -> crate::IconDisplay { self.icon_defaults }
    pub fn set_icon_defaults(&mut self, value: crate::IconDisplay) {
        self.icon_defaults = value;
        for panel in &mut self.panels {
            panel.apply_icon_defaults(value);
        }
    }

    pub fn apply_folder_view_default(&mut self, list: bool) {
        for panel in &mut self.panels {
            if panel.folder().is_some() && panel.view_inheritance().mode {
                panel.inherit_view(list, self.icon_defaults.icon_only);
            }
        }
    }

    pub fn set_pane_options(&mut self, options: PaneOptions) {
        self.pane_options = options;
    }

    #[must_use]
    pub const fn new() -> Self {
        Self {
            panels: Vec::new(),
            appearance: None,
            panel_theme: None,
            pane_options: PaneOptions::DEFAULT,
            icon_defaults: crate::IconDisplay::DEFAULT,
            desktop_items: Vec::new(),
            tabs: Vec::new(),
        }
    }

    /// Builds a workspace from an existing panel collection.
    ///
    /// # Errors
    ///
    /// Returns [`WorkspaceError::DuplicatePanel`] when panel IDs are not unique.
    pub fn from_panels(panels: Vec<Panel>) -> Result<Self, WorkspaceError> {
        let mut ids = HashSet::with_capacity(panels.len());
        for panel in &panels {
            if !ids.insert(panel.id()) {
                return Err(WorkspaceError::DuplicatePanel(panel.id()));
            }
        }
        Ok(Self {
            panels,
            appearance: None,
            panel_theme: None,
            pane_options: PaneOptions::DEFAULT,
            icon_defaults: crate::IconDisplay::DEFAULT,
            desktop_items: Vec::new(),
            tabs: Vec::new(),
        })
    }

    #[must_use]
    pub fn panels(&self) -> &[Panel] {
        &self.panels
    }

    #[must_use]
    pub fn desktop_items(&self) -> &[DesktopItem] {
        &self.desktop_items
    }

    pub fn desktop_items_mut(&mut self) -> &mut [DesktopItem] {
        &mut self.desktop_items
    }

    #[must_use]
    pub fn desktop_item(&self, identity: &ShellIdentity) -> Option<&DesktopItem> {
        self.desktop_items
            .iter()
            .find(|item| item.identity().equivalent_to(identity))
    }

    pub fn desktop_item_mut(&mut self, identity: &ShellIdentity) -> Option<&mut DesktopItem> {
        self.desktop_items
            .iter_mut()
            .find(|item| item.identity().equivalent_to(identity))
    }

    /// Reconciles a fresh Shell inventory while preserving placement for surviving identities.
    pub fn reconcile_desktop_items(&mut self, inventory: impl IntoIterator<Item = DesktopItem>) {
        let previous = &self.desktop_items;
        if previous.is_empty() {
            self.desktop_items = inventory.into_iter().collect();
            return;
        }
        // A short scan is cheaper than building two hash tables for a tiny desktop.
        let index = (previous.len() > 8)
            .then(|| previous.iter().map(DesktopItem::identity).collect::<ShellIdentityIndex>());
        self.desktop_items = inventory
            .into_iter()
            .map(|mut incoming| {
                let existing = match &index {
                    Some(index) => index.position(incoming.identity()).map(|at| &previous[at]),
                    None => self.desktop_item(incoming.identity()),
                };
                if let Some(item) = existing {
                    incoming.copy_placement_from(item);
                }
                incoming
            })
            .collect();
    }

    /// Adds a panel to this workspace.
    ///
    /// # Errors
    ///
    /// Returns [`WorkspaceError::DuplicatePanel`] when the ID is already present.
    pub fn add_panel(&mut self, mut panel: Panel) -> Result<(), WorkspaceError> {
        if self.panel(panel.id()).is_some() {
            return Err(WorkspaceError::DuplicatePanel(panel.id()));
        }
        let (theme, backdrop) = self.panel_defaults();
        panel.apply_appearance_defaults(theme, backdrop);
        panel.apply_icon_defaults(self.icon_defaults);
        self.panels.push(panel);
        Ok(())
    }

    #[must_use]
    pub fn panel(&self, id: PanelId) -> Option<&Panel> {
        self.panels.iter().find(|panel| panel.id() == id)
    }

    pub fn panel_mut(&mut self, id: PanelId) -> Option<&mut Panel> {
        self.panels.iter_mut().find(|panel| panel.id() == id)
    }

    pub fn remove_panel(&mut self, id: PanelId) -> Option<Panel> {
        let index = self.panels.iter().position(|panel| panel.id() == id)?;
        for group in &mut self.tabs {
            let position = group.members.iter().position(|member| *member == id);
            group.members.retain(|member| *member != id);
            if group.active == id && !group.members.is_empty() {
                group.active = group.members[position.unwrap_or(0).min(group.members.len() - 1)];
            }
        }
        self.tabs.retain(|group| group.members.len() > 1);
        Some(self.panels.remove(index))
    }

    #[must_use]
    pub fn tab_groups(&self) -> &[PaneTabs] { &self.tabs }

    #[must_use]
    pub fn tab_group(&self, id: PanelId) -> Option<&PaneTabs> {
        self.tabs.iter().find(|group| group.members.contains(&id))
    }

    /// Members in tab order, or the supplied ID alone when it is not in a group.
    #[must_use]
    pub fn tab_members<'a>(&'a self, id: &'a PanelId) -> &'a [PanelId] {
        self.tab_group(*id).map_or(std::slice::from_ref(id), |group| &group.members)
    }

    #[must_use]
    pub fn tab_visible(&self, id: PanelId) -> bool {
        self.tab_group(id).is_none_or(|group| group.active == id)
    }

    /// Replaces tab groups only after validating every content reference.
    /// # Errors
    /// Rejects duplicate, missing, non-desktop, or inactive-member references.
    pub fn set_tab_groups(&mut self, groups: Vec<PaneTabs>) -> Result<(), WorkspaceError> {
        let mut seen = HashSet::new();
        if groups.iter().any(|group| group.members.len() < 2
            || !group.members.contains(&group.active)
            || group.members.iter().any(|id| !seen.insert(*id)
                || self.panel(*id).is_none_or(|panel| !panel.supports_tabs()))) {
            return Err(WorkspaceError::InvalidTabs);
        }
        self.tabs = groups;
        self.sync_tab_windows();
        Ok(())
    }

    /// Share window state and tab-bar chrome while retaining each tab's own appearance and overrides.
    pub fn sync_tab_windows(&mut self) {
        for group in self.tabs.clone() {
            let Some(source) = self.panel(group.active).cloned() else { continue; };
            for id in group.members {
                if let Some(panel) = self.panel_mut(id) {
                    panel.set_rect(source.rect());
                    panel.set_collapsed(source.collapsed());
                    panel.set_locked(source.locked());
                    panel.set_auto_hide(source.auto_hide());
                    panel.set_always_on_top(source.always_on_top());
                    panel.set_tab_style(source.tab_style());
                    panel.set_tab_left_aligned(source.tab_left_aligned());
                    panel.set_auto_hide_hover(source.auto_hide_hover());
                }
            }
        }
    }

    #[must_use]
    pub const fn appearance(&self) -> Option<(PanelTheme, Backdrop)> {
        self.appearance
    }

    /// A legacy workspace may lack global preferences. Never promote a local
    /// override to the default for another panel.
    #[must_use]
    pub fn appearance_or_default(&self) -> (PanelTheme, Backdrop) {
        self.appearance.unwrap_or_else(|| (
            self.panels.iter().find(|p| p.inherits_theme()).map_or(PanelTheme::System, Panel::theme),
            self.panels.iter().find(|p| p.inherits_backdrop()).map_or(Backdrop::DEFAULT, Panel::backdrop),
        ))
    }

    /// None means that panels inherit the application theme.
    #[must_use]
    pub const fn panel_theme_override(&self) -> Option<PanelTheme> {
        self.panel_theme
    }

    #[must_use]
    pub fn panel_defaults(&self) -> (PanelTheme, Backdrop) {
        let (app, backdrop) = self.appearance_or_default();
        (self.panel_theme.unwrap_or(app), backdrop)
    }

    pub fn set_panel_theme_override(&mut self, theme: Option<PanelTheme>) {
        let (app, backdrop) = self.appearance_or_default();
        self.set_appearance_and_panel_theme(app, backdrop, theme);
    }

    /// Updates defaults for new panels without overwriting existing overrides.
    pub fn set_appearance_defaults(&mut self, theme: PanelTheme, backdrop: Backdrop) {
        self.appearance = Some((theme, backdrop));
    }

    pub fn set_appearance(&mut self, theme: PanelTheme, backdrop: Backdrop) {
        self.set_appearance_and_panel_theme(theme, backdrop, self.panel_theme);
    }

    /// Apply both defaults in one pass, preserving explicit per-panel choices.
    pub fn set_appearance_and_panel_theme(
        &mut self, theme: PanelTheme, backdrop: Backdrop, panel_theme: Option<PanelTheme>,
    ) {
        self.set_appearance_defaults(theme, backdrop);
        self.panel_theme = panel_theme;
        let theme = panel_theme.unwrap_or(theme);
        for panel in &mut self.panels {
            panel.apply_appearance_defaults(theme, backdrop);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceError {
    DuplicatePanel(PanelId),
    InvalidTabs,
}

impl fmt::Display for WorkspaceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicatePanel(id) => write!(formatter, "panel {} already exists", id.get()),
            Self::InvalidTabs => formatter.write_str("invalid pane tab group"),
        }
    }
}

impl std::error::Error for WorkspaceError {}
