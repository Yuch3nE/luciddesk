//! Cache complete settings while a reentrant message cannot borrow `PaneApp`.
use super::*;

pub(super) struct Snapshot {
    pub(super) panels: Vec<Panel>,
    pub(super) appearance: (PanelTheme, Backdrop),
    pub(super) options: luciddesk_core::PaneOptions,
    pub(super) panel_theme: Option<PanelTheme>,
    pub(super) folder_defaults: folder::Defaults,
    pub(super) layout_defaults: layout_defaults::Mode,
    pub(super) folder_entry_mode: folder::EntryMode,
    pub(super) show_panels_enabled: bool,
    pub(super) show_panels_shortcut: show_hotkey::Shortcut,
    pub(super) chosen_language: String,
    pub(super) graphics_preferences: luciddesk_core::GraphicsPreferences,
    pub(super) graphics_adapters: Option<Vec<luciddesk_window::composition::AdapterChoice>>,
    pub(super) preference_revision: Option<u64>,
    pub(super) resolved_theme: Option<(PanelTheme, bool)>,
    #[cfg(test)]
    pub(super) reads: isize,
    pub(super) search_enabled: bool,
    pub(super) desktop: runtime::DesktopStatus,
    pub(super) cli_enabled: bool,
    pub(super) auto_check_updates: bool,
    pub(super) desktop_double_click: bool,
    pub(super) classification_config: Result<Arc<luciddesk_core::Classification>, luciddesk_storage::StoreError>,
    pub(super) backup_policy: recovery::Policy,
    pub(super) backup_view: recovery::View,
}

impl Snapshot {
    pub(super) fn new(state: &PaneApp) -> Result<Self, String> {
        Ok(Self {
            panels: state.workspace.panels().to_vec(),
            appearance: state.visible_appearance(),
            options: state.visible_options(),
            panel_theme: state.workspace.panel_theme_override(),
            folder_defaults: folder::Defaults::load(&state.store).map_err(|e| e.to_string())?,
            layout_defaults: layout_defaults::Mode::load(&state.store)?,
            folder_entry_mode: folder::EntryMode::current(state)?,
            show_panels_enabled: show_hotkey::enabled(&state.store),
            show_panels_shortcut: show_hotkey::settings(&state.store),
            chosen_language: state.store.preference("language").ok().flatten().unwrap_or_else(|| "system".into()),
            graphics_preferences: luciddesk_core::GraphicsPreferences::default(),
            graphics_adapters: None,
            preference_revision: None,
            resolved_theme: None,
            #[cfg(test)]
            reads: 0,
            search_enabled: false,
            desktop: runtime::DesktopStatus::Unavailable,
            cli_enabled: control::enabled(&state.store),
            auto_check_updates: crate::updates::automatic_enabled(&state.store),
            desktop_double_click: desktop_toggle::enabled(&state.store),
            classification_config: state.store.classification_rules(),
            backup_policy: recovery::Policy::default(),
            backup_view: recovery::View::default(),
        })
    }
}

impl SettingsWindow {
    pub(super) fn refresh_snapshot(&mut self, state: &Rc<RefCell<PaneApp>>, message: Message) -> (bool, bool) {
        let Message { hwnd, msg, wp, .. } = message;
        let mut snapshot_changed = self.host.refresh_typography().unwrap_or(false);
        if msg == WM_ACTIVATE && wp & 0xffff != WA_INACTIVE as usize {
            self.snapshot.preference_revision = None;
            self.nav.plugin_dirty = true;
        }
        let available = if let Ok(state) = state.try_borrow() {
            if self.snapshot.panels != state.workspace.panels() {
                self.snapshot.panels = state.workspace.panels().to_vec();
                snapshot_changed = true;
            }
            let current = runtime::desktop_status(&state);
            if self.snapshot.desktop != current {
                self.snapshot.desktop = current;
                self.diagnostics_copied = false;
            }
            if matches!(self.nav.page, BACKUP_PAGE | BACKUP_HISTORY_PAGE) {
                let fresh = recovery::view(&state);
                snapshot_changed |= fresh != self.snapshot.backup_view;
                self.snapshot.backup_view = fresh;
                self.nav.backup_offset =
                    clamp_backup_offset(self.nav.backup_offset, self.snapshot.backup_view.records.len());
            }
            snapshot_changed |= self.refresh_preferences(&state, hwnd);
            self.snapshot.options = state.visible_options();
            self.snapshot.appearance = state.visible_appearance();
            self.snapshot.panel_theme = state.workspace.panel_theme_override();
            true
        } else {
            false
        };
        if available && std::mem::take(&mut self.nav.plugin_dirty) {
            if let Some(id) = &self.nav.selected_plugin {
                if plugin_content::pages().iter().any(|plugin| &plugin.id == id) {
                    self.nav.plugin_document = Some((id.clone(), plugin_content::load(id)));
                } else {
                    self.nav.selected_plugin = None;
                    self.nav.page = PLUGINS_PAGE;
                    self.nav.plugin_document = None;
                    self.scroll.jump(0.0);
                }
            } else {
                self.nav.plugin_document = None;
            }
            snapshot_changed = true;
        }
        let at = self.snapshot.panels.iter().position(|p| p.id() == self.nav.selected).unwrap_or(0);
        let panel = self.snapshot.panels.get(at);
        if let Some(p) = panel {
            self.nav.selected = p.id();
        }
        (available, snapshot_changed)
    }

