//! Owned Shell operation snapshots and deferred activation.
use super::*;

pub(in crate::pane) fn activate_with(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    index: usize,
    open: impl FnOnce(isize, &ShellIdentity) -> Result<(), String> + 'static,
) -> Result<(), String> {
    let target = {
        let s = state.borrow();
        s.views.iter().find(|view| view.id == id).and_then(|view| {
            view.model
                .borrow()
                .items
                .get(index)
                .map(|item| (view.window.hwnd() as isize, item.identity.clone()))
        })
    };
    if let Some((owner, identity)) = target {
        // Shell execution can pump messages for every pane. Run after both
        // the app borrows and the current window/event callbacks have returned.
        if !window::post_action(owner as _, move || {
            if unsafe { IsWindow(owner as _) } == 0 {
                return;
            }
            if let Err(error) = open(owner, &identity) {
                let path = identity.activation_name().to_string_lossy().into_owned();
                let detail = format!("Failed to open item: path={path:?} error={}", crate::error_report::diagnostic(&error));
                let message = crate::i18n::format("error-open-item", &[("path", path), ("error", error)]);
                crate::error_report::with_detail(owner, "shell.open", crate::i18n::text("error-operation-title"), &message, &detail);
            }
        }) {
            return Err(crate::i18n::text("ui-could-not-schedule-opening-the-item").into());
        }
    }
    Ok(())
}

pub(in crate::pane) fn activate_item_with(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    index: usize,
    open: impl FnOnce(isize, &ShellIdentity) -> Result<(), String> + 'static,
) -> Result<(), String> {
    let target = folder::entry_mode::navigation_target(&state.borrow(), id, index)?;
    if let Some(path) = target {
        folder::navigate(&mut state.borrow_mut(), id, folder::Navigation::Open(path))
    } else {
        activate_with(state, id, index, open)
    }
}

pub(super) fn drag_files(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    grabbed: ShellIdentity,
    offset: luciddesk_core::PointDip,
    image: Option<luciddesk_shell::FileDragImage>,
) -> Result<bool, String> {
    let target = {
        let s = state.borrow();
        s.views.iter().find(|v| v.id == id).map(|v| {
            let model = v.model.borrow();
            (
                v.window.hwnd() as isize,
                model.selected_identities(),
                model.folder.is_some(),
            )
        })
    };
    if let Some((owner, items, is_folder)) = target.filter(|(_, items, _)| !items.is_empty()) {
        let state = Rc::downgrade(state);
        window::post_action(owner as _, move || {
            let hwnd = windows::Win32::Foundation::HWND(owner as _);
            let result = if is_folder {
                luciddesk_shell::drag_file_items(hwnd, &items, image.as_ref())
            } else {
                let Some(state) = state.upgrade() else { return; };
                let desktop_view = state.borrow().session.as_ref().map(|session| session.view);
                luciddesk_shell::FileDrag::new(&items).and_then(|data| {
                    let drag = drag_drop::PaneDrag { source: id, grabbed, items, offset };
                    if let Some(point) = drag_drop::run_pane_drag(
                        &data, drag.clone(), hwnd, image.as_ref(), desktop_view,
                    )? {
                        let result = super::drop_from_ole(&mut state.borrow_mut(), None, &drag, point);
                        if let Err(error) = result {
                            crate::error_report::error_in(owner, "shell.drop", &error);
                        }
                    }
                    Ok(())
                })
            };
            if let Err(error) = result {
                crate::error_report::with_cause(
                    owner, "shell.drag", crate::i18n::text("error-operation-title"),
                    &crate::i18n::format("ui-file-operation-failed", &[("error", error.to_string())]),
                    &error,
                );
            }
        });
    }
    Ok(false)
}

pub(super) fn set_folder(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    path: std::path::PathBuf,
) -> Result<bool, String> {
    let mut s = state.borrow_mut();
    let old = s.workspace.clone();
    let panel = s
        .workspace
        .panel_mut(id)
        .ok_or(crate::i18n::text("ui-panel-closed"))?;
    if panel.folder().is_none() {
        return Err(crate::i18n::text("ui-this-is-not-a-folder-panel").into());
    }
    panel.set_folder(Some(path.clone()));
    let title = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned();
    panel.set_title(title.clone());
    if let Err(error) = save(&mut s) {
        s.workspace = old;
        return Err(error);
    }
    folder::ensure(&mut s, id)?;
    folder::navigate(&mut s, id, folder::Navigation::Home)?;
    if let Some(view) = s.views.iter().find(|v| v.id == id) {
        let mut model = view.model.borrow_mut();
        model.folder = Some(path);
        model.title = title;
        unsafe {
            InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
        }
        model.clear_selection();
        model.scroll = 0;
    }
    refresh_views(&mut s);
    drop(s);
    sync_window_title(state, id);
    Ok(false)
}

