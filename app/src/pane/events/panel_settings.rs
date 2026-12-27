//! Per-panel settings and overrides.
use super::*;

pub(super) enum Change {
    Options(luciddesk_core::PaneOptions),
    TabStyle(Option<luciddesk_core::PanelTabStyle>),
    TabLeftAligned(Option<bool>),
    HeaderDivider(Option<bool>),
    AutoHideHover(Option<bool>),
    ShowBackground(bool),
    Theme(luciddesk_core::PanelTheme),
    Material(luciddesk_core::Backdrop),
    InheritTheme,
    InheritMaterial,
    Reset,
}

pub(super) fn apply(
    state: &Rc<RefCell<PaneApp>>,
    target: PanelId,
    change: Change,
) -> Result<bool, String> {
    let restore = matches!(change, Change::AutoHideHover(_) | Change::Reset);
    let reset = matches!(change, Change::Reset);
    let shared_group = matches!(
        change,
        Change::TabStyle(_)
            | Change::TabLeftAligned(_)
            | Change::HeaderDivider(_)
            | Change::AutoHideHover(_)
            | Change::Reset
    );
    let mut s = state.borrow_mut();
    if let Change::Options(options) = &change
        && *options == s.workspace.panel_options(target)
    {
        return Ok(false);
    }
    let old = s.workspace.clone();
    let defaults = s.workspace.appearance_or_default();
    let global_options = s.workspace.pane_options();
    let current_options = s.workspace.panel_options(target);
    let icons = s.workspace.icon_defaults();
    let group_members: Vec<PanelId> = if shared_group {
        s.workspace.tab_members(&target).to_vec()
    } else {
        vec![target]
    };
    {
        let panel = s
            .workspace
            .panel(target)
            .ok_or_else(|| crate::i18n::text("ui-panel-closed").to_owned())?;
        if panel.is_monitor() {
            return Ok(false);
        }
    }
    match change {
        Change::TabStyle(style) => {
            let value = style.filter(|&style| {
                interface_flags::panel_tab_style(Some(style)) != interface_flags::tab_style()
            });
            for &member in &group_members {
                if let Some(panel) = s.workspace.panel_mut(member) {
                    panel.set_tab_style(value);
                }
            }
        }
        Change::TabLeftAligned(value) => {
            let value = value.filter(|&enabled| enabled != interface_flags::TAB_LEFT_ALIGNED.get());
            for &member in &group_members {
                if let Some(panel) = s.workspace.panel_mut(member) {
                    panel.set_tab_left_aligned(value);
                }
            }
        }
        Change::HeaderDivider(value) => {
            let value = value.filter(|&enabled| enabled != interface_flags::HEADER_DIVIDER.get());
            for &member in &group_members {
                if let Some(panel) = s.workspace.panel_mut(member) {
                    panel.set_header_divider(value);
                }
            }
        }
        Change::AutoHideHover(value) => {
            let value = value.filter(|&enabled| enabled != interface_flags::AUTO_HIDE_HOVER.get());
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
                panel.set_header_divider(None);
                panel.set_auto_hide_hover(None);
                if member == target {
                    // Back to every global default: per-panel overrides are cleared, inherited values follow the workspace.
                    panel.set_pane_options(None);
                    panel.set_show_background(true);
                    panel.inherit_theme(defaults.0);
                    panel.inherit_backdrop(defaults.1);
                    panel.set_icon_display(icons);
                    panel.set_list_view(false);
                    panel.set_fixed_grid(false);
                }
            }
        }
        other => {
            let panel = s
                .workspace
                .panel_mut(target)
                .ok_or_else(|| crate::i18n::text("ui-panel-closed").to_owned())?;
            match other {
                Change::Options(mut options) => {
                    options.corner_radius = options
                        .corner_radius
                        .clamp(0.0, luciddesk_core::PaneOptions::MAX_CORNER_RADIUS);
                    let (min, max) = luciddesk_core::PaneOptions::GRID_SCALE_RANGE;
                    options.grid_scale = options.grid_scale.round().clamp(min, max);
                    let mut overrides = panel.pane_options().unwrap_or_default();
                    overrides.update_diff(global_options, current_options, options);
                    panel.set_pane_options((!overrides.is_empty()).then_some(overrides));
                }
                Change::ShowBackground(value) => panel.set_show_background(value),
                Change::Theme(value) => panel.set_theme(value),
                Change::Material(value) => panel.set_backdrop(value),
                Change::InheritTheme => panel.inherit_theme(defaults.0),
                Change::InheritMaterial => panel.inherit_backdrop(defaults.1),
                Change::TabStyle(_)
                | Change::TabLeftAligned(_)
                | Change::HeaderDivider(_)
                | Change::AutoHideHover(_)
                | Change::Reset => unreachable!(),
            }
        }
    }
    if s.workspace == old {
        return Ok(false);
    }
    if let Err(error) = save(&mut s) {
        s.workspace = old;
        return Err(error);
    }
    for view in &s.views {
        let mut model = view.model.borrow_mut();
        let active = model.active_tab;
        if !group_members.contains(&active) {
            continue;
        }
        tabs::sync_panel(&s.workspace, active, &mut model);
        if reset && active == target && let Some(panel) = s.workspace.panel(target) {
            model.icon_display = panel.icon_display();
            model.list_view = panel.list_view();
            model.fixed_grid = panel.fixed_grid();
            model.free_layout = panel.free_layout();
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
        apply(&state, id, Change::Options(options)).unwrap();
        (state, id, options)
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
        check(one, PanelTheme::Dark, solid);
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
    fn moving_uses_the_panel_snap_override_in_both_directions() {
        use windows_sys::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
        };
        let _sta = crate::pane::test_support::apartment();
        let (state, id, custom) = custom_panel();
        create_view(&state, id).unwrap();
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTONEAREST);
            assert_ne!(GetMonitorInfoW(monitor, &raw mut info), 0);
        }
        let edge = info.rcWork.left + snap::gap_px();
        for enabled in [false, true] {
            state.borrow_mut().workspace.set_pane_options(PaneOptions { snap: !enabled, ..PaneOptions::DEFAULT });
            apply(&state, id, Change::Options(PaneOptions { snap: enabled, ..custom })).unwrap();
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
        handle(&state, id, Event::SetTabStyle(interface_flags::TabStyle::Button)).unwrap();
        assert!(!state.borrow().views[0].model.borrow().auto_hide_hover);
        handle(&state, id, Event::ResetPaneOptions).unwrap();
        let s = state.borrow();
        assert_eq!(s.store.preference("pane_auto_hide_hover").unwrap().as_deref(), Some("true"));
        let model = s.views[0].model.borrow();
        assert!(model.auto_hide_hover);
        assert_eq!(model.tab_style, interface_flags::TabStyle::Tab);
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
        app.workspace
            .set_tab_groups(vec![luciddesk_core::PaneTabs {
                members: vec![active, inactive],
                active,
            }])
            .unwrap();
        let state = Rc::new(RefCell::new(app));
        create_view(&state, active).unwrap();

        let global_style = interface_flags::tab_style();
        let (other_style, global_panel_style) = if global_style == interface_flags::TabStyle::Tab {
            (PanelTabStyle::Button, PanelTabStyle::Tab)
        } else {
            (PanelTabStyle::Tab, PanelTabStyle::Button)
        };
        let global_left = interface_flags::TAB_LEFT_ALIGNED.get();
        let global_divider = interface_flags::HEADER_DIVIDER.get();
        let global_hover = interface_flags::AUTO_HIDE_HOVER.get();

        // Editing tab-bar settings from the inactive tab updates both tabs and the live window.
        handle(&state, inactive, Event::PanelTabStyle(inactive, Some(other_style))).unwrap();
        handle(&state, inactive, Event::PanelTabLeftAligned(inactive, Some(!global_left))).unwrap();
        handle(&state, inactive, Event::PanelHeaderDivider(inactive, Some(!global_divider))).unwrap();
        handle(&state, inactive, Event::PanelAutoHideHover(inactive, Some(!global_hover))).unwrap();
        {
            let s = state.borrow();
            for id in [active, inactive] {
                let panel = s.workspace.panel(id).unwrap();
                assert_eq!(panel.tab_style(), Some(other_style));
                assert_eq!(panel.tab_left_aligned(), Some(!global_left));
                assert_eq!(panel.header_divider(), Some(!global_divider));
                assert_eq!(panel.auto_hide_hover(), Some(!global_hover));
            }
            let model = s.views[0].model.borrow();
            assert_eq!(model.tab_style, interface_flags::panel_tab_style(Some(other_style)));
            assert_eq!(model.tab_left_aligned, !global_left);
            assert_eq!(model.header_divider, !global_divider);
            assert_eq!(model.auto_hide_hover, !global_hover);
        }

        // Selecting the global value clears per-panel overrides back to None across the group.
        handle(&state, inactive, Event::PanelTabStyle(inactive, Some(global_panel_style))).unwrap();
        handle(&state, inactive, Event::PanelTabLeftAligned(inactive, Some(global_left))).unwrap();
        handle(&state, inactive, Event::PanelHeaderDivider(inactive, Some(global_divider))).unwrap();
        handle(&state, inactive, Event::PanelAutoHideHover(inactive, Some(global_hover))).unwrap();
        {
            let s = state.borrow();
            for id in [active, inactive] {
                let panel = s.workspace.panel(id).unwrap();
                assert_eq!(panel.tab_style(), None);
                assert_eq!(panel.tab_left_aligned(), None);
                assert_eq!(panel.header_divider(), None);
                assert_eq!(panel.auto_hide_hover(), None);
            }
            let model = s.views[0].model.borrow();
            assert_eq!(model.tab_style, global_style);
            assert_eq!(model.tab_left_aligned, global_left);
            assert_eq!(model.header_divider, global_divider);
            assert_eq!(model.auto_hide_hover, global_hover);
        }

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
