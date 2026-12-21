//! Appearance gestures and atomic option saves with rollback.
use super::*;

fn clear_panel_options(state: &mut PaneApp) {
    let ids: Vec<_> = state.workspace.panels().iter().map(Panel::id).collect();
    for id in ids {
        if let Some(panel) = state.workspace.panel_mut(id) {
            panel.set_pane_options(None);
        }
    }
}

/// Preview only; the settings gesture commits its final value separately.
pub(in crate::pane) fn preview_grid(state: &mut PaneApp, value: f32) {
    if !value.is_finite() {
        return;
    }
    let range = luciddesk_core::PaneOptions::GRID_SCALE_RANGE;
    let value = value.clamp(range.0, range.1);
    let old = state.workspace.pane_options();
    let mut options = old;
    options.grid_scale = value;
    if options == state.workspace.pane_options() {
        return;
    }
    state.workspace.set_pane_options(options);
    clear_panel_options(state);
    for view in &state.views {
        let mut model = view.model.borrow_mut();
        model.apply_options(options, old, model::GridScroll::PreserveHorizontal);
        drop(model);
        unsafe {
            InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
        }
    }
}

pub(in crate::pane) fn commit_grid(state: &mut PaneApp, original: f32) -> Result<(), String> {
    let options = state.workspace.pane_options();
    if options.grid_scale == original {
        return Ok(());
    }
    if let Err(error) = save(state) {
        preview_grid(state, original);
        return Err(error);
    }
    Ok(())
}

pub(in crate::pane) fn preview_radius(state: &mut PaneApp, radius: f32) {
    if !radius.is_finite() {
        return;
    }
    let radius = radius.clamp(0.0, luciddesk_core::PaneOptions::MAX_CORNER_RADIUS);
    let mut options = state.workspace.pane_options();
    if options.corner_radius == radius {
        return;
    }
    options.corner_radius = radius;
    state.workspace.set_pane_options(options);
    clear_panel_options(state);
    for view in &state.views {
        view.model.borrow_mut().options = options;
        unsafe {
            InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
        }
    }
}

pub(in crate::pane) fn commit_radius(state: &mut PaneApp, original: f32) -> Result<(), String> {
    let options = state.workspace.pane_options();
    if options.corner_radius == original {
        return Ok(());
    }
    if let Err(error) = save(state) {
        preview_radius(state, original);
        return Err(error);
    }
    Ok(())
}

/// Update only memory and visuals during a continuous material gesture.
pub(in crate::pane) fn preview_material(state: &mut PaneApp, backdrop: luciddesk_core::Backdrop) {
    if state
        .workspace
        .appearance()
        .is_some_and(|(_, old)| old == backdrop)
    {
        return;
    }
    let theme = state
        .workspace
        .appearance()
        .map_or(luciddesk_core::PanelTheme::System, |v| v.0);
    state.workspace.set_appearance(theme, backdrop);
    for view in &state.views {
        let mut model = view.model.borrow_mut();
        model.backdrop = backdrop;
        model.material_preview = Some(backdrop);
        drop(model);
        unsafe {
            InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
        }
    }
    if let Some(window) = &state.settings {
        unsafe {
            InvalidateRect(window.hwnd().cast(), std::ptr::null(), 0);
        }
    }
    state.invalidate_organizer();
}

pub(in crate::pane) fn commit_material(
    state: &mut PaneApp,
    original: luciddesk_core::Backdrop,
) -> Result<(), String> {
    if let Err(error) = save(state) {
        preview_material(state, original);
        return Err(error);
    }
    Ok(())
}

pub(super) enum OptionChange {
    CornerRadius(f32),
    IconGrid(f32),
    PanelText(luciddesk_core::PanelText),
    ToggleTextProtection,
    ToggleBorder,
    ToggleSnap,
    Reset,
}

pub(super) enum MaterialChange {
    Theme(luciddesk_core::PanelTheme),
    Material(luciddesk_core::Backdrop),
}

pub(super) fn options(state: &Rc<RefCell<PaneApp>>, change: OptionChange) -> Result<bool, String> {
    let mut s = state.borrow_mut();
    let previous_workspace = s.workspace.clone();
    let old = previous_workspace.pane_options();
    let mut options = old;
    match change {
        OptionChange::CornerRadius(radius) => {
            if !radius.is_finite() {
                return Ok(false);
            }
            options.corner_radius =
                radius.clamp(0.0, luciddesk_core::PaneOptions::MAX_CORNER_RADIUS)
        }
        OptionChange::IconGrid(value) => {
            if !value.is_finite() {
                return Ok(false);
            }
            let range = luciddesk_core::PaneOptions::GRID_SCALE_RANGE;
            let value = value.round().clamp(range.0, range.1);
            options.grid_scale = value;
        }
        OptionChange::ToggleBorder => options.border = !options.border,
        OptionChange::PanelText(text) => options.text = text,
        OptionChange::ToggleTextProtection => options.text_protection = !options.text_protection,
        OptionChange::ToggleSnap => options.snap = !options.snap,
        OptionChange::Reset => options = luciddesk_core::PaneOptions::default(),
    }
    if options == old {
        return Ok(false);
    }
    s.workspace.set_pane_options(options);
    clear_panel_options(&mut s);
    if let Err(error) = save(&mut s) {
        s.workspace = previous_workspace;
        return Err(error);
    }
    for view in &s.views {
        let mut model = view.model.borrow_mut();
        model.apply_options(options, old, model::GridScroll::PreserveHorizontal);
        drop(model);
        unsafe {
            InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
        }
    }
    if let Some(window) = &s.settings {
        unsafe {
            InvalidateRect(window.hwnd().cast(), std::ptr::null(), 0);
        }
    }
    return Ok(false);
}
pub(super) fn material(state: &Rc<RefCell<PaneApp>>, change: MaterialChange) -> Result<bool, String> {
    let mut s = state.borrow_mut();
    let old = s.workspace.clone();
    let (mut theme, mut backdrop) = s
        .workspace
        .appearance()
        .or_else(|| {
            s.workspace
                .panels()
                .first()
                .map(|p| (p.theme(), p.backdrop()))
        })
        .unwrap_or((
            luciddesk_core::PanelTheme::System,
            luciddesk_core::Backdrop::Mica,
        ));
    match change {
        MaterialChange::Theme(value) => theme = value,
        MaterialChange::Material(value) => backdrop = value,
    }
    s.workspace.set_appearance(theme, backdrop);
    if let Err(error) = save(&mut s) {
        s.workspace = old;
        return Err(error);
    }
    theme::set_message_appearance(theme, backdrop);
    for view in &s.views {
        view.model.borrow_mut().apply_appearance(theme, backdrop);
        window::common::invalidate(view.window.hwnd().cast());
    }
    if let Some(window) = &s.settings {
        unsafe {
            InvalidateRect(window.hwnd().cast(), std::ptr::null(), 0);
        }
    }
    s.invalidate_organizer();
    return Ok(false);
}
