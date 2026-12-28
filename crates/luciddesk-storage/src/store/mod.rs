//! Workspace database lifecycle, loading, and transactional saves.
mod codec;
mod config;
pub use config::SettingValue;
#[cfg(test)]
mod config_tests;
mod desktop_items;
mod folder_view;
pub use folder_view::{FolderDefaults, FolderPreferences};
mod geometry;
mod monitor_layout;
#[cfg(test)]
mod system_monitor_tests;
mod recovery;
pub use recovery::{BackupCapture, RestoreStatus};
mod schema;
mod tabs;

use crate::StoreError;
use luciddesk_core::{Backdrop, DesktopItem, Panel, PanelId, RectDip, Workspace};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::{collections::HashSet, path::{Path, PathBuf}};

use codec::{
    decode_backdrop, encode_backdrop, encode_pane_options, workspace_preferences,
};
use desktop_items::{DesktopWrite, load_desktop_items, write_desktop_items};

/// Stores workspace state and, for file-backed stores, application preferences.
pub struct WorkspaceStore {
    connection: Connection,
    // Dropped after the connection closes, including on Windows.
    snapshot_directory: Option<tempfile::TempDir>,
    config: Option<std::cell::RefCell<config::ConfigFile>>,
    on_change: Option<Box<dyn Fn() + Send>>,
    committed_changes: std::cell::Cell<u64>,
}

#[derive(PartialEq, Eq)]
enum SchemaCheck {
    Version,
    Full,
}

impl std::fmt::Debug for WorkspaceStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WorkspaceStore")
            .field("has_config", &self.config.is_some())
            .finish_non_exhaustive()
    }
}

impl WorkspaceStore {
    /// Installs a notification after successful writes. The callback should only
    /// enqueue work, never access this store or synchronously reenter its owner.
    pub fn set_change_callback(&mut self, callback: impl Fn() + Send + 'static) {
        self.on_change = Some(Box::new(callback));
    }

    fn notify_change(&self, previous: u64) {
        let changes = self.raw_change_count().saturating_sub(previous);
        if changes != 0 {
            self.committed_changes.set(self.committed_changes.get() + changes);
            self.emit_change();
        }
    }

    fn emit_change(&self) {
        if let Some(callback) = &self.on_change {
            callback();
        }
    }

