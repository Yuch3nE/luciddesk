//! Borrow a host draw pass; the host owns BeginDraw/EndDraw and the composition surface.
use windows::Win32::Graphics::{Direct2D::Common::D2D_RECT_F, Direct2D::*, DirectWrite::*};
use windows::core::{Interface, Result};
use windows_canvas as c;

pub fn canvas_result<T>(r: windows::core::Result<T>) -> Result<T> {
    r.map_err(|e| windows::core::Error::from_hresult(windows::core::HRESULT(e.code().0)))
}
pub fn ellipsis(format: &c::TextFormat) -> Result<()> {
    unsafe {
        let ptr = format.raw().as_raw();
        let native = IDWriteTextFormat::from_raw_borrowed(&ptr).unwrap();
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let sign = factory.CreateEllipsisTrimmingSign(native)?;
        native.SetTrimming(
            &DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                ..Default::default()
            },
            &sign,
        ).ok()
    }
}
/// Renderer-local, bounded solid colors and cached stroke styles; no resources cross the plugin boundary.
#[derive(Default)]
pub(crate) struct Brushes {
    context: Option<ID2D1DeviceContext>,
    colors: Vec<(c::ColorF, std::rc::Rc<c::Brush>)>,
    round_stroke: Option<ID2D1StrokeStyle>,
    dashed_stroke: Option<ID2D1StrokeStyle>,
}
impl Brushes {
    fn sync_context(&mut self, target: &DrawPass<'_>) {
        if self.context.as_ref() != Some(target.native) {
            self.colors.clear();
            self.round_stroke = None;
            self.dashed_stroke = None;
            self.context = Some(target.native.clone());
        }
    }
    pub fn get(&mut self, target: &DrawPass<'_>, color: c::ColorF) -> windows::core::Result<std::rc::Rc<c::Brush>> {
        self.sync_context(target);
        if let Some((_, brush)) = self.colors.iter().find(|(cached, _)| *cached == color) {
            return Ok(brush.clone());
        }
        let brush = std::rc::Rc::new(target.create_solid_brush(color)?);
        // Theme changes or future dynamic colors must not grow the cache forever.
        if self.colors.len() == 64 { self.colors.clear(); }
        self.colors.push((color, brush.clone()));
        Ok(brush)
    }
    pub fn round_stroke(&mut self, target: &DrawPass<'_>) -> Result<ID2D1StrokeStyle> {
        const D2D1_CAP_STYLE_ROUND: D2D1_CAP_STYLE = 2;
        const D2D1_LINE_JOIN_ROUND: D2D1_LINE_JOIN = 2;
        const D2D1_DASH_STYLE_SOLID: D2D1_DASH_STYLE = 0;
        self.sync_context(target);
        if let Some(style) = &self.round_stroke {
            return Ok(style.clone());
        }
        let props = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 1.0,
            dashStyle: D2D1_DASH_STYLE_SOLID,
            dashOffset: 0.0,
        };
        let style = unsafe { target.native.GetFactory()?.CreateStrokeStyle(&props, None)? };
        self.round_stroke = Some(style.clone());
        Ok(style)
    }
    pub fn dashed_stroke(&mut self, target: &DrawPass<'_>) -> Result<ID2D1StrokeStyle> {
        const D2D1_CAP_STYLE_FLAT: D2D1_CAP_STYLE = 0;
        const D2D1_LINE_JOIN_MITER: D2D1_LINE_JOIN = 0;
        const D2D1_DASH_STYLE_CUSTOM: D2D1_DASH_STYLE = 5;
        self.sync_context(target);
        if let Some(style) = &self.dashed_stroke {
            return Ok(style.clone());
        }
        let props = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_FLAT,
            endCap: D2D1_CAP_STYLE_FLAT,
            dashCap: D2D1_CAP_STYLE_FLAT,
            lineJoin: D2D1_LINE_JOIN_MITER,
            miterLimit: 1.0,
            dashStyle: D2D1_DASH_STYLE_CUSTOM,
            dashOffset: 0.0,
        };
        let dashes = [3.0_f32, 4.0_f32];
        let style = unsafe {
            target
                .native
                .GetFactory()?
                .CreateStrokeStyle(&props, Some(&dashes))?
        };
        self.dashed_stroke = Some(style.clone());
        Ok(style)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brushes_reuse_colors_bound_growth_and_rebuild_on_context_change() {
        let device = c::GpuDevice::new_warp().unwrap();
        let first = device.create_render_target(4, 4).unwrap();
        let second = device.create_render_target(4, 4).unwrap();
        let mut cache = Brushes::default();
        let red = c::ColorF::new(1.0, 0.0, 0.0, 1.0);
        let mut saved = None;
        first.draw(|session| {
            let ptr = session.raw().as_raw();
            let native = unsafe { ID2D1DeviceContext::from_raw_borrowed(&ptr).unwrap() };
            let target = DrawPass::new(session.raw(), native);
            let brush = cache.get(&target, red)?;
            assert!(std::rc::Rc::ptr_eq(&brush, &cache.get(&target, red)?));
            let blue = cache.get(&target, c::ColorF::new(0.0, 0.0, 1.0, 1.0))?;
            assert!(!std::rc::Rc::ptr_eq(&brush, &blue));
            assert!(std::rc::Rc::ptr_eq(&brush, &cache.get(&target, red)?));
            let stroke = cache.round_stroke(&target)?;
            assert_eq!(stroke, cache.round_stroke(&target)?);
            let dashed = cache.dashed_stroke(&target)?;
            assert_eq!(dashed, cache.dashed_stroke(&target)?);
            for i in 0..130 {
                cache.get(&target, c::ColorF::new(0.0, i as f32 / 130.0, 1.0, 1.0))?;
                assert!(cache.colors.len() <= 64);
            }
            // A brush in use survives eviction while a frame is being drawn.
            target.fill_rect(&c::Rect::from_xywh(0.0, 0.0, 2.0, 4.0), &*brush);
            target.fill_rect(&c::Rect::from_xywh(2.0, 0.0, 2.0, 4.0), &*blue);
            saved = Some(cache.get(&target, red)?);
            Ok(())
        }).unwrap();
        for row in first.read_pixels().unwrap().chunks_exact(16) {
            assert!(row[..8].chunks_exact(4).all(|p| p == [0, 0, 255, 255]));
            assert!(row[8..].chunks_exact(4).all(|p| p == [255, 0, 0, 255]));
        }
        second.draw(|session| {
            let ptr = session.raw().as_raw();
            let native = unsafe { ID2D1DeviceContext::from_raw_borrowed(&ptr).unwrap() };
            let target = DrawPass::new(session.raw(), native);
            let brush = cache.get(&target, red)?;
            assert!(!std::rc::Rc::ptr_eq(saved.as_ref().unwrap(), &brush));
            assert_eq!(cache.colors.len(), 1);
            target.fill_rect(&c::Rect::from_xywh(0.0, 0.0, 4.0, 4.0), &*brush);
            Ok(())
        }).unwrap();
        assert!(second.read_pixels().unwrap().chunks_exact(4).all(|p| p == [0, 0, 255, 255]));
    }

    #[test]
    fn monotone_beziers_never_overshoot_flat_or_step_transitions() {
        let points = [
            c::Vector2::new(0.0, 100.0),
            c::Vector2::new(20.0, 100.0),
            c::Vector2::new(40.0, 20.0),
            c::Vector2::new(60.0, 20.0),
            c::Vector2::new(80.0, 80.0),
        ];
        let beziers = monotone_beziers(&points);
        assert_eq!(beziers.len(), points.len() - 1);
        for (pair, [c1, c2, end]) in points.windows(2).zip(beziers) {
            let lo = pair[0].y.min(pair[1].y) - 0.01;
            let hi = pair[0].y.max(pair[1].y) + 0.01;
            assert!((lo..=hi).contains(&c1.y), "control point 1 overshot: {}", c1.y);
            assert!((lo..=hi).contains(&c2.y), "control point 2 overshot: {}", c2.y);
            assert_eq!(end, pair[1]);
        }
    }
}

