//! Persistence of desktop identities and placement.
use crate::{StoreError, WorkspaceStore};
use luciddesk_core::{
    DesktopItem, DesktopPlacement, GridPosition, MonitorId, PanelId, PointDip, ShellIdentity,
};
use rusqlite::{Connection, Transaction, params};
use std::{collections::{HashMap, HashSet}, path::PathBuf};

// Keep native pixels separate from the panel's own x/y and grid cells. The
// optional metadata also works with pre-existing v1 databases and backups.
// Slot zero keeps the original keys, so existing workspaces need no migration.
// Only these internal prefixes enter GLOBs, never a monitor or identity string.
const LEGACY_LAYOUT: &str = "desktop_origin_layout_v1";
const ORIGIN_SLOTS: usize = 8;

fn layout_header(slot: usize) -> String {
    if slot == 0 { LEGACY_LAYOUT.to_owned() } else { format!("desktop_origin_layout_v2:{slot}") }
}

fn origin_prefix(slot: usize) -> String {
    if slot == 0 { "desktop_origin:".into() } else { format!("desktop_origin_v2:{slot}:") }
}

fn origin_layouts(db: &Connection) -> Result<Vec<(usize, String)>, StoreError> {
    // Replacing a header on a changed write moves it to the end. Reading a
    // layout and acknowledging unchanged positions both remain write-free.
    let mut query = db.prepare_cached(
        "SELECT key,value FROM metadata
         WHERE key=?1 OR key GLOB 'desktop_origin_layout_v2:*' ORDER BY rowid",
    )?;
    let mut rows = query.query([LEGACY_LAYOUT])?;
    let mut layouts = Vec::new();
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        if let Some(slot) = (0..ORIGIN_SLOTS).find(|&slot| layout_header(slot) == key) {
            layouts.push((slot, row.get(1)?));
        }
    }
    Ok(layouts)
}

fn desktop_point(x: f32, y: f32) -> Result<PointDip, StoreError> {
    if !x.is_finite() || !y.is_finite() {
        return Err(StoreError::InvalidData("invalid desktop coordinates".into()));
    }
    Ok(PointDip::new(x, y))
}

impl WorkspaceStore {
    /// Original Explorer slots for the current monitor and icon geometry.
    /// # Errors
    /// Reports database errors. Malformed individual slots are ignored.
    pub fn desktop_origins(&self, layout: &str) -> Result<HashMap<String, [i32; 2]>, StoreError> {
        let mut result = HashMap::new();
        let Some((slot, _)) = origin_layouts(&self.connection)?.into_iter()
            .find(|(_, key)| key == layout) else { return Ok(result); };
        let prefix = origin_prefix(slot);
        // A different connection could recycle the slot after the header read.
        let mut query = self.connection.prepare_cached(
            "SELECT key,value FROM metadata WHERE key GLOB ?1
             AND (SELECT value FROM metadata WHERE key=?2)=?3",
        )?;
        let mut rows = query.query(params![format!("{prefix}*"), layout_header(slot), layout])?;
        while let Some(row) = rows.next()? {
            let key: String = row.get(0)?;
            let value: String = row.get(1)?;
            if let Some((x, y)) = value.split_once(',')
                && let (Ok(x), Ok(y)) = (x.parse(), y.parse())
                && x != i32::MAX && y != i32::MAX
            {
                result.insert(key[prefix.len()..].to_owned(), [x, y]);
            }
        }
        Ok(result)
    }

