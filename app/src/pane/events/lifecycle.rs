//! Panel creation, search activation and window teardown.
use super::*;

pub(super) fn enable_search_view(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    create: impl FnOnce(&Rc<RefCell<PaneApp>>, PanelId) -> Result<(), String>,
) -> Result<bool, String> {
    enable_search_view_with(state, id, create, |store| everything_settings::set_enabled(store, true))
}

fn enable_search_view_with(
    state: &Rc<RefCell<PaneApp>>,
    id: PanelId,
    create: impl FnOnce(&Rc<RefCell<PaneApp>>, PanelId) -> Result<(), String>,
    persist: impl FnOnce(&WorkspaceStore) -> Result<(), String>,
) -> Result<bool, String> {
    if !state.borrow().views.iter().any(|v| v.id == id) {
        if let Err(error) = create(state, id) {
            everything_settings::set_enabled(&state.borrow().store, false)?;
            return Err(error);
        }
    }
    // Release PaneApp before the failure path removes and destroys the view.
    let saved = persist(&state.borrow().store);
    if let Err(error) = saved {
        let view = {
            let mut s = state.borrow_mut();
            s.views.iter().position(|v| v.id == id).map(|at| s.views.remove(at))
        };
        drop(view);
        return Err(error);
    }
    Ok(false)
}

#[cfg(test)]
mod search_lifecycle_tests {
    use super::*;
    #[test]
    fn search_requires_running_everything_ipc() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));

        let offline = everything_settings::everything_running_for_test(false);
        let unavailable = handle(&state, PanelId::new(0), Event::EnableSearch).unwrap_err();
        assert_eq!(unavailable, crate::i18n::text("ui-start-everything-enable-ipc-then-refresh"));
        assert!(!everything_settings::configured_enabled(&state.borrow().store).unwrap());
        assert!(state.borrow().views.is_empty());
        drop(offline);

        let _online = everything_settings::everything_running_for_test(true);
        handle(&state, PanelId::new(0), Event::EnableSearch).unwrap();
        assert!(everything_settings::configured_enabled(&state.borrow().store).unwrap());
        assert_eq!(state.borrow().views.len(), 1);
    }

    #[test]
    fn failed_enable_save_releases_state_before_removing_window() {
        let _apartment = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        let result =
            enable_search_view_with(&state, id, create_view, |_| Err("injected persistence failure".into()));
        assert_eq!(result.unwrap_err(), "injected persistence failure");
        assert!(state.borrow().views.is_empty());
        assert!(state.try_borrow_mut().is_ok());
        assert!(!everything_settings::configured_enabled(&state.borrow().store).unwrap());
    }
    #[test]
    fn toggle_search_can_disable_the_preference_without_a_window() {
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        everything_settings::set_enabled(&state.borrow().store, true).unwrap();
        assert!(state.borrow().views.is_empty());
        toggle_search(&state, PanelId::new(0)).unwrap();
        assert!(!everything_settings::configured_enabled(&state.borrow().store).unwrap());
        assert!(state.borrow().views.is_empty());
    }

    #[test]
    fn failed_search_window_can_be_enabled_again() {
        let _apartment = crate::pane::test_support::apartment();
        let _everything = everything_settings::everything_available_for_test();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        state.borrow_mut().workspace.set_appearance(
            luciddesk_core::PanelTheme::Dark,
            luciddesk_core::Backdrop::Translucent { opacity: 1.0 },
        );
        handle(&state, PanelId::new(0), Event::EnableSearch).unwrap();
        let id = state.borrow().views[0].id;
        handle(&state, id, Event::ClosePane).unwrap();
        let failed = enable_search_view(&state, id, |_, _| Err("injected window creation failure".into()));
        assert!(failed.is_err());
        assert!(state.borrow().views.is_empty());
        assert!(!everything_settings::configured_enabled(&state.borrow().store).unwrap());
        handle(&state, id, Event::EnableSearch).unwrap();
        assert_eq!(state.borrow().views[0].id, id);
        assert!(everything_settings::configured_enabled(&state.borrow().store).unwrap());
    }
}

