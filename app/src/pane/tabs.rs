//! One native window per tab group; content IDs and worker channels never change.
use super::*;
use luciddesk_core::PaneTabs;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(super) mod drag;

/// Non-tabbed panels (folder, search, monitor) remain available when Explorer reconnects.
pub(super) fn independent(workspace: &Workspace, id: PanelId) -> bool {
    workspace
        .panel(id)
        .is_some_and(|p| !p.supports_tabs())
}

pub(super) fn sync_panel(state: &PaneApp, id: PanelId, model: &mut GroupModel) {
    sync_panel_with_scroll(state, id, model, model::GridScroll::PreserveHorizontal);
}

pub(super) fn sync_panel_with_scroll(
    state: &PaneApp, id: PanelId, model: &mut GroupModel, scroll: model::GridScroll,
) {
    let Some(panel) = state.workspace.panel(id) else { return; };
    let old = model.options;
    model.apply_options(state.visible_panel_options(id), old, scroll);
    let backdrop = state.visible_backdrop(panel);
    let pending = model.material_preview.filter(|&queued| queued == backdrop);
    model.apply_appearance(state.workspace.appearance_or_default().0, panel.theme(), backdrop);
    // Refreshing items during a drag must not swallow a queued brush update.
    model.material_preview = pending;
    model.tab_style = interface_flags::panel_tab_style(panel.tab_style());
    model.tab_underline_accent = interface_flags::TAB_UNDERLINE_ACCENT.get();
    model.tab_left_aligned = panel.tab_left_aligned().unwrap_or_else(|| interface_flags::TAB_LEFT_ALIGNED.get());
    model.display = panel.display_overrides();
    model.show_background = panel.show_background();
    model.auto_hide_hover = interface_flags::panel_auto_hide_hover(panel.auto_hide_hover());
}

pub(super) fn decorate(state: &PaneApp, id: PanelId, model: &mut GroupModel) {
    model.active_tab = id;
    let workspace = &state.workspace;
    sync_panel(state, id, model);
    model.icon_display = workspace.panel(id).map(Panel::icon_display).unwrap_or_default();
    model.fixed_grid = workspace.panel(id).is_some_and(Panel::fixed_grid);
    let free = workspace.panel(id).is_some_and(Panel::free_layout);
    if model.free_layout != free { model.scroll = 0; }
    model.free_layout = free;
    let tabs = workspace
        .tab_group(id)
        .map(|group| {
            group
                .members
                .iter()
                .filter_map(|id| workspace.panel(*id).map(|p| (*id, p.title().to_owned())))
                .collect()
        })
        .unwrap_or_default();
    model.tabs = tabs;
}

pub(super) fn select(
    state: &Rc<RefCell<PaneApp>>,
    from: PanelId,
    to: PanelId,
) -> Result<(), String> {
    select_impl(state, from, to, true)
}

