//! Canvas draw-pass lifetime, clipping and the few native operations absent from Canvas.
use super::native_graphics::{canvas_result, native_interface};
use luciddesk_window::control_style::ElevationGradient;
use windows::Win32::Graphics::Direct2D::{
    Common::D2D_RECT_F, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_DRAW_TEXT_OPTIONS_NONE,
    ID2D1Brush, ID2D1DeviceContext,
};
use windows::core::Result;
use windows::canvas as c;

mod brushes;
pub(super) use brushes::Brushes;
mod cache;
mod color_text;
mod svg;
mod target;
pub(super) use target::{Offscreen, SwapTarget};
pub(super) use cache::FrameCache;
pub(super) use color_text::{ColorLayout, emoji_character, emoji_cluster};

/// Canvas does not expose ellipsis trimming; keep this native operation at the boundary.
pub fn ellipsis(format: &c::TextFormat) -> Result<()> {
    ellipsis_delimiter(format, 0)
}

/// Vertically centered UI text. Apply trimming after the last format setting.
pub(super) fn label_format(
    family: &str,
    size: f32,
    weight: i32,
    alignment: c::TextAlignment,
    wrapping: c::WordWrapping,
    delimiter: Option<char>,
) -> Result<c::TextFormat> {
    let format = canvas_result(c::TextFormat::with_weight(family, size, c::FontWeight(weight)))?
        .with_alignment(alignment)
        .with_paragraph_alignment(c::ParagraphAlignment::Center)
        .with_word_wrapping(wrapping);
    ellipsis_delimiter(&format, delimiter.map_or(0, u32::from))?;
    Ok(format)
}

/// Apply OpenType tabular figures (`tnum`) to a DirectWrite text layout so digits align vertically.
pub(super) fn create_tabular_typography() -> Result<windows::Win32::Graphics::DirectWrite::IDWriteTypography> {
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
        DWriteCreateFactory, IDWriteFactory,
    };
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let typography = factory.CreateTypography()?;
        typography.AddFontFeature(DWRITE_FONT_FEATURE {
            nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
            parameter: 1,
        })?;
        Ok(typography)
    }
}

pub(super) fn apply_tabular_figures(
    layout: &c::TextLayout,
    typography: &windows::Win32::Graphics::DirectWrite::IDWriteTypography,
) -> Result<()> {
    use windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_RANGE;
    unsafe {
        layout.raw().SetTypography(
            typography,
            DWRITE_TEXT_RANGE {
                startPosition: 0,
                length: u32::MAX,
            },
        )
    }
}

/// Center the visible glyphs, rather than the font's asymmetric line box.
pub fn text_ink_center_offset(layout: &c::TextLayout) -> Result<f32> {
    let ink = unsafe { layout.raw().GetOverhangMetrics()? };
    Ok((ink.top - ink.bottom) * 0.5)
}

/// Preserve the final path component or extension when trimming long labels.
fn ellipsis_delimiter(format: &c::TextFormat, delimiter: u32) -> Result<()> {
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
        DWriteCreateFactory, IDWriteFactory,
    };
    apply_fallback(format)?;
    unsafe {
        let native = format.raw();
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let sign = factory.CreateEllipsisTrimmingSign(native)?;
        native.SetTrimming(
            &DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter,
                delimiterCount: u32::from(delimiter != 0),
            },
            &sign,
        )
    }
}

pub(super) fn glyph_format(family: &str, size: f32, alignment: c::TextAlignment) -> Result<c::TextFormat> {
    // windows-text 0.101 can panic during creation. DirectWrite keeps the
    // constructor fallible and supplies the HRESULT if the retry fails.
    match std::panic::catch_unwind(|| windows_text_glyph_format(family, size, alignment)) {
        Ok(format) => Ok(format),
        Err(_) => Ok(c::TextFormat::new(family, size)?
            .with_alignment(alignment)
            .with_paragraph_alignment(c::ParagraphAlignment::Center)
            .with_word_wrapping(c::WordWrapping::NoWrap)),
    }
}

pub(super) fn windows_text_glyph_format(
    family: &str, size: f32, alignment: c::TextAlignment,
) -> c::TextFormat {
    use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, IDWriteTextFormat1};
    use windows_text::{ParagraphAlignment, TextAlignment, TextFormat, WordWrapping};

    let format = TextFormat::new(family, size)
        .with_locale("en-us")
        .with_alignment(match alignment {
            c::TextAlignment::Leading => TextAlignment::Leading,
            c::TextAlignment::Center => TextAlignment::Center,
            c::TextAlignment::Trailing => TextAlignment::Trailing,
        })
        .with_paragraph_alignment(ParagraphAlignment::Center)
        .with_word_wrapping(WordWrapping::NoWrap);
    let native: &IDWriteTextFormat = format.as_interface::<IDWriteTextFormat1>();
    native.clone().into()
}

