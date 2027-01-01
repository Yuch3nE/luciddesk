//! Per-panel settings and overrides.
use super::*;

pub(super) enum Change {
    Options(PanelOption),
    TabStyle(Option<PanelTabStyle>),
    TabLeftAligned(Option<bool>),
    AutoHideHover(Option<bool>),
    ShowBackground(bool),
    Theme(luciddesk_core::PanelTheme),
    Material(luciddesk_core::Backdrop),
    InheritTheme,
    InheritMaterial,
    InheritView,
    InheritIconSize,
    Arrangement(Option<layout_defaults::Mode>),
    InheritColumns,
    Reset,
}

pub(super) fn apply(
    state: &Rc<RefCell<PaneApp>>,
    target: PanelId,
    change: Change,
) -> Result<bool, String> {
    let restore = matches!(change, Change::AutoHideHover(_) | Change::Reset);
    let reset = matches!(change, Change::Reset);
    let sync_view = matches!(change, Change::Reset | Change::InheritView | Change::InheritIconSize | Change::InheritColumns);
    let shared_group = matches!(
        change,
        Change::TabStyle(_)
            | Change::TabLeftAligned(_)
            | Change::AutoHideHover(_)
            | Change::Reset
    );
    let mut s = state.borrow_mut();
    let old = s.workspace.clone();
    let defaults = s.workspace.panel_defaults();
    let icons = s.workspace.icon_defaults();
    let group_members: Vec<PanelId> = if shared_group {
        s.workspace.tab_members(&target).to_vec()
    } else {
        vec![target]
    };
    let panel = s.workspace.panel(target)
        .ok_or_else(|| crate::i18n::text("ui-panel-closed").to_owned())?;
    if panel.is_monitor() { return Ok(false); }
    let arrangement = match change {
        Change::Arrangement(Some(mode)) if panel.supports_tabs() => Some((mode, false)),
        Change::Reset | Change::Arrangement(None) if panel.supports_tabs() => {
            Some((layout_defaults::Mode::load(&s.store)?, true))
        }
        _ => None,
    };
    let folder_defaults = (panel.folder().is_some()
        && matches!(change, Change::Reset | Change::InheritView | Change::InheritColumns))
        .then(|| folder::Defaults::load(&s.store)).transpose().map_err(|e| e.to_string())?;
    let list = folder_defaults.is_some_and(|defaults| defaults.list);
    let mut folders = Vec::new();
    if let Some(defaults) = folder_defaults
        && matches!(change, Change::Reset | Change::InheritColumns)
    {
        let mut prefs = s.store.folder_preferences(target).map_err(|e| e.to_string())?;
        if !prefs.inherit_columns {
            prefs.inherit_columns = true;
            prefs.visible_columns = defaults.columns;
            folders.push((target, prefs));
        }
    }
    match change {
        // Explicit tab choices stay pinned even when they match the current global value.
        Change::TabStyle(value) => {
            for &member in &group_members {
                if let Some(panel) = s.workspace.panel_mut(member) {
                    panel.set_tab_style(value);
                }
            }
        }
        Change::TabLeftAligned(value) => {
            for &member in &group_members {
                if let Some(panel) = s.workspace.panel_mut(member) {
                    panel.set_tab_left_aligned(value);
                }
            }
        }
        Change::AutoHideHover(value) => {
            for &member in &group_members {
                if let Some(panel) = s.workspace.panel_mut(member) {
                    panel.set_auto_hide_hover(value);
                }
            }
        }
        Change::Reset => {
            for &member in &group_members {
                let Some(panel) = s.workspace.panel_mut(member) else { continue; };
                panel.set_tab_style(None);
                panel.set_tab_left_aligned(None);
                panel.set_auto_hide_hover(None);
                if member == target {
                    panel.set_header_divider(None);
                    panel.set_pane_options(None);
                    panel.set_show_background(true);
                    panel.inherit_theme(defaults.0);
                    panel.inherit_backdrop(defaults.1);
                    panel.inherit_view(list, icons.icon_only);
                    panel.inherit_icon_size(icons.size);
                }
            }
        }
        other => {
            let panel = s
                .workspace
                .panel_mut(target)
                .ok_or_else(|| crate::i18n::text("ui-panel-closed").to_owned())?;
            match other {
                Change::Options(option) => {
                    let mut overrides = panel.pane_options().unwrap_or_default();
                    match option {
                        PanelOption::Border(value) => overrides.border = value,
                        PanelOption::HeaderDivider(value) => overrides.display.header_divider = value,
                        PanelOption::TitleBold(value) => overrides.display.title_bold = value,
                        PanelOption::ShortcutArrows(value) => overrides.display.shortcut_arrows = value,
                        PanelOption::FolderTitleIconColor(value) => overrides.display.folder_title_icon_color = value,
                        PanelOption::FolderEntryMode(value) => {
                            overrides.display.open_subfolders_in_explorer = value.map(|mode| mode == folder::EntryMode::Explorer);
                        }
                        PanelOption::TextShadowStyle(value) => overrides.display.text_shadow_style = value,
                        PanelOption::GridScale(value) => {
                            let (min, max) = luciddesk_core::PaneOptions::GRID_SCALE_RANGE;
                            overrides.grid_scale = value.map(|v| v.round().clamp(min, max));
                        }
                        PanelOption::Text(choice) => {
                            (overrides.text, overrides.adaptive_text) = choice.unzip();
                        }
                        PanelOption::TextShadow(value) => overrides.text_shadow = value,
                        PanelOption::TextProtection(value) => overrides.text_protection = value,
                    }
                    panel.set_pane_options(Some(overrides));
                }
                Change::ShowBackground(value) => panel.set_show_background(value),
                Change::Theme(value) => panel.set_theme(value),
                Change::Material(value) => panel.set_backdrop(value),
                Change::InheritTheme => panel.inherit_theme(defaults.0),
                Change::InheritMaterial => panel.inherit_backdrop(defaults.1),
                Change::InheritView => panel.inherit_view(list, icons.icon_only),
                Change::InheritIconSize => panel.inherit_icon_size(icons.size),
                Change::Arrangement(_) | Change::InheritColumns => {}
                Change::TabStyle(_)
                | Change::TabLeftAligned(_)
                | Change::AutoHideHover(_)
                | Change::Reset => unreachable!(),
            }
        }
    }
    if let Some((mode, follow_global)) = arrangement
        && let Err(error) = mode.set(&mut s.workspace, target, follow_global)
    {
        s.workspace = old;
        return Err(error);
    }
    if s.workspace == old && folders.is_empty() {
        return Ok(false);
    }
    if let Err(error) = save_state(&mut s, false, &folders, &[]) {
        s.workspace = old;
        return Err(error);
    }
    if let Some(view) = s.views.iter().find(|view| view.id == target) {
        if !folders.is_empty() { view.model.borrow_mut().folder_columns_inherited = true; }
        if arrangement.is_some() { refresh_view(&s, view, true); }
    }
    if sync_view { view_defaults::sync(&s, folder_defaults); }
    for view in &s.views {
        let mut model = view.model.borrow_mut();
        let active = model.active_tab;
        if !group_members.contains(&active) {
            continue;
        }
        tabs::sync_panel(&s, active, &mut model);
        if reset && active == target {
            model.scroll = 0;
            model.scroll_x = 0.0;
            model.hovered_item = None;
        }
        model.hovered_tab = None;
        drop(model);
        if restore {
            restore_fold(&s, view.id);
        }
        unsafe {
            PostMessageW(view.window.hwnd().cast(), window::SYNC_POINTER, 0, 0);
            InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
        }
    }
    if let Some(window) = &s.settings {
        unsafe {
            InvalidateRect(window.hwnd().cast(), std::ptr::null(), 0);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use luciddesk_core::{IconDisplay, IconSize, PaneOptions, PanelTabStyle, PanelTheme};

    fn custom_panel() -> (Rc<RefCell<PaneApp>>, PanelId, PaneOptions) {
        let mut app = crate::pane::tests::test_state();
        let id = PanelId::new(1);
        app.workspace.panel_mut(id).unwrap().set_rect(RectDip::new(0.0, 0.0, 600.0, 400.0));
        let state = Rc::new(RefCell::new(app));
        let options = PaneOptions {
            border: false, grid_scale: 200.0, text_shadow: luciddesk_core::TextShadow::On,
            ..PaneOptions::DEFAULT
        };
        for choice in [
            PanelOption::Border(Some(options.border)),
            PanelOption::GridScale(Some(options.grid_scale)),
            PanelOption::TextShadow(Some(options.text_shadow)),
        ] {
            apply(&state, id, Change::Options(choice)).unwrap();
        }
        (state, id, options)
    }

    #[test]
    fn changing_app_theme_updates_all_menus_but_preserves_panel_defaults_and_overrides() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let (one, two) = (PanelId::new(1), PanelId::new(2));
        app.workspace.set_appearance(PanelTheme::Light, luciddesk_core::Backdrop::Acrylic);
        let state = Rc::new(RefCell::new(app));
        create_view(&state, one).unwrap();
        create_view(&state, two).unwrap();
        let check = |id, app, panel| {
            let s = state.borrow();
            let model = s.views.iter().find(|v| v.id == id).unwrap().model.borrow();
            assert_eq!((model.app_theme, model.theme), (app, panel));
        };
        handle(&state, one, Event::PanelTheme(one, PanelTheme::Light)).unwrap();
        handle(&state, two, Event::DefaultPanelTheme(Some(PanelTheme::Wallpaper))).unwrap();
        check(one, PanelTheme::Light, PanelTheme::Light);
        check(two, PanelTheme::Light, PanelTheme::Wallpaper);
        handle(&state, one, Event::Theme(PanelTheme::Dark)).unwrap();
        check(one, PanelTheme::Dark, PanelTheme::Light);
        check(two, PanelTheme::Dark, PanelTheme::Wallpaper);
        handle(&state, one, Event::PanelInheritTheme(one)).unwrap();
        check(one, PanelTheme::Dark, PanelTheme::Wallpaper);
        handle(&state, one, Event::PanelTheme(one, PanelTheme::Light)).unwrap();
        handle(&state, one, Event::PanelResetSettings(one)).unwrap();
        check(one, PanelTheme::Dark, PanelTheme::Wallpaper);
        handle(&state, two, Event::DefaultPanelTheme(None)).unwrap();
        check(one, PanelTheme::Dark, PanelTheme::Dark);
        check(two, PanelTheme::Dark, PanelTheme::Dark);
    }

    #[test]
    fn theme_and_material_follow_independently_during_preview_save_and_reset() {
        use luciddesk_core::Backdrop;
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let (one, two) = (PanelId::new(1), PanelId::new(2));
        let original = Backdrop::Acrylic.with_strength(12);
        let solid = Backdrop::Solid { color: 0x123456, opacity: 0.6 };
        app.workspace.set_appearance(PanelTheme::Dark, original);
        let state = Rc::new(RefCell::new(app));
        create_view(&state, one).unwrap();
        create_view(&state, two).unwrap();
        let check = |id, theme, backdrop| {
            let s = state.borrow();
            let panel = s.workspace.panel(id).unwrap();
            let view = s.views.iter().find(|v| v.id == id).unwrap();
            let model = view.model.borrow();
            assert_eq!((panel.theme(), panel.backdrop()), (theme, backdrop));
            assert_eq!((model.theme, model.backdrop), (theme, backdrop));
        };
        // Selecting the currently displayed value is still an explicit override.
        handle(&state, one, Event::PanelTheme(one, PanelTheme::Dark)).unwrap();
        handle(&state, two, Event::PanelMaterial(two, original)).unwrap();
        handle(&state, one, Event::Theme(PanelTheme::Light)).unwrap();
        preview_material(&mut state.borrow_mut(), solid);
        {
            let s = state.borrow();
            let model = s.views.iter().find(|v| v.id == one).unwrap().model.borrow();
            assert_eq!((model.theme, model.backdrop), (PanelTheme::Dark, solid));
            assert_eq!(s.workspace.panel(one).unwrap().backdrop(), original);
        }
        check(two, PanelTheme::Light, original);
        preview_material(&mut state.borrow_mut(), original);
        check(one, PanelTheme::Dark, original);
        preview_material(&mut state.borrow_mut(), solid);
        commit_material(&mut state.borrow_mut(), original).unwrap();
        let saved = state.borrow().store.load_workspace().unwrap();
        assert_eq!(saved.panel(one).unwrap().backdrop(), solid);
        assert_eq!(saved.panel(two).unwrap().backdrop(), original);
        handle(&state, one, Event::PanelMaterial(one, original)).unwrap();
        handle(&state, one, Event::PanelInheritTheme(one)).unwrap();
        check(one, PanelTheme::Light, original);
        handle(&state, two, Event::PanelTheme(two, PanelTheme::Dark)).unwrap();
        handle(&state, two, Event::PanelInheritMaterial(two)).unwrap();
        check(two, PanelTheme::Dark, solid);
        handle(&state, one, Event::Material(Backdrop::MicaAlt)).unwrap();
        check(one, PanelTheme::Light, original);
        check(two, PanelTheme::Dark, Backdrop::MicaAlt);
        handle(&state, one, Event::PanelResetSettings(one)).unwrap();
        handle(&state, one, Event::Theme(PanelTheme::System)).unwrap();
        handle(&state, one, Event::Material(solid)).unwrap();
        check(one, PanelTheme::System, solid);
        check(two, PanelTheme::Dark, solid);
        let saved = state.borrow().store.load_workspace().unwrap();
        let reset = saved.panel(one).unwrap();
        assert!(reset.inherits_theme() && reset.inherits_backdrop());
        assert!(!saved.panel(two).unwrap().inherits_theme());
    }

    #[test]
    fn global_gestures_preserve_overridden_fields_and_inherit_untouched_ones() {
        let _sta = crate::pane::test_support::apartment();
        let (state, id, custom) = custom_panel();
        create_view(&state, id).unwrap();
        {
            let mut s = state.borrow_mut();
            let original = s.workspace.pane_options();
            // corner_radius was NOT overridden on `id`, so it inherits global preview.
            preview_radius(&mut s, 3.0);
            assert_eq!(s.views[0].model.borrow().options.corner_radius, 3.0);
            preview_radius(&mut s, original.corner_radius);
            commit_radius(&mut s, original.corner_radius).unwrap();
            // grid_scale WAS overridden (200.0) on `id`, so global preview preserves it.
            preview_grid(&mut s, 150.0);
            commit_grid(&mut s, original.grid_scale).unwrap();
            assert_eq!(s.views[0].model.borrow().options.grid_scale, custom.grid_scale);
            assert_eq!(s.workspace.panel_options(PanelId::new(2)).grid_scale, 150.0);
        }
        // snap and text_protection were NOT overridden -> inherit global toggle!
        handle(&state, id, Event::ToggleSnap).unwrap();
        handle(&state, id, Event::ToggleTextProtection).unwrap();
        // text_shadow WAS overridden (On) -> preserves On even when global becomes Off!
        handle(&state, id, Event::SetTextShadow(luciddesk_core::TextShadow::Off)).unwrap();
        let s = state.borrow();
        let resolved = s.views[0].model.borrow().options;
        assert_eq!(resolved.border, custom.border);
        assert_eq!(resolved.grid_scale, custom.grid_scale);
        assert_eq!(resolved.text_shadow, custom.text_shadow);
        assert!(!resolved.snap);
        assert!(resolved.text_protection);
        let loaded = s.store.load_workspace().unwrap();
        assert_eq!(
            loaded.panel(id).unwrap().pane_options(),
            Some(luciddesk_core::PaneOptionsOverride {
                border: Some(false),
                grid_scale: Some(200.0),
                text_shadow: Some(luciddesk_core::TextShadow::On),
                ..Default::default()
            })
        );
        assert_eq!(loaded.pane_options().text_shadow, luciddesk_core::TextShadow::Off);
        assert_eq!(loaded.pane_options().grid_scale, 150.0);
    }

    #[test]
    fn explicit_panel_choices_survive_global_changes_and_clear_independently() {
        use luciddesk_core::{AdaptiveText, PaneOptionsOverride, PanelText, TextShadow, TextShadowStyle};
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let [id, other] = [1, 2].map(PanelId::new);
        let legacy = PaneOptionsOverride {
            corner_radius: Some(22.0), snap: Some(false),
            text_shadow_style: Some(TextShadowStyle::Soft), ..Default::default()
        };
        app.workspace.panel_mut(id).unwrap().set_pane_options(Some(legacy));
        let state = Rc::new(RefCell::new(app));
        create_view(&state, id).unwrap();
        let current = || state.borrow().views[0].model.borrow().options;
        assert_eq!(current(), PaneOptions::DEFAULT);
        let edit = |choice| handle(&state, id, Event::PanelOptions(id, choice)).unwrap();
        edit(PanelOption::Border(Some(true)));
        edit(PanelOption::GridScale(Some(100.0)));
        edit(PanelOption::Text(Some((PanelText::Auto, AdaptiveText::Local))));
        edit(PanelOption::TextShadow(Some(TextShadow::Auto)));
        edit(PanelOption::TextProtection(Some(false)));
        edit(PanelOption::TextShadowStyle(Some(TextShadowStyle::Windows)));
        for event in [
            Event::ToggleBorder, Event::SetIconGrid(150.0),
            Event::SetTextColor(PanelText::Dark, None), Event::SetTextShadow(TextShadow::Off),
            Event::SetTextShadowStyle(TextShadowStyle::Soft),
            Event::ToggleTextProtection, Event::SetCornerRadius(12.0),
        ] {
            handle(&state, id, event).unwrap();
        }
        let saved = state.borrow().store.load_workspace().unwrap();
        let global = saved.pane_options();
        assert_eq!(saved.panel_options(other), global);
        assert_eq!(global.text, PanelText::Dark);
        assert_eq!(global.text_shadow_style, TextShadowStyle::Soft);
        assert_eq!(current(), PaneOptions {
            corner_radius: 12.0, adaptive_text: AdaptiveText::Local, ..PaneOptions::DEFAULT
        });
        assert_eq!(saved.panel_options(id), current());
        edit(PanelOption::Text(None));
        assert_eq!(current().text, PanelText::Dark);
        assert_eq!(current().adaptive_text, global.adaptive_text);
        assert_eq!(current().grid_scale, 100.0);
        edit(PanelOption::GridScale(None));
        edit(PanelOption::TextProtection(None));
        edit(PanelOption::TextShadowStyle(None));
        assert_eq!(current().text_shadow_style, TextShadowStyle::Soft);
        edit(PanelOption::TextShadow(None));
        edit(PanelOption::Border(None));
        assert_eq!(current(), global);
        let saved = state.borrow().store.load_workspace().unwrap();
        assert_eq!(saved.panel(id).unwrap().pane_options(), Some(legacy));
        assert_eq!(saved.panel_options(id), global);
    }

    #[test]
    fn scaled_fixed_grid_drop_uses_rendered_columns() {
        let _sta = crate::pane::test_support::apartment();
        let (state, id, _) = custom_panel();
        let mut s = state.borrow_mut();
        fixed_grid::toggle(&mut s.workspace, id).unwrap();
        let model = create_model(&s, id).unwrap();
        let grid = model.grid(600.0, 400.0);
        let (slot, _) = model.drop_destination(
            grid, layout::PADDING + 1.0, grid.content_top + grid.cell_height + 1.0,
            luciddesk_core::PointDip::new(0.0, 0.0),
        );
        let columns = fixed_grid::columns(&s.workspace, id);
        assert_eq!(fixed_grid::position(slot, columns), luciddesk_core::GridPosition::new(0, 1));
        assert_eq!(free_layout::grid(&s.workspace, id).cell_width, grid.cell_width);
    }

    #[test]
    fn moving_uses_global_snap_even_with_a_legacy_override() {
        use windows_sys::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
        };
        let _sta = crate::pane::test_support::apartment();
        let (state, id, _) = custom_panel();
        create_view(&state, id).unwrap();
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTONEAREST);
            assert_ne!(GetMonitorInfoW(monitor, &raw mut info), 0);
        }
        let edge = info.rcWork.left + snap::gap_px();
        for enabled in [false, true] {
            state.borrow_mut().workspace.set_pane_options(PaneOptions { snap: enabled, ..PaneOptions::DEFAULT });
            state.borrow_mut().workspace.panel_mut(id).unwrap().set_pane_options(
                Some(luciddesk_core::PaneOptionsOverride { snap: Some(!enabled), ..Default::default() }),
            );
            let mut rect = RECT { left: edge + 2, top: 80, right: edge + 302, bottom: 280 };
            handle(&state, id, Event::Moving(&raw mut rect)).unwrap();
            assert_eq!(rect.left, if enabled { edge } else { edge + 2 });
        }
    }

    #[test]
    fn global_reset_updates_hover_and_live_tab_style_even_at_default_grid() {
        let _sta = crate::pane::test_support::apartment();
        let state = Rc::new(RefCell::new(crate::pane::tests::test_state()));
        let id = PanelId::new(1);
        create_view(&state, id).unwrap();
        interface_flags::AUTO_HIDE_HOVER.save(&state.borrow().store, true).unwrap();
        handle(&state, id, Event::ToggleAutoHideHover).unwrap();
        handle(&state, id, Event::SetTabStyle(PanelTabStyle::Button)).unwrap();
        assert!(!state.borrow().views[0].model.borrow().auto_hide_hover);
        handle(&state, id, Event::ResetPaneOptions).unwrap();
        let s = state.borrow();
        assert_eq!(s.store.preference("pane_auto_hide_hover").unwrap().as_deref(), Some("true"));
        let model = s.views[0].model.borrow();
        assert!(model.auto_hide_hover);
        assert_eq!(model.tab_style, PanelTabStyle::Tab);
    }

    #[test]
    fn reset_clears_overrides_and_returns_to_global_settings() {
        let _apartment = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let target = app.workspace.panels()[0].id();
        let options = PaneOptions { corner_radius: 9.0, border: false, ..PaneOptions::DEFAULT };
        let icons = IconDisplay { icon_only: true, size: IconSize::Medium };
        app.workspace.set_pane_options(options);
        app.workspace.set_icon_defaults(icons);
        app.workspace.set_appearance_defaults(PanelTheme::Dark, luciddesk_core::Backdrop::Acrylic);
        {
            let panel = app.workspace.panel_mut(target).unwrap();
            panel.set_pane_options(Some(luciddesk_core::PaneOptionsOverride {
                border: Some(true),
                display: luciddesk_core::PanelDisplayOverrides {
                    title_bold: Some(false), shortcut_arrows: Some(true), header_divider: Some(false),
                    text_shadow_style: Some(luciddesk_core::TextShadowStyle::Soft), ..Default::default()
                },
                ..Default::default()
            }));
            panel.set_tab_style(Some(PanelTabStyle::Button));
            panel.set_tab_left_aligned(Some(true));
            panel.set_header_divider(Some(false));
            panel.set_auto_hide_hover(Some(true));
            panel.set_show_background(false);
            panel.set_theme(PanelTheme::Light);
            panel.set_backdrop(luciddesk_core::Backdrop::MicaAlt);
            panel.set_icon_display(IconDisplay { icon_only: false, size: IconSize::Large });
            panel.set_list_view(true);
            panel.set_fixed_grid(true);
        }
        let state = Rc::new(RefCell::new(app));
        apply(&state, target, Change::Reset).unwrap();
        let s = state.borrow();
        let panel = s.workspace.panel(target).unwrap();
        assert_eq!(panel.pane_options(), None);
        assert_eq!(panel.tab_style(), None);
        assert_eq!(panel.tab_left_aligned(), None);
        assert_eq!(panel.header_divider(), None);
        assert_eq!(panel.auto_hide_hover(), None);
        assert!(panel.show_background());
        assert_eq!(panel.theme(), PanelTheme::Dark);
        assert!(panel.inherits_theme() && panel.inherits_backdrop());
        assert_eq!(panel.backdrop(), luciddesk_core::Backdrop::Acrylic);
        assert_eq!(panel.icon_display(), icons);
        assert_eq!(panel.view_inheritance(), luciddesk_core::ViewInheritance::GLOBAL);
        assert!(!panel.list_view());
        assert!(!panel.fixed_grid() && !panel.free_layout());
    }

    #[test]
    fn inactive_tab_chrome_edits_sync_group_live_view_and_restore_global_inheritance() {
        let _sta = crate::pane::test_support::apartment();
        let mut app = crate::pane::tests::test_state();
        let [active, inactive] = [1, 2].map(PanelId::new);
        app.workspace.panel_mut(active).unwrap().set_theme(PanelTheme::Dark);
        app.workspace.panel_mut(inactive).unwrap().set_theme(PanelTheme::Light);
        let global_divider = interface_flags::HEADER_DIVIDER.get();
        app.workspace.panel_mut(active).unwrap().set_header_divider(Some(!global_divider));
        app.workspace
            .set_tab_groups(vec![luciddesk_core::PaneTabs {
                members: vec![active, inactive],
                active,
            }])
            .unwrap();
        let state = Rc::new(RefCell::new(app));
        create_view(&state, active).unwrap();

        let global_style = interface_flags::tab_style();
        let other_style = match global_style {
            PanelTabStyle::Tab => PanelTabStyle::Button,
            PanelTabStyle::Button => PanelTabStyle::Tab,
        };
        let global_left = interface_flags::TAB_LEFT_ALIGNED.get();
        let global_hover = interface_flags::AUTO_HIDE_HOVER.get();

        // Editing tab-bar settings from the inactive tab updates both tabs and the live window.
        handle(&state, inactive, Event::PanelTabStyle(inactive, Some(other_style))).unwrap();
        handle(&state, inactive, Event::PanelTabLeftAligned(inactive, Some(!global_left))).unwrap();
        handle(&state, inactive, Event::PanelAutoHideHover(inactive, Some(!global_hover))).unwrap();
        {
            let s = state.borrow();
            for id in [active, inactive] {
                let panel = s.workspace.panel(id).unwrap();
                assert_eq!(panel.tab_style(), Some(other_style));
                assert_eq!(panel.tab_left_aligned(), Some(!global_left));
                assert_eq!(panel.header_divider(), (id == active).then_some(!global_divider));
                assert_eq!(panel.auto_hide_hover(), Some(!global_hover));
            }
            let model = s.views[0].model.borrow();
            assert_eq!(model.tab_style, interface_flags::panel_tab_style(Some(other_style)));
            assert_eq!(model.tab_left_aligned, !global_left);
            assert_eq!(model.header_divider(), global_divider);
            assert_eq!(model.auto_hide_hover, !global_hover);
        }

        // An explicit match is persisted for both members until each option is cleared.
        handle(&state, inactive, Event::PanelTabStyle(inactive, Some(global_style))).unwrap();
        handle(&state, inactive, Event::PanelTabLeftAligned(inactive, Some(global_left))).unwrap();
        handle(&state, inactive, Event::PanelAutoHideHover(inactive, Some(global_hover))).unwrap();
        let saved = state.borrow().store.load_workspace().unwrap();
        for id in [active, inactive] {
            let panel = saved.panel(id).unwrap();
            assert_eq!(panel.tab_style(), Some(global_style));
            assert_eq!(panel.tab_left_aligned(), Some(global_left));
            assert_eq!(panel.auto_hide_hover(), Some(global_hover));
        }
        handle(&state, inactive, Event::PanelTabStyle(inactive, None)).unwrap();
        let saved = state.borrow().store.load_workspace().unwrap();
        for id in [active, inactive] {
            let panel = saved.panel(id).unwrap();
            assert_eq!(panel.tab_style(), None);
            assert_eq!(panel.tab_left_aligned(), Some(global_left));
        }
        handle(&state, inactive, Event::PanelTabLeftAligned(inactive, None)).unwrap();
        handle(&state, inactive, Event::PanelAutoHideHover(inactive, None)).unwrap();
        {
            let s = state.borrow();
            for id in [active, inactive] {
                let panel = s.workspace.panel(id).unwrap();
                assert_eq!(panel.tab_style(), None);
                assert_eq!(panel.tab_left_aligned(), None);
                assert_eq!(panel.header_divider(), (id == active).then_some(!global_divider));
                assert_eq!(panel.auto_hide_hover(), None);
            }
            let model = s.views[0].model.borrow();
            assert_eq!(model.tab_style, global_style);
            assert_eq!(model.tab_left_aligned, global_left);
            assert_eq!(model.header_divider(), global_divider);
            assert_eq!(model.auto_hide_hover, global_hover);
        }

        // Content overrides remain scoped to the clicked tab, even while it is inactive.
        handle(&state, inactive, Event::PanelOptions(inactive,
            PanelOption::HeaderDivider(Some(!global_divider)))).unwrap();
        assert_eq!(state.borrow().views[0].model.borrow().header_divider(), global_divider);
        tabs::select(&state, active, inactive).unwrap();
        assert_eq!(state.borrow().views[0].model.borrow().header_divider(), !global_divider);
        tabs::select(&state, inactive, active).unwrap();
        assert_eq!(state.borrow().views[0].model.borrow().header_divider(), global_divider);

        // Resetting the inactive tab clears shared tab-bar overrides and refreshes the live view
        // without wiping the active tab's own theme override.
        handle(&state, active, Event::PanelTabStyle(active, Some(other_style))).unwrap();
        handle(&state, inactive, Event::PanelResetSettings(inactive)).unwrap();
        let s = state.borrow();
        assert_eq!(s.workspace.panel(active).unwrap().tab_style(), None);
        assert_eq!(s.workspace.panel(inactive).unwrap().tab_style(), None);
        assert_eq!(s.workspace.panel(active).unwrap().theme(), PanelTheme::Dark);
        assert_eq!(s.views[0].model.borrow().tab_style, global_style);
    }
}
