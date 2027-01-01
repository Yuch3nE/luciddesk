//! Shared rendering for the explicit settings control types.
use super::*;
use super::super::control_style as style;
use super::motions::MotionFrame;
use luciddesk_ui::controls::motion::ControlMotion;
use luciddesk_ui::controls as widgets;
use widgets::{InlineControl, Tone};

const WINDOW_BRUSH_COUNT: usize = 9;
const WIDGET_BRUSH_COUNT: usize = Tone::ALL.len();

struct PaintViewport<'a, 'b> {
    pass: &'a canvas::DrawPass<'b>,
    bounds: Option<Rect>,
    clip: RefCell<Option<canvas::Clip<'a>>>,
}

impl PaintViewport<'_, '_> {
    fn clear(&self) {
        self.clip.borrow_mut().take();
    }

    fn show(&self, bounds: &Rect, clipped: bool, bleed: f32) -> bool {
        let viewport = self.bounds.filter(|_| clipped);
        if viewport.is_some_and(|viewport| {
            bounds.bottom + bleed <= viewport.top || bounds.top - bleed >= viewport.bottom
                || bounds.right + bleed <= viewport.left || bounds.left - bleed >= viewport.right
        }) {
            return false;
        }
        // Keep one clip across consecutive content draws, retaining their paint order
        // when a fixed element or the font-list frame must draw outside it.
        let mut clip = self.clip.borrow_mut();
        match (viewport, clip.is_some()) {
            (Some(viewport), false) => *clip = Some(self.pass.clip(&viewport)),
            (None, true) => *clip = None,
            _ => {}
        }
        true
    }
}

impl ScrollLabel {
    fn draw(
        self, pass: &canvas::DrawPass<'_>, bounds: Rect, text: &str,
        format: &windows::canvas::TextFormat, brush: &windows::canvas::Brush,
    ) {
        let _clip = pass.clip(&bounds);
        let line = Rect::from_xywh(bounds.left - self.offset, bounds.top, self.width, bounds.height());
        pass.clipped_cached_text(text, format, &line, brush);
    }
}

struct WidgetCanvas<'a, 'b> {
    pass: &'a canvas::DrawPass<'b>,
    painter: &'a Painter,
    brushes: [&'a windows::canvas::Brush; WIDGET_BRUSH_COUNT],
    leading_text: Option<(usize, f32)>,
    bold_leading: bool,
    scroll_label: Option<ScrollLabel>,
    motion: ControlMotion,
    palette: &'a style::Palette,
    selection: f32,
    combo: bool,
    scale: f32,
    glass: bool,
}

impl WidgetCanvas<'_, '_> {
    fn frame(&self, bounds: widgets::Bounds, radius: f32) -> RoundedRect {
        let rect = Rect::from(bounds);
        RoundedRect::uniform(canvas::snap_rect(rect, self.scale), radius)
    }

    fn outline(&self, bounds: widgets::Bounds, radius: f32, brush: &windows::canvas::Brush) {
        self.pass.draw_control_outline(self.frame(bounds, radius).rect, radius, brush, self.scale);
    }

    fn color([r, g, b, a]: [f32; 4]) -> ColorF {
        ColorF { r, g, b, a }
    }
}

impl widgets::Canvas for WidgetCanvas<'_, '_> {
    type Error = windows::core::Error;

    fn palette(&self) -> &style::Palette { self.palette }

    fn fill(&mut self, bounds: widgets::Bounds, radius: f32, tone: widgets::Tone) {
        let hover = self.motion.hover.unwrap_or(1.0);
        if let (Tone::Accent, Some(check)) = (tone, self.motion.check) {
            self.fill_between(bounds, radius, Tone::Surface, tone, check);
            return;
        }
        let opacity = match tone {
            Tone::Hover => hover,
            Tone::Selection | Tone::Accent => self.selection,
            _ => 1.0,
        };
        let shape = self.frame(bounds, radius);
        self.pass.fill_highlight(&shape, self.brushes[tone as usize], opacity);
    }

    fn fill_rgb(&mut self, bounds: widgets::Bounds, radius: f32, [r, g, b]: [f32; 3]) -> Result<(), Self::Error> {
        let brush = self.pass.cached_solid_brush(ColorF { r, g, b, a: 1.0 })?;
        self.pass.fill_rounded_rect(&self.frame(bounds, radius), brush.as_ref());
        Ok(())
    }