pub(super) fn close(state: &Rc<RefCell<PaneApp>>, id: PanelId) -> Result<bool, String> {
    let mut s = state.borrow_mut();
    if s.workspace.panel(id).is_none() {
        return Ok(false);
    }
    let old = s.workspace.clone();
    let search = s.workspace.panel(id).is_some_and(Panel::is_search);
    let members = old.tab_members(&id);
    let result = if search {
        everything_settings::set_enabled(&s.store, false)
    } else {
        for member in members {
            remove_panel(&mut s.workspace, *member);
        }
        save(&mut s)
    };
    if let Err(error) = result {
        s.workspace = old;
        hybrid::sync(&mut s)?;
        return Err(error);
    }
    hybrid::record_released_items(&mut s, &old);
    for member in members {
        s.folders.remove(member);
        s.tab_models.remove(member);
    }
    folder::release_unused(&s);
    let view = s.views.iter().position(|view| view.id == id).map(|at| s.views.remove(at));
    if let Some(view) = &view {
        let hwnd = view.window.hwnd().cast();
        window::prepare_close(hwnd);
        hybrid::unregister_drop(&mut s, hwnd);
    }
    refresh_views(&mut s);
    drop(s);
    drop(view);
    return Ok(false);
}
pub(super) fn toggle_search(state: &Rc<RefCell<PaneApp>>, id: PanelId) -> Result<bool, String> {
    let ids: Vec<_> = state.borrow().workspace.panels().iter().filter(|p| p.is_search()).map(Panel::id).collect();
    let configured = everything_settings::configured_enabled(&state.borrow().store)?;
    if !configured {
        return handle(state, id, Event::EnableSearch);
    }
    if !state.borrow().views.iter().any(|view| ids.contains(&view.id)) {
        everything_settings::set_enabled(&state.borrow().store, false)?;
        return Ok(false);
    }
    for id in ids {
        handle(state, id, Event::ClosePane)?;
    }
    return Ok(false);
}
pub(super) fn create(state: &Rc<RefCell<PaneApp>>, event: Event) -> Result<bool, String> {
    let search = matches!(event, Event::EnableSearch);
    if search && !everything_settings::running() {
        return Err(crate::i18n::text("ui-start-everything-enable-ipc-then-refresh").into());
    }
    if search {
        let existing = state.borrow().workspace.panels().iter().find(|p| p.is_search()).map(Panel::id);
        if let Some(existing) = existing {
            return enable_search_view(state, existing, create_view);
        }
    }
    let path = if let Event::MapFolder(path) = &event { Some(path.clone()) } else { None };
    let panel = {
        let s = state.borrow();
        let next = next_panel_id(&s)?;
        let mut panel = Panel::new(
            next,
            path.as_ref()
                .map(|p| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned())
                .unwrap_or_else(|| crate::i18n::text("ui-new-panel-title").into()),
            display_layout::new_pane(&s.workspace, search),
        );
        panel.set_folder(path.clone());
        if path.is_some() {
            let defaults = folder::Defaults::load(&s.store).map_err(|e| e.to_string())?;
            panel.inherit_view(defaults.list, s.workspace.icon_defaults().icon_only);
        }
        if search {
            panel.set_search(true);
            panel.set_title(crate::i18n::text("ui-everything-search").to_string());
        }
        if panel.supports_tabs() {
            layout_defaults::Mode::load(&s.store)?.apply(&mut panel);
        }
        panel
    };
    if !search {
        create_new_view(state, panel, prepare_view, save)?;
        return Ok(false);
    }

    // Search deliberately keeps a saved configuration for a later IPC retry.
    let next = panel.id();
    {
        let mut s = state.borrow_mut();
        let old = s.workspace.clone();
        s.workspace.add_panel(panel).map_err(|e| e.to_string())?;
        if let Err(error) = save(&mut s) {
            s.workspace = old;
            return Err(error);
        }
    }
    everything_settings::set_enabled(&state.borrow().store, false)?;
    enable_search_view(state, next, create_view)
}

