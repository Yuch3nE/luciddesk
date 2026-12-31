//! Physical window bounds are remembered independently for each display topology.
use super::*;
use luciddesk_window::MonitorDescriptor;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TOPOLOGY_DELAY: Duration = Duration::from_secs(2);

/// Shared initial bounds for startup and user-created panels, in DIP.
pub(super) fn new_pane(workspace: &Workspace, search: bool) -> RectDip {
    let (width, height) = if search { (360.0, 200.0) } else { (480.0, 360.0) };
    let mut rect = RectDip::new(240.0, 240.0, width, height);
    // Compare origins rather than intersections: a small cascade intentionally overlaps.
    while workspace.panels().iter().any(|panel| {
        let existing = panel.rect();
        (existing.x - rect.x).abs() < 1.0 && (existing.y - rect.y).abs() < 1.0
    }) {
        rect.x -= 24.0;
        rect.y -= 24.0;
    }
    rect
}

pub(super) struct Layouts {
    monitors: Vec<MonitorDescriptor>,
    pending: Option<(Vec<MonitorDescriptor>, Instant)>,
    next_check: Option<Instant>,
    pub positions: HashMap<PanelId, RectDip>,
}
impl Default for Layouts {
    fn default() -> Self {
        Self {
            monitors: Vec::new(),
            pending: None,
            next_check: Some(Instant::now()),
            positions: HashMap::new(),
        }
    }
}
impl Layouts {
    pub(super) fn desktop_key(&self) -> Option<String> {
        if self.monitors.is_empty() || self.pending.is_some() {
            return None;
        }
        // WM_SETTINGCHANGE also fires for unrelated settings. The membership
        // tick can precede the scheduled monitor check by one message turn.
        if self.next_check.is_some() && self.monitors != luciddesk_window::enumerate_monitors() {
            return None;
        }
        Some(key(&self.monitors))
    }

    pub(super) fn max_scale(&self) -> f32 {
        self.monitors.iter().map(|monitor| monitor.dpi).max().unwrap_or(96) as f32 / 96.0
    }

    pub(super) fn invalidate(&mut self) {
        self.next_check = Some(Instant::now());
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.next_check
    }

    fn stable_change(&mut self, current: &[MonitorDescriptor], now: Instant) -> bool {
        if !usable_topology(current) {
            // A partial read interrupts the observation interval.
            self.pending = None;
            return false;
        }
        if self.monitors == current {
            self.pending = None;
            self.next_check = None;
            return false;
        }
        if let Some((pending, since)) = &self.pending && pending == current {
            return now.saturating_duration_since(*since) >= TOPOLOGY_DELAY;
        }
        self.pending = Some((current.to_vec(), now));
        false
    }
}
pub(super) fn key(monitors: &[MonitorDescriptor]) -> String {
    let mut parts: Vec<_> = monitors
        .iter()
        .map(|m| format!("{}:{:?}:{}", m.id.as_str(), m.work_area, m.dpi))
        .collect();
    parts.sort();
    parts.join("|")
}

fn usable_topology(monitors: &[MonitorDescriptor]) -> bool {
    // A partial topology would move panels off an unavailable display and
    // persist those positions. Wait for all work areas to become usable.
    !monitors.is_empty() && monitors.iter().all(MonitorDescriptor::is_usable)
}

fn fit(mut r: RectDip, monitors: &[MonitorDescriptor]) -> RectDip {
    let distance = |m: &&MonitorDescriptor| {
        let w = m.work_area;
        let x = r.x + r.width / 2.0;
        let y = r.y + r.height / 2.0;
        let dx = x - x.clamp(w.x as f32, (w.x + w.width) as f32);
        let dy = y - y.clamp(w.y as f32, (w.y + w.height) as f32);
        (dx * dx + dy * dy) as u64
    };
    if let Some(m) = monitors.iter().min_by_key(distance) {
        let w = m.work_area;
        r.width = r.width.min(w.width as f32).max(1.0);
        r.height = r.height.min(w.height as f32).max(1.0);
        r.x = r.x.clamp(w.x as f32, w.x as f32 + (w.width as f32 - r.width));
        r.y = r.y.clamp(w.y as f32, w.y as f32 + (w.height as f32 - r.height));
    }
    r
}

fn monitor_scale(r: RectDip, monitors: &[MonitorDescriptor]) -> f32 {
    monitors
        .iter()
        .find(|m| {
            let b = m.bounds;
            r.x >= b.x as f32
                && r.x < (b.x + b.width) as f32
                && r.y >= b.y as f32
                && r.y < (b.y + b.height) as f32
        })
        .or_else(|| monitors.first())
        .map_or(1.0, |m| m.dpi as f32 / 96.0)
}