    fn fill_rgba(&mut self, bounds: widgets::Bounds, radius: f32, rgba: [f32; 4]) {
        if let Ok(brush) = self.pass.cached_solid_brush(Self::color(rgba)) {
            self.pass.fill_rounded_rect(&self.frame(bounds, radius), brush.as_ref());
        }
    }

    fn translucent_fills(&self) -> bool { self.glass }

    fn fill_between(
        &mut self,
        bounds: widgets::Bounds,
        radius: f32,
        from: widgets::Tone,
        to: widgets::Tone,
        progress: f32,
    ) {
        self.fill_rgba(bounds, radius, from.blend(to, self.palette, self.glass, progress));
    }

    fn stroke_between(
        &mut self,
        bounds: widgets::Bounds,
        radius: f32,
        thickness: f32,
        from: widgets::Tone,
        to: widgets::Tone,
        progress: f32,
    ) {
        self.stroke_rgba(bounds, radius, thickness, from.blend(to, self.palette, self.glass, progress));
    }

    fn stroke(&mut self, bounds: widgets::Bounds, radius: f32, _thickness: f32, tone: widgets::Tone) {
        self.outline(bounds, radius, self.brushes[tone as usize]);
    }

    fn stroke_rgb(
        &mut self,
        bounds: widgets::Bounds,
        radius: f32,
        _thickness: f32,
        [r, g, b]: [f32; 3],
    ) -> Result<(), Self::Error> {
        let brush = self.pass.cached_solid_brush(ColorF { r, g, b, a: 1.0 })?;
        self.outline(bounds, radius, &brush);
        Ok(())
    }

    fn stroke_rgba(&mut self, bounds: widgets::Bounds, radius: f32, _thickness: f32, rgba: [f32; 4]) {
        if let Ok(brush) = self.pass.cached_solid_brush(Self::color(rgba)) {
            self.outline(bounds, radius, &brush);
        }
    }

    fn elevation_border(
        &mut self,
        bounds: widgets::Bounds,
        radius: f32,
        kind: style::ElevationKind,
        hover: f32,
        press: f32,
    ) {
        let gradient = self.palette.elevation_gradient(kind, hover, press);
        let stable = kind == style::ElevationKind::TextField
            || (matches!(hover, 0.0 | 1.0) && matches!(press, 0.0 | 1.0));
        self.pass.draw_elevation_border(
            &self.frame(bounds, radius),
            gradient,
            stable,
            1.0 / self.scale,
        );
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, rgba: [f32; 4]) {
        if let Ok(brush) = self.pass.cached_solid_brush(Self::color(rgba)) {
            self.pass.fill_ellipse(
                &Ellipse::circle(Vector2::new(cx, cy), radius),
                brush.as_ref(),
            );
        }
    }

    fn stroke_circle(&mut self, cx: f32, cy: f32, radius: f32, _thickness: f32, rgba: [f32; 4]) {
        if let Ok(brush) = self.pass.cached_solid_brush(Self::color(rgba)) {
            self.pass.draw_ellipse(
                &Ellipse::circle(Vector2::new(cx, cy), radius),
                brush.as_ref(),
                1.0 / self.scale,
            );
        }
    }

    fn icon_transformed(
        &mut self,
        bounds: widgets::Bounds,
        glyph: &str,
        tone: widgets::Tone,
        dx: f32,
        dy: f32,
        radians: f32,
    ) {
        let rect = Rect::from_xywh(bounds.x + dx, bounds.y + dy, bounds.width, bounds.height);
        let brush = self.brushes[tone as usize];
        if radians.abs() > 0.001 {
            self.pass.rotated_icon(glyph, &self.painter.formats[4], &rect, brush, radians);
        } else {
            self.pass.clipped_icon(glyph, &self.painter.formats[4], &rect, brush);
        }
    }