/// Switch the live view without separately persisting a CLI or layout change.
pub(super) fn present_selection(state: &Rc<RefCell<PaneApp>>, from: PanelId, to: PanelId) -> Result<(), String> {
    select_impl(state, from, to, false)
}
fn select_impl(state: &Rc<RefCell<PaneApp>>, from: PanelId, to: PanelId, persist: bool) -> Result<(), String> {
    if from == to {
        return Ok(());
    }
    let (hwnd, previous) = {
        let s = state.borrow();
        let group = s.workspace.tab_group(from).ok_or(crate::i18n::text("tab-group-unavailable"))?;
        if !group.members.contains(&to) {
            return Err(crate::i18n::text("ui-target-tab-does-not-belong-to-this-panel").into());
        }
        let view = s.views.iter().find(|v| v.id == from).ok_or(crate::i18n::text("ui-panel-closed"))?;
        (view.window.hwnd().cast(), persist.then(|| s.workspace.clone()))
    };
    rename::cancel(hwnd);
    {
        let mut s = state.borrow_mut();
        let mut next = match s.tab_models.get(&to) {
            Some(model) => model.clone(),
            None => create_model(&s, to)?,
        };
        if let Some(previous) = previous {
            s.workspace.sync_tab_windows();
            let mut groups = s.workspace.tab_groups().to_vec();
            groups
                .iter_mut()
                .find(|g| g.members.contains(&from))
                .unwrap()
                .active = to;
            s.workspace
                .set_tab_groups(groups)
                .map_err(|e| e.to_string())?;
            if let Err(error) = s.store.save_active_tab(from, to) {
                s.workspace = previous;
                return Err(error.to_string());
            }
        }
        s.tab_models.remove(&to);
        let panel = s.workspace.panel(to).unwrap();
        next.title = panel.title().to_owned();
        // A tab switch reuses the same window and its transient hover state.
        let live = s.views.iter().find(|v| v.id == from).unwrap().model.borrow();
        next.collapsed = live.collapsed;
        next.reveal = live.reveal;
        drop(live);
        next.locked = panel.locked();
        next.auto_hide = panel.auto_hide();
        next.list_view = panel.list_view();
        next.merge_preview.clear();
        next.merge_occluded = false;
        next.hovered_item = None;
        next.hovered_column = None;
        next.hovered_button = None;
        next.hovered_tab = None;
        next.pressed_button = None;
        next.renaming = None;
        next.title_editing = None;
        next.scrollbar = Default::default();
        decorate(&s, to, &mut next);
        hybrid::unregister_drop(&mut s, hwnd);
        let view = s.views.iter_mut().find(|v| v.id == from).unwrap();
        next.focused = view.model.borrow().focused;
        next.native_material = view.model.borrow().native_material;
        let old = std::mem::replace(&mut *view.model.borrow_mut(), next);
        view.id = to;
        view.target.set(to);
        s.tab_models.insert(from, old);
        if let Some(runtime) = &mut s.runtime {
            if let Some(position) = runtime.layouts.positions.get(&from).copied() {
                runtime.layouts.positions.insert(to, position);
            }
        }
        refresh_changed_views(&mut s, true);
        s.wake.notify();
    }
    sync_window_title(state, to);
    if state.borrow().session.is_some() {
        hybrid::register_drop(state, to)?;
    }
    unsafe {
        PostMessageW(hwnd, window::TAB_CHANGED, 0, 0);
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
    Ok(())
}

pub(super) fn add(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
) -> Result<(), String> {
    let next = {
        let mut s = state.borrow_mut();
        let source = s.workspace.panel(id).ok_or(crate::i18n::text("ui-panel-closed"))?.clone();
        if !source.supports_tabs() {
            return Err(crate::i18n::text("ui-only-group-panels-support-tabs").into());
        }
        let next = next_panel_id(&s)?;
        let mut panel = Panel::new(next, crate::i18n::text("ui-new-panel-title"), source.rect());
        layout_defaults::Mode::load(&s.store)?.apply(&mut panel);
        let previous = s.workspace.clone();
        s.workspace.add_panel(panel).map_err(|e| e.to_string())?;
        let mut groups = s.workspace.tab_groups().to_vec();
        if let Some(group) = groups.iter_mut().find(|g| g.members.contains(&id)) {
            group.members.push(next);
        } else {
            groups.push(PaneTabs {
                members: vec![id, next],
                active: id,
            });
        }
        s.workspace
            .set_tab_groups(groups)
            .map_err(|e| e.to_string())?;
        if let Err(error) = save(&mut s) {
            s.workspace = previous;
            return Err(error);
        }
        refresh_views(&mut s);
        next
    };
    select(state, id, next)
}

/// When the active tab leaves, prefer its right neighbor, then its left.
fn replacement_tab(group: &PaneTabs, leaving: PanelId) -> Option<PanelId> {
    if group.active != leaving { return None; }
    let at = group.members.iter().position(|member| *member == leaving)?;
    group.members.get(at + 1).or_else(|| group.members.get(at.checked_sub(1)?)).copied()
}

pub(super) fn close(state: &Rc<RefCell<PaneApp>>, id: PanelId) -> Result<(), String> {
    let group = state.borrow().workspace.tab_group(id).cloned();
    let Some(group) = group else {
        handle(state, id, Event::ClosePane)?;
        return Ok(());
    };
    if let Some(next) = replacement_tab(&group, id) {
        select(state, id, next)?;
    }
    let mut s = state.borrow_mut();
    let previous = s.workspace.clone();
    remove_panel(&mut s.workspace, id);
    if let Err(error) = save(&mut s) {
        s.workspace = previous;
        let _ = hybrid::sync(&mut s);
        return Err(error);
    }
    hybrid::record_released_items(&mut s, &previous);
    s.tab_models.remove(&id);
    refresh_changed_views(&mut s, true);
    Ok(())
}

pub(super) fn reorder(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    moved: PanelId,
    before: PanelId,
) -> Result<(), String> {
    let mut s = state.borrow_mut();
    let previous = s.workspace.clone();
    let mut groups = s.workspace.tab_groups().to_vec();
    let group = groups
        .iter_mut()
        .find(|g| g.members.contains(&id))
        .ok_or(crate::i18n::text("tab-group-unavailable"))?;
    let from = group
        .members
        .iter()
        .position(|member| *member == moved)
        .ok_or(crate::i18n::text("panel-or-tab-unavailable"))?;
    let to = group
        .members
        .iter()
        .position(|member| *member == before)
        .ok_or(crate::i18n::text("panel-or-tab-unavailable"))?;
    group.members.remove(from);
    group.members.insert(to, moved);
    s.workspace
        .set_tab_groups(groups)
        .map_err(|e| e.to_string())?;
    if let Err(error) = save(&mut s) {
        s.workspace = previous;
        return Err(error);
    }
    refresh_changed_views(&mut s, true);
    Ok(())
}

/// Split one content ID out without changing its desktop membership.
pub(super) fn detach(state: &Rc<RefCell<PaneApp>>, id: PanelId) -> Result<(), String> {
    relocate(state, id, Destination::Offset)
}

enum Destination {
    Offset,
    Desktop { logical: RectDip, physical: RectDip },
    Group { active: PanelId, slot: usize },
}

/// A transfer never creates an intermediate detached window. Keep the old
/// workspace and selection recoverable until the new layout is saved.
fn relocate(state: &Rc<RefCell<PaneApp>>, id: PanelId, destination: Destination) -> Result<(), String> {
    let (mut workspace, replacement, positions) = {
        let s = state.borrow();
        let Some(group) = s.workspace.tab_group(id) else { return Ok(()); };
        if s.workspace.panel(group.active).is_none_or(Panel::locked) {
            return Err(crate::i18n::text("ui-unlock-the-panel-first").into());
        }
        if let Destination::Group { active, slot } = destination
            && (group.members.contains(&active)
                || !s.views.iter().any(|v| v.id == active)
                || !s.workspace.tab_visible(active)
                || s.workspace.panel(active).is_none_or(|p| !p.supports_tabs())
                || slot > s.workspace.tab_members(&active).len())
        {
            return Ok(());
        }
        (s.workspace.clone(), replacement_tab(group, id), s.runtime.as_ref().map(|r| r.layouts.positions.clone()))
    };
    workspace.sync_tab_windows();
    let mut groups = workspace.tab_groups().to_vec();
    let source = groups.iter_mut().find(|g| g.members.contains(&id)).unwrap();
    source.members.retain(|member| *member != id);
    if let Some(next) = replacement { source.active = next; }
    groups.retain(|g| g.members.len() > 1);
    match destination {
        Destination::Group { active, slot } => {
            let mut members = workspace.tab_members(&active).to_vec();
            members.insert(slot, id);
            groups.retain(|g| g.active != active);
            groups.push(PaneTabs { active, members });
        }
        Destination::Desktop { logical, .. } => workspace.panel_mut(id).unwrap().set_rect(logical),
        Destination::Offset => {
            let panel = workspace.panel_mut(id).unwrap();
            let mut rect = panel.rect();
            rect.x += 32.0;
            rect.y += 32.0;
            panel.set_rect(rect);
        }
    }
    workspace.set_tab_groups(groups).map_err(|e| e.to_string())?;

    // Switch the source window while both IDs still belong to it. Do not
    // persist an intermediate active tab or lose the outgoing cached model.
    let detached = !matches!(destination, Destination::Group { .. });
    let mut previous = None;
    let result = (|| {
        if let Some(next) = replacement { present_selection(state, id, next)?; }
        {
            let mut s = state.borrow_mut();
            previous = Some(std::mem::replace(&mut s.workspace, workspace));
            if let Some(runtime) = &mut s.runtime {
                let positions = &mut runtime.layouts.positions;
                let new_position = match destination {
                    Destination::Desktop { physical, .. } => Some(physical),
                    Destination::Group { active, .. } => positions.get(&active).copied(),
                    Destination::Offset => None,
                };
                positions.remove(&id);
                if let Some(position) = new_position { positions.insert(id, position); }
            }
        }
        if detached { create_view(state, id)?; }
        let mut s = state.borrow_mut();
        let layout = display_layout::capture(&mut s);
        let PaneApp { store, workspace, .. } = &mut *s;
        store.save_workspace_with_layout(workspace, layout.as_ref().map(|(key, rects)| (key.as_str(), rects.as_slice())))
            .map_err(|e| e.to_string())
    })();
    if let Err(error) = result {
        let (view, switched) = {
            let mut s = state.borrow_mut();
            let switched = replacement.filter(|next| s.views.iter().any(|v| v.id == *next));
            let view = if let Some(previous) = previous {
                s.workspace = previous;
                if detached { take_view(&mut s, id) } else { None }
            } else { None };
            (view, switched)
        };
        drop(view);
        let restored = switched.map(|next| present_selection(state, next, id)).transpose();
        if let (Some(runtime), Some(positions)) = (&mut state.borrow_mut().runtime, positions) {
            runtime.layouts.positions = positions;
        }
        restored?;
        return Err(error);
    }
    let mut s = state.borrow_mut();
    if detached { restore_cached_model(&mut s, id); }
    refresh_changed_views(&mut s, true);
    s.refresh_panel_settings();
    s.wake.notify();
    Ok(())
}

pub(super) fn restore_cached_model(s: &mut PaneApp, id: PanelId) {
    if let Some(mut cached) = s.tab_models.remove(&id) {
        let view = s.views.iter().find(|v| v.id == id).unwrap();
        let fresh = view.model.borrow();
        cached.title = fresh.title.clone();
        if (cached.free_layout && !cached.is_list()) != (fresh.free_layout && !fresh.is_list()) { cached.scroll = 0; }
        cached.list_view = fresh.list_view;
        cached.icon_display = fresh.icon_display;
        cached.fixed_grid = fresh.fixed_grid;
        cached.free_layout = fresh.free_layout;
        cached.apply_appearance(fresh.app_theme, fresh.theme, fresh.backdrop);
        cached.collapsed = fresh.collapsed;
        cached.locked = fresh.locked;
        cached.auto_hide = fresh.auto_hide;
        cached.reveal = fresh.reveal;
        cached.options = fresh.options;
        cached.native_material = fresh.native_material;
        drop(fresh);
        cached.focused = view.model.borrow().focused;
        cached.merge_preview.clear();
        cached.merge_occluded = false;
        cached.renaming = None;
        cached.title_editing = None;
        cached.hovered_item = None;
        cached.hovered_button = None;
        cached.hovered_tab = None;
        cached.pressed_button = None;
        *view.model.borrow_mut() = cached;
    }
    if let Some(view) = s.views.iter().find(|v|v.id==id) { decorate(s, id, &mut view.model.borrow_mut()); }
}

fn take_view(s: &mut PaneApp, id: PanelId) -> Option<View> {
    let at = s.views.iter().position(|v| v.id == id)?;
    let view = s.views.remove(at);
    let hwnd = view.window.hwnd().cast();
    window::prepare_close(hwnd);
    hybrid::unregister_drop(s, hwnd);
    Some(view)
}

fn merge(state: &Rc<RefCell<PaneApp>>, from: PanelId, to: PanelId) -> Result<(), String> {
    let view = {
        let mut s = state.borrow_mut();
        for id in [from, to] {
            let panel = s.workspace.panel(id).ok_or(crate::i18n::text("ui-panel-closed"))?;
            if (id == from && panel.locked()) || !panel.supports_tabs() {
                return Err(crate::i18n::text("ui-select-an-unlocked-group-panel").into());
            }
            if !s.views.iter().any(|v| v.id == id) {
                return Err(crate::i18n::text("ui-panel-closed-or-active-tab-changed").into());
            }
        }
        if from == to {
            return Ok(());
        }
        let destination = s.workspace.tab_members(&to);
        if destination.contains(&from) {
            return Ok(());
        }
        let previous = s.workspace.clone();
        let source = s.workspace.tab_members(&from);
        let mut members = Vec::with_capacity(destination.len() + source.len());
        members.extend_from_slice(destination);
        members.extend_from_slice(source);
        let mut groups = s.workspace.tab_groups().to_vec();
        groups.retain(|g| !g.members.contains(&from) && !g.members.contains(&to));
        groups.push(PaneTabs {
            members,
            active: to,
        });
        s.workspace
            .set_tab_groups(groups)
            .map_err(|e| e.to_string())?;
        let workspace = s.workspace.clone();
        if let Err(error) = s.store.save_workspace(&workspace) {
            s.workspace = previous;
            return Err(error.to_string());
        }
        let view = take_view(&mut s, from).unwrap();
        s.tab_models.insert(from, view.model.borrow().clone());
        refresh_changed_views(&mut s, true);
        s.wake.notify();
        view
    };
    drop(view);
    Ok(())
}

fn header_contains(bounds: RECT, dpi: u32, point: windows_sys::Win32::Foundation::POINT) -> bool {
    let height = (layout::HEADER * dpi.max(96) as f32 / 96.0).round() as i32;
    point.x >= bounds.left
        && point.x < bounds.right
        && point.y >= bounds.top
        && point.y < (bounds.top + height).min(bounds.bottom)
}

fn merge_target(s: &PaneApp, from: PanelId) -> Option<PanelId> {
    if s.workspace
        .panel(from)
        .is_none_or(|p| p.locked() || !p.supports_tabs())
    {
        return None;
    }
    let mut pointer = windows_sys::Win32::Foundation::POINT::default();
    if unsafe { GetCursorPos(&raw mut pointer) } == 0 {
        return None;
    }
    let retained = MERGE_HOVER.with(|hover| {
        let hover = hover.borrow();
        hover
            .candidate
            .filter(|(source, _, _)| *source == from && hover.ready)
            .map(|(_, to, _)| to)
    });
    if let Some(view) = s.views.iter().find(|v| Some(v.id) == retained) {
        let hwnd = view.window.hwnd().cast();
        let mut bounds = RECT::default();
        let dpi = crate::pane::window::common::dpi(hwnd);
        let margin = (6.0 * dpi as f32 / 96.0).round() as i32;
        if s.workspace
            .panel(view.id)
            .is_some_and(|p| p.supports_tabs())
            && unsafe { IsWindowVisible(hwnd) != 0 && GetWindowRect(hwnd, &raw mut bounds) != 0 }
        {
            let bottom = bounds.top + (layout::HEADER * dpi as f32 / 96.0).round() as i32;
            if pointer.x >= bounds.left - margin
                && pointer.x < bounds.right + margin
                && pointer.y >= bounds.top - margin
                && pointer.y < bottom + margin
            {
                return Some(view.id);
            }
        }
    }
    // Follow native stacking order, ignoring only the pane being dragged.
    let mut hwnd = unsafe { GetTopWindow(std::ptr::null_mut()) };
    while !hwnd.is_null() {
        if let Some(view) = s
            .views
            .iter()
            .find(|v| v.id != from && v.window.hwnd().cast() == hwnd)
        {
            let mut bounds = RECT::default();
            if unsafe {
                IsWindowVisible(hwnd) != 0
                    && IsIconic(hwnd) == 0
                    && GetWindowRect(hwnd, &raw mut bounds) != 0
            } && pointer.x >= bounds.left
                && pointer.x < bounds.right
                && pointer.y >= bounds.top
                && pointer.y < bounds.bottom
            {
                return (s
                    .workspace
                    .panel(view.id)
                    .is_some_and(|p| p.supports_tabs())
                    && header_contains(bounds, crate::pane::window::common::dpi(hwnd), pointer))
                .then_some(view.id);
            }
        }
        hwnd = unsafe { GetWindow(hwnd, GW_HWNDNEXT) };
    }
    None
}

#[derive(Default)]
struct MergeHover {
    candidate: Option<(PanelId, PanelId, std::time::Instant)>,
    ready: bool,
}
impl MergeHover {
    fn update(
        &mut self,
        from: PanelId,
        target: Option<PanelId>,
        now: std::time::Instant,
    ) -> Option<PanelId> {
        if self.candidate.map(|(source, to, _)| (source, to)) != target.map(|to| (from, to)) {
            self.candidate = target.map(|to| (from, to, now));
            self.ready = false;
        }
        if let Some((_, to, since)) = self.candidate {
            self.ready |= now.duration_since(since) >= std::time::Duration::from_millis(150);
            return self.ready.then_some(to);
        }
        None
    }
}
thread_local! { static MERGE_HOVER: RefCell<MergeHover> = RefCell::new(MergeHover::default()); }

fn highlight_merge(s: &PaneApp, source: PanelId, target: Option<PanelId>) {
    let incoming: Vec<_> = s.workspace.tab_members(&source)
        .iter().copied()
        .filter_map(|id| s.workspace.panel(id).map(|p| (id, p.title().to_owned())))
        .collect();
    for view in &s.views {
        let preview = if target == Some(view.id) {
            incoming.clone()
        } else {
            Vec::new()
        };
        let mut model = view.model.borrow_mut();
        model.merge_occluded = target.is_some() && view.id == source;
        if model.merge_preview != preview {
            model.merge_preview = preview;
            unsafe {
                InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
            }
        }
    }
}

pub(super) fn preview_merge(s: &PaneApp, from: PanelId) -> bool {
    // Mouse-up is committed by WM_EXITSIZEMOVE; a timer between the two must not erase the preview.
    if unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x01) } >= 0 {
        return MERGE_HOVER.with(|hover| hover.borrow().ready);
    }
    let candidate = merge_target(s, from);
    let target = MERGE_HOVER.with(|hover| {
        hover
            .borrow_mut()
            .update(from, candidate, std::time::Instant::now())
    });
    highlight_merge(s, from, target);
    candidate.is_some()
}

