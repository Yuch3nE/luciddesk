//! Apply loaded settings without rebuilding ordinary/folder windows or resetting interactions.
mod metadata;
use super::*;
use crate::pane::search::everything_settings;
use luciddesk_storage::SettingValue;
use std::collections::BTreeMap;

pub(super) fn values(
    settings: BTreeMap<String, SettingValue>,
) -> serde_json::Map<String, serde_json::Value> {
    settings
        .into_iter()
        .map(|(key, value)| {
            (
                key,
                match value {
                    SettingValue::Boolean(v) => v.into(),
                    SettingValue::Number(v) => v.into(),
                    SettingValue::Text(v) => v.into(),
                },
            )
        })
        .collect()
}

// A plan uses one persistence domain so its commit remains atomic.
pub(super) fn preview(store: &WorkspaceStore, updates: &BTreeMap<String, SettingValue>) -> Result<(BTreeMap<String, SettingValue>, BTreeMap<String, SettingValue>), String> {
    if updates.keys().any(|key| metadata::contains(key)) {
        let before = metadata::read(store)?;
        let after = metadata::patch(&before, updates)?;
        Ok((before, after))
    } else {
        let before = store.settings().map_err(|e| e.to_string())?;
        let after = store.preview_settings(updates).map_err(|e| e.to_string())?;
        validate_classification_updates(&before, updates)?;
        Ok((before, after))
    }
}
pub(super) fn save(store: &WorkspaceStore, updates: &BTreeMap<String, SettingValue>) -> Result<(), String> {
    if updates.keys().any(|key| metadata::contains(key)) {
        let before = metadata::read(store)?;
        let after = metadata::patch(&before, updates)?;
        let entries = metadata::encode_changes(&before, &after);
        store.save_metadata_preferences(&entries.iter().map(|(k,v)| (k.as_str(),v.as_str())).collect::<Vec<_>>()).map_err(|e|e.to_string())
    } else {
        if updates.contains_key(hybrid::CLASSIFICATION_KEY) {
            validate_classification_updates(&store.settings().map_err(|e| e.to_string())?, updates)?;
        }
        store.save_settings(updates).map_err(|e| e.to_string())
    }
}

fn validate_classification_updates(
    before: &BTreeMap<String, SettingValue>,
    updates: &BTreeMap<String, SettingValue>,
) -> Result<(), String> {
    let key = hybrid::CLASSIFICATION_KEY;
    let Some(updated) = updates.get(key) else { return Ok(()); };
    let SettingValue::Text(updated) = updated else {
        return Err(format!("invalid setting type: {key}"));
    };
    let mut legacy = match before.get(key) {
        Some(SettingValue::Text(previous)) => serde_json::from_str::<luciddesk_core::Classification>(previous)
            .map_err(|error| error.to_string())?.rules,
        Some(_) => return Err(format!("invalid setting type: {key}")),
        None => Vec::new(),
    };
    let updated: luciddesk_core::Classification = serde_json::from_str(updated).map_err(|e| e.to_string())?;
    for rule in &updated.rules {
        if let Err(error) = rule.validate_extensions() {
            // Existing invalid lists may remain while the user repairs other rules.
            let index = legacy.iter().position(|old| old.extensions == rule.extensions)
                .ok_or_else(|| error.to_string())?;
            legacy.swap_remove(index);
        }
    }
    Ok(())
}
pub(super) fn workspace_values(store: &WorkspaceStore) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    metadata::read(store).map(values)
}

pub(super) fn runtime(state: &PaneApp) -> serde_json::Value {
    let immersive = interface_flags::immersive_menu();
    json!({
        "font_family":fonts::family(),
        "title_emoji_color":interface_flags::TITLE_EMOJI.get(),
        "shortcut_arrows":interface_flags::SHORTCUT_ARROWS.get(),
        "desktop_double_click_hide":desktop_toggle::enabled(&state.store),
        "desktop_hidden":desktop_toggle::hidden(),
        "compact_menu":interface_flags::COMPACT_MENU.get(),
        "menu_appearance":metadata::menu_name(immersive),
        "menu_follows_strength":immersive,
        "header_divider":interface_flags::HEADER_DIVIDER.get(),
        "tab_left_aligned":interface_flags::TAB_LEFT_ALIGNED.get(),
        "tab_style":interface_flags::tab_style().name(),
        "tab_underline_accent":interface_flags::TAB_UNDERLINE_ACCENT.get(),
        "icon_only":interface_flags::ICON_ONLY.get(),
        "icon_size":interface_flags::icon_size().name(),
        "panel_shadow":interface_flags::PANEL_SHADOW.get(),
        "system_corners":interface_flags::system_corners().name(),
        "snap_gap":snap::gap(),
        "diagnostics_level":format!("{:?}", luciddesk_diagnostics::level()).to_ascii_lowercase(),
        "search_visible":state.views.iter().any(|v| state.workspace.panel(v.id).is_some_and(Panel::is_search)),
        "preview_enabled":peek::settings().enabled,
        "show_panels_shortcut_status":show_hotkey::status(),
        "grid_scale":state.workspace.pane_options().grid_scale,
        "corner_radius":state.workspace.pane_options().corner_radius,
    })
}