#[derive(Default)]
pub(super) struct LayoutChanges {
    pub workspace: bool,
    pub positions: bool,
    saved: Option<SavedLayout>,
}

struct SavedLayout {
    topology: String,
    positions: HashMap<PanelId, RectDip>,
}

impl LayoutChanges {
    fn needs_save(&self, topology: &str, layout: &[(PanelId, RectDip)]) -> bool {
        self.saved.as_ref().is_none_or(|saved| {
            saved.topology != topology
                || saved.positions.len() != layout.len()
                || layout.iter().any(|(id, bounds)| saved.positions.get(id) != Some(bounds))
        })
    }
}

pub(super) fn initialize(
    s: &mut PaneApp,
    monitors: Vec<MonitorDescriptor>,
) -> Result<LayoutChanges, String> {
    if !usable_topology(&monitors) {
        return Ok(LayoutChanges::default());
    }
    let topology = key(&monitors);
    let saved: HashMap<_, _> = s
        .store
        .monitor_layout(&topology)
        .map_err(|e| e.to_string())?
        .into_iter()
        .collect();
    let Some(runtime) = &mut s.runtime else {
        return Ok(LayoutChanges::default());
    };
    let primary_scale = monitors.first().map_or(1.0, |m| m.dpi as f32 / 96.0);
    let mut positions = HashMap::new();
    let original: Vec<_> = s.workspace.panels().iter().map(|p| (p.id(), p.rect())).collect();
    for &(id, old) in &original {
        let panel = s.workspace.panel_mut(id).unwrap();
        let physical = saved
            .get(&id)
            .or_else(|| runtime.layouts.positions.get(&id))
            .copied()
            .unwrap_or(RectDip::from_bounds(
                old.x * primary_scale,
                old.y * primary_scale,
                old.width * primary_scale,
                old.height * primary_scale,
            ));
        let physical = fit(physical, &monitors);
        let scale = monitor_scale(physical, &monitors);
        panel.set_rect(RectDip::from_bounds(
            physical.x / scale,
            physical.y / scale,
            physical.width / scale,
            physical.height / scale,
        ));
        positions.insert(id, physical);
    }
    for group in s.workspace.tab_groups() {
        if let Some(position) = positions.get(&group.active).copied() {
            for id in &group.members { positions.insert(*id, position); }
        }
    }
    s.workspace.sync_tab_windows();
    let changes = LayoutChanges {
        workspace: s.workspace.panels().iter().map(|p| (p.id(), p.rect())).ne(original),
        positions: positions != saved,
        saved: Some(SavedLayout { topology, positions: saved }),
    };
    runtime.layouts = Layouts {
        monitors,
        pending: None,
        next_check: None,
        positions,
    };
    Ok(changes)
}

