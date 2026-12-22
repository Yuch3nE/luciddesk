//! Single-panel state changes, geometry and item transfers.
use super::*;

pub(super) enum PanelAction {
    SetTitle(String),
    SetLocked(bool),
    SetTopmost(bool),
    Refresh,
    Moving(*mut RECT),
    Sizing(*mut RECT, RECT, u32),
    ToggleGridAlignment,
    ToggleFixedGrid,
    SetAutoHide(bool),
    Geometry(RectDip),
    AutoHideCollapsed(bool),
    SetCollapsed(bool),
    Drop {
        index: usize,
        point: POINT,
        offset: luciddesk_core::PointDip,
    },
}

pub(super) fn apply(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    action: PanelAction,
) -> Result<bool, String> {
    let mut s = state.borrow_mut();
    match action {
        PanelAction::SetTitle(title) => {
            let old = s.workspace.clone();
            s.workspace
                .panel_mut(id)
                .ok_or(crate::i18n::text("ui-group-not-found"))?
                .set_title(title.clone());
            if let Err(error) = save(&mut s) {
                s.workspace = old;
                return Err(error);
            }
            // An inactive tab shares its visible sibling's header.
            let active = s.workspace.tab_group(id).map_or(id, |group| group.active);
            if let Some(view) = s.views.iter().find(|view| view.id == active) {
                let mut model = view.model.borrow_mut();
                if active == id { model.title = title; }
                tabs::decorate(&s.workspace, active, &mut model);
                drop(model);
                unsafe {
                    InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
                }
            }
            s.invalidate_organizer();
        }
        PanelAction::SetLocked(enabled) => {
            let panel = s
                .workspace
                .panel_mut(id)
                .ok_or(crate::i18n::text("ui-group-not-found"))?;
            if panel.locked() == enabled { return Ok(false); }
            panel.set_locked(enabled);
            if let Err(error) = save(&mut s) {
                s.workspace.panel_mut(id).unwrap().set_locked(!enabled);
                s.workspace.sync_tab_windows();
                return Err(error);
            }
            if let Some(view) = s.views.iter().find(|v| v.id == id) {
                view.model.borrow_mut().locked = enabled;
                unsafe {
                    InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
                }
            }
        }
        PanelAction::SetTopmost(enabled) => {
            if !s.workspace.tab_visible(id) { return Ok(false); }
            let mut id = id;
            let previous = s
                .workspace
                .panel(id)
                .ok_or(crate::i18n::text("ui-group-not-found"))?
                .always_on_top();
            let original = s.views.iter().find(|v| v.id == id)
                .map(|v| (v.window.hwnd().cast(), Rc::clone(&v.target)));
            if let Some((hwnd, ref target)) = original && !window::layer_matches(hwnd, enabled) {
                drop(s);
                let applied = window::set_layer(hwnd, enabled);
                s = state.borrow_mut();
                // Native dispatch can switch tabs or recycle a destroyed HWND.
                // Verify the view before committing or rolling back either way.
                let Some(view) = s.views.iter().find(|v| Rc::ptr_eq(&v.target, target)) else {
                    return Ok(false);
                };
                if !applied {
                    drop(s);
                    window::set_layer(hwnd, previous);
                    return Err(crate::i18n::text("ui-panel-layer-failed").into());
                }
                id = view.id;
            }
            if previous == enabled { return Ok(false); }
            s.workspace.panel_mut(id)
                .ok_or(crate::i18n::text("ui-group-not-found"))?
                .set_always_on_top(enabled);
            if let Err(error) = save(&mut s) {
                s.workspace.panel_mut(id).unwrap().set_always_on_top(previous);
                s.workspace.sync_tab_windows();
                drop(s);
                if let Some((hwnd, _)) = original {
                    window::set_layer(hwnd, previous);
                }
                return Err(error);
            }
        }
        PanelAction::Refresh => {
            if let Some(source) = s.folders.get(&id) {
                source.refresh();
            } else {
                hybrid::refresh_icons(&mut s);
            }
        }
        PanelAction::Moving(rect) | PanelAction::Sizing(rect, _, _) => {
            if matches!(action, PanelAction::Moving(_)) && tabs::preview_merge(&s, id) {
                return Ok(false);
            }
            let active = s.workspace.tab_group(id).map_or(id, |group| group.active);
            if !s.workspace.panel_options(active).snap {
                return Ok(false);
            }
            let peers: Vec<_> = s
                .views
                .iter()
                .filter(|view| view.id != id)
                .map(|view| view.window.hwnd().cast())
                .chain(s.monitors.snap_peers())
                .filter(|&hwnd| unsafe {
                    use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};
                    IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0
                })
                .filter_map(|hwnd| {
                    let mut bounds = RECT::default();
                    (unsafe { GetWindowRect(hwnd, &raw mut bounds) } != 0)
                        .then_some(bounds)
                })
                .collect();
            if let Some(view) = s.views.iter().find(|view| view.id == id) {
                let scale =
                    crate::pane::window::common::scale(view.window.hwnd().cast());
                if let PanelAction::Sizing(_, proposal, edge) = action {
                    unsafe {
                        snap::resize(
                            &mut *rect,
                            &proposal,
                            edge,
                            &peers,
                            snap::gap_px(),
                            snap::threshold(scale),
                        );
                    }
                    return Ok(false);
                }
                unsafe {
                    use windows_sys::Win32::Graphics::Gdi::{
                        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
                    };
                    let monitor = MonitorFromRect(rect, MONITOR_DEFAULTTONEAREST);
                    let mut info = MONITORINFO {
                        cbSize: size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    let work =
                        (GetMonitorInfoW(monitor, &raw mut info) != 0).then_some(info.rcWork);
                    snap::snap(
                        &mut *rect,
                        &peers,
                        work.as_ref(),
                        snap::gap_px(), // Physical pixels at every DPI.
                        snap::threshold(scale),
                    );
                }
            }
        }
        PanelAction::ToggleGridAlignment => {
            let previous = s.workspace.clone();
            free_layout::toggle(&mut s.workspace, id)?;
            if let Err(error) = save(&mut s) { s.workspace = previous; return Err(error); }
            refresh_views(&mut s);
        }
        PanelAction::ToggleFixedGrid => {
            let previous = s.workspace.clone();
            fixed_grid::toggle(&mut s.workspace, id)?;
            if let Err(error) = save(&mut s) { s.workspace = previous; return Err(error); }
            refresh_views(&mut s);
        }
        PanelAction::SetAutoHide(enabled) => {
            if s.workspace.panel(id).is_none_or(|panel| panel.auto_hide() == enabled) {
                return Ok(false);
            }
            let old = s.workspace.clone();
            let panel = s.workspace.panel_mut(id).unwrap();
            panel.set_auto_hide(enabled);
            if let Err(error) = save(&mut s) {
                s.workspace = old;
                return Err(error);
            }
            sync_fold(&s, id, FoldChange::AutoHide);
        }
        PanelAction::Geometry(rect) => {
            if s.workspace.panel(id).is_none() {
                return Ok(false);
            }
            let previous = s.workspace.clone();
            let temporary_height = s.views.iter().find(|v| v.id == id).map_or_else(
                || s.workspace.panel(id).unwrap().collapsed(),
                |v| v.model.borrow().has_transient_height(),
            );
            if let Some(panel) = s.workspace.panel_mut(id) {
                panel.set_rect(if temporary_height {
                    RectDip {
                        height: panel.rect().height,
                        ..rect
                    }
                } else {
                    rect
                });
            }
            if s.monitor_child {
                monitor::process::publish_panel(s.workspace.panel(id).unwrap());
                return Ok(false);
            }
            s.workspace.sync_tab_windows();
            let rectangles: Vec<_> = s
                .workspace
                .panels()
                .iter()
                .map(|p| (p.id(), p.rect()))
                .collect();
            let layout = display_layout::capture(&mut s);
            if let Err(error) = s.store.save_panel_geometry(
                &rectangles,
                layout
                    .as_ref()
                    .map(|(topology, entries)| (topology.as_str(), entries.as_slice())),
            ) {
                s.workspace = previous;
                return Err(error.to_string());
            }
        }
        PanelAction::AutoHideCollapsed(collapsed) => {
            // Hover state belongs to the live window, never to the persisted panel.
            if s.workspace.panel(id).is_some_and(|panel| panel.auto_hide()
                || interface_flags::panel_auto_hide_hover(panel.auto_hide_hover()))
            {
                show_collapsed(&s, id, collapsed);
            }
        }
        PanelAction::SetCollapsed(collapsed) => {
            if s.workspace.panel(id).is_none() {
                return Ok(false);
            }
            let previous = s.workspace.clone();
            s.workspace.panel_mut(id).unwrap().set_collapsed(collapsed);
            if let Err(error) = save(&mut s) {
                s.workspace = previous;
                return Err(error);
            }
            sync_fold(&s, id, FoldChange::Manual);
        }
        PanelAction::Drop { index, point, offset } => {
            let source = items_for(&s, id);
            let Some(_) = source.get(index) else {
                return Ok(false);
            };
            let indices: Vec<usize> = s
                .views
                .iter()
                .find(|v| v.id == id)
                .map(|v| {
                    let m = v.model.borrow();
                    if m.selection.contains(&index) {
                        m.selection.iter().copied().collect()
                    } else {
                        vec![index]
                    }
                })
                .unwrap_or_else(|| vec![index]);
            let location = DropLocation {
                point,
                offset,
                window: unsafe { WindowFromPoint(point) },
                pane: None,
            };
            drop_items(&mut s, id, &source, index, &indices, location)?;
        }
    }
    Ok(false)
}

