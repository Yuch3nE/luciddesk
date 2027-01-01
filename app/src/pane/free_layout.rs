//! Free icon positions are DIPs relative to the pane content origin.
use super::*;
use luciddesk_core::{DesktopItem, PointDip};

pub(super) fn grid(w: &Workspace, id: PanelId) -> layout::Grid {
    layout::desktop_grid(
        0.0,
        0.0,
        layout::DESKTOP_ICON_SIZE,
        w.panel_options(id).grid_scale,
        w.panel(id).map(Panel::icon_display).unwrap_or_default(),
    )
}
pub(super) fn point(item: &DesktopItem, g: layout::Grid) -> PointDip {
    item.pane_position()
        .unwrap_or_else(|| match item.placement() {
            DesktopPlacement::Pane { position, .. } => PointDip::new(
                position.column as f32 * g.cell_width,
                position.row as f32 * g.cell_height,
            ),
            _ => PointDip::default(),
        })
}
pub(super) fn width(w: &Workspace, id: PanelId) -> f32 {
    let g=grid(w, id);
    w.desktop_items().iter().filter(|i|matches!(i.placement(),DesktopPlacement::Pane { pane_id,.. } if *pane_id==id))
        .map(|i|point(i,g).x+g.cell_width).fold(0.0,f32::max)
}
pub(super) fn extent(w: &Workspace, id: PanelId) -> (f32, f32) {
    let g = grid(w, id);
    w.desktop_items().iter().filter(|i| matches!(i.placement(),DesktopPlacement::Pane { pane_id, .. } if *pane_id==id))
        .fold((0.0_f32, 0.0_f32), |(right, bottom), item| {
            let p = point(item, g);
            (
                right.max(p.x + g.cell_width),
                bottom.max(p.y + layout::icon_row_height(g, [item.display_name()].into_iter())),
            )
        })
}
pub(super) fn toggle(w: &mut Workspace, id: PanelId) -> Result<(), String> {
    let panel = w.panel(id).ok_or("panel does not exist")?;
    if !panel.supports_tabs() {
        return Err("only desktop panels support free positions".into());
    }
    let enable = !panel.free_layout();
    if !panel.fixed_grid() { fixed_grid::toggle(w, id)?; }
    let g = grid(w, id);
    w.panel_mut(id).unwrap().set_free_layout(enable);
    if enable {
        for item in w.desktop_items_mut() {
            if matches!(item.placement(), DesktopPlacement::Pane { pane_id, .. } if *pane_id == id) {
                item.set_pane_position(Some(point(item, g)));
            }
        }
    } else {
        // Round in the unbounded content grid before choosing a stride. The
        // viewport must not clamp icons in horizontally scrolled content.
        let positions: Vec<_> = ordered_desktop_indices(w, id)
            .map(|index| {
                let p = point(&w.desktop_items()[index], g);
                (index, GridPosition::new(
                    (p.x / g.cell_width).round() as u32,
                    (p.y / g.cell_height).round() as u32,
                ))
            })
            .collect();
        let columns = positions.iter().map(|(_, p)| p.column as usize + 1)
            .max().unwrap_or(1).max(fixed_grid::visible_columns(w, id));
        let mut used = std::collections::HashSet::new();
        for (index, mut position) in positions {
            while !used.insert((position.column, position.row)) {
                position = fixed_grid::next_cell(position, columns);
            }
            w.desktop_items_mut()[index].set_placement(DesktopPlacement::Pane { pane_id: id, position });
        }
    }
    Ok(())
}

