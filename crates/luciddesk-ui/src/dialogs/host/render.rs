//! Software Direct2D for the dialog and its owner-drawn child windows.
//! Win32 supplies the destination DC. All layout and drawing use physical
//! pixels, with the same DPI scale applied to text and control geometry.
use super::{Dialog, Palette, style};
use crate::controls::{Alignment, Bounds, Canvas, Tone};
use std::cell::{Cell, RefCell};
use windows::{
    Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICFormatConverter,
        IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
    },
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    },
    Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    core::{PCWSTR, Result as WinResult},
};
use windows_numerics::Vector2;
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::HDC,
    UI::WindowsAndMessaging::*,
};

pub(super) const FAILED: u32 = WM_APP + 0x47;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Text {
    Heading,
    Body,
    Small,
    Status,
    Caption,
    Button,
    Icon(f32),
    Close,
}

#[derive(Default)]
pub(super) struct CaptionIcon {
    // WM_SETICON borrows the handle until the next DPI change or destruction.
    _handle: windows::core::Owned<super::Icon>,
    pub(super) bitmap: Option<IWICFormatConverter>,
}

impl CaptionIcon {
    pub(super) fn new(handle: windows::core::Owned<super::Icon>) -> Self {
        let load = || unsafe {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let source = factory.CreateBitmapFromHICON(*handle)?;
            let converter = factory.CreateFormatConverter()?;
            converter.Initialize(
                &source,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            WinResult::Ok(converter)
        };
        let bitmap = load().ok();
        Self {
            _handle: handle,
            bitmap,
        }
    }
}

pub(super) struct Renderer {
    write: IDWriteFactory,
    formats: RefCell<Vec<(Text, f32, IDWriteTextFormat)>>,
    factory: ID2D1Factory,
    target: Cell<Option<ID2D1DCRenderTarget>>,
    pub(super) hwnd: Cell<HWND>,
    pub(super) family: Vec<u16>,
}

impl Renderer {
    pub(super) fn new(family: Vec<u16>) -> WinResult<Self> {
        unsafe {
            Ok(Self {
                formats: RefCell::default(),
                write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                factory: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                target: Cell::default(),
                hwnd: Cell::default(),
                family,
            })
        }
    }

    fn fail(&self) {
        // Defer until the current layout or owner-draw callback has returned.
        let hwnd = self.hwnd.take();
        if !hwnd.is_null() {
            unsafe {
                if PostMessageW(hwnd, FAILED, 0, 0) == 0 {
                    // A full message queue must not leave an unreadable modal dialog.
                    EndDialog(hwnd, -1);
                }
            }
        }
    }

    fn format(&self, role: Text, scale: f32) -> WinResult<IDWriteTextFormat> {
        if let Some((_, _, format)) = self
            .formats
            .borrow()
            .iter()
            .find(|(kind, dpi, _)| *kind == role && *dpi == scale)
        {
            return Ok(format.clone());
        }
        let format = self.create_format(role, scale)?;
        let mut formats = self.formats.borrow_mut();
        formats.retain(|(_, dpi, _)| *dpi == scale);
        formats.push((role, scale, format.clone()));
        Ok(format)
    }

    fn create_format(&self, role: Text, scale: f32) -> WinResult<IDWriteTextFormat> {
        let size = scale
            * match role {
                Text::Heading => 20.0,
                Text::Body | Text::Button => style::TEXT,
                Text::Small | Text::Status | Text::Caption => 12.0,
                Text::Icon(size) => size,
                Text::Close => style::ICON_SIZE,
            };
        if matches!(role, Text::Icon(_))
            && let Some(format) = crate::icon_font::native_format(size)
        {
            return Ok(format);
        }
        let symbol = matches!(role, Text::Icon(_) | Text::Close);
        let fallback;
        let family = if symbol {
            fallback = super::wide(crate::icon_font::system_family());
            &fallback
        } else {
            &self.family
        };
        unsafe {
            let format = self.write.CreateTextFormat(
                PCWSTR(family.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT(if role == Text::Heading { 600 } else { 400 }),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                windows::core::w!(""),
            )?;
            if symbol || matches!(role, Text::Caption | Text::Button) {
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                if role != Text::Caption {
                    format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                }
            }
            // The progress footer has a fixed height. Wrap into its spare row
            // before showing an ellipsis on the final visible line.
            if matches!(role, Text::Caption | Text::Button | Text::Status) {
                let sign = self.write.CreateEllipsisTrimmingSign(&format)?;
                format.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    },
                    &sign,
                )?;
            }
            Ok(format)
        }
    }