    fn refresh_preferences(&mut self, state: &PaneApp, hwnd: HWND) -> bool {
        let mut snapshot_changed = false;
        let revision = state.store.change_count();
        if self.snapshot.preference_revision != Some(revision) {
            #[cfg(test)]
            {
                self.snapshot.reads += 1;
            }
            self.snapshot.preference_revision = Some(revision);
            let previous = (
                self.snapshot.cli_enabled,
                self.snapshot.auto_check_updates,
                self.snapshot.desktop_double_click,
                self.snapshot.backup_policy,
                self.snapshot.folder_defaults,
                self.snapshot.layout_defaults,
                self.snapshot.folder_entry_mode,
                self.snapshot.show_panels_enabled,
                self.snapshot.show_panels_shortcut,
            );
            self.snapshot.search_enabled =
                everything_settings::configured_enabled(&state.store).unwrap_or(self.snapshot.search_enabled);
            self.snapshot.cli_enabled = control::enabled(&state.store);
            self.updates.borrow_mut().load_route(&state.store);
            self.snapshot.auto_check_updates = crate::updates::automatic_enabled(&state.store);
            self.snapshot.desktop_double_click = desktop_toggle::enabled(&state.store);
            self.snapshot.backup_policy =
                recovery::Policy::load(&state.store).unwrap_or(self.snapshot.backup_policy);
            self.snapshot.folder_defaults = folder::Defaults::load(&state.store).unwrap_or_default();
            self.snapshot.layout_defaults = layout_defaults::Mode::load(&state.store).unwrap_or_default();
            self.snapshot.folder_entry_mode = folder::EntryMode::current(state).unwrap_or_default();
            self.snapshot.show_panels_enabled = show_hotkey::enabled(&state.store);
            self.snapshot.show_panels_shortcut = show_hotkey::settings(&state.store);
            if self.classification_page.sync_store(state, hwnd) {
                self.snapshot.classification_config = state.store.classification_rules();
                snapshot_changed |= self.nav.page == CLASSIFICATION_PAGE;
                if self.nav.page == CLASSIFICATION_PAGE {
                    self.input.pressed = None;
                }
            }
            let language = state.store.preference("language").ok().flatten().unwrap_or_else(|| "system".into());
            snapshot_changed |= self.snapshot.chosen_language != language;
            self.snapshot.chosen_language = language;
            if let Ok(preferences) = state.store.graphics_preferences() {
                snapshot_changed |= preferences != self.snapshot.graphics_preferences;
                self.snapshot.graphics_preferences = preferences;
            }
            snapshot_changed |= previous
                != (
                    self.snapshot.cli_enabled,
                    self.snapshot.auto_check_updates,
                    self.snapshot.desktop_double_click,
                    self.snapshot.backup_policy,
                    self.snapshot.folder_defaults,
                    self.snapshot.layout_defaults,
                    self.snapshot.folder_entry_mode,
                    self.snapshot.show_panels_enabled,
                    self.snapshot.show_panels_shortcut,
                );
        }
        snapshot_changed
    }

    pub(super) fn resolve_theme(&mut self) -> bool {
        let palette = theme::resolved(self.snapshot.appearance.0);
        let dark = match self.snapshot.resolved_theme {
            Some((mode, dark)) if mode == palette => dark,
            _ => {
                let dark = theme::is_dark(palette);
                self.snapshot.resolved_theme = Some((palette, dark));
                dark
            }
        };
        theme::set_message_appearance(self.snapshot.appearance.0, self.snapshot.appearance.1);
        dark
    }
}
