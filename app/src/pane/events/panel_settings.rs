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
    Reset,
}

pub(super) fn apply(
    state: &Rc<RefCell<PaneApp>>,
    target: PanelId,
    change: Change,
) -> Result<bool, String> {
    let restore = matches!(change, Change::AutoHideHover(_) | Change::Reset);
    let reset = matches!(change, Change::Reset);
    let mut s = state.borrow_mut();
    if let Change::Options(options) = &change
        && *options == s.workspace.panel_options(target)
    {
        return Ok(false);
    }
    let old = s.workspace.clone();
    let defaults = s
        .workspace
        .appearance()
        .unwrap_or((luciddesk_core::PanelTheme::System, luciddesk_core::Backdrop::Mica));
    let icons = s.workspace.icon_defaults();
    {
        let panel = s
            .workspace
            .panel_mut(target)
            .ok_or_else(|| crate::i18n::text("ui-panel-closed").to_owned())?;
        if panel.is_monitor() {
            return Ok(false);
        }
        match change {
            Change::Options(mut options) => {
                options.corner_radius = options
                    .corner_radius
                    .clamp(0.0, luciddesk_core::PaneOptions::MAX_CORNER_RADIUS);
                let (min, max) = luciddesk_core::PaneOptions::GRID_SCALE_RANGE;
                options.grid_scale = options.grid_scale.round().clamp(min, max);
                panel.set_pane_options(Some(options));
            }
            Change::TabStyle(style) => panel.set_tab_style(style),
            Change::TabLeftAligned(value) => panel.set_tab_left_aligned(value),
            Change::HeaderDivider(value) => panel.set_header_divider(value),
            Change::ShowBackground(value) => panel.set_show_background(value),
            Change::AutoHideHover(value) => panel.set_auto_hide_hover(value),
            Change::Theme(value) => panel.set_theme(value),
            Change::Material(value) => panel.set_backdrop(value),
            Change::Reset => {
                // Back to every global default: per-panel overrides are cleared, inherited values follow the workspace.
                panel.set_pane_options(None);
                panel.set_tab_style(None);
                panel.set_tab_left_aligned(None);
                panel.set_header_divider(None);
                panel.set_show_background(true);
                panel.set_auto_hide_hover(None);
                panel.set_theme(defaults.0);
                panel.set_backdrop(defaults.1);
                panel.set_icon_display(icons);
                panel.set_list_view(false);
                panel.set_fixed_grid(false);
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
        if model.active_tab != target {
            continue;
        }
        tabs::sync_panel(&s.workspace, target, &mut model);
        if reset && let Some(panel) = s.workspace.panel(target) {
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
    fn global_gestures_preserve_panel_options_in_memory_and_storage() {
        let _sta = crate::pane::test_support::apartment();
        let (state, id, custom) = custom_panel();
        create_view(&state, id).unwrap();
        {
            let mut s = state.borrow_mut();
            let original = s.workspace.pane_options();
            preview_radius(&mut s, 3.0);
            assert_eq!(s.views[0].model.borrow().options, custom);
            preview_radius(&mut s, original.corner_radius);
            commit_radius(&mut s, original.corner_radius).unwrap();
            preview_grid(&mut s, 150.0);
            commit_grid(&mut s, original.grid_scale).unwrap();
            assert_eq!(s.workspace.panel_options(PanelId::new(2)).grid_scale, 150.0);
        }
        handle(&state, id, Event::ToggleSnap).unwrap();
        handle(&state, id, Event::SetTextShadow(luciddesk_core::TextShadow::Off)).unwrap();
        let s = state.borrow();
        assert_eq!(s.views[0].model.borrow().options, custom);
        let loaded = s.store.load_workspace().unwrap();
        assert_eq!(loaded.panel(id).unwrap().pane_options(), Some(custom));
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
            panel.set_pane_options(Some(PaneOptions { border: true, ..options }));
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
        assert_eq!(panel.backdrop(), luciddesk_core::Backdrop::Acrylic);
        assert_eq!(panel.icon_display(), icons);
        assert!(!panel.list_view());
        assert!(!panel.fixed_grid() && !panel.free_layout());
    }
}
