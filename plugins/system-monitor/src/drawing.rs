use super::{
    Metric, Preferences,
    sampling::{self, Device, Frame, Snapshot},
};
use crate::graphics::{DrawPass, canvas_result};
use std::sync::{Arc, LazyLock};
use windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle;
use windows::canvas::{
    Brush, ColorF, Ellipse, FontWeight, ParagraphAlignment, Rect, RoundedRect, TextAlignment,
    TextFormat, Vector2, WordWrapping,
};

static SYSTEM_DRIVE: LazyLock<String> =
    LazyLock::new(|| std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()));

struct CompactBrushes<'a> {
    text: &'a Brush,
    label: &'a Brush,
    secondary: &'a Brush,
    muted: &'a Brush,
    accent: &'a Brush,
    glow: &'a Brush,
    track: &'a Brush,
    divider: &'a Brush,
    alt_accent: Option<&'a Brush>,
}

pub(crate) struct Drawing {
    brushes: std::cell::RefCell<crate::graphics::Brushes>,
    disk_label_width: std::cell::RefCell<Option<(&'static str, &'static str, f32)>>,
    family: String,
    label: TextFormat,
    value: TextFormat,
    value_unit: TextFormat,
    rate: TextFormat,
    rate_arrow: TextFormat,
    disk_value: TextFormat,
    axis: TextFormat,
    compact_value: TextFormat,
    compact_value_small: TextFormat,
    compact_percent: TextFormat,
    compact_rate: TextFormat,
    compact_label: TextFormat,
    compact_center: TextFormat,
    compact_unit: TextFormat,
    detail: TextFormat,
    small: TextFormat,
    small_right: TextFormat,
    empty_hint: TextFormat,
    snapshot: Arc<Snapshot>,
    was_paused: bool,
}
impl Drawing {
    fn brush(
        &self,
        target: &DrawPass<'_>,
        color: ColorF,
    ) -> windows::core::Result<std::rc::Rc<Brush>> {
        self.brushes.borrow_mut().get(target, color)
    }

    fn round_stroke(&self, target: &DrawPass<'_>) -> windows::core::Result<ID2D1StrokeStyle> {
        self.brushes.borrow_mut().round_stroke(target)
    }

    fn dashed_stroke(&self, target: &DrawPass<'_>) -> windows::core::Result<ID2D1StrokeStyle> {
        self.brushes.borrow_mut().dashed_stroke(target)
    }

    fn measure_disk_label_width(&self) -> f32 {
        let read = crate::i18n::text("monitor-read");
        let write = crate::i18n::text("monitor-write");
        let mut cached = self.disk_label_width.borrow_mut();
        if let Some((r, w, width)) = *cached
            && r == read
            && w == write
        {
            return width;
        }
        let measure = |text: &str| {
            windows::canvas::TextLayout::new(text, &self.small, 200.0, 23.0)
                .map(|layout| layout.metrics().width_including_trailing_whitespace)
                .unwrap_or(28.0)
        };
        let width = measure(read).max(measure(write)).ceil().clamp(28.0, 56.0);
        *cached = Some((read, write, width));
        width
    }