    fn text(&mut self, bounds: widgets::Bounds, label: &str, alignment: widgets::Alignment, tone: widgets::Tone) {
        let mut bounds = Rect::from(bounds);
        let brush = self.brushes[tone as usize];
        match alignment {
            widgets::Alignment::Center => self.pass.clipped_cached_text(label, &self.painter.button_format, &bounds, brush),
            widgets::Alignment::SelectedCenter => self.pass.clipped_cached_text(label, &self.painter.selected_button_format, &bounds, brush),
            widgets::Alignment::Pill => {
                let opacity = if tone == Tone::Muted { 0.86 } else { 1.0 };
                canvas::with_brush_opacity(brush, opacity, || {
                    self.pass.clipped_cached_text(label, &self.painter.formats[Tokens::NEUTRAL_BADGE], &bounds, brush);
                });
            }
            widgets::Alignment::Leading => {
                let format = if let Some((format, width)) = self.leading_text {
                    bounds.right = (bounds.right - width).max(bounds.left + 1.0);
                    &self.painter.formats[format]
                } else if self.bold_leading {
                    &self.painter.selected_nav_format
                } else {
                    &self.painter.formats[Tokens::CONTROL_TEXT]
                };
                if let Some(scroll) = self.scroll_label {
                    scroll.draw(self.pass, bounds, label, format, brush);
                } else {
                    self.pass.clipped_cached_text(label, format, &bounds, brush);
                }
            }
            widgets::Alignment::Icon => {
                let format = &self.painter.formats[4];
                if let Some(progress) = self.motion.disclosure
                    && matches!(label, style::CHEVRON_RIGHT | style::CHEVRON_DOWN | style::CHEVRON_UP)
                {
                    let (glyph, length) = if self.combo {
                        (style::CHEVRON_DOWN, std::f32::consts::PI)
                    } else {
                        (style::CHEVRON_RIGHT, std::f32::consts::FRAC_PI_2)
                    };
                    self.pass.rotated_icon(glyph, format, &bounds, brush, progress * length);
                } else {
                    let opacity = if label == style::CHECK_MARK { self.motion.check.unwrap_or(1.0) } else { 1.0 };
                    canvas::with_brush_opacity(brush, opacity, || {
                        self.pass.clipped_icon(label, format, &bounds, brush);
                    });
                }
            }
            widgets::Alignment::ActionIcon => {
                let label = if label == style::DRAG_HANDLE_ICON {
                    let layout = self
                        .painter
                        .drag_handle
                        .get_or_init(|| fonts::drag_handle_layout(20.0));
                    if layout.as_ref().is_some_and(|layout| {
                        self.pass
                            .clipped_native_icon(layout, &bounds, brush)
                            .is_ok()
                    }) {
                        return;
                    }
                    style::DRAG_HANDLE_FALLBACK
                } else {
                    label
                };
                self.pass.clipped_icon(label, &self.painter.formats[5], &bounds, brush);
            }
            widgets::Alignment::Supporting => self.pass.clipped_cached_text(label, &self.painter.formats[6], &bounds, brush),
        }
    }

}

struct CachedPreview {
    context: ID2D1DeviceContext,
    material: Backdrop,
    dark: bool,
    brush: canvas::BitmapBrush,
    wallpaper: std::sync::Arc<preview::Wallpaper>,
    pixels: Vec<u8>,
}

pub(super) struct Painter {
    frame_cache: RefCell<canvas::FrameCache>,
    preview: RefCell<Option<CachedPreview>>,
    brushes: RefCell<super::super::canvas::Brushes<{ WINDOW_BRUSH_COUNT + WIDGET_BRUSH_COUNT }>>,
    icon_bitmap: RefCell<Option<(ID2D1DeviceContext, windows::canvas::Bitmap)>>,
    #[cfg(test)]
    icon_uploads: std::cell::Cell<usize>,
    formats: [windows::canvas::TextFormat; Tokens::STATUS_PILL_NEUTRAL + 1],
    button_format: windows::canvas::TextFormat,
    selected_button_format: windows::canvas::TextFormat,
    selected_nav_format: windows::canvas::TextFormat,
    new_group_format: windows::canvas::TextFormat,
    font_preview_formats: RefCell<HashMap<String, windows::canvas::TextFormat>>,
    drag_handle:
        std::cell::OnceCell<Option<windows::Win32::Graphics::DirectWrite::IDWriteTextLayout>>,
}
impl Drop for Painter {
    fn drop(&mut self) {
        super::components::release_text_metrics();
        crate::pane::menu_idle::request_trim();
    }
}

fn paint_brand(t: &canvas::DrawPass<'_>, card: Rect, width: f32, dark: bool, px: f32, motion: motions::BrandFrame) -> windows::core::Result<()> {
    use windows_numerics::Vector2 as Point;
    use style::ElevationGradient;
    let wash = ElevationGradient {
        top: [0.05, 0.76, 0.71, if dark { 0.12 } else { 0.09 }],
        mid: [0.09, 0.65, 0.79, 0.055],
        bottom: [0.14, 0.49, 0.89, if dark { 0.21 } else { 0.13 }],
        stop: 0.48,
    };
    t.fill_linear_gradient_rounded_rect(&RoundedRect::uniform(card, Tokens::CARD_RADIUS), wash,
        Point::new(card.left, card.top), Point::new(card.right, card.top));

    if width <= 0.0 { return Ok(()); }
    let edge = t.cached_solid_brush(ColorF::new(1.0, 1.0, 1.0, if dark { 0.25 } else { 0.60 }))?;
    let _clip = t.clip(&Rect::from_xywh(card.left, card.top + px, card.right - card.left, card.bottom - card.top - 2.0 * px));
    let angle = (width / 410.0).atan();
    for (i, (offset, y, lift, top, bottom)) in [
        (0.64, 14.0, 5.0, [0.37, 1.0, 0.85, 0.58], [0.04, 0.68, 0.68, 0.05]),
        (0.44, -18.0, -6.0, [0.09, 0.95, 0.82, 0.68], [0.0, 0.69, 0.76, 0.12]),
        (0.22, 20.0, 9.0, [0.33, 0.87, 1.0, 0.65], [0.07, 0.41, 0.90, 0.08]),
    ].into_iter().enumerate() {
        let x = card.right - width * offset + (i as f32 - 1.0) * width * 0.016 * motion.hover;
        let rest = card.top + y - lift * motion.hover;
        let y = rest + motion.slide[i] * (card.bottom + width * 0.11 - rest);
        let _rotation = t.rotated(x, y, angle);
        let pane = Rect::from_xywh(x - width * 0.17, y, width * 0.34, 158.0);
        let gradient = ElevationGradient { top, mid: [0.0, 0.63, 0.78, 0.28], bottom, stop: 0.54 };
        let shape = RoundedRect::uniform(pane, 18.0);
        t.fill_linear_gradient_rounded_rect(&shape, gradient, Point::new(x, pane.top), Point::new(x, pane.bottom));
        if let Some(sweep) = motion.sweep {
            // Move only the gradient endpoints, so every frame reuses the same cached brush.
            let shine = ElevationGradient {
                top: [1.0, 1.0, 1.0, 0.0], mid: [1.0, 1.0, 1.0, 0.24],
                bottom: [1.0, 1.0, 1.0, 0.0], stop: 0.5,
            };
            let band = (pane.right - pane.left) * 0.85;
            let progress = sweep * 2.0 - i as f32 * 0.5;
            if (0.0..1.0).contains(&progress) {
                let start = pane.left - band + (pane.right - pane.left + band) * progress;
                t.fill_linear_gradient_rounded_rect(&shape, shine, Point::new(start, y), Point::new(start + band, y));
            }
        }
        t.draw_rounded_rect(&shape, edge.as_ref(), px);
    }
    Ok(())
}

impl Painter {
    pub(super) fn new() -> windows::core::Result<Self> {
        use windows::canvas::{TextAlignment::{Center, Leading, Trailing}, WordWrapping::{NoWrap, Wrap}};

        let family = super::super::fonts::family();
        let label = |size, weight, alignment, wrapping| {
            canvas::label_format(&family, size, weight, alignment, wrapping, None)
        };
        let icon = fonts::icon_format;
        // Scene labels index this table by Tokens. Roles that differ only in
        // color can share the same immutable DirectWrite format.
        let inline = label(12.0, 400, Leading, NoWrap)?;
        let status = label(14.0, 600, Leading, Wrap)?;
        let status_pill = label(12.0, 600, Leading, NoWrap)?;
        let formats = [
            inline.clone(),
            label(14.0, 400, Leading, Wrap)?,
            label(20.0, 600, Leading, NoWrap)?,
            label(26.0, 600, Leading, NoWrap)?,
            icon(Style::ICON)?,
            icon(Style::NAV_ICON)?,
            label(12.0, 400, Leading, Wrap)?,
            label(Slider::VALUE_SIZE, Slider::VALUE_WEIGHT.0, Center, NoWrap)?,
            label(Style::NAV_HEADING, 600, Leading, NoWrap)?,
            label(Style::TEXT_SIZE, 400, Leading, NoWrap)?,
            status.clone(), // STATUS_GOOD
            status.clone(), // STATUS_ERROR
            label(widgets::NeutralPill::TEXT_SIZE, widgets::NeutralPill::TEXT_WEIGHT, Center, NoWrap)?,
            label(13.0, 400, Leading, NoWrap)?,
            canvas::glyph_format(fonts::icon_family(), 12.0, Center)?, // Native caption buttons
            label(Tokens::SECTION_TITLE_SIZE, 600, Leading, Wrap)?,
            label(12.0, 400, Trailing, NoWrap)?,
            label(SectionHeader::TITLE_SIZE, SectionHeader::TITLE_WEIGHT.0, Leading, Wrap)?,
            status, // FORM_SECTION
            label(18.0, 400, Leading, NoWrap)?,
            inline.clone(), // STATUS_GOOD_SMALL
            inline, // STATUS_ERROR_SMALL
            label(12.0, 500, Leading, NoWrap)?,
            label(12.0, 500, Center, NoWrap)?,
            status_pill.clone(), // STATUS_PILL_GOOD
            status_pill.clone(), // STATUS_PILL_ACCENT
            status_pill.clone(), // STATUS_PILL_ERROR
            status_pill, // STATUS_PILL_NEUTRAL
        ];
        Ok(Self {
            frame_cache: Default::default(),
            preview: RefCell::new(None),
            brushes: Default::default(),
            icon_bitmap: RefCell::new(None),
            #[cfg(test)]
            icon_uploads: std::cell::Cell::new(0),
            formats,
            button_format: label(Style::TEXT_SIZE, 400, Center, NoWrap)?,
            selected_button_format: label(Style::TEXT_SIZE, 500, Center, NoWrap)?,
            selected_nav_format: label(Style::TEXT_SIZE, 500, Leading, NoWrap)?,
            new_group_format: label(Style::TEXT_SIZE, DestinationChange::NEW_GROUP_WEIGHT.0, Leading, NoWrap)?,
            font_preview_formats: RefCell::new(HashMap::new()),
            drag_handle: std::cell::OnceCell::new(),
        })
    }
    fn font_preview_format(&self, family: &str) -> Option<windows::canvas::TextFormat> {
        let mut cache = self.font_preview_formats.borrow_mut();
        if let Some(format) = cache.get(family) {
            return Some(format.clone());
        }
        let format = windows::canvas::TextFormat::with_weight(
            family,
            13.0,
            windows::canvas::FontWeight::NORMAL,
        )
        .ok()?
        .with_paragraph_alignment(windows::canvas::ParagraphAlignment::Center)
        .with_alignment(windows::canvas::TextAlignment::Trailing)
        .with_word_wrapping(windows::canvas::WordWrapping::NoWrap);
        let _ = super::super::canvas::ellipsis(&format);
        if cache.len() >= 128 {
            cache.clear();
        }
        cache.insert(family.to_owned(), format.clone());
        Some(format)
    }
    pub(super) fn label_width(&self, text: &str) -> windows::core::Result<f32> {
        let layout = windows::canvas::TextLayout::new(
            text,
            &self.formats[1],
            4096.0,
            64.0,
        )?;
        Ok(layout.metrics().width)
    }
    #[cfg(test)]
    pub(super) fn paint(
        &self, t: &ID2D1DeviceContext, s: &Scene, width: f32, height: f32,
        scale: f32, dark: bool, native: bool, hover: Option<usize>, focus: Option<usize>,
        toggles: &HashMap<usize, f32>,
    ) -> windows::core::Result<()> {
        self.paint_animated(t, s, width, height, scale, dark, native, hover, focus, toggles, &MotionFrame::default(), false)
    }

