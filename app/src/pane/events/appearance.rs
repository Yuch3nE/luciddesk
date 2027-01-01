//! Appearance gestures and atomic option saves with rollback.
use super::*;
use luciddesk_core::{Backdrop, PaneOptions, PanelTheme};
use luciddesk_ui::control_style;

/// UI-only overrides. Background saves and layout commands must see the committed workspace.
#[derive(Default)]
pub(in crate::pane) struct AppearancePreview {
    grid: Option<f32>,
    radius: Option<f32>,
    backdrop: Option<Backdrop>,
}

impl PaneApp {
    pub(in crate::pane) fn visible_options(&self) -> PaneOptions {
        let options = self.workspace.pane_options();
        PaneOptions {
            grid_scale: self.preview.grid.unwrap_or(options.grid_scale),
            corner_radius: self.preview.radius.unwrap_or(options.corner_radius),
            ..options
        }
    }

    pub(in crate::pane) fn visible_panel_options(&self, id: PanelId) -> PaneOptions {
        let options = self.visible_options();
        self.workspace
            .panel(id)
            .and_then(Panel::pane_options)
            .map_or(options, |overrides| overrides.apply(options))
    }

    pub(in crate::pane) fn visible_appearance(&self) -> (PanelTheme, Backdrop) {
        let (theme, backdrop) = self.workspace.appearance_or_default();
        (theme, self.preview.backdrop.unwrap_or(backdrop))
    }

    pub(in crate::pane) fn visible_backdrop(&self, panel: &Panel) -> Backdrop {
        self.preview.backdrop.filter(|_| panel.inherits_backdrop()).unwrap_or(panel.backdrop())
    }
}

#[cfg(test)]
mod tests;

fn refresh_options(state: &PaneApp) {
    for view in &state.views {
        let mut model = view.model.borrow_mut();
        let options = state.visible_panel_options(model.active_tab);
        let old = model.options;
        if options == old {
            continue;
        }
        model.apply_options(options, old, model::GridScroll::PreserveHorizontal);
        drop(model);
        window::common::invalidate(view.window.hwnd().cast());
    }
}

/// Preview only; settings commits the final value when the gesture ends.
pub(in crate::pane) fn preview_grid(state: &mut PaneApp, value: f32) {
    if !value.is_finite() {
        return;
    }
    let range = PaneOptions::GRID_SCALE_RANGE;
    let value = value.clamp(range.0, range.1);
    if state.visible_options().grid_scale != value {
        state.preview.grid = Some(value);
        refresh_options(state);
    }
}

pub(in crate::pane) fn preview_radius(state: &mut PaneApp, radius: f32) {
    if !radius.is_finite() {
        return;
    }
    let radius = radius.clamp(0.0, PaneOptions::MAX_CORNER_RADIUS);
    if state.visible_options().corner_radius != radius {
        state.preview.radius = Some(radius);
        refresh_options(state);
    }
}

pub(in crate::pane) fn commit_grid(state: &mut PaneApp, original: f32) -> Result<(), String> {
    let Some(value) = state.preview.grid.take() else { return Ok(()) };
    commit_option(state, value, original, |options| &mut options.grid_scale)
}

pub(in crate::pane) fn commit_radius(state: &mut PaneApp, original: f32) -> Result<(), String> {
    let Some(value) = state.preview.radius.take() else { return Ok(()) };
    commit_option(state, value, original, |options| &mut options.corner_radius)
}

fn commit_option(
    state: &mut PaneApp,
    value: f32,
    original: f32,
    field: impl FnOnce(&mut PaneOptions) -> &mut f32,
) -> Result<(), String> {
    // Merge just this field into the latest workspace. A different setting or
    // a background sort may have committed while the pointer was captured.
    let before = state.workspace.pane_options();
    let mut options = before;
    let field = field(&mut options);
    if *field == value {
        return Ok(());
    }
    if value == original {
        refresh_options(state);
        return Ok(());
    }
    *field = value;
    state.workspace.set_pane_options(options);
    if let Err(error) = save(state) {
        state.workspace.set_pane_options(before);
        refresh_options(state);
        return Err(error);
    }
    Ok(())
}

pub(in crate::pane) fn preview_material(state: &mut PaneApp, backdrop: Backdrop) {
    if state.visible_appearance().1 == backdrop {
        return;
    }
    state.preview.backdrop = Some(backdrop);
    refresh_material(state, backdrop);
}

fn refresh_material(state: &PaneApp, backdrop: Backdrop) {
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

pub(in crate::pane) fn commit_material(state: &mut PaneApp, original: Backdrop) -> Result<(), String> {
    let Some(value) = state.preview.backdrop.take() else { return Ok(()) };
    let (theme, current) = state.workspace.appearance_or_default();
    if value == current {
        return Ok(());
    }
    if value == original {
        refresh_material(state, current);
        return Ok(());
    }
    // set_appearance also updates inherited panel defaults, including the
    // previous absence of explicit global settings.
    let previous = state.workspace.clone();
    state.workspace.set_appearance(theme, value);
    if let Err(error) = save(state) {
        state.workspace = previous;
        refresh_material(state, current);
        return Err(error);
    }
    theme::set_message_appearance(theme, value);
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

pub(in crate::pane) fn preview_accent_color(state: &mut PaneApp, color: luciddesk_core::AccentColor) {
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
            options.corner_radius = radius.clamp(0.0, luciddesk_core::PaneOptions::MAX_CORNER_RADIUS)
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
        let Some(panel) = s.workspace.panel(model.active_tab) else {
            continue;
        };
        model.apply_appearance(theme, panel.theme(), s.visible_backdrop(panel));
        drop(model);
        window::common::invalidate(view.window.hwnd().cast());
    }
    s.invalidate_organizer();
    return Ok(false);
}