pub(super) fn place(s: &PaneApp, id: PanelId) {
    let Some(runtime) = &s.runtime else {
        return;
    };
    let Some(r) = runtime.layouts.positions.get(&id) else {
        return;
    };
    let Some(v) = s.views.iter().find(|v| v.id == id) else {
        return;
    };
    let scale = monitor_scale(*r, &runtime.layouts.monitors);
    let panel = s.workspace.panel(id).unwrap();
    let height = if panel.is_search() {
        56.0 * scale
    } else if v.model.borrow().collapsed {
        layout::HEADER * scale
    } else {
        r.height
    };
    unsafe {
        SetWindowPos(
            v.window.hwnd().cast(),
            std::ptr::null_mut(),
            r.x as i32,
            r.y as i32,
            r.width as i32,
            height as i32,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        if panel.is_search() {
            PostMessageW(v.window.hwnd().cast(), search::RESTORE_LAYOUT, 0, 0);
        }
    }
}

pub(super) fn capture(s: &mut PaneApp) -> Option<(String, Vec<(PanelId, RectDip)>)> {
    let Some(runtime) = &mut s.runtime else {
        return None;
    };
    let current = luciddesk_window::enumerate_monitors();
    if !usable_topology(&current) || runtime.layouts.monitors != current || runtime.layouts.pending.is_some() {
        return None;
    }
    for view in &s.views {
        let hwnd = view.window.hwnd().cast();
        let Some(r) = window::common::layout_bounds(hwnd) else {
            continue;
        };
        let scale = window::common::scale(hwnd);
        let panel = s.workspace.panel(view.id).unwrap();
        runtime.layouts.positions.insert(
            view.id,
            RectDip::from_bounds(
                r.left as f32,
                r.top as f32,
                (r.right - r.left) as f32,
                if view.model.borrow().has_transient_height() || panel.is_search() {
                    panel.rect().height * scale
                } else {
                    (r.bottom - r.top) as f32
                },
            ),
        );
    }
    for group in s.workspace.tab_groups() {
        if let Some(position) = runtime.layouts.positions.get(&group.active).copied() {
            for id in &group.members { runtime.layouts.positions.insert(*id, position); }
        }
    }
    runtime
        .layouts
        .positions
        .retain(|id, _| s.workspace.panel(*id).is_some());
    let layout: Vec<_> = runtime
        .layouts
        .positions
        .iter()
        .map(|(id, r)| (*id, *r))
        .collect();
    Some((key(&current), layout))
}

pub(super) fn record(s: &mut PaneApp, changes: LayoutChanges) -> Result<(), String> {
    if let Some((topology, layout)) = capture(s)
        && changes.needs_save(&topology, &layout)
    {
        s.store.save_monitor_layout(&topology, &layout).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(super) fn tick(state: &Rc<RefCell<PaneApp>>) -> Result<(), String> {
    {
        let mut s = state.borrow_mut();
        let Some(runtime) = &mut s.runtime else { return Ok(()); };
        if runtime.layouts.next_check.is_none_or(|due| due > Instant::now()) {
            return Ok(());
        }
        // Retry transient empty topology and wait for a stable display arrangement.
        runtime.layouts.next_check = Some(Instant::now() + TOPOLOGY_DELAY);
    }
    let current = luciddesk_window::enumerate_monitors();
    let changes = {
        let mut s = state.borrow_mut();
        let Some(runtime) = &mut s.runtime else {
            return Ok(());
        };
        if !runtime.layouts.stable_change(&current, Instant::now()) {
            if runtime.layouts.deadline().is_none() && let Some(session) = &s.session {
                session.layout_ready();
            }
            return Ok(());
        }
        let changes = initialize(&mut s, current)?;
        if let Some(session) = &s.session { session.layout_ready(); }
        changes
    };
    let ids: Vec<_> = state.borrow().views.iter().map(|v| v.id).collect();
    for id in ids {
        place(&state.borrow(), id);
    }
    record(&mut state.borrow_mut(), changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_display_detection_requires_a_new_stable_interval() {
        let bounds = luciddesk_window::PixelRect { x: 0, y: 0, width: 1920, height: 1080 };
        let primary = MonitorDescriptor {
            id: luciddesk_core::MonitorId::new("primary"),
            bounds, work_area: bounds, dpi: 96, primary: true,
        };
        let changed = [MonitorDescriptor { dpi: 144, ..primary.clone() }];
        let mut layouts = Layouts { monitors: vec![primary.clone()], ..Layouts::default() };
        let start = Instant::now();
        assert!(!layouts.stable_change(&changed, start));
        assert!(!layouts.stable_change(&[], start + TOPOLOGY_DELAY));
        let resumed = start + 2 * TOPOLOGY_DELAY;
        assert!(!layouts.stable_change(&changed, resumed));
        assert!(!layouts.stable_change(&changed, resumed + TOPOLOGY_DELAY / 2));
        assert!(layouts.stable_change(&changed, resumed + TOPOLOGY_DELAY));

        let partial = [primary.clone(), MonitorDescriptor { dpi: 0, ..primary.clone() }];
        assert!(!layouts.stable_change(&partial, resumed + 2 * TOPOLOGY_DELAY));
        assert!(layouts.pending.is_none());
        assert!(layouts.next_check.is_some());
        assert!(!layouts.stable_change(&[primary], resumed + 3 * TOPOLOGY_DELAY));
        assert!(layouts.pending.is_none() && layouts.next_check.is_none());
    }

    #[test]
    fn unusable_monitor_work_area_preserves_the_last_layout() {
        let mut app = super::super::tests::test_state();
        app.runtime = Some(runtime::State::new("unused.db".into()));
        let bounds = luciddesk_window::PixelRect { x: 0, y: 0, width: 1920, height: 1080 };
        let screen = MonitorDescriptor {
            id: luciddesk_core::MonitorId::new("primary"),
            bounds,
            work_area: bounds,
            dpi: 96,
            primary: true,
        };
        initialize(&mut app, vec![screen.clone()]).unwrap();
        let previous = app.runtime.as_ref().unwrap().layouts.positions.clone();
        let mut invalid = screen.clone();
        invalid.dpi = 0;
        assert!(!usable_topology(&[screen.clone(), invalid]));
        let mut invalid = screen.clone();
        invalid.work_area.x = i32::MAX;
        assert!(!usable_topology(&[invalid]));
        for (width, height) in [(0, 1080), (1920, 0), (-1, 1080)] {
            let mut invalid = screen.clone();
            invalid.work_area.width = width;
            invalid.work_area.height = height;
            initialize(&mut app, vec![invalid]).unwrap();
            let layouts = &app.runtime.as_ref().unwrap().layouts;
            assert_eq!(layouts.monitors.as_slice(), std::slice::from_ref(&screen));
            assert_eq!(layouts.positions, previous);
        }
    }

    #[test]
    fn minimized_move_end_keeps_workspace_geometry() {
        let _sta = crate::pane::test_support::apartment();
        for search in [false, true] {
            let mut app = super::super::tests::test_state();
            let id = PanelId::new(1);
            app.workspace.panel_mut(id).unwrap().set_search(search);
            app.store.save_workspace(&app.workspace).unwrap();
            let state = Rc::new(RefCell::new(app));
            create_view(&state, id).unwrap();
            let hwnd = state.borrow().views[0].window.hwnd().cast();
            let position = || state.borrow().workspace.panel(id).unwrap().rect();
            let original = position();
            unsafe { ShowWindow(hwnd, SW_SHOWMINNOACTIVE); }
            assert_ne!(unsafe { IsIconic(hwnd) }, 0);
            unsafe { SendMessageW(hwnd, WM_EXITSIZEMOVE, 0, 0); }
            let saved = state.borrow().store.load_workspace().unwrap();
            assert_eq!(saved.panel(id).unwrap().rect(), original, "search={search}");
            assert_eq!(position(), original, "search={search}");
        }
    }

    #[test]
    fn capture_ignores_minimized_pane_geometry() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = super::super::tests::test_state();
        app.runtime = Some(runtime::State::new("unused.db".into()));
        initialize(&mut app, luciddesk_window::enumerate_monitors()).unwrap();
        let state = Rc::new(RefCell::new(app));
        let id = PanelId::new(1);
        create_view(&state, id).unwrap();
        let hwnd = state.borrow().views[0].window.hwnd().cast();
        let position = || capture(&mut state.borrow_mut()).unwrap().1.into_iter()
            .find(|(panel, _)| *panel == id).unwrap().1;
        let original = position();
        unsafe { ShowWindow(hwnd, SW_SHOWMINNOACTIVE); }
        assert_ne!(unsafe { IsIconic(hwnd) }, 0);
        let captured = position();
        unsafe { ShowWindow(hwnd, SW_RESTORE); }
        assert_eq!(captured, original);
    }

    #[test]
    fn saving_another_pane_during_expansion_preserves_the_expanded_height_on_reload() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = super::super::tests::test_state();
        let a = PanelId::new(1);
        let b = PanelId::new(2);
        let panel = app.workspace.panel_mut(a).unwrap();
        panel.set_rect(RectDip::new(50.0, 50.0, 380.0, 310.0));
        panel.set_collapsed(true);
        app.runtime = Some(runtime::State::new("unused.db".into()));
        let screens = luciddesk_window::enumerate_monitors();
        initialize(&mut app, screens.clone()).unwrap();
        let expected = app.workspace.panel(a).unwrap().rect().height;
        app.store.save_workspace(&app.workspace).unwrap();
        let state = Rc::new(RefCell::new(app));
        create_view(&state, a).unwrap();
        handle(&state, a, Event::SetCollapsed(false)).unwrap();
        let hwnd = state.borrow().views[0].window.hwnd().cast();
        // Sample before the first frame and with a partially expanded HWND.
        for reveal in [0.0, 0.5] {
            if reveal > 0.0 {
                state.borrow().views[0].model.borrow_mut().reveal = reveal;
                let mut r = RECT::default();
                unsafe {
                    GetWindowRect(hwnd, &mut r);
                    assert_ne!(SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, r.right - r.left, 181,
                        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE), 0);
                }
            }
            handle(&state, b, Event::Geometry(RectDip::new(470.0, 50.0, 340.0, 210.0))).unwrap();
            let mut s = state.borrow_mut();
            s.workspace = s.store.load_workspace().unwrap();
            initialize(&mut s, screens.clone()).unwrap();
            let restored = s.workspace.panel(a).unwrap();
            assert!(!restored.collapsed());
            assert!((restored.rect().height - expected).abs() < 1.0);
        }
    }

    #[test]
    fn new_panels_share_default_bounds_and_cascade_only_at_occupied_origins() {
        let mut workspace = Workspace::new();
        let first = new_pane(&workspace, false);
        assert_eq!(first, RectDip::new(240.0, 240.0, 480.0, 360.0));
        workspace.add_panel(Panel::new(PanelId::new(1), "First", first)).unwrap();
        let second = new_pane(&workspace, false);
        assert_eq!(second, RectDip::new(216.0, 216.0, 480.0, 360.0));
        workspace.add_panel(Panel::new(PanelId::new(2), "Second", second)).unwrap();
        assert_eq!(new_pane(&workspace, false), RectDip::new(192.0, 192.0, 480.0, 360.0));
        assert_eq!(new_pane(&workspace, true), RectDip::new(192.0, 192.0, 360.0, 200.0));
        workspace.panel_mut(PanelId::new(1)).unwrap().set_rect(RectDip::new(300.0, 300.0, 480.0, 360.0));
        assert_eq!(new_pane(&workspace, false), first);
    }

    #[test]
    fn settled_layout_is_not_enumerated_until_invalidated() {
        let mut app = super::super::tests::test_state();
        app.runtime = Some(runtime::State::new(std::path::PathBuf::from("unused.json")));
        app.runtime.as_mut().unwrap().layouts.next_check = None;
        let state = Rc::new(RefCell::new(app));
        tick(&state).unwrap();
        assert!(state.borrow().runtime.as_ref().unwrap().layouts.pending.is_none());
        state.borrow_mut().runtime.as_mut().unwrap().layouts.invalidate();
        tick(&state).unwrap();
        let s = state.borrow();
        assert!(s.runtime.as_ref().unwrap().layouts.deadline().is_some());
    }

    #[test]
    fn startup_distinguishes_changed_geometry_from_a_missing_topology() {
        let mut app = super::super::tests::test_state();
        app.runtime = Some(runtime::State::new("unused.db".into()));
        let screen = luciddesk_window::PixelRect { x: 0, y: 0, width: 1920, height: 1080 };
        let monitors = vec![MonitorDescriptor {
            id: luciddesk_core::MonitorId::new("primary"),
            bounds: screen,
            work_area: screen,
            dpi: 96,
            primary: true,
        }];
        let id = PanelId::new(1);
        let bounds = RectDip::new(120.0, 90.0, 300.0, 200.0);
        for panel in [id, PanelId::new(2)] {
            app.workspace.panel_mut(panel).unwrap().set_rect(bounds);
        }
        app.store.save_workspace(&app.workspace).unwrap();

        let changes = initialize(&mut app, monitors.clone()).unwrap();
        assert!(!changes.workspace);
        assert!(changes.positions);
        let topology = key(&monitors);
        let initialized = [(id, bounds), (PanelId::new(2), bounds)];
        assert!(changes.needs_save(&topology, &initialized));

        let previous = RectDip::new(200.0, bounds.y, bounds.width, bounds.height);
        let saved = [(id, previous), (PanelId::new(2), bounds)];
        app.store.save_monitor_layout(&topology, &saved).unwrap();
        let changes = initialize(&mut app, monitors.clone()).unwrap();
        assert!(changes.workspace);
        assert!(!changes.positions);
        assert_eq!(app.workspace.panel(id).unwrap().rect(), previous);
        assert!(!changes.needs_save(&topology, &saved));
        assert!(changes.needs_save(&topology, &initialized));
        assert!(changes.needs_save(&topology, &saved[..1]));
        assert!(changes.needs_save("other topology", &saved));

        let changes = initialize(&mut app, monitors.clone()).unwrap();
        assert!(!changes.workspace);
        assert!(!changes.positions);

        let offscreen = RectDip::new(-300.0, bounds.y, bounds.width, bounds.height);
        app.store.save_monitor_layout(&topology, &[(id, offscreen), (PanelId::new(2), bounds)]).unwrap();
        let changes = initialize(&mut app, monitors).unwrap();
        let corrected = app.runtime.as_ref().unwrap().layouts.positions[&id];
        assert_eq!(corrected.x, 0.0);
        assert!(changes.needs_save(&topology, &[(id, corrected), (PanelId::new(2), bounds)]));
    }

    #[test]
    fn removed_monitor_moves_panes_into_work_area_without_minimum_width() {
        let monitor = MonitorDescriptor {
            id: luciddesk_core::MonitorId::new("primary"),
            bounds: luciddesk_window::PixelRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            work_area: luciddesk_window::PixelRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1040,
            },
            dpi: 96,
            primary: true,
        };
        let r = fit(RectDip::new(-1200.0, -900.0, 80.0, 300.0), &[monitor]);
        assert_eq!(r, RectDip::new(0.0, 0.0, 80.0, 300.0));
    }
}