    /// Reads an optional application preference.
    /// # Errors
    /// Returns an error if the database query fails.
    pub fn preference(&self, key: &str) -> Result<Option<String>, StoreError> {
        if config::KEYS.contains(&key)
            && let Some(config) = &self.config
        {
            return Ok(config.borrow().values.get(key).cloned());
        }
        if let Some(id) = key.strip_prefix("panel_folder_sort:") {
            return Ok(self.connection.query_row("SELECT sort_column||':'||sort_direction FROM panel_folder_settings WHERE panel_id=?1",[id],|r|r.get(0)).optional()?);
        }
        if let Some(value) = folder_view::read(&self.connection, key)? {
            return Ok(Some(value));
        }
        Ok(self
            .connection
            .query_row("SELECT value FROM metadata WHERE key=?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    /// Saves an application preference atomically.
    /// # Errors
    /// Returns an error if the database update fails.
    pub fn save_preference(&self, key: &str, value: &str) -> Result<(), StoreError> {
        let previous = self.raw_change_count();
        if config::KEYS.contains(&key)
            && let Some(config) = &self.config
        {
            self.finish_config_restore()?;
            config.borrow_mut().save(&[(key, value.to_owned())])?;
            self.notify_change(previous);
            return Ok(());
        }
        if let Some(id) = key.strip_prefix("panel_folder_sort:") {
            let (column, direction) = schema::parse_sort(value)?;
            self.connection.execute("UPDATE panel_folder_settings SET sort_column=?2,sort_direction=?3 WHERE panel_id=?1 AND (sort_column IS NOT ?2 OR sort_direction IS NOT ?3)",params![id,column,direction])?;
            self.notify_change(previous);
            return Ok(());
        }
        if folder_view::key(key).is_some() {
            let tx = self.connection.unchecked_transaction()?;
            if folder_view::write(&tx, key, value)? {
                tx.execute("DELETE FROM metadata WHERE key=?1",[key])?;
                tx.commit()?;
                self.notify_change(previous);
                return Ok(());
            }
        }
        self.connection.execute(
            "INSERT INTO metadata(key,value) VALUES (?1,?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value
             WHERE metadata.value != excluded.value",
            params![key, value],
        )?;
        self.notify_change(previous);
        Ok(())
    }

    /// Saves database-only preferences in one transaction and sends one notification.
    /// # Errors
    /// Rejects TOML and structured folder-setting keys; rolls back the entire batch on error.
    pub fn save_metadata_preferences(&self, updates: &[(&str, &str)]) -> Result<(), StoreError> {
        let previous = self.raw_change_count();
        let transaction = self.connection.unchecked_transaction()?;
        Self::write_metadata_preferences(&transaction, updates)?;
        transaction.commit()?;
        self.notify_change(previous);
        Ok(())
    }

    fn write_metadata_preferences(
        transaction: &Transaction<'_>, updates: &[(&str, &str)],
    ) -> Result<(), StoreError> {
        if updates.is_empty() { return Ok(()); }
        if updates.iter().any(|(key, _)| config::KEYS.contains(key) || key.starts_with("panel_folder_sort:") || folder_view::key(key).is_some()) {
            return Err(StoreError::InvalidData("batch requires metadata preferences".into()));
        }
        let mut statement = transaction.prepare_cached(
            "INSERT INTO metadata(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value WHERE value IS NOT excluded.value",
        )?;
        for (key, value) in updates {
            statement.execute(params![key, value])?;
        }
        Ok(())
    }

    /// Saves an icon choice and its inheritance state without writing item positions.
    /// # Errors
    /// Returns a database error without leaving a partially applied choice.
    pub fn save_panel_icons(&self, panel: &Panel) -> Result<(), StoreError> {
        let entries = panel_icon_preferences(panel)?;
        self.save_metadata_preferences(&entries.each_ref().map(|(k, v)| (k.as_str(), v.as_str())))
    }

    /// Opens or creates a `LucidDesk` workspace database.
    ///
    /// # Errors
    ///
    /// Returns an error when the database cannot be opened or initialized.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let new_workspace = matches!(path.try_exists(), Ok(false));
        let connection = Connection::open(path)?;
        let mut store = Self::from_connection(connection, SchemaCheck::Version)?;
        store.attach_config(&path.with_file_name("config.toml"), new_workspace)?;
        let journal_mode: String = store.connection.query_row(
            "PRAGMA journal_mode = WAL",
            [],
            |row| row.get(0),
        )?;
        if journal_mode.eq_ignore_ascii_case("wal") {
            store.connection.pragma_update(None, "synchronous", "NORMAL")?;
        }
        Ok(store)
    }

    #[cfg(test)]
    fn open_database(path: &Path) -> Result<Self, StoreError> {
        Self::from_connection(Connection::open(path)?, SchemaCheck::Version)
    }

    /// Creates an in-memory workspace database for tests and temporary sessions.
    ///
    /// # Errors
    ///
    /// Returns an error when the schema cannot be initialized.
    pub fn open_in_memory() -> Result<Self, StoreError> {
        let connection = Connection::open_in_memory()?;
        Self::from_connection(connection, SchemaCheck::Version)
    }

    fn from_connection(connection: Connection, schema_check: SchemaCheck) -> Result<Self, StoreError> {
        connection.execute_batch("PRAGMA foreign_keys = ON;")?;
        initialize_schema(&connection, schema_check)?;
        Ok(Self {
            connection,
            snapshot_directory: None,
            config: None,
            on_change: None,
            committed_changes: std::cell::Cell::new(0),
        })
    }

    /// Highest allocated panel ID, including deleted panels.
    /// # Errors
    /// Returns an error for invalid persisted data or a database failure.
    pub fn panel_id_high_water(&self) -> Result<u64, StoreError> {
        let parse = |value: String| value.parse::<u64>().map_err(|e| StoreError::InvalidData(e.to_string()));
        let allocated = self.preference("allocated_panel_id_high_water")?;
        let persisted = match allocated {
            Some(value) => parse(value)?,
            // Older versions included arbitrary rule targets. An exhausted
            // legacy counter can be recovered from live panels and reserved rules.
            None => self.preference("panel_id_high_water")?.map(parse).transpose()?
                .filter(|id| *id < i64::MAX as u64).unwrap_or(0),
        };
        let live: u64 = self.connection.query_row("SELECT COALESCE(MAX(id),0) FROM panels", [], |row| row.get(0))?;
        Ok(persisted.max(live))
    }

    /// IDs already referenced by rules, including rules for missing panels.
    /// # Errors
    /// Returns an error for malformed rule settings.
    pub fn classification_panel_ids(&self) -> Result<HashSet<u64>, StoreError> {
        if self.config.is_none() {
            return Ok(HashSet::new());
        }
        let (_, config) = self.classification()?;
        Ok(config.rules.into_iter().map(|rule| rule.target_panel).collect())
    }

    /// Loads the complete workspace.
    /// # Errors
    /// Returns an error for invalid persisted data or a database failure.
    pub fn load_workspace(&self) -> Result<Workspace, StoreError> {
        let global_options = self.load_pane_options()?;
        let folder_defaults = FolderDefaults::load(self)?;
        let default_layout = self.preference("desktop_panel_layout")?;
        let icon_defaults = luciddesk_core::IconDisplay {
            icon_only: self.preference("pane_icon_only")?.as_deref() == Some("true"),
            size: self.preference("pane_icon_size")?.as_deref()
                .and_then(luciddesk_core::IconSize::parse).unwrap_or(luciddesk_core::IconSize::Large),
        };
        let mut statement = self.connection.prepare(
            "SELECT p.id, p.title, p.x, p.y, p.width, p.height, p.collapsed, p.locked,
                    CASE WHEN glass.value='1' AND p.backdrop_kind IN ('acrylic','acrylic_tuned')
                         THEN replace(p.backdrop_kind,'acrylic','liquid_glass')
                         ELSE p.backdrop_kind END, p.opacity, p.color,
                    CASE WHEN wallpaper.value='1' AND p.theme='system' THEN 'wallpaper' ELSE p.theme END,
                    p.always_on_top, p.auto_hide,
                    p.kind, p.inherit_theme, p.inherit_backdrop, f.path, f.view, icons.value,
                    grid.value, free.value, list.value, opts.value, tabstyle.value, tabalign.value,
                    divider.value, showbg.value, hover.value, inheritance.value
             FROM panels p
             LEFT JOIN panel_folder_settings f ON p.kind='folder' AND f.panel_id=p.id
             LEFT JOIN metadata icons ON icons.key='panel_icon_display:' || p.id
             LEFT JOIN metadata grid ON p.kind='desktop' AND grid.key='panel_fixed_grid:' || p.id
             LEFT JOIN metadata free ON p.kind='desktop' AND free.key='panel_free_layout:' || p.id
             LEFT JOIN metadata list ON p.kind='desktop' AND list.key='panel_desktop_list:' || p.id
             LEFT JOIN metadata opts ON opts.key='panel_options:' || p.id
             LEFT JOIN metadata tabstyle ON tabstyle.key='panel_tab_style:' || p.id
             LEFT JOIN metadata tabalign ON tabalign.key='panel_tab_aligned:' || p.id
             LEFT JOIN metadata divider ON divider.key='panel_header_divider:' || p.id
             LEFT JOIN metadata glass ON glass.key='panel_liquid_glass:' || p.id
             LEFT JOIN metadata wallpaper ON wallpaper.key='panel_wallpaper_theme:' || p.id
             LEFT JOIN metadata showbg ON showbg.key='panel_show_background:' || p.id
             LEFT JOIN metadata hover ON hover.key='panel_auto_hide_hover:' || p.id
             LEFT JOIN metadata inheritance ON inheritance.key='panel_view_inheritance:' || p.id
             ORDER BY p.id",
        )?;
        let rows = statement.query_map([], |row| {
            let raw_id: i64 = row.get(0)?;
            let backdrop_kind: String = row.get(8)?;
            let opacity: Option<f32> = row.get(9)?;
            Ok(PersistedPanel {
                id: raw_id,
                title: row.get(1)?,
                rect: RectDip::from_bounds(row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?),
                collapsed: row.get(6)?,
                locked: row.get(7)?,
                backdrop_kind,
                opacity,
                color: row.get(10)?,
                theme: row.get(11)?,
                always_on_top: row.get(12)?,
                auto_hide: row.get(13)?,
                kind: row.get(14)?,
                inherit_theme: row.get(15)?,
                inherit_backdrop: row.get(16)?,
                folder_path: row.get(17)?,
                folder_view: row.get(18)?,
                icon_display: row.get(19)?,
                fixed_grid: row.get(20)?,
                free_layout: row.get(21)?,
                list_view: row.get(22)?,
                pane_options: row.get(23)?,
                tab_style: row.get(24)?,
                tab_left_aligned: row.get(25)?,
                header_divider: row.get(26)?,
                show_background: row.get(27)?,
                auto_hide_hover: row.get(28)?,
                view_inheritance: row.get(29)?,
            })
        })?;

        let mut panels = Vec::new();
        let mut legacy_views = Vec::new();
        let mut legacy_options = Vec::new();
        for row in rows {
            let mut row = row?;
            let legacy_view = row.icon_display.is_none() || row.view_inheritance.is_none();
            let saved = row.pane_options.take();
            let mut panel = row.into_panel(icon_defaults, folder_defaults, default_layout.as_deref().unwrap_or("compact"))?;
            if let Some(value) = saved {
                let raw: serde_json::Value = serde_json::from_str(&value)
                    .map_err(|_| StoreError::InvalidData("invalid panel options".into()))?;
                let version = raw.get("v").and_then(serde_json::Value::as_u64).unwrap_or(0);
                let mut options: luciddesk_core::PaneOptionsOverride = serde_json::from_value(raw)
                    .map_err(|_| StoreError::InvalidData("invalid panel options".into()))?;
                if version < 2 {
                    // Old snapshots have no override markers. Preserve every difference
                    // from this workspace, including values equal to factory defaults.
                    options.prune_matching(global_options);
                }
                // Older builds stored only the changed half of an automatic text choice.
                // Capture its effective mode before the global preference can change.
                let missing_mode = version <= 2 && options.text == Some(luciddesk_core::PanelText::Auto)
                    && options.adaptive_text.is_none();
                if missing_mode {
                    options.adaptive_text = Some(global_options.adaptive_text);
                }
                if version < 2 || missing_mode {
                    legacy_options.push((panel.id(), value, options));
                }
                panel.set_pane_options(Some(options));
            }
            if legacy_view {
                legacy_views.push((panel.id(), panel_icon_preferences(&panel)?));
            }
            panels.push(panel);
        }
        drop(statement);
        // Infer only once. A later explicit choice can equal the global value
        // and must still stay pinned, including a matching folder column mask.
        if !legacy_views.is_empty() {
            let migration = self.connection.unchecked_transaction()?;
            {
                let mut insert = migration.prepare("INSERT OR IGNORE INTO metadata(key,value) VALUES (?1,?2)")?;
                let mut inherit_columns = migration.prepare(
                    "UPDATE panel_folder_view SET visible_columns=NULL WHERE panel_id=?1 AND visible_columns=?2",
                )?;
                for (id, [(icon_key, icons), (view_key, flags)]) in legacy_views {
                    insert.execute([icon_key, icons])?;
                    if insert.execute([view_key, flags])? == 1 {
                        inherit_columns.execute(params![id.get(), folder_defaults.columns])?;
                    }
                }
            }
            migration.commit()?;
        }
        let mut workspace = Workspace::from_panels(panels)
            .map_err(|error| StoreError::InvalidData(error.to_string()))?;
        workspace.set_icon_defaults(icon_defaults);
        workspace.reconcile_desktop_items(load_desktop_items(&self.connection)?);
        let appearance = self.preference("appearance")?;
        if let Some(value) = appearance {
            let parts: Vec<_> = value.split('|').collect();
            if parts.len() != 3 && parts.len() != 4 {
                return Err(StoreError::InvalidData("invalid appearance".into()));
            }
            let theme = luciddesk_core::PanelTheme::parse(parts[0]).unwrap_or_default();
            let opacity = parts[2]
                .parse()
                .map_err(|_| StoreError::InvalidData("invalid opacity".into()))?;
            let color = parts
                .get(3)
                .filter(|v| !v.is_empty())
                .map(|v| v.parse::<u32>())
                .transpose()
                .map_err(|_| StoreError::InvalidData("invalid color".into()))?;
            let backdrop = decode_backdrop(parts[1], Some(opacity), color)?;
            let panel_theme = self.preference("panel_theme")?.as_deref().and_then(luciddesk_core::PanelTheme::parse);
            workspace.set_appearance_and_panel_theme(theme, backdrop, panel_theme);
        }
        workspace.set_pane_options(global_options);
        tabs::load(&self.connection, &mut workspace)?;
        // Migrate once, before a later global-only edit can change the comparison.
        // Leave any concurrently updated row alone.
        if !legacy_options.is_empty() {
            let tx = self.connection.unchecked_transaction()?;
            for (id, original, options) in legacy_options {
                let key = format!("panel_options:{id}");
                if options.is_empty() {
                    tx.execute("DELETE FROM metadata WHERE key=?1 AND value=?2", params![key, original])?;
                } else {
                    tx.execute(
                        "UPDATE metadata SET value=?3 WHERE key=?1 AND value=?2",
                        params![key, original, encode_panel_options(options)?],
                    )?;
                }
            }
            tx.commit()?;
        }
        Ok(workspace)
    }

    fn load_pane_options(&self) -> Result<luciddesk_core::PaneOptions, StoreError> {
        let options = self.preference("pane_options")?;
        if let Some(value) = options {
            let parts = value.split('|').collect::<Vec<_>>();
            let text_shadow = match parts.get(6).copied() {
                None | Some("auto") => luciddesk_core::TextShadow::Auto,
                Some("on") => luciddesk_core::TextShadow::On,
                Some("off") => luciddesk_core::TextShadow::Off,
                _ => return Err(StoreError::InvalidData("invalid text shadow".into())),
            };
            let adaptive_text = match parts.get(7).copied() {
                None | Some("panel") => luciddesk_core::AdaptiveText::Panel,
                Some("off") => luciddesk_core::AdaptiveText::Off,
                Some("local") => luciddesk_core::AdaptiveText::Local,
                _ => return Err(StoreError::InvalidData("invalid adaptive text".into())),
            };
            let text_shadow_style = match parts.get(8).copied() {
                None | Some("windows") => luciddesk_core::TextShadowStyle::Windows,
                Some("soft") => luciddesk_core::TextShadowStyle::Soft,
                _ => return Err(StoreError::InvalidData("invalid text shadow style".into())),
            };
            let grid_scale = if (6..=9).contains(&parts.len()) {
                let value: f32 = parts[5].parse().map_err(|_| StoreError::InvalidData("invalid grid scale".into()))?;
                let (min, max) = luciddesk_core::PaneOptions::GRID_SCALE_RANGE;
                if !(min..=max).contains(&value) { return Err(StoreError::InvalidData("invalid grid scale".into())); }
                value
            } else { 100.0 };
            let base = if (6..=9).contains(&parts.len()) { &parts[..5] } else { parts.as_slice() };
            let [radius, border, snap, text @ ..] = base else {
                return Err(StoreError::InvalidData("invalid pane options".into()));
            };
            let invalid = || StoreError::InvalidData("invalid pane options".into());
            let corner_radius = match *radius {
                "true" => 7.0,
                "false" => 0.0,
                value => value.parse::<f32>().map_err(|_| invalid())?,
            };
            if !(0.0..=luciddesk_core::PaneOptions::MAX_CORNER_RADIUS).contains(&corner_radius) {
                return Err(invalid());
            }
            Ok(luciddesk_core::PaneOptions {
                corner_radius,
                grid_scale,
                adaptive_text,
                text_shadow,
                text_shadow_style,
                border: border.parse().map_err(|_| invalid())?,
                snap: snap.parse().map_err(|_| invalid())?,
                text: match text {
                    [] | ["auto"] | ["auto", _] => luciddesk_core::PanelText::Auto,
                    ["light"] | ["light", _] => luciddesk_core::PanelText::Light,
                    ["dark"] | ["dark", _] => luciddesk_core::PanelText::Dark,
                    _ => return Err(invalid()),
                },
                text_protection: match text {
                    [] | [_] => false,
                    [_, enabled] => enabled.parse().map_err(|_| invalid())?,
                    _ => return Err(invalid()),
                },
            })
        } else {
            Ok(luciddesk_core::PaneOptions::DEFAULT)
        }
    }

    /// Updates only global pane options.
    ///
    /// # Errors
    /// Returns an error if the metadata update fails.
    pub fn save_pane_options(&self, options: luciddesk_core::PaneOptions) -> Result<(), StoreError> {
        self.save_preference("pane_options", &encode_pane_options(options))
    }

    /// Replaces the persisted workspace in one transaction.
    ///
    /// # Errors
    /// Returns an error when serialization or commit fails.
    pub fn save_workspace(&mut self, workspace: &Workspace) -> Result<(), StoreError> {
        self.save_workspace_with_layout(workspace, None)
    }

    /// Saves only the supplied desktop items in one transaction.
    ///
    /// # Errors
    /// Returns an error if an item is invalid or the transaction cannot commit.
    pub fn save_desktop_items(&mut self, items: &[DesktopItem]) -> Result<(), StoreError> {
        let previous = self.raw_change_count();
        let transaction = self.connection.transaction()?;
        write_desktop_items(&transaction, items, DesktopWrite::Patch)?;
        transaction.commit()?;
        self.notify_change(previous);
        Ok(())
    }

    /// Saves workspace rows and optional display geometry in one SQLite transaction.
    /// # Errors
    /// Returns validation or database errors without committing partial layout changes.
    pub fn save_workspace_with_layout(
        &mut self,
        workspace: &Workspace,
        layout: Option<(&str, &[(PanelId, RectDip)])>,
    ) -> Result<(), StoreError> {
        self.save_workspace_with_folder_preferences(workspace, layout, &[])
    }

    /// Commits workspace, display layout and folder preferences in one transaction.
    /// # Errors
    /// Invalid folder preferences or database errors roll back the whole operation.
    pub fn save_workspace_with_folder_preferences(
        &mut self,
        workspace: &Workspace,
        layout: Option<(&str, &[(PanelId, RectDip)])>,
        folders: &[(PanelId, FolderPreferences)],
    ) -> Result<(), StoreError> {
        self.save_workspace_with_preferences(workspace, layout, folders, &[])
    }

    /// Commits defaults and any resulting icon placement changes together.
    /// # Errors
    /// Invalid preferences or database errors roll back the whole operation.
    pub fn save_workspace_with_preferences(
        &mut self,
        workspace: &Workspace,
        layout: Option<(&str, &[(PanelId, RectDip)])>,
        folders: &[(PanelId, FolderPreferences)],
        metadata: &[(&str, &str)],
    ) -> Result<(), StoreError> {
        self.finish_config_restore()?;
        let previous = self.raw_change_count();
        let high_water = self.panel_id_high_water()?.max(workspace.panels().iter().map(|p| p.id().get()).max().unwrap_or(0));
        let transaction = self.connection.transaction()?;
        Self::write_metadata_preferences(&transaction, metadata)?;
        if high_water > 0 {
            transaction.execute("INSERT INTO metadata(key,value) VALUES ('allocated_panel_id_high_water',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value WHERE value != excluded.value", [high_water.to_string()])?;
        }
        transaction.execute("DELETE FROM metadata WHERE key='panel_id_high_water'", [])?;
        tabs::save(&transaction, workspace)?;
        if self.config.is_none() {
            if workspace.appearance().is_none() {
                transaction.execute("DELETE FROM metadata WHERE key IN ('appearance','panel_theme')", [])?;
            }
            for (key, value) in workspace_preferences(workspace)? {
                transaction.prepare_cached("INSERT INTO metadata(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value WHERE metadata.value IS NOT excluded.value")?.execute(params![key,value])?;
            }
        }
        save_panels(&transaction, workspace)?;
        folder_view::absorb(&transaction)?;
        for (id, preferences) in folders { folder_view::save_preferences(&transaction, *id, preferences)?; }
        write_desktop_items(&transaction, workspace.desktop_items(), DesktopWrite::Snapshot)?;
        let live_panels: HashSet<_> =
            workspace.panels().iter().map(|p| p.id().get()).collect();
        let old_panels: Vec<u64> = transaction
            .prepare("SELECT id FROM panels")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        for id in old_panels {
            if !live_panels.contains(&id) {
                transaction.prepare_cached("DELETE FROM panels WHERE id=?1")?.execute( [id])?;
                transaction.prepare_cached(
                    "DELETE FROM metadata WHERE key IN (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
                )?.execute(params![
                    format!("panel_icon_display:{id}"),
                    format!("panel_fixed_grid:{id}"),
                    format!("panel_free_layout:{id}"),
                    format!("panel_desktop_list:{id}"),
                    format!("panel_folder_columns:{id}"),
                    format!("panel_folder_visible_columns:{id}"),
                    format!("panel_options:{id}"),
                    format!("panel_tab_style:{id}"),
                    format!("panel_tab_aligned:{id}"),
                    format!("panel_header_divider:{id}"),
                    format!("panel_show_background:{id}"),
                    format!("panel_liquid_glass:{id}"),
                    format!("panel_wallpaper_theme:{id}"),
                    format!("panel_auto_hide_hover:{id}"),
                    format!("panel_view_inheritance:{id}"),
                ])?;
            }
        }
        if let Some((topology, entries)) = layout {
            monitor_layout::update(&transaction, topology, entries)?;
        }
        let previous_config = self.config.as_ref().map(|c| c.borrow().source.clone());
        if let Some(config) = &self.config {
            config
                .borrow_mut()
                .save(&workspace_preferences(workspace)?)?;
        }
        if let Err(error) = transaction.commit() {
            if let (Some(config), Some(source)) = (&self.config, previous_config) {
                let mut config = config.borrow_mut();
                if config.source != source {
                    config::atomic_write(&config.path, &source)?;
                    *config = config::ConfigFile::parse(config.path.clone(), source)?;
                }
            }
            return Err(error.into());
        }
        self.notify_change(previous);
        Ok(())
    }
}

fn initialize_schema(connection: &Connection, check: SchemaCheck) -> Result<(), StoreError> {
    let version: i32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version == schema::VERSION && check == SchemaCheck::Version {
        return Ok(());
    }
    if !(0..=schema::VERSION).contains(&version) {
        return Err(StoreError::InvalidData(format!(
            "数据库版本不兼容（{version}），请使用支持该版本的 LucidDesk。"
        )));
    }
    let has_tables: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%')",
        [], |row| row.get(0),
    )?;
    if has_tables {
        return schema::validate_and_upgrade(connection);
    }
    if check == SchemaCheck::Full {
        return Err(StoreError::InvalidData("备份数据库缺少工作区表。".into()));
    }
    let transaction = connection.unchecked_transaction()?;
    transaction.execute_batch(schema::SCHEMA)?;
    transaction.execute_batch(folder_view::SCHEMA)?;
    transaction.pragma_update(None, "user_version", schema::VERSION)?;
    transaction.commit()?;
    Ok(())
}

fn encode_panel_options(options: luciddesk_core::PaneOptionsOverride) -> Result<String, StoreError> {
    let mut value = serde_json::to_value(options).map_err(|e| StoreError::InvalidData(e.to_string()))?;
    value["v"] = serde_json::Value::from(2);
    serde_json::to_string(&value).map_err(|e| StoreError::InvalidData(e.to_string()))
}

fn panel_icon_preferences(panel: &Panel) -> Result<[(String, String); 2], StoreError> {
    let id = panel.id();
    let icons = panel.icon_display();
    let inheritance = serde_json::to_string(&panel.view_inheritance())
        .map_err(|e| StoreError::InvalidData(e.to_string()))?;
    Ok([
        (format!("panel_icon_display:{id}"), format!("{}|{}", icons.icon_only, icons.size.name())),
        (format!("panel_view_inheritance:{id}"), inheritance),
    ])
}

fn save_panels(transaction: &Transaction<'_>, workspace: &Workspace) -> Result<(), StoreError> {
    let mut set = transaction.prepare_cached(
        "INSERT INTO metadata(key,value) VALUES (?1,?2)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value WHERE value != excluded.value",
    )?;
    let mut clear = transaction.prepare_cached("DELETE FROM metadata WHERE key=?1")?;
    let defaults = workspace.icon_defaults();
    set.execute(["pane_icon_only", &defaults.icon_only.to_string()])?;
    set.execute(["pane_icon_size", defaults.size.name()])?;
    for panel in workspace.panels() {
        let id = panel.id();
        for (key, value) in panel_icon_preferences(panel)? {
            set.execute([key, value])?;
        }
        for (prefix, enabled) in [
            ("panel_desktop_list", panel.supports_tabs() && panel.list_view()),
            ("panel_fixed_grid", panel.fixed_grid()),
            ("panel_free_layout", panel.free_layout()),
            ("panel_liquid_glass", panel.backdrop().base() == Backdrop::LiquidGlass),
            ("panel_wallpaper_theme", panel.theme() == luciddesk_core::PanelTheme::Wallpaper),
        ] {
            let key = format!("{prefix}:{id}");
            if enabled {
                set.execute([key.as_str(), "1"])?;
            } else {
                clear.execute([key])?;
            }
        }
        let key = format!("panel_options:{id}");
        if let Some(options) = panel.pane_options().filter(|o| !o.is_empty()) {
            let encoded = encode_panel_options(options)?;
            set.execute([key.as_str(), encoded.as_str()])?;
        } else {
            clear.execute([key])?;
        }
        let background = ("panel_show_background", (!panel.show_background()).then_some("0"));
        // Retain old divider choices without copying them between tabs.
        let divider = ("panel_header_divider", panel.header_divider().map(|v| if v { "1" } else { "0" }));
        for (prefix, value) in tabs::shared_settings(panel).into_iter().chain([background, divider]) {
            let key = format!("{prefix}:{id}");
            if let Some(value) = value {
                set.execute([key.as_str(), value])?;
            } else {
                clear.execute([key])?;
            }
        }
        insert_panel(transaction, panel)?;
    }
    Ok(())
}

fn insert_panel(
    transaction: &Transaction<'_>,
    panel: &Panel,
) -> Result<(), StoreError> {
    if panel.is_monitor() {
        return Err(StoreError::InvalidData("plugin windows are not workspace panels".into()));
    }
    let id = i64::try_from(panel.id().get())
        .map_err(|_| StoreError::InvalidData("panel id exceeds SQLite range".into()))?;
    // Keep v1-compatible fallbacks in the constrained columns. The corresponding
    // glass and wallpaper flags are saved with the panel options in this transaction.
    let theme = match panel.theme() {
        luciddesk_core::PanelTheme::Wallpaper => luciddesk_core::PanelTheme::System,
        other => other,
    };
    let material = panel.backdrop();
    let base = if material.base() == Backdrop::LiquidGlass {
        Backdrop::Acrylic.with_strength(material.strength().unwrap_or(50))
    } else {
        material
    };
    let (backdrop_kind, opacity, color) = encode_backdrop(base);
    decode_backdrop(backdrop_kind, opacity, color)?;
    let rect = panel.rect();
    transaction.prepare_cached(
        "INSERT INTO panels(
             id, title, x, y, width, height,
             collapsed, locked, backdrop_kind, opacity, color, theme, always_on_top, auto_hide, kind, inherit_theme, inherit_backdrop
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17) ON CONFLICT(id) DO UPDATE SET title=excluded.title,x=excluded.x,y=excluded.y,width=excluded.width,height=excluded.height,collapsed=excluded.collapsed,locked=excluded.locked,backdrop_kind=excluded.backdrop_kind,opacity=excluded.opacity,color=excluded.color,theme=excluded.theme,always_on_top=excluded.always_on_top,auto_hide=excluded.auto_hide,kind=excluded.kind,inherit_theme=excluded.inherit_theme,inherit_backdrop=excluded.inherit_backdrop WHERE (title,x,y,width,height,collapsed,locked,backdrop_kind,opacity,color,theme,always_on_top,auto_hide,kind,inherit_theme,inherit_backdrop) IS NOT (excluded.title,excluded.x,excluded.y,excluded.width,excluded.height,excluded.collapsed,excluded.locked,excluded.backdrop_kind,excluded.opacity,excluded.color,excluded.theme,excluded.always_on_top,excluded.auto_hide,excluded.kind,excluded.inherit_theme,excluded.inherit_backdrop)",
    )?.execute(
        params![
            id,
            panel.title(),
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            panel.collapsed(),
            panel.locked(),
            backdrop_kind,
            opacity,
            color,
            theme.as_str(),
            panel.always_on_top(),panel.auto_hide(),if panel.is_search(){"search"}else if panel.folder().is_some(){"folder"}else{"desktop"},
            panel.inherits_theme(),
            panel.inherits_backdrop(),
        ],
    )?;
    if let Some(path) = panel.folder() {
        transaction.prepare_cached("INSERT INTO panel_folder_settings(panel_id,path,view) VALUES (?1,?2,?3) ON CONFLICT(panel_id) DO UPDATE SET path=excluded.path,view=excluded.view WHERE path IS NOT excluded.path OR view IS NOT excluded.view")?.execute(params![id,path.to_string_lossy(),if panel.list_view(){"list"}else{"icons"}])?;
    } else {
        transaction.prepare_cached("DELETE FROM panel_folder_settings WHERE panel_id=?1")?.execute( [id])?;
    }
    Ok(())
}