pub(super) fn finish_move(
    state: &Rc<RefCell<PaneApp>>,
    from: PanelId,
    commit: bool,
) -> Result<(), String> {
    let (owner, target) = {
        let s = state.borrow();
        let hit = merge_target(&s, from);
        let target = MERGE_HOVER.with(|hover| {
            let mut hover = hover.borrow_mut();
            let target = hover
                .candidate
                .filter(|(source, _, _)| *source == from && hover.ready)
                .map(|(_, target, _)| target)
                .filter(|target| commit && hit == Some(*target));
            *hover = MergeHover::default();
            target
        });
        highlight_merge(&s, from, None);
        if target.is_some() {
            if let Some(view) = s.views.iter().find(|v| v.id == from) {
                view.model.borrow_mut().merge_occluded = true;
            }
        }
        let owner = s
            .views
            .iter()
            .find(|v| v.id == from)
            .ok_or(crate::i18n::text("ui-panel-closed"))?
            .window
            .hwnd() as isize;
        (owner, target)
    };
    let Some(to) = target else {
        return Ok(());
    };
    let weak = Rc::downgrade(state);
    // Close the source only after the native move callback and geometry save return.
    if !window::post_action(owner as _, move || {
        if let Some(state) = weak.upgrade() {
            if let Err(error) = merge(&state, from, to) {
                unsafe {
                    PostMessageW(owner as _, window::RESTORE_MERGE, 0, 0);
                }
                crate::error_report::error_in(owner, "pane.tabs.merge", &error);
            }
        }
    }) {
        unsafe {
            PostMessageW(owner as _, window::RESTORE_MERGE, 0, 0);
        }
        return Err(crate::i18n::text("panel-merge-dispatch-failed").into());
    }
    Ok(())
}