/// Prefer the language default for missing text glyphs, then Windows fallback.
/// The format owns the mapping; no COM objects survive in thread-local caches.
pub fn apply_fallback(format: &c::TextFormat) -> Result<()> {
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_UNICODE_RANGE, DWriteCreateFactory,
        IDWriteFactory2, IDWriteTextFormat1,
    };
    use windows::core::PCWSTR;
    unsafe {
        let factory: IDWriteFactory2 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let builder = factory.CreateFontFallbackBuilder()?;
        let wide: Vec<u16> = crate::i18n::default_font()
            .encode_utf16()
            .chain(Some(0))
            .collect();
        // Private-use icons keep their dedicated font mapping.
        builder.AddMapping(
            &[
                DWRITE_UNICODE_RANGE {
                    first: 0,
                    last: 0xd7ff,
                },
                DWRITE_UNICODE_RANGE {
                    first: 0xf900,
                    last: 0xeffff,
                },
            ],
            &[wide.as_ptr()],
            None,
            PCWSTR::null(),
            PCWSTR::null(),
            1.0,
        )?;
        builder.AddMappings(&factory.GetSystemFontFallback()?)?;
        let native: IDWriteTextFormat1 = native_interface(format.raw())?;
        native.SetFontFallback(&builder.CreateFontFallback()?)
    }
}

/// Normalize source-over alpha for four axial, four diagonal and (when
/// adaptive) eight outer taps. Both D2D and the GPU text layer use this kernel.
/// Attenuate text shadow opacity proportionally for semi-transparent glyphs
/// (such as disabled `←`/`🏠` header buttons or muted column metadata) so a
/// dark drop shadow never bleeds through a translucent stroke and turns it gray.
pub(super) fn shadow_alpha_scale(alpha: f32) -> f32 {
    if alpha >= 0.999 {
        1.0
    } else {
        ((alpha - 0.30) / 0.70).clamp(0.0, 1.0).powi(2)
    }
}

/// Normalize source-over alpha for the active text shadow style.
/// Both Auto and On modes share the same kernel shape for a given style, and
/// both D2D and the GPU text layer use this exact curve.
pub(super) fn shadow_weights(opacity: f32, style: luciddesk_core::TextShadowStyle) -> [f32; 4] {
    let transmittance = (1.0 - opacity.clamp(0.0, 1.0)).max(1e-6);
    match style {
        luciddesk_core::TextShadowStyle::Windows => {
            // 13-tap directional drop shadow centered at (+0.5, +1.0) DIP,
            // calibrated against native Windows DrawShadowText(2, 2).
            let alpha = |weight: f32| 1.0 - transmittance.powf(weight / 6.5);
            [alpha(1.5), alpha(1.15), alpha(0.80), alpha(0.45)]
        }
        luciddesk_core::TextShadowStyle::Soft => {
            // 16-tap soft halo with a gentle downward drop-shadow bias (+0.45 DIP).
            let alpha = |weight: f32| 1.0 - transmittance.powf(weight / 10.0);
            [0.0, alpha(0.90), alpha(0.55), alpha(0.35)]
        }
    }
}

struct ShadowBrushes {
    style: luciddesk_core::TextShadowStyle,
    core: Option<std::rc::Rc<c::Brush>>,
    axis: std::rc::Rc<c::Brush>,
    diagonal: std::rc::Rc<c::Brush>,
    outer: std::rc::Rc<c::Brush>,
}

pub(super) fn for_each_shadow_tap(
    x: f32,
    y: f32,
    style: luciddesk_core::TextShadowStyle,
    mut draw: impl FnMut(usize, f32, f32),
) {
    match style {
        luciddesk_core::TextShadowStyle::Windows => {
            let (cx, cy) = (x + 0.5, y + 1.0);
            draw(0, cx, cy);
            for (dx, dy) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
                draw(1, cx + dx, cy + dy);
                draw(2, cx + (dx - dy) * 0.9, cy + (dy + dx) * 0.9);
                draw(3, cx + 1.8 * dx, cy + 1.8 * dy);
            }
        }
        luciddesk_core::TextShadowStyle::Soft => {
            let y = y + 0.45;
            for (dx, dy) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
                draw(1, x + dx, y + dy);
                draw(2, x + (dx - dy) * 0.7, y + (dy + dx) * 0.7);
                for offset in [-0.7, 0.7] {
                    draw(3, x + 1.75 * dx - offset * dy, y + 1.75 * dy + offset * dx);
                }
            }
        }
    }
}

fn shadow_taps(
    session: &c::DrawingSession<'_>,
    layout: &c::TextLayout,
    x: f32,
    y: f32,
    brushes: &ShadowBrushes,
) {
    for_each_shadow_tap(x, y, brushes.style, |ring, tx, ty| {
        let brush = match ring {
            0 => brushes.core.as_deref(),
            1 => Some(&*brushes.axis),
            2 => Some(&*brushes.diagonal),
            _ => Some(&*brushes.outer),
        };
        if let Some(brush) = brush {
            c::draw_text_layout(session, c::Vector2::new(tx, ty), layout, brush);
        }
    });
}