    /// Merge a confirmed subset. Other panel items may still be loading.
    /// # Errors
    /// Reports database failures without committing a partial update.
    pub fn save_desktop_origins(
        &self,
        layout: &str,
        points: &[(String, [i32; 2])],
    ) -> Result<(), StoreError> {
        if points.is_empty() || layout.is_empty() {
            return Ok(());
        }
        let previous = self.raw_change_count();
        let tx = self.connection.unchecked_transaction()?;
        let layouts = origin_layouts(&tx)?;
        let existing = layouts.iter().find(|(_, key)| key == layout);
        let slot = existing.map(|&(slot, _)| slot)
            .or_else(|| (0..ORIGIN_SLOTS).find(|s| !layouts.iter().any(|(used, _)| used == s)))
            .unwrap_or_else(|| layouts[0].0);
        let prefix = origin_prefix(slot);
        if existing.is_none() {
            tx.execute("DELETE FROM metadata WHERE key GLOB ?1", [format!("{prefix}*")])?;
        }
        // A release or deletion may have committed while the ACK was in flight.
        let mut write = tx.prepare_cached(
            "INSERT INTO metadata(key,value)
             SELECT ?1 || identity_key, ?2 FROM desktop_items
             WHERE identity_key=?3 AND placement_kind='pane'
             ON CONFLICT(key) DO UPDATE SET value=excluded.value WHERE value!=excluded.value",
        )?;
        let mut changed = 0;
        for (key, [x, y]) in points {
            if *x != i32::MAX && *y != i32::MAX {
                changed += write.execute(params![prefix, format!("{x},{y}"), key])?;
            }
        }
        drop(write);
        if changed == 0 {
            // A late ACK must not evict a layout if all members have gone.
            return Ok(());
        }
        tx.execute("INSERT OR REPLACE INTO metadata(key,value) VALUES (?1,?2)", params![layout_header(slot), layout])?;
        tx.commit()?;
        self.notify_change(previous);
        Ok(())
    }
}

// Sparse, optional metadata keeps the v1 table and existing grid coordinates intact.
fn pane_layers(connection: &Connection) -> Result<HashMap<String, u64>, StoreError> {
    let mut query = connection.prepare_cached(
        "SELECT substr(key, length('pane_layer:') + 1), value FROM metadata WHERE key GLOB 'pane_layer:*'",
    )?;
    let rows = query.query_map([], |row| {
        let value: String = row.get(1)?;
        Ok((row.get(0)?, value.parse().unwrap_or_default()))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(super) fn load_desktop_items(connection: &Connection) -> Result<Vec<DesktopItem>, StoreError> {
    let layers = pane_layers(connection)?;
    let mut statement = connection.prepare(
        "SELECT identity_kind, identity_value, volume_id, file_id, display_name,
                placement_kind, monitor_id, x, y, pane_id, grid_column, grid_row
         FROM desktop_items ORDER BY identity_key",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(PersistedDesktopItem {
            identity_kind: row.get(0)?,
            identity_value: row.get(1)?,
            volume_id: row.get(2)?,
            file_id: row.get(3)?,
            display_name: row.get(4)?,
            placement_kind: row.get(5)?,
            monitor_id: row.get(6)?,
            x: row.get(7)?,
            y: row.get(8)?,
            pane_id: row.get(9)?,
            grid_column: row.get(10)?,
            grid_row: row.get(11)?,
        })
    })?;
    rows.map(|row| {
        let mut item = row?.into_item()?;
        if item.pane_position().is_some() && !layers.is_empty()
            && let Some(&layer) = layers.get(&item.identity().persistent_key())
        {
            item.set_pane_layer(layer);
        }
        Ok(item)
    })
    .collect()
}

#[derive(Clone, Copy)]
pub(super) enum DesktopWrite {
    Patch,
    Snapshot,
}

fn write_pane_layer(transaction: &Transaction<'_>, key: &str, layer: u64) -> Result<(), StoreError> {
    if layer == 0 {
        transaction.prepare_cached("DELETE FROM metadata WHERE key='pane_layer:' || ?1")?
            .execute([key])?;
    } else {
        transaction.prepare_cached(
            "INSERT INTO metadata(key,value) VALUES('pane_layer:' || ?1,?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value WHERE value!=excluded.value",
        )?.execute(params![key, layer.to_string()])?;
    }
    Ok(())
}

