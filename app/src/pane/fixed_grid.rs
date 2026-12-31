//! Ordinary pane coordinates. Compact ordering remains an explicit separate mode.
use super::*;
use std::collections::HashSet;

/// Columns visible in the current viewport, used for explicit rearrangement.
pub(super) fn visible_columns(w: &Workspace, id: PanelId) -> usize {
    let width = w.panel(id).map_or(260.0, |p| p.rect().width);
    layout::desktop_grid(width, 0.0, layout::DESKTOP_ICON_SIZE, w.panel_options(id).grid_scale, w.panel(id).map(Panel::icon_display).unwrap_or_default()).columns
}
/// Coordinate stride for stable drops into a possibly scrolled grid.
pub(super) fn columns(w: &Workspace, id: PanelId) -> usize {
    let visible = visible_columns(w, id);
    match w.panel(id) {
        Some(p) if p.free_layout() => visible.max(
            (free_layout::width(w, id) / free_layout::grid(w, id).cell_width).ceil() as usize,
        ),
        Some(p) if p.fixed_grid() => visible.max(extent(w, id).0),
        _ => visible,
    }
}
pub(super) fn position(slot: usize, columns: usize) -> GridPosition {
    GridPosition::new((slot % columns.max(1)) as u32, (slot / columns.max(1)) as u32)
}

/// Walk cells directly. A flattened index can overflow even on x64 at
/// `(u32::MAX, u32::MAX)`. Resume at the first hole after the final row.
pub(super) fn next_cell(cell: GridPosition, columns: usize) -> GridPosition {
    if let Some(column) = cell.column.checked_add(1).filter(|&col| (col as usize) < columns) {
        GridPosition::new(column, cell.row)
    } else {
        GridPosition::new(0, cell.row.wrapping_add(1))
    }
}

pub(super) fn extent(w: &Workspace, id: PanelId) -> (usize, usize) {
    if w.panel(id).is_some_and(Panel::free_layout) {
        let (right, bottom) = free_layout::extent(w, id); let g = free_layout::grid(w, id);
        return ((right / g.cell_width).ceil() as usize, (bottom / g.cell_height).ceil() as usize);
    }
    w.desktop_items().iter().filter_map(|item| match item.placement() {
        DesktopPlacement::Pane { pane_id, position } if *pane_id == id => Some((position.column as usize + 1, position.row as usize + 1)),
        _ => None,
    }).fold((0, 0), |a, b| (a.0.max(b.0), a.1.max(b.1)))
}
pub(super) fn minimum_width(w: &Workspace, id: PanelId) -> f32 {
    w.tab_members(&id).iter().copied().filter(|id| w.panel(*id).is_some_and(|p| p.fixed_grid() && !p.list_view())).map(|id| {
        let width = if w.panel(id).is_some_and(Panel::free_layout) { free_layout::width(w,id) }
            else { extent(w,id).0 as f32 * free_layout::grid(w, id).cell_width };
        if width > 0.0 { width + layout::PADDING * 2.0 } else { 0.0 }
    }).fold(0.0, f32::max)
}
pub(super) fn set_position(item: &mut luciddesk_core::DesktopItem, id: PanelId, position: GridPosition, free: bool, grid: layout::Grid) {
    item.set_placement(DesktopPlacement::Pane { pane_id: id, position });
    if free { item.set_pane_position(Some(luciddesk_core::PointDip::new(position.column as f32 * grid.cell_width, position.row as f32 * grid.cell_height))); }
}
pub(super) fn toggle(w: &mut Workspace, id: PanelId) -> Result<(), String> {
    let panel = w.panel(id).ok_or("panel does not exist")?;
    if !panel.supports_tabs() { return Err("only desktop panels support fixed positions".into()); }
    let enabled = !panel.fixed_grid();
    let columns = visible_columns(w, id);
    for (slot, index) in ordered_desktop_indices(w, id).enumerate() {
        w.desktop_items_mut()[index].set_placement(DesktopPlacement::Pane {
            pane_id: id, position: if enabled { position(slot, columns) } else { GridPosition::new(slot as u32, 0) },
        });
    }
    let panel = w.panel_mut(id).unwrap();
    panel.set_free_layout(false);
    panel.set_fixed_grid(enabled);
    Ok(())
}