/// Translate the selection as a group. Overlap is intentional in free mode.
pub(super) fn move_items(
    w: &mut Workspace,
    source: PanelId,
    target: PanelId,
    keys: &[String],
    anchor: &str,
    destination: PointDip,
) -> Result<(), String> {
    let g = grid(w, source);
    let fixed = w.panel(source).is_some_and(Panel::fixed_grid);
    let columns = fixed_grid::visible_columns(w, source);
    let selected: std::collections::HashSet<_> = keys.iter().map(String::as_str).collect();
    let mut origin = None;
    let mut positions: Vec<_> = ordered_desktop_indices(w, source)
        .enumerate()
        .filter_map(|(slot, index)| {
            let item = &w.desktop_items()[index];
            let key = item.identity().persistent_key();
            if !selected.contains(key.as_str()) { return None; }
            let p = if fixed {
                point(item, g)
            } else {
                PointDip::new(
                    (slot % columns) as f32 * g.cell_width,
                    (slot / columns) as f32 * g.cell_height,
                )
            };
            if key == anchor { origin = Some((index, p)); }
            Some((index, p))
        })
        .collect();
    let (grabbed, origin) = origin.ok_or("dragged item is no longer available")?;
    if positions.len() != selected.len() {
        return Err("dragged selection is no longer available".into());
    }
    if !w.panel(target).is_some_and(Panel::free_layout) {
        return Err("target panel is unavailable".into());
    }
    // Keep the selected layers together, with the grabbed icon on top.
    positions.sort_by_key(|&(i, _)| (i == grabbed, w.desktop_items()[i].pane_layer()));
    let delta = PointDip::new(destination.x - origin.x, destination.y - origin.y);
    place_dragged(w, target, positions, delta);
    Ok(())
}

/// Anchor at the first Shell item. Without relative positions, wrap the
/// selection in Shell order starting at the pointer.
pub(super) fn drop_desktop(
    w: &mut Workspace,
    id: PanelId,
    keys: &[String],
    at: PointDip,
    offsets: Option<&[PointDip]>,
) {
    if keys.is_empty() { return; }
    let g = grid(w, id);
    let offsets = offsets.filter(|points| points.len() == keys.len());
    let columns = fixed_grid::visible_columns(w, id)
        .saturating_sub((at.x / g.cell_width).floor() as usize).max(1);
    let mut slots: HashMap<_, _> = keys.iter().enumerate().map(|(i, k)| (k.as_str(), i)).collect();
    let positions = w.desktop_items().iter().enumerate().filter_map(|(i, item)| {
        let slot = slots.remove(item.identity().persistent_key().as_str())?;
        let offset = offsets.map_or_else(
            || PointDip::new((slot % columns) as f32 * g.cell_width, (slot / columns) as f32 * g.cell_height),
            |points| points[slot],
        );
        Some((i, offset))
    }).collect();
    place_dragged(w, id, positions, at);
}

