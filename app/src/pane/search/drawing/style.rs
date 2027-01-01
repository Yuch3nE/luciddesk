//! Per-frame text contrast, accent colors and cached Direct2D brushes.
use super::*;
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::canvas::{Brush, ColorF};

pub(super) struct Appearance {
    pub(super) native: bool,
    pub(super) material: luciddesk_core::Backdrop,
    pub(super) contrast: crate::pane::theme::PanelContrast,
    pub(super) min_alpha: f32,
}

pub(super) struct Style<'a> {
    pub(super) ink: f32,
    pub(super) light_text: bool,
    pub(super) auto_shadow: bool,
    pub(super) is_glass: bool,
    pub(super) default_shadow: f32,
    pub(super) dim_alpha: f32,
    pub(super) subtle_alpha: f32,
    pub(super) row_radius: f32,
    pub(super) action_radius: f32,
    pub(super) palette: luciddesk_ui::control_style::Palette,
    pub(super) border: Option<ColorF>,
    pub(super) background: &'a Brush,
    pub(super) text: &'a Brush,
    pub(super) dim: &'a Brush,
    pub(super) line: &'a Brush,
    pub(super) selected: &'a Brush,
    pub(super) hovered: &'a Brush,
    pub(super) hot_selected: &'a Brush,
    pub(super) accent: &'a Brush,
    pub(super) accent_ink: &'a Brush,
    pub(super) folder_icon: &'a Brush,
    pub(super) warning: &'a Brush,
    pub(super) action_hover: &'a Brush,
    pub(super) scrollbar: &'a Brush,
}

impl<'a> Style<'a> {
    pub(super) fn prepare(
        cache: &'a mut canvas::Brushes<13>,
        context: &ID2D1DeviceContext,
        target: &mut canvas::DrawPass<'_>,
        model: &GroupModel,
        appearance: Appearance,
    ) -> windows::core::Result<Self> {
        let Appearance { native, material, contrast, min_alpha } = appearance;
        let scrim = contrast.scrim;
        let is_glass = native && material.base() == luciddesk_core::Backdrop::LiquidGlass;
        let ink = contrast.ink();
        let base = contrast.base();
        let auto_shadow = model.options.text_shadow == luciddesk_core::TextShadow::Auto;
        let backing_active = scrim > 0.001;
        let default_shadow = crate::pane::theme::panel_shadow_opacity(
            model.options.text_shadow,
            material,
            contrast.light_text,
            backing_active,
            scrim,
        );
        target.set_text_shadow(contrast.light_text, default_shadow, model.options.text_shadow_style);
        let surface = (native && model.show_background).then_some(material);
        let palette = contrast.control_palette(surface);
        let [ar, ag, ab] = luciddesk_ui::control_style::Palette::unpack_rgb(palette.accent);
        let [air, aig, aib] = luciddesk_ui::control_style::Palette::unpack_rgb(palette.accent_ink);
        let (dim_alpha, subtle_alpha) = search_text_alphas(is_glass, contrast.light_text);
        let dim_alpha = dim_alpha.max(min_alpha);
        let subtle_alpha = subtle_alpha.max(min_alpha);
        let sel = crate::pane::theme::search_selection(
            material,
            model.dark,
            contrast.light_text,
            native && model.show_background,
        );
        let outer_radius = crate::pane::interface_flags::effective_panel_radius(model.options.corner_radius);
        let row_radius = crate::pane::theme::selection_radius(outer_radius, false);
        let action_radius = crate::pane::theme::selection_radius(outer_radius, true);
        let [
            background,
            text,
            dim,
            line,
            selected,
            hovered,
            hot_selected,
            accent,
            accent_ink,
            folder_icon,
            warning,
            action_hover,
            scrollbar,
        ] = cache.get(
            context,
            target,
            [
                ColorF::new(base, base, base, if !native { 1.0 } else { scrim }),
                ColorF::new(ink, ink, ink, 1.0),
                ColorF::new(ink, ink, ink, dim_alpha),
                crate::pane::theme::panel_divider(contrast.light_text, material),
                sel.selected,
                sel.hover,
                sel.hot_selected,
                ColorF::new(ar, ag, ab, 1.0),
                ColorF::new(air, aig, aib, 1.0),
                ColorF::new(0.95, 0.70, 0.20, 1.0),
                search_warning_color(contrast.light_text),
                sel.action_hover,
                ColorF::new(ink, ink, ink, if contrast.light_text { 0.28 } else { 0.22 }),
            ],
        )?;
        Ok(Self {
            light_text: contrast.light_text,
            border: sel.border,
            ink,
            auto_shadow,
            is_glass,
            default_shadow,
            dim_alpha,
            subtle_alpha,
            row_radius,
            action_radius,
            palette,
            background,
            text,
            dim,
            line,
            selected,
            hovered,
            hot_selected,
            accent,
            accent_ink,
            folder_icon,
            warning,
            action_hover,
            scrollbar,
        })
    }
}
