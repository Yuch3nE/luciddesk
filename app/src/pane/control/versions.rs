//! Keep independent observations so a search completion cannot invalidate a
//! settings-only edit. Workspace candidates always require the full context.
use super::{PaneApp, Workspace, transient};
use luciddesk_api::Context;
use luciddesk_window::MonitorDescriptor;

#[derive(Default)]
pub(super) struct Versions {
    workspace: Option<Workspace>,
    changes: u64,
    runtime: Option<transient::Fingerprint>,
    monitors: Option<Vec<MonitorDescriptor>>,
    state_version: u64,
    inventory_version: u64,
    topology: u64,
}

impl Versions {
    pub(super) fn observe(
        &mut self,
        instance: &str,
        state: &PaneApp,
        monitors: &[MonitorDescriptor],
    ) -> Context {
        let revision = state.store.change_count();
        let changed = self.workspace.as_ref() != Some(&state.workspace);
        let items_changed = changed
            && self
                .workspace
                .as_ref()
                .is_none_or(|w| w.desktop_items() != state.workspace.desktop_items());
        if changed || revision != self.changes {
            self.state_version += 1;
            self.changes = revision;
            if changed {
                self.workspace = Some(state.workspace.clone());
            }
        }
        let runtime = transient::fingerprint(state);
        if items_changed || self.runtime.as_ref() != Some(&runtime) {
            self.inventory_version += 1;
            self.runtime = Some(runtime);
        }
        if self.monitors.as_deref() != Some(monitors) {
            self.topology += 1;
            self.monitors = Some(monitors.to_vec());
        }
        Context {
            instance_id: instance.to_owned(),
            state_version: self.state_version.to_string(),
            inventory_version: self.inventory_version.to_string(),
            topology_token: self.topology.to_string(),
        }
    }

    #[cfg(test)]
    pub(super) fn is_unobserved(&self) -> bool {
        self.workspace.is_none() && self.runtime.is_none() && self.monitors.is_none()
    }
}
