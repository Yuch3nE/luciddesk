//! Folder activation policy. Per-panel choices override the global default.
use super::*;

const KEY: &str = "folder_entry_mode";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::pane) enum EntryMode {
    #[default]
    Inline,
    Explorer,
}

impl EntryMode {
    // Both settings windows and folder activation use the same workspace snapshot.
    // Painting or hovering a dropdown never needs a read per frame.
    pub(in crate::pane) fn current(state: &PaneApp) -> Result<Self, String> {
        let revision = state.store.change_count();
        if let Some((saved, mode)) = state.folder_entry_mode.get() && saved == revision {
            return Ok(mode);
        }
        let mode = Self::load(&state.store)?;
        state.folder_entry_mode.set(Some((revision, mode)));
        Ok(mode)
    }

    pub(in crate::pane) fn for_panel(state: &PaneApp, panel: &Panel) -> Result<Self, String> {
        match panel.display_overrides().open_subfolders_in_explorer {
            Some(true) => Ok(Self::Explorer),
            Some(false) => Ok(Self::Inline),
            None => Self::current(state),
        }
    }

    pub(in crate::pane) fn load(store: &WorkspaceStore) -> Result<Self, String> {
        let value = store.preference(KEY).map_err(|error| error.to_string())?;
        Ok(match value.as_deref() {
            Some("explorer") => Self::Explorer,
            _ => Self::Inline,
        })
    }

    pub(in crate::pane) fn save(self, store: &WorkspaceStore) -> Result<(), String> {
        store
            .save_preference(
                KEY,
                match self {
                    Self::Inline => "inline",
                    Self::Explorer => "explorer",
                },
            )
            .map_err(|error| error.to_string())
    }
}

pub(in crate::pane) fn navigation_target(
    state: &PaneApp,
    id: PanelId,
    index: usize,
) -> Result<Option<PathBuf>, String> {
    let Some(view) = state.views.iter().find(|view| view.id == id) else {
        return Ok(None);
    };
    let model = view.model.borrow();
    if model.folder.is_none() {
        return Ok(None);
    }
    let target = model
        .items
        .get(index)
        .filter(|item| item.details.folder)
        .and_then(|item| item.identity.file_system_path());
    if let Some(path) = target
        && let Some(panel) = state.workspace.panel(id)
        && EntryMode::for_panel(state, panel)? == EntryMode::Inline
    {
        return Ok(Some(path.to_path_buf()));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_defaults_to_inline_and_survives_reopen() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workspace.db");
        {
            let store = WorkspaceStore::open(&path).unwrap();
            assert_eq!(EntryMode::load(&store).unwrap(), EntryMode::Inline);
            EntryMode::Explorer.save(&store).unwrap();
        }
        let store = WorkspaceStore::open(&path).unwrap();
        assert_eq!(EntryMode::load(&store).unwrap(), EntryMode::Explorer);
        EntryMode::Inline.save(&store).unwrap();
        assert_eq!(EntryMode::load(&store).unwrap(), EntryMode::Inline);
        store.save_preference(KEY, "unknown").unwrap();
        assert_eq!(EntryMode::load(&store).unwrap(), EntryMode::Inline);
    }
}