pub(super) fn snap_rect(rect: c::Rect, scale: f32) -> c::Rect {
    let snap = |v: f32| (v * scale).round() / scale;
    let left = snap(rect.left);
    let top = snap(rect.top);
    c::Rect {
        left,
        top,
        right: snap(rect.right).max(left),
        bottom: snap(rect.bottom).max(top),
    }
}

/// Center the stroke inside a pixel-aligned rectangle.
pub(super) fn inside_edge(rect: c::Rect, radius: f32, stroke: f32) -> c::RoundedRect {
    let inset = stroke * 0.5;
    let edge = c::Rect::from_xywh(
        rect.left + inset,
        rect.top + inset,
        (rect.width() - stroke).max(0.0),
        (rect.height() - stroke).max(0.0),
    );
    c::RoundedRect::uniform(edge, (radius - inset).max(0.0))
}

pub struct DrawPass<'a> {
    cache: Option<&'a std::cell::RefCell<FrameCache>>,
    text_shadow: std::cell::RefCell<Option<ShadowBrushes>>,
    shadow_state: std::cell::Cell<(f32, f32, luciddesk_core::TextShadowStyle)>,
    shadow_style_kind: luciddesk_core::TextShadowStyle,
    default_shadow: f32,
    default_light: bool,
    session: c::DrawingSession<'a>,
    native: &'a ID2D1DeviceContext,
    active: bool,
}

pub(super) struct BitmapBrush {
    bitmap: windows::Win32::Graphics::Direct2D::ID2D1Bitmap1,
    brush: windows::Win32::Graphics::Direct2D::ID2D1BitmapBrush1,
    width: u32,
    height: u32,
}

impl BitmapBrush {
    /// Upload either the full image or a dirty sub-rectangle into the existing
    /// GPU bitmap via `CopyFromMemory`, avoiding COM bitmap/brush reallocation.
    pub(super) fn update_rect(
        &self,
        pixels: &[u8],
        rect: Option<(u32, u32, u32, u32)>,
    ) -> Result<()> {
        use windows::Win32::Foundation::E_INVALIDARG;
        use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_U;
        let invalid = || windows::core::Error::from_hresult(E_INVALIDARG);
        let pitch = self.width.checked_mul(4).ok_or_else(invalid)?;
        if (pitch as usize).checked_mul(self.height as usize) != Some(pixels.len()) {
            return Err(invalid());
        }
        if let Some((left, top, right, bottom)) = rect {
            if left >= right || top >= bottom || right > self.width || bottom > self.height {
                return Ok(());
            }
            let dst = D2D_RECT_U { left, top, right, bottom };
            let offset = (top as usize * self.width as usize + left as usize) * 4;
            unsafe {
                self.bitmap.CopyFromMemory(
                    Some(&dst),
                    pixels.as_ptr().add(offset).cast(),
                    pitch,
                )
            }
        } else {
            unsafe { self.bitmap.CopyFromMemory(None, pixels.as_ptr().cast(), pitch) }
        }
    }
}

#[must_use]
pub(super) struct Clip<'a>(&'a ID2D1DeviceContext);

impl Drop for Clip<'_> {
    fn drop(&mut self) {
        unsafe { self.0.PopAxisAlignedClip() };
    }
}

pub(super) struct OpacityLayer<'a>(&'a ID2D1DeviceContext);

pub(super) struct TransformGuard<'a> {
    native: &'a ID2D1DeviceContext,
    previous: windows_numerics::Matrix3x2,
}

impl Drop for TransformGuard<'_> {
    fn drop(&mut self) {
        unsafe { self.native.SetTransform(&self.previous) };
    }
}

/// Schedule control repainting only while the last visible frame was moving.
#[derive(Default)]
pub(super) struct ControlRedraw(super::frame_clock::FrameTimer<0x4c46>);

impl ControlRedraw {
    pub fn tick(&mut self, hwnd: windows_sys::Win32::Foundation::HWND, msg: u32, wp: usize, lp: isize) -> bool {
        self.tick_region(hwnd, msg, wp, lp, None)
    }

    pub fn tick_region(
        &mut self, hwnd: windows_sys::Win32::Foundation::HWND, msg: u32, wp: usize, lp: isize,
        region: Option<&windows_sys::Win32::Foundation::RECT>,
    ) -> bool {
        if !self.0.tick(hwnd, msg, wp, lp) { return false; }
        self.sync(hwnd, true);
        if self.0.active() {
            unsafe { windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, region.map_or(std::ptr::null(), std::ptr::from_ref), 0); }
        }
        true
    }

    pub fn sync(&mut self, hwnd: windows_sys::Win32::Foundation::HWND, playing: bool) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};
        if playing && unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 } {
            self.0.start(hwnd);
        } else {
            self.0.stop(hwnd);
        }
    }
}

