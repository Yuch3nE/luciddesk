//! Icon arrangement and position conversions shared by global and per-panel settings.
use super::{fixed_grid, free_layout};
use luciddesk_core::{Panel, PanelId, Workspace};
use luciddesk_storage::WorkspaceStore;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Compact,
    Grid,
    Free,
}

impl Mode {
    pub fn load(store: &WorkspaceStore) -> Result<Self, String> {
        let value = store.preference("desktop_panel_layout").map_err(|e| e.to_string())?;
        match value.as_deref() {
            None | Some("compact") => Ok(Self::Compact),
            Some("grid") => Ok(Self::Grid),
            Some("free") => Ok(Self::Free),
            _ => Err("invalid desktop panel layout default".into()),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Grid => "grid",
            Self::Free => "free",
        }
    }

    pub fn current(panel: &Panel) -> Self {
        if panel.free_layout() { Self::Free }
        else if panel.fixed_grid() { Self::Grid }
        else { Self::Compact }
    }

    /// Convert existing positions the same way as the context menu. Merely
    /// changing the flags would reinterpret a compact row as one very wide grid.
    pub fn set(self, workspace: &mut Workspace, id: PanelId, follow_global: bool) -> Result<(), String> {
        let Some(panel) = workspace.panel(id).filter(|p| p.supports_tabs()) else {
            return Ok(());
        };
        if panel.fixed_grid() != (self != Self::Compact) {
            fixed_grid::toggle(workspace, id)?;
        }
        if workspace.panel(id).unwrap().free_layout() != (self == Self::Free) {
            free_layout::toggle(workspace, id)?;
        }
        // Picking the effective mode explicitly pins it without moving any icons.
        let panel = workspace.panel_mut(id).unwrap();
        let mut inheritance = panel.view_inheritance();
        inheritance.arrangement = follow_global;
        panel.set_view_inheritance(inheritance);
        Ok(())
    }

    pub fn apply(self, panel: &mut Panel) {
        if panel.supports_tabs() {
            panel.inherit_arrangement(self != Self::Compact, self == Self::Free);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use luciddesk_core::{PanelId, RectDip};

    #[test]
    fn every_mode_can_be_selected_pinned_and_inherited_independently() {
        let modes = [Mode::Compact, Mode::Grid, Mode::Free];
        let id = PanelId::new(1);
        for from in modes {
            for to in modes {
                let mut workspace = Workspace::new();
                let mut panel = Panel::new(id, "Layout", RectDip::default());
                from.apply(&mut panel);
                let original = panel.view_inheritance();
                workspace.add_panel(panel).unwrap();
                for follow in [false, true] {
                    to.set(&mut workspace, id, follow).unwrap();
                    let panel = workspace.panel(id).unwrap();
                    assert_eq!(Mode::current(panel), to);
                    assert_eq!(panel.view_inheritance().arrangement, follow);
                    assert_eq!(panel.view_inheritance().mode, original.mode);
                    assert_eq!(panel.view_inheritance().icon_size, original.icon_size);
                }
            }
        }
    }

    #[test]
    fn applying_defaults_to_new_panels_does_not_rewrite_unchanged_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.db");
        let store = WorkspaceStore::open(&path).unwrap();
        assert_eq!(Mode::load(&store).unwrap(), Mode::Compact);
        let existing = Panel::new(PanelId::new(1), "Existing", RectDip::new(0.0, 0.0, 300.0, 200.0));
        for mode in [Mode::Free, Mode::Grid, Mode::Compact] {
            store.save_preference("desktop_panel_layout", mode.name()).unwrap();
            let changes = store.change_count();
            store.save_preference("desktop_panel_layout", mode.name()).unwrap();
            assert_eq!(store.change_count(), changes);
            let reopened = WorkspaceStore::open(&path).unwrap();
            let loaded = Mode::load(&reopened).unwrap();
            assert_eq!(loaded, mode);
            let mut new = existing.clone();
            loaded.apply(&mut new);
            assert_eq!(new.fixed_grid(), mode != Mode::Compact);
            assert_eq!(new.free_layout(), mode == Mode::Free);
            assert!(!existing.fixed_grid());
            assert!(!existing.free_layout());
            new.set_folder(Some(dir.path().to_owned()));
            loaded.apply(&mut new);
            assert!(!new.fixed_grid());
            assert!(!new.free_layout());
        }
    }
}