pub(super) fn write_desktop_items(
    transaction: &Transaction<'_>,
    items: &[DesktopItem],
    mode: DesktopWrite,
) -> Result<(), StoreError> {
    // Only a full snapshot may remove rows. Consume old keys as we upsert so
    // each incoming identity is formatted once, including for unchanged rows.
    let mut obsolete: HashSet<String> = match mode {
        DesktopWrite::Patch => HashSet::new(),
        DesktopWrite::Snapshot => transaction
            .prepare_cached("SELECT identity_key FROM desktop_items")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?,
    };
    let mut statement = transaction.prepare_cached("INSERT INTO desktop_items(
                 identity_key, identity_kind, identity_value, volume_id, file_id, display_name,
                 placement_kind, monitor_id, x, y, pane_id, grid_column, grid_row
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13) ON CONFLICT(identity_key) DO UPDATE SET identity_kind=excluded.identity_kind,identity_value=excluded.identity_value,volume_id=excluded.volume_id,file_id=excluded.file_id,display_name=excluded.display_name,placement_kind=excluded.placement_kind,monitor_id=excluded.monitor_id,x=excluded.x,y=excluded.y,pane_id=excluded.pane_id,grid_column=excluded.grid_column,grid_row=excluded.grid_row WHERE (identity_kind,identity_value,volume_id,file_id,display_name,placement_kind,monitor_id,x,y,pane_id,grid_column,grid_row) IS NOT (excluded.identity_kind,excluded.identity_value,excluded.volume_id,excluded.file_id,excluded.display_name,excluded.placement_kind,excluded.monitor_id,excluded.x,excluded.y,excluded.pane_id,excluded.grid_column,excluded.grid_row)")?;
    // Partial releases must not fetch layer metadata for every other pane.
    let mut layers = match mode {
        DesktopWrite::Patch => HashMap::new(),
        DesktopWrite::Snapshot => pane_layers(transaction)?,
    };
    let mut prune_origins = false;
    for item in items {
        let key = item.identity().persistent_key();
        obsolete.remove(&key);
        let (identity_kind, identity_value, volume_id, file_id) = match item.identity() {
            ShellIdentity::FileSystem {
                path,
                volume_id,
                file_id,
            } => (
                "filesystem",
                path.as_os_str().to_string_lossy(),
                volume_id.map(|value| value.to_string()),
                file_id.map(|value| value.to_string()),
            ),
            ShellIdentity::Namespace { parsing_name } => {
                ("namespace", std::borrow::Cow::Borrowed(parsing_name.as_str()), None, None)
            }
        };
        let (placement_kind, monitor_id, x, y, pane_id, grid_column, grid_row) =
            match item.placement() {
                DesktopPlacement::FreeDesktop { monitor, position } => {
                    let p = desktop_point(position.x, position.y)?;
                    ("free", Some(monitor.as_str()), Some(f64::from(p.x)), Some(f64::from(p.y)), None, None, None)
                }
                DesktopPlacement::Pane { pane_id, position } => (
                    "pane",
                    None,
                    item.pane_position().map(|p| f64::from(p.x)),
                    item.pane_position().map(|p| f64::from(p.y)),
                    Some(i64::try_from(pane_id.get()).map_err(|_| {
                        StoreError::InvalidData("pane id exceeds SQLite range".into())
                    })?),
                    Some(i64::from(position.column)),
                    Some(i64::from(position.row)),
                ),
            };
        let changed = statement.execute(
            params![
                key,
                identity_kind,
                identity_value,
                volume_id,
                file_id,
                item.display_name(),
                placement_kind,
                monitor_id,
                x,
                y,
                pane_id,
                grid_column,
                grid_row,
            ],
        )?;
        prune_origins |= changed != 0 && placement_kind == "free";
        let layer = item.pane_layer();
        if matches!(mode, DesktopWrite::Patch) || layers.remove(&key).unwrap_or_default() != layer {
            write_pane_layer(transaction, &key, layer)?;
        }
    }
    if !obsolete.is_empty() {
        prune_origins = true;
        let mut delete = transaction.prepare_cached("DELETE FROM desktop_items WHERE identity_key=?1")?;
        for key in obsolete {
            delete.execute([key])?;
        }
    }
    for key in layers.keys() {
        write_pane_layer(transaction, key, 0)?;
    }
    if prune_origins {
        let mut prune = transaction.prepare_cached(
            "DELETE FROM metadata WHERE key GLOB ?1
             AND NOT EXISTS (SELECT 1 FROM desktop_items
                 WHERE identity_key=substr(metadata.key,?2) AND placement_kind='pane')",
        )?;
        for (slot, _) in origin_layouts(transaction)? {
            let prefix = origin_prefix(slot);
            prune.execute(params![format!("{prefix}*"), prefix.len() + 1])?;
        }
    }
    Ok(())
}