pub(super) fn present(state: &Rc<RefCell<PaneApp>>) -> Result<(), String> {
    let (language_changed, graphics_changed, search_enabled, preview_enabled) = {
        let mut s = state.borrow_mut();
        // Read persisted inheritance flags; copy only settings, never replace live inventory/layout.
        let loaded = s.store.load_workspace().map_err(|e| e.to_string())?;
        let options = loaded.pane_options();
        s.workspace.set_pane_options(options);
        s.workspace.set_icon_defaults(loaded.icon_defaults());
        let folders = folder::Defaults::load(&s.store).map_err(|e| e.to_string())?;
        s.workspace.apply_folder_view_default(folders.list);
        events::view_defaults::sync(&s, Some(folders));
        if let Some((theme, backdrop)) = loaded.appearance() {
            s.workspace.set_appearance_and_panel_theme(theme, backdrop, loaded.panel_theme_override());
            theme::set_message_appearance(theme, backdrop);
        }
        let ids: Vec<_> = s.workspace.panels().iter().map(Panel::id).collect();
        for id in ids {
            if let Some(saved) = loaded.panel(id) {
                let panel = s.workspace.panel_mut(id).unwrap();
                panel.copy_appearance_from(saved);
            }
        }
        load_log_level(&s.store)?;
        peek::load(&s.store)?;
        let language_changed = crate::i18n::initialize(&s.store)?;
        fonts::load(&s.store)?;
        interface_flags::load(&s.store)?;
        crate::pane::shortcut::sync(&s);
        let graphics_changed = native_graphics::load(&s.store)?;
        if graphics_changed {
            s.invalidate_organizer();
        }
        for view in &s.views {
            {
                let mut model = view.model.borrow_mut();
                tabs::sync_panel_with_scroll(
                    &s.workspace, model.active_tab, &mut model, model::GridScroll::ResetBoth,
                );
            }
            window::common::invalidate(view.window.hwnd().cast());
        }
        if let Some(settings) = &s.settings {
            crate::pane::settings::refresh_snapshot(settings.hwnd().cast());
        }
        if let Some((_, settings)) = &s.panel_settings {
            window::common::invalidate(settings.hwnd().cast());
        }
        let configured = s.store.settings().map_err(|e| e.to_string())?;
        (
            language_changed,
            graphics_changed,
            configured["search.enabled"] == SettingValue::Boolean(true),
            configured["preview.enabled"] == SettingValue::Boolean(true),
        )
    };
    if language_changed {
        unsafe extern "system" fn notify(
            hwnd: windows_sys::Win32::Foundation::HWND,
            _: isize,
        ) -> i32 {
            unsafe {
                PostMessageW(hwnd, crate::i18n::CHANGED, 0, 0);
                windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            1
        }
        unsafe {
            EnumThreadWindows(
                windows_sys::Win32::System::Threading::GetCurrentThreadId(),
                Some(notify),
                0,
            );
        }
    }
    let search_views: Vec<_> = {
        let s = state.borrow();
        s.views
            .iter()
            .filter(|v| s.workspace.panel(v.id).is_some_and(Panel::is_search))
            .map(|v| v.id)
            .collect()
    };
    let mut errors = Vec::new();
    if graphics_changed && let Err(error) = monitor::process::configure(state) {
        errors.push(error);
    }
    if search_enabled {
        if !everything_settings::running() {
            errors.push(crate::i18n::text("ui-start-everything-enable-ipc-then-refresh").into());
        } else if search_views.is_empty() {
            if let Err(error) = events::handle(state, PanelId::new(0), Event::EnableSearch) {
                errors.push(error);
            }
        }
    } else {
        for id in search_views {
            if let Err(error) = events::handle(state, id, Event::ClosePane) {
                errors.push(error);
            }
        }
    }
    if preview_enabled {
        let provider = peek::settings().provider;
        let availability = peek::provider_availability(provider);
        if availability != peek::Availability::Ready {
            errors.push(availability.message(provider).into());
        }
    }
    let wake = state.borrow().wake.clone();
    if !wake.refresh_hotkeys() {
        errors.push(
            "Global shortcut registration is unavailable; inspect settings runtime status"
                .to_owned(),
        );
    }
    wake.notify();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification_updates_validate_extensions_without_previous_settings() {
        let before = BTreeMap::new();
        let key = hybrid::CLASSIFICATION_KEY;
        let invalid = BTreeMap::from([(
            key.into(),
            SettingValue::Text(r#"{"rules":[{"target_panel":1,"extensions":["*.pdf"]}]}"#.into()),
        )]);
        assert!(validate_classification_updates(&before, &invalid).is_err());

        let valid = BTreeMap::from([(
            key.into(),
            SettingValue::Text(r#"{"rules":[{"target_panel":1,"extensions":["pdf"]}]}"#.into()),
        )]);
        assert!(validate_classification_updates(&before, &valid).is_ok());
        assert!(validate_classification_updates(&before, &BTreeMap::new()).is_ok());
    }

    #[test]
    fn cli_can_repair_legacy_extensions_but_cannot_add_new_invalid_rules() {
        let dir = tempfile::tempdir().unwrap();
        let store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
        let settings = |rules: &str| BTreeMap::from([(hybrid::CLASSIFICATION_KEY.into(), SettingValue::Text(rules.into()))]);
        let legacy = settings(r#"{"rules":[{"target_panel":1,"extensions":["pdf\tdocx"]}]}"#);
        store.save_settings(&legacy).unwrap();
        let invalid = settings(r#"{"rules":[{"target_panel":1,"extensions":["pdf\tdocx"]},{"target_panel":1,"extensions":["bad:name"]}]}"#);
        assert!(preview(&store, &invalid).is_err());
        assert!(save(&store, &invalid).is_err());
        assert_eq!(store.settings().unwrap()[hybrid::CLASSIFICATION_KEY], legacy[hybrid::CLASSIFICATION_KEY]);
        let repaired = settings(r#"{"rules":[{"target_panel":1,"extensions":["pdf","docx"]}]}"#);
        assert!(preview(&store, &repaired).is_ok());
        save(&store, &repaired).unwrap();
        assert_eq!(store.settings().unwrap()[hybrid::CLASSIFICATION_KEY], repaired[hybrid::CLASSIFICATION_KEY]);
    }

    #[test]
    fn missing_preview_provider_reports_presentation_error_without_clearing_the_preference() {
        let _sta = crate::pane::test_support::apartment();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.db");
        let mut app = super::super::super::tests::test_state();
        app.store = WorkspaceStore::open(&path).unwrap();
        app.store.save_workspace(&app.workspace).unwrap();
        app.runtime = Some(crate::pane::runtime::State::new(path));
        let state = Rc::new(RefCell::new(app));
        let _runtime = crate::pane::runtime::supervisor(&state).unwrap();
        let _offline = peek::provider_availability_for_test(peek::Availability::NotRunning);
        for provider in [peek::Provider::Peek, peek::Provider::QuickLook] {
            let value = peek::Settings {
                enabled: true,
                provider,
                ..Default::default()
            };
            peek::save(&state.borrow().store, value).unwrap();
            let error = present(&state).unwrap_err();
            assert_eq!(error, provider.start_hint());
            assert_eq!(state.borrow().store.settings().unwrap()["preview.enabled"], SettingValue::Boolean(true));
            assert_eq!(peek::settings(), value);
        }
    }

    #[test]
    fn settings_refresh_keeps_windows_and_transient_collapse_without_extra_writes() {
        use luciddesk_core::{Backdrop, PanelTheme};
        let _sta = crate::pane::test_support::apartment();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.db");
        let mut app = super::super::super::tests::test_state();
        app.store = WorkspaceStore::open(&path).unwrap();
        app.workspace.set_appearance(PanelTheme::System, Backdrop::Mica);
        app.workspace.panel_mut(PanelId::new(1)).unwrap().set_theme(PanelTheme::System);
        app.workspace
            .panel_mut(PanelId::new(1))
            .unwrap()
            .set_auto_hide(true);
        app.store.save_workspace(&app.workspace).unwrap();
        app.runtime = Some(crate::pane::runtime::State::new(path));
        let state = Rc::new(RefCell::new(app));
        let _runtime = crate::pane::runtime::supervisor(&state).unwrap();
        create_view(&state, PanelId::new(1)).unwrap();
        let hwnd = state.borrow().views[0].window.hwnd();
        state.borrow().views[0].model.borrow_mut().collapsed = true;
        state
            .borrow()
            .store
            .save_settings(&BTreeMap::from([
                (
                    "panel_defaults.grid_scale".into(),
                    SettingValue::Number(125.0),
                ),
                (
                    "panel_defaults.corner_radius".into(),
                    SettingValue::Number(10.0),
                ),
            ]))
            .unwrap();
        let revision = state.borrow().store.change_count();
        present(&state).unwrap();
        {
            let s = state.borrow();
            assert_eq!(s.store.change_count(), revision);
            assert_eq!(s.views[0].window.hwnd(), hwnd);
            let model = s.views[0].model.borrow();
            assert!(model.collapsed);
            assert_eq!(model.options.grid_scale, 125.0);
            assert_eq!(s.workspace.pane_options().corner_radius, 10.0);
        }
        present(&state).unwrap();
        assert_eq!(state.borrow().store.change_count(), revision);
        {
            let s = state.borrow();
            let panel = s.workspace.panel(PanelId::new(1)).unwrap();
            assert!(!panel.inherits_theme() && panel.inherits_backdrop());
            let other = s.workspace.panel(PanelId::new(2)).unwrap();
            assert!(other.inherits_theme() && other.inherits_backdrop());
        }
        for view in &state.borrow().views {
            window::prepare_close(view.window.hwnd().cast());
        }
    }
}