    pub(super) fn layout(
        &self,
        text: &[u16],
        role: Text,
        scale: f32,
        width: i32,
        height: i32,
    ) -> WinResult<IDWriteTextLayout> {
        let format = self.format(role, scale)?;
        unsafe {
            self.write.CreateTextLayout(
                text.strip_suffix(&[0]).unwrap_or(text),
                &format,
                width as f32,
                height as f32,
            )
        }
    }

    fn target(&self) -> WinResult<ID2D1DCRenderTarget> {
        if let Some(target) = self.target.take() {
            return Ok(target);
        }
        unsafe {
            let target = self
                .factory
                .CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                })?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(target)
        }
    }

    pub(super) fn draw(
        &self,
        dc: HDC,
        rect: RECT,
        scale: f32,
        palette: &Palette,
        surface: [f32; 4],
        draw: &impl Fn(&mut Frame<'_>, RECT),
    ) -> WinResult<()> {
        // A failed BindDC/EndDraw drops the target. Recreate once before
        // handing control back to the emergency message path.
        let attempt = || self.try_draw(dc, rect, scale, palette, surface, draw);
        attempt().or_else(|_| attempt())
    }

    fn try_draw(
        &self,
        dc: HDC,
        rect: RECT,
        scale: f32,
        palette: &Palette,
        surface: [f32; 4],
        draw: &impl Fn(&mut Frame<'_>, RECT),
    ) -> WinResult<()> {
        let target = self.target()?;
        let local = RECT {
            right: rect.right - rect.left,
            bottom: rect.bottom - rect.top,
            ..Default::default()
        };
        unsafe {
            target.BindDC(
                windows::Win32::Graphics::Gdi::HDC(dc),
                &windows::Win32::Foundation::RECT {
                    left: rect.left,
                    top: rect.top,
                    right: rect.right,
                    bottom: rect.bottom,
                },
            )?;
            let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let mut frame = Frame {
                target: &target,
                brush,
                renderer: self,
                palette,
                scale,
                error: None,
            };
            target.BeginDraw();
            frame.clear(surface);
            draw(&mut frame, local);
            target.EndDraw(None, None)?;
            if let Some(err) = frame.error {
                return Err(err);
            }
        }
        self.target.set(Some(target));
        Ok(())
    }
}

impl Dialog<'_> {
    pub(super) fn measure(&self, text: &[u16], role: Text, width: i32) -> DWRITE_TEXT_METRICS {
        let mut metrics = DWRITE_TEXT_METRICS::default();
        if width > 0 && !text.is_empty() && text != [0] {
            let result = self
                .renderer
                .layout(text, role, self.scale.get(), width, 1_000_000)
                .and_then(|layout| unsafe { layout.GetMetrics(&raw mut metrics) });
            if result.is_err() {
                self.renderer.fail();
            }
        }
        metrics
    }

    pub(super) fn text_height(&self, text: &[u16], role: Text, width: i32) -> i32 {
        self.measure(text, role, width).height.ceil() as i32
    }

    pub(super) fn paint(
        &self,
        dc: HDC,
        rect: RECT,
        palette: &Palette,
        surface: [f32; 4],
        draw: impl Fn(&mut Frame<'_>, RECT),
    ) {
        if rect.right <= rect.left || rect.bottom <= rect.top {
            return;
        }
        if self
            .renderer
            .draw(dc, rect, self.scale.get(), palette, surface, &draw)
            .is_err()
        {
            self.renderer.fail();
        }
    }
}

pub(super) struct Frame<'a> {
    target: &'a ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    renderer: &'a Renderer,
    palette: &'a Palette,
    scale: f32,
    error: Option<windows::core::Error>,
}

fn color([r, g, b, a]: [f32; 4]) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn bounds(rect: RECT) -> D2D_RECT_F {
    D2D_RECT_F {
        left: rect.left as f32,
        top: rect.top as f32,
        right: rect.right as f32,
        bottom: rect.bottom as f32,
    }
}

fn rounded(rect: RECT, radius: f32, inset: f32) -> D2D1_ROUNDED_RECT {
    let mut rect = bounds(rect);
    rect.left += inset;
    rect.top += inset;
    rect.right -= inset;
    rect.bottom -= inset;
    let radius = (radius - inset).max(0.0);
    D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    }
}

