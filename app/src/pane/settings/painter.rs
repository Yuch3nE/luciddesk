//! Shared rendering for the explicit settings control types.
use super::*;
use super::super::control_style as style;
use super::motions::{ControlMotion, MotionFrame};
use luciddesk_window::controls as widgets;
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

struct WidgetCanvas<'a, 'b> {
    pass: &'a canvas::DrawPass<'b>,
    painter: &'a Painter,
    brushes: [&'a windows::canvas::Brush; WIDGET_BRUSH_COUNT],
    leading_text: Option<(usize, f32)>,
    bold_leading: bool,
    motion: ControlMotion,
    palette: &'a style::Palette,
    selection: f32,
    combo: bool,
    scale: f32,
    glass: bool,
}

impl WidgetCanvas<'_, '_> {
    fn tone_color(tone: Tone, palette: &style::Palette, glass: bool) -> ColorF {
        let [r, g, b] = style::Palette::unpack_rgb(tone.rgb(palette));
        if !glass {
            return ColorF { r, g, b, a: 1.0 };
        }
        let dark = palette.dark;
        let neutral = |alpha: f32| if dark {
            ColorF { r: 1.0, g: 1.0, b: 1.0, a: alpha }
        } else {
            ColorF { r: 0.0, g: 0.0, b: 0.0, a: alpha }
        };
        match tone {
            Tone::Surface if dark => neutral(0.065),
            Tone::Surface => ColorF { r: 1.0, g: 1.0, b: 1.0, a: 0.74 },
            Tone::Hover if dark => neutral(0.095),
            // Keep light-mode hover brighter and higher opacity than rest so
            // dark wallpapers showing through Acrylic/LiquidGlass never muddy controls.
            Tone::Hover => ColorF { r: 0.965, g: 0.973, b: 0.980, a: 0.86 },
            Tone::Selection => neutral(if dark { 0.088 } else { 0.06 }),
            Tone::DisabledSurface if dark => neutral(0.043),
            Tone::DisabledSurface => ColorF { r: 0.976, g: 0.976, b: 0.976, a: 0.42 },
            Tone::Border => neutral(0.08),
            Tone::HoverBorder => neutral(if dark { 0.13 } else { 0.15 }),
            Tone::DisabledBorder => neutral(0.05),
            _ => ColorF { r, g, b, a: 1.0 },
        }
    }

    fn mix_tone(&self, from: Tone, to: Tone, progress: f32) -> ColorF {
        let a = Self::tone_color(from, self.palette, self.glass);
        let b = Self::tone_color(to, self.palette, self.glass);
        let t = progress.clamp(0.0, 1.0);
        let mix = |x: f32, y: f32| x + (y - x) * t;
        ColorF { r: mix(a.r, b.r), g: mix(a.g, b.g), b: mix(a.b, b.b), a: mix(a.a, b.a) }
    }

    fn frame(&self, bounds: widgets::Bounds, radius: f32) -> RoundedRect {
        let rect = Rect::from_xywh(bounds.x, bounds.y, bounds.width, bounds.height);
        RoundedRect::uniform(canvas::snap_rect(rect, self.scale), radius)
    }

