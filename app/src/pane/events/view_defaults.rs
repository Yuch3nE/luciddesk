//! Keep inherited views current without rebuilding folder sources or other windows.
use super::{
    PaneApp, Panel, PanelId, PostMessageW, folder, interface_flags, layout_defaults, refresh_view,
    save, save_state, window,
};

/// A size choice only pins the size, even if the mode changes while the picker is open.
pub(super) fn edit(
    state: &mut PaneApp,
    target: PanelId,
    change: impl FnOnce(&mut Panel),
) -> Result<bool, String> {
    let panel = state
        .workspace
        .panel(target)
        .ok_or_else(|| crate::i18n::text("ui-panel-closed"))?;
    if panel.is_search() || panel.is_monitor() {
        return Ok(false);
    }
    let mut updated = panel.clone();
    change(&mut updated);
    if *panel == updated {
        return Ok(false);
    }
    if panel.list_view() == updated.list_view() {
        // Icon preferences and their inheritance flags share a metadata transaction.
        state
            .store
            .save_panel_icons(&updated)
            .map_err(|e| e.to_string())?;
        *state.workspace.panel_mut(target).unwrap() = updated;
    } else {
        // Switching to or from a list also changes the persisted view for this source.
        let previous = state.workspace.clone();
        *state.workspace.panel_mut(target).unwrap() = updated;
        if let Err(error) = save(state) {
            state.workspace = previous;
            return Err(error);
        }
    }
    sync(state, None);
    Ok(false)
}

pub(in crate::pane) fn sync(state: &PaneApp, folders: Option<folder::Defaults>) {
    for view in &state.views {
        let Some(panel) = state.workspace.panel(view.id) else {
            continue;
        };
        if panel.is_search() || panel.is_monitor() {
            continue;
        }
        let mut model = view.model.borrow_mut();
        let columns = folders
            .filter(|_| model.folder.is_some() && model.folder_columns_inherited)
            .map_or(model.folder_visible_columns, |d| d.columns);
        let list = panel.list_view();
        let icons = panel.icon_display();
        let reflow = model.list_view != list
            || (!list
                && (model.icon_display.icon_only != icons.icon_only
                    || (icons.icon_only && model.icon_display.size != icons.size)));
        let columns_changed = list && model.folder_visible_columns != columns;
        // Retain the latest hidden choices without disturbing the current view.
        model.list_view = list;
        model.icon_display = icons;
        model.folder_visible_columns = columns;
        if !reflow && !columns_changed {
            continue;
        }
        if let Some(source) = state.folders.get(&view.id) {
            source.request_visible_types(&model);
        }
        if reflow {
            model.scroll = 0;
        }
        model.scroll_x = 0.0;
        model.hovered_item = None;
        model.hovered_column = None;
        drop(model);
        let hwnd = view.window.hwnd().cast();
        unsafe {
            PostMessageW(hwnd, window::SYNC_POINTER, 0, 0);
        }
        window::common::invalidate(hwnd);
    }
    state.refresh_panel_settings();
}

pub(in crate::pane) fn folders(state: &mut PaneApp, value: folder::Defaults) -> Result<(), String> {
    value.save(&state.store).map_err(|e| e.to_string())?;
    state.workspace.apply_folder_view_default(value.list);
    sync(state, Some(value));
    Ok(())
}

pub(in crate::pane) fn arrangement(
    state: &mut PaneApp,
    mode: layout_defaults::Mode,
) -> Result<(), String> {
    commit_layout(state, mode, None, &[])
}

