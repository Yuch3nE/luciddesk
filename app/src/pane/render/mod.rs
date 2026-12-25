//! Cached Canvas content. Live windows draw directly into the GPU swap chain.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
use windows::canvas::{Brush, ColorF, Rect, RoundedRect, Vector2};

use super::native_graphics::canvas_result;
use super::{GroupModel, assets, canvas, layout::HEADER};
use luciddesk_api::FolderColumn;
use luciddesk_window::controls::motion::Highlights;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;

use windows::core::Result;
use windows_sys::Win32::Foundation::RECT;
mod flyout_shadow;
pub(super) use flyout_shadow::FlyoutShadow;
mod ink;
mod text_layer;
use text_layer::{Glyphs, Run};
mod redraw;
mod tabview;
pub(super) use redraw::Redraw;
type ImageBitmap = (Weak<assets::Pixels>, windows::canvas::Bitmap, (u32, u32));
const IMAGE_UPLOADS_PER_FRAME: usize = 8;

#[derive(PartialEq)]
struct ViewportKey {
    width: u32,
    height: u32,
    scale: f32,
    scroll: usize,
    scroll_x: f32,
    list: bool,
    folder: bool,
    fixed_grid: bool,
    free_layout: bool,
    icon_size: f32,
    grid_scale: f32,
    icon_display: luciddesk_core::IconDisplay,
    items: (usize, usize, u64),
    image_revision: u64,
    tab: luciddesk_core::PanelId,
    font: (u64, u64, &'static str),
}

// A quiet, font-independent silhouette fills the same slot as the real icon.
// It also remains useful when Shell extraction fails; no perpetual loading animation.
fn draw_placeholder(
    target: &canvas::DrawPass<'_>,
    slot: Rect,
    folder: bool,
    fill: &windows::canvas::Brush,
    edge: &windows::canvas::Brush,
    scale: f32,
) {
    let size = slot.right - slot.left;
    let x = slot.left;
    let y = slot.top;
    let stroke = 1.0 / scale;
    let half = stroke * 0.5;
    let snap = |v: f32| (v * scale).round() / scale;
    let snap_line = |v: f32| (v * scale).round() / scale;
    let shape = |left: f32, top: f32, width: f32, height: f32| RoundedRect {
        rect: Rect::from_xywh(x + left * size, y + top * size, width * size, height * size),
        radius_x: size * 0.06,
        radius_y: size * 0.06,
    };
    let outline = |source: &RoundedRect| {
        let rect = source.rect;
        RoundedRect {
            rect: Rect::from_xywh(
                snap(rect.left) + half,
                snap(rect.top) + half,
                (snap(rect.right) - snap(rect.left) - stroke).max(0.0),
                (snap(rect.bottom) - snap(rect.top) - stroke).max(0.0),
            ),
            radius_x: (source.radius_x - half).max(0.0),
            radius_y: (source.radius_y - half).max(0.0),
        }
    };
    if folder {
        let tab = shape(0.10, 0.22, 0.38, 0.22);
        target.fill_rounded_rect(&tab, fill);
        target.draw_rounded_rect(&outline(&tab), edge, stroke);
        let body = shape(0.10, 0.34, 0.80, 0.48);
        target.fill_rounded_rect(&body, fill);
        target.draw_rounded_rect(&outline(&body), edge, stroke);
    } else {
        let body = shape(0.22, 0.10, 0.56, 0.80);
        target.fill_rounded_rect(&body, fill);
        target.draw_rounded_rect(&outline(&body), edge, stroke);
        for (top, width) in [(0.55, 0.32), (0.69, 0.22)] {
            let line_y = snap_line(y + size * top) + half;
            target.draw_line(
                Vector2::new(snap_line(x + size * 0.34), line_y),
                Vector2::new(snap_line(x + size * (0.34 + width)), line_y),
                edge,
                stroke,
            );
        }
    }
}

struct TitleLayout {
    text: String,
    bold: bool,
    natural_width: f32,
    width_pixels: f32,
    scale: f32,
    layout: windows::canvas::TextLayout,
    prepared: Option<(std::rc::Rc<canvas::ColorLayout>, f32)>,
}

fn scroll_context(model: &GroupModel, width: u32, height: u32, scale: f32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (
        width,
        height,
        scale.to_bits(),
        model.active_tab,
        model.folder.is_some(),
        model.is_list(),
        model.fixed_grid,
        model.free_layout,
        model.items.as_ptr() as usize,
        model.items.len(),
        model.items_revision,
        model.icon_size.to_bits(),
    )
        .hash(&mut hash);
    model.options.grid_scale.to_bits().hash(&mut hash);
    hash.finish()
}

/// Measure and draw a single menu level with the same column boundaries.
/// An icon in a sibling flyout must not indent a text-only submenu.
struct Win11Columns {
    label_left: f32,
    shortcut_width: f32,
    label_end_padding: f32,
}

impl Win11Columns {
    const INSET: f32 = 16.0;
    const TRAILING_ICON_LEFT_FROM_END: f32 = 28.0;

    fn new(has_icon: bool, shortcut_width: f32, has_bar: bool) -> Self {
        Self {
            label_left: Self::INSET + if has_icon { 28.0 } else { 0.0 },
            shortcut_width,
            label_end_padding: if has_bar { 20.0 } else { Self::INSET },
        }
    }

    fn label_right_pad(&self, row: &super::menu::Entry) -> f32 {
        if row.has_trailing_icon_slot() {
            Self::TRAILING_ICON_LEFT_FROM_END + 6.0
        } else if !row.trailing.is_empty() {
            self.shortcut_width + Self::INSET + 36.0
        } else {
            self.label_end_padding
        }
    }
}

pub struct Renderer {
    frame_cache: std::cell::RefCell<canvas::FrameCache>,
    monitor: Option<super::monitor::Drawing>,
    family: String,
    font_revision: u64,
    language: &'static str,
    #[cfg(test)]
    offscreen_device: Option<windows::canvas::GpuDevice>,
    labels: windows::canvas::TextFormat,
    title: windows::canvas::TextFormat,
    regular_label: windows::canvas::TextFormat,
    menu_bold: windows::canvas::TextFormat,
    title_layout: Option<TitleLayout>,
    ink: ink::Ink,
    text_scene: Option<text_layer::Scene>,
    #[cfg(test)]
    layer_only_frames: usize,
    pub(super) marquee: Option<luciddesk_core::RectDip>,
    details: windows::canvas::TextFormat,
    tab_title: windows::canvas::TextFormat,
    tab_title_active: windows::canvas::TextFormat,
    column_label_widths: [f32; 4],
    sort_icons: windows::canvas::TextFormat,
    menu_chevron: windows::canvas::TextFormat,
    menu_shortcut: windows::canvas::TextFormat,
    menu_icons: windows::canvas::TextFormat,
    action_bar_icons: windows::canvas::TextFormat,
    win11_menu_label: windows::canvas::TextFormat,
    win11_menu_shortcut: windows::canvas::TextFormat,
    win11_action_label: windows::canvas::TextFormat,
    icons: windows::canvas::TextFormat,
    folder_title_emoji: std::cell::OnceCell<Option<windows::canvas::TextFormat>>,
    empty_icon: windows::canvas::TextFormat,
    target: Option<(u32, u32, Option<canvas::Offscreen>, ID2D1DeviceContext)>,
    brushes: std::cell::RefCell<canvas::Brushes<13>>,
    images: HashMap<usize, ImageBitmap>,
    viewport: Option<(ViewportKey, super::layout::Grid, f32)>,
    visible_items: Vec<(usize, f32, f32)>,
    live_images: HashSet<usize>,
    buffered_images: Vec<usize>,
    size_labels: HashMap<u64, String>,
    #[cfg(test)]
    image_uploads: usize,
    buttons: Highlights<usize>,
    columns: Highlights<usize>,
    tabs: Highlights<luciddesk_core::PanelId>,
    tab_slide: tabview::IndicatorSlide,
    tab_page: tabview::PageEnter,
    scroll_motion: tabview::ScrollMotion,
    items: Highlights<luciddesk_core::ShellIdentity>,
    pub(super) item_menu_active: bool,
}

impl Renderer {
    pub(super) fn sync_ink(&mut self, surface: &super::composition::Surface) -> bool {
        self.ink.sync(surface.ink_sample())
    }

    pub(super) fn ink_redraw(&self) -> Redraw {
        self.ink.pending
    }

    pub(super) fn ink_delay(&self, now: std::time::Instant) -> std::time::Duration {
        self.ink.delay(now)
    }

    pub(super) fn ink_queue_busy(&mut self) {
        self.ink.queue_busy(std::time::Instant::now());
    }

