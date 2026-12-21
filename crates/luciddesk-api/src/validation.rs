//! State-independent checks shared by shortcuts, plan clients and app admission.
use crate::{Operation, Plan};
use std::collections::HashSet;

impl Plan {
    /// # Errors
    /// Returns the first invalid operation or incompatible combination.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(1..=256).contains(&self.operations.len()) {
            return Err("expected 1..256 operations");
        }
        for op in &self.operations {
            if self.operations.len() > 1 {
                if op.is_runtime() {
                    return Err("runtime operations must be submitted in separate plans");
                }
                if matches!(op, Operation::SettingsUpdate { .. }) {
                    return Err(
                        "settings.update must be the only operation; batch fields in values",
                    );
                }
            }
            op.validate()?;
        }
        Ok(())
    }
}

impl Operation {
    #[must_use]
    pub fn is_runtime(&self) -> bool {
        matches!(
            self,
            Self::BackupCreate {}
                | Self::BackupExport { .. }
                | Self::BackupRestore { .. }
                | Self::StartupSet { .. }
                | Self::FolderNavigate { .. }
                | Self::FolderRefresh { .. }
                | Self::FolderBack { .. }
                | Self::FolderHome { .. }
                | Self::SearchQuery { .. }
                | Self::SearchRefresh { .. }
                | Self::SearchMore { .. }
        )
    }

