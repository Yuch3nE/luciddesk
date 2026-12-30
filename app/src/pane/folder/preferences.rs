//! Folder view defaults and per-pane column preferences.
use crate::pane::{PaneApp, columns};
use luciddesk_core::PanelId;
use luciddesk_storage::WorkspaceStore;
pub(in crate::pane) use luciddesk_storage::FolderDefaults as Defaults;

fn save_visible_columns(store: &WorkspaceStore, id: PanelId, visible: u8) -> Result<(), String> {
    store
        .save_preference(
            &format!("panel_folder_visible_columns:{}", id.get()),
            &visible.to_string(),
        )
        .map_err(|error| error.to_string())
}

pub(in crate::pane) fn saved_columns(
    store: &WorkspaceStore,
    id: PanelId,
) -> Result<Option<[f32; 4]>, String> {
    Ok(store
        .preference(&format!("panel_folder_columns:{}", id.get()))
        .map_err(|error| error.to_string())?
        .and_then(|value| columns::decode(&value)))
}

pub(in crate::pane) fn column_selection(
    store: &WorkspaceStore, id: PanelId,
) -> Result<(u8, bool), String> {
    let local = store.preference(&format!("panel_folder_visible_columns:{}", id.get()))
        .map_err(|e| e.to_string())?
        .and_then(|value| value.parse::<u8>().ok());
    match local {
        Some(mask) => Ok(((mask & 15) | 1, false)),
        None => Ok((Defaults::load(store).map_err(|e| e.to_string())?.columns, true)),
    }
}

#[cfg(test)]
pub(in crate::pane) fn visible_columns(store: &WorkspaceStore, id: PanelId) -> Result<u8, String> {
    column_selection(store, id).map(|(mask, _)| mask)
}

pub(in crate::pane) fn toggle_column(
    state: &PaneApp,
    id: PanelId,
    column: u8,
) -> Result<(), String> {
    if !(1..=3).contains(&column) {
        return Ok(());
    }
    let Some(view) = state.views.iter().find(|view| view.id == id) else {
        return Ok(());
    };
    let visible = (view.model.borrow().folder_visible_columns ^ (1 << column)) | 1;
    save_visible_columns(&state.store, id, visible)?;
    let mut model = view.model.borrow_mut();
    model.folder_visible_columns = visible;
    model.folder_columns_inherited = false;
    if let Some(source) = state.folders.get(&id) {
        source.request_visible_types(&model);
    }
    drop(model);
    state.invalidate_panel_settings(id);
    unsafe {
        windows_sys::Win32::Graphics::Gdi::InvalidateRect(
            view.window.hwnd().cast(),
            std::ptr::null(),
            0,
        );
    }
    Ok(())
}

pub(in crate::pane) fn save_columns(
    state: &PaneApp,
    id: PanelId,
    widths: [f32; 4],
) -> Result<(), String> {
    if !columns::valid(widths) {
        return Ok(());
    }
    state
        .store
        .save_preference(
            &format!("panel_folder_columns:{}", id.get()),
            &widths.map(|value| format!("{value:.6}")).join(","),
        )
        .map_err(|error| error.to_string())
}