fn place_dragged(w: &mut Workspace, id: PanelId, positions: Vec<(usize, PointDip)>, delta: PointDip) {
    // Clamp the whole group to the content origin without compressing gaps.
    let dx = positions.iter().fold(delta.x, |dx, (_, p)| dx.max(-p.x));
    let dy = positions.iter().fold(delta.y, |dy, (_, p)| dy.max(-p.y));
    let g = grid(w, id);
    let mut layer = w.desktop_items().iter()
        .filter(|i| matches!(i.placement(), DesktopPlacement::Pane { pane_id, .. } if *pane_id == id))
        .map(DesktopItem::pane_layer).max().unwrap_or(0);
    for (index, offset) in positions {
        let p = PointDip::new(offset.x + dx, offset.y + dy);
        let item = &mut w.desktop_items_mut()[index];
        item.set_placement(DesktopPlacement::Pane {
            pane_id: id,
            position: GridPosition::new((p.x / g.cell_width) as u32, (p.y / g.cell_height) as u32),
        });
        item.set_pane_position(Some(p));
        layer = layer.saturating_add(1);
        item.set_pane_layer(layer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn fixture() -> PaneApp {
        let mut s = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        let identities: Vec<_> = s
            .workspace
            .desktop_items()
            .iter()
            .map(|i| i.identity().clone())
            .collect();
        for (at, identity) in identities.iter().enumerate() {
            s.workspace
                .desktop_item_mut(identity)
                .unwrap()
                .set_placement(DesktopPlacement::Pane {
                    pane_id: id,
                    position: GridPosition::new(at as u32, 0),
                });
        }
        fixed_grid::toggle(&mut s.workspace, id).unwrap();
        toggle(&mut s.workspace, id).unwrap();
        s
    }
    #[test]
    fn extreme_free_positions_keep_both_scrollbars_inside_their_tracks() {
        use crate::pane::scrollbar::Bar;
        let mut s = fixture();
        s.workspace.desktop_items_mut()[0].set_pane_position(Some(PointDip::new(f32::MAX, f32::MAX)));
        let mut model = create_model(&s, PanelId::new(1)).unwrap();
        model.scroll_x = f32::MAX;
        model.scroll = usize::MAX;
        let vertical = Bar::for_model(&model, 600.0, 350.0).unwrap();
        let horizontal = Bar::horizontal(&model, 600.0, 350.0).unwrap();
        for bar in [vertical, horizontal] {
            assert!(bar.track.thumb_start.is_finite());
            assert_eq!(bar.track.thumb_start + bar.track.thumb_length, bar.track.start + bar.track.length);
            assert_eq!(bar.drag_to(bar.track.start + bar.track.length, 0.0), bar.max);
        }
    }

    #[test]
    fn extreme_free_positions_do_not_overflow_or_merge_on_grid_conversion() {
        let mut s = fixture();
        let id = PanelId::new(1);
        for item in &mut s.workspace.desktop_items_mut()[..2] {
            item.set_pane_position(Some(PointDip::new(f32::MAX, f32::MAX)));
        }
        toggle(&mut s.workspace, id).unwrap();
        let cells: HashSet<_> = s.workspace.desktop_items().iter().map(|item| {
            let DesktopPlacement::Pane { position, .. } = *item.placement() else { unreachable!() };
            (position.column, position.row)
        }).collect();
        assert_eq!(cells.len(), s.workspace.desktop_items().len());
    }

    #[test]
    fn stale_free_selection_does_not_index_a_removed_icon() {
        let s = fixture();
        let mut model = create_model(&s, PanelId::new(1)).unwrap();
        let grid = model.grid(640.0, 480.0);
        model.selected = Some(model.items.len());
        assert_eq!(model.next_selection(windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_DOWN, grid), None);
    }

    #[test]
    fn stale_drag_anchor_or_missing_destination_leaves_the_whole_selection_in_place() {
        let mut s = fixture();
        let id = PanelId::new(1);
        let keys: Vec<_> = ordered_desktop_items(&s.workspace, id).iter()
            .map(|item| item.identity().persistent_key()).collect();
        let before = s.workspace.desktop_items().to_vec();
        for (target, anchor) in [(id, "no-longer-present"), (PanelId::new(999), keys[1].as_str())] {
            assert!(move_items(&mut s.workspace, id, target, &keys, anchor, PointDip::new(95.0, 45.0)).is_err());
            assert_eq!(s.workspace.desktop_items(), before);
        }
    }

    #[test]
    fn cross_panel_drag_uses_destination_icon_grid() {
        let mut s = fixture();
        let source = PanelId::new(1);
        let target = PanelId::new(2);
        let mut options = s.workspace.pane_options();
        options.grid_scale = 150.0;
        s.workspace.set_pane_options(options);
        let p = s.workspace.panel_mut(target).unwrap();
        p.set_fixed_grid(true);
        p.set_free_layout(true);
        p.set_icon_display(luciddesk_core::IconDisplay { icon_only: true, size: luciddesk_core::IconSize::Medium });
        let key = s.workspace.desktop_items()[0].identity().persistent_key();
        move_items(&mut s.workspace, source, target, &[key.clone()], &key, PointDip::new(92.0, 92.0)).unwrap();
        let item = s.workspace.desktop_items().iter().find(|i| i.identity().persistent_key() == key).unwrap();
        assert_eq!(item.pane_position(), Some(PointDip::new(92.0, 92.0)));
        // Medium icon-only cells are 96 DIP, so 92 DIP is still inside the first cell.
        assert_eq!(item.placement(), &DesktopPlacement::Pane { pane_id: target, position: GridPosition::new(0, 0) });
    }

    #[test]
    fn coordinates_survive_refresh_reload_and_unchanged_save() {
        let mut s = fixture();
        let id = PanelId::new(1);
        let key = s.workspace.desktop_items()[0].identity().persistent_key();
        move_items(
            &mut s.workspace,
            id,
            id,
            &[key.clone()],
            &key,
            PointDip::new(31.25, 253.5),
        )
        .unwrap();
        let inventory: Vec<_> = s
            .workspace
            .desktop_items()
            .iter()
            .map(|i| DesktopItem::new(i.identity().clone(), i.display_name()))
            .collect();
        s.workspace.reconcile_desktop_items(inventory);
        normalize_pane_orders(&mut s);
        s.store.save_workspace(&s.workspace).unwrap();
        let restored = s.store.load_workspace().unwrap();
        assert!(restored.panel(id).unwrap().free_layout());
        let item = restored
            .desktop_items()
            .iter()
            .find(|i| i.identity().persistent_key() == key)
            .unwrap();
        assert_eq!(item.pane_position(), Some(PointDip::new(31.25, 253.5)));
        let count = s.store.change_count();
        s.store.save_workspace(&restored).unwrap();
        assert_eq!(s.store.change_count(), count);
    }
    #[test]
    fn group_translation_preserves_offsets_and_clamps_as_a_group() {
        let mut s = fixture();
        let id = PanelId::new(1);
        let g = grid(&s.workspace, PanelId::new(1));
        let items = ordered_desktop_items(&s.workspace, id);
        let keys: Vec<_> = items
            .iter()
            .map(|i| i.identity().persistent_key())
            .collect();
        let original: Vec<_> = items.iter().map(|i| point(i, g)).collect();
        move_items(
            &mut s.workspace,
            id,
            id,
            &keys[..2],
            &keys[1],
            PointDip::new(-30.0, -10.0),
        )
        .unwrap();
        let find = |key: &str| {
            point(
                s.workspace
                    .desktop_items()
                    .iter()
                    .find(|i| i.identity().persistent_key() == key)
                    .unwrap(),
                g,
            )
        };
        let a = find(&keys[0]);
        let b = find(&keys[1]);
        assert_eq!(b.x - a.x, original[1].x - original[0].x);
        assert_eq!(b.y - a.y, original[1].y - original[0].y);
        assert!(a.x >= 0.0 && a.y >= 0.0 && b.x >= 0.0 && b.y >= 0.0);
        assert_eq!(find(&keys[2]), original[2]);
    }
    #[test]
    fn overlap_hits_topmost_and_scroll_and_dpi_use_free_coordinates() {
        let mut s = fixture();
        let id = PanelId::new(1);
        for item in s.workspace.desktop_items_mut() {
            item.set_pane_position(Some(PointDip::new(27.5, 237.25)));
        }
        let mut m = create_model(&s, id).unwrap();
        let g = m.grid(600.0, 180.0);
        assert!(g.scroll_limit.unwrap() > 0);
        m.scroll = g.cell_height as usize;
        let (x, y) = m.cell(g, 0);
        assert_eq!(x, layout::PADDING + 27.5);
        assert_eq!(y, g.content_top + 237.25 - g.cell_height);
        for scale in [1.0, 1.25, 1.5, 2.0] {
            assert_eq!(m.hit(g, x + 10.0, y + 10.0, scale), Some(m.items.len() - 1));
        }
        assert_eq!(
            m.hit(g, layout::PADDING + 1.0, g.content_top + 1.0, 1.0),
            None
        );
        assert!(m.visible_indices(g, y, y + 50.0).next().is_some());
    }
    #[test]
    fn alignment_resolves_overlap_and_auto_arrange_clears_coordinates() {
        let mut s = fixture();
        let id = PanelId::new(1);
        for item in s.workspace.desktop_items_mut() {
            item.set_pane_position(Some(PointDip::new(27.5, 37.25)));
        }
        toggle(&mut s.workspace, id).unwrap();
        assert!(!s.workspace.panel(id).unwrap().free_layout());
        let positions: HashSet<_> = s
            .workspace
            .desktop_items()
            .iter()
            .map(|i| match i.placement() {
                DesktopPlacement::Pane { position, .. } => (position.column, position.row),
                _ => panic!(),
            })
            .collect();
        assert_eq!(positions.len(), s.workspace.desktop_items().len());
        assert!(
            s.workspace
                .desktop_items()
                .iter()
                .all(|i| i.pane_position().is_none())
        );
        toggle(&mut s.workspace, id).unwrap();
        fixed_grid::toggle(&mut s.workspace, id).unwrap();
        assert!(!s.workspace.panel(id).unwrap().free_layout());
        assert!(
            s.workspace
                .desktop_items()
                .iter()
                .all(|i| i.pane_position().is_none())
        );
    }
    #[test]
    fn alignment_rounds_into_hidden_columns_without_clamping_to_old_extent() {
        let mut s = fixture();
        let id = PanelId::new(1);
        let g = grid(&s.workspace, PanelId::new(1));
        let key = ordered_desktop_items(&s.workspace, id)[0].identity().persistent_key();
        move_items(&mut s.workspace, id, id, &[key.clone()], &key,
            PointDip::new(7.8 * g.cell_width, 1.7 * g.cell_height)).unwrap();
        let mut rect = s.workspace.panel(id).unwrap().rect();
        rect.width = layout::PADDING * 2.0 + g.cell_width * 2.0;
        s.workspace.panel_mut(id).unwrap().set_rect(rect);
        toggle(&mut s.workspace, id).unwrap();
        let item = s.workspace.desktop_items().iter().find(|i| i.identity().persistent_key() == key).unwrap();
        assert_eq!(item.placement(), &DesktopPlacement::Pane { pane_id: id, position: GridPosition::new(8, 2) });
        assert!(item.pane_position().is_none());
    }

    #[test]
    fn incoming_icons_avoid_free_rectangles_and_sort_is_explicit() {
        let mut s = fixture();
        let id = PanelId::new(1);
        let keys: Vec<_> = ordered_desktop_items(&s.workspace, id)
            .iter()
            .map(|i| i.identity().persistent_key())
            .collect();
        move_items(
            &mut s.workspace,
            id,
            id,
            &keys[..1],
            &keys[0],
            PointDip::new(20.0, 20.0),
        )
        .unwrap();
        fixed_grid::place(&mut s.workspace, id, &keys[1..2], GridPosition::new(0, 0));
        let items = ordered_desktop_items(&s.workspace, id);
        let a = items
            .iter()
            .find(|i| i.identity().persistent_key() == keys[0])
            .unwrap();
        let b = items
            .iter()
            .find(|i| i.identity().persistent_key() == keys[1])
            .unwrap();
        let g = grid(&s.workspace, PanelId::new(1));
        let p = point(a, g);
        let q = point(b, g);
        assert!(
            q.x + g.cell_width <= p.x
                || q.x >= p.x + g.cell_width
                || q.y >= p.y + layout::icon_row_height(g, [a.display_name()].into_iter())
        );
        let order = sorting::Order::Name { descending: false, folders: &HashSet::new() };
        sorting::apply_order(&mut s.workspace, id, order).unwrap();
        assert!(s.workspace.panel(id).unwrap().free_layout());
        assert!(
            s.workspace
                .desktop_items()
                .iter()
                .all(|i| i.pane_position().is_some())
        );
        let m = create_model(&s, id).unwrap();
        assert!(m.items.iter().all(|i| i.details.free_position.is_some()));
    }
    #[test]
    fn drop_coordinates_reverse_cell_transform_with_scroll_and_grab_offset() {
        let mut s = fixture();
        let id = PanelId::new(1);
        let position = PointDip::new(31.25, 650.5);
        for item in s.workspace.desktop_items_mut() { item.set_pane_position(Some(position)); }
        let mut model = create_model(&s, id).unwrap();
        let offset = PointDip::new(17.5, 12.25);
        for scroll in [0, 125, 500] {
            model.scroll = scroll;
            let grid = model.grid(600.0, 400.0);
            let (x, y) = model.cell(grid, 0);
            let (_, destination) = model.drop_destination(grid, x + offset.x, y + offset.y, offset);
            assert_eq!(destination, Some(position));
            let (_, shifted) = model.drop_destination(grid, x + offset.x - 4.5, y + offset.y + 7.25, offset);
            assert_eq!(shifted, Some(PointDip::new(position.x - 4.5, position.y + 7.25)));
        }
        let grid = model.grid(600.0, 400.0);
        model.scrollbar.presented = Some(425.25);
        let (x, y) = model.visual_cell(grid, 0);
        assert_eq!(y, grid.content_top + position.y - 425.25);
        assert!(model.hit(grid, x + offset.x, y + offset.y, 1.0).is_some());
        assert_eq!(model.drop_destination(grid, x + offset.x, y + offset.y, offset).1, Some(position));
        model.scrollbar.presented = None;
        model.free_layout = false;
        model.scroll = 3;
        let grid = model.grid(600.0, 400.0);
        let (at, free) = model.drop_destination(grid, layout::PADDING + grid.cell_width * 1.5,
            grid.content_top + grid.cell_height * 0.5, offset);
        assert_eq!(at, 3 * grid.columns + 1);
        assert_eq!(free, None);
        model.scrollbar.presented = Some(1.25);
        let (at, _) = model.drop_destination(grid, layout::PADDING + grid.cell_width * 1.5,
            grid.content_top + grid.cell_height * 0.5, offset);
        assert_eq!(at, grid.columns + 1);
    }

    #[test]
    fn keyboard_reveals_partial_icon_without_row_jump() {
        let mut s=fixture();let id=PanelId::new(1);
        for item in s.workspace.desktop_items_mut() { item.set_pane_position(Some(PointDip::new(10.0,170.0))); }
        let mut m=create_model(&s,id).unwrap();
        let g=m.grid(600.0,layout::HEADER+layout::PADDING*2.0+192.0);
        let before=m.selection_bounds(g,0,1.0);
        let expected=(before.y+before.height-g.content_top-192.0).ceil().max(0.0) as usize;
        assert!(expected>0);
        m.ensure_visible(g,0,1.0);
        assert_eq!(m.scroll,expected);
        let after=m.selection_bounds(g,0,1.0);
        assert!(after.y>=g.content_top && after.y+after.height<=g.content_top+192.0);
        let bar=scrollbar::Bar::for_model(&m,600.0,layout::HEADER+layout::PADDING*2.0+192.0).unwrap();
        assert_eq!(bar.page,192);
    }
    #[test]
    fn sparse_layout_minimum_queries_do_not_allocate_virtual_rows() {
        let mut s=fixture();let id=PanelId::new(1);
        s.workspace.desktop_items_mut()[0].set_pane_position(Some(PointDip::new(10.0,100000.0)));
        let m=create_model(&s,id).unwrap();let g=m.grid(600.0,300.0);
        assert!(m.content_rows(g)>100);
        assert_eq!(m.row_contents(g).len(),1);
    }
    #[test]
    fn free_visibility_excludes_offscreen_items_between_visible_indices() {
        let mut s = fixture();
        let id = PanelId::new(1);
        for (index, item) in s.workspace.desktop_items_mut().iter_mut().enumerate() {
            item.set_pane_position(Some(PointDip::new(10.0, if index == 1 { 10000.0 } else { 20.0 })));
        }
        let model = create_model(&s, id).unwrap();
        let grid = model.grid(600.0, 300.0);
        let visible: Vec<_> = model.visible_indices(grid, grid.content_top, 300.0).collect();
        assert_eq!(visible, vec![0, 2]);
        assert_eq!(model.minimum_row_content(grid), model.row_contents(grid).first().copied());
    }

    #[test]
    fn fixed_minimum_queries_only_requested_row_even_for_sparse_layout() {
        let mut s = fixture();
        let id = PanelId::new(1);
        s.workspace.panel_mut(id).unwrap().set_free_layout(false);
        for item in s.workspace.desktop_items_mut() {
            item.set_placement(DesktopPlacement::Pane { pane_id: id, position: GridPosition::new(0, 1000000) });
        }
        let mut model = create_model(&s, id).unwrap();
        model.scroll = 1000000;
        let grid = model.grid(600.0, 300.0);
        assert_eq!(model.minimum_row_content(grid), Some(layout::icon_row_height(grid, model.items.iter().map(|i| i.label.as_str()))));
        model.collapsed = true;
        assert_eq!(model.minimum_row_content(grid), None);
    }

    #[test]
    fn reordered_free_coordinates_stay_fixed_when_grid_scale_changes() {
        let mut s=fixture();let id=PanelId::new(1);
        let order = sorting::Order::Name { descending: false, folders: &HashSet::new() };
        sorting::apply_order(&mut s.workspace, id, order).unwrap();
        assert!(!sorting::apply_order(&mut s.workspace, id, order).unwrap());
        let points:Vec<_>=s.workspace.desktop_items().iter().map(|i|i.pane_position().unwrap()).collect();
        let mut g=grid(&s.workspace, PanelId::new(1));g.cell_width*=1.5;g.cell_height*=1.5;
        for (i,p) in s.workspace.desktop_items().iter().zip(points) { assert_eq!(point(i,g),p); }
        let items=items_for(&s,id);set_order(&mut s.workspace,id,&items);
        assert!(s.workspace.desktop_items().iter().all(|i|i.pane_position().is_some()));
    }

    #[test]
    fn free_drop_raises_the_grabbed_icon_without_reordering_the_list() {
        let _sta = test_support::apartment();
        let mut state = fixture();
        let id = PanelId::new(1);
        let key = state.workspace.desktop_items()[0].identity().persistent_key();
        let position = state.workspace.desktop_items()[1].pane_position().unwrap();
        move_items(&mut state.workspace, id, id, std::slice::from_ref(&key), &key, position).unwrap();
        state.store.save_workspace(&state.workspace).unwrap();
        let writes = state.store.change_count();
        state.workspace = state.store.load_workspace().unwrap();
        state.store.save_workspace(&state.workspace).unwrap();
        assert_eq!(state.store.change_count(), writes);
        let mut model = create_model(&state, id).unwrap();
        let grid = model.grid(480.0, 300.0);
        let (x, y) = model.cell(grid, 0);
        assert_eq!(model.items[0].label, "A");
        assert_eq!(model.cell(grid, 1), (x, y));
        assert_eq!(model.hit(grid, x + 20.0, y + 20.0, 1.5), Some(0));
        assert_eq!(model.visible_indices(grid, 0.0, 300.0).next_back(), Some(0));
        // A layer-only update must invalidate the cached order, without moving an icon.
        let mut items = model.items.clone();
        items[1].details.free_layer = items[0].details.free_layer + 1;
        model.replace_items(items);
        assert_eq!(model.hit(grid, x + 20.0, y + 20.0, 1.5), Some(1));
        model.list_view = true;
        let grid = model.grid(480.0, 300.0);
        assert_eq!(model.visible_indices(grid, 0.0, 300.0).next(), Some(0));
    }

    #[test]
    fn shell_group_uses_source_order_and_keeps_spacing_at_the_content_edge() {
        let mut state = fixture();
        let id = PanelId::new(1);
        let items = state.workspace.desktop_items_mut();
        let keys = [1, 0].map(|index| items[index].identity().persistent_key());
        let untouched = items[2].clone();
        let at = PointDip::new(22.0, 13.0);
        let offsets = [PointDip::default(), PointDip::new(-100.0, 123.0)];
        drop_desktop(&mut state.workspace, id, &keys, at, Some(&offsets));
        let items = state.workspace.desktop_items();
        assert_eq!(items[0].pane_position(), Some(PointDip::new(0.0, 136.0)));
        assert_eq!(items[1].pane_position(), Some(PointDip::new(100.0, 13.0)));
        assert_eq!(items[2], untouched);
        drop_desktop(&mut state.workspace, id, &keys, at, None);
        let items = state.workspace.desktop_items();
        assert_eq!(items[1].pane_position(), Some(at));
        assert_eq!(items[0].pane_position(), Some(PointDip::new(110.0, 13.0)));
    }

    #[test]
    fn free_fill_uses_rescaled_rectangles_without_reserving_old_cells() {
        let mut s = fixture();
        let id = PanelId::new(1);
        let items = s.workspace.desktop_items_mut();
        let added = items[2].identity().persistent_key();
        items[2].set_placement(DesktopPlacement::default());
        let mut options = s.workspace.pane_options();
        options.grid_scale = 50.0;
        s.workspace.set_pane_options(options);
        fixed_grid::place(&mut s.workspace, id, &[added], GridPosition::new(0, 0));
        let x: Vec<_> = s.workspace.desktop_items().iter()
            .map(|item| item.pane_position().unwrap().x).collect();
        assert_eq!(x, [0.0, 88.0, 44.0]);
    }
}
