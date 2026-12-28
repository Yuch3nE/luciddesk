//! Per-pane edits applied to the preview candidate only.
use super::*;
use crate::pane::control;

pub(super) fn update(
    next: &mut Workspace,
    op: &Operation,
    membership: &mut bool,
) -> Result<(), (String, String)> {
    let Operation::Update {
        pane_id,
        list_view,
        icon_only,
        icon_size,
        auto_compact,
        align_icons_to_grid,
        title,
        locked,
        auto_hide,
        collapsed,
        always_on_top,
    } = op
    else {
        unreachable!("checked by preview dispatch")
    };
    let target = id(pane_id)?;
    let panel = next
        .panel(target)
        .ok_or_else(|| ("NOT_FOUND".into(), "panel does not exist".into()))?;
    if panel.is_search() {
        return Err(invalid(
            "search panel window options are controlled separately",
        ));
    }
    if panel.locked() && title.is_some() && *locked != Some(false) {
        return Err((
            "PANE_LOCKED".into(),
            "explicitly unlock the panel first".into(),
        ));
    }
    if icon_only.is_some() || icon_size.is_some() || list_view.is_some() {
        if panel.is_monitor() {
            return Err(invalid(
                "icon display options require a desktop or folder pane",
            ));
        }
        let panel = next.panel_mut(target).unwrap();
        if let Some(value) = icon_only {
            panel.set_icon_only(*value);
        }
        if let Some(value) = icon_size {
            panel.set_icon_size(match value {
                luciddesk_api::IconSize::Small => luciddesk_core::IconSize::Small,
                luciddesk_api::IconSize::Medium => luciddesk_core::IconSize::Medium,
                luciddesk_api::IconSize::Large => luciddesk_core::IconSize::Large,
            });
        }
        if let Some(value) = list_view {
            panel.set_list_view(*value);
        }
    }
    if auto_compact.is_some() || align_icons_to_grid.is_some() {
        if !next.panel(target).unwrap().supports_tabs() {
            return Err(invalid("arrangement options require a desktop pane"));
        }
        if *locked == Some(false) {
            next.panel_mut(target).unwrap().set_locked(false);
        }
        if let Some(compact) = auto_compact
            && *compact == next.panel(target).unwrap().fixed_grid()
        {
            fixed_grid::toggle(next, target).map_err(invalid)?;
            *membership = true;
        }
        if let Some(aligned) = align_icons_to_grid
            && *aligned == next.panel(target).unwrap().free_layout()
        {
            free_layout::toggle(next, target).map_err(invalid)?;
            *membership = true;
        }
        // Pinning the current arrangement changes only the preference. It
        // doesn't move desktop items or require a live Explorer connection.
        let panel = next.panel_mut(target).unwrap();
        panel.set_view_inheritance(luciddesk_core::ViewInheritance {
            arrangement: false, ..panel.view_inheritance()
        });
    }
    if let Some(title) = title {
        next.panel_mut(target).unwrap().set_title(title);
    }
    // Window options belong to every member of a tab group, including inactive tabs.
    let members = next.tab_members(&target).to_vec();
    for member in members {
        let panel = next.panel_mut(member).unwrap();
        if let Some(value) = locked {
            panel.set_locked(*value);
        }
        if let Some(value) = auto_hide {
            panel.set_auto_hide(*value);
        }
        if let Some(value) = collapsed {
            panel.set_collapsed(*value);
        }
        if let Some(value) = always_on_top {
            panel.set_always_on_top(*value);
        }
    }
    Ok(())
}

pub(super) fn folder_update(
    next: &mut Workspace,
    op: &Operation,
    store: &WorkspaceStore,
    folders: &mut HashMap<PanelId, luciddesk_storage::FolderPreferences>,
    folders_before: &mut serde_json::Map<String, Value>,
) -> Result<(), (String, String)> {
    let Operation::FolderUpdate {
        pane_id,
        path,
        list_view,
        sort_column,
        descending,
        column_widths,
        visible_columns,
    } = op
    else {
        unreachable!("checked by preview dispatch")
    };
    let target = id(pane_id)?;
    next.panel(target)
        .filter(|p| p.folder().is_some())
        .ok_or_else(|| ("NOT_FOUND".into(), "folder panel does not exist".into()))?;
    if let std::collections::hash_map::Entry::Vacant(entry) = folders.entry(target) {
        let original = store
            .folder_preferences(target)
            .map_err(|e| invalid(e.to_string()))?;
        folders_before.insert(pane_id.clone(), control::folders::preferences(&original));
        entry.insert(original);
    }
    let settings = folders.get_mut(&target).unwrap();
    if let Some(column) = sort_column {
        settings.sort_column = columns::index(*column);
    }
    if let Some(value) = descending {
        settings.descending = *value;
    }
    if let Some(widths) = column_widths {
        settings.column_widths = Some(*widths);
    }
    if let Some(columns) = visible_columns {
        settings.visible_columns = control::folders::mask(columns);
        settings.inherit_columns = false;
    }
    settings.validate().map_err(|e| invalid(e.to_string()))?;
    let panel = next.panel_mut(target).unwrap();
    if let Some(path) = path {
        panel.set_folder(Some(control::folders::path(path).map_err(invalid)?));
    }
    if let Some(value) = list_view {
        panel.set_list_view(*value);
    }
    Ok(())
}

pub(super) fn geometry(
    next: &mut Workspace,
    op: &Operation,
    monitors: &[luciddesk_window::MonitorDescriptor],
    folder_content: &control::content_layout::FolderSnapshots,
    geometry: &mut HashMap<PanelId, RectDip>,
) -> Result<(), (String, String)> {
    let Operation::Geometry {
        pane_id,
        monitor_id,
        x,
        y,
        width,
        height,
    } = op
    else {
        unreachable!("checked by preview dispatch")
    };
    let target = id(pane_id)?;
    let panel = next
        .panel(target)
        .ok_or_else(|| ("NOT_FOUND".into(), "panel does not exist".into()))?;
    if panel.locked() {
        return Err((
            "PANE_LOCKED".into(),
            "explicitly unlock the panel first".into(),
        ));
    }
    let monitor = monitors
        .iter()
        .find(|m| m.id.as_str() == monitor_id)
        .ok_or_else(|| invalid("unknown monitor ID; query monitor list again"))?;
    let minimum = if panel.is_monitor() {
        (300.0, 400.0)
    } else {
        control::content_layout::minimum(next, target, *width, folder_content)
    };
    if *width + 0.01 < minimum.0 || *height + 0.01 < minimum.1 {
        return Err(invalid(format!(
            "geometry must be at least {} x {} DIP for this panel",
            minimum.0, minimum.1
        )));
    }
    let (stored, physical) = control::geometry::convert(
        monitor,
        RectDip {
            x: *x,
            y: *y,
            width: *width,
            height: *height,
        },
    )
    .map_err(invalid)?;
    let members = next.tab_members(&target).to_vec();
    for member in members {
        next.panel_mut(member).unwrap().set_rect(stored);
        geometry.insert(member, physical);
    }
    Ok(())
}