/// Drawing-only projection: never alters the real tabs, hit targets or active content.
pub(super) fn merge_strip(model: &GroupModel, width: f32) -> Vec<(std::borrow::Cow<'_, str>, bool, bool, RectDip)> {
    use std::borrow::Cow;
    if model.merge_preview.is_empty() {
        return Vec::new();
    }
    let existing_len = model.tabs.len().max(1);
    let inset = layout::HEADER_INSET;
    let available = (width - 2.0 * inset).max(1.0);
    let capacity = ((available / 72.0).floor() as usize).max(2);
    let incoming_count = model.merge_preview.len().min(capacity - existing_len.min((capacity / 2).max(1)));
    let existing_count = existing_len.min(capacity - incoming_count);
    let mut labels = Vec::with_capacity(existing_count + incoming_count);
    if model.tabs.is_empty() {
        labels.push((Cow::Borrowed(model.title.as_str()), false, true));
    } else {
        let start = visible_start(model, existing_count);
        labels.extend(model.tabs[start..start + existing_count].iter().map(|(id, title)| {
            (Cow::Borrowed(title.as_str()), false, *id == model.active_tab)
        }));
    }
    for (index, (_, title)) in model.merge_preview.iter().take(incoming_count).enumerate() {
        let remaining = model.merge_preview.len() - index;
        let text = if index + 1 == incoming_count && remaining > 1 {
            crate::i18n::format("ui-tabs-a81a", &[("remaining", format!("{}", remaining))])
        } else {
            format!("＋ {title}")
        };
        labels.push((Cow::Owned(text), true, false));
    }
    let bounds = tab_rects(
        labels.iter().map(|(title, _, _)| title.as_ref()),
        available,
        model.tab_left_aligned,
        model.tab_style,
    );
    labels.into_iter().zip(bounds)
        .map(|((title, incoming, active), bounds)| (title, incoming, active, bounds))
        .collect()
}