pub struct DrawPass<'a> {
    session: c::DrawingSession<'a>,
    native: &'a ID2D1DeviceContext,
    clips: std::cell::Cell<usize>,
}
impl<'a> DrawPass<'a> {
    pub fn new(context: &'a c::ID2D1DeviceContext, native: &'a ID2D1DeviceContext) -> Self {
        Self {
            session: c::DrawingSession::from_borrowed_context(context, c::Matrix3x2::identity()),
            native,
            clips: std::cell::Cell::new(0),
        }
    }
    fn linear_gradient(
        &self,
        start: c::Vector2,
        end: c::Vector2,
        stops: &[(f32, c::ColorF)],
    ) -> Result<ID2D1LinearGradientBrush> {
        const D2D1_GAMMA_2_2: D2D1_GAMMA = 0;
        const D2D1_EXTEND_MODE_CLAMP: D2D1_EXTEND_MODE = 0;
        let native_stops: Vec<Common::D2D1_GRADIENT_STOP> = stops
            .iter()
            .map(|&(position, color)| Common::D2D1_GRADIENT_STOP {
                position,
                color: Common::D2D1_COLOR_F {
                    r: color.r,
                    g: color.g,
                    b: color.b,
                    a: color.a,
                },
            })
            .collect();
        unsafe {
            let collection = ID2D1RenderTarget::CreateGradientStopCollection(
                self.native,
                &native_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Common::D2D_POINT_2F {
                    x: start.x,
                    y: start.y,
                },
                endPoint: Common::D2D_POINT_2F { x: end.x, y: end.y },
            };
            self.native
                .CreateLinearGradientBrush(&props, None, &collection)
        }
    }
    pub fn fill_rounded_rect_gradient(
        &self,
        shape: &c::RoundedRect,
        start: c::Vector2,
        end: c::Vector2,
        stops: &[(f32, c::ColorF)],
    ) -> Result<()> {
        let brush = self.linear_gradient(start, end, stops)?;
        let native_shape = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: shape.rect.left,
                top: shape.rect.top,
                right: shape.rect.right,
                bottom: shape.rect.bottom,
            },
            radiusX: shape.radius_x,
            radiusY: shape.radius_y,
        };
        unsafe {
            self.native.FillRoundedRectangle(&native_shape, &brush);
        }
        Ok(())
    }
    pub fn draw_rounded_rect_gradient(
        &self,
        shape: &c::RoundedRect,
        start: c::Vector2,
        end: c::Vector2,
        stops: &[(f32, c::ColorF)],
        width: f32,
    ) -> Result<()> {
        let brush = self.linear_gradient(start, end, stops)?;
        let native_shape = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: shape.rect.left,
                top: shape.rect.top,
                right: shape.rect.right,
                bottom: shape.rect.bottom,
            },
            radiusX: shape.radius_x,
            radiusY: shape.radius_y,
        };
        unsafe {
            self.native
                .DrawRoundedRectangle(&native_shape, &brush, width, None);
        }
        Ok(())
    }
    pub fn draw_line_styled(
        &self,
        p0: c::Vector2,
        p1: c::Vector2,
        brush: &c::Brush,
        width: f32,
        style: Option<&ID2D1StrokeStyle>,
    ) {
        use c::Paint;
        unsafe {
            let ptr = brush.as_raw_brush().as_raw();
            let native_brush = ID2D1Brush::from_raw_borrowed(&ptr).unwrap();
            self.native.DrawLine(
                Common::D2D_POINT_2F { x: p0.x, y: p0.y },
                Common::D2D_POINT_2F { x: p1.x, y: p1.y },
                native_brush,
                width,
                style,
            );
        }
    }
    /// Fill the area under a smooth monotone cubic spline using a vertical gradient.
    pub fn fill_smooth_area_gradient(
        &self,
        points: &[c::Vector2],
        baseline: f32,
        top: f32,
        stops: &[(f32, c::ColorF)],
    ) -> Result<()> {
        if points.len() < 2 {
            return Ok(());
        }
        let beziers = monotone_beziers(points);
        let brush = self.linear_gradient(
            c::Vector2::new(points[0].x, top),
            c::Vector2::new(points[0].x, baseline),
            stops,
        )?;
        unsafe {
            let geometry = self.native.GetFactory()?.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            sink.BeginFigure(
                Common::D2D_POINT_2F {
                    x: points[0].x,
                    y: baseline,
                },
                Common::D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLine(Common::D2D_POINT_2F {
                x: points[0].x,
                y: points[0].y,
            });
            for [c1, c2, p3] in beziers {
                sink.AddBezier(&Common::D2D1_BEZIER_SEGMENT {
                    point1: Common::D2D_POINT_2F { x: c1.x, y: c1.y },
                    point2: Common::D2D_POINT_2F { x: c2.x, y: c2.y },
                    point3: Common::D2D_POINT_2F { x: p3.x, y: p3.y },
                });
            }
            sink.AddLine(Common::D2D_POINT_2F {
                x: points.last().unwrap().x,
                y: baseline,
            });
            sink.EndFigure(Common::D2D1_FIGURE_END_CLOSED);
            sink.Close().ok()?;
            self.native.FillGeometry(&geometry, &brush, None);
        }
        Ok(())
    }
    /// Stroke a smooth monotone cubic spline with round caps and joins.
    pub fn stroke_smooth_curve(
        &self,
        points: &[c::Vector2],
        brush: &c::Brush,
        width: f32,
        style: Option<&ID2D1StrokeStyle>,
    ) -> Result<()> {
        use c::Paint;
        if points.len() < 2 {
            return Ok(());
        }
        let beziers = monotone_beziers(points);
        unsafe {
            let geometry = self.native.GetFactory()?.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            sink.BeginFigure(
                Common::D2D_POINT_2F {
                    x: points[0].x,
                    y: points[0].y,
                },
                Common::D2D1_FIGURE_BEGIN_HOLLOW,
            );
            for [c1, c2, p3] in beziers {
                sink.AddBezier(&Common::D2D1_BEZIER_SEGMENT {
                    point1: Common::D2D_POINT_2F { x: c1.x, y: c1.y },
                    point2: Common::D2D_POINT_2F { x: c2.x, y: c2.y },
                    point3: Common::D2D_POINT_2F { x: p3.x, y: p3.y },
                });
            }
            sink.EndFigure(Common::D2D1_FIGURE_END_OPEN);
            sink.Close().ok()?;
            let ptr = brush.as_raw_brush().as_raw();
            let native_brush = ID2D1Brush::from_raw_borrowed(&ptr).unwrap();
            self.native
                .DrawGeometry(&geometry, native_brush, width, style);
        }
        Ok(())
    }
    /// A single native arc, starting at twelve o'clock; reuse the host factory/device.
    pub fn progress_arc(
        &self,
        center: c::Vector2,
        radius: f32,
        fraction: f32,
        brush: &c::Brush,
        width: f32,
        style: Option<&ID2D1StrokeStyle>,
    ) -> Result<()> {
        use c::Paint;
        if fraction <= 0.0 {
            return Ok(());
        }
        if fraction >= 1.0 {
            self.draw_ellipse(&c::Ellipse::circle(center, radius), brush, width);
            return Ok(());
        }
        let angle = fraction * std::f32::consts::TAU;
        unsafe {
            let geometry = self.native.GetFactory()?.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            sink.BeginFigure(
                Common::D2D_POINT_2F {
                    x: center.x,
                    y: center.y - radius,
                },
                Common::D2D1_FIGURE_BEGIN_HOLLOW,
            );
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Common::D2D_POINT_2F {
                    x: center.x + radius * angle.sin(),
                    y: center.y - radius * angle.cos(),
                },
                size: Common::D2D_SIZE_F {
                    width: radius,
                    height: radius,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if fraction > 0.5 {
                    D2D1_ARC_SIZE_LARGE
                } else {
                    D2D1_ARC_SIZE_SMALL
                },
            });
            sink.EndFigure(Common::D2D1_FIGURE_END_OPEN);
            sink.Close().ok()?;
            let ptr = brush.as_raw_brush().as_raw();
            let native_brush = ID2D1Brush::from_raw_borrowed(&ptr).unwrap();
            self.native
                .DrawGeometry(&geometry, native_brush, width, style);
        }
        Ok(())
    }
    pub fn push_clip(&self, r: &c::Rect) {
        unsafe {
            self.native.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                },
                D2D1_ANTIALIAS_MODE_ALIASED,
            );
        }
        self.clips.set(self.clips.get() + 1);
    }
    pub fn pop_clip(&self) {
        assert!(self.clips.get() > 0);
        unsafe {
            self.native.PopAxisAlignedClip();
        }
        self.clips.set(self.clips.get() - 1);
    }
    pub fn clipped_text(
        &self,
        text: &str,
        format: &c::TextFormat,
        rect: &c::Rect,
        brush: &c::Brush,
    ) {
        self.push_clip(rect);
        self.session.draw_text(text, format, rect, brush);
        self.pop_clip();
    }
}
impl<'a> std::ops::Deref for DrawPass<'a> {
    type Target = c::DrawingSession<'a>;
    fn deref(&self) -> &Self::Target {
        &self.session
    }
}
impl Drop for DrawPass<'_> {
    fn drop(&mut self) {
        while self.clips.get() > 0 {
            self.pop_clip();
        }
    }
}