/// Fill empty cells without compacting other icons. Dropping one existing icon
/// on another swaps the two; a multi-item drop fills available cells from there.
pub(super) fn place(w: &mut Workspace, id: PanelId, keys: &[String], start: GridPosition) {
    if keys.is_empty() { return; }
    let columns = columns(w, id).max(start.column as usize + 1);
    let free = w.panel(id).is_some_and(Panel::free_layout);
    let grid = free_layout::grid(w, id);
    let mut selected: HashMap<_, Option<usize>> = keys.iter().map(|key| (key.as_str(), None)).collect();
    let mut occupied = HashSet::new();
    let mut swap = None;
    for (index, item) in w.desktop_items().iter().enumerate() {
        if let Some(at) = selected.get_mut(item.identity().persistent_key().as_str()) {
            at.get_or_insert(index);
            continue;
        }
        let DesktopPlacement::Pane { pane_id, position } = item.placement() else { continue };
        if *pane_id != id { continue; }
        if free {
            // A saved grid cell is only a fallback when there is no DIP position.
            let p = free_layout::point(item, grid);
            let height = layout::icon_row_height(grid, [item.display_name()].into_iter());
            let rows = (p.y / grid.cell_height).floor() as u32..((p.y + height) / grid.cell_height).ceil() as u32;
            let cols = (p.x / grid.cell_width).floor() as u32..((p.x + grid.cell_width) / grid.cell_width).ceil() as u32;
            for row in rows {
                occupied.extend(cols.clone().map(|col| (col, row)));
            }
        } else {
            occupied.insert((position.column, position.row));
            if *position == start {
                swap.get_or_insert(index);
            }
        }
    }

    let items = w.desktop_items_mut();
    if let [key] = keys
        && let Some(other) = swap
        && let Some(index) = selected[key.as_str()]
        && let DesktopPlacement::Pane { pane_id, position: old } = *items[index].placement()
        && pane_id == id
    {
        items[other].set_placement(DesktopPlacement::Pane { pane_id: id, position: old });
        occupied.remove(&(start.column, start.row));
        occupied.insert((old.column, old.row));
    }

    let mut cell = start;
    for key in keys {
        while occupied.contains(&(cell.column, cell.row)) {
            cell = next_cell(cell, columns);
        }
        if let Some(index) = selected[key.as_str()] {
            set_position(&mut items[index], id, cell, free, grid);
            occupied.insert((cell.column, cell.row));
        }
        cell = next_cell(cell, columns);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> PaneApp {
        let mut s = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        let identities: Vec<_> = s.workspace.desktop_items().iter().map(|i| i.identity().clone()).collect();
        for (at, identity) in identities.iter().enumerate() {
            s.workspace.desktop_item_mut(identity).unwrap().set_placement(DesktopPlacement::Pane {
                pane_id: id, position: GridPosition::new(at as u32, 0),
            });
        }
        toggle(&mut s.workspace, id).unwrap();
        s
    }
    fn cell(w: &Workspace, key: &str) -> GridPosition {
        match w.desktop_items().iter().find(|i| i.identity().persistent_key() == key).unwrap().placement() {
            DesktopPlacement::Pane { position, .. } => *position, _ => panic!("not in pane"),
        }
    }
    #[test]
    fn last_grid_cell_wraps_without_overwriting_other_icons() {
        let mut s = fixture();
        let id = PanelId::new(1);
        let keys: Vec<_> = ordered_desktop_items(&s.workspace, id).iter()
            .map(|i| i.identity().persistent_key()).collect();
        let last = GridPosition::new(u32::MAX, u32::MAX);
        place(&mut s.workspace, id, &keys[1..3], last);
        assert_eq!(cell(&s.workspace, &keys[1]), last);
        assert_eq!(cell(&s.workspace, &keys[0]), GridPosition::new(0, 0));
        assert_eq!(cell(&s.workspace, &keys[2]), GridPosition::new(1, 0));
    }

    #[test]
    fn an_extreme_viewport_cannot_create_unaddressable_drop_cells() {
        let s = fixture();
        let mut model = create_model(&s, PanelId::new(1)).unwrap();
        model.scroll = 2;
        let grid = model.grid(f32::MAX, 180.0);
        let (slot, _) = model.drop_destination(grid, f32::MAX, grid.content_top, luciddesk_core::PointDip::default());
        assert_eq!(position(slot, grid.columns), GridPosition::new(u32::MAX, 2));
    }

    #[test]
    fn last_grid_row_stays_visible_and_accepts_drops() {
        let mut s = fixture();
        let id = PanelId::new(1);
        s.workspace.desktop_items_mut()[0].set_placement(DesktopPlacement::Pane {
            pane_id: id, position: GridPosition::new(u32::MAX, u32::MAX),
        });
        let mut model = create_model(&s, id).unwrap();
        model.scroll = u32::MAX as usize;
        let grid = model.grid(600.0, 180.0);
        let last = model.items.len() - 1;
        assert!(model.visible_indices(grid, 0.0, 180.0).any(|i| i == last));
        let (slot, _) = model.drop_destination(grid, layout::PADDING, grid.content_top, luciddesk_core::PointDip::default());
        assert_eq!(position(slot, grid.columns), GridPosition::new(0, u32::MAX));
    }

    #[test]
    fn deleting_refreshing_and_reloading_keep_sparse_cells_without_repeat_writes() {
        let mut s = fixture(); let id = PanelId::new(1);
        let keys: Vec<_> = ordered_desktop_items(&s.workspace, id).iter().map(|i| i.identity().persistent_key()).collect();
        place(&mut s.workspace, id, &keys[..1], GridPosition::new(1, 4));
        let saved = cell(&s.workspace, &keys[0]);
        let inventory: Vec<_> = s.workspace.desktop_items().iter().filter(|i| i.identity().persistent_key() != keys[1]).cloned().collect();
        s.workspace.reconcile_desktop_items(inventory);
        normalize_pane_orders(&mut s);
        assert_eq!(cell(&s.workspace, &keys[0]), saved);
        let inventory: Vec<_> = s.workspace.desktop_items().iter().rev().map(|i| DesktopItem::new(i.identity().clone(), i.display_name())).collect();
        s.workspace.reconcile_desktop_items(inventory);
        assert_eq!(cell(&s.workspace, &keys[0]), saved);
        s.store.save_workspace(&s.workspace).unwrap();
        let restored = s.store.load_workspace().unwrap();
        assert_eq!(restored.panels(), s.workspace.panels());
        for key in [&keys[0], &keys[2]] { assert_eq!(cell(&restored, key), cell(&s.workspace, key)); }
        let changes = s.store.change_count();
        s.store.save_workspace(&restored).unwrap();
        assert_eq!(changes, s.store.change_count());
        s.workspace = restored;
        let mut model = create_model(&s, id).unwrap();
        let grid = model.grid(600.0, 180.0);
        assert_eq!(model.content_rows(grid), 5);
        assert!(grid.max_scroll(model.items.len()) > 0);
        let index = model.items.iter().position(|i| i.identity.persistent_key() == keys[0]).unwrap();
        let (x, y) = model.cell(grid, index);
        assert_eq!(model.hit(grid, x + 5.0, y + 5.0, 1.0), Some(index));
        assert_eq!(model.hit(grid, layout::PADDING + 1.0, grid.content_top + grid.cell_height * 3.0 + 1.0, 1.0), None);
        assert!(model.visible_indices(grid, y, y + grid.cell_height).any(|i| i == index));
        model.scroll = 4;
        model.scrollbar.presented = Some(3.5);
        let (x, y) = model.visual_cell(grid, index);
        assert_eq!(model.hit(grid, x + 5.0, y + 5.0, 1.0), Some(index));
        assert_eq!(model.hit(grid, x + 5.0, grid.content_top + 5.0, 1.0), None);
    }
    #[test]
    fn dragging_swaps_two_icons_and_new_items_fill_holes_only() {
        let mut s = fixture(); let id = PanelId::new(1);
        let keys: Vec<_> = ordered_desktop_items(&s.workspace, id).iter().map(|i| i.identity().persistent_key()).collect();
        let a = cell(&s.workspace, &keys[0]); let b = cell(&s.workspace, &keys[1]);
        place(&mut s.workspace, id, &keys[..1], b);
        assert_eq!(cell(&s.workspace, &keys[0]), b);
        assert_eq!(cell(&s.workspace, &keys[1]), a);
        place(&mut s.workspace, id, &keys[..1], GridPosition::new(0, 3));
        let identity = ShellIdentity::Namespace { parsing_name: "test:new-fixed-icon".into() };
        let mut inventory = s.workspace.desktop_items().to_vec();
        inventory.push(DesktopItem::new(identity.clone(), "New"));
        s.workspace.reconcile_desktop_items(inventory);
        place(&mut s.workspace, id, &[identity.persistent_key()], GridPosition::default());
        assert_eq!(cell(&s.workspace, &keys[0]), GridPosition::new(0, 3));
        assert_eq!(cell(&s.workspace, &keys[1]), a);
        assert_eq!(cell(&s.workspace, &identity.persistent_key()), b);
    }
    #[test]
    fn multi_drop_follows_selection_order_and_skips_occupied_cells() {
        let mut s = fixture();
        let id = PanelId::new(1);
        let keys: Vec<_> = ordered_desktop_items(&s.workspace, id).iter()
            .map(|item| item.identity().persistent_key()).collect();
        let first = cell(&s.workspace, &keys[0]);
        let middle = cell(&s.workspace, &keys[1]);
        let last = cell(&s.workspace, &keys[2]);
        place(&mut s.workspace, id, &[keys[2].clone(), keys[0].clone()], first);
        assert_eq!(cell(&s.workspace, &keys[2]), first);
        assert_eq!(cell(&s.workspace, &keys[1]), middle);
        assert_eq!(cell(&s.workspace, &keys[0]), last);
    }
    #[test]
    fn disabling_fixed_mode_compacts_and_folder_panels_reject_it() {
        let mut s = fixture(); let id = PanelId::new(1);
        let keys: Vec<_> = ordered_desktop_items(&s.workspace, id).iter().map(|i| i.identity().persistent_key()).collect();
        place(&mut s.workspace, id, &keys[..1], GridPosition::new(0, 4));
        toggle(&mut s.workspace, id).unwrap();
        assert!(!s.workspace.panel(id).unwrap().fixed_grid());
        assert!(ordered_desktop_items(&s.workspace, id).iter().enumerate().all(|(index, item)| matches!(item.placement(), DesktopPlacement::Pane { position, .. } if *position == GridPosition::new(index as u32, 0))));
        s.workspace.panel_mut(id).unwrap().set_folder(Some("C:/folder".into()));
        assert!(toggle(&mut s.workspace, id).is_err());
    }
    #[test]
    fn sparse_keyboard_navigation_and_dpi_hit_testing_use_cells() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_UP};
        let mut s = fixture(); let id = PanelId::new(1);
        let keys: Vec<_> = ordered_desktop_items(&s.workspace, id).iter().map(|i| i.identity().persistent_key()).collect();
        place(&mut s.workspace, id, &keys[..1], GridPosition::new(1, 5));
        let mut model = create_model(&s, id).unwrap();
        let first = model.items.iter().position(|i| i.identity.persistent_key() == keys[1]).unwrap();
        let last = model.items.iter().position(|i| i.identity.persistent_key() == keys[0]).unwrap();
        let grid = model.grid(420.0, 180.0);
        model.selected = Some(first);
        assert_eq!(model.next_selection(VK_DOWN, grid), Some(last));
        model.selected = Some(last);
        assert_eq!(model.next_selection(VK_UP, grid), Some(first));
        model.scroll = 4;
        let (x, y) = model.cell(grid, last);
        for dpi in [1.0, 1.25, 1.5, 2.0] {
            assert_eq!(model.hit(grid, x + 8.0, y + 8.0, dpi), Some(last));
        }
        let min = model.content_width();
        assert_eq!(model.cell(model.grid(800.0, 180.0), last), (x, y));
        assert!(min >= layout::PADDING * 2.0 + grid.cell_width * 3.0);
    }

    #[test]
    fn mode_and_positions_are_saved_together_and_removed_with_panel() {
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        handle(&state, id, Event::ToggleFixedGrid).unwrap();
        let mut s = state.borrow_mut();
        assert!(s.store.load_workspace().unwrap().panel(id).unwrap().fixed_grid());
        remove_panel(&mut s.workspace, id);
        let workspace = s.workspace.clone();
        s.store.save_workspace(&workspace).unwrap();
        assert!(s.store.preference("panel_fixed_grid:1").unwrap().is_none());
    }

    #[test]
    fn transfers_leave_fixed_source_holes_and_do_not_shift_destination_icons() {
        let mut s = fixture(); let source = PanelId::new(1); let target = PanelId::new(2);
        toggle(&mut s.workspace, target).unwrap();
        let keys: Vec<_> = ordered_desktop_items(&s.workspace, source).iter().map(|i| i.identity().persistent_key()).collect();
        let untouched = cell(&s.workspace, &keys[2]);
        transfer_many(&mut s, source, &[0], target, 5).unwrap();
        assert_eq!(cell(&s.workspace, &keys[2]), untouched);
        let destination = cell(&s.workspace, &keys[0]);
        transfer_many(&mut s, source, &[0], target, 0).unwrap();
        assert_eq!(cell(&s.workspace, &keys[0]), destination);
        assert_eq!(cell(&s.workspace, &keys[2]), untouched);
        let restored = s.store.load_workspace().unwrap();
        for key in &keys { assert_eq!(cell(&restored, key), cell(&s.workspace, key)); }
        toggle(&mut s.workspace, target).unwrap();
        transfer_many(&mut s, source, &[0], target, 0).unwrap();
        assert!(items_for(&s, source).is_empty());
        assert_eq!(items_for(&s, target).len(), 3);
    }

}