/// Shared geometry for painting and pointer input; keep the active tab visible.
pub(super) fn strip(model: &GroupModel, width: f32) -> Vec<(PanelId, RectDip)> {
    strip_with_alignment(model, width, model.tab_left_aligned)
}

pub(super) struct TabStrip<'a> {
    pub tabs: &'a [(PanelId, String)],
    pub bounds: Vec<RectDip>,
    pub overflow: (bool, bool),
}

fn visible_start(model: &GroupModel, count: usize) -> usize {
    if count >= model.tabs.len() {
        return 0;
    }
    let active = model.tabs.iter().position(|(id, _)| *id == model.active_tab).unwrap_or(0);
    active.saturating_sub(count / 2).min(model.tabs.len() - count)
}

pub(super) fn visible_strip(model: &GroupModel, width: f32, left_aligned: bool) -> TabStrip<'_> {
    if model.tabs.len() < 2 {
        return TabStrip { tabs: &[], bounds: Vec::new(), overflow: (false, false) };
    }
    let right_buttons = layout::header_right_buttons_width(
        usize::from(model.folder.is_some()) + usize::from(left_aligned),
    );
    let available = (width - right_buttons - layout::HEADER_INSET * 2.0)
        .max(if left_aligned { 1.0 } else { 72.0 });
    let count = if left_aligned {
        model.tabs.len()
    } else {
        ((available / 72.0).floor() as usize).clamp(1, model.tabs.len())
    };
    let start = visible_start(model, count);
    let tabs = &model.tabs[start..start + count];
    let bounds = tab_rects(tabs.iter().map(|(_, title)| title.as_str()), available, left_aligned, model.tab_style);
    TabStrip { tabs, bounds, overflow: (start > 0, start + count < model.tabs.len()) }
}

fn strip_with_alignment(model: &GroupModel, width: f32, left_aligned: bool) -> Vec<(PanelId, RectDip)> {
    let strip = visible_strip(model, width, left_aligned);
    strip.tabs.iter().zip(strip.bounds).map(|((id, _), bounds)| (*id, bounds)).collect()
}

const TITLE_PADDING: f32 = 8.0;

pub(super) fn title_padding(width: f32, buttons: bool) -> f32 {
    TITLE_PADDING.min(width * if buttons { 0.15 } else { 0.2 })
}

pub(super) fn title_format(
    family: &str,
    active: bool,
) -> windows::core::Result<windows::canvas::TextFormat> {
    canvas::label_format(
        family,
        12.0,
        if active { 600 } else { 400 },
        windows::canvas::TextAlignment::Center,
        windows::canvas::WordWrapping::NoWrap,
        None,
    )
}

// Cache only measured widths, never COM objects, and bound user-provided titles.
thread_local! {
    static TITLE_WIDTHS: RefCell<HashMap<(String, String, &'static str), f32>> = RefCell::new(HashMap::new());
}
fn title_width(title: &str) -> f32 {
    let family = fonts::family();
    let key = (title.to_owned(), family.clone(), crate::i18n::default_font());
    if let Some(width) = TITLE_WIDTHS.with(|cache| cache.borrow().get(&key).copied()) {
        return width;
    }
    // Reserve both weights so changing selection never moves or trims a fitting title.
    let measure = |active| {
        let format = title_format(&family, active).ok()?;
        let text = windows::canvas::TextLayout::new(title, &format, 10000.0, 100.0).ok()?;
        let width = text.metrics().width;
        width.is_finite().then_some(width)
    };
    // Do not cache a transient DirectWrite failure; a later paint can retry.
    let Some((normal, active)) = measure(false).zip(measure(true)) else {
        return 120.0;
    };
    let width = (normal.max(active).ceil() + 2.0 * TITLE_PADDING).clamp(56.0, 200.0);
    TITLE_WIDTHS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() >= 512 { cache.clear(); }
        cache.insert(key, width);
    });
    width
}

fn tab_rects<'a>(titles: impl Iterator<Item = &'a str>, available: f32, left_aligned: bool, style: PanelTabStyle) -> Vec<RectDip> {
    let mut widths: Vec<_> = titles.map(|title| if left_aligned { title_width(title) } else { 0.0 }).collect();
    if widths.is_empty() { return Vec::new(); }
    let count = widths.len() as f32;
    let gap = if style == PanelTabStyle::Button {
        if left_aligned { 4.0_f32.min(available / (count * 4.0)) } else { 6.0 }
    } else {
        8.0_f32.min(available / (count * 4.0))
    };
    let budget = if left_aligned { available - gap * (count - 1.0) }
        else { (available - gap * (count - 1.0)).max(count) };
    let equal = budget / count;
    if !left_aligned {
        widths.fill(equal);
    } else {
        let total: f32 = widths.iter().sum();
        if total > budget {
            // Cap long titles first so short titles keep their natural width.
            let (mut low, mut high) = (0.0, widths.iter().copied().fold(0.0_f32, f32::max));
            for _ in 0..24 {
                let cap = (low + high) * 0.5;
                if widths.iter().map(|width| width.min(cap)).sum::<f32>() > budget {
                    high = cap;
                } else {
                    low = cap;
                }
            }
            for width in &mut widths { *width = width.min(low); }
        }
    }
    let inset = layout::HEADER_INSET;
    let mut x = inset;
    widths.into_iter().map(|width| {
        let rect = RectDip { x, y: inset, width, height: layout::HEADER - 2.0 * inset };
        x += width + gap;
        rect
    }).collect()
}