/// Fritsch-Carlson monotone cubic Hermite spline converted to cubic Bezier segments.
/// Produces smooth organic telemetry curves that never overshoot peaks or dip below zero.
pub(crate) fn monotone_beziers(points: &[c::Vector2]) -> Vec<[c::Vector2; 3]> {
    let n = points.len();
    if n < 2 {
        return Vec::new();
    }
    let mut dx = Vec::with_capacity(n - 1);
    let mut slopes = Vec::with_capacity(n - 1);
    for pair in points.windows(2) {
        let h = pair[1].x - pair[0].x;
        dx.push(h);
        if h.abs() > 1e-4 {
            slopes.push((pair[1].y - pair[0].y) / h);
        } else {
            slopes.push(0.0);
        }
    }
    let mut tangents = vec![0.0_f32; n];
    tangents[0] = slopes[0];
    tangents[n - 1] = slopes[n - 2];
    for i in 1..n - 1 {
        if slopes[i - 1] * slopes[i] <= 0.0 {
            tangents[i] = 0.0;
        } else {
            // Weighted harmonic mean preserves monotonicity across non-uniform sample gaps.
            let w1 = 2.0 * dx[i] + dx[i - 1];
            let w2 = dx[i] + 2.0 * dx[i - 1];
            let denom = w1 / slopes[i - 1] + w2 / slopes[i];
            tangents[i] = if denom.abs() > 1e-6 {
                (w1 + w2) / denom
            } else {
                0.0
            };
        }
    }
    for i in 0..n - 1 {
        let d = slopes[i];
        if d.abs() <= 1e-6 {
            tangents[i] = 0.0;
            tangents[i + 1] = 0.0;
            continue;
        }
        let a = tangents[i] / d;
        let b = tangents[i + 1] / d;
        let radius_sq = a * a + b * b;
        if radius_sq > 9.0 {
            let scale = 3.0 / radius_sq.sqrt();
            tangents[i] = scale * a * d;
            tangents[i + 1] = scale * b * d;
        }
    }
    let mut result = Vec::with_capacity(n - 1);
    for i in 0..n - 1 {
        let p0 = points[i];
        let p1 = points[i + 1];
        let step = dx[i] / 3.0;
        let c1 = c::Vector2::new(p0.x + step, p0.y + tangents[i] * step);
        let c2 = c::Vector2::new(p1.x - step, p1.y - tangents[i + 1] * step);
        result.push([c1, c2, p1]);
    }
    result
}
