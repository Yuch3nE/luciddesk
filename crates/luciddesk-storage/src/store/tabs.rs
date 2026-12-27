//! Tab grouping is workspace metadata; existing panel/content IDs stay intact.
use super::StoreError;
use luciddesk_core::{PaneTabs, Panel, PanelId, Workspace};
use rusqlite::{Connection, OptionalExtension};

pub(super) fn shared_settings(panel: &Panel) -> [(&'static str, Option<&'static str>); 4] {
    let flag = |enabled| if enabled { "1" } else { "0" };
    [
        ("panel_tab_style", panel.tab_style().map(|style| style.name())),
        ("panel_tab_aligned", panel.tab_left_aligned().map(flag)),
        ("panel_header_divider", panel.header_divider().map(flag)),
        ("panel_auto_hide_hover", panel.auto_hide_hover().map(flag)),
    ]
}

pub(super) fn load(connection: &Connection, workspace: &mut Workspace) -> Result<(), StoreError> {
    let raw: Option<String> = connection
        .query_row(
            "SELECT value FROM metadata WHERE key='pane_tabs_v1'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let Some(raw) = raw.filter(|raw| !raw.is_empty()) else {
        return Ok(());
    };
    let invalid = || StoreError::InvalidData("invalid pane tabs".into());
    let id = |raw: &str| {
        raw.parse::<u64>()
            .ok()
            .filter(|id| *id > 0)
            .map(PanelId::new)
            .ok_or_else(invalid)
    };
    let groups = raw
        .split(';')
        .map(|group| {
            let (active, members) = group.split_once(':').ok_or_else(invalid)?;
            Ok(PaneTabs {
                active: id(active)?,
                members: members.split(',').map(id).collect::<Result<_, _>>()?,
            })
        })
        .collect::<Result<Vec<_>, StoreError>>()?;
    // Capture differences before set_tab_groups copies the active tab's
    // settings in memory. A subsequent selection only persists the active ID.
    let mut changes = Vec::new();
    for group in &groups {
        let source = shared_settings(workspace.panel(group.active).ok_or_else(invalid)?);
        for &id in &group.members {
            if id == group.active {
                continue;
            }
            let member = shared_settings(workspace.panel(id).ok_or_else(invalid)?);
            for ((prefix, value), (_, old)) in source.into_iter().zip(member) {
                if value != old {
                    changes.push((
                        format!("{prefix}:{}", group.active),
                        format!("{prefix}:{id}"),
                        old,
                        value,
                    ));
                }
            }
        }
    }
    workspace
        .set_tab_groups(groups)
        .map_err(|error| StoreError::InvalidData(error.to_string()))?;
    if changes.is_empty() {
        return Ok(());
    }

    // Only migrate a validated group, without overwriting a concurrent edit.
    let tx = connection.unchecked_transaction()?;
    let read = |key: &str| -> rusqlite::Result<Option<String>> {
        tx.query_row("SELECT value FROM metadata WHERE key=?1", [key], |row| row.get(0))
            .optional()
    };
    if read("pane_tabs_v1")?.as_deref() != Some(raw.as_str()) {
        return Ok(());
    }
    for (source, key, old, value) in changes {
        if read(&source)?.as_deref() != value || read(&key)?.as_deref() != old {
            continue;
        }
        if let Some(value) = value {
            tx.execute(
                "INSERT INTO metadata(key,value) VALUES (?1,?2)
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                [key.as_str(), value],
            )?;
        } else {
            tx.execute("DELETE FROM metadata WHERE key=?1", [key])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub(super) fn save(connection: &Connection, workspace: &Workspace) -> Result<(), StoreError> {
    let value = workspace
        .tab_groups()
        .iter()
        .map(|group| {
            format!(
                "{}:{}",
                group.active.get(),
                group
                    .members
                    .iter()
                    .map(|id| id.get().to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            )
        })
        .collect::<Vec<_>>()
        .join(";");
    if value.is_empty() {
        connection.execute("DELETE FROM metadata WHERE key='pane_tabs_v1'", [])?;
    } else {
        connection.execute("INSERT INTO metadata(key,value) VALUES ('pane_tabs_v1',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value WHERE value != excluded.value", [&value])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WorkspaceStore;
    use luciddesk_core::{PanelTabStyle, RectDip};

    fn legacy_tab_store() -> WorkspaceStore {
        let mut store = WorkspaceStore::open_in_memory().unwrap();
        let [one, two] = [1, 2].map(PanelId::new);
        let mut workspace = Workspace::from_panels(vec![
            Panel::new(one, "One", RectDip::default()),
            Panel::new(two, "Two", RectDip::default()),
        ])
        .unwrap();
        // Older workspaces could save different overrides on each tab. The
        // active member need not be first, and None must remain inherited.
        let active = workspace.panel_mut(two).unwrap();
        active.set_tab_style(Some(PanelTabStyle::Button));
        active.set_tab_left_aligned(Some(false));
        active.set_auto_hide_hover(Some(true));
        let other = workspace.panel_mut(one).unwrap();
        other.set_tab_style(Some(PanelTabStyle::Tab));
        other.set_header_divider(Some(false));
        other.set_show_background(false);
        store.save_workspace(&workspace).unwrap();
        store.save_preference("pane_tabs_v1", "2:1,2").unwrap();
        store
    }

    #[test]
    fn legacy_tab_overrides_survive_selection_only_saves() {
        let store = legacy_tab_store();
        let [one, two] = [1, 2].map(PanelId::new);
        let mut live = store.load_workspace().unwrap();
        let before = store.connection.total_changes();
        live.set_tab_groups(vec![PaneTabs {
            members: vec![one, two],
            active: one,
        }])
        .unwrap();
        store.save_active_tab(two, one).unwrap();
        let loaded = store.load_workspace().unwrap();
        assert_eq!(loaded, live);
        assert_eq!(store.connection.total_changes(), before + 1);
        for panel in loaded.panels() {
            assert_eq!(panel.tab_style(), Some(PanelTabStyle::Button));
            assert_eq!(panel.tab_left_aligned(), Some(false));
            assert_eq!(panel.header_divider(), None);
            assert_eq!(panel.auto_hide_hover(), Some(true));
            assert_eq!(panel.show_background(), panel.id() == two);
        }
    }

    #[test]
    fn legacy_tab_migration_is_atomic_and_requires_valid_groups() {
        let store = legacy_tab_store();
        store.save_preference("pane_tabs_v1", "2:1,2,1").unwrap();
        assert!(store.load_workspace().is_err());
        assert_eq!(store.preference("panel_tab_style:1").unwrap().as_deref(), Some("tab"));
        store.save_preference("pane_tabs_v1", "2:1,2").unwrap();
        store.connection.execute_batch(
            "CREATE TEMP TRIGGER reject_divider BEFORE DELETE ON metadata
             WHEN OLD.key='panel_header_divider:1' BEGIN SELECT RAISE(ABORT,'test failure'); END;"
        ).unwrap();
        assert!(store.load_workspace().is_err());
        assert_eq!(store.preference("panel_tab_style:1").unwrap().as_deref(), Some("tab"));
        assert_eq!(store.preference("panel_tab_aligned:1").unwrap(), None);
        store.connection.execute_batch("DROP TRIGGER reject_divider").unwrap();
        store.load_workspace().unwrap();
        assert_eq!(store.preference("panel_tab_style:1").unwrap().as_deref(), Some("button"));
    }

    #[test]
    fn tabs_round_trip_without_rewriting_unchanged_groups_and_reject_bad_references() {
        let mut store = WorkspaceStore::open_in_memory().unwrap();
        let mut workspace = Workspace::new();
        for id in 1..=3 {
            workspace
                .add_panel(Panel::new(
                    PanelId::new(id),
                    format!("Tab {id}"),
                    RectDip::default(),
                ))
                .unwrap();
        }
        workspace
            .set_tab_groups(vec![PaneTabs {
                members: vec![PanelId::new(3), PanelId::new(1), PanelId::new(2)],
                active: PanelId::new(1),
            }])
            .unwrap();
        store.save_workspace(&workspace).unwrap();
        assert_eq!(store.load_workspace().unwrap(), workspace);
        let before = store.change_count();
        store.save_workspace(&workspace).unwrap();
        assert_eq!(store.change_count(), before);
        assert_eq!(
            store.backup_snapshot().unwrap().load_workspace().unwrap(),
            workspace
        );
        workspace.panel_mut(PanelId::new(3)).unwrap().set_folder(Some("C:/Files".into()));
        store.save_workspace(&workspace).unwrap();
        store.save_preference("pane_tabs_v1", "1:1,3").unwrap();
        assert!(store.load_workspace().is_err());
        assert_eq!(store.preference("pane_tabs_v1").unwrap().as_deref(), Some("1:1,3"));
        store.save_preference("pane_tabs_v1", "1:1,99").unwrap();
        assert!(store.load_workspace().is_err());
    }
}

impl super::WorkspaceStore {
    /// Persists only the active member of an existing tab group.
    /// # Errors
    /// Rejects stale selection or a target outside the saved group.
    pub fn save_active_tab(&self, from: PanelId, to: PanelId) -> Result<(), StoreError> {
        let previous = self.raw_change_count();
        let tx = self.connection.unchecked_transaction()?;
        let raw: String = tx.query_row("SELECT value FROM metadata WHERE key='pane_tabs_v1'", [], |r| r.get(0))?;
        let invalid = || StoreError::InvalidData("saved tab group changed; reload before selecting".into());
        let mut found = false;
        let mut groups = Vec::new();
        for group in raw.split(';') {
            let (active, members) = group.split_once(':').ok_or_else(invalid)?;
            let active = active.parse::<u64>().map_err(|_| invalid())?;
            let ids = members.split(',').map(str::parse::<u64>).collect::<Result<Vec<_>, _>>().map_err(|_| invalid())?;
            if ids.contains(&from.get()) {
                if found || active != from.get() || !ids.contains(&to.get()) {
                    return Err(invalid());
                }
                found = true;
                groups.push(format!("{}:{members}", to.get()));
            } else {
                groups.push(group.to_owned());
            }
        }
        if !found { return Err(invalid()); }
        let value = groups.join(";");
        tx.execute("UPDATE metadata SET value=?1 WHERE key='pane_tabs_v1' AND value IS NOT ?1", [&value])?;
        tx.commit()?;
        self.notify_change(previous);
        Ok(())
    }
}