pub(super) fn open_folder(state: &Rc<RefCell<PaneApp>>, id: PanelId) -> Result<bool, String> {
    let target = {
        let s = state.borrow();
        s.folders.get(&id).map(|source| &source.path).map(|path| {
            (
                s.views
                    .iter()
                    .find(|v| v.id == id)
                    .map_or(0, |v| v.window.hwnd() as isize),
                ShellIdentity::from_path(path),
            )
        })
    };
    if let Some((owner, identity)) = target {
        window::defer_action(move || {
            if let Err(error) = open_shell_identity(owner, &identity) {
                crate::error_report::with_cause(
                    owner, "shell.open_folder", crate::i18n::text("error-operation-title"),
                    &crate::i18n::format("error-open-item", &[
                        ("path", identity.activation_name().to_string_lossy().into_owned()),
                        ("error", error.to_string()),
                    ]),
                    &error,
                );
            }
        });
    }
    Ok(false)
}

pub(super) fn preview_selection(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
) -> Result<bool, String> {
    let index = {
        let s = state.borrow();
        s.views.iter().find(|view| view.id == id).and_then(|view| {
            let model = view.model.borrow();
            if model.collapsed {
                return None;
            }
            model
                .selected
                .filter(|index| model.selection.contains(index))
                .or_else(|| model.selection.iter().next().copied())
        })
    };
    if let Some(index) = index {
        let weak = Rc::downgrade(state);
        activate_with(state, id, index, move |owner, identity| {
            let Some(state) = weak.upgrade() else {
                return Ok(());
            };
            if state
                .borrow()
                .workspace
                .panel(id)
                .is_some_and(|p| p.folder().is_some())
            {
                return peek::open_path(owner, identity);
            }
            peek::open_desktop(&state, owner, identity)
        })?;
    }
    Ok(false)
}

pub(super) fn file_command(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    command: luciddesk_shell::FileCommand,
) -> Result<bool, String> {
    let target = {
        let s = state.borrow();
        s.views.iter().find(|view| view.id == id).map(|view| {
            let model = view.model.borrow();
            let destination = (command == luciddesk_shell::FileCommand::Paste)
                .then(|| s.folders.get(&id).map(|source| source.path.clone()))
                .flatten();
            (view.window.hwnd(), model.selected_identities(), destination)
        })
    };
    if let Some((owner, identity, destination)) = target {
        if !window::post_action(owner.cast(), move || {
            if unsafe { IsWindow(owner.cast()) } == 0 {
                return;
            }
            let result = if let Some(path) = destination {
                luciddesk_shell::paste_into_folder(
                    windows::Win32::Foundation::HWND(owner.cast()),
                    &path,
                )
            } else {
                luciddesk_shell::invoke_file_commands(
                    windows::Win32::Foundation::HWND(owner.cast()),
                    &identity,
                    command,
                )
            };
            if let Err(error) = result {
                crate::error_report::with_cause(
                    owner as isize, "shell.file_command", crate::i18n::text("error-operation-title"),
                    &crate::i18n::format("ui-file-operation-failed", &[("error", error.to_string())]),
                    &error,
                );
            }
        }) {
            return Err(crate::i18n::text("ui-could-not-schedule-file-operation").into());
        }
    }
    Ok(false)
}

pub(super) fn activate_selection(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
) -> Result<bool, String> {
    let indices: Vec<_> = {
        let s = state.borrow();
        s.views
            .iter()
            .find(|view| view.id == id)
            .map(|view| view.model.borrow().selection.iter().copied().collect())
            .unwrap_or_default()
    };
    if indices.len() == 1 {
        return handle(state, id, Event::Activate(indices[0]));
    }
    for index in indices {
        activate_with(state, id, index, |owner, identity| {
            open_shell_identity(owner, identity).map_err(|error| error.to_string())
        })?;
    }
    Ok(false)
}