    pub(super) fn paint_animated(
        &self,
        t: &ID2D1DeviceContext,
        s: &Scene,
        width: f32,
        height: f32,
        scale: f32,
        dark: bool,
        native: bool,
        hover: Option<usize>,
        focus: Option<usize>,
        toggles: &std::collections::HashMap<usize, f32>,
        motion: &MotionFrame,
        composition_clip: bool,
    ) -> windows::core::Result<()> {
        {
            let context = t;
            if s.app_icon.is_none() && s.caption_icon.is_none() && s.previews.is_empty() {
                self.icon_bitmap.borrow_mut().take();
            }
            if s.previews.is_empty() {
                self.preview.borrow_mut().take();
            }
            if !s.fixed_list() {
                self.font_preview_formats.borrow_mut().clear();
            }
            let row_font_sample = if s.has_fixed_list_rows() {
                Some(compact_font_sample(crate::i18n::text("font-preview")))
            } else {
                None
            };
            let mut brushes = self.brushes.borrow_mut();
            canvas::draw_cached(t, scale, &self.frame_cache, |t| {
                let palette = components::Palette::for_theme(dark);
                let bg = color(palette.background);
                let base = s.material.kind().window_backdrop(dark);
                let mut chrome = super::super::theme::material_chrome(base, dark);
                if !native {
                    chrome.card = color(palette.card);
                } else if dark {
                    // WinUI 3 CardBackgroundFillColorDefault: subtle luminous white
                    // overlay so Mica, MicaAlt, Acrylic, LiquidGlass and Solid each
                    // keep their true backdrop character without milky gray cards.
                    let card_alpha = match base {
                        Backdrop::LiquidGlass => 0.055,
                        Backdrop::Acrylic => 0.062,
                        Backdrop::Mica => 0.052,
                        Backdrop::MicaAlt => 0.068,
                        _ => 0.058,
                    };
                    chrome.card = ColorF::new(1.0, 1.0, 1.0, card_alpha);
                } else {
                    // Preserve distinct material translucency across light Acrylic,
                    // Mica, MicaAlt, LiquidGlass and Solid while keeping crisp contrast.
                    let card_alpha = match base {
                        Backdrop::LiquidGlass => 0.56,
                        Backdrop::Acrylic => 0.64,
                        Backdrop::Mica => 0.72,
                        Backdrop::MicaAlt => 0.80,
                        _ => 0.86,
                    };
                    chrome.card = ColorF { a: card_alpha, ..color(palette.card) };
                }
                chrome.card_border = WidgetCanvas::color(palette.card_border_rgba(native));
                let [nav_selection, nav_hover, nav_selection_hover] =
                    components::navigation_colors(base, dark);
                let page_alpha = if !native {
                    1.0
                } else {
                    match (base, dark) {
                        (Backdrop::LiquidGlass, true) => 0.05,
                        (Backdrop::Acrylic, true) => 0.09,
                        (Backdrop::Mica, true) => 0.08,
                        (Backdrop::MicaAlt, true) => 0.13,
                        (_, true) => 0.10,
                        (Backdrop::LiquidGlass, false) => 0.24,
                        (Backdrop::Acrylic, false) => 0.36,
                        (Backdrop::Mica, false) => 0.44,
                        (Backdrop::MicaAlt, false) => 0.52,
                        (_, false) => 0.50,
                    }
                };
                let window_colors = [
                    chrome.card,
                    chrome.card_border,
                    nav_selection,
                    nav_hover,
                    nav_selection_hover,
                    ColorF {
                        a: page_alpha,
                        ..color(palette.page_background)
                    },
                    WidgetCanvas::color(palette.divider()),
                    WidgetCanvas::color(palette.page_border()),
                    WidgetCanvas::color(palette.specimen_fill()),
                ];
                // Use unified Fluent 2 translucent control overlays on every native
                // composition backdrop, including Solid, so Solid never drops to a
                // mismatched opaque-control aesthetic.
                let glass = native;
                let colors = std::array::from_fn(|index| {
                    if index < WINDOW_BRUSH_COUNT {
                        window_colors[index]
                    } else {
                        WidgetCanvas::color(Tone::ALL[index - WINDOW_BRUSH_COUNT].rgba(&palette, glass))
                    }
                });
                let brushes = brushes.get(context, t, colors)?;
                let [
                    card, card_border, nav_selected, nav_hovered, nav_selected_hovered,
                    page_background, divider, page_border, specimen_fill,
                ] = std::array::from_fn(|index| &brushes[index]);
                let widget_brushes: [_; WIDGET_BRUSH_COUNT] = std::array::from_fn(|index| &brushes[WINDOW_BRUSH_COUNT + index]);
                let widget_canvas = WidgetCanvas {
                    pass: t, painter: self, brushes: widget_brushes, leading_text: None,
                    bold_leading: false, scroll_label: None, motion: ControlMotion::default(), palette: &palette,
                    selection: 1.0, combo: false, scale, glass,
                };
                t.clear(if native {
                    ColorF {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.0,
                    }
                } else {
                    bg
                });
                let page_left = if s.navigation_viewport.is_some() {
                    s.content_left - Tokens::MARGIN
                } else {
                    0.0
                };
                let page_top = s.content_top.min(height);
                let pass = PaintPass {
                    context, scene: s, canvas: widget_canvas, width, height, dark,
                    hover, focus, toggles, motion, row_font_sample: row_font_sample.as_deref(),
                    fixed_list: s.fixed_list(), page_left, page_top,
                    card, card_border, nav_selected, nav_hovered, nav_selected_hovered,
                    page_background, divider, page_border, specimen_fill,
                };
                pass.background();
                pass.navigation()?;
                pass.content()?;
                pass.overlay(base, composition_clip)
            })
        }
    }
}


mod layers;
mod controls;

/// References for one `draw_cached` invocation. The brush cache outlives
/// the pass. Each control starts with a fresh copy of the widget defaults.
struct PaintPass<'a, 'b> {
    context: &'a ID2D1DeviceContext,
    scene: &'a Scene,
    canvas: WidgetCanvas<'a, 'b>,
    width: f32,
    height: f32,
    dark: bool,
    hover: Option<usize>,
    focus: Option<usize>,
    toggles: &'a HashMap<usize, f32>,
    motion: &'a MotionFrame,
    row_font_sample: Option<&'a str>,
    fixed_list: bool,
    page_left: f32,
    page_top: f32,
    card: &'a windows::canvas::Brush,
    card_border: &'a windows::canvas::Brush,
    nav_selected: &'a windows::canvas::Brush,
    nav_hovered: &'a windows::canvas::Brush,
    nav_selected_hovered: &'a windows::canvas::Brush,
    page_background: &'a windows::canvas::Brush,
    divider: &'a windows::canvas::Brush,
    page_border: &'a windows::canvas::Brush,
    specimen_fill: &'a windows::canvas::Brush,
}

fn color(v: u32) -> ColorF {
    ColorF {
        r: ((v >> 16) & 255) as f32 / 255.0,
        g: ((v >> 8) & 255) as f32 / 255.0,
        b: (v & 255) as f32 / 255.0,
        a: 1.0,
    }
}

impl PaintPass<'_, '_> {
    fn brush(&self, tone: Tone) -> &windows::canvas::Brush {
        self.canvas.brushes[tone as usize]
    }

