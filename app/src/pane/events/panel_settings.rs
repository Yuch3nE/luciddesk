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