pub(in crate::pane) fn drop_from_ole(
    state: &mut PaneApp,
    target: Option<(PanelId, windows_sys::Win32::Foundation::HWND)>,
    drag: &drag_drop::PaneDrag,
    point: POINT,
) -> Result<(), String> {
    let source = items_for(state, drag.source);
    let Some(index) = source.iter().position(|item| item.identity == drag.grabbed) else {
        return Ok(());
    };
    let indices: Vec<_> = source.iter().enumerate()
        .filter_map(|(index, item)| drag.items.contains(&item.identity).then_some(index))
        .collect();
    if indices.len() != drag.items.len() || !indices.contains(&index) {
        return Ok(());
    }
    if let Some((target, hwnd)) = target {
        let location = DropLocation { point, offset: drag.offset, window: hwnd, pane: Some(target) };
        drop_items(state, drag.source, &source, index, &indices, location)
    } else {
        hybrid::release(state, drag.source, index, &indices, point)
    }
}

struct DropLocation {
    point: POINT,
    offset: luciddesk_core::PointDip,
    window: windows_sys::Win32::Foundation::HWND,
    pane: Option<PanelId>,
}

fn drop_items(
    s: &mut PaneApp,
    id: PanelId,
    source: &[Item],
    index: usize,
    indices: &[usize],
    location: DropLocation,
) -> Result<(), String> {
    let target = s.views.iter().rev().find_map(|view| {
        if s.workspace.panel(view.id).is_some_and(|p| p.is_search() || p.is_monitor()) {
            return None;
        }
        let hwnd = view.window.hwnd().cast();
        if location.window != hwnd || location.pane.is_some_and(|id| id != view.id) {
            return None;
        }
        if unsafe { IsWindow(hwnd) } == 0 {
            return None;
        }
        let model = view.model.borrow();
        if model.collapsed { return None; }
        let mut local = location.point;
        let mut bounds = RECT::default();
        unsafe {
            if ScreenToClient(hwnd, &raw mut local) == 0
                || windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &raw mut bounds) == 0 { return None; }
        }
        if local.x < bounds.left || local.x >= bounds.right
            || local.y < bounds.top || local.y >= bounds.bottom { return None; }
        let scale = crate::pane::window::common::scale(hwnd);
        let (x, y) = (local.x as f32 / scale, local.y as f32 / scale);
        let grid = model.grid(
            (bounds.right - bounds.left) as f32 / scale,
            (bounds.bottom - bounds.top) as f32 / scale,
        );
        let (at, free) = model.drop_destination(grid, x, y, location.offset);
        Some((view.id, at, free))
    });
    if let Some((target, at, free)) = target {
        if let Some(path) = s.folders.get(&target).map(|source| source.path.clone()) {
            let identities: Vec<_> = indices
                .iter()
                .filter_map(|i| source.get(*i))
                .map(|i| i.identity.clone())
                .collect();
            if !folder::accepts_copy(&identities, &path) {
                return Ok(());
            }
            let owner = s
                .views
                .iter()
                .find(|v| v.id == target)
                .unwrap()
                .window
                .hwnd() as isize;
            window::post_action(owner as _, move || {
                if let Err(error) = luciddesk_shell::copy_to_folder(
                    windows::Win32::Foundation::HWND(owner as _),
                    &identities,
                    &path,
                ) {
                    window::error_for(owner as _, &error.to_string());
                }
            });
            return Ok(());
        }
        if s.workspace.panel(id).is_some_and(|p| p.folder().is_some()) {
            return Ok(());
        }
        if let Some(destination) = free {
            let previous = s.workspace.clone();
            let keys: Vec<_> = indices.iter().filter_map(|i| source.get(*i)).map(|i| i.identity.persistent_key()).collect();
            free_layout::move_items(&mut s.workspace, id, target, &keys, &source[index].identity.persistent_key(), destination)?;
            if target != id && !s.workspace.panel(id).is_some_and(Panel::fixed_grid) {
                let remaining = items_for(s, id); set_order(&mut s.workspace, id, &remaining);
            }
            sorting::finish_move(s, previous, id, target)?;
        } else { transfer_many(s, id, indices, target, at)?; }
        for view in &s.views {
            view.model.borrow_mut().clear_selection();
        }
        refresh_views(s);
    } else if location.pane.is_none() {
        hybrid::release(s, id, index, indices, location.point)?;
    }
    Ok(())
}