impl Drop for OpacityLayer<'_> {
    fn drop(&mut self) {
        unsafe { self.0.PopLayer() };
    }
}

pub fn draw<T>(
    target: &ID2D1DeviceContext,
    scale: f32,
    paint: impl FnOnce(&mut DrawPass<'_>) -> Result<T>,
) -> Result<T> {
    draw_inner(target, scale, None, paint)
}

pub(super) fn draw_cached<T>(
    target: &ID2D1DeviceContext,
    scale: f32,
    cache: &std::cell::RefCell<FrameCache>,
    paint: impl FnOnce(&mut DrawPass<'_>) -> Result<T>,
) -> Result<T> {
    cache.borrow_mut().begin(target, scale);
    draw_inner(target, scale, Some(cache), paint)
}

fn draw_inner<T>(
    target: &ID2D1DeviceContext,
    scale: f32,
    cache: Option<&std::cell::RefCell<FrameCache>>,
    paint: impl FnOnce(&mut DrawPass<'_>) -> Result<T>,
) -> Result<T> {
    unsafe {
        target.SetDpi(96.0 * scale, 96.0 * scale);
        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        target.BeginDraw();
    }
    let session = c::DrawingSession::from_borrowed_context(target, c::Matrix3x2::identity());
    let mut pass = DrawPass {
        cache,
        text_shadow: Default::default(),
        shadow_state: std::cell::Cell::new((-1.0, 0.0, luciddesk_core::TextShadowStyle::Windows)),
        shadow_style_kind: luciddesk_core::TextShadowStyle::Windows,
        default_shadow: 0.0,
        default_light: true,
        session,
        native: target,
        active: true,
    };
    // Scope clips and layers to the callback. On error or panic, Drop still
    // closes the pass without masking the original failure.
    let value = paint(&mut pass)?;
    pass.end_draw()?;
    Ok(value)
}

impl<'a> std::ops::Deref for DrawPass<'a> {
    type Target = c::DrawingSession<'a>;
    fn deref(&self) -> &Self::Target {
        &self.session
    }
}

impl DrawPass<'_> {
    /// Panels scroll and repaint in small clips. Reuse each visible layout
    /// directly instead of allocating a full-window mask on every frame.
    pub(super) fn set_text_shadow(
        &mut self,
        light_text: bool,
        opacity: f32,
        style: luciddesk_core::TextShadowStyle,
    ) {
        self.default_shadow = opacity;
        self.default_light = light_text;
        self.shadow_style_kind = style;
        self.select_text_shadow(if light_text { 1.0 } else { 0.0 }, None);
    }

    pub(super) fn select_text_shadow(&self, ink: f32, local: Option<f32>) {
        self.select_text_shadow_scaled(ink, local, 1.0);
    }

    pub(super) fn select_text_shadow_scaled(&self, ink: f32, local: Option<f32>, glyph_alpha: f32) {
        let base_opacity = match local {
            Some(opacity) => opacity,
            None => {
                if self.default_shadow <= 0.0 {
                    0.0
                } else {
                    let unpolarized = if self.default_light {
                        self.default_shadow
                    } else {
                        self.default_shadow / super::theme::DARK_INK_SHADOW_SCALE
                    };
                    unpolarized * super::theme::shadow_ink_scale(ink)
                }
            }
        };
        let opacity = base_opacity * shadow_alpha_scale(glyph_alpha);
        let style_kind = self.shadow_style_kind;
        let state = (ink, opacity, style_kind);
        if self.shadow_state.replace(state) == state {
            return;
        }
        // Invalidate lazy direct-tap fallback brushes; cached passes blit a GPU
        // shadow bitmap and never allocate per-ring brushes unless falling back.
        self.text_shadow.replace(None);
    }

    fn shadow_layout(&self, layout: &c::TextLayout, x: f32, y: f32) {
        let (ink, opacity, style_kind) = self.shadow_state.get();
        if opacity <= 0.0 {
            return;
        }
        let tone = 1.0 - ink;
        if let Some(cache) = self.cache
            && let Some(cached) =
                cache
                    .borrow_mut()
                    .shadow_bitmap(self.native, layout, (x, y), tone, opacity, style_kind)
        {
            use windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR;
            let dest = D2D_RECT_F {
                left: x + cached.offset_x,
                top: y + cached.offset_y,
                right: x + cached.offset_x + cached.width_dip,
                bottom: y + cached.offset_y + cached.height_dip,
            };
            unsafe {
                self.native.DrawBitmap(
                    &cached.bitmap,
                    Some(&dest),
                    1.0,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    None,
                    None,
                );
            }
            return;
        }
        if self.text_shadow.borrow().is_none() {
            let [core, axis, diagonal, outer] = shadow_weights(opacity, style_kind);
            let brush = |alpha| self.cached_solid_brush(c::ColorF::new(tone, tone, tone, alpha));
            let core_brush = if core > 0.0 { brush(core).ok() } else { None };
            self.text_shadow.replace(match (brush(axis), brush(diagonal), brush(outer)) {
                (Ok(axis), Ok(diagonal), Ok(outer)) => Some(ShadowBrushes {
                    style: style_kind,
                    core: core_brush,
                    axis,
                    diagonal,
                    outer,
                }),
                _ => None,
            });
        }
        let shadow = self.text_shadow.borrow();
        let Some(brushes) = shadow.as_ref() else { return; };
        shadow_taps(&self.session, layout, x, y, brushes);
    }

    pub(super) fn fill_highlight(&self, shape: &c::RoundedRect, brush: &c::Brush, amount: f32) {
        with_brush_opacity(brush, amount, || self.fill_rounded_rect(shape, brush));
    }

    pub(super) fn opacity_layer(&self, bounds: &c::Rect, opacity: f32) -> Option<OpacityLayer<'_>> {
        use windows::Win32::Graphics::Direct2D::{D2D1_LAYER_PARAMETERS1, ID2D1Layer};
        if opacity >= 1.0 { return None; }
        let parameters = D2D1_LAYER_PARAMETERS1 {
            contentBounds: D2D_RECT_F {
                left: bounds.left, top: bounds.top, right: bounds.right, bottom: bounds.bottom,
            },
            maskTransform: windows_numerics::Matrix3x2 { m11: 1.0, m22: 1.0, ..Default::default() },
            opacity: opacity.max(0.0),
            ..Default::default()
        };
        unsafe { self.native.PushLayer(&parameters, None::<&ID2D1Layer>) };
        Some(OpacityLayer(self.native))
    }

    pub(super) fn rounded_clip_layer(&self, shape: &c::RoundedRect) -> Option<OpacityLayer<'_>> {
        use std::mem::ManuallyDrop;
        use windows::Win32::Graphics::Direct2D::{
            D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT, ID2D1Geometry, ID2D1Layer,
        };
        if shape.radius_x <= 0.0 || shape.radius_y <= 0.0 {
            return None;
        }
        let rect = D2D_RECT_F {
            left: shape.rect.left,
            top: shape.rect.top,
            right: shape.rect.right,
            bottom: shape.rect.bottom,
        };
        let rounded = D2D1_ROUNDED_RECT {
            rect,
            radiusX: shape.radius_x,
            radiusY: shape.radius_y,
        };
        let create = || -> Option<ID2D1Geometry> {
            let factory = unsafe { self.native.GetFactory() }.ok()?;
            Some(unsafe { factory.CreateRoundedRectangleGeometry(&rounded) }.ok()?.into())
        };
        let geometry = match self.cache {
            Some(cache) => cache.borrow_mut().rounded_clip(rounded, create)?,
            None => create()?,
        };
        let parameters = D2D1_LAYER_PARAMETERS1 {
            contentBounds: rect,
            geometricMask: ManuallyDrop::new(Some(geometry)),
            maskTransform: windows_numerics::Matrix3x2 {
                m11: 1.0,
                m22: 1.0,
                ..Default::default()
            },
            opacity: 1.0,
            ..Default::default()
        };
        unsafe {
            self.native.PushLayer(&parameters, None::<&ID2D1Layer>);
            ManuallyDrop::into_inner(parameters.geometricMask);
        }
        Some(OpacityLayer(self.native))
    }

    pub(super) fn bitmap_brush(
        &self, pixels: &[u8], width: u32, height: u32,
    ) -> Result<BitmapBrush> {
        use windows::Win32::Graphics::Direct2D::{
            Common::D2D_SIZE_U, D2D1_BITMAP_BRUSH_PROPERTIES1, D2D1_BITMAP_OPTIONS,
            D2D1_INTERPOLATION_MODE_LINEAR,
        };
        use windows::Win32::Foundation::E_INVALIDARG;
        let invalid = || windows::core::Error::from_hresult(E_INVALIDARG);
        let pitch = width.checked_mul(4).ok_or_else(invalid)?;
        if width == 0 || height == 0 || (pitch as usize).checked_mul(height as usize) != Some(pixels.len()) {
            return Err(invalid());
        }
        let bitmap_properties = target::bitmap_properties(D2D1_BITMAP_OPTIONS::default());
        let brush_properties = D2D1_BITMAP_BRUSH_PROPERTIES1 {
            interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
            ..Default::default()
        };
        let (bitmap, brush) = unsafe {
            let bitmap = self.native.CreateBitmap(
                D2D_SIZE_U { width, height }, Some(pixels.as_ptr().cast()), pitch, &bitmap_properties,
            )?;
            let brush = self.native.CreateBitmapBrush(&bitmap, Some(&brush_properties), None)?;
            (bitmap, brush)
        };
        Ok(BitmapBrush { bitmap, brush, width, height })
    }

    pub(super) fn fill_bitmap_rounded_rect(
        &self,
        shape: &c::RoundedRect,
        brush: &BitmapBrush,
    ) {
        use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
        let c::Rect { left, top, right, bottom } = shape.rect;
        if right <= left || bottom <= top {
            return;
        }
        let transform = windows_numerics::Matrix3x2 {
            m11: (right - left) / brush.width as f32,
            m22: (bottom - top) / brush.height as f32,
            m31: left,
            m32: top,
            ..Default::default()
        };
        let rounded = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left, top, right, bottom },
            radiusX: shape.radius_x,
            radiusY: shape.radius_y,
        };
        unsafe {
            brush.brush.SetTransform(&transform);
            self.native.FillRoundedRectangle(&rounded, &*brush.brush);
        }
    }

    pub(super) fn draw_elevation_border(
        &self,
        shape: &c::RoundedRect,
        stops: ElevationGradient,
        stable: bool,
        thickness: f32,
    ) {
        self.stroke_elevation_border(shape, stops, stable, thickness, thickness * 0.5);
    }

    pub(super) fn draw_clipped_elevation_border(
        &self,
        shape: &c::RoundedRect,
        stops: ElevationGradient,
        thickness: f32,
    ) {
        // The visual clips the outer half. Paint across the clip edge so the
        // compositor applies outer coverage only once.
        self.stroke_elevation_border(shape, stops, true, thickness * 2.0, 0.0);
    }

    fn stroke_elevation_border(
        &self,
        shape: &c::RoundedRect,
        stops: ElevationGradient,
        stable: bool,
        thickness: f32,
        inset: f32,
    ) {
        use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
        let rect = D2D_RECT_F {
            left: shape.rect.left + inset,
            top: shape.rect.top + inset,
            right: shape.rect.right - inset,
            bottom: shape.rect.bottom - inset,
        };
        if rect.right <= rect.left || rect.bottom <= rect.top {
            return;
        }
        let gradient = match self.cache.filter(|_| stable) {
            Some(cache) => cache.borrow_mut().gradient(self.native, stops),
            None => create_elevation_gradient(self.native, stops),
        };
        let Ok(gradient) = gradient else { return; };
        let half_w = (shape.rect.right - shape.rect.left) * 0.5;
        let half_h = (shape.rect.bottom - shape.rect.top) * 0.5;
        let (rx, ry) = if (shape.radius_x - shape.radius_y).abs() <= f32::EPSILON {
            let r = shape.radius_x.clamp(0.0, half_w.min(half_h));
            (r, r)
        } else {
            (shape.radius_x.clamp(0.0, half_w), shape.radius_y.clamp(0.0, half_h))
        };
        unsafe {
            gradient.SetStartPoint(windows_numerics::Vector2::new(rect.left, rect.top));
            gradient.SetEndPoint(windows_numerics::Vector2::new(rect.left, rect.bottom));
            let rounded = D2D1_ROUNDED_RECT {
                rect,
                radiusX: (rx - inset).max(0.0),
                radiusY: (ry - inset).max(0.0),
            };
            self.native.DrawRoundedRectangle(&rounded, &*gradient, thickness, None);
        }
    }

    pub(super) fn fill_linear_gradient_rounded_rect(
        &self,
        shape: &c::RoundedRect,
        stops: ElevationGradient,
        horizontal: bool,
    ) {
        use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
        let rect = D2D_RECT_F {
            left: shape.rect.left,
            top: shape.rect.top,
            right: shape.rect.right,
            bottom: shape.rect.bottom,
        };
        if rect.right <= rect.left || rect.bottom <= rect.top {
            return;
        }
        let gradient = match self.cache {
            Some(cache) => cache.borrow_mut().gradient(self.native, stops),
            None => create_elevation_gradient(self.native, stops),
        };
        let Ok(gradient) = gradient else { return; };
        unsafe {
            gradient.SetStartPoint(windows_numerics::Vector2::new(rect.left, rect.top));
            gradient.SetEndPoint(if horizontal {
                windows_numerics::Vector2::new(rect.right, rect.top)
            } else {
                windows_numerics::Vector2::new(rect.left, rect.bottom)
            });
            let rounded = D2D1_ROUNDED_RECT {
                rect,
                radiusX: shape.radius_x,
                radiusY: shape.radius_y,
            };
            self.native.FillRoundedRectangle(&rounded, &*gradient);
        }
    }

    pub(super) fn translated(&self, dx: f32, dy: f32) -> Option<TransformGuard<'_>> {
        if dx.abs() < 0.01 && dy.abs() < 0.01 {
            return None;
        }
        let mut previous = windows_numerics::Matrix3x2::default();
        unsafe {
            self.native.GetTransform(&raw mut previous);
            let mut next = previous;
            next.m31 += dx;
            next.m32 += dy;
            self.native.SetTransform(&next);
        }
        Some(TransformGuard {
            native: self.native,
            previous,
        })
    }

    pub(super) fn rotated_icon(
        &self, text: &str, format: &c::TextFormat, bounds: &c::Rect, brush: &c::Brush, radians: f32,
    ) {
        let x = (bounds.left + bounds.right) * 0.5;
        let y = (bounds.top + bounds.bottom) * 0.5;
        let (sin, cos) = radians.sin_cos();
        let mut previous = windows_numerics::Matrix3x2::default();
        let _clip = self.clip(bounds);
        unsafe {
            self.native.GetTransform(&raw mut previous);
            let rotation = windows_numerics::Matrix3x2 {
                m11: cos,
                m12: sin,
                m21: -sin,
                m22: cos,
                m31: x - x * cos + y * sin + previous.m31,
                m32: y - x * sin - y * cos + previous.m32,
            };
            self.native.SetTransform(&rotation);
        }
        let _restore = TransformGuard { native: self.native, previous };
        self.clipped_icon(text, format, bounds, brush);
    }

    pub fn cached_solid_brush(&self, color: c::ColorF) -> windows_core::Result<std::rc::Rc<c::Brush>> {
        match self.cache {
            Some(cache) => cache.borrow_mut().brush(&self.session, color),
            None => self.session.create_solid_brush(color).map(std::rc::Rc::new),
        }
    }
    pub fn plugin_context(&self) -> *mut std::ffi::c_void {
        use windows::core::Interface;
        self.native.as_raw()
    }

    /// Center the visible glyph, not the font's line box. MDL2's em-square
    /// placement differs from the UI text font and from Segoe Fluent Icons.
    pub fn clipped_icon(
        &self,
        text: &str,
        format: &c::TextFormat,
        bounds: &c::Rect,
        brush: &c::Brush,
    ) {
        if self.draw_clipped_icon(text, format, bounds, brush, false).is_err() {
            self.clipped_text(text, format, bounds, brush);
        }
    }

    pub(super) fn clipped_emoji_icon(
        &self, text: &str, format: &c::TextFormat, bounds: &c::Rect, brush: &c::Brush,
    ) -> Result<()> {
        self.draw_clipped_icon(text, format, bounds, brush, true)
    }

    fn draw_clipped_icon(
        &self, text: &str, format: &c::TextFormat, bounds: &c::Rect, brush: &c::Brush,
        color: bool,
    ) -> Result<()> {
        let size = (bounds.width(), bounds.height());
        let (layout, offset) = canvas_result(match self.cache {
            Some(cache) => cache.borrow_mut().icon(text, format, size),
            None => c::TextLayout::new(text, format, size.0, size.1).map(|layout| {
                let offset = text_ink_center_offset(&layout).unwrap_or(0.0);
                (layout, offset)
            }),
        })?;
        let options = if color {
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT
        } else {
            D2D1_DRAW_TEXT_OPTIONS_NONE
        };
        let origin = c::Vector2::new(bounds.left, bounds.top + offset);
        self.with_clip(bounds, || {
            self.shadow_layout(&layout, origin.x, origin.y);
            unsafe { self.native.DrawTextLayout(origin, layout.raw(), native_brush(brush), options) };
        });
        Ok(())
    }

    pub(super) fn clipped_native_icon(
        &self,
        layout: &windows::Win32::Graphics::DirectWrite::IDWriteTextLayout,
        bounds: &c::Rect,
        brush: &c::Brush,
    ) -> Result<()> {
        let ink = unsafe { layout.GetOverhangMetrics()? };
        let origin = windows_numerics::Vector2::new(
            bounds.left + (ink.left - ink.right) * 0.5,
            bounds.top + (ink.top - ink.bottom) * 0.5,
        );
        self.with_clip(bounds, || unsafe {
            self.native.DrawTextLayout(origin, layout, native_brush(brush), D2D1_DRAW_TEXT_OPTIONS_NONE);
        });
        Ok(())
    }

    pub fn clipped_text(
        &self,
        text: &str,
        format: &c::TextFormat,
        bounds: &c::Rect,
        brush: &c::Brush,
    ) {
        if self.shadow_state.get().1 > 0.0 {
            self.clipped_cached_text(text, format, bounds, brush);
            return;
        }
        self.draw_plain_text(text, format, bounds, brush);
    }

    pub(super) fn draw_plain_text(
        &self, text: &str, format: &c::TextFormat, bounds: &c::Rect, brush: &c::Brush,
    ) {
        self.with_clip(bounds, || c::draw_text(&self.session, text, format, bounds, brush));
    }

    pub(super) fn clipped_cached_text(
        &self, text: &str, format: &c::TextFormat, bounds: &c::Rect, brush: &c::Brush,
    ) {
        self.clipped_cached_text_inner(text, format, bounds, brush, false);
    }

    pub(super) fn clipped_tabular_text(
        &self, text: &str, format: &c::TextFormat, bounds: &c::Rect, brush: &c::Brush,
    ) {
        self.clipped_cached_text_inner(text, format, bounds, brush, true);
    }

    fn clipped_cached_text_inner(
        &self, text: &str, format: &c::TextFormat, bounds: &c::Rect, brush: &c::Brush, tabular: bool,
    ) {
        let size = (bounds.width(), bounds.height());
        if text.is_empty() || size.0 <= 0.0 || size.1 <= 0.0 {
            return;
        }
        let layout = self.cache.and_then(|cache| {
            cache.borrow_mut().text_layout(text, format, size, tabular).ok()
        });
        if let Some(layout) = layout {
            self.clipped_layout_in(&layout, bounds, brush);
        } else {
            self.draw_plain_text(text, format, bounds, brush);
        }
    }
    pub fn clipped_layout(&self, layout: &c::TextLayout, x: f32, y: f32, brush: &c::Brush) {
        let metrics = layout.metrics();
        let bounds = c::Rect::from_xywh(x, y, metrics.layout_width, metrics.layout_height);
        self.clipped_layout_in(layout, &bounds, brush);
    }

    pub(super) fn clipped_layout_in(&self, layout: &c::TextLayout, bounds: &c::Rect, brush: &c::Brush) {
        self.with_clip(bounds, || {
            self.shadow_layout(layout, bounds.left, bounds.top);
            c::draw_text_layout(&self.session, c::Vector2::new(bounds.left, bounds.top), layout, brush);
        });
    }

    pub(super) fn layout_with_shadow(
        &self,
        layout: &c::TextLayout,
        x: f32,
        y: f32,
        clip: &c::Rect,
        brush: &c::Brush,
    ) {
        self.with_clip(clip, || {
            self.shadow_layout(layout, x, y);
            c::draw_text_layout(&self.session, c::Vector2::new(x, y), layout, brush);
        });
    }

    pub(super) fn size_dip(&self) -> (f32, f32) {
        let size = unsafe { self.native.GetSize() };
        (size.width, size.height)
    }

    /// The clip must be released before the draw pass can call `EndDraw`.
    pub(super) fn clip(&self, rect: &c::Rect) -> Clip<'_> {
        let c::Rect { left, top, right, bottom } = *rect;
        unsafe {
            self.native.PushAxisAlignedClip(
                &D2D_RECT_F { left, top, right, bottom },
                D2D1_ANTIALIAS_MODE_ALIASED,
            );
        }
        Clip(self.native)
    }

    fn end_draw(&mut self) -> Result<()> {
        self.active = false;
        unsafe { self.native.EndDraw(None, None) }
    }
}