pub(super) fn hit(model: &GroupModel, width: f32, x: f32, y: f32) -> Option<PanelId> {
    strip(model, width)
        .into_iter()
        .find(|(_, r)| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
        .map(|(hit, _)| hit)
}

pub(super) fn adjacent_from(model: &GroupModel, target: PanelId, step: i8) -> Option<PanelId> {
    let at = model
        .tabs
        .iter()
        .position(|(id, _)| *id == target)?;
    let next = (at as isize + step as isize).rem_euclid(model.tabs.len() as isize) as usize;
    Some(model.tabs[next].0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhausted_tab_ids_report_the_identifier_error_without_mutation() {
        let state = Rc::new(RefCell::new(super::super::tests::test_state()));
        state.borrow_mut().workspace.add_panel(Panel::new(
            PanelId::new(u64::MAX), "Last ID", RectDip::default(),
        )).unwrap();
        let before = state.borrow().workspace.clone();
        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                let expected = crate::i18n::text("tab-id-overflow");
                assert_ne!(expected, "tab-id-overflow");
                assert_eq!(add(&state, PanelId::new(1)).unwrap_err(), expected);
                assert_eq!(state.borrow().workspace, before);
            });
        }
    }

    #[test]
    fn shared_window_caption_tracks_only_the_active_tab() {
        let _sta = test_support::apartment();
        let state = Rc::new(RefCell::new(super::super::tests::test_state()));
        let first = PanelId::new(1);
        create_view(&state, first).unwrap();
        let hwnd = state.borrow().views[0].window.hwnd().cast();
        add(&state, first).unwrap();
        let second = state.borrow().views[0].id;
        handle(&state, second, Event::SetTitle("资料 📂".into())).unwrap();
        assert_eq!(test_support::window_title(hwnd), "LucidDesk — 资料 📂");
        select(&state, second, first).unwrap();
        assert_eq!(test_support::window_title(hwnd), "LucidDesk — Group 1");
        handle(&state, second, Event::SetTitle("资料库".into())).unwrap();
        assert_eq!(test_support::window_title(hwnd), "LucidDesk — Group 1");
        select(&state, first, second).unwrap();
        assert_eq!(test_support::window_title(hwnd), "LucidDesk — 资料库");
    }

    #[test]
    fn tabs_share_one_window_keep_selection_and_release_only_closed_membership() {
        let _apartment = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(super::super::tests::test_state()));
        state
            .borrow_mut()
            .workspace
            .set_appearance(luciddesk_core::PanelTheme::Dark, luciddesk_core::Backdrop::Mica);
        let first = PanelId::new(1);
        create_view(&state, first).unwrap();
        let hwnd = state.borrow().views[0].window.hwnd();
        state.borrow().views[0]
            .model
            .borrow_mut()
            .select_item(1, false, false);
        let original = state.borrow().workspace.desktop_items().to_vec();
        add(&state, first).unwrap();
        let second = state.borrow().views[0].id;
        assert_ne!(first, second);
        assert_eq!(state.borrow().views.len(), 1);
        assert_eq!(state.borrow().views[0].window.hwnd(), hwnd);
        assert_eq!(state.borrow().workspace.desktop_items(), original);
        assert!(state.borrow().views[0].model.borrow().items.is_empty());
        handle(&state, second, Event::SetTitle("资料".into())).unwrap();
        select(&state, second, first).unwrap();
        assert_eq!(state.borrow().views[0].model.borrow().selected, Some(1));
        assert_eq!(state.borrow().views[0].model.borrow().tabs[1].1, "资料");
        let active = state.borrow().views[0].model.clone();
        let revision = active.borrow().items_revision;
        active.borrow_mut().hovered_item = Some(1);
        handle(&state, second, Event::SetTitle("资料库".into())).unwrap();
        assert_eq!(active.borrow().tabs[1].1, "资料库");
        assert_eq!(active.borrow().title, state.borrow().workspace.panel(first).unwrap().title());
        assert_eq!(active.borrow().items_revision, revision);
        assert_eq!(active.borrow().hovered_item, Some(1));
        add(&state, first).unwrap();
        let third = state.borrow().views[0].id;
        select(&state, third, first).unwrap();
        handle(&state, first, Event::CloseTabId(third)).unwrap();
        assert_eq!(state.borrow().views[0].id, first);
        assert!(state.borrow().workspace.panel(third).is_none());
        handle(&state, first, Event::MoveTabId(second, -1)).unwrap();
        assert_eq!(state.borrow().views[0].id, first);
        assert_eq!(
            state.borrow().workspace.tab_group(first).unwrap().members[0],
            second
        );
        detach(&state, second).unwrap();
        assert_eq!(state.borrow().views.len(), 2);
        let detached = state.borrow().views.iter().find(|v| v.id == second).unwrap().window.hwnd().cast();
        let above = |a, b| unsafe {
            let mut current = GetWindow(b, GW_HWNDPREV);
            while !current.is_null() {
                if current == a { return true; }
                current = GetWindow(current, GW_HWNDPREV);
            }
            false
        };
        assert!(above(detached, hwnd.cast()));
        unsafe { SendMessageW(hwnd.cast(), WM_MOUSEACTIVATE, 0, HTCLIENT as isize); }
        assert!(above(hwnd.cast(), detached));
        unsafe { SendMessageW(detached, WM_MOUSEACTIVATE, 0, HTCLIENT as isize); }
        assert!(above(detached, hwnd.cast()));
        assert!(state.borrow().workspace.tab_groups().is_empty());
        assert_eq!(state.borrow().workspace.desktop_items(), original);
        merge(&state, second, first).unwrap();
        assert_eq!(state.borrow().views.len(), 1);
        assert_eq!(state.borrow().views[0].window.hwnd(), hwnd);
        assert_eq!(state.borrow().views[0].model.borrow().selected, Some(1));
        detach(&state, first).unwrap();
        assert_eq!(state.borrow().views.len(), 2);
        assert_eq!(
            state
                .borrow()
                .views
                .iter()
                .find(|v| v.id == first)
                .unwrap()
                .model
                .borrow()
                .selected,
            Some(1)
        );
        merge(&state, first, second).unwrap();
        select(&state, second, first).unwrap();
        assert_eq!(
            state.borrow().store.load_workspace().unwrap(),
            state.borrow().workspace
        );
        close(&state, first).unwrap();
        assert_eq!(state.borrow().views.len(), 1);
        assert_eq!(state.borrow().views[0].id, second);
        assert!(state.borrow().workspace.tab_groups().is_empty());
        assert!(state.borrow().workspace.desktop_items().iter().all(|item| !matches!(item.placement(), DesktopPlacement::Pane { pane_id, .. } if *pane_id == first)));
        assert_eq!(
            state.borrow().store.load_workspace().unwrap(),
            state.borrow().workspace
        );
        window::prepare_close(state.borrow().views[0].window.hwnd().cast());
        drop(state);
        // Exercise both sources in one UI apartment, as the application does.
        folder_panels_reject_tab_creation_and_merging();
        merge_whole_groups_and_reject_locked_panes();
    }

    fn merge_whole_groups_and_reject_locked_panes() {
        let state = Rc::new(RefCell::new(super::super::tests::test_state()));
        state
            .borrow_mut()
            .workspace
            .set_appearance(luciddesk_core::PanelTheme::Dark, luciddesk_core::Backdrop::Mica);
        let first = PanelId::new(1);
        create_view(&state, first).unwrap();
        add(&state, first).unwrap();
        let second = state.borrow().views[0].id;
        detach(&state, second).unwrap();
        add(&state, first).unwrap();
        let left = state.borrow().workspace.tab_group(first).unwrap().clone();
        add(&state, second).unwrap();
        let right = state.borrow().workspace.tab_group(second).unwrap().clone();
        state
            .borrow_mut()
            .workspace
            .panel_mut(right.active)
            .unwrap()
            .set_locked(true);
        let before = state.borrow().workspace.clone();
        highlight_merge(&state.borrow(), left.active, Some(right.active));
        assert!(
            state
                .borrow()
                .views
                .iter()
                .find(|v| v.id == right.active)
                .unwrap()
                .model
                .borrow()
                .merge_preview
                .is_empty()
                == false
        );
        finish_move(&state, left.active, false).unwrap();
        assert!(
            state
                .borrow()
                .views
                .iter()
                .all(|v| v.model.borrow().merge_preview.is_empty())
        );
        state.borrow_mut().workspace.panel_mut(left.active).unwrap().set_locked(true);
        assert!(merge(&state, left.active, right.active).is_err());
        state.borrow_mut().workspace.panel_mut(left.active).unwrap().set_locked(false);
        assert!(detach(&state, right.active).is_err());
        assert_eq!(state.borrow().workspace, before);
        assert_eq!(state.borrow().views.len(), 2);
        state
            .borrow_mut()
            .workspace
            .panel_mut(right.active)
            .unwrap()
            .set_locked(false);
        merge(&state, left.active, right.active).unwrap();
        let mut expected = right.members;
        expected.extend(left.members);
        assert_eq!(
            state.borrow().workspace.tab_group(first).unwrap().members,
            expected
        );
        assert_eq!(state.borrow().views.len(), 1);
        assert_eq!(state.borrow().views[0].id, right.active);
        detach(&state, first).unwrap();
        assert_eq!(
            state
                .borrow()
                .workspace
                .tab_group(second)
                .unwrap()
                .members
                .len(),
            3
        );
        assert_eq!(state.borrow().views.len(), 2);
        assert_eq!(
            state.borrow().store.load_workspace().unwrap(),
            state.borrow().workspace
        );
        handle(&state, first, Event::ClosePane).unwrap();
        handle(&state, right.active, Event::ClosePane).unwrap();
    }

    fn folder_panels_reject_tab_creation_and_merging() {
        let root = tempfile::tempdir().unwrap();
        let state = Rc::new(RefCell::new(super::super::tests::test_state()));
        let first = PanelId::new(1);
        let folder = PanelId::new(90);
        let mut panel = Panel::new(folder, "Folder", RectDip::default());
        panel.set_folder(Some(root.path().to_path_buf()));
        state.borrow_mut().workspace.add_panel(panel).unwrap();
        state.borrow_mut().workspace.set_appearance(luciddesk_core::PanelTheme::Dark, luciddesk_core::Backdrop::Mica);
        create_view(&state, first).unwrap();
        create_view(&state, folder).unwrap();
        let before = state.borrow().workspace.clone();
        assert!(add(&state, folder).is_err());
        assert!(merge(&state, folder, first).is_err());
        assert!(merge(&state, first, folder).is_err());
        assert_eq!(merge_target(&state.borrow(), folder), None);
        assert_eq!(state.borrow().workspace, before);
        handle(&state, folder, Event::ClosePane).unwrap();
        handle(&state, first, Event::ClosePane).unwrap();
    }

    #[test]
    fn merge_preview_waits_and_resets_without_mutating_real_tabs() {
        let now = std::time::Instant::now();
        let from = PanelId::new(1);
        let to = PanelId::new(2);
        let mut hover = MergeHover::default();
        assert_eq!(hover.update(from, Some(to), now), None);
        assert_eq!(
            hover.update(from, Some(to), now + std::time::Duration::from_millis(149)),
            None
        );
        assert_eq!(
            hover.update(from, Some(to), now + std::time::Duration::from_millis(150)),
            Some(to)
        );
        assert_eq!(
            hover.update(from, None, now + std::time::Duration::from_millis(200)),
            None
        );
        assert!(!hover.ready);
        assert_eq!(
            hover.update(from, Some(to), now + std::time::Duration::from_millis(201)),
            None
        );
        let state = super::super::tests::test_state();
        let mut model = create_model(&state, from).unwrap();
        model.tabs = vec![(from, "当前".into()), (to, "另一个".into())];
        model.active_tab = to;
        model.merge_preview = (3..=12)
            .map(|id| (PanelId::new(id), format!("加入 {id}")))
            .collect();
        let original = model.tabs.clone();
        for width in [260.0, 420.0, 1200.0] {
            let strip = merge_strip(&model, width);
            assert!(
                strip
                    .iter()
                    .any(|(_, incoming, active, _)| !incoming && *active)
            );
            assert!(
                strip
                    .iter()
                    .any(|(text, incoming, _, _)| *incoming && text.starts_with('＋'))
            );
            let mut previous_right = 0.0;
            for (_, _, _, rect) in strip {
                assert!(rect.x >= previous_right && rect.x + rect.width <= width);
                previous_right = rect.x + rect.width;
            }
        }
        assert_eq!(model.tabs, original);
        assert_eq!(model.active_tab, to);
        model.merge_preview.clear();
        assert!(merge_strip(&model, 420.0).is_empty());
    }

    #[test]
    fn merge_header_hit_respects_dpi_and_excludes_content() {
        use windows_sys::Win32::Foundation::POINT;
        for dpi in [96, 144, 192] {
            let bounds = RECT {
                left: -500,
                top: 100,
                right: -100,
                bottom: 600,
            };
            let bottom = 100 + (layout::HEADER * dpi as f32 / 96.0).round() as i32;
            assert!(header_contains(bounds, dpi, POINT { x: -500, y: 100 }));
            assert!(header_contains(
                bounds,
                dpi,
                POINT {
                    x: -101,
                    y: bottom - 1
                }
            ));
            for point in [
                POINT { x: -501, y: 110 },
                POINT { x: -100, y: 110 },
                POINT { x: -300, y: 99 },
                POINT { x: -300, y: bottom },
                POINT { x: -300, y: 500 },
            ] {
                assert!(!header_contains(bounds, dpi, point));
            }
        }
    }

    #[test]
    fn natural_tab_width_fits_normal_and_selected_titles() {
        use crate::pane::test_support::single_line_trimmed;
        let _sta = crate::pane::test_support::apartment();
        for locale in [0, 2] {
            crate::i18n::with_locale(locale, || {
                for title in ["临时文件 123", "Development", "Project documentation"] {
                    let width = title_width(title);
                    for active in [false, true] {
                        let format = title_format(&fonts::family(), active).unwrap();
                        let layout = windows::canvas::TextLayout::new(
                            title,
                            &format,
                            width - 2.0 * title_padding(width, false),
                            layout::HEADER - 2.0 * layout::HEADER_INSET,
                        ).unwrap();
                        assert!(!single_line_trimmed(&layout), "{title} {active} {width}");
                    }
                }
                assert_eq!(title_width(&"W".repeat(128)), 200.0);
            });
        }
    }

    #[test]
    fn left_aligned_tabs_measure_titles_and_shrink_without_hiding_active_tabs() {
        let _sta = crate::pane::test_support::apartment();
        let state = super::super::tests::test_state();
        let mut model = create_model(&state, PanelId::new(1)).unwrap();
        model.tabs = vec![(PanelId::new(1), "A".into()), (PanelId::new(2), "Project documentation".into())];
        let short = strip_with_alignment(&model, 800.0, true);
        assert!(short[1].1.width > short[0].1.width);
        assert_eq!(short[0].1.x, layout::HEADER_INSET);
        assert!(short[1].1.x + short[1].1.width < 800.0 - layout::HEADER_INSET);
        model.tabs[0].1 = "A much longer renamed title".into();
        assert!(strip_with_alignment(&model, 800.0, true)[0].1.width > short[0].1.width);
        model.tabs = (1..=12).map(|id| (PanelId::new(id), format!("项目 {id} — long title 🗂️"))).collect();
        for mode in [false, true] {
            for active in 1..=12 {
                model.active_tab = PanelId::new(active);
                for width in [90.0, 260.0, 420.0, 800.0] {
                    let tabs = strip_with_alignment(&model, width, mode);
                    if mode { assert_eq!(tabs.len(), model.tabs.len()); }
                    assert!(tabs.iter().any(|(id, _)| *id == model.active_tab));
                    for pair in tabs.windows(2) {
                        assert!(pair[0].1.x + pair[0].1.width < pair[1].1.x);
                    }
                    for (_, bounds) in tabs {
                        assert!(bounds.width > 0.0);
                        assert!(bounds.x + bounds.width <= width - layout::HEADER_INSET + 0.01);
                        assert!(bounds.y + bounds.height <= layout::HEADER);
                    }
                }
            }
        }
    }

    #[test]
    fn tab_hit_geometry_never_overlaps_content_and_active_tab_survives_overflow() {
        let mut state = super::super::tests::test_state();
        state
            .workspace
            .set_appearance(luciddesk_core::PanelTheme::Dark, luciddesk_core::Backdrop::Mica);
        let mut model = create_model(&state, PanelId::new(1)).unwrap();
        model.tabs = (1..=12)
            .map(|id| (PanelId::new(id), format!("标签 {id}")))
            .collect();
        model.active_tab = PanelId::new(10);
        for folder in [None, Some(std::path::PathBuf::from("C:/"))] {
            model.folder = folder;
            for collapsed in [false, true] {
                model.collapsed = collapsed;
                for width in [260.0, 420.0, 800.0] {
                    let strip = strip(&model, width);
                    assert!(strip.iter().any(|(hit, _)| *hit == model.active_tab));
                    for (expected, rect) in strip {
                        let (x, y) = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
                        assert_eq!(hit(&model, width, x, y), Some(expected));
                        assert!(rect.y >= 0.0 && rect.y + rect.height <= layout::HEADER);
                        assert!(model.header_button(width, x, y).is_none());
                        assert!(model.grid(width, 360.0).hit(x, y, 0.0, 3).is_none());
                        assert!(rect.x >= 0.0 && rect.x + rect.width <= width);
                    }
                }
            }
        }
    }
}