    // The settings palette uses a single physical pixel for widget borders.
    fn outline(&self, bounds: widgets::Bounds, radius: f32, brush: &windows::canvas::Brush) {
        let stroke = 1.0 / self.scale;
        let edge = canvas::inside_edge(self.frame(bounds, radius).rect, radius, stroke);
        self.pass.draw_rounded_rect(&edge, brush, stroke);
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
        let blend = if tone == Tone::Accent && self.motion.check.is_some() {
            self.motion.check.map(|check| (Tone::Surface, tone, check))
        } else {
            None
        };
        if let Some((from, to, progress)) = blend {
            self.fill_rgba(bounds, radius, {
                let c = self.mix_tone(from, to, progress);
                [c.r, c.g, c.b, c.a]
            });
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
        let brush = canvas_result(self.pass.cached_solid_brush(ColorF { r, g, b, a: 1.0 }))?;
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
        let c = self.mix_tone(from, to, progress);
        self.fill_rgba(bounds, radius, [c.r, c.g, c.b, c.a]);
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
        let c = self.mix_tone(from, to, progress);
        self.stroke_rgba(bounds, radius, thickness, [c.r, c.g, c.b, c.a]);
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
        let brush = canvas_result(self.pass.cached_solid_brush(ColorF { r, g, b, a: 1.0 }))?;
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
        let mut bounds = Rect::from_xywh(bounds.x, bounds.y, bounds.width, bounds.height);
        let brush = self.brushes[tone as usize];
        match alignment {
            widgets::Alignment::Center => self.pass.clipped_cached_text(label, &self.painter.button_format, &bounds, brush),
            widgets::Alignment::SelectedCenter => self.pass.clipped_cached_text(label, &self.painter.selected_button_format, &bounds, brush),
            widgets::Alignment::Badge => self.pass.clipped_cached_text(label, &self.painter.formats[Tokens::TITLE_BADGE], &bounds, brush),
            widgets::Alignment::Leading => {
                let format = if let Some((format, width)) = self.leading_text {
                    bounds.right = (bounds.right - width).max(bounds.left + 1.0);
                    &self.painter.formats[format]
                } else if self.bold_leading {
                    &self.painter.selected_nav_format
                } else {
                    &self.painter.formats[Tokens::CONTROL_TEXT]
                };
                self.pass.clipped_cached_text(label, format, &bounds, brush);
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
                let label = if label == fonts::DRAG_HANDLE_ICON {
                    let font = self.painter.drag_handle.get_or_init(|| fonts::DragHandleFont::new(20.0).ok());
                    if font.as_ref().is_some_and(|font| {
                        self.pass.clipped_native_icon(&font.layout, &bounds, brush).is_ok()
                    }) {
                        return;
                    }
                    fonts::DRAG_HANDLE_FALLBACK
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
    formats: [windows::canvas::TextFormat; Tokens::NEUTRAL_BADGE + 1],
    button_format: windows::canvas::TextFormat,
    selected_button_format: windows::canvas::TextFormat,
    selected_nav_format: windows::canvas::TextFormat,
    new_group_format: windows::canvas::TextFormat,
    font_preview_formats: RefCell<HashMap<String, windows::canvas::TextFormat>>,
    drag_handle: std::cell::OnceCell<Option<fonts::DragHandleFont>>,
}
impl Drop for Painter {
    fn drop(&mut self) {
        super::components::release_text_metrics();
        crate::pane::menu_idle::request_trim();
    }
}

impl Painter {
    pub(super) fn new() -> windows::core::Result<Self> {
        use windows::canvas::{TextAlignment::{Center, Leading, Trailing}, WordWrapping::{NoWrap, Wrap}};

        let family = super::super::fonts::family();
        let label = |size, weight, alignment, wrapping| {
            canvas::label_format(&family, size, weight, alignment, wrapping, None)
        };
        let icon = |size| {
            canvas::label_format(super::super::fonts::icon_family(), size, 400, Center, NoWrap, None)
        };
        // Scene labels index this table by Tokens. Roles that differ only in
        // color can share the same immutable DirectWrite format.
        let inline = label(12.0, 400, Leading, NoWrap)?;
        let status = label(14.0, 600, Leading, Wrap)?;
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
            label(widgets::TitleBadge::TEXT_SIZE, 400, Leading, Wrap)?,
            label(13.0, 400, Leading, NoWrap)?,
            icon(12.0)?,
            label(Tokens::SECTION_TITLE_SIZE, 600, Leading, Wrap)?,
            label(12.0, 400, Trailing, NoWrap)?,
            label(SectionHeader::TITLE_SIZE, SectionHeader::TITLE_WEIGHT.0, Leading, Wrap)?,
            status, // FORM_SECTION
            label(18.0, 400, Leading, NoWrap)?,
            inline.clone(), // STATUS_GOOD_SMALL
            inline, // STATUS_ERROR_SMALL
            label(12.0, 500, Leading, NoWrap)?,
            label(12.0, 500, Center, NoWrap)?,
            label(11.0, 500, Center, NoWrap)?,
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
        let layout = canvas_result(windows::canvas::TextLayout::new(
            text,
            &self.formats[1],
            4096.0,
            64.0,
        ))?;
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
                let color = |v: u32| ColorF {
                    r: ((v >> 16) & 255) as f32 / 255.0,
                    g: ((v >> 8) & 255) as f32 / 255.0,
                    b: (v & 255) as f32 / 255.0,
                    a: 1.0,
                };
                let palette = components::Palette::for_theme(dark);
                let bg = color(palette.background);
                let base = settings_backdrop(s.material, dark);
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
                        WidgetCanvas::tone_color(
                            Tone::ALL[index - WINDOW_BRUSH_COUNT],
                            &palette,
                            glass,
                        )
                    }
                });
                let brushes = canvas_result(brushes.get(context, t, colors))?;
                let [
                    card, card_border, nav_selected, nav_hovered, nav_selected_hovered,
                    page_background, divider, page_border, specimen_fill,
                ] = std::array::from_fn(|index| &brushes[index]);
                let widget_brushes: [_; WIDGET_BRUSH_COUNT] = std::array::from_fn(|index| &brushes[WINDOW_BRUSH_COUNT + index]);
                let brush = |tone: Tone| widget_brushes[tone as usize];
                let (ink, muted, disabled, accent, button, button_hover, red, green) = (
                    brush(Tone::Ink), brush(Tone::Muted), brush(Tone::Disabled),
                    brush(Tone::Accent), brush(Tone::Surface), brush(Tone::Hover),
                    brush(Tone::Danger), brush(Tone::Success),
                );
                let px = 1.0 / scale;
                let snap = |v: f32| (v * scale).round() / scale;
                let inset_rr = |rect, radius, thickness| {
                    canvas::inside_edge(canvas::snap_rect(rect, scale), radius, thickness)
                };
                let widget_canvas = WidgetCanvas {
                    pass: t, painter: self, brushes: widget_brushes, leading_text: None,
                    bold_leading: false, motion: ControlMotion::default(), palette: &palette,
                    selection: 1.0, combo: false, scale, glass,
                };
                let selected = nav_selected;
                let hovered = nav_hovered;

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
                let right_margin = if s.navigation_viewport.is_some() {
                    Tokens::MARGIN
                } else {
                    s.content_left
                };
                let page_left = if s.navigation_viewport.is_some() {
                    s.content_left - Tokens::MARGIN
                } else {
                    0.0
                };
                let page_top = s.content_top.min(height);
                if s.navigation_viewport.is_some() {
                    let sheet_rect = Rect::from_xywh(
                        page_left,
                        page_top,
                        width - page_left + Tokens::CARD_RADIUS,
                        height - page_top + Tokens::CARD_RADIUS,
                    );
                    let sheet = RoundedRect::uniform(sheet_rect, Tokens::CARD_RADIUS);
                    t.fill_rounded_rect(&sheet, page_background);
                    t.draw_rounded_rect(&inset_rr(sheet_rect, Tokens::CARD_RADIUS, px), page_border, px);
                } else {
                    t.fill_rect(
                        &Rect::from_xywh(0.0, page_top, width, (height - page_top).max(0.0)),
                        page_background,
                    );
                    t.fill_rect(&Rect::from_xywh(0.0, snap(page_top), width, px), page_border);
                }
                if s.footer_height > 0.0 {
                    t.fill_rect(
                        &Rect::from_xywh(
                            s.content_left,
                            snap(height - s.footer_height),
                            (width - s.content_left - right_margin).min(Tokens::MAX_WIDTH),
                            px,
                        ),
                        divider,
                    );
                }
                if let Some((bounds, label)) = &s.footer_status {
                    widgets::InfoBanner::paint(
                        &mut WidgetCanvas { ..widget_canvas },
                        components::widget_bounds(*bounds),
                        label,
                    );
                }
                let paint_app_icon = |bounds: &Rect| -> windows::core::Result<()> {
                    let mut cached = self.icon_bitmap.borrow_mut();
                    if cached.as_ref().is_none_or(|(old, _)| old != context) {
                        *cached = None;
                        // Share the caption, About and material preview texture; the GPU owns
                        // its copy after upload, so no CPU buffer is retained.
                        let icon = crate::app_icon::load(256, 256).map_err(|message| {
                            windows::core::Error::new(windows::Win32::Foundation::E_FAIL, message)
                        })?;
                        let pixels = super::super::assets::icon_pixels(
                            windows::Win32::UI::WindowsAndMessaging::HICON(icon.0),
                        )?;
                        *cached = Some((context.clone(), canvas_result(t.create_bitmap(
                            &pixels.data, pixels.width, pixels.height,
                        ))?));
                        #[cfg(test)]
                        self.icon_uploads.set(self.icon_uploads.get() + 1);
                    }
                    t.draw_bitmap(&cached.as_ref().unwrap().1, bounds, 1.0);
                    Ok(())
                };
                let fixed_list = s.fixed_list();
                let clip_item = |bounds: &Rect| bounds.left >= s.content_left && !fixed_list;
                let clip_control = |control: &Control| {
                    control.bounds.left >= s.content_left && !Scene::fixed_control(control)
                        && (!fixed_list || Scene::list_row(control))
                };
                let clip_text = |bounds: &Rect, size: usize| size != Tokens::CAPTION_TEXT && clip_item(bounds);
                let navigation_clip = |active| s.navigation_viewport.filter(|_| active).map(|rect| t.clip(&rect));
                let content_clip = |active| s.viewport.filter(|_| active).map(|rect| t.clip(&rect));
                let row_clip = |transition: &RuleRowTransition| t.clip(&transition.row.visual_bounds());
                let row_opacity = |transition: &RuleRowTransition| t.opacity_layer(&transition.row.visual_bounds(), transition.opacity);
                let reveal_clip = |region: &RevealRegion| t.clip(&region.bounds);
                let reveal_opacity = |region: &RevealRegion| t.opacity_layer(&region.bounds, region.opacity);
                let floating = s.floating_rule.map(|index| &s.rule_rows[index]);
                let mut grip_canvas = WidgetCanvas { ..widget_canvas };
                let paint_control = |i: usize, c: &Control, raised: bool| -> windows::core::Result<()> {
                    let _navigation_clip = navigation_clip(matches!(c.kind, ControlKind::Navigation(_)));
                    let transition = s.rule_transition(i, |row| &row.controls);
                    let _row_clip = transition.map(row_clip);
                    let _row_opacity = transition.and_then(row_opacity);
                    let reveal = s.reveal_region(i, |region| &region.controls);
                    let _reveal_clip = reveal.map(reveal_clip);
                    let _reveal_opacity = reveal.and_then(reveal_opacity);
                    let interactive = !raised && transition.is_none() && reveal.is_none_or(|region| !region.leaving);
                    let animation = motion.controls.get(&i).copied().filter(|_| interactive).unwrap_or_default();
                    let mut widget_canvas = WidgetCanvas {
                        motion: animation,
                        combo: matches!(c.kind, ControlKind::Combo),
                        ..widget_canvas
                    };
                    let state = widgets::State { enabled: c.enabled || transition.is_some(), active: interactive && (hover == Some(i)
                        || animation.hover.is_some_and(|progress| progress > 0.0)), focused: interactive && focus == Some(i) };
                    let bounds = components::widget_bounds(c.bounds);
                    let hover_amount = animation.hover.unwrap_or(f32::from(u8::from(state.active)));
                    if let ControlKind::Navigation(icon) | ControlKind::Tab(icon) = c.kind {
                        let mut navigation = WidgetCanvas {
                            bold_leading: c.selected && c.enabled,
                            ..widget_canvas
                        };
                        navigation.selection = animation.selection.unwrap_or(1.0);
                        navigation.brushes[Tone::Hover as usize] = nav_hovered;
                        navigation.brushes[Tone::Selection as usize] = if state.active {
                            nav_selected_hovered
                        } else {
                            nav_selected
                        };
                        if !c.selected || matches!(c.kind, ControlKind::Navigation(_)) {
                            navigation.brushes[Tone::AccentInk as usize] = ink;
                        }
                        let indicated = c.selected || animation.selection.is_some_and(|opacity| opacity > 0.0);
                        let item = NavigationItem { icon, selected: indicated };
                        if matches!(c.kind, ControlKind::Navigation(_)) {
                            item.paint_sidebar_with_indicator(
                                &mut navigation,
                                bounds,
                                &c.label,
                                state,
                                motion.nav_indicator.is_none(),
                            );
                        } else {
                            item.paint(&mut navigation, bounds, &c.label, state);
                        }
                        return Ok(());
                    }
                    if matches!(c.kind, ControlKind::Segment) {
                        let select_amount = animation.selection.unwrap_or(f32::from(u8::from(c.selected && c.enabled)));
                        let track = s.segment_tracks.partition_point(|track| track.members.end <= i);
                        let tracked = s.segment_tracks.get(track).is_some_and(|track| track.members.contains(&i));
                        widgets::SegmentedTrack::paint_item(
                            &mut widget_canvas,
                            bounds,
                            &c.label,
                            state,
                            c.selected,
                            select_amount,
                            hover_amount,
                            animation.press,
                            !tracked,
                        );
                        return Ok(());
                    }
                    if matches!(c.action, Action::FontSearch | Action::Classification(classification::Command::Input(_))) {
                        let font_search = matches!(c.action, Action::FontSearch);
                        let focused = if font_search {
                            unsafe {
                                let edit = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus();
                                let owner = windows_sys::Win32::UI::WindowsAndMessaging::GetWindow(edit,
                                    windows_sys::Win32::UI::WindowsAndMessaging::GW_OWNER);
                                !edit.is_null() && windows_sys::Win32::UI::WindowsAndMessaging::GetPropW(owner,
                                    windows_sys::w!("LucidDesk.FontSearch")) == edit
                            }
                        } else { state.focused };
                        let field_state = widgets::State { focused, ..state };
                        if font_search {
                            widgets::SearchField::paint(&mut widget_canvas, bounds, &c.label, c.selected, field_state);
                        } else {
                            widgets::TextField::paint(&mut widget_canvas, bounds, field_state);
                        }
                        return Ok(());
                    }
                    let material = matches!(c.action, Action::Change(Event::Material(_))) && bounds.height >= 80.0;
                    match c.kind {
                        ControlKind::PrimaryButton => {
                            widgets::ButtonKind::Primary.paint_animated(
                                &mut widget_canvas, bounds, &c.label, state, hover_amount, animation.press,
                            );
                            return Ok(());
                        }
                        ControlKind::Button if !c.label.is_empty() && !material => {
                            let button = if c.selected { widgets::ButtonKind::Selected } else { widgets::ButtonKind::Secondary };
                            button.paint_animated(
                                &mut widget_canvas, bounds, &c.label, state, hover_amount, animation.press,
                            );
                            return Ok(());
                        }
                        ControlKind::Combo => {
                            let open = motion.open_dropdown == Some(i);
                            widgets::ComboBox::paint_animated(
                                &mut widget_canvas, bounds, &c.label, state, open, hover_amount, animation.press,
                            );
                            return Ok(());
                        }
                        ControlKind::Checkbox => {
                            let checked = animation.check.map_or(c.selected, |progress| progress > 0.0);
                            widgets::CheckBox::paint_animated(
                                &mut widget_canvas, bounds, &c.label, state, checked, hover_amount, animation.press,
                            );
                            return Ok(());
                        }
                        ControlKind::Toggle => {
                            let selected = c.selected;
                            let progress = toggles.get(&i).copied().filter(|_| state.enabled)
                                .unwrap_or(if selected { 1.0 } else { 0.0 });
                            widgets::Toggle { selected, progress }.paint_animated(
                                &mut widget_canvas, bounds, state, &palette, hover_amount, animation.press,
                            )?;
                            return Ok(());
                        }
                        ControlKind::BackButton => {
                            let icon_left = controls::centered_icon_left(c.bounds, self.label_width(&c.label)?);
                            widgets::BackButton::paint(
                                &mut widget_canvas, bounds, &c.label, icon_left, state, hover_amount, animation.press,
                            );
                            return Ok(());
                        }
                        ControlKind::FooterLink => {
                            let icon = match c.action {
                                Action::SolidReset | Action::StrengthReset
                                | Action::Change(Event::PanelOptions(_, PanelOption::GridScale(None))) => widgets::LinkIcon::Reset,
                                Action::Change(Event::PanelOptions(_, PanelOption::GridScale(Some(_)))) => widgets::LinkIcon::Pin,
                                Action::BackupAdvanced | Action::Page(_) => widgets::LinkIcon::Forward,
                                _ => widgets::LinkIcon::External,
                            };
                            widgets::FooterLink::paint(
                                &mut widget_canvas, bounds, &c.label, icon, state, hover_amount,
                            );
                            return Ok(());
                        }
                        ControlKind::ResourceTile(icon) => {
                            let rr = RoundedRect::uniform(c.bounds, Tokens::CARD_RADIUS);
                            t.fill_rounded_rect(&rr, card);
                            t.draw_rounded_rect(&inset_rr(c.bounds, Tokens::CARD_RADIUS, px), card_border, px);
                            widgets::ResourceTile::paint(
                                &mut widget_canvas, bounds, icon, &c.label, state, hover_amount, animation.press,
                            );
                            return Ok(());
                        }
                        ControlKind::ForwardRow => {
                            widgets::ForwardRow::paint(&mut widget_canvas, bounds, &c.label, state, hover_amount);
                            return Ok(());
                        }
                        ControlKind::Row => {
                            let select_amount = animation.selection.unwrap_or(f32::from(u8::from(c.selected)));
                            let font_row = matches!(c.action, Action::Font(_));
                            let default_tag = match &c.action {
                                Action::Font(name) if name == crate::i18n::default_font() => {
                                    let label = crate::i18n::text("ui-default");
                                    Some((label, components::text_width(label, 12.0).ceil()))
                                }
                                _ => None,
                            };
                            widget_canvas.motion.check = Some(select_amount);
                            widgets::ListRow::paint(
                                &mut widget_canvas,
                                bounds,
                                &c.label,
                                font_row,
                                if font_row { None } else { default_tag },
                                state,
                                select_amount,
                                hover_amount,
                            );
                            if font_row && let Action::Font(family) = &c.action {
                                let trailing_right = bounds.x + bounds.width - 36.0;
                                let mut leading_end = bounds.x
                                    + style::ROW_INSET
                                    + components::text_width(&c.label, 14.0).ceil();
                                if let Some((tag_label, tag_text_w)) = default_tag {
                                    let tag_w = tag_text_w + 14.0;
                                    let tag_x = leading_end + 8.0;
                                    if tag_x + tag_w <= trailing_right - 8.0 {
                                        let tag_rect = Rect::from_xywh(
                                            tag_x,
                                            bounds.y + (bounds.height - 20.0) * 0.5,
                                            tag_w,
                                            20.0,
                                        );
                                        let pill = RoundedRect::uniform(tag_rect, 10.0);
                                        t.fill_rounded_rect(&pill, specimen_fill);
                                        t.draw_rounded_rect(&inset_rr(tag_rect, 10.0, px), divider, px);
                                        t.clipped_cached_text(
                                            tag_label,
                                            &self.formats[6],
                                            &Rect::from_xywh(
                                                tag_rect.left + 7.0,
                                                tag_rect.top,
                                                tag_text_w + 2.0,
                                                20.0,
                                            ),
                                            muted,
                                        );
                                        leading_end = tag_x + tag_w;
                                    }
                                }
                                if let Some(sample) = row_font_sample.as_deref() {
                                    let preview_width = (trailing_right - (leading_end + 16.0)).min(188.0);
                                    if preview_width >= 88.0
                                        && let Some(format) = self.font_preview_format(family)
                                    {
                                        let preview_rect = Rect::from_xywh(
                                            trailing_right - preview_width,
                                            bounds.y,
                                            preview_width,
                                            bounds.height,
                                        );
                                        let sample_brush = if c.selected || hover == Some(i) {
                                            ink
                                        } else {
                                            muted
                                        };
                                        t.clipped_cached_text(sample, &format, &preview_rect, sample_brush);
                                    }
                                }
                            }
                            return Ok(());
                        }
                        _ => {}
                    }
                    let inline = match c.kind {
                        ControlKind::QuietButton(icon) => Some(InlineControl::Quiet(icon)),
                        ControlKind::IconButton(glyph) => {
                            let open = motion.open_dropdown == Some(i);
                            widget_canvas.selection = animation.disclosure.unwrap_or(1.0);
                            Some(InlineControl::Icon {
                                glyph, selected: animation.disclosure.map_or(open, |progress| progress > 0.0),
                            })
                        }
                        ControlKind::RuleDisclosure { missing_target, enabled, summary_width } => {
                            if state.enabled && hover_amount > 0.0 {
                                let mut hover_canvas = WidgetCanvas { ..widget_canvas };
                                hover_canvas.motion.hover = Some(hover_amount);
                                widgets::Canvas::fill(&mut hover_canvas, bounds, style::RADIUS, Tone::Hover);
                            }
                            let mut section_canvas = WidgetCanvas {
                                leading_text: Some((Tokens::GROUP_TITLE, summary_width)),
                                ..widget_canvas
                            };
                            if missing_target {
                                section_canvas.brushes[Tone::Ink as usize] = red;
                                section_canvas.brushes[Tone::AccentInk as usize] = red;
                            } else if !enabled {
                                section_canvas.brushes[Tone::Ink as usize] = muted;
                            }
                            InlineControl::Disclosure { expanded: c.selected, tinted: false }
                                .paint(&mut section_canvas, bounds, &c.label, state);
                            return Ok(());
                        }
                        ControlKind::SectionDisclosure { summary_width } => {
                            let reserved = summary_width + InlineControl::SECTION_DISCLOSURE_PADDING;
                            let mut section_canvas = WidgetCanvas { leading_text: Some((Tokens::SECTION_TITLE, reserved)), ..widget_canvas };
                            InlineControl::SectionDisclosure { expanded: c.selected }
                                .paint(&mut section_canvas, bounds, &c.label, state);
                            return Ok(());
                        }
                        _ => None,
                    };
                    if let Some(inline) = inline {
                        inline.paint(&mut widget_canvas, bounds, &c.label, state);
                        return Ok(());
                    }
                    if let ControlKind::Slider(slider) = c.kind {
                        widgets::SliderControl {
                            value: slider.value,
                            max: slider.max,
                            centered: slider.centered,
                            channel: slider.channel,
                            inset: Style::SLIDER_INSET,
                        }
                        .paint(
                            &mut widget_canvas,
                            bounds,
                            state,
                            animation.slider.unwrap_or_default(),
                            hover_amount,
                            animation.press,
                        );
                        if !c.label.is_empty() {
                            let readout = slider.readout_bounds(c.bounds);
                            let shape = inset_rr(readout, 6.0, 0.0);
                            t.fill_highlight(&shape, ink, if dark { 0.065 } else { 0.055 });
                            t.fill_highlight(&shape, accent, 0.10 * animation.press);
                            let text_brush = if !state.enabled {
                                disabled
                            } else if animation.press > 0.01 {
                                brush(Tone::AccentInk)
                            } else {
                                ink
                            };
                            t.clipped_tabular_text(&c.label, &self.formats[Tokens::VALUE_TEXT], &readout, text_brush);
                        }
                        return Ok(());
                    }
                    let caption = matches!(c.kind, ControlKind::Caption);
                    let standard = matches!(c.kind, ControlKind::Button | ControlKind::Combo);

                    if !caption {
                        let rr = RoundedRect::uniform(canvas::snap_rect(c.bounds, scale), Style::RADIUS);
                        t.fill_rounded_rect(
                            &rr,
                            if c.selected && c.enabled && hover == Some(i) {
                                nav_selected_hovered
                            } else if c.selected {
                                selected
                            } else if standard {
                                if c.enabled && hover == Some(i) { button_hover } else { button }
                            } else if c.enabled && hover == Some(i) {
                                hovered
                            } else if !dark {
                                button
                            } else {
                                card
                            },
                        );
                        if focus == Some(i) || c.selected {
                            t.draw_rounded_rect(
                                &canvas::inside_edge(rr.rect, Style::RADIUS, px),
                                accent,
                                px,
                            );
                        } else {
                            widgets::Canvas::elevation_border(
                                &mut widget_canvas,
                                bounds,
                                Style::RADIUS,
                                style::ElevationKind::Control,
                                hover_amount,
                                animation.press,
                            );
                        }
                    } else if focus == Some(i) {
                        t.draw_rounded_rect(&inset_rr(c.bounds, 0.0, px), accent, px);
                    }
                    let swatch = match c.action {
                        Action::ColorPreset(value) | Action::AccentPreset(value) => Some(value),
                        // A panel's preview can differ from the settings window's material.
                        Action::SolidColor if c.label.is_empty() => s.previews.iter().find_map(|(_, material)| {
                            if let Backdrop::Solid { color, .. } = material { Some(*color) } else { None }
                        }),
                        Action::AccentColorEdit if c.label.is_empty() => {
                            Some(super::super::interface_flags::last_custom_accent())
                        }
                        _ => None,
                    };
                    if let Some(value) = swatch {
                        if c.selected {
                            t.draw_rounded_rect(&inset_rr(c.bounds, Style::RADIUS, px), accent, px);
                        }
                        let chip = canvas_result(t.cached_solid_brush(color(value)))?;
                        let inset = if state.enabled {
                            (4.0 - 0.8 * hover_amount + 0.8 * animation.press).clamp(2.8, 5.2)
                        } else {
                            4.0
                        };
                        let chip_bounds = Rect::from_xywh(
                            c.bounds.left + inset,
                            c.bounds.top + inset,
                            (c.bounds.right - c.bounds.left - inset * 2.0).max(1.0),
                            (c.bounds.bottom - c.bounds.top - inset * 2.0).max(1.0),
                        );
                        let chip_rect = RoundedRect::uniform(chip_bounds, 3.5);
                        t.fill_rounded_rect(&chip_rect, chip.as_ref());
                        let swatch_edge = canvas_result(t.cached_solid_brush(
                            WidgetCanvas::color(palette.neutral(if dark { 0.16 } else { 0.15 })),
                        ))?;
                        t.draw_rounded_rect(&inset_rr(chip_bounds, 3.5, px), swatch_edge.as_ref(), px);
                        if c.selected {
                            let mark = canvas_result(t.cached_solid_brush(color(
                                style::swatch_checkmark_color(value),
                            )))?;
                            t.clipped_icon(style::CHECK_MARK, &self.formats[4], &chip_rect.rect, mark.as_ref());
                        }
                    }
                    if material {
                        let r = c.bounds;
                        let inner = Rect::from_xywh(
                            r.left + 14.0,
                            r.top + 12.0,
                            r.right - r.left - 28.0,
                            56.0,
                        );
                        let tint = match c.action {
                            Action::Change(Event::Material(Backdrop::Acrylic)) => 0x5e819d,
                            Action::Change(Event::Material(Backdrop::LiquidGlass)) => 0x518f98,
                            Action::Change(Event::Material(Backdrop::Mica)) => 0x646b85,
                            Action::Change(Event::Material(Backdrop::Solid { color, .. })) => color,
                            _ => 0x7e718d,
                        };
                        let swatch = canvas_result(t.cached_solid_brush(color(tint)))?;
                        t.fill_rounded_rect(
                            &RoundedRect::uniform(inner, 5.0),
                            swatch.as_ref(),
                        );
                        let glass = canvas_result(t.cached_solid_brush(ColorF {
                            a: if matches!(
                                c.action,
                                Action::Change(Event::Material(Backdrop::Acrylic | Backdrop::LiquidGlass))
                            ) {
                                0.55
                            } else {
                                0.88
                            },
                            ..color(if dark { 0x242832 } else { 0xf1f5fb })
                        }))?;
                        let preview = Rect::from_xywh(
                            inner.left + 8.0,
                            inner.top + 8.0,
                            inner.right - inner.left - 16.0,
                            40.0,
                        );
                        t.fill_rounded_rect(
                            &RoundedRect::uniform(preview, 5.0),
                            glass.as_ref(),
                        );
                        let center_x = (preview.left + preview.right) * 0.5;
                        t.fill_rounded_rect(
                            &RoundedRect::uniform(
                                Rect::from_xywh(
                                    center_x - 14.0,
                                    preview.top + 8.0,
                                    28.0,
                                    2.0,
                                ),
                                1.0,
                            ),
                            muted,
                        );
                        for (index, glyph) in [style::FOLDER, style::DOCUMENT, style::PHOTO].into_iter().enumerate() {
                            t.clipped_icon(glyph, &self.formats[4],
                                &Rect::from_xywh(preview.left + 8.0 + index as f32 * 18.0,
                                    preview.top + 18.0, 14.0, 16.0),
                                accent,
                            );
                        }
                        t.clipped_icon(
                            if c.selected { style::RADIO_ON } else { style::RADIO_OFF },
                            &self.formats[5],
                            &Rect::from_xywh(r.left + 15.0, r.bottom - 33.0, 16.0, 30.0),
                            if c.selected { accent } else { muted },
                        );
                        t.clipped_cached_text(
                            &c.label,
                            &self.formats[1],
                            &Rect::from_xywh(
                                r.left + 42.0,
                                r.bottom - 35.0,
                                r.right - r.left - 50.0,
                                30.0,
                            ),
                            ink,
                        );
                    } else if caption {
                        let caption_hover = animation.hover.unwrap_or(f32::from(u8::from(hover == Some(i))));
                        let is_close = matches!(c.action, Action::Window(SC_CLOSE));
                        if caption_hover > 0.0 {
                            if is_close {
                                let close_red = canvas_result(t.cached_solid_brush(ColorF {
                                    a: caption_hover,
                                    ..color(style::CAPTION_CLOSE_HOVER)
                                }))?;
                                t.fill_rect(&c.bounds, close_red.as_ref());
                            } else {
                                canvas::with_brush_opacity(hovered, caption_hover, || t.fill_rect(&c.bounds, hovered));
                            }
                        }
                        let white = (is_close && caption_hover > 0.35)
                            .then(|| canvas_result(t.cached_solid_brush(color(0xffffff))))
                            .transpose()?;
                        let brush = white.as_deref().unwrap_or(ink);
                        if let Action::Window(command) = c.action {
                            let glyph = match command {
                                SC_MINIMIZE => "\u{e921}",
                                SC_MAXIMIZE => "\u{e922}",
                                SC_RESTORE => "\u{e923}",
                                SC_CLOSE => "\u{e8bb}",
                                _ => "",
                            };
                            t.clipped_icon(glyph, &self.formats[Tokens::CAPTION_ICON], &c.bounds, brush);
                        }
                    } else if !c.label.is_empty() {
                        t.clipped_cached_text(
                            &c.label,
                            &self.button_format,
                            &c.bounds,
                            if c.enabled { ink } else { disabled },
                        );
                    }
                    Ok(())
                };
                let paint_text = |index: usize, (r, text, size): &(Rect, String, usize)| {
                    let _navigation_clip = navigation_clip(s.navigation_text.contains(&index));
                    let _disclosure = s.disclosure_text_clip(index).map(|clip| t.clip(clip));
                    let transition = s.rule_transition(index, |row| &row.text);
                    let _row_clip = transition.map(row_clip);
                    let _row_opacity = transition.and_then(row_opacity);
                    let reveal = s.reveal_region(index, |region| &region.text);
                    let _reveal_clip = reveal.map(reveal_clip);
                    let _reveal_opacity = reveal.and_then(reveal_opacity);
                    if *size == Tokens::TITLE_BADGE {
                        // Snap the entire badge before positioning its glyphs. At fractional
                        // DPI the icon and body fonts can round their baselines differently.
                        let mut badge = components::widget_bounds(*r);
                        badge.y = snap(badge.y);
                        badge.height = snap(badge.height);
                        widgets::TitleBadge::paint(&mut WidgetCanvas { ..widget_canvas }, badge, text);
                        return;
                    }
                    if matches!(*size, 4 | 5) {
                        let icon_brush = match text.as_str() {
                            style::CHECK_MARK => green,
                            style::INFO => brush(Tone::Info),
                            style::WARNING | style::ERROR_BADGE => red,
                            _ => ink,
                        };
                        t.clipped_icon(text, &self.formats[*size], r, icon_brush);
                        return;
                    }
                    let text_brush = match *size {
                        Tokens::STATUS_GOOD | Tokens::STATUS_GOOD_SMALL => green,
                        Tokens::STATUS_ERROR | Tokens::STATUS_ERROR_SMALL => red,
                        Tokens::STATUS_ACCENT_SMALL | Tokens::MONO_BADGE => brush(Tone::AccentInk),
                        0 | 6 | 8 | Tokens::SECONDARY_VALUE | Tokens::NEUTRAL_BADGE => muted,
                        _ => ink,
                    };
                    if matches!(*size, Tokens::SECONDARY_VALUE | Tokens::MONO_BADGE | Tokens::NEUTRAL_BADGE) {
                        t.clipped_tabular_text(text, &self.formats[*size], r, text_brush);
                    } else {
                        t.clipped_cached_text(text, &self.formats[*size], r, text_brush);
                    }
                };
                let mut paint_grip = |index: Option<usize>, row: &RuleRow| {
                    let transition = s.rule_transition(row.controls.start, |row| &row.controls);
                    let _row_clip = transition.map(row_clip);
                    let _row_opacity = transition.and_then(row_opacity);
                    grip_canvas.motion.hover = motion.grip.filter(|(row, _)| Some(*row) == index).map(|(_, value)| value);
                    let active = index.is_some() && (s.rule_grip_hover == index
                        || grip_canvas.motion.hover.is_some_and(|value| value > 0.0));
                    grip_canvas.brushes[Tone::Ink as usize] = if active { ink } else { muted };
                    InlineControl::Icon {
                        glyph: fonts::DRAG_HANDLE_ICON,
                        selected: index.is_some() && (s.rule_grip_pressed == index || s.floating_rule == index),
                    }
                    .paint(
                        &mut grip_canvas,
                        components::widget_bounds(row.grip()),
                        "",
                        widgets::State { enabled: true, active, focused: false },
                    );
                };

                // Paint titlebar chrome, sidebar navigation, and top tabs outside the content entrance layer.
                if let Some(bounds) = &s.caption_icon {
                    paint_app_icon(bounds)?;
                }
                if let Some(r) = s.navigation_divider {
                    t.fill_rect(&Rect::from_xywh(r.left, snap(r.top), r.right - r.left, px), divider);
                }
                for (index, control) in s.controls.iter().enumerate() {
                    if matches!(control.kind, ControlKind::Navigation(_) | ControlKind::Tab(_) | ControlKind::Caption) {
                        let _clip = content_clip(clip_control(control));
                        paint_control(index, control, false)?;
                    }
                }
                if let Some(pill) = motion.nav_indicator {
                    let _navigation_clip = navigation_clip(true);
                    let shape = |rect| RoundedRect::uniform(rect, 1.5);
                    if let Some((tail, opacity)) = motion.nav_tail {
                        t.fill_highlight(&shape(tail), accent, opacity);
                    }
                    t.fill_rounded_rect(&shape(pill), accent);
                }
                for (index, text) in s.text.iter().enumerate() {
                    if s.navigation_text.contains(&index) || text.2 == Tokens::CAPTION_TEXT {
                        let _clip = content_clip(clip_text(&text.0, text.2));
                        paint_text(index, text);
                    }
                }

                // Paint the content pane inside an optional subtle entrance transform & fade.
                {
                    let enter = motion.page_enter;
                    let sheet_bounds = Rect::from_xywh(
                        page_left,
                        page_top,
                        (width - page_left).max(1.0),
                        (height - s.footer_height - page_top).max(1.0),
                    );
                    let _enter_clip = enter.map(|_| t.clip(&sheet_bounds));
                    let _enter_fade = enter.and_then(|(_, opacity)| t.opacity_layer(&sheet_bounds, opacity));
                    let _enter_shift = enter.and_then(|(dy, _)| t.translated(0.0, dy));
                    let viewport = PaintViewport { pass: t, bounds: s.viewport, clip: RefCell::default() };
                    let show_item = |bounds: &Rect| viewport.show(bounds, clip_item(bounds), 2.0);

                    for (index, r) in s.cards.iter().enumerate() {
                        if !show_item(r) { continue; }
                        let reveal = s.reveal_region(index, |region| &region.cards);
                        let _reveal_clip = reveal.map(reveal_clip);
                        let _reveal_opacity = reveal.and_then(reveal_opacity);
                        let rr = RoundedRect::uniform(*r, Tokens::CARD_RADIUS);
                        t.fill_rounded_rect(&rr, card);
                        t.draw_rounded_rect(&inset_rr(*r, Tokens::CARD_RADIUS, px), card_border, px);
                    }
                    if let Some(hero) = &s.hero_banner && show_item(hero) {
                        let hero_rr = RoundedRect::uniform(*hero, Tokens::CARD_RADIUS);
                        let ambient = if dark {
                            style::ElevationGradient {
                                top: [0.12, 0.78, 0.82, 0.11],
                                mid: [0.22, 0.58, 0.90, 0.045],
                                bottom: [0.22, 0.58, 0.90, 0.0],
                                stop: 0.42,
                            }
                        } else {
                            style::ElevationGradient {
                                top: [0.06, 0.68, 0.74, 0.085],
                                mid: [0.0, 0.45, 0.82, 0.03],
                                bottom: [0.0, 0.45, 0.82, 0.0],
                                stop: 0.42,
                            }
                        };
                        t.fill_linear_gradient_rounded_rect(&hero_rr, ambient, true);
                        // Soft atmospheric 3-pane glass watermark echoing the LucidDesk icon on wide banners.
                        let pane_base_x = hero.right - 106.0;
                        let clear_of_pills = s
                            .meta_pills
                            .iter()
                            .filter(|(pill, _)| pill.top >= hero.top && pill.bottom <= hero.bottom)
                            .all(|(pill, _)| pill.right + 20.0 <= pane_base_x);
                        if hero.right - hero.left >= 520.0 && clear_of_pills {
                            let pane_base_y = hero.top + 12.0;
                            let pane_left = Rect::from_xywh(pane_base_x, pane_base_y, 40.0, 56.0);
                            let pane_top_right = Rect::from_xywh(pane_base_x + 46.0, pane_base_y, 44.0, 25.0);
                            let pane_bot_right = Rect::from_xywh(pane_base_x + 46.0, pane_base_y + 31.0, 44.0, 25.0);
                            let teal_fill = canvas_result(t.cached_solid_brush(ColorF::new(
                                if dark { 0.16 } else { 0.05 },
                                if dark { 0.80 } else { 0.64 },
                                if dark { 0.84 } else { 0.72 },
                                if dark { 0.05 } else { 0.045 },
                            )))?;
                            let neutral_fill = canvas_result(t.cached_solid_brush(
                                WidgetCanvas::color(palette.neutral(if dark { 0.025 } else { 0.022 })),
                            ))?;
                            let pane_edge = canvas_result(t.cached_solid_brush(
                                WidgetCanvas::color(palette.neutral(if dark { 0.042 } else { 0.036 })),
                            ))?;
                            for (index, rect) in [pane_left, pane_top_right, pane_bot_right].into_iter().enumerate() {
                                let prr = RoundedRect::uniform(rect, 6.0);
                                t.fill_rounded_rect(&prr, if index == 0 { teal_fill.as_ref() } else { neutral_fill.as_ref() });
                                t.draw_rounded_rect(&inset_rr(rect, 6.0, px), pane_edge.as_ref(), px);
                            }
                        }
                        if let Some(icon) = &s.app_icon {
                            let tile_rect = Rect::from_xywh(
                                icon.left - 5.0,
                                icon.top - 5.0,
                                (icon.right - icon.left) + 10.0,
                                (icon.bottom - icon.top) + 10.0,
                            );
                            let tile_rr = RoundedRect::uniform(tile_rect, 12.0);
                            let tile_fill = canvas_result(t.cached_solid_brush(ColorF::new(
                                if dark { 1.0 } else { 1.0 },
                                if dark { 1.0 } else { 1.0 },
                                if dark { 1.0 } else { 1.0 },
                                if dark { 0.055 } else { 0.72 },
                            )))?;
                            let tile_edge = canvas_result(t.cached_solid_brush(
                                WidgetCanvas::color(palette.neutral(if dark { 0.12 } else { 0.08 })),
                            ))?;
                            t.fill_rounded_rect(&tile_rr, tile_fill.as_ref());
                            t.draw_rounded_rect(&inset_rr(tile_rect, 12.0, px), tile_edge.as_ref(), px);
                        }
                    }
                    if fixed_list && let Some(r) = s.viewport {
                        viewport.clear();
                        t.fill_rounded_rect(&RoundedRect::uniform(r, Tokens::CARD_RADIUS), card);
                    }
                    for r in &s.specimen_boxes {
                        if !show_item(r) { continue; }
                        let rr = RoundedRect::uniform(*r, Style::RADIUS);
                        t.fill_rounded_rect(&rr, specimen_fill);
                        t.draw_rounded_rect(&inset_rr(*r, Style::RADIUS, px), divider, px);
                    }
                    for (r, glyph, tone) in &s.icon_badges {
                        if !show_item(r) { continue; }
                        widgets::IconBadge::paint(&mut WidgetCanvas { ..widget_canvas }, components::widget_bounds(*r), glyph, *tone);
                    }
                    for (r, accented) in &s.meta_pills {
                        if !show_item(r) { continue; }
                        widgets::MetaPill::paint(&mut WidgetCanvas { ..widget_canvas }, components::widget_bounds(*r), *accented);
                    }
                    for (r, good) in &s.status_pills {
                        if !show_item(r) { continue; }
                        widgets::StatusPill::paint(&mut WidgetCanvas { ..widget_canvas }, components::widget_bounds(*r), *good);
                    }
                    for (track_index, track) in s.segment_tracks.iter().enumerate() {
                        let r = &track.bounds;
                        if !show_item(r) { continue; }
                        let reveal = s.reveal_region(track_index, |region| &region.segment_tracks);
                        let _reveal_clip = reveal.map(reveal_clip);
                        let _reveal_opacity = reveal.and_then(reveal_opacity);
                        let mut canvas = WidgetCanvas { ..widget_canvas };
                        widgets::SegmentedTrack::paint_track(&mut canvas, components::widget_bounds(*r));
                        let selected_idx = track.members.clone()
                            .find(|&idx| s.controls[idx].selected && s.controls[idx].enabled);
                        let pill = motion.segment_pills.get(&track_index).copied()
                            .or_else(|| selected_idx.map(|idx| s.controls[idx].bounds));
                        let is_highlighted = |idx: usize| {
                            s.controls[idx].enabled
                                && (s.controls[idx].selected
                                    || hover == Some(idx)
                                    || motion.controls.get(&idx).and_then(|m| m.hover).is_some_and(|v| v > 0.25))
                        };
                        for (a, b) in track.members.clone().zip(track.members.clone().skip(1)) {
                            if !is_highlighted(a) && !is_highlighted(b) {
                                let x = (s.controls[a].bounds.right + s.controls[b].bounds.left) * 0.5 - 0.5;
                                // A translucent selection can cross multiple dividers mid-slide.
                                if pill.is_some_and(|p| x + 1.0 >= p.left && x <= p.right) { continue; }
                                let cy = (r.top + r.bottom) * 0.5;
                                widgets::SegmentedTrack::paint_divider(&mut canvas, x, cy);
                            }
                        }
                        if let Some(pill) = pill {
                            let active = selected_idx.and_then(|idx| motion.controls.get(&idx));
                            let active_hover = active.and_then(|m| m.hover).unwrap_or_else(|| {
                                f32::from(u8::from(hover.is_some() && hover == selected_idx))
                            });
                            widgets::SegmentedTrack::paint_pill(
                                &mut canvas,
                                components::widget_bounds(pill),
                                active_hover,
                                active.map_or(0.0, |m| m.press),
                            );
                        }
                    }
                    for (index, r) in s.separators.iter().enumerate() {
                        if !show_item(r) { continue; }
                        let _disclosure = s.disclosure_separator_clip(index).map(|clip| t.clip(clip));
                        let transition = s.rule_transition(index, |row| &row.separators);
                        let _row_clip = transition.map(row_clip);
                        let _row_opacity = transition.and_then(row_opacity);
                        let reveal = s.reveal_region(index, |region| &region.separators);
                        let _reveal_clip = reveal.map(reveal_clip);
                        let _reveal_opacity = reveal.and_then(reveal_opacity);
                        t.fill_rect(
                            &Rect::from_xywh(
                                r.left,
                                snap(r.top),
                                (r.right - r.left).max(0.0),
                                px,
                            ),
                            divider,
                        );
                    }
                    for header in &s.section_headers {
                        if !viewport.show(&header.bounds, true, 0.0) { continue; }
                        let [icon, title, summary] = header.cells();
                        let accent_ink = brush(Tone::AccentInk);
                        t.clipped_icon(header.icon, &self.formats[4], &icon, accent_ink);
                        t.clipped_cached_text(&header.title, &self.formats[Tokens::GROUP_TITLE], &title, accent_ink);
                        t.clipped_cached_text(&header.summary, &self.formats[Tokens::SECONDARY_VALUE], &summary, muted);
                    }
                    for change in &s.destination_changes {
                        if !viewport.show(&change.bounds, true, 0.0) { continue; }
                        let [_, arrow, _] = change.cells();
                        for ((bounds, destination), (format, color)) in change.destinations().into_iter()
                            .zip([(&self.formats[Tokens::CONTROL_TEXT], ink), (&self.new_group_format, brush(Tone::AccentInk))])
                        {
                            let [group, rule] = destination.cells(bounds);
                            t.clipped_cached_text(&destination.group, format, &group, color);
                            t.clipped_cached_text(&destination.rule, &self.formats[0], &rule, muted);
                        }
                        t.clipped_icon(style::CHEVRON_RIGHT, &self.formats[4], &arrow, muted);
                    }
                    if let Some(bounds) = &s.app_icon && viewport.show(bounds, true, 0.0) {
                        paint_app_icon(bounds)?;
                    }
                    for (r, material) in &s.previews {
                        if !show_item(r) { continue; }
                        let dark = s.preview_dark.unwrap_or(dark);
                        // Keep only the current image. Theme, strength, custom color or
                        // device/context changes invalidate it; hover and scroll do not.
                        let mut cached = self.preview.borrow_mut();
                        if cached.as_ref().is_some_and(|c| c.context == *context) {
                            let entry = cached.as_mut().unwrap();
                            if entry.material != *material || entry.dark != dark {
                                let dirty = preview::fill_pixels_with(
                                    &entry.wallpaper,
                                    *material,
                                    dark,
                                    &mut entry.pixels,
                                );
                                entry.brush.update_rect(&entry.pixels, dirty)?;
                                entry.material = *material;
                                entry.dark = dark;
                            }
                        } else {
                            let wallpaper = cached
                                .as_ref()
                                .map(|c| c.wallpaper.clone())
                                .unwrap_or_else(preview::wallpaper);
                            let mut pixels = cached
                                .as_mut()
                                .map(|c| std::mem::take(&mut c.pixels))
                                .unwrap_or_default();
                            preview::fill_pixels_with(&wallpaper, *material, dark, &mut pixels);
                            let brush = t.bitmap_brush(&pixels, preview::BITMAP_WIDTH, preview::BITMAP_HEIGHT)?;
                            *cached = Some(CachedPreview {
                                context: context.clone(),
                                material: *material,
                                dark,
                                brush,
                                wallpaper,
                                pixels,
                            });
                        }
                        let preview_frame = RoundedRect::uniform(*r, Style::RADIUS);
                        t.fill_bitmap_rounded_rect(&preview_frame, &cached.as_ref().unwrap().brush);
                        drop(cached);
                        let stroke = px;
                        t.draw_rounded_rect(&inset_rr(*r, Style::RADIUS, px), card_border, px);
                        let k = r.width() / preview::WIDTH;
                        let panel = Rect::from_xywh(
                            r.left + preview::PANEL_X * k, r.top + preview::PANEL_Y * k,
                            preview::PANEL_WIDTH * k, preview::PANEL_HEIGHT * k,
                        );
                        let local = |x: f32, y: f32, w: f32, h: f32| {
                            Rect::from_xywh(panel.left + x * k, panel.top + y * k, w * k, h * k)
                        };
                        let contrast = super::super::theme::panel_contrast(
                            *material,
                            dark,
                            luciddesk_core::PanelText::Auto,
                            true,
                        );
                        let preview_divider = canvas_result(t.cached_solid_brush(
                            super::super::theme::panel_divider(contrast.light_text, *material),
                        ))?;
                        let preview_ink = canvas_result(t.cached_solid_brush(color(
                            if contrast.light_text { 0xf4f5f7 } else { 0x1b222c },
                        )))?;
                        let preview_muted = canvas_result(t.cached_solid_brush(ColorF {
                            a: if contrast.light_text { 0.45 } else { 0.35 },
                            ..color(if contrast.light_text { 0xffffff } else { 0x1b222c })
                        }))?;
                        t.draw_elevation_border(
                            &RoundedRect::uniform(panel, preview::RADIUS * k),
                            super::super::theme::panel_border_gradient(
                                contrast.light_text,
                                *material,
                            ),
                            true,
                            stroke,
                        );
                        let div_y = ((panel.top + 30.0 * k) * scale).round() / scale;
                        t.fill_rect(
                            &Rect::from_xywh(panel.left + 8.0 * k, div_y, panel.width() - 16.0 * k, stroke),
                            preview_divider.as_ref(),
                        );
                        t.clipped_cached_text(
                            crate::i18n::text("ui-desktop-panel"),
                            &self.formats[0],
                            &local(12.0, 0.0, preview::PANEL_WIDTH - 64.0, 30.0),
                            preview_ink.as_ref(),
                        );
                        for (glyph, offset) in [(style::CHEVRON_DOWN, 48.0), ("\u{e712}", 26.0)] {
                            t.clipped_icon(glyph, &self.formats[Tokens::CAPTION_ICON],
                                &local(preview::PANEL_WIDTH - offset, 0.0, 20.0, 30.0), preview_ink.as_ref());
                        }

                        // Folder, app and document share the panel's three-column grid.
                        let cell = (preview::PANEL_WIDTH - 16.0) / 3.0;
                        let center = |index: f32| 8.0 + (index + 0.5) * cell;
                        let tile = |x, y, w, h, radius: f32, rgb| -> windows::core::Result<()> {
                            let brush = canvas_result(t.cached_solid_brush(color(rgb)))?;
                            t.fill_rounded_rect(&RoundedRect::uniform(local(x, y, w, h), radius * k), brush.as_ref());
                            Ok(())
                        };
                        let folder = center(0.0) - 13.0;
                        tile(folder, 47.0, 12.0, 8.0, 2.5, 0xe89a24)?;
                        tile(folder, 49.5, 26.0, 17.0, 2.5, 0xe89a24)?;
                        tile(folder + 2.0, 51.5, 22.0, 8.0, 1.5, 0xfff1ca)?;
                        tile(folder, 54.0, 26.0, 13.5, 2.5, 0xffcf53)?;
                        paint_app_icon(&local(center(1.0) - 12.0, 45.0, 24.0, 24.0))?;
                        let doc = center(2.0) - 9.5;
                        tile(doc, 45.0, 19.0, 24.0, 2.5, 0x3883d8)?;
                        tile(doc + 2.0, 47.0, 15.0, 20.0, 1.0, 0xf1f8ff)?;
                        for (y, width) in [(52.0, 10.0), (56.0, 10.0), (60.0, 6.0)] {
                            tile(doc + 4.5, y, width, 1.5, 0.75, 0x539bea)?;
                        }
                        for (i, width) in [26.0, 32.0, 22.0].into_iter().enumerate() {
                            t.fill_rounded_rect(
                                &RoundedRect::uniform(
                                    local(center(i as f32) - width * 0.5, 81.0, width, 2.5),
                                    1.25 * k,
                                ),
                                preview_muted.as_ref(),
                            );
                        }
                    }
                    for (index, control) in s.controls.iter().enumerate() {
                        if !Scene::fixed_control(control)
                            && floating.is_none_or(|row| !row.controls.contains(&index))
                            && viewport.show(&control.bounds, clip_control(control), if fixed_list { 0.0 } else { 2.0 })
                        {
                            paint_control(index, control, false)?;
                        }
                    }
                    for (index, text) in s.text.iter().enumerate() {
                        if !s.navigation_text.contains(&index)
                            && text.2 != Tokens::CAPTION_TEXT
                            && floating.is_none_or(|row| !row.text.contains(&index))
                            && viewport.show(&text.0, clip_text(&text.0, text.2), 2.0)
                        {
                            paint_text(index, text);
                        }
                    }
                    let leaving_grip = s.rule_transitions.iter().find(|row| row.leaving && row.grip);
                    if s.rule_rows.len() > 1 || leaving_grip.is_some() {
                        for (index, row) in s.rule_rows.iter().enumerate() {
                            if s.floating_rule != Some(index) && viewport.show(&row.grip(), true, 2.0) {
                                paint_grip(Some(index), row);
                            }
                        }
                    }
                    if let Some(row) = leaving_grip && viewport.show(&row.row.grip(), true, 2.0) {
                        paint_grip(None, &row.row);
                    }
                    if let (Some(index), Some(row)) = (s.floating_rule, floating)
                        && viewport.show(&row.visual_bounds(), true, 2.0)
                    {
                        let visual = row.visual_bounds();
                        let surface = RoundedRect::uniform(visual, Style::RADIUS);
                        t.fill_rounded_rect(&surface, brush(Tone::Selection));
                        t.draw_rounded_rect(&inset_rr(visual, Style::RADIUS, px), accent, px);
                        for index in row.controls.clone() {
                            paint_control(index, &s.controls[index], true)?;
                        }
                        for index in row.text.clone() {
                            paint_text(index, &s.text[index]);
                        }
                        paint_grip(Some(index), row);
                    }
                    if let Some(bounds) = &s.activity && viewport.show(bounds, true, 2.0) {
                        let angle = motion.activity.unwrap_or(0.0);
                        t.rotated_icon(widgets::motion::ACTIVITY_GLYPH, &self.formats[5], bounds, accent, angle);
                    }
                    if fixed_list && let Some(r) = s.viewport {
                        viewport.clear();
                        t.draw_rounded_rect(&inset_rr(r, Tokens::CARD_RADIUS, px), card_border, px);
                    }
                }
                for (index, control) in s.controls.iter().enumerate() {
                    if !matches!(control.kind, ControlKind::Navigation(_) | ControlKind::Tab(_) | ControlKind::Caption)
                        && Scene::fixed_control(control)
                    {
                        paint_control(index, control, false)?;
                    }
                }
                let paint_scrollbar = |bar: widgets::Scrollbar, index: usize| {
                    let mut thumb = bar.thumb;
                    let hover = motion.scrollbars[index];
                    let growth = widgets::Scrollbar::thumb_growth(hover);
                    thumb.x -= growth;
                    thumb.width += growth;
                    canvas::with_brush_opacity(brush(Tone::ScrollThumb), 0.28 + 0.32 * hover, || {
                        widgets::Scrollbar::paint_thumb(&mut WidgetCanvas { ..widget_canvas }, thumb);
                    });
                };
                if let Some(bar) = s.scrollbar() {
                    paint_scrollbar(bar, 0);
                }
                if let Some(bar) = s.navigation_scrollbar() {
                    paint_scrollbar(bar, 1);
                }
                if let Some(radius) = s.window_border_radius {
                    let outline = RoundedRect::uniform(Rect::from_xywh(0.0, 0.0, width, height), radius);
                    let gradient = super::super::theme::settings_border_gradient(dark, base);
                    if composition_clip && radius > 0.0 {
                        t.draw_clipped_elevation_border(&outline, gradient, px);
                    } else {
                        t.draw_elevation_border(&outline, gradient, true, px);
                    }
                }
                Ok(())
            })
        }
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
        use windows::Win32::Graphics::DirectWrite::{DWRITE_LINE_METRICS, IDWriteTextLayout};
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
            let native: IDWriteTextLayout = crate::pane::native_graphics::native_interface(layout.raw()).unwrap();
            let mut lines = [DWRITE_LINE_METRICS::default(); 1];
            let mut count = 0;
            unsafe { native.GetLineMetrics(Some(&mut lines), &raw mut count).unwrap(); }
            assert_eq!(count, 1);
            let trimmed = lines[0].isTrimmed.as_bool();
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