    fn snap(&self, v: f32) -> f32 {
        (v * self.canvas.scale).round() / self.canvas.scale
    }

    fn inset_rr(&self, rect: Rect, radius: f32, thickness: f32) -> RoundedRect {
        canvas::inside_edge(canvas::snap_rect(rect, self.canvas.scale), radius, thickness)
    }

    // Drop the opacity layer before its clip, in reverse order of creation.
    fn layers(&self, bounds: Rect, opacity: f32) -> (Option<canvas::OpacityLayer<'_>>, canvas::Clip<'_>) {
        let clip = self.canvas.pass.clip(&bounds);
        let opacity = self.canvas.pass.opacity_layer(&bounds, opacity);
        (opacity, clip)
    }

    fn navigation_clip(&self, active: bool) -> Option<canvas::Clip<'_>> {
        self.scene.navigation_viewport.filter(|_| active).map(|rect| self.canvas.pass.clip(&rect))
    }

    fn content_clip(&self, active: bool) -> Option<canvas::Clip<'_>> {
        self.scene.viewport.filter(|_| active).map(|rect| self.canvas.pass.clip(&rect))
    }

    fn clip_item(&self, bounds: &Rect) -> bool {
        bounds.left >= self.scene.content_left && !self.fixed_list
    }

    fn clip_control(&self, control: &Control) -> bool {
        control.bounds.left >= self.scene.content_left && !self.scene.fixed_control(control)
            && (!self.fixed_list || Scene::list_row(control))
    }

    fn clip_text(&self, bounds: &Rect, size: usize) -> bool {
        size != Tokens::CAPTION_TEXT && self.clip_item(bounds)
    }
}