struct PersistedDesktopItem {
    identity_kind: String,
    identity_value: String,
    volume_id: Option<String>,
    file_id: Option<String>,
    display_name: String,
    placement_kind: String,
    monitor_id: Option<String>,
    x: Option<f32>,
    y: Option<f32>,
    pane_id: Option<i64>,
    grid_column: Option<i64>,
    grid_row: Option<i64>,
}

impl PersistedDesktopItem {
    fn into_item(self) -> Result<DesktopItem, StoreError> {
        let identity = match self.identity_kind.as_str() {
            "filesystem" => ShellIdentity::FileSystem {
                path: PathBuf::from(self.identity_value),
                volume_id: parse_optional(self.volume_id.as_deref(), "volume id")?,
                file_id: parse_optional(self.file_id.as_deref(), "file id")?,
            },
            "namespace" => ShellIdentity::Namespace {
                parsing_name: self.identity_value,
            },
            kind => {
                return Err(StoreError::InvalidData(format!(
                    "unknown desktop identity {kind}"
                )));
            }
        };
        let placement = match self.placement_kind.as_str() {
            "free" => DesktopPlacement::FreeDesktop {
                monitor: MonitorId::new(required(self.monitor_id, "monitor id")?),
                position: desktop_point(
                    required(self.x, "desktop x")?,
                    required(self.y, "desktop y")?,
                )?,
            },
            "pane" => DesktopPlacement::Pane {
                pane_id: PanelId::new(
                    u64::try_from(required(self.pane_id, "pane id")?)
                        .map_err(|_| StoreError::InvalidData("pane id is negative".into()))?,
                ),
                position: GridPosition::new(
                    u32::try_from(required(self.grid_column, "grid column")?).map_err(|_| {
                        StoreError::InvalidData("grid column is outside u32 range".into())
                    })?,
                    u32::try_from(required(self.grid_row, "grid row")?).map_err(|_| {
                        StoreError::InvalidData("grid row is outside u32 range".into())
                    })?,
                ),
            },
            kind => {
                return Err(StoreError::InvalidData(format!(
                    "unknown desktop placement {kind}"
                )));
            }
        };
        let mut item = DesktopItem::new(identity, self.display_name);
        item.set_placement(placement);
        if self.placement_kind == "pane" {
            match (self.x, self.y) {
                (Some(x), Some(y)) if x.is_finite() && y.is_finite() && x >= 0.0 && y >= 0.0 => item.set_pane_position(Some(PointDip::new(x, y))),
                (None, None) => {},
                _ => return Err(StoreError::InvalidData("invalid pane coordinates".into())),
            }
        }
        Ok(item)
    }
}

fn parse_optional<T: std::str::FromStr>(
    value: Option<&str>,
    label: &str,
) -> Result<Option<T>, StoreError> {
    value
        .map(|value| {
            value
                .parse()
                .map_err(|_| StoreError::InvalidData(format!("invalid {label}")))
        })
        .transpose()
}

fn required<T>(value: Option<T>, label: &str) -> Result<T, StoreError> {
    value.ok_or_else(|| StoreError::InvalidData(format!("missing {label}")))
}
