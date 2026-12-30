//! Appearance gestures and atomic option saves with rollback.
use super::*;
use luciddesk_window::control_style;

fn refresh_options(state: &PaneApp) {
    for view in &state.views {
        let mut model = view.model.borrow_mut();
        let options = state.workspace.panel_options(model.active_tab);
        let old = model.options;
        if options == old { continue; }
        model.apply_options(options, old, model::GridScroll::PreserveHorizontal);
        drop(model);
        window::common::invalidate(view.window.hwnd().cast());
    }
}

/// Preview only; the settings gesture commits its final value separately.
pub(in crate::pane) fn preview_grid(state: &mut PaneApp, value: f32) {
    if !value.is_finite() {
        return;
    }
    let range = luciddesk_core::PaneOptions::GRID_SCALE_RANGE;
    let value = value.clamp(range.0, range.1);
    let mut options = state.workspace.pane_options();
    if options.grid_scale == value {
        return;
    }
    options.grid_scale = value;
    state.workspace.set_pane_options(options);
    refresh_options(state);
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
    refresh_options(state);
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
    let theme = state.workspace.appearance_or_default().0;
    state.workspace.set_appearance(theme, backdrop);
    let mut previews = Vec::new();
    for view in &state.views {
        let mut model = view.model.borrow_mut();
        if !state.workspace.panel(model.active_tab).is_some_and(Panel::inherits_backdrop) {
            continue;
        }
        let hwnd = view.window.hwnd().cast();
        model.backdrop = backdrop;
        let queue = model.show_background && model.material_preview.is_none();
        model.material_preview = model.show_background.then_some(backdrop);
        drop(model);
        if queue && visibility::drawable(hwnd) {
            previews.push(window::WindowToken::capture(hwnd));
        }
        window::common::invalidate(hwnd);
    }
    window::post_material_preview(previews);
    if let Some(window) = &state.settings {
        unsafe {
            InvalidateRect(window.hwnd().cast(), std::ptr::null(), 0);
        }
    }
    if let Some((_, window)) = &state.panel_settings {
        window::common::invalidate(window.hwnd().cast());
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

fn invalidate_accent_surfaces(state: &PaneApp) {
    for view in &state.views {
        window::common::invalidate(view.window.hwnd().cast());
    }
    if let Some(window) = &state.settings {
        window::common::invalidate(window.hwnd().cast());
    }
    if let Some((_, window)) = &state.panel_settings {
        window::common::invalidate(window.hwnd().cast());
    }
    state.invalidate_organizer();
}

pub(in crate::pane) fn preview_accent_color(
    state: &mut PaneApp,
    color: luciddesk_core::AccentColor,
) {
    if control_style::accent_color() == color {
        return;
    }
    interface_flags::preview_accent_color(color);
    invalidate_accent_surfaces(state);
}

pub(in crate::pane) fn commit_accent_color(
    state: &mut PaneApp,
    original: luciddesk_core::AccentColor,
) -> Result<(), String> {
    let current = control_style::accent_color();
    if current == original {
        return Ok(());
    }
    if let Err(error) = interface_flags::save_accent_color(&state.store, current) {
        preview_accent_color(state, original);
        return Err(error);
    }
    Ok(())
}

pub(super) fn accent_color(
    state: &Rc<RefCell<PaneApp>>,
    value: luciddesk_core::AccentColor,
) -> Result<bool, String> {
    let s = state.borrow();
    if control_style::accent_color() == value {
        return Ok(false);
    }
    interface_flags::save_accent_color(&s.store, value)?;
    invalidate_accent_surfaces(&s);
    Ok(false)
}

pub(super) enum OptionChange {
    CornerRadius(f32),
    IconGrid(f32),
    TextColor(luciddesk_core::PanelText, Option<luciddesk_core::AdaptiveText>),
    TextShadow(luciddesk_core::TextShadow),
    TextShadowStyle(luciddesk_core::TextShadowStyle),
    ToggleTextProtection,
    ToggleBorder,
    ToggleSnap,
    Reset,
}

pub(super) enum MaterialChange {
    Theme(luciddesk_core::PanelTheme),
    Themes(luciddesk_core::PanelTheme, Option<luciddesk_core::PanelTheme>),
    DefaultPanelTheme(Option<luciddesk_core::PanelTheme>),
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
        OptionChange::TextColor(text, adaptive) => {
            options.text = text;
            if let Some(mode) = adaptive {
                options.adaptive_text = mode;
            }
        }
        OptionChange::TextShadow(mode) => options.text_shadow = mode,
        OptionChange::TextShadowStyle(style) => options.text_shadow_style = style,
        OptionChange::ToggleTextProtection => options.text_protection = !options.text_protection,
        OptionChange::ToggleSnap => options.snap = !options.snap,
        OptionChange::Reset => options = luciddesk_core::PaneOptions::default(),
    }
    if options == old {
        return Ok(false);
    }
    s.workspace.set_pane_options(options);
    if let Err(error) = save(&mut s) {
        s.workspace = previous_workspace;
        return Err(error);
    }
    refresh_options(&s);
    s.refresh_panel_settings();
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
    let (theme, backdrop) = s.workspace.appearance_or_default();
    match change {
        MaterialChange::Theme(value) => s.workspace.set_appearance(value, backdrop),
        MaterialChange::Themes(app, panel) => s.workspace.set_appearance_and_panel_theme(app, backdrop, panel),
        MaterialChange::DefaultPanelTheme(value) => s.workspace.set_panel_theme_override(value),
        MaterialChange::Material(value) => s.workspace.set_appearance(theme, value),
    }
    let (theme, backdrop) = s.workspace.appearance_or_default();
    if let Err(error) = save(&mut s) {
        s.workspace = old;
        return Err(error);
    }
    theme::set_message_appearance(theme, backdrop);
    if let Some(window) = &s.settings {
        unsafe {
            InvalidateRect(window.hwnd().cast(), std::ptr::null(), 0);
        }
    }
    if let Some((_, window)) = &s.panel_settings {
        window::common::invalidate(window.hwnd().cast());
    }
    for view in &s.views {
        let mut model = view.model.borrow_mut();
        let Some(panel) = s.workspace.panel(model.active_tab) else { continue; };
        model.apply_appearance(theme, panel.theme(), panel.backdrop());
        drop(model);
        window::common::invalidate(view.window.hwnd().cast());
    }
    s.invalidate_organizer();
    return Ok(false);
}