    pub(crate) fn new() -> windows::core::Result<Self> {
        let family = crate::font();
        let make = |size, weight| {
            TextFormat::with_weight(&family, size, FontWeight(weight)).map(|f| {
                f.with_paragraph_alignment(ParagraphAlignment::Center)
                    .with_word_wrapping(WordWrapping::NoWrap)
            })
        };
        let label = canvas_result(make(12.0, 600))?;
        let detail = canvas_result(make(11.0, 400))?;
        let small = canvas_result(make(10.0, 400))?;
        let small_right = canvas_result(make(10.0, 400))?.with_alignment(TextAlignment::Trailing);
        let value = canvas_result(make(19.0, 600))?;
        let value_unit = canvas_result(make(11.5, 400))?;
        let rate = canvas_result(make(17.5, 600))?;
        let rate_arrow = canvas_result(make(12.5, 600))?;
        let disk_value = canvas_result(make(17.0, 600))?;
        let axis = canvas_result(make(9.0, 400))?.with_alignment(TextAlignment::Trailing);
        let compact_value = canvas_result(make(15.5, 600))?;
        let compact_value_small = canvas_result(make(12.5, 600))?;
        let compact_percent = canvas_result(make(9.5, 500))?;
        let compact_rate = canvas_result(make(17.5, 600))?;
        let compact_label = canvas_result(make(11.0, 500))?;
        let compact_center = canvas_result(make(11.0, 500))?.with_alignment(TextAlignment::Center);
        let compact_unit = canvas_result(make(9.5, 400))?;
        let empty_hint = canvas_result(
            TextFormat::with_weight(&family, 11.5, FontWeight(400)).map(|f| {
                f.with_paragraph_alignment(ParagraphAlignment::Center)
                    .with_alignment(TextAlignment::Center)
                    .with_word_wrapping(WordWrapping::Wrap)
            }),
        )?;
        for format in [
            &label,
            &detail,
            &small,
            &small_right,
            &value,
            &value_unit,
            &rate,
            &rate_arrow,
            &disk_value,
            &axis,
            &compact_value,
            &compact_value_small,
            &compact_percent,
            &compact_rate,
            &compact_label,
            &compact_center,
            &compact_unit,
        ] {
            crate::graphics::ellipsis(format)?;
        }
        Ok(Self {
            brushes: Default::default(),
            disk_label_width: Default::default(),
            family,
            label,
            value,
            value_unit,
            rate,
            rate_arrow,
            disk_value,
            axis,
            compact_value,
            compact_value_small,
            compact_percent,
            compact_rate,
            compact_label,
            compact_center,
            compact_unit,
            detail,
            small,
            small_right,
            empty_hint,
            snapshot: sampling::snapshot(),
            was_paused: false,
        })
    }
    fn paint_card(
        &self,
        target: &DrawPass<'_>,
        tile: Rect,
        dark: bool,
        ink: f32,
    ) -> windows::core::Result<()> {
        let shape = RoundedRect {
            rect: tile,
            radius_x: 10.0,
            radius_y: 10.0,
        };
        let top_pt = Vector2::new(tile.left, tile.top);
        let bot_pt = Vector2::new(tile.left, tile.bottom);
        let fill_stops = if dark {
            [
                (0.0, ColorF::new(ink, ink, ink, 0.068)),
                (1.0, ColorF::new(ink, ink, ink, 0.036)),
            ]
        } else {
            [
                (0.0, ColorF::new(ink, ink, ink, 0.018)),
                (1.0, ColorF::new(ink, ink, ink, 0.044)),
            ]
        };
        target.fill_rounded_rect_gradient(&shape, top_pt, bot_pt, &fill_stops)?;
        let border_stops = if dark {
            [
                (0.0, ColorF::new(ink, ink, ink, 0.145)),
                (0.35, ColorF::new(ink, ink, ink, 0.068)),
                (1.0, ColorF::new(ink, ink, ink, 0.042)),
            ]
        } else {
            [
                (0.0, ColorF::new(ink, ink, ink, 0.052)),
                (0.5, ColorF::new(ink, ink, ink, 0.072)),
                (1.0, ColorF::new(ink, ink, ink, 0.105)),
            ]
        };
        target.draw_rounded_rect_gradient(&shape, top_pt, bot_pt, &border_stops, 0.85)?;
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn paint_trailing_metric_value(
        &self,
        target: &DrawPass<'_>,
        metric: Metric,
        device: Option<&Device>,
        value: &str,
        rect: Rect,
        text: &Brush,
        secondary: &Brush,
        muted: &Brush,
        accent: &Brush,
    ) -> windows::core::Result<()> {
        let h = rect.bottom - rect.top;
        if value == "—" {
            let layout = canvas_result(windows::canvas::TextLayout::new(
                value,
                &self.value,
                4096.0,
                h,
            ))?;
            let w = layout
                .metrics()
                .width_including_trailing_whitespace
                .min(rect.right - rect.left);
            target.clipped_text(
                value,
                &self.value,
                &Rect::from_xywh(rect.right - w - 1.0, rect.top, w + 1.0, h),
                muted,
            );
            return Ok(());
        }
        if metric == Metric::Network {
            let Some((down, _)) = device.and_then(|d| d.rate) else {
                return Ok(());
            };
            let (number, unit) = rate_parts(down);
            let arrow_layout =
                canvas_result(windows::canvas::TextLayout::new("↓", &self.rate_arrow, 200.0, h))?;
            let num_layout =
                canvas_result(windows::canvas::TextLayout::new(&number, &self.rate, 4096.0, h))?;
            let unit_layout =
                canvas_result(windows::canvas::TextLayout::new(&unit, &self.small, 4096.0, h))?;
            let arrow_w = arrow_layout.metrics().width_including_trailing_whitespace;
            let num_w = num_layout.metrics().width_including_trailing_whitespace;
            let unit_w = unit_layout.metrics().width_including_trailing_whitespace;
            let total_w = arrow_w + 4.0 + num_w + 3.0 + unit_w;
            let start_x = (rect.right - total_w).max(rect.left);
            target.clipped_text(
                "↓",
                &self.rate_arrow,
                &Rect::from_xywh(start_x, rect.top + 1.0, arrow_w + 1.0, h),
                accent,
            );
            let num_x = start_x + arrow_w + 4.0;
            let avail_num = (rect.right - num_x - unit_w - 3.0).max(0.0);
            let drawn_num_w = num_w.min(avail_num);
            target.clipped_text(
                &number,
                &self.rate,
                &Rect::from_xywh(num_x, rect.top, drawn_num_w + 1.0, h),
                text,
            );
            let unit_x = num_x + drawn_num_w + 3.0;
            target.clipped_text(
                &unit,
                &self.small,
                &Rect::from_xywh(
                    unit_x,
                    rect.top + 3.0,
                    (rect.right - unit_x).max(0.0),
                    h - 3.0,
                ),
                secondary,
            );
            return Ok(());
        }
        if let Some(number) = value.strip_suffix('%') {
            let num_layout =
                canvas_result(windows::canvas::TextLayout::new(number, &self.value, 4096.0, h))?;
            let pct_layout =
                canvas_result(windows::canvas::TextLayout::new("%", &self.value_unit, 200.0, h))?;
            let num_w = num_layout.metrics().width_including_trailing_whitespace;
            let pct_w = pct_layout.metrics().width_including_trailing_whitespace;
            let total_w = num_w + 1.5 + pct_w;
            let start_x = (rect.right - total_w).max(rect.left);
            target.clipped_text(
                number,
                &self.value,
                &Rect::from_xywh(start_x, rect.top, num_w + 1.0, h),
                text,
            );
            target.clipped_text(
                "%",
                &self.value_unit,
                &Rect::from_xywh(start_x + num_w + 1.5, rect.top + 3.0, pct_w + 1.0, h - 3.0),
                secondary,
            );
            return Ok(());
        }
        target.clipped_text(value, &self.value, &rect, text);
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn paint_centered_gauge_value(
        &self,
        target: &DrawPass<'_>,
        value: &str,
        center: Vector2,
        inner_radius: f32,
        small_ring: bool,
        text: &Brush,
        secondary: &Brush,
        muted: &Brush,
    ) -> windows::core::Result<()> {
        let num_format = if small_ring {
            &self.compact_value_small
        } else {
            &self.compact_value
        };
        let h = 24.0;
        if let Some(number) = value.strip_suffix('%') {
            let num_layout =
                canvas_result(windows::canvas::TextLayout::new(number, num_format, 200.0, h))?;
            let pct_layout = canvas_result(windows::canvas::TextLayout::new(
                "%",
                &self.compact_percent,
                100.0,
                h,
            ))?;
            let num_w = num_layout.metrics().width_including_trailing_whitespace;
            let pct_w = pct_layout.metrics().width_including_trailing_whitespace;
            let total_w = num_w + 1.0 + pct_w;
            let left = (center.x - total_w * 0.5).max(center.x - inner_radius);
            let max_w = inner_radius * 2.0;
            target.clipped_text(
                number,
                num_format,
                &Rect::from_xywh(left, center.y - 12.0, num_w.min(max_w) + 1.0, h),
                text,
            );
            let pct_x = left + num_w + 1.0;
            let pct_avail = (center.x + inner_radius - pct_x).max(0.0);
            if pct_avail >= 4.0 {
                target.clipped_text(
                    "%",
                    &self.compact_percent,
                    &Rect::from_xywh(
                        pct_x,
                        center.y - 9.5,
                        pct_w.min(pct_avail) + 1.0,
                        h - 2.5,
                    ),
                    secondary,
                );
            }
        } else {
            let layout =
                canvas_result(windows::canvas::TextLayout::new(value, num_format, 200.0, h))?;
            let w = layout
                .metrics()
                .width_including_trailing_whitespace
                .min(inner_radius * 2.0);
            let brush = if value == "—" { muted } else { text };
            target.clipped_text(
                value,
                num_format,
                &Rect::from_xywh(center.x - w * 0.5, center.y - 12.0, w + 1.0, h),
                brush,
            );
        }
        Ok(())
    }
    pub(crate) fn paint(
        &mut self,
        target: &DrawPass<'_>,
        options: &Preferences,
        bounds: Rect,
        dark: bool,
        ink: f32,
    ) -> windows::core::Result<()> {
        if self.family != crate::font() {
            let mut replacement = Self::new()?;
            replacement.snapshot = self.snapshot.clone();
            replacement.was_paused = self.was_paused;
            *self = replacement;
        }
        if !options.paused || !self.was_paused {
            self.snapshot = sampling::snapshot();
        }
        self.was_paused = options.paused;
        target.push_clip(&bounds);
        let width = (bounds.right - bounds.left - 8.0).max(1.0);
        let height = bounds.bottom - bounds.top;
        let text = canvas_result(self.brush(target, ColorF::new(ink, ink, ink, 0.96)))?;
        let dim = canvas_result(self.brush(target, ColorF::new(ink, ink, ink, 0.86)))?;
        let compact_title = canvas_result(self.brush(
            target,
            ColorF::new(ink, ink, ink, if dark { 0.72 } else { 0.68 }),
        ))?;
        let track = canvas_result(self.brush(
            target,
            ColorF::new(ink, ink, ink, if dark { 0.115 } else { 0.095 }),
        ))?;
        let grid = canvas_result(self.brush(
            target,
            ColorF::new(ink, ink, ink, if dark { 0.09 } else { 0.08 }),
        ))?;
        let baseline_brush = canvas_result(self.brush(
            target,
            ColorF::new(ink, ink, ink, if dark { 0.11 } else { 0.10 }),
        ))?;
        let divider = canvas_result(self.brush(
            target,
            ColorF::new(ink, ink, ink, if dark { 0.09 } else { 0.085 }),
        ))?;
        let secondary = canvas_result(self.brush(
            target,
            ColorF::new(ink, ink, ink, if dark { 0.60 } else { 0.56 }),
        ))?;
        let axis_label = canvas_result(self.brush(
            target,
            ColorF::new(ink, ink, ink, if dark { 0.45 } else { 0.46 }),
        ))?;
        let muted = canvas_result(self.brush(
            target,
            ColorF::new(ink, ink, ink, if dark { 0.36 } else { 0.34 }),
        ))?;
        let specular = canvas_result(self.brush(
            target,
            ColorF::new(1.0, 1.0, 1.0, if dark { 0.88 } else { 0.96 }),
        ))?;
        let round_stroke = self.round_stroke(target)?;
        let dashed_stroke = self.dashed_stroke(target)?;
        if options.metrics.is_empty() {
            let body = Rect::from_xywh(
                bounds.left + 16.0,
                bounds.top + 8.0,
                (width - 24.0).max(1.0),
                (height - 36.0).max(1.0),
            );
            target.clipped_text(
                crate::i18n::text("monitor-settings-description"),
                &self.empty_hint,
                &body,
                &secondary,
            );
        } else {
            let rows = options.metrics.len();
            let gap = 7.0;
            let tiles = if options.compact {
                compact_tiles(
                    &options.metrics,
                    Rect::from_xywh(
                        bounds.left + 4.0,
                        bounds.top,
                        width,
                        (height - 28.0).max(1.0),
                    ),
                )
            } else {
                Vec::new()
            };
            let heights = if options.compact {
                Vec::new()
            } else {
                standard_heights(
                    &options.metrics,
                    (height - 28.0 - gap * (rows - 1) as f32).max(1.0),
                )
            };
            let mut standard_top = bounds.top;
            for (index, metric) in options.metrics.iter().enumerate() {
                let tile = if options.compact {
                    tiles[index]
                } else {
                    let tile =
                        Rect::from_xywh(bounds.left + 4.0, standard_top, width, heights[index]);
                    let row_height = heights[index];
                    standard_top += row_height + gap;
                    tile
                };
                let left = tile.left;
                let top = tile.top;
                let row_height = tile.bottom - tile.top;
                let card_width = tile.right - tile.left;
                self.paint_card(target, tile, dark, ink)?;
                target.push_clip(&tile);
                let x = left + 12.0;
                let y = top + 5.0;
                let w = (card_width - 24.0).max(1.0);
                let color = color(*metric, dark);
                let accent = canvas_result(self.brush(target, color))?;
                let device = selected_device(&self.snapshot, *metric, options);
                if options.compact {
                    let (value, detail) = presentation(&self.snapshot, *metric, device);
                    let glow = canvas_result(self.brush(
                        target,
                        ColorF::new(
                            color.r,
                            color.g,
                            color.b,
                            if dark { 0.16 } else { 0.11 },
                        ),
                    ))?;
                    let alt_accent = match metric {
                        Metric::Disk => Some(canvas_result(self.brush(target, write_color(dark)))?),
                        Metric::Network => {
                            Some(canvas_result(self.brush(target, upload_color(dark)))?)
                        }
                        _ => None,
                    };
                    self.paint_compact(
                        target,
                        *metric,
                        device,
                        &value,
                        &detail,
                        tile,
                        CompactBrushes {
                            text: &text,
                            label: &compact_title,
                            secondary: &secondary,
                            muted: &muted,
                            accent: &accent,
                            glow: &glow,
                            track: &track,
                            divider: &divider,
                            alt_accent: alt_accent.as_deref(),
                        },
                        &round_stroke,
                    )?;
                    target.pop_clip();
                    continue;
                }
                let pill_y = if *metric == Metric::Disk {
                    y + 4.0
                } else {
                    y + 6.0
                };
                target.fill_rounded_rect(
                    &RoundedRect {
                        rect: Rect::from_xywh(x, pill_y, 2.5, 11.0),
                        radius_x: 1.25,
                        radius_y: 1.25,
                    },
                    &*accent,
                );
                if *metric == Metric::Disk {
                    self.paint_disk(
                        target,
                        device,
                        dark,
                        x,
                        top,
                        y,
                        w,
                        row_height,
                        &text,
                        &dim,
                        &secondary,
                        &muted,
                        &*accent,
                        &grid,
                        &baseline_brush,
                        &axis_label,
                        &specular,
                        &round_stroke,
                        &dashed_stroke,
                    )?;
                } else {
                    let (value, detail) = presentation(&self.snapshot, *metric, device);
                    target.clipped_text(
                        metric.label(),
                        &self.label,
                        &Rect::from_xywh(x + 9.0, y, (w * 0.36 - 13.0).max(0.0), 23.0),
                        &dim,
                    );
                    self.paint_trailing_metric_value(
                        target,
                        *metric,
                        device,
                        &value,
                        Rect::from_xywh(x + w * 0.36, y - 1.0, w * 0.64, 25.0),
                        &text,
                        &secondary,
                        &muted,
                        &*accent,
                    )?;
                    if *metric == Metric::Memory {
                        let tight = row_height < 54.0;
                        let detail_top = if tight { y + 20.0 } else { y + 23.0 };
                        target.clipped_text(
                            &detail,
                            &self.detail,
                            &Rect::from_xywh(x, detail_top, w, 16.0),
                            &secondary,
                        );
                        let bar_height = 6.0;
                        let bar_top = if row_height > 76.0 {
                            detail_top + 22.0
                        } else {
                            (top + row_height - bar_height - 6.0).max(detail_top + 16.0)
                        };
                        let bar_rect = RoundedRect {
                            rect: Rect::from_xywh(x, bar_top, w, bar_height),
                            radius_x: bar_height * 0.5,
                            radius_y: bar_height * 0.5,
                        };
                        target.fill_rounded_rect(&bar_rect, &*track);
                        if let Some((used, total)) = self.snapshot.memory {
                            let occupied =
                                w * (used as f64 / total.max(1) as f64).clamp(0.0, 1.0) as f32;
                            if occupied > 0.0 {
                                let fill_start = ColorF::new(
                                    (color.r * 0.80).clamp(0.0, 1.0),
                                    (color.g * 0.80).clamp(0.0, 1.0),
                                    (color.b * 0.92).clamp(0.0, 1.0),
                                    1.0,
                                );
                                let fill_end = ColorF::new(
                                    (color.r * 1.10).clamp(0.0, 1.0),
                                    (color.g * 1.10).clamp(0.0, 1.0),
                                    (color.b * 1.06).clamp(0.0, 1.0),
                                    1.0,
                                );
                                target.push_clip(&Rect::from_xywh(
                                    x,
                                    bar_rect.rect.top,
                                    occupied,
                                    bar_height,
                                ));
                                target.fill_rounded_rect_gradient(
                                    &bar_rect,
                                    Vector2::new(x, bar_top),
                                    Vector2::new(x + occupied.max(1.0), bar_top),
                                    &[(0.0, fill_start), (1.0, fill_end)],
                                )?;
                                target.pop_clip();
                            }
                        }
                    } else {
                        let caption = *metric != Metric::Cpu || self.snapshot.cpu.is_none();
                        let graph_height = row_height - if caption { 58.0 } else { 38.0 };
                        if graph_height >= 14.0 {
                            self.graph(
                                target,
                                *metric,
                                device.map(|d| d.id.as_str()),
                                dark,
                                Rect::from_xywh(x, y + 29.0, w, graph_height),
                                color,
                                &*accent,
                                &grid,
                                &baseline_brush,
                                &axis_label,
                                &specular,
                                &round_stroke,
                                &dashed_stroke,
                            )?;
                        }
                        if caption {
                            target.clipped_text(
                                &detail,
                                &self.small,
                                &Rect::from_xywh(x, top + row_height - 19.0, w, 15.0),
                                &secondary,
                            );
                        }
                    }
                }
                target.pop_clip();
            }
        }
        let idle = options.paused || options.metrics.is_empty();
        let footer = if self.snapshot.unavailable {
            crate::i18n::text("monitor-unavailable").to_string()
        } else if idle {
            crate::i18n::text("monitor-paused").to_string()
        } else {
            format!(
                "{} · {} s",
                crate::i18n::text("monitor-live"),
                options.interval
            )
        };
        let status_color = if idle || self.snapshot.unavailable {
            ColorF::new(0.92, 0.66, 0.25, 1.0)
        } else {
            ColorF::new(0.24, 0.78, 0.52, 1.0)
        };
        let status = canvas_result(self.brush(target, status_color))?;
        let status_halo = canvas_result(self.brush(
            target,
            ColorF::new(status_color.r, status_color.g, status_color.b, 0.22),
        ))?;
        let footer_top = bounds.bottom - 22.0;
        let status_center = Vector2::new(bounds.left + 12.0, footer_top + 10.0);
        target.fill_ellipse(&Ellipse::circle(status_center, 5.0), &*status_halo);
        target.fill_ellipse(&Ellipse::circle(status_center, 2.4), &*status);
        let status_width = if options.compact || options.metrics.is_empty() {
            (width - 23.0).max(0.0)
        } else {
            (width * 0.52 - 23.0).max(0.0)
        };
        target.clipped_text(
            &footer,
            &self.small,
            &Rect::from_xywh(bounds.left + 23.0, footer_top, status_width, 20.0),
            &secondary,
        );
        if !options.compact && !options.metrics.is_empty() {
            target.clipped_text(
                crate::i18n::text("monitor-history"),
                &self.small_right,
                &Rect::from_xywh(
                    bounds.left + width * 0.54,
                    footer_top,
                    (width * 0.46).max(0.0),
                    20.0,
                ),
                &axis_label,
            );
        }
        target.pop_clip();
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn paint_compact(
        &self,
        target: &DrawPass<'_>,
        metric: Metric,
        device: Option<&Device>,
        value: &str,
        detail: &str,
        bounds: Rect,
        brushes: CompactBrushes<'_>,
        round_stroke: &ID2D1StrokeStyle,
    ) -> windows::core::Result<()> {
        let CompactBrushes {
            text,
            label,
            secondary,
            muted,
            accent,
            glow,
            track,
            divider,
            alt_accent,
        } = brushes;
        let width = bounds.right - bounds.left;
        let height = bounds.bottom - bounds.top;
        if matches!(metric, Metric::Network | Metric::Disk) {
            let short = height < 62.0;
            let header_height = if short { 14.0 } else { 16.0 };
            let header_gap = if short { 1.0 } else { 3.0 };
            let number_height = if short { 20.0 } else { 22.0 };
            let caption_height = if short { 12.0 } else { 14.0 };
            let x = bounds.left + 11.0;
            let inner = (width - 22.0).max(1.0);
            let top = bounds.top
                + (height - header_height - header_gap - number_height - caption_height) / 2.0;
            target.fill_rounded_rect(
                &RoundedRect {
                    rect: Rect::from_xywh(x, top + (header_height - 9.0) * 0.5, 2.2, 9.0),
                    radius_x: 1.1,
                    radius_y: 1.1,
                },
                accent,
            );
            let show_device = width >= 165.0 && device.is_some();
            let title_width = if show_device {
                (inner * 0.48 - 9.0).max(0.0)
            } else {
                (inner - 9.0).max(0.0)
            };
            target.clipped_text(
                metric.label(),
                &self.compact_label,
                &Rect::from_xywh(x + 9.0, top, title_width, header_height),
                label,
            );
            if show_device && let Some(device) = device {
                let device_name = device.name.trim_end_matches('\\');
                target.clipped_text(
                    device_name,
                    &self.small_right,
                    &Rect::from_xywh(
                        x + inner * 0.50,
                        top,
                        (inner * 0.50).max(0.0),
                        header_height,
                    ),
                    secondary,
                );
            }
            let readings = device.and_then(|d| d.rate);
            let cell = inner / 2.0;
            let number_top = top + header_height + header_gap;
            let caption_top = number_top + number_height;
            let mid_x = x + cell - 2.0;
            target.draw_line(
                Vector2::new(mid_x, number_top + 3.0),
                Vector2::new(mid_x, caption_top + caption_height - 2.0),
                divider,
                0.75,
            );
            for index in 0..2 {
                let left = if index == 0 { x } else { mid_x + 7.0 };
                let col_width = if index == 0 {
                    (mid_x - left - 4.0).max(0.0)
                } else {
                    (bounds.right - 11.0 - left).max(0.0)
                };
                let direction = if metric == Metric::Network {
                    if index == 0 { "↓" } else { "↑" }
                } else {
                    crate::i18n::text(if index == 0 {
                        "monitor-read"
                    } else {
                        "monitor-write"
                    })
                };
                let reading = readings.map(|(a, b)| if index == 0 { a } else { b });
                let (number, unit) =
                    reading.map_or_else(|| ("—".into(), String::new()), rate_parts);
                target.clipped_text(
                    &number,
                    &self.compact_rate,
                    &Rect::from_xywh(left, number_top, col_width, number_height),
                    if reading.is_some() { text } else { muted },
                );
                let marker_brush = if index == 0 {
                    accent
                } else {
                    alt_accent.unwrap_or(accent)
                };
                if metric == Metric::Disk {
                    let caption = if unit.is_empty() {
                        direction.to_owned()
                    } else {
                        format!("{direction} {unit}")
                    };
                    target.fill_ellipse(
                        &Ellipse::circle(
                            Vector2::new(left + 2.0, caption_top + caption_height * 0.5),
                            1.8,
                        ),
                        marker_brush,
                    );
                    target.clipped_text(
                        &caption,
                        &self.compact_unit,
                        &Rect::from_xywh(
                            left + 7.0,
                            caption_top,
                            (col_width - 7.0).max(0.0),
                            caption_height,
                        ),
                        secondary,
                    );
                } else {
                    target.clipped_text(
                        direction,
                        &self.compact_unit,
                        &Rect::from_xywh(left, caption_top, 9.0, caption_height),
                        marker_brush,
                    );
                    if !unit.is_empty() {
                        target.clipped_text(
                            &unit,
                            &self.compact_unit,
                            &Rect::from_xywh(
                                left + 9.0,
                                caption_top,
                                (col_width - 9.0).max(0.0),
                                caption_height,
                            ),
                            secondary,
                        );
                    }
                }
            }
        } else {
            let horizontal = width >= 110.0 && width > height * 1.6;
            let radius = if horizontal {
                ((height - 14.0) / 2.0)
                    .min((width - 56.0) / 2.0)
                    .clamp(14.0, 26.0)
            } else {
                ((height - 30.0) / 2.0)
                    .min((width - 18.0) / 2.0)
                    .clamp(14.0, 28.0)
            };
            let center = Vector2::new(
                if horizontal {
                    bounds.left + radius + 12.0
                } else {
                    (bounds.left + bounds.right) / 2.0
                },
                if horizontal {
                    (bounds.top + bounds.bottom) / 2.0
                } else {
                    bounds.top + (height - 2.0 * radius - 18.0) / 2.0 + radius
                },
            );
            let percent = match metric {
                Metric::Cpu => self.snapshot.cpu,
                Metric::Memory => self
                    .snapshot
                    .memory
                    .map(|(used, total)| used as f64 / total.max(1) as f64 * 100.0),
                _ => device.and_then(|d| d.usage),
            };
            let stroke_width = if radius < 19.0 { 3.0 } else { 3.8 };
            target.draw_ellipse(&Ellipse::circle(center, radius), track, stroke_width);
            if let Some(percent) = percent.filter(|p| p.is_finite()) {
                let fraction = (percent / 100.0).clamp(0.0, 1.0) as f32;
                target.progress_arc(
                    center,
                    radius,
                    fraction,
                    glow,
                    stroke_width + 4.0,
                    Some(round_stroke),
                )?;
                target.progress_arc(
                    center,
                    radius,
                    fraction,
                    accent,
                    stroke_width,
                    Some(round_stroke),
                )?;
            }
            let inner_radius = (radius - stroke_width * 0.5 - 2.0).max(8.0);
            self.paint_centered_gauge_value(
                target,
                value,
                center,
                inner_radius,
                radius < 22.0,
                text,
                secondary,
                muted,
            )?;
            if horizontal {
                let label_left = center.x + radius + 11.0;
                let label_width = (bounds.right - label_left - 10.0).max(0.0);
                let show_detail = height >= 50.0 && label_width >= 72.0 && !detail.is_empty();
                if show_detail {
                    target.clipped_text(
                        metric.label(),
                        &self.compact_label,
                        &Rect::from_xywh(label_left, center.y - 15.0, label_width, 16.0),
                        text,
                    );
                    target.clipped_text(
                        detail,
                        &self.compact_unit,
                        &Rect::from_xywh(label_left, center.y + 2.0, label_width, 14.0),
                        secondary,
                    );
                } else {
                    target.clipped_text(
                        metric.label(),
                        &self.compact_label,
                        &Rect::from_xywh(label_left, center.y - 9.0, label_width, 18.0),
                        label,
                    );
                }
            } else {
                target.clipped_text(
                    metric.label(),
                    &self.compact_center,
                    &Rect::from_xywh(
                        bounds.left + 4.0,
                        center.y + radius + 5.0,
                        (width - 8.0).max(0.0),
                        16.0,
                    ),
                    label,
                );
            }
        }
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn paint_disk(
        &self,
        target: &DrawPass<'_>,
        device: Option<&Device>,
        dark: bool,
        x: f32,
        card_top: f32,
        y: f32,
        width: f32,
        height: f32,
        text: &Brush,
        dim: &Brush,
        secondary: &Brush,
        muted: &Brush,
        accent: &Brush,
        grid: &Brush,
        baseline_brush: &Brush,
        axis_label: &Brush,
        specular: &Brush,
        round_stroke: &ID2D1StrokeStyle,
        dashed_stroke: &ID2D1StrokeStyle,
    ) -> windows::core::Result<()> {
        target.clipped_text(
            Metric::Disk.label(),
            &self.label,
            &Rect::from_xywh(x + 9.0, y, (width * 0.5 - 13.0).max(0.0), 19.0),
            dim,
        );
        let name = device.map_or(crate::i18n::text("monitor-unavailable"), |d| {
            d.name.trim_end_matches('\\')
        });
        target.clipped_text(
            name,
            &self.small_right,
            &Rect::from_xywh(x + width * 0.5, y, width * 0.5, 19.0),
            secondary,
        );
        let write_tint = write_color(dark);
        let write = canvas_result(self.brush(target, write_tint))?;
        let pair = width >= 220.0;
        let label_width = self.measure_disk_label_width();
        let readings = device.and_then(|d| d.rate);
        for index in 0..2 {
            let left = if pair {
                x + index as f32 * (width / 2.0 + 3.0)
            } else {
                x
            };
            let top = y + 22.0 + if pair { 0.0 } else { index as f32 * 22.0 };
            let column = if pair { width / 2.0 - 7.0 } else { width };
            let tint = if index == 0 { accent } else { &write };
            target.fill_ellipse(
                &Ellipse::circle(Vector2::new(left + 2.0, top + 11.5), 2.0),
                tint,
            );
            let value_offset = (7.0 + label_width + 4.0).min((column - 32.0).max(36.0));
            target.clipped_text(
                crate::i18n::text(if index == 0 {
                    "monitor-read"
                } else {
                    "monitor-write"
                }),
                &self.small,
                &Rect::from_xywh(left + 7.0, top, (value_offset - 10.0).max(0.0), 23.0),
                secondary,
            );
            self.rate_number(
                target,
                readings.map(|(a, b)| if index == 0 { a } else { b }),
                Rect::from_xywh(
                    left + value_offset,
                    top - 1.0,
                    (column - value_offset).max(1.0),
                    25.0,
                ),
                text,
                secondary,
                muted,
            )?;
        }
        let graph_top = if pair { y + 51.0 } else { y + 68.0 };
        let graph_bottom_reserve = if pair { 26.0 } else { 8.0 };
        let graph_height = card_top + height - graph_bottom_reserve - graph_top;
        if graph_height >= 15.0 {
            self.graph(
                target,
                Metric::Disk,
                device.map(|d| d.id.as_str()),
                dark,
                Rect::from_xywh(x, graph_top, width, graph_height),
                color(Metric::Disk, dark),
                accent,
                grid,
                baseline_brush,
                axis_label,
                specular,
                round_stroke,
                dashed_stroke,
            )?;
        }
        if pair && height >= 58.0 {
            let capacity = device
                .filter(|d| d.total > 0)
                .and_then(|d| {
                    d.used.map(|used| {
                        format!(
                            "{} {} / {}",
                            crate::i18n::text("monitor-used"),
                            bytes(used as f64),
                            bytes(d.total as f64)
                        )
                    })
                })
                .unwrap_or_else(|| crate::i18n::text("monitor-unavailable").into());
            let caption = if device.is_none() {
                crate::i18n::text("monitor-unavailable").into()
            } else if readings.is_none() {
                format!("{} · {capacity}", crate::i18n::text("monitor-collecting"))
            } else {
                capacity
            };
            target.clipped_text(
                &caption,
                &self.small,
                &Rect::from_xywh(x, card_top + height - 19.0, width, 15.0),
                secondary,
            );
        }
        Ok(())
    }
    fn rate_number(
        &self,
        target: &DrawPass<'_>,
        value: Option<f64>,
        rect: Rect,
        text: &Brush,
        secondary: &Brush,
        muted: &Brush,
    ) -> windows::core::Result<()> {
        let (number, unit) = value.map_or_else(|| ("—".into(), String::new()), rate_parts);
        if unit.is_empty() {
            target.clipped_text(&number, &self.disk_value, &rect, muted);
            return Ok(());
        }
        let layout = canvas_result(windows::canvas::TextLayout::new(
            &number,
            &self.disk_value,
            4096.0,
            25.0,
        ))?;
        let number_width = layout
            .metrics()
            .width_including_trailing_whitespace
            .min(rect.right - rect.left);
        target.clipped_text(
            &number,
            &self.disk_value,
            &Rect::from_xywh(rect.left, rect.top, number_width + 1.0, 25.0),
            text,
        );
        target.clipped_text(
            &unit,
            &self.small,
            &Rect::from_xywh(
                rect.left + number_width + 3.0,
                rect.top + 3.0,
                (rect.right - rect.left - number_width - 3.0).max(0.0),
                22.0,
            ),
            secondary,
        );
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn graph(
        &self,
        target: &DrawPass<'_>,
        metric: Metric,
        id: Option<&str>,
        dark: bool,
        rect: Rect,
        accent_color: ColorF,
        accent: &Brush,
        grid: &Brush,
        baseline_brush: &Brush,
        label: &Brush,
        specular: &Brush,
        round_stroke: &ID2D1StrokeStyle,
        dashed_stroke: &ID2D1StrokeStyle,
    ) -> windows::core::Result<()> {
        let samples: Vec<_> = self
            .snapshot
            .history
            .iter()
            .map(|f| (f.at, plot_value(f, metric, id, false), f.break_before))
            .collect();
        let writes: Vec<_> = if metric == Metric::Disk {
            self.snapshot
                .history
                .iter()
                .map(|f| (f.at, plot_value(f, metric, id, true), f.break_before))
                .collect()
        } else {
            Vec::new()
        };
        let percent = matches!(metric, Metric::Cpu | Metric::Gpu);
        let maximum = chart_maximum(
            metric,
            samples.iter().chain(&writes).filter_map(|(_, v, _)| *v),
        );
        let margin = if percent { 30.0 } else { 51.0 };
        let plot_height = (rect.bottom - rect.top).max(1.0);
        let plot = Rect::from_xywh(
            rect.left + margin,
            rect.top,
            (rect.right - rect.left - margin - 2.0).max(1.0),
            plot_height,
        );
        for fraction in [0.0, 0.5, 1.0] {
            let y = plot.top + plot_height * fraction;
            if fraction == 1.0 {
                target.draw_line(
                    Vector2::new(plot.left, y),
                    Vector2::new(plot.right, y),
                    baseline_brush,
                    0.75,
                );
            } else {
                target.draw_line_styled(
                    Vector2::new(plot.left, y),
                    Vector2::new(plot.right, y),
                    grid,
                    0.65,
                    Some(dashed_stroke),
                );
            }
            let show_tick = fraction == 0.0
                || (fraction == 1.0 && plot_height >= 24.0)
                || (fraction == 0.5 && plot_height >= 38.0);
            if !show_tick {
                continue;
            }
            let tick = if percent {
                format!("{:.0}%", maximum * f64::from(1.0 - fraction))
            } else if fraction == 1.0 {
                "0".into()
            } else {
                let (number, unit) = rate_parts(maximum * f64::from(1.0 - fraction));
                format!("{number}{unit}")
            };
            let top = if fraction == 0.0 {
                y - 2.0
            } else if fraction == 1.0 {
                y - 12.0
            } else {
                y - 7.0
            };
            target.clipped_text(
                &tick,
                &self.axis,
                &Rect::from_xywh(rect.left, top, margin - 6.0, 14.0),
                label,
            );
        }
        let halo = canvas_result(self.brush(
            target,
            ColorF::new(
                accent_color.r,
                accent_color.g,
                accent_color.b,
                if dark { 0.28 } else { 0.22 },
            ),
        ))?;
        let area_stops = [
            (
                0.0,
                ColorF::new(
                    accent_color.r,
                    accent_color.g,
                    accent_color.b,
                    if dark { 0.28 } else { 0.20 },
                ),
            ),
            (
                0.62,
                ColorF::new(
                    accent_color.r,
                    accent_color.g,
                    accent_color.b,
                    if dark { 0.08 } else { 0.055 },
                ),
            ),
            (
                1.0,
                ColorF::new(accent_color.r, accent_color.g, accent_color.b, 0.0),
            ),
        ];
        graph_series(
            target,
            &samples,
            self.snapshot.at,
            plot,
            maximum,
            accent,
            &area_stops,
            &halo,
            specular,
            round_stroke,
        )?;
        if metric == Metric::Disk {
            let c = write_color(dark);
            // Write series uses a distinct blue; both directions share one scale.
            let stroke = canvas_result(self.brush(target, c))?;
            let write_halo = canvas_result(self.brush(
                target,
                ColorF::new(c.r, c.g, c.b, if dark { 0.28 } else { 0.22 }),
            ))?;
            let write_stops = [
                (
                    0.0,
                    ColorF::new(c.r, c.g, c.b, if dark { 0.16 } else { 0.11 }),
                ),
                (1.0, ColorF::new(c.r, c.g, c.b, 0.0)),
            ];
            graph_series(
                target,
                &writes,
                self.snapshot.at,
                plot,
                maximum,
                &stroke,
                &write_stops,
                &write_halo,
                specular,
                round_stroke,
            )?;
        }
        Ok(())
    }
}

fn standard_heights(metrics: &[Metric], available: f32) -> Vec<f32> {
    if metrics.is_empty() {
        return Vec::new();
    }
    if metrics.len() == 1 {
        return vec![available];
    }
    let memory = metrics.contains(&Metric::Memory);
    let memory_height = (available * 0.12).clamp(48.0, 64.0).min(available);
    let weight = |metric| match metric {
        Metric::Memory => 0.0,
        Metric::Gpu => 1.1,
        Metric::Disk => 1.3,
        _ => 1.0,
    };
    let total: f32 = metrics.iter().map(|m| weight(*m)).sum();
    if total <= 0.0 {
        return vec![available / metrics.len() as f32; metrics.len()];
    }
    let rest = (available - if memory { memory_height } else { 0.0 }).max(0.0);
    metrics
        .iter()
        .map(|m| {
            if *m == Metric::Memory {
                memory_height
            } else {
                rest * weight(*m) / total
            }
        })
        .collect()
}
/// Flow in configured order. Percentage tiles occupy two units, paired rates three.
/// Seven units fit a rate tile and two gauges, keeping all five metrics in two rows.
/// Incomplete rows expand to fill the panel instead of leaving empty grid cells.
fn compact_tiles(metrics: &[Metric], bounds: Rect) -> Vec<Rect> {
    let weight = |metric: &Metric| {
        if matches!(metric, Metric::Network | Metric::Disk) {
            3
        } else {
            2
        }
    };
    let mut rows = Vec::new();
    let mut start = 0;
    let mut units = 0;
    for (index, metric) in metrics.iter().enumerate() {
        let next = weight(metric);
        if units + next > 7 {
            rows.push((start, index, units));
            start = index;
            units = 0;
        }
        units += next;
    }
    if units > 0 {
        rows.push((start, metrics.len(), units));
    }
    let gap = 6.0;
    let height = ((bounds.bottom - bounds.top - gap * rows.len().saturating_sub(1) as f32)
        / rows.len().max(1) as f32)
        .max(1.0);
    let mut tiles = Vec::with_capacity(metrics.len());
    for (row, (start, end, units)) in rows.iter().copied().enumerate() {
        let available = (bounds.right - bounds.left - gap * (end - start - 1) as f32).max(1.0);
        let mut left = bounds.left;
        for metric in &metrics[start..end] {
            let width = available * weight(metric) as f32 / units as f32;
            tiles.push(Rect::from_xywh(
                left,
                bounds.top + row as f32 * (height + gap),
                width,
                height,
            ));
            left += width + gap;
        }
    }
    tiles
}

fn rate_parts(value: f64) -> (String, String) {
    let (value, unit) = [(3, "GiB/s"), (2, "MiB/s"), (1, "KiB/s")]
        .into_iter()
        .find_map(|(power, unit)| {
            let scale = 1024_f64.powi(power);
            (value >= scale).then_some((value / scale, unit))
        })
        .unwrap_or((value, "B/s"));
    let number = if value >= 100.0 || unit == "B/s" {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    };
    (number, unit.into())
}
fn chart_maximum(metric: Metric, values: impl Iterator<Item = f64>) -> f64 {
    if matches!(metric, Metric::Cpu | Metric::Gpu) {
        return 100.0;
    }
    let peak = values.fold(0.0, f64::max);
    if peak == 0.0 {
        return 1024.0;
    }
    let target = peak * 1.12;
    let unit = [3, 2, 1]
        .into_iter()
        .map(|power| 1024_f64.powi(power))
        .find(|unit| target >= *unit)
        .unwrap_or(1.0);
    let magnitude = 10_f64.powf((target / unit).log10().floor()) * unit;
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|step| step * magnitude)
        .find(|cap| *cap >= target)
        .unwrap_or(target)
}
fn plot_value(frame: &Frame, metric: Metric, id: Option<&str>, writing: bool) -> Option<f64> {
    if metric == Metric::Disk {
        return frame
            .disks
            .iter()
            .find(|d| Some(d.id.as_str()) == id)?
            .rate
            .map(|(read, write)| if writing { write } else { read });
    }
    graph_value(frame, metric, id)
}
fn write_color(dark: bool) -> ColorF {
    if dark {
        ColorF::new(0.44, 0.67, 0.96, 1.0)
    } else {
        ColorF::new(0.15, 0.46, 0.82, 1.0)
    }
}
fn upload_color(dark: bool) -> ColorF {
    if dark {
        ColorF::new(0.42, 0.72, 0.96, 1.0)
    } else {
        ColorF::new(0.14, 0.48, 0.78, 1.0)
    }
}
type PlotSample = (std::time::Instant, Option<f64>, bool);

// Segment boundaries are recorded by the sampler. Changing the refresh setting
// must never reinterpret already collected history as missing samples.
fn graph_segments(
    samples: &[PlotSample],
    at: std::time::Instant,
    rect: Rect,
    maximum: f64,
) -> Vec<Vec<Vector2>> {
    let mut segments = Vec::new();
    let mut segment = Vec::new();
    for &(time, value, break_before) in samples {
        if (value.is_none() || break_before) && !segment.is_empty() {
            segments.push(std::mem::take(&mut segment));
        }
        if let Some(value) = value {
            let age = at.saturating_duration_since(time).as_secs_f32();
            segment.push(Vector2::new(
                rect.right - (rect.right - rect.left) * age.min(60.0) / 60.0,
                rect.bottom - (rect.bottom - rect.top) * (value / maximum).clamp(0.0, 1.0) as f32,
            ));
        }
    }
    if !segment.is_empty() {
        segments.push(segment);
    }
    segments
}

#[allow(clippy::too_many_arguments)]
fn graph_series(
    target: &DrawPass<'_>,
    samples: &[PlotSample],
    at: std::time::Instant,
    rect: Rect,
    maximum: f64,
    stroke: &Brush,
    area_stops: &[(f32, ColorF)],
    halo: &Brush,
    specular: &Brush,
    round_stroke: &ID2D1StrokeStyle,
) -> windows::core::Result<()> {
    let segments = graph_segments(samples, at, rect, maximum);
    for segment in &segments {
        draw_segment(
            target,
            segment,
            rect.top,
            rect.bottom,
            stroke,
            area_stops,
            round_stroke,
        )?;
    }
    if samples.last().is_some_and(|(_, value, _)| value.is_some())
        && let Some(&point) = segments.last().and_then(|segment| segment.last())
    {
        target.fill_ellipse(&Ellipse::circle(point, 4.6), halo);
        target.fill_ellipse(&Ellipse::circle(point, 2.3), stroke);
        target.fill_ellipse(&Ellipse::circle(point, 0.95), specular);
    }
    Ok(())
}

fn draw_segment(
    target: &DrawPass<'_>,
    points: &[Vector2],
    top: f32,
    baseline: f32,
    accent: &Brush,
    area_stops: &[(f32, ColorF)],
    round_stroke: &ID2D1StrokeStyle,
) -> windows::core::Result<()> {
    if points.len() < 2 {
        return Ok(());
    }
    target.fill_smooth_area_gradient(points, baseline, top, area_stops)?;
    target.stroke_smooth_curve(points, accent, 1.85, Some(round_stroke))?;
    Ok(())
}
fn color(metric: Metric, dark: bool) -> ColorF {
    let (r, g, b) = match metric {
        Metric::Cpu => {
            if dark {
                (0.36, 0.69, 1.00)
            } else {
                (0.09, 0.44, 0.84)
            }
        }
        Metric::Memory => {
            if dark {
                (0.73, 0.56, 0.99)
            } else {
                (0.52, 0.30, 0.84)
            }
        }
        Metric::Gpu => {
            if dark {
                (0.22, 0.80, 0.82)
            } else {
                (0.03, 0.54, 0.58)
            }
        }
        Metric::Network => {
            if dark {
                (0.26, 0.80, 0.56)
            } else {
                (0.06, 0.56, 0.35)
            }
        }
        Metric::Disk => {
            if dark {
                (0.96, 0.70, 0.32)
            } else {
                (0.74, 0.43, 0.09)
            }
        }
    };
    ColorF::new(r, g, b, 1.0)
}

fn selected_device<'a>(
    frame: &'a Frame,
    metric: Metric,
    options: &Preferences,
) -> Option<&'a Device> {
    let (devices, selected) = match metric {
        Metric::Network => (&frame.networks, &options.network),
        Metric::Disk => (&frame.disks, &options.disk),
        Metric::Gpu => (&frame.gpus, &options.gpu),
        _ => return None,
    };
    if let Some(id) = selected {
        let id = if metric == Metric::Gpu {
            crate::gpu::resolve(id)
        } else {
            id.clone()
        };
        return devices.iter().find(|d| d.id == id);
    }
    match metric {
        Metric::Network => devices.iter().max_by(|a, b| {
            let score = |d: &Device| d.rate.map_or(0.0, |(a, b)| a + b);
            score(a).total_cmp(&score(b)).then_with(|| b.id.cmp(&a.id))
        }),
        Metric::Gpu => devices
            .iter()
            .max_by_key(|d| (d.usage.is_some() || d.used.is_some(), d.total)),
        Metric::Disk => devices
            .iter()
            .find(|d| d.id.trim_end_matches('\\').eq_ignore_ascii_case(&SYSTEM_DRIVE))
            .or_else(|| devices.first()),
        _ => None,
    }
}
fn presentation(frame: &Frame, metric: Metric, device: Option<&Device>) -> (String, String) {
    let missing = crate::i18n::text("monitor-unavailable");
    let waiting = crate::i18n::text("monitor-collecting");
    let percent = |value: Option<f64>| value.map_or_else(|| "—".into(), |v| format!("{v:.0}%"));
    match metric {
        Metric::Cpu => (
            percent(frame.cpu),
            if frame.cpu.is_some() {
                crate::i18n::text("monitor-total-cpu")
            } else {
                waiting
            }
            .into(),
        ),
        Metric::Memory => frame.memory.map_or_else(
            || ("—".into(), missing.into()),
            |(used, total)| {
                (
                    percent(Some(
                        (used as f64 / total.max(1) as f64 * 100.0).clamp(0.0, 100.0),
                    )),
                    format!("{} / {}", bytes(used as f64), bytes(total as f64)),
                )
            },
        ),
        Metric::Gpu => device.map_or_else(
            || ("—".into(), missing.into()),
            |d| {
                let detail = d.used.map_or_else(
                    || {
                        if d.usage.is_some() {
                            d.name.clone()
                        } else {
                            format!("{missing} · {}", d.name)
                        }
                    },
                    |used| {
                        if d.total > 0 {
                            format!(
                                "{} / {} · {}",
                                bytes(used as f64),
                                bytes(d.total as f64),
                                d.name
                            )
                        } else {
                            format!("{} · {}", bytes(used as f64), d.name)
                        }
                    },
                );
                (percent(d.usage), detail)
            },
        ),
        Metric::Network | Metric::Disk => device.map_or_else(
            || ("—".into(), missing.into()),
            |d| {
                let (left, right) = if metric == Metric::Network {
                    ("↓", "↑")
                } else {
                    (
                        crate::i18n::text("monitor-read"),
                        crate::i18n::text("monitor-write"),
                    )
                };
                d.rate.map_or_else(
                    || ("—".into(), format!("{} · {waiting}", d.name)),
                    |(a, b)| {
                        (
                            format!("{left} {}/s", bytes(a)),
                            format!("{right} {}/s · {}", bytes(b), d.name),
                        )
                    },
                )
            },
        ),
    }
}
fn graph_value(frame: &Frame, metric: Metric, id: Option<&str>) -> Option<f64> {
    match metric {
        Metric::Cpu => frame.cpu,
        Metric::Gpu => frame.gpus.iter().find(|d| Some(d.id.as_str()) == id)?.usage,
        Metric::Network => frame
            .networks
            .iter()
            .find(|d| Some(d.id.as_str()) == id)?
            .rate
            .map(|(a, b)| a + b),
        Metric::Disk => frame
            .disks
            .iter()
            .find(|d| Some(d.id.as_str()) == id)?
            .rate
            .map(|(a, b)| a + b),
        Metric::Memory => None,
    }
}
fn bytes(value: f64) -> String {
    for (power, unit) in [(3, "GiB"), (2, "MiB"), (1, "KiB")] {
        let scale = 1024_f64.powi(power);
        if value >= scale {
            return format!("{:.1} {unit}", value / scale);
        }
    }
    format!("{value:.0} B")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_dashboard_flows_in_configured_order_without_overlaps_or_empty_rows() {
        fn check(metrics: &mut Vec<Metric>, remaining: &[Metric]) {
            for (width, height) in [(300.0, 240.0), (320.0, 280.0), (500.0, 240.0)] {
                let bounds = Rect::from_xywh(10.0, 56.0, width - 20.0, height - 90.0);
                let tiles = compact_tiles(metrics, bounds);
                assert_eq!(tiles.len(), metrics.len());
                let rows = usize::from(!tiles.is_empty())
                    + tiles
                        .windows(2)
                        .filter(|pair| pair[0].top != pair[1].top)
                        .count();
                assert!(rows <= 2);
                for (index, tile) in tiles.iter().enumerate() {
                    assert!(tile.right > tile.left && tile.bottom > tile.top);
                    assert!(tile.left >= bounds.left && tile.top >= bounds.top);
                    assert!(
                        tile.right <= bounds.right + 0.01 && tile.bottom <= bounds.bottom + 0.01
                    );
                    if let Some(next) = tiles.get(index + 1) {
                        assert!(
                            next.top >= tile.bottom
                                || (next.top == tile.top && next.left >= tile.right)
                        );
                    }
                    if tiles.get(index + 1).is_none_or(|next| next.top != tile.top) {
                        assert!((tile.right - bounds.right).abs() < 0.01);
                    }
                }
            }
            for (index, metric) in remaining.iter().enumerate() {
                metrics.push(*metric);
                let mut rest = remaining.to_vec();
                rest.remove(index);
                check(metrics, &rest);
                metrics.pop();
            }
        }
        let metrics = Preferences::default().metrics;
        let tiles = compact_tiles(&metrics, Rect::from_xywh(4.0, 50.0, 312.0, 202.0));
        assert_eq!(tiles[0].top, tiles[2].top);
        assert_eq!(tiles[3].top, tiles[4].top);
        assert!(tiles[3].top > tiles[0].bottom);
        check(&mut Vec::new(), &metrics);
    }

    #[test]
    fn compact_dashboard_renders_sample_values_and_limits_at_native_scales() {
        use windows::core::Interface;
        let device = windows::canvas::GpuDevice::new_warp().unwrap();
        let mut drawing = Drawing::new().unwrap();
        drawing.was_paused = true;
        let device_reading = |id: &str, rate, usage| Device {
            id: id.into(),
            name: id.into(),
            rate,
            usage,
            used: None,
            total: 0,
        };
        let orders = [
            Preferences::default().metrics,
            vec![
                Metric::Disk,
                Metric::Cpu,
                Metric::Memory,
                Metric::Network,
                Metric::Gpu,
            ],
        ];
        for (order, metrics) in orders.into_iter().enumerate() {
            for (width, height) in [(320_i32, 280_i32), (300, 240)] {
                for dark in [false, true] {
                    for scale in [1.0, 1.5, 2.0] {
                        for limits in [false, true] {
                            drawing.snapshot = Arc::new(Snapshot {
                                frame: Arc::new(Frame {
                                    cpu: Some(if limits { 100.0 } else { 13.0 }),
                                    memory: Some((if limits { 0 } else { 8 }, 16)),
                                    gpus: vec![device_reading(
                                        "gpu",
                                        None,
                                        if limits { None } else { Some(15.0) },
                                    )],
                                    networks: vec![device_reading(
                                        "network",
                                        Some((108.0 * 1024.0, 5.5 * 1024.0)),
                                        None,
                                    )],
                                    disks: vec![device_reading(
                                        "disk",
                                        Some((0.0, 282.0 * 1024.0)),
                                        None,
                                    )],
                                    ..Default::default()
                                }),
                                ..Default::default()
                            });
                            let options = Preferences {
                                metrics: metrics.clone(),
                                compact: true,
                                paused: true,
                                ..Default::default()
                            };
                            let bitmap = device
                                .create_render_target(
                                    (width as f32 * scale) as u32,
                                    (height as f32 * scale) as u32,
                                )
                                .unwrap();
                            let mut result = Ok(());
                            bitmap.draw(|session| {
                                let ptr = session.as_interface::<windows::Win32::Graphics::Direct2D::ID2D1DeviceContext>().as_raw();
                                let native = unsafe { windows::Win32::Graphics::Direct2D::ID2D1DeviceContext::from_raw_borrowed(&ptr).unwrap() };
                                unsafe { native.SetDpi(96.0 * scale, 96.0 * scale); }
                                let target = DrawPass::new(native);
                                let background = if dark { 0.12549 } else { 1.0 };
                                target.clear(ColorF::new(background, background, background, 1.0));
                                let ink = if dark { 1.0 } else { 0.0 };
                                let text = target.create_solid_brush(ColorF::new(ink, ink, ink, 1.0)).unwrap();
                                target.clipped_text("系统监控", &drawing.compact_center, &Rect::from_xywh(0.0, 10.0, width as f32, 30.0), &text);
                                result = drawing.paint(&target, &options, Rect::from_xywh(6.0, 56.0, (width - 12) as f32, (height - 62) as f32), dark, ink);
                                Ok(())
                            }).unwrap();
                            result.unwrap();
                            let pixels = bitmap.read_pixels().unwrap();
                            assert!(
                                pixels.chunks_exact(4).any(|p| p[0] != p[1] || p[1] != p[2]),
                                "colored gauges/rate markers missing"
                            );
                            if std::env::var_os("LUCIDDESK_TEST_EXPORT_SNAPSHOTS").is_some()
                                && scale == 1.0
                                && !limits
                            {
                                let mut bmp = vec![0_u8; 54];
                                bmp[0..2].copy_from_slice(b"BM");
                                bmp[2..6]
                                    .copy_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
                                bmp[10..14].copy_from_slice(&54_u32.to_le_bytes());
                                bmp[14..18].copy_from_slice(&40_u32.to_le_bytes());
                                bmp[18..22].copy_from_slice(&width.to_le_bytes());
                                bmp[22..26].copy_from_slice(&(-height).to_le_bytes());
                                bmp[26..28].copy_from_slice(&1_u16.to_le_bytes());
                                bmp[28..30].copy_from_slice(&32_u16.to_le_bytes());
                                bmp.extend_from_slice(&pixels);
                                let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                                    .join("../../target")
                                    .join(format!(
                                        "monitor-dashboard-{order}-{width}-{}.bmp",
                                        if dark { "dark" } else { "light" }
                                    ));
                                std::fs::write(path, bmp).unwrap();
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn history_keeps_valid_delayed_and_mixed_interval_samples_connected() {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        // Five-second history followed by a faster refresh and a short delay:
        // none of these valid measurements is a pause or a missing reading.
        let samples: Vec<_> = [0, 5000, 10000, 11000, 13500, 14500]
            .into_iter()
            .map(|ms| (start + Duration::from_millis(ms), Some(10.0), false))
            .collect();
        let segments = graph_segments(
            &samples,
            samples.last().unwrap().0,
            Rect::from_xywh(0.0, 0.0, 600.0, 100.0),
            100.0,
        );
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].len(), 6);
        // Preserve real time spacing; no fabricated samples or zeroes.
        assert!((segments[0][1].x - segments[0][0].x - 50.0).abs() < 0.01);
        assert!((segments[0][4].x - segments[0][3].x - 25.0).abs() < 0.01);
    }

    #[test]
    fn history_still_breaks_for_missing_readings_and_explicit_pause_boundaries() {
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let samples: Vec<_> = [
            (Some(10.0), true),
            (Some(20.0), false),
            (None, false),
            (Some(30.0), false),
            (Some(40.0), false),
            (Some(50.0), true),
            (Some(60.0), false),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (value, boundary))| (start + Duration::from_secs(i as u64), value, boundary))
        .collect();
        let segments = graph_segments(
            &samples,
            samples.last().unwrap().0,
            Rect::from_xywh(0.0, 0.0, 600.0, 100.0),
            100.0,
        );
        assert_eq!(segments.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2]);
    }

    #[test]
    fn axes_keep_percentages_absolute_and_disk_directions_separate() {
        assert_eq!(chart_maximum(Metric::Cpu, [2.0, 3.0].into_iter()), 100.0);
        assert_eq!(chart_maximum(Metric::Gpu, [90.0, 99.0].into_iter()), 100.0);
        let mut frame = Frame::default();
        frame.disks.push(Device {
            id: "disk".into(),
            name: "C:".into(),
            rate: Some((4096.0, 3072.0)),
            used: Some(100),
            total: 200,
            usage: None,
        });
        assert_eq!(
            plot_value(&frame, Metric::Disk, Some("disk"), false),
            Some(4096.0)
        );
        assert_eq!(
            plot_value(&frame, Metric::Disk, Some("disk"), true),
            Some(3072.0)
        );
        assert_eq!(
            chart_maximum(Metric::Disk, [4096.0, 3072.0].into_iter()),
            5120.0
        );
        assert_eq!(
            rate_parts(34.3 * 1024.0 * 1024.0),
            ("34.3".into(), "MiB/s".into())
        );
    }
    #[test]
    fn memory_uses_less_space_so_chart_cards_have_meaningful_height() {
        let metrics = [
            Metric::Cpu,
            Metric::Memory,
            Metric::Gpu,
            Metric::Network,
            Metric::Disk,
        ];
        let heights = standard_heights(&metrics, 500.0);
        assert!((heights.iter().sum::<f32>() - 500.0).abs() < 0.01);
        assert!(heights[1] <= 64.0);
        assert!(heights[0] - 38.0 >= 60.0);
        assert!(heights[2] - 52.0 >= 50.0);
        assert!(heights[4] - 77.0 >= 50.0);
    }
    #[test]
    fn disconnected_selected_device_never_silently_switches_to_another() {
        let mut frame = Frame::default();
        frame.networks.push(Device {
            id: "other".into(),
            name: "Other".into(),
            rate: Some((100.0, 200.0)),
            total: 0,
            used: None,
            usage: None,
        });
        let prefs = Preferences {
            network: Some("missing".into()),
            ..Default::default()
        };
        assert!(selected_device(&frame, Metric::Network, &prefs).is_none());
        assert_eq!(graph_value(&frame, Metric::Network, Some("missing")), None);
    }
    #[test]
    fn rates_use_binary_units_and_preserve_zero_as_a_real_reading() {
        assert_eq!(bytes(0.0), "0 B");
        assert_eq!(bytes(1024.0 * 1024.0), "1.0 MiB");
        assert_eq!(
            presentation(
                &Frame {
                    cpu: Some(0.0),
                    ..Default::default()
                },
                Metric::Cpu,
                None
            )
            .0,
            "0%"
        );
        assert_eq!(presentation(&Frame::default(), Metric::Cpu, None).0, "—");
    }
    #[test]
    fn automatic_gpu_prefers_live_counters_over_larger_unavailable_adapters() {
        let mut frame = Frame::default();
        frame.gpus.push(Device {
            id: "real".into(),
            name: "GPU".into(),
            rate: None,
            used: Some(1024),
            total: 4096,
            usage: Some(1.0),
        });
        frame.gpus.push(Device {
            id: "unavailable".into(),
            name: "GPU".into(),
            rate: None,
            used: None,
            total: 8192,
            usage: None,
        });
        assert_eq!(
            selected_device(&frame, Metric::Gpu, &Preferences::default())
                .unwrap()
                .id,
            "real"
        );
    }

    #[test]
    fn edge_cases_avoid_nan_adapt_write_color_and_render_empty_and_standard_views() {
        use std::time::{Duration, Instant};
        use windows::core::Interface;
        let zero_mem = Frame {
            memory: Some((0, 0)),
            ..Default::default()
        };
        assert_eq!(presentation(&zero_mem, Metric::Memory, None).0, "0%");
        assert_ne!(write_color(true), write_color(false));
        assert_eq!(
            standard_heights(&[Metric::Memory, Metric::Memory], 100.0),
            vec![50.0, 50.0]
        );

        let device = windows::canvas::GpuDevice::new_warp().unwrap();
        let mut drawing = Drawing::new().unwrap();
        drawing.was_paused = true;
        let now = Instant::now();
        let mut history = std::collections::VecDeque::new();
        let cpu_wave = [
            18.0, 24.0, 22.0, 35.0, 48.0, 42.0, 31.0, 28.0, 52.0, 64.0, 58.0, 44.0, 39.0, 33.0,
            41.0, 36.0,
        ];
        let gpu_wave = [
            8.0, 12.0, 14.0, 26.0, 32.0, 29.0, 22.0, 19.0, 25.0, 38.0, 46.0, 41.0, 34.0, 28.0,
            31.0, 27.0,
        ];
        let net_wave = [
            120.0, 340.0, 280.0, 620.0, 980.0, 740.0, 410.0, 260.0, 520.0, 860.0, 1180.0, 920.0,
            640.0, 490.0, 580.0, 430.0,
        ];
        let disk_r = [
            0.4, 1.2, 0.8, 3.6, 5.2, 2.8, 1.1, 0.5, 2.4, 4.8, 6.2, 3.9, 1.8, 1.1, 2.6, 1.9,
        ];
        let disk_w = [
            0.2, 0.5, 1.4, 2.1, 1.6, 0.9, 2.8, 3.4, 1.9, 1.2, 2.5, 4.1, 3.2, 1.7, 1.3, 2.4,
        ];
        for step in 0..cpu_wave.len() {
            let at = now - Duration::from_secs(((cpu_wave.len() - 1 - step) * 4) as u64);
            history.push_back(Arc::new(Frame {
                at,
                break_before: step == 0,
                cpu: Some(cpu_wave[step]),
                memory: Some((29 * 1024 * 1024 * 1024, 64 * 1024 * 1024 * 1024)),
                gpus: vec![Device {
                    id: "gpu".into(),
                    name: "NVIDIA GeForce RTX 4080 SUPER".into(),
                    rate: None,
                    used: Some(4 * 1024 * 1024 * 1024),
                    total: 16 * 1024 * 1024 * 1024,
                    usage: Some(gpu_wave[step]),
                }],
                networks: vec![Device {
                    id: "net".into(),
                    name: "以太网".into(),
                    rate: Some((net_wave[step] * 1024.0, 142.0 * 1024.0)),
                    used: None,
                    total: 0,
                    usage: None,
                }],
                disks: vec![Device {
                    id: "C:\\".into(),
                    name: "C:\\".into(),
                    rate: Some((disk_r[step] * 1024.0 * 1024.0, disk_w[step] * 1024.0 * 1024.0)),
                    used: Some(251 * 1024 * 1024 * 1024),
                    total: 930 * 1024 * 1024 * 1024,
                    usage: None,
                }],
            }));
        }
        let latest = history.back().unwrap().clone();
        drawing.snapshot = Arc::new(Snapshot {
            sequence: 16,
            unavailable: false,
            frame: latest,
            history,
        });
        for (tag, metrics, width, height, dark) in [
            ("empty", Vec::new(), 320_i32, 280_i32, true),
            ("min-light", Preferences::default().metrics, 300, 400, false),
            ("rich-dark", Preferences::default().metrics, 360, 600, true),
            ("rich-light", Preferences::default().metrics, 360, 600, false),
            ("mem-only", vec![Metric::Memory], 320, 280, true),
        ] {
            let options = Preferences {
                metrics,
                compact: false,
                paused: tag != "rich-dark" && tag != "rich-light",
                ..Default::default()
            };
            drawing.was_paused = true;
            if tag == "rich-dark" || tag == "rich-light" {
                // Keep synthetic snapshot while still rendering live status indicator via options.paused=true.
            }
            let options = Preferences {
                paused: true,
                ..options
            };
            let bitmap = device
                .create_render_target(width as u32, height as u32)
                .unwrap();
            let mut result = Ok(());
            bitmap
                .draw(|session| {
                    let ptr = session.as_interface::<windows::Win32::Graphics::Direct2D::ID2D1DeviceContext>().as_raw();
                    let native = unsafe {
                        windows::Win32::Graphics::Direct2D::ID2D1DeviceContext::from_raw_borrowed(
                            &ptr,
                        )
                        .unwrap()
                    };
                    let target = DrawPass::new(native);
                    let background = if dark { 0.12549 } else { 1.0 };
                    target.clear(ColorF::new(background, background, background, 1.0));
                    result = drawing.paint(
                        &target,
                        &options,
                        Rect::from_xywh(6.0, 56.0, (width - 12) as f32, (height - 62) as f32),
                        dark,
                        if dark { 1.0 } else { 0.0 },
                    );
                    Ok(())
                })
                .unwrap();
            result.unwrap();
            let pixels = bitmap.read_pixels().unwrap();
            let bg = if dark {
                [32_u8, 32, 32, 255]
            } else {
                [255_u8, 255, 255, 255]
            };
            assert!(pixels.chunks_exact(4).any(|p| p != bg));
            if std::env::var_os("LUCIDDESK_TEST_EXPORT_SNAPSHOTS").is_some()
                && (tag == "rich-dark" || tag == "rich-light")
            {
                let mut bmp = vec![0_u8; 54];
                bmp[0..2].copy_from_slice(b"BM");
                bmp[2..6].copy_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
                bmp[10..14].copy_from_slice(&54_u32.to_le_bytes());
                bmp[14..18].copy_from_slice(&40_u32.to_le_bytes());
                bmp[18..22].copy_from_slice(&width.to_le_bytes());
                bmp[22..26].copy_from_slice(&(-height).to_le_bytes());
                bmp[26..28].copy_from_slice(&1_u16.to_le_bytes());
                bmp[28..30].copy_from_slice(&32_u16.to_le_bytes());
                bmp.extend_from_slice(&pixels);
                let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target")
                    .join(format!("monitor-standard-{tag}.bmp"));
                std::fs::write(path, bmp).unwrap();
            }
        }
    }
}
