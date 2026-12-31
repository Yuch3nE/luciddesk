//! The request uses Shell parsing names, but only stable workspace identities
//! are persisted. Keep the correspondence until the matching membership ACK.
use super::{DesktopPlacement, HashMap, Inventory, Workspace, WorkspaceStore, runtime};

/// Called only for a matching membership ACK. A mapping error must not
/// invalidate the successful visibility update or trigger a retry loop.
pub(super) fn confirm(session: &mut super::Session, store: &WorkspaceStore, runtime: Option<&runtime::State>) {
    if let Some(reason) = session.hook.origin_warning() {
        luciddesk_diagnostics::emit!(
            luciddesk_diagnostics::Level::Warn,
            "pane.hybrid",
            "Desktop membership confirmed without persistent positions: {reason}"
        );
    }
    let Some((request, exchange)) = session.pending_origins.take() else { return; };
    if layout(runtime, &session.snapshot).as_ref() != Some(&request.layout) {
        // The reply crossed a display change. Request the stable layout again.
        session.published_layout = None;
    } else if let Some(points) = exchange.confirmed() {
        request.save(store, points);
    }
}

pub(super) struct Request {
    layout: String,
    keys: Vec<String>,
    pub points: Vec<Option<[i32; 2]>>,
}

pub(super) fn layout(runtime: Option<&runtime::State>, snapshot: &Inventory) -> Option<String> {
    let monitors = runtime?.layouts.desktop_key()?;
    Some(format!(
        "{monitors}|{}:{:?}:{}",
        snapshot.icon_size, snapshot.spacing, snapshot.dpi
    ))
}

impl Request {
    pub(super) fn prepare(
        store: &WorkspaceStore,
        workspace: &Workspace,
        layout: Option<String>,
        names: &[String],
    ) -> Option<Self> {
        if names.is_empty() {
            return None;
        }
        let layout = layout?;
        let saved = store.desktop_origins(&layout).inspect_err(warn).ok()?;
        let mut members = HashMap::new();
        for item in workspace.desktop_items() {
            if matches!(item.placement(), DesktopPlacement::Pane { .. }) {
                let id = item.identity();
                if members
                    .insert(id.activation_name().to_string_lossy(), id)
                    .is_some()
                {
                    return None;
                }
            }
        }
        let keys: Vec<_> = names
            .iter()
            .map(|name| Some(members.get(name.as_str())?.persistent_key()))
            .collect::<Option<_>>()?;
        let points = keys.iter().map(|key| saved.get(key).copied()).collect();
        Some(Self {
            layout,
            keys,
            points,
        })
    }

    fn save(self, store: &WorkspaceStore, points: Vec<Option<[i32; 2]>>) {
        let changes: Vec<_> = self
            .keys
            .into_iter()
            .zip(self.points)
            .zip(points)
            .filter_map(|((key, old), point)| {
                let point = point?;
                (old != Some(point)).then_some((key, point))
            })
            .collect();
        if let Err(error) = store.save_desktop_origins(&self.layout, &changes) {
            warn(&error);
        }
    }
}

fn warn(error: &luciddesk_storage::StoreError) {
    luciddesk_diagnostics::emit!(
        luciddesk_diagnostics::Level::Warn,
        "pane.hybrid",
        "Manual desktop positions unavailable: {}", crate::error_report::diagnostic(&error.to_string())
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::{PaneApp, PanelId, display_layout};
    use luciddesk_core::GridPosition;
    use luciddesk_window::{MonitorDescriptor, PixelRect};

    #[test]
    fn reconnect_uses_the_submitted_identities_and_matching_geometry_only() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workspace.db");
        let mut app = crate::pane::tests::test_state();
        app.store = WorkspaceStore::open(&path).unwrap();
        app.runtime = Some(runtime::State::new(path.clone()));
        for (i, item) in app.workspace.desktop_items_mut().iter_mut().enumerate() {
            if item.identity().activation_name() == "test:B" {
                item.set_placement(DesktopPlacement::default());
            } else {
                item.set_placement(DesktopPlacement::Pane {
                    pane_id: PanelId::new(1),
                    position: GridPosition::new(u32::try_from(i).unwrap(), 1),
                });
            }
        }
        let monitor = |x, dpi| {
            let bounds = PixelRect {
                x,
                y: 0,
                width: 1920,
                height: 1080,
            };
            MonitorDescriptor {
                id: luciddesk_core::MonitorId::new(format!("display-{x}")),
                primary: x == 0,
                bounds,
                work_area: bounds,
                dpi,
            }
        };
        let screens = vec![monitor(0, 96), monitor(-1920, 144)];
        display_layout::initialize(&mut app, screens.clone()).unwrap();
        app.store.save_workspace(&app.workspace).unwrap();
        let mut snapshot = Inventory {
            icon_size: 32,
            spacing: (80, 90),
            dpi: 96,
            items: vec![],
        };
        let read = |app: &PaneApp, snapshot: &Inventory, names: &[&str]| {
            let names: Vec<_> = names.iter().map(|s| (*s).to_owned()).collect();
            Request::prepare(
                &app.store,
                &app.workspace,
                layout(app.runtime.as_ref(), snapshot),
                &names,
            )
        };
        assert!(read(&app, &snapshot, &["test:B"]).is_none());
        let first = read(&app, &snapshot, &["test:C"]).unwrap();
        assert_eq!(first.points, [None]);
        first.save(&app.store, vec![Some([23, 75])]);
        let second = read(&app, &snapshot, &["test:C", "test:A"]).unwrap();
        assert_eq!(second.points, [Some([23, 75]), None]);
        second.save(&app.store, vec![None, Some([190, 75])]);
        drop(app);

        let mut app = crate::pane::tests::test_state();
        app.store = WorkspaceStore::open(&path).unwrap();
        app.workspace = app.store.load_workspace().unwrap();
        app.runtime = Some(runtime::State::new(path));
        display_layout::initialize(&mut app, screens.clone()).unwrap();
        let coordinates = |app: &PaneApp, snapshot: &Inventory| {
            read(app, snapshot, &["test:A", "test:C"]).unwrap().points
        };
        assert_eq!(
            coordinates(&app, &snapshot),
            [Some([190, 75]), Some([23, 75])]
        );
        snapshot.spacing.0 += 1;
        assert_eq!(coordinates(&app, &snapshot), [None, None]);
        read(&app, &snapshot, &["test:A"]).unwrap().save(&app.store, vec![Some([300, 80])]);
        snapshot.spacing.0 -= 1;
        display_layout::initialize(&mut app, vec![monitor(0, 96), monitor(-1920, 120)]).unwrap();
        assert_eq!(coordinates(&app, &snapshot), [None, None]);
        display_layout::initialize(&mut app, vec![monitor(0, 96)]).unwrap();
        assert_eq!(coordinates(&app, &snapshot), [None, None]);
        read(&app, &snapshot, &["test:C"]).unwrap().save(&app.store, vec![Some([450, 90])]);
        display_layout::initialize(&mut app, screens).unwrap();
        assert_eq!(coordinates(&app, &snapshot), [Some([190, 75]), Some([23, 75])]);
        snapshot.spacing.0 += 1;
        assert_eq!(coordinates(&app, &snapshot), [Some([300, 80]), None]);
        display_layout::initialize(&mut app, vec![monitor(0, 96)]).unwrap();
        snapshot.spacing.0 -= 1;
        assert_eq!(coordinates(&app, &snapshot), [None, Some([450, 90])]);
        app.runtime.as_mut().unwrap().layouts.invalidate();
        assert!(read(&app, &snapshot, &["test:A"]).is_none());
    }
}