impl Frame<'_> {
    fn clear(&self, [r, g, b, a]: [f32; 4]) {
        // Backdrop samples are premultiplied. Clear expects straight RGBA.
        let rgba = if a > 0.0 {
            [r / a, g / a, b / a, a]
        } else {
            [0.0; 4]
        };
        unsafe {
            self.target.Clear(Some(&color(rgba)));
        }
    }

    pub(super) fn background(&self, rect: RECT, surface: [f32; 4]) {
        unsafe {
            self.target
                .PushAxisAlignedClip(&bounds(rect), D2D1_ANTIALIAS_MODE_ALIASED);
            self.clear(surface);
            self.target.PopAxisAlignedClip();
        }
    }

    pub(super) fn fill_px(&self, rect: RECT, radius: f32, rgba: [f32; 4]) {
        unsafe {
            self.brush.SetColor(&color(rgba));
            self.target
                .FillRoundedRectangle(&rounded(rect, radius, 0.0), &self.brush);
        }
    }

    pub(super) fn stroke_px(&self, rect: RECT, radius: f32, width: f32, rgba: [f32; 4]) {
        unsafe {
            self.brush.SetColor(&color(rgba));
            self.target.DrawRoundedRectangle(
                &rounded(rect, radius, width / 2.0),
                &self.brush,
                width,
                None,
            );
        }
    }

    pub(super) fn rim(&mut self, rect: RECT, radius: f32, gradient: style::ElevationGradient) {
        let stop = |position, rgba| D2D1_GRADIENT_STOP {
            position,
            color: color(rgba),
        };
        let stops = [
            stop(0.0, gradient.top),
            stop(gradient.stop, gradient.mid),
            stop(1.0, gradient.bottom),
        ];
        unsafe {
            let brush = self
                .target
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .and_then(|collection| {
                    self.target.CreateLinearGradientBrush(
                        &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                            startPoint: Vector2::new(0.0, rect.top as f32),
                            endPoint: Vector2::new(0.0, rect.bottom as f32),
                        },
                        None,
                        &collection,
                    )
                });
            match brush {
                Ok(brush) => {
                    self.target
                        .DrawRoundedRectangle(&rounded(rect, radius, 0.5), &brush, 1.0, None)
                }
                Err(error) => self.error = Some(error),
            }
        }
    }

    pub(super) fn label(&mut self, rect: RECT, text: &[u16], role: Text, rgb: u32) {
        if rect.right <= rect.left || rect.bottom <= rect.top || text.is_empty() || text == [0] {
            return;
        }
        if let Err(error) = self.draw_text(rect, text, role, rgb) {
            self.error = Some(error);
        }
    }

    fn draw_text(&self, rect: RECT, text: &[u16], role: Text, rgb: u32) -> WinResult<()> {
        let layout = self.renderer.layout(
            text,
            role,
            self.scale,
            rect.right - rect.left,
            rect.bottom - rect.top,
        )?;
        let mut origin = Vector2::new(rect.left as f32, rect.top as f32);
        unsafe {
            if matches!(role, Text::Icon(_) | Text::Close) {
                let ink = layout.GetOverhangMetrics()?;
                origin.x += (ink.left - ink.right) * 0.5;
                origin.y += (ink.top - ink.bottom) * 0.5;
            }
            self.brush.SetColor(&color(Palette::rgba(rgb, 1.0)));
            self.target
                .PushAxisAlignedClip(&bounds(rect), D2D1_ANTIALIAS_MODE_ALIASED);
            self.target
                .DrawTextLayout(origin, &layout, &self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
            self.target.PopAxisAlignedClip();
        }
        Ok(())
    }

    pub(super) fn caption_icon(&self, rect: RECT, source: &IWICFormatConverter) {
        // Optional decoration. Failure to convert it must not hide an error dialog.
        unsafe {
            if let Ok(bitmap) = self.target.CreateBitmapFromWicBitmap(source, None) {
                self.target.DrawBitmap(
                    &bitmap,
                    Some(&bounds(rect)),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }
    }

    pub(super) fn icon(&mut self, rect: RECT, size: f32, glyph: &str, rgb: u32) {
        let role = if glyph == style::CLOSE_ICON {
            Text::Close
        } else {
            Text::Icon(size)
        };
        self.label(rect, &super::wide(glyph), role, rgb);
    }

    pub(super) fn badge(&mut self, rect: RECT, glyph: &str, rgb: u32, dark: bool) {
        let radius = (rect.right - rect.left) as f32 * 0.5;
        self.fill_px(
            rect,
            radius,
            Palette::rgba(rgb, if dark { 0.14 } else { 0.11 }),
        );
        self.stroke_px(
            rect,
            radius,
            1.0,
            Palette::rgba(rgb, if dark { 0.24 } else { 0.20 }),
        );
        self.icon(rect, super::HEADING_GLYPH_SIZE, glyph, rgb);
    }

    pub(super) fn bounds(&self, rect: RECT) -> Bounds {
        Bounds::new(
            rect.left as f32 / self.scale,
            rect.top as f32 / self.scale,
            (rect.right - rect.left) as f32 / self.scale,
            (rect.bottom - rect.top) as f32 / self.scale,
        )
    }

    fn rect(&self, b: Bounds) -> RECT {
        let px = |v: f32| (v * self.scale).round() as i32;
        RECT {
            left: px(b.x),
            top: px(b.y),
            right: px(b.x + b.width),
            bottom: px(b.y + b.height),
        }
    }
}

impl Canvas for Frame<'_> {
    type Error = std::convert::Infallible;

    fn palette(&self) -> &Palette {
        self.palette
    }

    fn fill(&mut self, bounds: Bounds, radius: f32, tone: Tone) {
        self.fill_rgba(bounds, radius, Palette::rgba(tone.rgb(self.palette), 1.0));
    }

    fn fill_rgb(
        &mut self,
        bounds: Bounds,
        radius: f32,
        [r, g, b]: [f32; 3],
    ) -> Result<(), Self::Error> {
        self.fill_rgba(bounds, radius, [r, g, b, 1.0]);
        Ok(())
    }

    fn fill_rgba(&mut self, bounds: Bounds, radius: f32, rgba: [f32; 4]) {
        self.fill_px(self.rect(bounds), radius * self.scale, rgba);
    }

    fn stroke(&mut self, bounds: Bounds, radius: f32, thickness: f32, tone: Tone) {
        self.stroke_rgba(
            bounds,
            radius,
            thickness,
            Palette::rgba(tone.rgb(self.palette), 1.0),
        );
    }

    fn stroke_rgba(&mut self, bounds: Bounds, radius: f32, thickness: f32, rgba: [f32; 4]) {
        self.stroke_px(
            self.rect(bounds),
            radius * self.scale,
            thickness * self.scale,
            rgba,
        );
    }

    fn elevation_border(
        &mut self,
        bounds: Bounds,
        radius: f32,
        kind: style::ElevationKind,
        hover: f32,
        press: f32,
    ) {
        self.rim(
            self.rect(bounds),
            radius * self.scale,
            self.palette.elevation_gradient(kind, hover, press),
        );
    }

    fn text(&mut self, bounds: Bounds, label: &str, alignment: Alignment, tone: Tone) {
        debug_assert!(matches!(alignment, Alignment::Center));
        self.label(
            self.rect(bounds),
            &super::wide(label),
            Text::Button,
            tone.rgb(self.palette),
        );
    }
}

#[cfg(test)]
mod pixels;

#[test]
fn retries_one_failed_frame_and_discards_a_persistently_failing_target() {
    use windows::Win32::Foundation::E_FAIL;
    let renderer = Renderer::new(super::wide("Segoe UI")).unwrap();
    let palette = Palette::for_theme(true);
    let rect = RECT {
        right: 4,
        bottom: 4,
        ..Default::default()
    };
    assert!(super::material::with_dib(
        std::ptr::null_mut(),
        4,
        4,
        |dib| {
            for recover in [true, false] {
                let calls = Cell::new(0);
                let result =
                    renderer.draw(dib.dc(), rect, 1.0, &palette, [0.0; 4], &|frame, local| {
                        calls.set(calls.get() + 1);
                        if calls.get() == 1 || !recover {
                            frame.error = Some(windows::core::Error::from_hresult(E_FAIL));
                        } else {
                            frame.fill_px(local, 0.0, [1.0; 4]);
                        }
                    });
                assert_eq!(calls.get(), 2);
                assert_eq!(result.is_ok(), recover);
                if recover {
                    assert!(dib.pixels().iter().all(|px| *px == u32::MAX));
                } else {
                    assert!(renderer.target.take().is_none());
                }
            }
            true
        }
    ));
}

#[test]
fn long_progress_status_wraps_before_trimming_the_last_visible_line() {
    let renderer = Renderer::new(super::wide("Segoe UI")).unwrap();
    let text = super::wide("Downloading the next version of LucidDesk. ".repeat(6));
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let layout = renderer
            .layout(
                &text,
                Text::Status,
                scale,
                (160.0 * scale) as i32,
                (2.0 * super::PROGRESS_STATUS_HEIGHT as f32 * scale) as i32,
            )
            .unwrap();
        // DirectWrite includes hidden lines in the metrics with zero height.
        let mut lines = vec![DWRITE_LINE_METRICS::default(); text.len()];
        let mut count = 0;
        unsafe {
            layout
                .GetLineMetrics(Some(&mut lines), &raw mut count)
                .unwrap();
        }
        let visible: Vec<_> = lines[..count as usize]
            .iter()
            .filter(|line| line.height > 0.0)
            .collect();
        assert_eq!(visible.len(), 2);
        assert!(!visible[0].isTrimmed.as_bool());
        assert!(visible[1].isTrimmed.as_bool());
    }
}