// Canvas and the generated bindings expose the same ID2D1Brush interface.
// Borrow it for the draw, just like the Canvas text functions.
fn native_brush(brush: &c::Brush) -> &ID2D1Brush {
    use c::Paint;
    use windows_core::Interface;
    brush.as_raw_brush().as_interface::<ID2D1Brush>()
}

struct BrushOpacityGuard<'a> {
    native: &'a ID2D1Brush,
    previous: f32,
}

impl Drop for BrushOpacityGuard<'_> {
    fn drop(&mut self) {
        unsafe { self.native.SetOpacity(self.previous) };
    }
}

/// Fade one primitive while preserving the palette brush for its next draw.
pub(super) fn with_brush_opacity(brush: &c::Brush, amount: f32, draw: impl FnOnce()) {
    if amount >= 1.0 {
        draw();
    } else if amount > 0.0 {
        let native = native_brush(brush);
        let previous = unsafe { native.GetOpacity() };
        unsafe { native.SetOpacity(previous * amount) };
        let _restore = BrushOpacityGuard { native, previous };
        draw();
    }
}

fn create_elevation_gradient(
    context: &ID2D1DeviceContext,
    stops: ElevationGradient,
) -> Result<windows::Win32::Graphics::Direct2D::ID2D1LinearGradientBrush> {
    use windows::Win32::Graphics::Direct2D::{
        Common::{D2D1_COLOR_F, D2D1_GRADIENT_STOP}, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
        D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, ID2D1RenderTarget,
    };
    let stop = |position, [r, g, b, a]: [f32; 4]| D2D1_GRADIENT_STOP { position, color: D2D1_COLOR_F { r, g, b, a } };
    let stops = [stop(0.0, stops.top), stop(stops.stop.clamp(0.05, 0.95), stops.mid), stop(1.0, stops.bottom)];
    unsafe {
        let collection = ID2D1RenderTarget::CreateGradientStopCollection(
            context, &stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP,
        )?;
        let properties = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: windows_numerics::Vector2::new(0.0, 0.0),
            endPoint: windows_numerics::Vector2::new(0.0, 1.0),
        };
        context.CreateLinearGradientBrush(&properties, None, &collection)
    }
}

impl Drop for DrawPass<'_> {
    fn drop(&mut self) {
        if self.active {
            let _ = self.end_draw();
        }
    }
}

#[cfg(test)]
mod tests;