    fn validate_update(&self) -> Result<(), &'static str> {
        match self {
            Self::Update {
                title: None,
                list_view: None,
                icon_only: None,
                icon_size: None,
                auto_compact: None,
                align_icons_to_grid: None,
                locked: None,
                auto_hide: None,
                collapsed: None,
                always_on_top: None,
                pane_id: _,
            } => Err("update requires at least one field"),
            Self::Update {
                auto_compact: Some(true),
                align_icons_to_grid: Some(false),
                ..
            } => Err("auto_compact=true requires grid alignment"),
            Self::FolderUpdate {
                path: None,
                list_view: None,
                sort_column: None,
                descending: None,
                column_widths: None,
                visible_columns: None,
                pane_id: _,
            } => Err("folder update requires at least one field"),
            Self::FolderUpdate {
                visible_columns: Some(columns),
                ..
            } if !columns.contains(&crate::FolderColumn::Name) => {
                Err("name column must remain visible")
            }
            Self::FolderUpdate {
                visible_columns: Some(columns),
                ..
            } if columns.len() > 4
                || columns
                    .iter()
                    .enumerate()
                    .any(|(i, c)| columns[..i].contains(c)) =>
            {
                Err("expected 1..4 distinct visible columns")
            }
            Self::FolderUpdate {
                column_widths: Some(widths),
                ..
            } if !widths.iter().all(|&width| width > 0.0 && width < 1.0)
                || (widths.iter().copied().map(f64::from).sum::<f64>() - 1.0).abs() >= 0.001 =>
            {
                Err("column widths must be positive fractions summing to one")
            }
            Self::SettingsUpdate { values } if values.is_empty() => {
                Err("settings update requires at least one field")
            }
            _ => Ok(()),
        }
    }

    /// # Errors
    /// Checks the wire fields without consulting any application state.
    pub fn validate(&self) -> Result<(), &'static str> {
        self.validate_panel_ids()?;
        self.validate_update()?;
        match self {
            Self::StartupSet {
                expected_status, ..
            } if !matches!(
                expected_status.as_str(),
                "off" | "enabled" | "disabled_by_windows"
            ) =>
            {
                Err("invalid expected startup status")
            }
            Self::FolderCreate { path, .. }
            | Self::FolderNavigate { path, .. }
            | Self::FolderUpdate {
                path: Some(path), ..
            } if path.is_empty() => Err("folder path must not be empty"),
            Self::SearchQuery { query, .. }
                if query.contains('\0') || query.encode_utf16().count() > 32767 =>
            {
                Err("search query exceeds 32767 UTF-16 units or contains NUL")
            }
            Self::TabReorder { pane_ids, .. }
                if pane_ids.len() < 2
                    || pane_ids.iter().collect::<HashSet<_>>().len() != pane_ids.len() =>
            {
                Err("tab order requires at least two distinct panel IDs")
            }
            Self::Create { title, reference }
            | Self::FolderCreate {
                title, reference, ..
            } => {
                if reference.is_empty() || crate::exceeds_limit(reference, 128) {
                    return Err("invalid panel ref");
                }
                validate_title(title)
            }
            Self::Update {
                title: Some(title), ..
            } => validate_title(title),
            Self::Assign {
                pane_id, pane_ref, ..
            } if pane_id.is_some() == pane_ref.is_some() || pane_ref.as_deref() == Some("") => {
                Err("provide exactly one of pane_id/pane_ref")
            }
            Self::Assign { item_ids, .. } | Self::Release { item_ids } => validate_items(item_ids),
            // Reordering an already empty pane is a valid no-op.
            Self::Reorder { item_ids, .. } if !item_ids.is_empty() => validate_items(item_ids),
            Self::Position { item_id, .. } if item_id.is_empty() => Err("empty item ID"),
            Self::Position {
                column, row, x, y, ..
            } => match (column, row, x, y) {
                (Some(0..=10_000), Some(0..=10_000), None, None) => Ok(()),
                (None, None, Some(x), Some(y))
                    if (0.0..=1_000_000.0).contains(x) && (0.0..=1_000_000.0).contains(y) =>
                {
                    Ok(())
                }
                _ => Err("provide either column/row in 0..10000 or x/y in 0..1000000 DIP"),
            },
            _ => self.validate_layout(),
        }
    }

    fn validate_layout(&self) -> Result<(), &'static str> {
        match self {
            Self::Geometry { monitor_id, .. } | Self::Arrange { monitor_id, .. }
                if monitor_id.is_empty() =>
            {
                Err("monitor ID must not be empty")
            }
            Self::Geometry {
                x,
                y,
                width,
                height,
                ..
            } if ![x, y, width, height].iter().all(|v| v.is_finite())
                || *x < 0.0
                || *y < 0.0
                || *width <= 0.0
                || *height <= 0.0 =>
            {
                Err("geometry requires nonnegative coordinates and positive dimensions")
            }
            Self::Arrange { columns, .. }
                if !(1..=16).contains(&columns.len())
                    || columns.iter().any(Vec::is_empty)
                    || columns.iter().map(Vec::len).sum::<usize>() > 256 =>
            {
                Err("expected 1..16 nonempty panel columns, at most 256 panels")
            }
            Self::FolderFit {
                max_rows: Some(n), ..
            } if !(1..=10_000).contains(n) => Err("max_rows must be 1..10000"),
            Self::Fit {
                icon_columns: n, ..
            }
            | Self::Arrange {
                icon_columns: n, ..
            }
            | Self::Snap {
                icon_columns: Some(n),
                ..
            }
            | Self::FolderFit {
                icon_columns: Some(n),
                ..
            } if !(1..=64).contains(n) => Err("icon_columns must be 1..64"),
            _ => Ok(()),
        }
    }
}

fn validate_items(item_ids: &[String]) -> Result<(), &'static str> {
    if !(1..=10_000).contains(&item_ids.len()) {
        return Err("expected 1..10000 items");
    }
    let mut seen = HashSet::with_capacity(item_ids.len());
    for id in item_ids {
        if id.is_empty() {
            return Err("empty item ID");
        }
        if !seen.insert(id) {
            return Err("duplicate item ID");
        }
    }
    Ok(())
}

fn validate_title(title: &str) -> Result<(), &'static str> {
    if title.trim().is_empty() || crate::exceeds_limit(title, 256) {
        return Err("title must contain 1..256 characters");
    }
    Ok(())
}
