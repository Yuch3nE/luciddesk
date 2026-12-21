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
    let mut s = state.borrow_mut();
    let old = s.workspace.clone();
    let defaults = s
        .workspace
        .appearance()
        .unwrap_or((luciddesk_core::PanelTheme::System, luciddesk_core::Backdrop::Mica));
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
                panel.set_pane_options(None);
                panel.set_tab_style(None);
                panel.set_tab_left_aligned(None);
                panel.set_header_divider(None);
                panel.set_show_background(true);
                panel.set_auto_hide_hover(None);
                panel.set_theme(defaults.0);
                panel.set_backdrop(defaults.1);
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