fn compact_font_sample(preview: &str) -> String {
    let trimmed = preview.trim();
    if let (Some((head, _)), Some((_, tail))) = (trimmed.split_once('·'), trimmed.rsplit_once("  ")) {
        let head = head.trim();
        let tail = tail.trim();
        if !head.is_empty() && !tail.is_empty() {
            return format!("{head}  {tail}");
        }
    }
    trimmed.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn description_tips_match_directwrite_trimming_without_moving_controls() {
        let _sta = crate::pane::test_support::apartment();
        let painter = Painter::new().unwrap();
        let mut scene = Scene::empty(Backdrop::Mica, 24.0, 0.0);
        let mut form = SettingsForm::new(&mut scene, 520.0, "");
        let long = "保持右侧控件的位置不变。".repeat(12);
        let multiline = format!("First line\r\n{long}");
        for description in ["Short", &long, &multiline] {
            form.combo("Mode", description, "System", Action::Page(1));
        }
        for (i, original) in ["Short", &long, &multiline].into_iter().enumerate() {
            let card = scene.cards[i];
            let control = scene.controls[i].bounds;
            let (bounds, label, style) = &scene.text[2 * i + 1];
            assert_eq!(card.height(), scene.cards[0].height());
            assert_eq!(control.left, scene.controls[0].bounds.left);
            assert_eq!(control.top - card.top, scene.controls[0].bounds.top - scene.cards[0].top);
            assert!(control.left > bounds.right && control.top < bounds.top);
            let layout = windows::canvas::TextLayout::new(
                label, &painter.formats[*style], bounds.width(), bounds.height(),
            ).unwrap();
            let trimmed = crate::pane::test_support::single_line_trimmed(&layout);
            assert_eq!(trimmed, i != 0);
            let tip = scene.description_tip(bounds.left + 1.0, bounds.top + 1.0);
            assert_eq!(tip.map(|(_, text)| text), trimmed.then_some(original));
            assert!(scene.description_tip(control.left + 1.0, control.top + 1.0).is_none());
        }
    }

    #[test]
    fn settings_icon_upload_is_reused_and_released_when_not_visible() {
        let _sta = crate::pane::test_support::apartment();
        let device = crate::pane::native_graphics::GpuDevice::new_warp().unwrap();
        let first = super::super::super::canvas::Offscreen::new(&device, 800, 600).unwrap();
        let second = super::super::super::canvas::Offscreen::new(&device, 800, 600).unwrap();
        let painter = Painter::new().unwrap();
        let mut scene = scene(800.0, 600.0, 0, true,
            (PanelTheme::System, Backdrop::Acrylic), Default::default());
        scene.app_icon = Some(Rect::from_xywh(300.0, 100.0, 64.0, 64.0));
        let paint = |target, scene: &Scene, dark| painter.paint(target, scene, 800.0, 600.0,
            1.0, dark, false, None, None, &Default::default()).unwrap();
        paint(&first.target, &scene, false);
        let pixels = first.pixels().unwrap();
        paint(&first.target, &scene, false);
        assert_eq!(first.pixels().unwrap(), pixels);
        paint(&first.target, &scene, true);
        assert_eq!(painter.icon_uploads.get(), 1);
        paint(&second.target, &scene, false);
        assert_eq!(painter.icon_uploads.get(), 2);
        assert_eq!(second.pixels().unwrap(), pixels);
        scene.app_icon = None;
        // The preview can be the only remaining consumer of the app icon.
        scene.previews = vec![(
            Rect::from_xywh(300.0, 100.0, preview::WIDTH, preview::HEIGHT),
            Backdrop::Acrylic,
        )];
        paint(&second.target, &scene, false);
        paint(&second.target, &scene, false);
        assert_eq!(painter.icon_uploads.get(), 2);
        assert!(painter.preview.borrow().is_some());
        scene.previews.clear();
        paint(&second.target, &scene, false);
        assert!(painter.icon_bitmap.borrow().is_none());
        assert!(painter.preview.borrow().is_none());
    }
}