fn create_new_view(
    state: &Rc<RefCell<PaneApp>>,
    panel: Panel,
    prepare: impl FnOnce(&Rc<RefCell<PaneApp>>, PanelId) -> Result<PreparedView, String>,
    persist: impl FnOnce(&mut PaneApp) -> Result<(), String>,
) -> Result<(), String> {
    let id = panel.id();
    let previous = {
        let mut s = state.borrow_mut();
        let previous = s.workspace.clone();
        s.workspace.add_panel(panel).map_err(|e| e.to_string())?;
        previous
    };
    // The native window and OLE registration stay local until the save succeeds.
    let result = prepare(state, id).and_then(|view| {
        persist(&mut state.borrow_mut())?;
        Ok(view)
    });
    match result {
        Ok(view) => {
            view.publish(state);
            Ok(())
        }
        Err(error) => {
            let source = {
                let mut s = state.borrow_mut();
                s.workspace = previous;
                s.folders.remove(&id)
            };
            if source.is_some() {
                drop(source);
                folder::release_unused(&state.borrow());
            }
            Err(error)
        }
    }
}

#[cfg(test)]
mod creation_tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, IsWindowVisible};

    #[test]
    fn failed_native_creation_leaves_no_new_panel_or_save() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        app.store.save_workspace(&app.workspace).unwrap();
        let original = app.workspace.clone();
        let revision = app.store.change_count();
        let id = next_panel_id(&app).unwrap();
        let state = Rc::new(RefCell::new(app));
        let panel = Panel::new(id, "New", RectDip::default());
        let result = create_new_view(
            &state,
            panel,
            |s, id| {
                assert!(s.borrow().workspace.panel(id).is_some());
                Err("initialization failed".into())
            },
            |_| panic!("cannot persist before the native window is ready"),
        );
        assert_eq!(result.unwrap_err(), "initialization failed");
        {
            let app = state.borrow();
            assert_eq!(app.workspace, original);
            assert_eq!(app.store.change_count(), revision);
            assert_eq!(app.store.load_workspace().unwrap().panels(), original.panels());
            assert!(app.views.is_empty() && app.drops.is_empty());
        }
        handle(&state, PanelId::new(1), Event::New).unwrap();
        let app = state.borrow();
        assert_eq!(app.views.len(), 1);
        assert_eq!(app.views[0].id, id);
        assert_eq!(app.store.load_workspace().unwrap().panels().len(), original.panels().len() + 1);
    }

    #[test]
    fn failed_save_drops_hidden_folder_window_and_its_registration() {
        let _sta = crate::pane::test_support::apartment();
        let root = tempfile::tempdir().unwrap();
        let mut app = crate::pane::tests::test_state();
        app.store.save_workspace(&app.workspace).unwrap();
        let original = app.workspace.clone();
        let id = next_panel_id(&app).unwrap();
        let mut panel = Panel::new(id, "Folder", RectDip::default());
        panel.set_folder(Some(root.path().to_owned()));
        let state = Rc::new(RefCell::new(app));
        let native = std::cell::Cell::new(std::ptr::null_mut());
        let result = create_new_view(
            &state,
            panel,
            |s, id| {
                let view = prepare_view(s, id)?;
                assert!(view.registration.is_some());
                native.set(view.view.window.hwnd().cast());
                Ok(view)
            },
            |s| {
                assert!(s.folders.contains_key(&id));
                assert!(s.views.is_empty() && s.drops.is_empty());
                assert_ne!(unsafe { IsWindow(native.get()) }, 0);
                assert_eq!(unsafe { IsWindowVisible(native.get()) }, 0);
                Err("save failed".into())
            },
        );
        assert_eq!(result.unwrap_err(), "save failed");
        assert_eq!(unsafe { IsWindow(native.get()) }, 0);
        let app = state.borrow();
        assert_eq!(app.workspace, original);
        assert!(app.views.is_empty() && app.drops.is_empty() && app.folders.is_empty());
        assert_eq!(app.store.load_workspace().unwrap().panels(), original.panels());
    }
}