    pub(super) fn release_device_resources(&mut self) {
        self.ink = ink::Ink::default();
        self.text_scene = None;
        self.images.clear();
        self.viewport = None;
        self.target = None;
        *self.brushes.get_mut() = Default::default();
        *self.frame_cache.get_mut() = Default::default();
        self.monitor = None;
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn menu_width(&self, rows: &[super::menu::Entry]) -> f32 {
        self.menu_width_with_bar(rows, None)
    }

    pub(super) fn shared_shortcut_width(&self, rows: &[super::menu::Entry]) -> f32 {
        let max = rows
            .iter()
            .filter(|row| {
                row.id != 0
                    && !row.trailing.is_empty()
                    && !row.has_trailing_icon_slot()
            })
            .fold(0.0_f32, |width, row| {
                let measured = windows::canvas::TextLayout::new(
                    row.trailing.as_ref(),
                    &self.win11_menu_shortcut,
                    512.0,
                    64.0,
                )
                .map(|layout| layout.metrics().width_including_trailing_whitespace)
                .unwrap_or_else(|_| row.trailing_width());
                width.max(measured)
            });
        max.ceil()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn menu_width_with_bar(
        &self,
        rows: &[super::menu::Entry],
        action_bar: Option<&super::menu::ActionBar>,
    ) -> f32 {
        let has_action_bar = action_bar.is_some_and(|bar| !bar.buttons.is_empty());
        self.menu_width_styled(rows, action_bar, has_action_bar)
    }

    pub(super) fn menu_width_styled(
        &self,
        rows: &[super::menu::Entry],
        action_bar: Option<&super::menu::ActionBar>,
        win11_style: bool,
    ) -> f32 {
        let has_leading_icon = super::menu::has_leading_column(rows);
        let has_action_bar = action_bar.is_some_and(|bar| !bar.buttons.is_empty());
        let bar_min = action_bar
            .map(super::menu::action_bar_min_width)
            .unwrap_or(0.0);
        if win11_style || has_action_bar {
            let min_width = if has_action_bar {
                216.0_f32.max(bar_min)
            } else {
                // Keep the compact Shell cascade footprint (142 px at 150%).
                // Longer labels, icons and trailing columns still determine the width.
                94.5_f32
            };
            let columns = Win11Columns::new(
                has_leading_icon, self.shared_shortcut_width(rows), has_action_bar,
            );
            return rows
                .iter()
                .filter(|row| row.id != 0)
                .fold(min_width, |width, row| {
                    let measured = windows::canvas::TextLayout::new(
                        &row.label,
                        &self.win11_menu_label,
                        4096.0,
                        64.0,
                    )
                    .map(|layout| layout.metrics().width_including_trailing_whitespace)
                    .unwrap_or(166.0);
                    width.max((columns.label_left + measured + columns.label_right_pad(row)).ceil())
                })
                .min(480.0);
        }
        let horizontal_padding = if has_leading_icon { 52.0 } else { 32.0 };
        rows.iter()
            .filter(|row| row.id != 0)
            .fold(216.0_f32.max(bar_min), |width, row| {
                let trailing = row.trailing_width();
                let format = if row.bold {
                    &self.menu_bold
                } else {
                    &self.regular_label
                };
                let measured =
                    windows::canvas::TextLayout::new(&row.label, format, 4096.0, 64.0)
                        .map(|layout| layout.metrics().width_including_trailing_whitespace)
                        .unwrap_or(166.0);
                width.max((measured + horizontal_padding + trailing).ceil())
            })
            .min(480.0)
    }

    #[cfg(test)]
    pub fn flyout(
        &mut self,
        width: u32,
        height: u32,
        scale: f32,
        rows: &[super::menu::Entry],
        selected: Option<usize>,
        native: bool,
        dark: bool,
    ) -> Result<Vec<u8>> {
        self.flyout_with_bar(width, height, scale, rows, selected, None, None, native, dark)
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub fn flyout_with_bar(
        &mut self,
        width: u32,
        height: u32,
        scale: f32,
        rows: &[super::menu::Entry],
        selected: Option<usize>,
        action_bar: Option<&super::menu::ActionBar>,
        selected_action: Option<usize>,
        native: bool,
        dark: bool,
    ) -> Result<Vec<u8>> {
        self.prepare(width, height, scale)?;
        let (_, _, bitmap, target) = self.target.as_ref().unwrap();
        let highlights: Vec<_> = (0..rows.len())
            .map(|i| if selected == Some(i) { 1.0 } else { 0.0 })
            .collect();
        let action_highlights: Vec<_> = action_bar
            .map(|bar| {
                (0..bar.buttons.len())
                    .map(|i| if selected_action == Some(i) { 1.0 } else { 0.0 })
                    .collect()
            })
            .unwrap_or_default();
        self.paint_flyout_with_bar(
            target,
            width,
            height,
            scale,
            rows,
            &highlights,
            action_bar,
            &action_highlights,
            native,
            dark,
            false,
            &mut FlyoutShadow::default(),
        )?;
        bitmap.as_ref().unwrap().pixels()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    #[allow(clippy::too_many_arguments)]
    pub fn paint_flyout(
        &self,
        target: &ID2D1DeviceContext,
        width: u32,
        height: u32,
        scale: f32,
        rows: &[super::menu::Entry],
        highlights: &[f32],
        native: bool,
        dark: bool,
        composition_clip: bool,
        shadow: &mut FlyoutShadow,
    ) -> Result<()> {
        self.paint_flyout_with_bar(
            target,
            width,
            height,
            scale,
            rows,
            highlights,
            None,
            &[],
            native,
            dark,
            composition_clip,
            shadow,
        )
    }

    #[cfg_attr(not(test), allow(dead_code))]
    #[allow(clippy::too_many_arguments)]
    pub fn paint_flyout_with_bar(
        &self,
        target: &ID2D1DeviceContext,
        width: u32,
        height: u32,
        scale: f32,
        rows: &[super::menu::Entry],
        highlights: &[f32],
        action_bar: Option<&super::menu::ActionBar>,
        action_highlights: &[f32],
        native: bool,
        dark: bool,
        composition_clip: bool,
        shadow: &mut FlyoutShadow,
    ) -> Result<()> {
        let is_win11 = action_bar.is_some_and(|bar| !bar.buttons.is_empty());
        self.paint_flyout_styled(
            target,
            width,
            height,
            scale,
            rows,
            highlights,
            action_bar,
            action_highlights,
            super::menu::RowMetrics::new(action_bar, is_win11, scale),
            native,
            dark,
            composition_clip,
            shadow,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint_flyout_styled(
        &self,
        target: &ID2D1DeviceContext,
        width: u32,
        height: u32,
        scale: f32,
        rows: &[super::menu::Entry],
        highlights: &[f32],
        action_bar: Option<&super::menu::ActionBar>,
        action_highlights: &[f32],
        metrics: super::menu::RowMetrics,
        native: bool,
        dark: bool,
        composition_clip: bool,
        shadow: &mut FlyoutShadow,
    ) -> Result<()> {
        let active_bar = action_bar.filter(|bar| !bar.buttons.is_empty());
        let is_win11 = metrics.win11;
        canvas::draw_cached(target, scale, &self.frame_cache, |target| {
            use luciddesk_window::control_style::{Palette, panel_border_gradient};
            let rgba = |[r, g, b, a]: [f32; 4]| ColorF::new(r, g, b, a);
            let px = 1.0 / scale;
            let snap = |v: f32| (v * scale).round() / scale;
            let palette = Palette::for_theme(dark);
            let text = canvas_result(target.cached_solid_brush(rgba(Palette::rgba(palette.ink, 1.0))))?;
            let muted = if is_win11 {
                canvas_result(target.cached_solid_brush(rgba(Palette::rgba(
                    palette.ink,
                    if dark { 0.82 } else { 0.70 },
                ))))?
            } else {
                canvas_result(target.cached_solid_brush(rgba(Palette::rgba(palette.muted, 1.0))))?
            };
            let disabled =
                canvas_result(target.cached_solid_brush(rgba(Palette::rgba(palette.disabled, 1.0))))?;
            let hairline = if is_win11 { scale.round().max(1.0) * px } else { px };
            let divider_rgba = if is_win11 && dark { palette.neutral(0.08) } else { palette.divider() };
            let divider = canvas_result(target.cached_solid_brush(rgba(divider_rgba)))?;
            let hover_color = |progress: f32| {
                if is_win11 && dark {
                    palette.neutral(0.06 * progress.clamp(0.0, 1.0))
                } else {
                    palette.flyout_hover(progress)
                }
            };
            target.clear(ColorF::new(0.0, 0.0, 0.0, 0.0));
            let width = width as f32 / scale;
            let height_dip = height as f32 / scale;
            let outer = RoundedRect {
                rect: Rect::from_xywh(0.0, 0.0, width, height_dip),
                radius_x: super::menu::CORNER_RADIUS,
                radius_y: super::menu::CORNER_RADIUS,
            };
            // The composition surface owns the entire material, including its strength.
            if !native {
                let background =
                    canvas_result(target.cached_solid_brush(rgba(Palette::rgba(palette.flyout, 1.0))))?;
                if is_win11 {
                    // Match the inset of the composited material in the solid fallback.
                    let inset = super::menu::WIN11_BORDER_WIDTH;
                    let inner = RoundedRect {
                        rect: Rect::from_xywh(inset, inset, width - 2.0 * inset, height_dip - 2.0 * inset),
                        radius_x: outer.radius_x - inset,
                        radius_y: outer.radius_y - inset,
                    };
                    target.fill_rounded_rect(&inner, &*background);
                } else if composition_clip {
                    target.fill_rect(&outer.rect, &*background);
                } else {
                    target.fill_rounded_rect(&outer, &*background);
                }
            }
            let (border_grad, border_width) = if is_win11 {
                // One translucent outer rim for every level. Preserve fractional
                // coverage at non-integer display scales, independently of dividers.
                let color = [0.0, 0.0, 0.0, if dark { 0.20 } else { 0.14 }];
                let gradient = luciddesk_window::control_style::ElevationGradient {
                    top: color, mid: color, bottom: color, stop: 0.5,
                };
                (gradient, super::menu::WIN11_BORDER_WIDTH)
            } else {
                (panel_border_gradient(dark, 1.0), hairline)
            };
            if composition_clip {
                target.draw_clipped_elevation_border(&outer, border_grad, border_width);
            } else {
                target.draw_elevation_border(&outer, border_grad, true, border_width);
            }
            if let Some(bar) = active_bar {
                for (index, button) in bar.buttons.iter().enumerate() {
                    let progress = action_highlights.get(index).copied().unwrap_or(0.0);
                    if button.enabled && progress > 0.0 {
                        let rect = super::menu::action_button_rect(bar, index, width, metrics.menu_height(rows, active_bar));
                        let hover = canvas_result(
                            target.cached_solid_brush(rgba(hover_color(progress))),
                        )?;
                        target.fill_rounded_rect(
                            &RoundedRect {
                                rect: Rect::from_xywh(
                                    rect.x + 2.0,
                                    rect.y,
                                    (rect.width - 4.0).max(0.0),
                                    rect.height,
                                ),
                                radius_x: 5.0,
                                radius_y: 5.0,
                            },
                            &*hover,
                        );
                    }
                }
                // Subtle vertical dividers between adjacent Win11 action bar buttons
                // (hidden adjacent to a hovered/focused enabled button, matching Win11 24H2+).
                let menu_height = metrics.menu_height(rows, active_bar);
                let bar_top = super::menu::action_bar_top(menu_height, bar);
                let vdiv_h = 36.0_f32;
                let vdiv_y = snap(bar_top + (super::menu::ACTION_BAR_HEIGHT - vdiv_h) * 0.5);
                for index in 0..bar.buttons.len().saturating_sub(1) {
                    let left_hot = bar.buttons[index].enabled
                        && action_highlights.get(index).copied().unwrap_or(0.0) > 0.05;
                    let right_hot = bar.buttons[index + 1].enabled
                        && action_highlights.get(index + 1).copied().unwrap_or(0.0) > 0.05;
                    if !left_hot && !right_hot {
                        let sep_x = snap(super::menu::action_bar_separator_x(bar, index, width) - hairline * 0.5);
                        target.fill_rect(&Rect::from_xywh(sep_x, vdiv_y, hairline, vdiv_h), &*divider);
                    }
                }
                // Full-width horizontal divider separating the action bar from the menu list.
                let div_y = snap(super::menu::action_bar_divider_y(menu_height, bar) - hairline * 0.5);
                target.fill_rect(
                    &Rect::from_xywh(1.0, div_y, (width - 2.0).max(0.0), hairline),
                    &*divider,
                );
            }
            let divider_inset = if is_win11 { 5.0 } else { 8.0 };
            let divider_offset = if is_win11 {
                (metrics.separator - hairline) * 0.5
            } else {
                3.5
            };
            let hover_inset = if is_win11 { super::menu::WIN11_HOVER_INSET } else { 4.0 };
            let row_h = metrics.height;
            let hover_height = if is_win11 { 28.0 } else { row_h - 3.0 };
            let hover_pad = (row_h - hover_height) * 0.5;
            if let Some(buttons) = metrics.scroll_buttons(rows.len()) {
                for ((y, enabled), glyph) in buttons.into_iter().zip(["\u{e70e}", "\u{e70d}"]) {
                    target.clipped_icon(
                        glyph, &self.menu_chevron,
                        &Rect::from_xywh(0.0, y, width, super::menu::SCROLL_HEIGHT),
                        if enabled { &muted } else { &disabled },
                    );
                }
            }
            for index in metrics.visible(rows) {
                let row = &rows[index];
                let top = super::menu::row_top_styled(rows, index, active_bar, metrics);
                if row.id == 0 {
                    target.fill_rect(
                        &Rect::from_xywh(
                            divider_inset,
                            snap(top + divider_offset),
                            (width - divider_inset * 2.0).max(0.0),
                            hairline,
                        ),
                        &*divider,
                    );
                    continue;
                }
                let progress = highlights.get(index).copied().unwrap_or(0.0);
                if progress > 0.0 {
                    let hover = canvas_result(
                        target.cached_solid_brush(rgba(hover_color(progress))),
                    )?;
                    target.fill_rounded_rect(
                        &RoundedRect {
                            rect: Rect::from_xywh(
                                hover_inset,
                                if is_win11 { snap(top + hover_pad) } else { top + hover_pad },
                                (width - 2.0 * hover_inset).max(0.0),
                                hover_height,
                            ),
                            radius_x: 5.0,
                            radius_y: 5.0,
                        },
                        &*hover,
                    );
                }
            }
            let draw_ink = |text: &Brush, muted: &Brush, disabled: &Brush| {
                self.draw_flyout_ink(&target, rows, active_bar, metrics, width, dark, text, muted, disabled);
            };
            // Native Win11 Shell context menus (including submenus) render crisp shadow-free WinUI text.
            if native && !is_win11 {
                shadow.draw(&target, &outer.rect, dark, draw_ink);
            }
            draw_ink(&text, &muted, &disabled);
            self.draw_flyout_bitmaps(&target, rows, active_bar, metrics, width, dark, &text, &disabled);
            target.finish()
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_flyout_bitmaps(
        &self,
        target: &canvas::DrawPass<'_>,
        rows: &[super::menu::Entry],
        action_bar: Option<&super::menu::ActionBar>,
        metrics: super::menu::RowMetrics,
        width: f32,
        dark: bool,
        text: &Brush,
        disabled: &Brush,
    ) {
        const ICON_SIZE: f32 = 16.0;
        let row_h = metrics.height;
        let is_win11 = metrics.win11;
        if let Some(bar) = action_bar {
            for (index, button) in bar.buttons.iter().enumerate() {
                if let Some(svg_name) = button.svg_icon
                    && let Some(bytes) = super::win11_svg::load_svg_bytes(svg_name, dark)
                {
                    let rect = super::menu::action_button_rect(bar, index, width, metrics.menu_height(rows, action_bar));
                    let svg_slot = Rect::from_xywh(
                        rect.x + (rect.width - ICON_SIZE) * 0.5,
                        rect.y + 9.0,
                        ICON_SIZE,
                        ICON_SIZE,
                    );
                    if !target.draw_svg_bytes(
                        &bytes,
                        &svg_slot,
                        if button.enabled { 1.0 } else { 0.4 },
                    ) {
                        let brush = if button.enabled { text } else { disabled };
                        let icon_slot = Rect::from_xywh(rect.x, rect.y + 6.0, rect.width, 20.0);
                        target.clipped_icon(button.icon, &self.action_bar_icons, &icon_slot, brush);
                    }
                }
            }
        }
        let icon_left = if is_win11 {
            Win11Columns::INSET + 0.5
        } else {
            13.0
        };
        for index in metrics.visible(rows) {
            let row = &rows[index];
            if row.id == 0 {
                continue;
            }
            let top = super::menu::row_top_styled(rows, index, action_bar, metrics);
            // Fractional bitmap destinations cause an extra bilinear resample.
            let snap = |dip: f32| if is_win11 { metrics.snap(dip) } else { dip };
            let slot = Rect::from_xywh(
                snap(icon_left),
                snap(top + (row_h - ICON_SIZE) * 0.5),
                snap(ICON_SIZE),
                snap(ICON_SIZE),
            );
            let opacity = if row.enabled { 1.0 } else { 0.4 };
            if let Some(bitmap) = &row.bitmap {
                target.draw_bgra_bitmap(&bitmap.bgra, bitmap.width, bitmap.height, &slot, opacity);
            } else if let Some(svg_name) = row.svg_icon
                && let Some(bytes) = super::win11_svg::load_svg_bytes(svg_name, dark)
                && !target.draw_svg_bytes(&bytes, &slot, opacity)
                && !row.icon.is_empty()
            {
                let primary = if row.enabled { text } else { disabled };
                let glyph_slot = Rect::from_xywh(
                    (icon_left - 1.0).max(12.0),
                    top,
                    18.0,
                    row_h,
                );
                target.clipped_icon(row.icon, &self.menu_icons, &glyph_slot, primary);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_flyout_ink(
        &self,
        target: &canvas::DrawPass<'_>,
        rows: &[super::menu::Entry],
        action_bar: Option<&super::menu::ActionBar>,
        metrics: super::menu::RowMetrics,
        width: f32,
        dark: bool,
        text: &Brush,
        muted: &Brush,
        disabled: &Brush,
    ) {
        let row_h = metrics.height;
        let is_win11 = metrics.win11;
        if let Some(bar) = action_bar {
            for (index, button) in bar.buttons.iter().enumerate() {
                let rect = super::menu::action_button_rect(bar, index, width, metrics.menu_height(rows, action_bar));
                let brush = if button.enabled { text } else { disabled };
                let has_svg = button
                    .svg_icon
                    .and_then(|svg| super::win11_svg::load_svg_bytes(svg, dark))
                    .is_some();
                if !has_svg {
                    let icon_slot = Rect::from_xywh(rect.x, rect.y + 6.0, rect.width, 20.0);
                    target.clipped_icon(button.icon, &self.action_bar_icons, &icon_slot, brush);
                }
                let label_slot = Rect::from_xywh(
                    rect.x + 2.0,
                    rect.y + 30.0,
                    (rect.width - 4.0).max(0.0),
                    18.0,
                );
                target.clipped_cached_text(
                    button.label.as_ref(),
                    &self.win11_action_label,
                    &label_slot,
                    brush,
                );
            }
        }
        let has_leading_icon = super::menu::has_leading_column(rows);
        let columns = is_win11.then(|| Win11Columns::new(
            has_leading_icon, self.shared_shortcut_width(rows), action_bar.is_some(),
        ));
        let icon_left = if is_win11 { metrics.snap(Win11Columns::INSET - 0.5) } else { 12.0 };
        let label_left = columns.as_ref().map_or(
            if has_leading_icon { 36.0 } else { 14.0 },
            |columns| columns.label_left,
        );
        let trailing_icon_x = width - if is_win11 {
            Win11Columns::TRAILING_ICON_LEFT_FROM_END
        } else {
            24.0
        };
        for index in metrics.visible(rows) {
            let row = &rows[index];
            if row.id == 0 { continue; }
            let top = super::menu::row_top_styled(rows, index, action_bar, metrics);
            let primary = if row.enabled { text } else { disabled };
            let secondary = if row.enabled { muted } else { disabled };
            let trailing_width = row.trailing_width();
            let label_right_pad = if let Some(columns) = &columns {
                columns.label_right_pad(row)
            } else if trailing_width > 0.0 {
                trailing_width + 18.0
            } else {
                14.0
            };
            let has_svg = row
                .svg_icon
                .and_then(|svg| super::win11_svg::load_svg_bytes(svg, dark))
                .is_some();
            if has_leading_icon && row.bitmap.is_none() && !has_svg && !row.icon.is_empty() {
                let slot = Rect::from_xywh(icon_left, top, 18.0, row_h);
                if row
                    .icon
                    .chars()
                    .next()
                    .is_some_and(|ch| ('\u{e000}'..='\u{f8ff}').contains(&ch))
                {
                    // The close glyph uses the full em square, all the way to the corners.
                    let format = if row.icon == super::menu::CLOSE_ICON {
                        &self.sort_icons
                    } else {
                        &self.menu_icons
                    };
                    target.clipped_icon(row.icon, format, &slot, primary);
                } else {
                    target.clipped_cached_text(row.icon, &self.regular_label, &slot, primary);
                }
            }
            let label_format = if is_win11 {
                &self.win11_menu_label
            } else if row.bold {
                &self.menu_bold
            } else {
                &self.regular_label
            };
            target.clipped_cached_text(
                row.label.as_ref(),
                label_format,
                &Rect::from_xywh(
                    label_left,
                    top,
                    (width - label_left - label_right_pad).max(0.0),
                    row_h,
                ),
                primary,
            );
            if !row.children.is_empty() {
                target.clipped_icon(
                    "\u{e76c}",
                    if is_win11 { &self.menu_chevron } else { &self.sort_icons },
                    &Rect::from_xywh(trailing_icon_x, top, 14.0, row_h),
                    secondary,
                );
            } else if row.trailing_is_icon() {
                target.clipped_icon(
                    row.trailing.as_ref(),
                    &self.sort_icons,
                    &Rect::from_xywh(trailing_icon_x, top, 14.0, row_h),
                    secondary,
                );
            } else if !row.trailing.is_empty() {
                if let Some(columns) = &columns {
                    target.clipped_cached_text(
                        row.trailing.as_ref(),
                        &self.win11_menu_shortcut,
                        &Rect::from_xywh(
                            metrics.snap(width - columns.shortcut_width - Win11Columns::INSET + 1.0),
                            metrics.snap(top - 0.5),
                            columns.shortcut_width,
                            row_h,
                        ),
                        secondary,
                    );
                } else {
                    target.clipped_cached_text(
                        row.trailing.as_ref(),
                        &self.menu_shortcut,
                        &Rect::from_xywh(
                            width - trailing_width - 12.0,
                            top,
                            trailing_width,
                            row_h,
                        ),
                        secondary,
                    );
                }
            }
        }
    }

    pub fn new() -> Result<Self> {
        use windows::canvas::{FontWeight, ParagraphAlignment, TextAlignment, TextFormat, WordWrapping};
        let (family, size) = assets::font();
        let labels = canvas_result(TextFormat::new(&family, size))?
            .with_alignment(TextAlignment::Center)
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::Wrap);
        canvas::ellipsis(&labels)?;
        let title = canvas_result(TextFormat::with_weight(&family, size + 1.0, FontWeight(600)))?
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&title)?;
        let regular_label = canvas_result(TextFormat::new(&family, size + 1.0))?
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&regular_label)?;
        let menu_bold = canvas_result(TextFormat::with_weight(&family, size + 1.0, FontWeight(600)))?
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&menu_bold)?;
        let details = canvas_result(TextFormat::new(&family, 12.0))?
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&details)?;
        let tab_title = canvas_result(TextFormat::new(&family, 12.0))?
            .with_alignment(TextAlignment::Center)
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&tab_title)?;
        let tab_title_active = canvas_result(TextFormat::with_weight(&family, 12.0, FontWeight(500)))?
            .with_alignment(TextAlignment::Center)
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&tab_title_active)?;
        let mut column_label_widths = [0.0; 4];
        for (index, column) in super::columns::ORDER.into_iter().enumerate() {
            column_label_widths[index] = canvas_result(windows::canvas::TextLayout::new(
                super::columns::label(column),
                &details,
                256.0,
                super::layout::LIST_HEADER,
            ))?
            .metrics()
            .width_including_trailing_whitespace;
        }
        let menu_shortcut = canvas_result(TextFormat::new(&family, 12.0))?
            .with_alignment(TextAlignment::Trailing)
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&menu_shortcut)?;
        // Native Windows 11 WinUI 3 CommandBarFlyout fonts: Segoe UI Variable Text + locale CJK fallback
        // (Microsoft YaHei UI for zh-CN, JhengHei UI for zh-TW, Yu Gothic UI for ja-JP, Malgun Gothic for ko-KR).
        let win11_family = super::fonts::win11_menu_family();
        let win11_menu_label = canvas_result(TextFormat::new(win11_family, 14.0))?
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&win11_menu_label)?;
        let win11_menu_shortcut = canvas_result(TextFormat::new(win11_family, 12.0))?
            .with_alignment(TextAlignment::Leading)
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&win11_menu_shortcut)?;
        let win11_action_label = canvas_result(TextFormat::new(win11_family, 12.0))?
            .with_alignment(TextAlignment::Center)
            .with_paragraph_alignment(ParagraphAlignment::Center)
            .with_word_wrapping(WordWrapping::NoWrap);
        canvas::ellipsis(&win11_action_label)?;
        let icon_family = super::fonts::icon_family();
        let glyph_format = |size| canvas::glyph_format(icon_family, size, TextAlignment::Center);
        Ok(Self {
            buttons: Highlights::default(),
            columns: Highlights::default(),
            tabs: Highlights::default(),
            tab_slide: tabview::IndicatorSlide::default(),
            tab_page: tabview::PageEnter::default(),
            scroll_motion: tabview::ScrollMotion::default(),
            items: Highlights::default(),
            item_menu_active: false,
            monitor: None,
            family: family.clone(),
            font_revision: assets::font_revision(),
            language: crate::i18n::language(),
            #[cfg(test)]
            offscreen_device: None,
            labels,
            title,
            regular_label,
            menu_bold,
            title_layout: None,
            ink: ink::Ink::default(),
            text_scene: None,
            #[cfg(test)]
            layer_only_frames: 0,
            marquee: None,
            details,
            tab_title,
            tab_title_active,
            column_label_widths,
            sort_icons: glyph_format(10.0)?,
            menu_chevron: glyph_format(12.0)?,
            menu_shortcut,
            menu_icons: glyph_format(12.0)?,
            action_bar_icons: glyph_format(16.0)?,
            win11_menu_label,
            win11_menu_shortcut,
            win11_action_label,
            icons: glyph_format(14.0)?,
            folder_title_emoji: std::cell::OnceCell::new(),
            empty_icon: glyph_format(18.0)?,
            target: None,
            frame_cache: Default::default(),
            brushes: Default::default(),
            images: HashMap::new(),
            viewport: None,
            visible_items: Vec::new(),
            live_images: HashSet::new(),
            buffered_images: Vec::new(),
            size_labels: HashMap::new(),
            #[cfg(test)]
            image_uploads: 0,
        })
    }

    #[cfg(test)]
    fn prepare(&mut self, width: u32, height: u32, _scale: f32) -> Result<()> {
        if self
            .target
            .as_ref()
            .is_none_or(|(w, h, bitmap, _)| *w != width || *h != height || bitmap.is_none())
        {
            if self.offscreen_device.is_none() {
                self.offscreen_device = Some(super::native_graphics::gpu_device()?);
            }
            let bitmap =
                canvas::Offscreen::new(self.offscreen_device.as_ref().unwrap(), width, height)?;
            let target = bitmap.target.clone();
            self.target = Some((width, height, Some(bitmap), target));
            self.images.clear();
            self.viewport = None;
        }
        Ok(())
    }

    /// CPU readback is reserved for small flyouts, export and regression tests.
    #[cfg(test)]
    pub fn pixels(
        &mut self,
        width: u32,
        height: u32,
        scale: f32,
        model: &GroupModel,
    ) -> Result<Vec<u8>> {
        self.prepare(width, height, scale)?;
        let scroll = model.scroll as f32;
        let (grid, _, _) = self.sync_viewport(width, height, scale, model, scroll);
        self.draw(width, height, scale, model, grid, false, false, usize::MAX, None, 0.0, scroll, false)?;
        self.target.as_ref().unwrap().2.as_ref().unwrap().pixels()
    }

    #[cfg(test)]
    pub fn paint(
        &mut self, target: &ID2D1DeviceContext, width: u32, height: u32, scale: f32, model: &GroupModel,
    ) -> Result<()> {
        self.paint_to(target, width, height, scale, model, false, false, usize::MAX, None).map(|_| ())
    }

    #[cfg(test)]
    pub(super) fn paint_animated(
        &mut self,
        target: &ID2D1DeviceContext,
        width: u32,
        height: u32,
        scale: f32,
        model: &GroupModel,
        animate: bool,
        composition_clip: bool,
    ) -> Result<bool> {
        self.paint_window(target, width, height, scale, model, animate, composition_clip, None)
            .map(|(next, _)| !matches!(next, Redraw::Idle))
    }

    pub(super) fn paint_window(
        &mut self, target: &ID2D1DeviceContext, width: u32, height: u32, scale: f32,
        model: &GroupModel, animate: bool, composition_clip: bool, dirty: Option<RECT>,
    ) -> Result<(Redraw, Option<RECT>)> {
        self.paint_to(target, width, height, scale, model, animate, composition_clip, IMAGE_UPLOADS_PER_FRAME, dirty)
    }

    fn paint_to(
        &mut self,
        target: &ID2D1DeviceContext,
        width: u32,
        height: u32,
        scale: f32,
        model: &GroupModel,
        animate: bool,
        composition_clip: bool,
        upload_budget: usize,
        dirty: Option<RECT>,
    ) -> Result<(Redraw, Option<RECT>)> {
        if self
            .target
            .as_ref()
            .is_none_or(|(_, _, bitmap, old)| bitmap.is_some() || old != target)
        {
            self.images.clear();
            self.viewport = None;
        }
        self.target = Some((width, height, None, target.clone()));
        let context = scroll_context(model, width, height, scale);
        let animate_scroll = animate && !model.scrollbar.dragging;
        let (scroll_visual, scroll_playing) = self.scroll_motion.sample(
            model.scroll as f32,
            std::time::Instant::now(),
            animate_scroll,
            context,
        );
        let (grid, unchanged, content_dy) =
            self.sync_viewport(width, height, scale, model, scroll_visual);
        // A newer wallpaper sample may have arrived between invalidation and
        // BeginPaint. Expand a partial update, but never narrow a full repaint.
        let dirty = dirty.filter(|_| unchanged && !scroll_playing && content_dy.abs() < 0.01
            && model.monitor.is_none() && !model.collapsed
            && self.marquee.is_none() && model.merge_preview.is_empty())
            .and_then(|r| self.ink.pending.update(r, width as i32, height as i32));
        let next = self.draw(
            width, height, scale, model, grid, animate, composition_clip,
            upload_budget, dirty, content_dy, scroll_visual, scroll_playing,
        )?;
        Ok((next, dirty))
    }

    pub(super) fn frame_scroll(&self) -> Option<f32> {
        self.viewport.as_ref().map(|(_, _, scroll)| *scroll)
    }

    fn sync_viewport(
        &mut self,
        width: u32,
        height: u32,
        scale: f32,
        model: &GroupModel,
        scroll_visual: f32,
    ) -> (super::layout::Grid, bool, f32) {
        let list = model.is_list();
        let key = ViewportKey {
            width,
            height,
            scale,
            scroll: model.scroll,
            scroll_x: model.scroll_x,
            list,
            folder: model.folder.is_some(),
            fixed_grid: model.fixed_grid,
            free_layout: model.free_layout,
            icon_size: model.icon_size,
            grid_scale: model.options.grid_scale,
            icon_display: model.icon_display,
            items: (model.items.as_ptr() as usize, model.items.len(), model.items_revision),
            image_revision: model.image_revision,
            tab: model.active_tab,
            font: (super::fonts::revision(), assets::font_revision(), crate::i18n::default_font()),
        };
        let width_dip = width as f32 / scale;
        let height_dip = height as f32 / scale;
        // Animation changes which cells are visible, but not their layout.
        let grid = match &self.viewport {
            Some((previous, grid, visual)) if *previous == key => {
                if *visual == scroll_visual {
                    return (*grid, true, model.content_shift(*grid, scroll_visual));
                }
                *grid
            }
            _ => model.grid(width_dip, height_dip),
        };
        let content_dy = model.content_shift(grid, scroll_visual);
        self.viewport = Some((key, grid, scroll_visual));
        self.visible_items.clear();
        self.live_images.clear();
        self.buffered_images.clear();
        if height_dip <= HEADER + 1.0 {
            self.images.clear();
            return (grid, false, content_dy);
        }
        // Retain already-uploaded textures one cell beyond the viewport. Do not
        // pre-upload hidden icons; cap the spare cache even for overlapping items
        // in free layouts, while never evicting a currently visible texture.
        const MAX_BUFFERED_IMAGES: usize = 64;
        let visible_top = if list { grid.content_top } else { HEADER };
        // Project this frame back into the target's coordinates. A Home/End
        // jump must never enqueue textures for the entire intervening list.
        let live_top = visible_top - content_dy;
        let live_bottom = height_dip - content_dy;
        let scan_top = live_top - grid.cell_height;
        let scan_bottom = live_bottom + grid.cell_height;
        for index in model.visible_indices(grid, scan_top, scan_bottom) {
            let (x, y) = model.cell(grid, index);
            if y + grid.cell_height * 2.0 <= scan_top
                || y >= scan_bottom
                || x + grid.cell_width <= 6.0 - grid.cell_width
                || x >= width_dip - 6.0 + grid.cell_width
            {
                continue;
            }
            let visible = x + grid.cell_width > 6.0 && x < width_dip - 6.0
                && y + grid.cell_height > live_top && y < live_bottom;
            if visible {
                self.visible_items.push((index, x, y));
            }
            let Some(image) = &model.items[index].image else { continue };
            let key = Arc::as_ptr(image) as usize;
            if visible {
                self.live_images.insert(key);
            } else if self.images.contains_key(&key) {
                self.buffered_images.push(key);
            }
        }
        let mut retained = 0;
        for &key in &self.buffered_images {
            if retained == MAX_BUFFERED_IMAGES { break; }
            if self.live_images.insert(key) { retained += 1; }
        }
        self.images.retain(|key, _| self.live_images.contains(key));
        (grid, false, content_dy)
    }

    fn layout_title(
        &mut self,
        text: &str,
        available: f32,
        scale: f32,
        bold: bool,
    ) -> Result<windows::canvas::TextLayout> {
        if self
            .title_layout
            .as_ref()
            .is_none_or(|cached| cached.text != text || cached.bold != bold)
        {
            let layout = canvas_result(windows::canvas::TextLayout::new(
                text,
                if bold { &self.title } else { &self.regular_label },
                1_000_000.0,
                HEADER,
            ))?;
            self.title_layout = Some(TitleLayout {
                text: text.into(),
                bold,
                natural_width: layout.metrics().width_including_trailing_whitespace,
                width_pixels: 0.0,
                scale,
                layout,
                prepared: None,
            });
        }
        let cached = self.title_layout.as_mut().unwrap();
        // Draw this same layout instead of reshaping with DrawText and a
        // fractional rectangle; leave one physical pixel around a full title.
        let available_pixels = (available * scale).floor().max(1.0);
        let pixels = available_pixels.min((cached.natural_width * scale).ceil() + 1.0);
        // Shrink immediately, but require four spare physical pixels before
        // growing again so size jitter cannot toggle a final glyph and ellipsis.
        // Use uncapped space here so even a fully visible title can recover.
        if cached.width_pixels == 0.0
            || cached.scale != scale
            || pixels < cached.width_pixels
            || available_pixels >= cached.width_pixels + 4.0
        {
            if cached.width_pixels != pixels || cached.scale != scale {
                cached.layout.set_max_size(pixels / scale, HEADER);
                cached.prepared = None;
            }
            cached.width_pixels = pixels;
            cached.scale = scale;
        }
        Ok(cached.layout.clone())
    }

    #[allow(clippy::too_many_lines)]
    fn draw(
        &mut self,
        width: u32,
        height: u32,
        scale: f32,
        model: &GroupModel,
        grid: super::layout::Grid,
        animate: bool,
        composition_clip: bool,
        mut upload_budget: usize,
        dirty: Option<RECT>,
        content_dy: f32,
        scroll_visual: f32,
        scroll_playing: bool,
    ) -> Result<Redraw> {
        if model.monitor.is_some() && self.monitor.is_none() {
            self.monitor = Some(super::monitor::Drawing::new()?);
        }
        if self.font_revision != assets::font_revision()
            || self.family != super::fonts::family()
            || self.language != crate::i18n::language()
        {
            let fresh = Self::new()?;
            self.family = fresh.family;
            self.font_revision = fresh.font_revision;
            self.language = fresh.language;
            self.labels = fresh.labels;
            self.title = fresh.title;
            self.regular_label = fresh.regular_label;
            self.tab_title = fresh.tab_title;
            self.tab_title_active = fresh.tab_title_active;
            self.details = fresh.details;
            self.menu_shortcut = fresh.menu_shortcut;
            self.empty_icon = fresh.empty_icon;
            self.column_label_widths = fresh.column_label_widths;
            self.title_layout = None;
            self.frame_cache.borrow_mut().clear_text();
        }

        let now = std::time::Instant::now();
        let (tab_enter, tab_playing) = self.tab_page.sample(now, animate, model.active_tab, &model.tabs);
        let mut playing = tab_playing || scroll_playing;
        let mut next = Redraw::Idle;
        let clip = dirty.map(|r| Rect {
            left: r.left as f32 / scale, top: r.top as f32 / scale,
            right: r.right as f32 / scale, bottom: r.bottom as f32 / scale,
        });
        let w = width as f32 / scale;
        let draw_header = clip.is_none_or(|r| r.top < model.content_header());
        let intersects = |rect: Rect| clip.is_none_or(|r| {
            rect.left < r.right && rect.right > r.left && rect.top < r.bottom && rect.bottom > r.top
        });
        let single_title = draw_header && model.tabs.len() < 2 && model.merge_preview.is_empty();
        let prepared_title = if single_title && model.title_editing.is_none() {
            let (mut left, mut space) = super::layout::title_area(w);
            if model.folder.is_some() {
                let reserve = super::layout::HEADER_BUTTONS_WIDTH + 4.0;
                space = (space - (reserve - left).max(0.0)).max(1.0);
                left = left.max(reserve);
            }
            let icon_width = if model.folder.is_some() && space >= 42.0 { 22.0 } else { 0.0 };
            let bold = model.monitor.is_some() || super::interface_flags::title_bold(model.folder.is_some()).get();
            let title = self.layout_title(&model.title, (space - icon_width).max(1.0), scale, bold)?;
            let group_left = ((left + (space - title.max_size().0 - icon_width).max(0.0) * 0.5) * scale).floor() / scale;
            let cached = self.title_layout.as_mut().unwrap();
            if cached.prepared.is_none() {
                cached.prepared = Some((
                    std::rc::Rc::new(canvas::ColorLayout::new(&cached.text, &cached.layout, scale)?),
                    canvas::text_ink_center_offset(&cached.layout)?,
                ));
            }
            cached.prepared.as_ref().map(|(layout, offset)| (layout, *offset, group_left, icon_width, title.max_size().0))
        } else {
            None
        };
        {
            let (_, _, _, target) = self.target.as_ref().unwrap();
            let context = target;
            let mut brushes = self.brushes.borrow_mut();
            canvas::draw_cached(target, scale, &self.frame_cache, |mut target| {
                let (w, h) = (width as f32 / scale, height as f32 / scale);
                let transparent = !model.show_background;
                let contrast = super::theme::panel_contrast(
                    model.backdrop,
                    model.dark,
                    model.options.text,
                    model.native_material && !transparent,
                );
                let shadow = model.options.text_shadow.opacity(model.backdrop);
                if let Some(scene) = &mut self.text_scene {
                    scene.begin(clip.is_none(), model.hovered_item);
                } else {
                    self.ink.begin(clip.is_none(), scale, contrast.ink(),
                        model.options.text_shadow == luciddesk_core::TextShadow::Auto, animate.then_some(now));
                }
                target.set_text_shadow(contrast.light_text, shadow);
                let opacity = if transparent {
                    0.0
                } else if model.native_material {
                    if model.options.text_protection {
                        contrast.scrim
                    } else {
                        0.0
                    }
                } else {
                    1.0
                };
                let base = contrast.base();
                let ink = contrast.ink();
                let [
                    background,
                    white,
                    dim,
                    placeholder_fill,
                    placeholder_edge,
                    hidden_text,
                    hidden_placeholder_fill,
                    hidden_placeholder_edge,
                    item_hover,
                    item_selected,
                    item_inactive,
                    item_hot_selected,
                    focus_ring,
                ] = canvas_result(
                    brushes.get(
                        context,
                        &target,
                        [
                            if transparent {
                                Some(ColorF::new(0.0, 0.0, 0.0, 0.0))
                            } else if !model.native_material {
                                super::theme::mica_fallback(model.backdrop, model.dark)
                            } else {
                                None
                            }.unwrap_or_else(|| {
                                if model.monitor.is_some()
                                    && !model.native_material
                                    && matches!(
                                        model.backdrop,
                                        luciddesk_core::Backdrop::Translucent { .. }
                                    )
                                {
                                    if model.dark {
                                        ColorF::new(0.075, 0.082, 0.10, opacity)
                                    } else {
                                        ColorF::new(0.985, 0.987, 0.99, opacity)
                                    }
                                } else {
                                    ColorF::new(base, base, base, opacity)
                                }
                            }),
                            ColorF::new(ink, ink, ink, 1.0),
                            ColorF::new(ink, ink, ink, 0.85),
                            ColorF::new(ink, ink, ink, 0.08),
                            ColorF::new(ink, ink, ink, 0.48),
                            ColorF::new(ink, ink, ink, 0.68),
                            ColorF::new(ink, ink, ink, 0.04),
                            ColorF::new(ink, ink, ink, 0.24),
                            // Adapt item highlight tint to light/dark contrast while keeping
                            // the established neutral dark-mode alpha steps intact.
                            ColorF::new(
                                ink,
                                ink,
                                ink,
                                if contrast.light_text { 26.0 } else { 16.0 } / 255.0,
                            ),
                            ColorF::new(
                                ink,
                                ink,
                                ink,
                                if contrast.light_text { 54.0 } else { 32.0 } / 255.0,
                            ),
                            ColorF::new(
                                ink,
                                ink,
                                ink,
                                if contrast.light_text { 43.0 } else { 22.0 } / 255.0,
                            ),
                            ColorF::new(
                                ink,
                                ink,
                                ink,
                                if contrast.light_text { 61.0 } else { 40.0 } / 255.0,
                            ),
                            ColorF::new(
                                ink,
                                ink,
                                ink,
                                if contrast.light_text { 0.72 } else { 0.65 },
                            ),
                        ],
                    ),
                )?;
                // Clear and redraw every pixel submitted to Present1, including
                // transparent background. Back buffers rotate between frames.
                if let Some(rect) = &clip {
                    target.push_clip(rect);
                }
                target.clear(ColorF::new(0.0, 0.0, 0.0, 0.0));
                let corner_radius =
                    crate::pane::interface_flags::pane_corner_radius(model.options.corner_radius)
                        .min(w * 0.5)
                        .min(h * 0.5);
                let rounded = RoundedRect {
                    rect: Rect::from_xywh(0.0, 0.0, w, h),
                    radius_x: corner_radius,
                    radius_y: corner_radius,
                };
                {
                    let clipped = composition_clip && corner_radius > 0.0;
                    if clipped {
                        target.fill_rect(&rounded.rect, background);
                    } else {
                        target.fill_rounded_rect(&rounded, background);
                    }
                    if model.options.border && !crate::pane::interface_flags::effective_panel_shadow() {
                        // One physical pixel specular rim, fully inside the client bounds at every DPI.
                        let grad = super::theme::panel_border_gradient(
                            contrast.light_text,
                            model.backdrop,
                        );
                        if clipped {
                            target.draw_clipped_elevation_border(&rounded, grad, 1.0 / scale);
                        } else {
                            target.draw_elevation_border(&rounded, grad, true, 1.0 / scale);
                        }
                    }
                    let _content_clip = (!clipped && corner_radius > 0.0)
                        .then(|| target.rounded_clip_layer(&rounded))
                        .flatten();
                    if let Some(editing) = model.title_editing.filter(|_| single_title) {
                        let bounds = model.title_edit_bounds(w, editing.target);
                        paint_input_chrome(
                            &target,
                            bounds,
                            5.0,
                            scale,
                            contrast.light_text,
                            editing.invalid,
                        )?;
                    } else if let Some((layout, offset, group_left, icon_width, title_width)) = prepared_title {
                        if icon_width > 0.0 {
                            let bounds = Rect::from_xywh(group_left, 0.0, 16.0, HEADER);
                            let colored = super::interface_flags::FOLDER_TITLE_ICON_COLOR.get()
                                && self.folder_title_emoji
                                    .get_or_init(|| {
                                        std::panic::catch_unwind(|| {
                                            canvas::windows_text_glyph_format(
                                                "Segoe UI Emoji", 14.0, windows::canvas::TextAlignment::Center,
                                            )
                                        })
                                        .ok()
                                    })
                                    .as_ref()
                                    .is_some_and(|format| {
                                        target.clipped_emoji_icon("📁", format, &bounds, white).is_ok()
                                    });
                            if !colored {
                                target.clipped_icon(super::control_style::FOLDER, &self.icons, &bounds, dim);
                            }
                        }
                        let x = group_left + icon_width;
                        if intersects(Rect::from_xywh(x, 0.0, title_width, HEADER)) {
                            if let Some(scene) = &mut self.text_scene {
                                scene.add(Run {
                                    probe: [x, 0.0, title_width, HEADER],
                                    rect: Rect::from_xywh(x, offset, title_width, HEADER),
                                    alpha: 1.0,
                                    glyphs: Glyphs::Color(layout.clone()),
                                });
                            } else {
                                self.ink.draw(&target, [x, 0.0, title_width, HEADER], 1.0, white,
                                    |brush| target.draw_color_layout(layout, x, offset, brush))?;
                            }
                        }
                        self.ink.restore(&target);
                    }
                    for button in 0..if !draw_header || !model.merge_preview.is_empty() {
                        0
                    } else if model.folder.is_some() {
                        4
                    } else {
                        2
                    } {
                        let top = super::layout::HEADER_INSET;
                        let button_height = HEADER - top * 2.0;
                        if !model.show_header_actions() && button < 2 {
                            continue;
                        }
                        let x = model.header_button_x(w, button);
                        let enabled = model.header_button_enabled(button);
                        let feedback = self.buttons.sample(&button, enabled && model.hovered_button == Some(button),
                            false, enabled && model.pressed_button == Some(button), now, animate && enabled);
                        playing |= feedback.playing;
                        if !intersects(Rect::from_xywh(x, top, super::layout::HEADER_BUTTON_SIZE, button_height + 1.0)) {
                            continue;
                        }
                        // Keep the probe fixed while the pressed glyph moves.
                        let glyph_char = match button {
                            0 if model.reveal < 0.5 => "\u{e76c}",
                            0 => "\u{e70d}",
                            1 => "\u{e712}",
                            2 => "\u{e72b}",
                            _ => "\u{e80f}",
                        };
                        let rect = Rect::from_xywh(x, top, super::layout::HEADER_BUTTON_SIZE, button_height);
                        let run = Run {
                            probe: [x, top, rect.width(), rect.height()],
                            rect,
                            alpha: if !enabled { 0.36 } else { 1.0 - 0.18 * feedback.selected },
                            glyphs: Glyphs::Button {
                                glyph: glyph_char,
                                format: self.icons.clone(),
                                hover: feedback.hover,
                                pressed: feedback.selected,
                            },
                        };
                        if let Some(scene) = &mut self.text_scene {
                            scene.add(run);
                        } else {
                            run.paint(&mut self.ink, &target, ink)?;
                        }
                    }
                    self.ink.restore(&target);
                }
                let tab_style = model.tab_style;
                let palette = tabview::TabListChrome::new(&contrast);
                let visible_tabs = if draw_header && model.merge_preview.is_empty() {
                    super::tabs::strip(model, w)
                } else {
                    Vec::new()
                };
                let preview = super::tabs::merge_strip(model, w);
                let editing_tab = model
                    .title_editing
                    .map(|editing| (editing.target.unwrap_or(model.active_tab), editing.invalid));
                let indicator_target = if tab_style == super::interface_flags::TabStyle::Tab {
                    visible_tabs
                        .iter()
                        .find(|(id, _)| *id == model.active_tab)
                        .map(|(_, bounds)| tabview::indicator_span(*bounds))
                        .or_else(|| {
                            preview
                                .iter()
                                .find(|(_, _, active, _)| *active)
                                .map(|(_, _, _, bounds)| tabview::indicator_span(*bounds))
                        })
                } else {
                    None
                };
                let (indicator, sliding) = self.tab_slide.sample(indicator_target, now, animate);
                playing |= sliding;
                if tab_style == super::interface_flags::TabStyle::Button {
                    let chrome = super::theme::material_chrome(model.backdrop, model.dark);
                    for &(id, bounds) in &visible_tabs {
                        if editing_tab.is_some_and(|(target_id, _)| id == target_id) { continue; }
                        let rect = Rect::from_xywh(bounds.x, bounds.y, bounds.width, bounds.height);
                        let active = id == model.active_tab;
                        let feedback = self.tabs.sample(&id, model.hovered_tab == Some(id), false, active, now, animate);
                        playing |= feedback.playing;
                        let radius = 5.0_f32.min(bounds.width * 0.5);
                        let shape = RoundedRect { rect, radius_x: radius, radius_y: radius };
                        let hover = feedback.hover * (1.0 - feedback.selected);
                        if hover > 0.0 || feedback.selected > 0.0 {
                            let blend = |active: f32, hovered: f32| {
                                let strength = feedback.selected + hover;
                                (active * feedback.selected + hovered * hover) / strength
                            };
                            let fill = canvas_result(target.cached_solid_brush(ColorF::new(
                                blend(chrome.tab_active.r, chrome.tab_hover.r),
                                blend(chrome.tab_active.g, chrome.tab_hover.g),
                                blend(chrome.tab_active.b, chrome.tab_hover.b),
                                chrome.tab_active.a * feedback.selected + chrome.tab_hover.a * hover,
                            )))?;
                            target.fill_rounded_rect(&shape, &*fill);
                        }
                        let text = model
                            .tabs
                            .iter()
                            .find(|(tab, _)| *tab == id)
                            .map_or("", |(_, title)| title.as_str());
                        let padding = 8.0_f32.min(bounds.width * 0.15);
                        let alpha = if active { 1.0 } else { 0.62 + 0.23 * feedback.hover };
                        let color = ColorF::new(ink, ink, ink, alpha);
                        let caption = canvas_result(target.cached_solid_brush(color))?;
                        let probe = [bounds.x, bounds.y, bounds.width, bounds.height];
                        let bounds = Rect::from_xywh(rect.left + padding, rect.top, bounds.width - padding * 2.0, bounds.height);
                        let format = if active { &self.tab_title_active } else { &self.tab_title };
                        if let Some(scene) = &mut self.text_scene {
                            scene.tab(&self.frame_cache, probe, bounds, color.a, text, format)?;
                        } else {
                            self.ink.draw(&target, probe, color.a, &caption,
                                |brush| target.clipped_color_text(text, format, &bounds, brush))?;
                        }
                    }
                    self.ink.restore(&target);
                    for &(id, bounds) in &visible_tabs {
                        if let Some((target_id, invalid)) = editing_tab
                            && id == target_id
                        {
                            paint_input_chrome(&target, bounds, 5.0, scale, contrast.light_text, invalid)?;
                        }
                    }
                    for (text, incoming, active, bounds) in &preview {
                        let stroke = 1.0 / scale;
                        let inset = stroke * 0.5;
                        let snap = |v: f32| (v * scale).round() / scale;
                        let left = snap(bounds.x);
                        let top = snap(bounds.y);
                        let right = snap(bounds.x + bounds.width);
                        let bottom = snap(bounds.y + bounds.height);
                        let rect = Rect::from_xywh(
                            left + inset,
                            top + inset,
                            ((right - left) - stroke).max(1.0),
                            ((bottom - top) - stroke).max(1.0),
                        );
                        let radius = 5.0_f32.min(rect.height() * 0.5);
                        let shape = RoundedRect { rect, radius_x: radius, radius_y: radius };
                        let fill = canvas_result(target.cached_solid_brush(if *incoming {
                            chrome.tab_incoming
                        } else if *active {
                            chrome.tab_active
                        } else {
                            chrome.tab_inactive
                        }))?;
                        target.fill_rounded_rect(&shape, &*fill);
                        if *incoming {
                            let edge = canvas_result(target.cached_solid_brush(
                                ColorF::new(ink, ink, ink, 0.22)))?;
                            target.draw_rounded_rect(&shape, &*edge, stroke);
                        }
                        self.ink.draw(&target, [bounds.x, bounds.y, bounds.width, bounds.height],
                            if *active || *incoming { 1.0 } else { 0.85 }, if *active || *incoming { white } else { dim },
                            |brush| target.clipped_color_text(
                                text,
                                &self.tab_title,
                                &Rect::from_xywh(
                                    bounds.x + 12.0,
                                    bounds.y,
                                    (bounds.width - 24.0).max(1.0),
                                    bounds.height,
                                ),
                                brush,
                            ))?;
                    }
                } else if !visible_tabs.is_empty() {
                    let mut active_hover = 0.0_f32;
                    for &(id, bounds) in &visible_tabs {
                        let active = id == model.active_tab;
                        let feedback = self.tabs.sample(&id, model.hovered_tab == Some(id), false, active, now, animate);
                        playing |= feedback.playing;
                        if active { active_hover = feedback.hover; }
                        if editing_tab.is_some_and(|(target_id, _)| id == target_id) { continue; }
                        let text = model
                            .tabs
                            .iter()
                            .find(|(tab, _)| *tab == id)
                            .map_or("", |(_, title)| title.as_str());
                        let padding = 6.0_f32.min(bounds.width * 0.2);
                        let color = palette.text(feedback.selected.max(feedback.hover));
                        let caption = canvas_result(target.cached_solid_brush(color))?;
                        let probe = [bounds.x, bounds.y, bounds.width, bounds.height];
                        let bounds = Rect::from_xywh(bounds.x + padding, bounds.y, (bounds.width - padding * 2.0).max(1.0), bounds.height);
                        let format = if active { &self.tab_title_active } else { &self.tab_title };
                        if let Some(scene) = &mut self.text_scene {
                            scene.tab(&self.frame_cache, probe, bounds, color.a, text, format)?;
                        } else {
                            self.ink.draw(&target, probe, color.a, &caption,
                                |brush| target.clipped_color_text(text, format, &bounds, brush))?;
                        }
                    }
                    if let Some((left, right)) = indicator {
                        let row = visible_tabs
                            .iter()
                            .find(|(id, _)| *id == model.active_tab)
                            .map(|(_, bounds)| bounds.y + bounds.height)
                            .unwrap_or_default();
                        tabview::paint_indicator(&target, left, row, right, 1.0, palette.indicator(active_hover))?;
                    }
                    self.ink.restore(&target);
                    for &(id, bounds) in &visible_tabs {
                        if let Some((target_id, invalid)) = editing_tab
                            && id == target_id
                        {
                            paint_input_chrome(&target, bounds, 4.0, scale, contrast.light_text, invalid)?;
                        }
                    }
                }
                if tab_style == super::interface_flags::TabStyle::Tab && !preview.is_empty() {
                    for (text, incoming, active, bounds) in &preview {
                        let color = palette.text(if *active || *incoming { 1.0 } else { 0.0 });
                        let caption = canvas_result(target.cached_solid_brush(color))?;
                        let padding = 6.0_f32.min(bounds.width * 0.2);
                        self.ink.draw(&target, [bounds.x, bounds.y, bounds.width, bounds.height],
                            color.a, &caption,
                            |brush| target.clipped_color_text(
                                text,
                                if *active { &self.tab_title_active } else { &self.tab_title },
                                &Rect::from_xywh(
                                    bounds.x + padding,
                                    bounds.y,
                                    (bounds.width - padding * 2.0).max(1.0),
                                    bounds.height,
                                ),
                                brush,
                            ))?;
                        if *incoming {
                            let (left, right) = tabview::indicator_span(*bounds);
                            tabview::paint_indicator(
                                &target, left, bounds.y + bounds.height, right, 0.55, palette.indicator(0.0),
                            )?;
                        }
                    }
                    if let Some((left, right)) = indicator {
                        let row = preview
                            .iter()
                            .find(|(_, _, active, _)| *active)
                            .map(|(_, _, _, bounds)| bounds.y + bounds.height)
                            .unwrap_or_default();
                        tabview::paint_indicator(&target, left, row, right, 1.0, palette.indicator(0.0))?;
                    }
                }
                self.ink.restore(&target);
                if !visible_tabs.is_empty() {
                    let (overflow_left, overflow_right) = super::tabs::overflow(model, w);
                    if overflow_left || overflow_right {
                        let chevron = canvas_result(target.cached_solid_brush(ColorF::new(
                            ink, ink, ink, 0.48,
                        )))?;
                        let top = super::layout::HEADER_INSET;
                        let height = HEADER - top * 2.0;
                        if overflow_left {
                            target.clipped_icon(
                                "\u{e76b}",
                                &self.sort_icons,
                                &Rect::from_xywh(0.0, top, 10.0, height),
                                &*chevron,
                            );
                        }
                        if overflow_right {
                            let right_edge = visible_tabs.last().unwrap().1.x + visible_tabs.last().unwrap().1.width;
                            target.clipped_icon(
                                "\u{e76c}",
                                &self.sort_icons,
                                &Rect::from_xywh((right_edge - 2.0).min(w - 10.0), top, 10.0, height),
                                &*chevron,
                            );
                        }
                    }
                }
                if model.header_divider
                    && !model.collapsed
                    && h > model.content_header() + 1.0
                {
                    let divider = canvas_result(target.cached_solid_brush(
                        super::theme::panel_divider(contrast.light_text, model.backdrop),
                    ))?;
                    let inset = super::layout::HEADER_INSET;
                    let divider_y =
                        ((model.content_header() * scale).round() - 1.0).max(0.0) / scale;
                    target.fill_rect(
                        &Rect::from_xywh(inset, divider_y, (w - inset * 2.0).max(0.0), 1.0 / scale),
                        &*divider,
                    );
                }
                let enter_bounds = Rect::from_xywh(0.0, model.content_header(), w, (h - model.content_header()).max(0.0));
                let enter_clip = tab_enter.map(|_| {
                    target.push_clip(&enter_bounds);
                    ContentClip(&target)
                });
                let enter_fade = tab_enter.and_then(|(_, _, opacity)| target.opacity_layer(&enter_bounds, opacity));
                let enter_shift = tab_enter.and_then(|(dx, dy, _)| target.translated(dx, dy));
                if let Some(options) = model
                    .monitor
                    .as_ref()
                    .filter(|_| h > model.content_header() + 1.0)
                {
                    self.monitor.as_mut().unwrap().paint(
                        &target,
                        options,
                        Rect::from_xywh(
                            6.0,
                            model.content_header() + 6.0,
                            (w - 12.0).max(1.0),
                            (h - model.content_header() - 12.0).max(1.0),
                        ),
                        contrast.light_text,
                        ink,
                    )?;
                } else if h > model.content_header() + 1.0 {
                    let body_clip = Rect::from_xywh(
                        6.0,
                        model.content_header(),
                        w - 12.0,
                        (h - model.horizontal_inset(w) - model.content_header() - 6.0).max(0.0),
                    );
                    target.push_clip(&body_clip);
                    if let Some(scene) = &mut self.text_scene {
                        scene.clip = Some(body_clip);
                    }
                    let list = model.is_list();
                    let list_icon_inset = if model.folder.is_some() {
                        super::layout::FOLDER_LIST_ICON_INSET
                    } else {
                        5.0
                    };
                    let list_scrollbar = list && super::scrollbar::Bar::for_grid(model, grid, w, h).is_some();
                    let size_right_inset = if list_scrollbar { 16.0 } else { 8.0 };
                    let columns = model.list_columns(grid.cell_width);
                    let list_meta = if list && model.folder.is_some() {
                        Some(canvas_result(target.cached_solid_brush(ColorF::new(
                            ink, ink, ink, 0.64,
                        )))?)
                    } else {
                        None
                    };
                    let draw_columns = clip.is_none_or(|r| r.top <= grid.content_top);
                    if list && model.folder.is_some() && draw_columns {
                        let list_divider = canvas_result(target.cached_solid_brush(
                            super::theme::panel_divider(contrast.light_text, model.backdrop),
                        ))?;
                        let mut col_hovers = [0.0_f32; 4];
                        for column in 0..4 {
                            if column > 0 && model.folder_visible_columns & (1 << column) == 0 {
                                continue;
                            }
                            let col_feedback = self.columns.sample(
                                &column,
                                model.hovered_column == Some(column),
                                false,
                                false,
                                now,
                                animate,
                            );
                            playing |= col_feedback.playing;
                            col_hovers[column] = col_feedback.hover;
                        }
                        for column in 1..4 {
                            if model.folder_visible_columns & (1 << column) == 0 {
                                continue;
                            }
                            let prev_col = (0..column)
                                .rfind(|&c| c == 0 || model.folder_visible_columns & (1 << c) != 0)
                                .unwrap_or(0);
                            if col_hovers[prev_col] > 0.25 || col_hovers[column] > 0.25 {
                                continue;
                            }
                            let boundary = ((super::layout::PADDING + columns[column]) * scale).round() / scale;
                            target.fill_rect(
                                &Rect::from_xywh(
                                    boundary,
                                    grid.content_top - super::layout::LIST_HEADER + 7.0,
                                    1.0 / scale,
                                    super::layout::LIST_HEADER - 14.0,
                                ),
                                &*list_divider,
                            );
                        }
                        for (column, field) in super::columns::ORDER.into_iter().enumerate() {
                            if field != FolderColumn::Name && model.folder_visible_columns & (1 << column) == 0 {
                                continue;
                            }
                            let name = super::columns::label(field);
                            let col_hover = col_hovers[column];
                            let top = grid.content_top - super::layout::LIST_HEADER;
                            if col_hover > 0.0 {
                                let col_fill = canvas_result(target.cached_solid_brush(
                                    ColorF::new(ink, ink, ink, 0.06 * col_hover),
                                ))?;
                                let pill_left = if field == FolderColumn::Name {
                                    super::layout::PADDING
                                } else {
                                    super::layout::PADDING + columns[column] + 2.0
                                };
                                let pill_right = super::layout::PADDING + columns[column + 1]
                                    - if field == FolderColumn::Size && list_scrollbar { 4.0 } else { 2.0 };
                                target.fill_rounded_rect(
                                    &RoundedRect {
                                        rect: Rect::from_xywh(
                                            pill_left,
                                            top + 3.0,
                                            (pill_right - pill_left).max(0.0),
                                            super::layout::LIST_HEADER - 6.0,
                                        ),
                                        radius_x: 4.0,
                                        radius_y: 4.0,
                                    },
                                    &*col_fill,
                                );
                            }
                            let inset = if field == FolderColumn::Name { 0.0 } else { 8.0 };
                            let right_inset = if field == FolderColumn::Size { size_right_inset } else { 8.0 };
                            let left = super::layout::PADDING + columns[column] + inset;
                            let available =
                                (columns[column + 1] - columns[column] - inset - right_inset).max(1.0);
                            let sorted =
                                model.folder_sort.0 as usize == column && available >= 30.0;
                            let header_alpha = if sorted {
                                0.90
                            } else {
                                0.60 + 0.26 * col_hover
                            };
                            let probe_width = self.column_label_widths[column].min(available);
                            let probe_left = if field == FolderColumn::Size { left + available - probe_width } else { left };
                            let size_column = field == FolderColumn::Size;
                            let text_width = if sorted { available - 18.0 } else { available };
                            let text_left = if sorted && size_column { left + 18.0 } else { left };
                            let format = if size_column { &self.menu_shortcut } else { &self.details };
                            let header_brush = canvas_result(target.cached_solid_brush(
                                ColorF::new(ink, ink, ink, header_alpha)))?;
                            let bounds = Rect::from_xywh(text_left, top, text_width, super::layout::LIST_HEADER);
                            if let Some(scene) = &mut self.text_scene {
                                let probe = [probe_left, top, probe_width, super::layout::LIST_HEADER];
                                scene.caption(&self.frame_cache, probe, bounds, header_alpha, name, format, false)?;
                            } else {
                                self.ink.draw_clipped(&target, [probe_left, top, probe_width, super::layout::LIST_HEADER], bounds,
                                    header_alpha, &header_brush, |brush| {
                                        target.clipped_cached_text(name, format, &bounds, brush);
                                        Ok(())
                                    })?;
                            }
                            if sorted {
                                let label_width = self.column_label_widths[column].min(text_width);
                                let icon_left = if size_column {
                                    (text_left + text_width - label_width - 18.0).max(left)
                                } else {
                                    left + label_width + 4.0
                                };
                                let run = Run {
                                    probe: [icon_left, top, 14.0, super::layout::LIST_HEADER],
                                    rect: Rect::from_xywh(icon_left, top, 14.0, super::layout::LIST_HEADER),
                                    alpha: header_alpha,
                                    glyphs: Glyphs::Button {
                                        glyph: if model.folder_sort.1 { "\u{e70d}" } else { "\u{e70e}" },
                                        format: self.sort_icons.clone(),
                                        hover: 0.0,
                                        pressed: 0.0,
                                    },
                                };
                                if let Some(scene) = &mut self.text_scene {
                                    scene.add(run);
                                } else {
                                    run.paint(&mut self.ink, &target, ink)?;
                                }
                            }
                        }
                        let inset = super::layout::HEADER_INSET;
                        let list_divider_y =
                            ((grid.content_top * scale).round() - 1.0).max(0.0) / scale;
                        target.fill_rect(
                            &Rect::from_xywh(
                                inset,
                                list_divider_y,
                                (w - inset * 2.0).max(0.0),
                                1.0 / scale,
                            ),
                            &*list_divider,
                        );
                    }
                    if list {
                        if let Some(scene) = &mut self.text_scene {
                            scene.clip = Some(Rect { top: grid.content_top, ..body_clip });
                        }
                        target.push_clip(&Rect::from_xywh(
                            0.0, grid.content_top, w, (h - grid.content_top - 6.0).max(0.0),
                        ));
                    }
                    let animate_items = animate && self.marquee.is_none()
                        && super::shell_menu::animate_item_highlights();
                    for &(index, x, y) in &self.visible_items {
                        let y = y + content_dy;
                        let item = &model.items[index];
                        // Advance every track, even outside the clip, so a fast
                        // pointer cannot leave a stale highlight in another row.
                        let selected = model.selection.contains(&index);
                        let hovered = model.hovered_item == Some(index) && !(selected && self.item_menu_active);
                        let feedback = self.items.sample(&item.identity, hovered, false, selected, now, animate_items);
                        if feedback.playing {
                            next.include(grid, x, y, scale);
                        }
                        if let Some(r) = &clip {
                            // Include adjacent ink, pixel snapping and label shadows.
                            let pad = 3.0 / scale;
                            if x > r.right + pad || x + grid.cell_width < r.left - pad
                                || y > r.bottom + pad || y + grid.cell_height < r.top - pad
                            {
                                continue;
                            }
                        }
                        // A label-only update needs neither image lookup nor an icon draw.
                        let icon_x = if list { x + list_icon_inset } else { x + (grid.cell_width - grid.icon_size) * 0.5 };
                        let icon_y = if list { y + (grid.cell_height - grid.icon_size) * 0.5 } else { y + grid.icon_top() };
                        let draw_icon = intersects(Rect::from_xywh(icon_x - 1.0, icon_y - 1.0,
                            grid.icon_size + 2.0, grid.icon_size + 2.0));
                        let bitmap = if let Some(image) = item.image.as_ref().filter(|_| draw_icon) {
                            let key = Arc::as_ptr(image) as usize;
                            let ratio =
                                grid.icon_size * scale / image.width.max(image.height) as f32;
                            let size = (
                                (image.width as f32 * ratio).round().max(1.0) as u32,
                                (image.height as f32 * ratio).round().max(1.0) as u32,
                            );
                            if self.images.get(&key).is_none_or(|(source, _, old_size)| {
                                source.as_ptr() != Arc::as_ptr(image) || *old_size != size
                            }) {
                                if upload_budget == 0 {
                                    // Schedule another frame even when animations are disabled.
                                    playing = true;
                                } else {
                                    upload_budget -= 1;
                                    let pixels = super::scaled_icons::resample(image, size.0, size.1)?;
                                    let bitmap = canvas_result(target.create_bitmap(
                                        &pixels.data,
                                        pixels.width,
                                        pixels.height,
                                    ))?;
                                    self.images.insert(key, (Arc::downgrade(image), bitmap, size));
                                    #[cfg(test)]
                                    {
                                        self.image_uploads += 1;
                                    }
                                    if luciddesk_diagnostics::enabled(
                                        luciddesk_diagnostics::Level::Trace,
                                    ) && item
                                        .identity
                                        .persistent_key()
                                        .to_ascii_lowercase()
                                        .contains("645ff040-5081-101b-9f08-00aa002f954e")
                                    {
                                        luciddesk_diagnostics::emit!(
                                            luciddesk_diagnostics::Level::Trace,
                                            "pane.render",
                                            "recycle-render-upload hash={:x} size={:?}",
                                            image.data.iter().fold(0u64, |h, b| h
                                                .wrapping_mul(31)
                                                .wrapping_add(u64::from(*b))),
                                            size
                                        );
                                    }
                                }
                            }
                            // An earlier size may be reused until its replacement is ready.
                            self.images.get(&key).map(|(_, bitmap, _)| (bitmap, size))
                        } else {
                            None
                        };
                        let focus_only = model.focused && model.selected == Some(index) && !selected;
                        if feedback.hover > 0.0 || feedback.selected > 0.0 || focus_only {
                            let bounds = model.selection_bounds(grid, index, scale);
                            let inset_y = if list { 1.0 } else { 0.0 };
                            let right_trim = if list && list_scrollbar { 4.0 } else { 0.0 };
                            let rect = Rect::from_xywh(
                                bounds.x,
                                bounds.y + content_dy + inset_y,
                                (bounds.width - right_trim).max(1.0),
                                (bounds.height - inset_y * 2.0).max(1.0),
                            );
                            let radius = (if list { 4.0_f32 } else { 5.0_f32 }).min(rect.height() * 0.5);
                            let shape = RoundedRect { rect, radius_x: radius, radius_y: radius };
                            let hot = if model.focused && !self.item_menu_active { feedback.hover } else { 0.0 };
                            let normal = if model.focused || self.item_menu_active { item_selected } else { item_inactive };
                            target.fill_highlight(&shape, item_hover,
                                feedback.hover * (1.0 - feedback.selected));
                            target.fill_highlight(&shape, normal, feedback.selected * (1.0 - hot));
                            target.fill_highlight(&shape, item_hot_selected, feedback.selected * hot);
                            if focus_only {
                                let stroke = 1.0 / scale;
                                let inset = stroke * 0.5;
                                let left = (rect.left * scale).round() / scale;
                                let top = (rect.top * scale).round() / scale;
                                let right = (rect.right * scale).round() / scale;
                                let bottom = (rect.bottom * scale).round() / scale;
                                let stroke_shape = RoundedRect {
                                    rect: Rect::from_xywh(
                                        left + inset,
                                        top + inset,
                                        ((right - left) - stroke).max(0.0),
                                        ((bottom - top) - stroke).max(0.0),
                                    ),
                                    radius_x: (radius - inset).max(0.0),
                                    radius_y: (radius - inset).max(0.0),
                                };
                                target.draw_rounded_rect(&stroke_shape, focus_ring, stroke);
                            }
                        }
                        let hidden = item.details.hidden;
                        let item_text = if hidden { hidden_text } else { white };
                        if let Some((bitmap, size)) = bitmap {
                            let (iw, ih) = (size.0 as f32 / scale, size.1 as f32 / scale);
                            let left = ((if list {
                                x + list_icon_inset
                            } else {
                                x + (grid.cell_width - iw) / 2.0
                            }) * scale)
                                .round()
                                / scale;
                            let top = ((if list {
                                y + (grid.cell_height - ih) / 2.0
                            } else {
                                y + grid.icon_top() + (grid.icon_size - ih) / 2.0
                            }) * scale)
                                .round()
                                / scale;
                            target.draw_bitmap(
                                bitmap,
                                &Rect::from_xywh(left, top, iw, ih),
                                if hidden { 0.5 } else { 1.0 },
                            );
                        } else if draw_icon && !item.details.defer_placeholder {
                            let left = if list {
                                x + list_icon_inset
                            } else {
                                x + (grid.cell_width - grid.icon_size) / 2.0
                            };
                            let top = if list {
                                y + (grid.cell_height - grid.icon_size) / 2.0
                            } else {
                                y + grid.icon_top()
                            };
                            draw_placeholder(
                                &target,
                                Rect::from_xywh(
                                    (left * scale).round() / scale,
                                    (top * scale).round() / scale,
                                    grid.icon_size,
                                    grid.icon_size,
                                ),
                                item.details.folder,
                                if hidden { hidden_placeholder_fill } else { placeholder_fill },
                                if hidden { hidden_placeholder_edge } else { placeholder_edge },
                                scale,
                            );
                        }

                        if list {
                            let size = if model.folder.is_none() || model.folder_visible_columns & super::columns::bit(FolderColumn::Size) == 0
                                || item.details.folder
                            {
                                ""
                            } else if let Some(bytes) = item.details.size {
                                if self.size_labels.len() >= 512 && !self.size_labels.contains_key(&bytes) {
                                    self.size_labels.clear();
                                }
                                self.size_labels.entry(bytes)
                                    .or_insert_with(|| super::folder::size_text(Some(bytes), false))
                                    .as_str()
                            } else {
                                "—"
                            };
                            for (column, field) in super::columns::ORDER.into_iter().enumerate() {
                                if field != FolderColumn::Name && model.folder.is_none() {
                                    continue;
                                }
                                if field != FolderColumn::Name && model.folder_visible_columns & (1 << column) == 0 {
                                    continue;
                                }
                                if field == FolderColumn::Name && model.renaming.as_ref() == Some(&item.identity) {
                                    let edit_bounds = luciddesk_core::RectDip {
                                        x: x + columns[0],
                                        y: y + 2.0,
                                        width: (columns[1] - columns[0] - 8.0).max(24.0),
                                        height: super::layout::LIST_ROW - 4.0,
                                    };
                                    paint_input_chrome(
                                        &target,
                                        edit_bounds,
                                        4.0,
                                        scale,
                                        contrast.light_text,
                                        false,
                                    )?;
                                    continue;
                                }
                                let text = match field {
                                    FolderColumn::Name => item.label.as_str(),
                                    FolderColumn::Type => item.details.kind_text(),
                                    FolderColumn::Modified => item.details.modified.as_str(),
                                    FolderColumn::Size => size,
                                };
                                let inset = if field == FolderColumn::Name { 0.0 } else { 8.0 };
                                let right_inset = if field == FolderColumn::Size { size_right_inset } else { 8.0 };
                                let cell_rect = Rect::from_xywh(
                                    x + columns[column] + inset,
                                    y,
                                    (columns[column + 1] - columns[column] - inset - right_inset)
                                        .max(1.0),
                                    grid.cell_height,
                                );
                                if !intersects(cell_rect) {
                                    continue;
                                }
                                let cell_format = if field == FolderColumn::Size {
                                    &self.menu_shortcut
                                } else {
                                    &self.details
                                };
                                let cell_brush = if hidden || field == FolderColumn::Name {
                                    item_text
                                } else {
                                    list_meta.as_deref().unwrap_or(dim)
                                };
                                let width = cell_rect.width().min(160.0);
                                let left = if field == FolderColumn::Size { cell_rect.right - width } else { cell_rect.left };
                                let alpha = if hidden { 0.68 } else if field == FolderColumn::Name { 1.0 } else { 0.64 };
                                if let Some(scene) = &mut self.text_scene {
                                    scene.caption(&self.frame_cache, [left, y, width, grid.cell_height],
                                        cell_rect, alpha, text, cell_format,
                                        matches!(field, FolderColumn::Modified | FolderColumn::Size))?;
                                } else {
                                    self.ink.draw_clipped(&target, [left, y, width, grid.cell_height], cell_rect, alpha, cell_brush, |brush| {
                                        if matches!(field, FolderColumn::Modified | FolderColumn::Size) {
                                            target.clipped_tabular_text(text, cell_format, &cell_rect, brush);
                                        } else {
                                            target.clipped_cached_text(text, cell_format, &cell_rect, brush);
                                        }
                                        Ok(())
                                    })?;
                                }
                            }
                            continue;
                        }
                        if model.renaming.as_ref() == Some(&item.identity) || model.icon_display.icon_only {
                            continue;
                        }
                        let label = super::label::prepared_layout(
                            &item.label,
                            (grid.cell_width * scale).round() as u32,
                            (96.0 * scale).round() as u32,
                            2,
                            grid.text_scale,
                        )?;
                        let label_x = (x * scale).round() / scale + 2.0;
                        let label_y = ((y + grid.icon_size + crate::pane::layout::LABEL_OFFSET) * scale)
                            .round()
                            / scale;
                        let [left, top, text_w, text_h] = label.text_bounds;
                        let label_rect = Rect::from_xywh(label_x, label_y, label.clip_size.0, label.clip_size.1);
                        if !intersects(label_rect) {
                            continue;
                        }
                        if let Some(scene) = &mut self.text_scene {
                            scene.add(Run {
                                probe: [label_x + left, label_y + top, text_w, text_h],
                                rect: label_rect,
                                alpha: if hidden { 0.68 } else { 1.0 },
                                glyphs: Glyphs::Label(label.layout.clone()),
                            });
                        } else {
                            self.ink.draw_clipped(&target, [label_x + left, label_y + top, text_w, text_h], label_rect,
                                if hidden { 0.68 } else { 1.0 }, item_text, |brush| {
                                    target.clipped_layout_with_size(&label.layout, label_x, label_y, label.clip_size, brush);
                                    Ok(())
                                })?;
                        }
                        continue;
                    }
                    if list {
                        if let Some(scene) = &mut self.text_scene {
                            scene.clip = Some(body_clip);
                        }
                        target.pop_clip();
                    }
                    if model.items.is_empty() {
                        let text = if let Some(status) = &model.folder_status {
                            status.as_str()
                        } else if model.folder.is_some() {
                            if model.loading {
                                crate::i18n::text("ui-loading-folder")
                            } else {
                                crate::i18n::text("ui-this-folder-is-empty")
                            }
                        } else if model.loading {
                            crate::i18n::text("ui-loading-desktop-items")
                        } else {
                            crate::i18n::text("ui-drag-icons-into-this-group")
                        };
                        let empty_top = if list && model.folder.is_some() {
                            grid.content_top
                        } else {
                            model.content_header()
                        };
                        let empty_height = (h - empty_top - 6.0).max(1.0);
                        let probe_width = (w - 40.0).clamp(1.0, 180.0);
                        let center_y = empty_top + empty_height * 0.5;
                        let probe_y = center_y + if empty_height >= 88.0 { 12.0 } else { -14.0 };
                        let muted = canvas_result(target.cached_solid_brush(ColorF::new(ink, ink, ink, 0.58)))?;
                        let bounds = if empty_height >= 88.0 {
                            let badge_fill = canvas_result(target.cached_solid_brush(ColorF::new(
                                ink,
                                ink,
                                ink,
                                if contrast.light_text { 0.06 } else { 0.045 },
                            )))?;
                            let glyph = canvas_result(target.cached_solid_brush(ColorF::new(
                                ink, ink, ink, 0.50,
                            )))?;
                            let badge = Rect::from_xywh(
                                ((w - 40.0) * 0.5).max(8.0),
                                center_y - 34.0,
                                40.0,
                                40.0,
                            );
                            target.fill_rounded_rect(
                                &RoundedRect {
                                    rect: badge,
                                    radius_x: 20.0,
                                    radius_y: 20.0,
                                },
                                &*badge_fill,
                            );
                            target.clipped_icon(
                                if model.folder.is_some() { "\u{e8b7}" } else { "\u{e8f1}" },
                                &self.empty_icon,
                                &badge,
                                &*glyph,
                            );
                            Rect::from_xywh(20.0, center_y + 12.0, (w - 40.0).max(1.0), 28.0)
                        } else {
                            Rect::from_xywh(20.0, empty_top, (w - 40.0).max(1.0), empty_height)
                        };
                        if let Some(scene) = &mut self.text_scene {
                            let probe = [(w - probe_width) * 0.5, probe_y, probe_width, 28.0];
                            scene.caption(&self.frame_cache, probe, bounds, 0.58, text, &self.labels, false)?;
                        } else {
                            self.ink.draw_clipped(&target, [(w - probe_width) * 0.5, probe_y, probe_width, 28.0], bounds,
                                0.58, &muted, |brush| {
                                    target.clipped_text(text, &self.labels, &bounds, brush);
                                    Ok(())
                                })?;
                        }
                    }
                    self.ink.restore(&target);
                    target.pop_clip();
                    for bar in [
                        super::scrollbar::Bar::for_grid_at(model, grid, w, h, scroll_visual),
                        super::scrollbar::Bar::horizontal(model, w, h),
                    ]
                    .into_iter()
                    .flatten()
                    {
                        let expansion = model.scrollbar.expansion.clamp(0.0, 1.0);
                        let center = bar.left + super::scrollbar::Bar::WIDTH / 2.0;
                        if expansion > 0.0 {
                            let track_width = 3.0 + 4.0 * expansion;
                            let track = canvas_result(target.cached_solid_brush(ColorF::new(
                                ink,
                                ink,
                                ink,
                                0.06 * expansion,
                            )))?;
                            target.fill_rounded_rect(
                                &RoundedRect {
                                    rect: {
                                        let (x, y, w, h) = bar.rect(
                                            center - track_width / 2.0,
                                            bar.top,
                                            track_width,
                                            bar.height,
                                        );
                                        Rect::from_xywh(x, y, w, h)
                                    },
                                    radius_x: track_width / 2.0,
                                    radius_y: track_width / 2.0,
                                },
                                &*track,
                            );
                        }
                        let width = 2.5 + 2.5 * expansion;
                        let rest_alpha = if contrast.light_text { 0.28 } else { 0.22 };
                        let hover_alpha = if contrast.light_text { 0.56 } else { 0.46 };
                        let thumb = canvas_result(target.cached_solid_brush(ColorF::new(
                            ink,
                            ink,
                            ink,
                            rest_alpha + (hover_alpha - rest_alpha) * expansion,
                        )))?;
                        target.fill_rounded_rect(
                            &RoundedRect {
                                rect: {
                                    let (x, y, w, h) = bar.rect(
                                        center - width / 2.0,
                                        bar.thumb_top,
                                        width,
                                        bar.thumb_height,
                                    );
                                    Rect::from_xywh(x, y, w, h)
                                },
                                radius_x: width / 2.0,
                                radius_y: width / 2.0,
                            },
                            &*thumb,
                        );
                    }
                }
                drop(enter_shift);
                drop(enter_fade);
                drop(enter_clip);
                if let Some(rect) = self.marquee.filter(|_| !model.collapsed) {
                    use luciddesk_window::control_style::Palette;
                    let palette = Palette::for_theme(contrast.light_text);
                    let [ar, ag, ab] = Palette::unpack_rgb(palette.accent);
                    let stroke = 1.0 / scale;
                    let inset = stroke * 0.5;
                    let snap = |v: f32| (v * scale).round() / scale;
                    let left = snap(rect.x);
                    let top = snap(rect.y);
                    let right = snap(rect.x + rect.width);
                    let bottom = snap(rect.y + rect.height);
                    let mw = (right - left).max(0.0);
                    let mh = (bottom - top).max(0.0);
                    let radius = 3.0_f32.min(mw * 0.5).min(mh * 0.5);
                    let fill = canvas_result(
                        target.cached_solid_brush(ColorF::new(ar, ag, ab, 0.16)),
                    )?;
                    let border = canvas_result(
                        target.cached_solid_brush(ColorF::new(ar, ag, ab, 0.78)),
                    )?;
                    target.fill_rounded_rect(
                        &RoundedRect {
                            rect: Rect::from_xywh(left, top, mw, mh),
                            radius_x: radius,
                            radius_y: radius,
                        },
                        &*fill,
                    );
                    if mw > stroke && mh > stroke {
                        let edge_radius = (radius - inset).max(0.0);
                        target.draw_rounded_rect(
                            &RoundedRect {
                                rect: Rect::from_xywh(
                                    left + inset,
                                    top + inset,
                                    mw - stroke,
                                    mh - stroke,
                                ),
                                radius_x: edge_radius,
                                radius_y: edge_radius,
                            },
                            &*border,
                            stroke,
                        );
                    }
                }
                // The real-desktop regression samples composition content, not
                // Acrylic's changing background tint or a separate child HWND.
                #[cfg(test)]
                if model.title == "Shell visibility regression" {
                    let marker = canvas_result(target.cached_solid_brush(ColorF::new(1.0, 0.0, 1.0, 1.0)))?;
                    target.fill_rect(&Rect::from_xywh(10.0, 45.0, 30.0, 25.0), &*marker);
                }
                target.finish()
            })?;
        }
        if draw_header {
            self.buttons.finish_frame();
            self.tabs.finish_frame();
        }
        if clip.is_none_or(|r| r.top <= grid.content_top) {
            self.columns.finish_frame();
        }
        self.items.finish_frame();
        if self.text_scene.is_none() && self.ink.finish() {
            next.merge_ink(self.ink.pending);
        }
        Ok(if playing { Redraw::Full } else { next })
    }
}

#[cfg(test)]
mod tests;

struct ContentClip<'a, 'b>(&'a canvas::DrawPass<'b>);
impl Drop for ContentClip<'_, '_> {
    fn drop(&mut self) { self.0.pop_clip(); }
}

fn paint_input_chrome(
    target: &canvas::DrawPass<'_>,
    bounds: luciddesk_core::RectDip,
    control_radius: f32,
    scale: f32,
    light_text: bool,
    invalid: bool,
) -> Result<()> {
    use luciddesk_window::control_style::Palette;
    let snap = |v: f32| (v * scale).round() / scale;
    let left = snap(bounds.x);
    let top = snap(bounds.y);
    let right = snap(bounds.x + bounds.width);
    let bottom = snap(bounds.y + bounds.height);
    let rect = Rect::from_xywh(left, top, (right - left).max(0.0), (bottom - top).max(0.0));
    let radius = control_radius
        .min(bounds.width * 0.5)
        .min(bounds.height * 0.5);
    let outer = RoundedRect {
        rect,
        radius_x: radius,
        radius_y: radius,
    };
    let fill = canvas_result(target.cached_solid_brush(if light_text {
        ColorF::new(1.0, 1.0, 1.0, 0.06)
    } else {
        ColorF::new(1.0, 1.0, 1.0, 0.70)
    }))?;
    target.fill_rounded_rect(&outer, &*fill);
    let stroke = 1.0 / scale;
    let inset = stroke * 0.5;
    let edge_radius = (radius - inset).max(0.0);
    let edge_color = if invalid {
        let [r, g, b] = Palette::unpack_rgb(Palette::for_theme(light_text).danger);
        ColorF::new(r, g, b, 0.88)
    } else if light_text {
        ColorF::new(1.0, 1.0, 1.0, 0.10)
    } else {
        ColorF::new(0.0, 0.0, 0.0, 0.10)
    };
    let edge = canvas_result(target.cached_solid_brush(edge_color))?;
    target.draw_rounded_rect(
        &RoundedRect {
            rect: Rect::from_xywh(
                rect.left + inset,
                rect.top + inset,
                (rect.right - rect.left - stroke).max(0.0),
                (rect.bottom - rect.top - stroke).max(0.0),
            ),
            radius_x: edge_radius,
            radius_y: edge_radius,
        },
        &*edge,
        stroke,
    );
    Ok(())
}

#[cfg(test)]
mod bench;

pub(crate) mod debug;