struct PersistedPanel {
    id: i64,
    title: String,
    rect: RectDip,
    collapsed: bool,
    locked: bool,
    backdrop_kind: String,
    opacity: Option<f32>,
    color: Option<u32>,
    theme: String,
    always_on_top: bool,
    auto_hide: bool,
    kind: String,
    inherit_theme: bool,
    inherit_backdrop: bool,
    folder_path: Option<String>,
    folder_view: Option<String>,
    icon_display: Option<String>,
    fixed_grid: Option<String>,
    free_layout: Option<String>,
    list_view: Option<String>,
    pane_options: Option<String>,
    tab_style: Option<String>,
    tab_left_aligned: Option<String>,
    header_divider: Option<String>,
    show_background: Option<String>,
    auto_hide_hover: Option<String>,
    view_inheritance: Option<String>,
}

impl PersistedPanel {
    fn into_panel(
        self, icon_defaults: luciddesk_core::IconDisplay, folder_defaults: FolderDefaults,
        default_layout: &str,
    ) -> Result<Panel, StoreError> {
        if ![self.rect.x, self.rect.y, self.rect.width, self.rect.height]
            .into_iter()
            .all(f32::is_finite)
            || self.rect.width <= 0.0
            || self.rect.height <= 0.0
        {
            return Err(StoreError::InvalidData("invalid panel geometry".into()));
        }
        let id = u64::try_from(self.id)
            .map_err(|_| StoreError::InvalidData("panel id is negative".into()))?;
        let backdrop = decode_backdrop(&self.backdrop_kind, self.opacity, self.color)?;

        let mut panel = Panel::new(PanelId::new(id), self.title, self.rect);
        panel.set_rect(self.rect);
        panel.set_collapsed(self.collapsed);
        panel.set_locked(self.locked);
        if self.inherit_backdrop {
            panel.inherit_backdrop(backdrop);
        } else {
            panel.set_backdrop(backdrop);
        }
        let display = if let Some(value) = self.icon_display {
            let (only, size) = value.split_once('|')
                .ok_or_else(|| StoreError::InvalidData("invalid icon display".into()))?;
            luciddesk_core::IconDisplay {
                icon_only: only.parse().map_err(|_| StoreError::InvalidData("invalid icon-only flag".into()))?,
                size: luciddesk_core::IconSize::parse(size)
                    .ok_or_else(|| StoreError::InvalidData("invalid icon size".into()))?,
            }
        } else {
            icon_defaults
        };
        panel.set_icon_display(display);
        let theme = luciddesk_core::PanelTheme::parse(&self.theme)
            .ok_or_else(|| StoreError::InvalidData("invalid panel theme".into()))?;
        if self.inherit_theme {
            panel.inherit_theme(theme);
        } else {
            panel.set_theme(theme);
        }
        panel.set_always_on_top(self.always_on_top);
        panel.set_auto_hide(self.auto_hide);
        if let Some(value) = self.tab_style {
            let style = luciddesk_core::PanelTabStyle::parse(&value)
                .ok_or_else(|| StoreError::InvalidData("invalid panel tab style".into()))?;
            panel.set_tab_style(Some(style));
        }
        panel.set_tab_left_aligned(self.tab_left_aligned.as_deref().map(|v| v == "1"));
        panel.set_header_divider(self.header_divider.as_deref().map(|v| v == "1"));
        panel.set_show_background(self.show_background.as_deref() != Some("0"));
        panel.set_auto_hide_hover(self.auto_hide_hover.as_deref().map(|v| v == "1"));
        match self.kind.as_str() {
            "search" => panel.set_search(true),
            "desktop" => {
                panel.set_fixed_grid(self.fixed_grid.as_deref() == Some("1"));
                panel.set_free_layout(self.free_layout.as_deref() == Some("1"));
                panel.set_list_view(self.list_view.as_deref() == Some("1"));
            }
            "folder" => {
                let (Some(path), Some(view)) = (self.folder_path, self.folder_view) else {
                    return Err(rusqlite::Error::QueryReturnedNoRows.into());
                };
                panel.set_folder(Some(PathBuf::from(path)));
                panel.set_list_view(view == "list");
            }
            _ => {}
        }
        let default_list = panel.folder().is_some() && folder_defaults.list;
        let inheritance = self.view_inheritance.as_deref()
            .map(serde_json::from_str::<luciddesk_core::ViewInheritance>)
            .transpose().map_err(|e| StoreError::InvalidData(e.to_string()))?
            .unwrap_or_else(|| {
                let layout = if panel.free_layout() { "free" } else if panel.fixed_grid() { "grid" } else { "compact" };
                luciddesk_core::ViewInheritance {
                    // A list has no visible icon-only choice to override.
                    mode: panel.list_view() == default_list && (default_list || display.icon_only == icon_defaults.icon_only),
                    icon_size: display.size == icon_defaults.size,
                    arrangement: !panel.supports_tabs() || layout == default_layout,
                }
            });
        panel.set_view_inheritance(inheritance);
        if inheritance.mode {
            panel.inherit_view(default_list, icon_defaults.icon_only);
        }
        Ok(panel)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod icon_display_tests {
    use super::*;
    use luciddesk_core::{IconDisplay, IconSize, ViewInheritance};

    #[test]
    fn old_views_compare_each_field_once_and_explicit_choices_stay_pinned() {
        let mut store = WorkspaceStore::open_in_memory().unwrap();
        let [one, two, three] = [1, 2, 3].map(PanelId::new);
        let mut workspace = Workspace::new();
        for id in [one, two] {
            workspace.add_panel(Panel::new(id, "Existing", RectDip::default())).unwrap();
        }
        workspace.panel_mut(two).unwrap().set_fixed_grid(true);
        store.save_workspace(&workspace).unwrap();
        store.connection.execute(
            "DELETE FROM metadata WHERE key='panel_icon_display:1' OR key LIKE 'panel_view_inheritance:%'", [],
        ).unwrap();
        store.save_metadata_preferences(&[
            ("pane_icon_only", "true"), ("pane_icon_size", "medium"),
            ("panel_icon_display:2", "false|medium"), ("desktop_panel_layout", "grid"),
        ]).unwrap();
        let migrated = store.load_workspace().unwrap();
        let first = migrated.panel(one).unwrap();
        assert_eq!(first.icon_display(), IconDisplay { icon_only: true, size: IconSize::Medium });
        assert_eq!(first.view_inheritance(), ViewInheritance { arrangement: false, ..ViewInheritance::GLOBAL });
        assert_eq!(migrated.panel(two).unwrap().view_inheritance(), ViewInheritance { mode: false, ..ViewInheritance::GLOBAL });

        // A match caused by a later global change must never undo a local choice.
        store.save_metadata_preferences(&[("pane_icon_only", "false"), ("pane_icon_size", "small")]).unwrap();
        let changes = store.raw_change_count();
        let mut loaded = store.load_workspace().unwrap();
        assert_eq!(store.raw_change_count(), changes);
        let current = IconDisplay { icon_only: false, size: IconSize::Small };
        assert!(loaded.panels().iter().all(|p| p.icon_display() == current));
        loaded.add_panel(Panel::new(three, "New", RectDip::default())).unwrap();
        assert_eq!(loaded.panel(three).unwrap().icon_display(), current);
        loaded.panel_mut(one).unwrap().set_icon_size(current.size);
        store.save_workspace(&loaded).unwrap();
        let mut restored = store.load_workspace().unwrap();
        assert_eq!(restored, loaded);
        let updated = IconDisplay { icon_only: true, size: IconSize::Large };
        restored.set_icon_defaults(updated);
        assert_eq!(restored.panel(one).unwrap().icon_display(), IconDisplay { size: current.size, ..updated });
        assert_eq!(restored.panel(two).unwrap().icon_display(), IconDisplay::DEFAULT);
        assert_eq!(restored.panel(three).unwrap().icon_display(), updated);
        restored.remove_panel(one);
        store.save_workspace(&restored).unwrap();
        assert!(store.preference("panel_icon_display:1").unwrap().is_none());
        assert!(store.preference("panel_view_inheritance:1").unwrap().is_none());
    }
}