pub(super) fn reset_layout(state: &mut PaneApp) -> Result<(), String> {
    let icons = luciddesk_core::IconDisplay::DEFAULT;
    commit_layout(
        state,
        layout_defaults::Mode::Compact,
        Some(icons),
        &[
            ("pane_title_emoji_color", "true"),
            ("pane_shortcut_arrows", "false"),
            ("pane_title_bold", "true"),
            ("pane_compact_menu", if interface_flags::compact_menu_default() { "true" } else { "false" }),
            ("pane_header_divider", "true"),
            ("pane_auto_hide_hover", "true"),
            ("pane_tab_left_aligned", "false"),
            ("pane_tab_style", "tab"),
            ("pane_tab_underline_accent", "false"),
            (
                "pane_icon_only",
                if icons.icon_only { "true" } else { "false" },
            ),
            ("pane_icon_size", icons.size.name()),
            ("pane_system_corners", "round"),
            ("pane_snap_gap", "5"),
        ],
    )
}

fn commit_layout(
    state: &mut PaneApp,
    mode: layout_defaults::Mode,
    icons: Option<luciddesk_core::IconDisplay>,
    preferences: &[(&str, &str)],
) -> Result<(), String> {
    let targets: Vec<_> = state
        .workspace
        .panels()
        .iter()
        .filter(|p| p.supports_tabs() && p.view_inheritance().arrangement)
        .filter(|p| layout_defaults::Mode::current(p) != mode)
        .map(Panel::id)
        .collect();
    let mut updates = preferences.to_vec();
    updates.push(("desktop_panel_layout", mode.name()));
    if targets.is_empty() {
        state
            .store
            .save_metadata_preferences(&updates)
            .map_err(|e| e.to_string())?;
        if let Some(defaults) = icons {
            state.workspace.set_icon_defaults(defaults);
        }
    } else {
        let previous = state.workspace.clone();
        if let Some(defaults) = icons {
            state.workspace.set_icon_defaults(defaults);
        }
        let result = targets
            .iter()
            .try_for_each(|&id| mode.set(&mut state.workspace, id, true))
            .and_then(|()| save_state(state, false, &[], &updates));
        if let Err(error) = result {
            state.workspace = previous;
            return Err(error);
        }
        for view in &state.views {
            if targets.contains(&view.id) {
                refresh_view(state, view, true);
            }
        }
    }
    sync(state, None);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{arrangement, commit_layout, layout_defaults::Mode, reset_layout};
    use crate::pane::{PaneApp, fixed_grid, tests::test_state};
    use luciddesk_core::{DesktopPlacement, GridPosition, IconDisplay, IconSize, PanelId, RectDip};

    fn with_items() -> PaneApp {
        let mut state = test_state();
        let id = PanelId::new(1);
        state
            .workspace
            .panel_mut(id)
            .unwrap()
            .set_rect(RectDip::from_bounds(0.0, 0.0, 180.0, 400.0));
        state
            .workspace
            .panel_mut(PanelId::new(2))
            .unwrap()
            .set_fixed_grid(true);
        for (slot, item) in state.workspace.desktop_items_mut().iter_mut().enumerate() {
            item.set_placement(DesktopPlacement::Pane {
                pane_id: id,
                position: GridPosition::new(slot as u32, 0),
            });
        }
        state.store.save_workspace(&state.workspace).unwrap();
        state
    }

    #[test]
    fn layout_reset_preserves_wallpaper_refraction_preferences() {
        let mut state = test_state();
        let preferences = [
            ("pane_wallpaper_refraction", "false"),
            ("pane_live_refraction", "false"),
        ];
        state.store.save_metadata_preferences(&preferences).unwrap();
        reset_layout(&mut state).unwrap();
        for (key, value) in preferences {
            assert_eq!(state.store.preference(key).unwrap().as_deref(), Some(value), "{key}");
        }
    }

    #[test]
    fn global_arrangement_converts_positions_and_reset_leaves_pinned_panels_alone() {
        let mut state = with_items();
        let id = PanelId::new(1);
        let columns = fixed_grid::visible_columns(&state.workspace, id);
        assert!(columns < state.workspace.desktop_items().len());
        let pinned = state.workspace.panel(PanelId::new(2)).unwrap().clone();
        for mode in [Mode::Free, Mode::Grid, Mode::Free, Mode::Compact] {
            if mode == Mode::Compact {
                reset_layout(&mut state).unwrap();
            } else {
                arrangement(&mut state, mode).unwrap();
            }
            let saved = state.store.load_workspace().unwrap();
            assert_eq!(Mode::load(&state.store).unwrap(), mode);
            assert_eq!(saved.panel(pinned.id()), Some(&pinned));
            assert!(saved.panel(id).unwrap().view_inheritance().arrangement);
            for (slot, item) in state.workspace.desktop_items().iter().enumerate() {
                let position = if mode == Mode::Compact {
                    GridPosition::new(slot as u32, 0)
                } else {
                    fixed_grid::position(slot, columns)
                };
                assert_eq!(
                    item.placement(),
                    &DesktopPlacement::Pane {
                        pane_id: id,
                        position
                    }
                );
                assert_eq!(item.pane_position().is_some(), mode == Mode::Free);
                let restored = saved.desktop_item(item.identity()).unwrap();
                assert_eq!(restored.placement(), item.placement());
                assert_eq!(restored.pane_position(), item.pane_position());
            }
        }
    }

    #[test]
    fn pinning_the_current_arrangement_keeps_free_positions_until_following_again() {
        use crate::pane::{Event, events};
        use luciddesk_core::PointDip;
        use std::{cell::RefCell, rc::Rc};

        let mut app = with_items();
        let id = PanelId::new(1);
        arrangement(&mut app, Mode::Free).unwrap();
        let point = PointDip::new(27.5, 237.25);
        app.workspace.desktop_items_mut()[0].set_pane_position(Some(point));
        app.store.save_workspace(&app.workspace).unwrap();
        let before = app.workspace.desktop_items().to_vec();
        let state = Rc::new(RefCell::new(app));
        let select = |mode| events::handle(&state, id, Event::PanelArrangement(id, mode)).unwrap();

        select(Some(Mode::Free));
        let changes = state.borrow().store.change_count();
        select(Some(Mode::Free));
        assert_eq!(state.borrow().store.change_count(), changes);
        arrangement(&mut state.borrow_mut(), Mode::Grid).unwrap();
        let saved = state.borrow().store.load_workspace().unwrap();
        let panel = saved.panel(id).unwrap();
        assert!(!panel.view_inheritance().arrangement);
        assert_eq!(Mode::current(panel), Mode::Free);
        for item in &before {
            let restored = saved.desktop_item(item.identity()).unwrap();
            assert_eq!(restored.pane_position(), item.pane_position());
            assert_eq!(restored.placement(), item.placement());
        }

        select(None);
        let saved = state.borrow().store.load_workspace().unwrap();
        let panel = saved.panel(id).unwrap();
        assert!(panel.view_inheritance().arrangement);
        assert_eq!(Mode::current(panel), Mode::Grid);
        assert!(saved.desktop_items().iter().all(|item| item.pane_position().is_none()));
        let mut occupied = std::collections::HashSet::new();
        for item in saved.desktop_items() {
            let DesktopPlacement::Pane { pane_id, position } = item.placement() else {
                panic!("item left the panel");
            };
            assert_eq!(*pane_id, id);
            assert!(occupied.insert((position.column, position.row)));
        }
    }

    #[test]
    fn failed_batch_rolls_back_defaults_and_item_coordinates() {
        let mut state = with_items();
        let before = state.workspace.clone();
        let changes = state.store.change_count();
        let icons = IconDisplay {
            icon_only: true,
            size: IconSize::Small,
        };
        // Structured preferences cannot be committed through the metadata batch.
        assert!(
            commit_layout(
                &mut state,
                Mode::Free,
                Some(icons),
                &[("panel_folder_sort:1", "name")]
            )
            .is_err()
        );
        assert_eq!(state.workspace, before);
        assert_eq!(state.store.change_count(), changes);
        assert_eq!(Mode::load(&state.store).unwrap(), Mode::Compact);
        assert_eq!(state.store.load_workspace().unwrap(), before);
    }
}
