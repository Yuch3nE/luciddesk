//! Cached Canvas content. Live windows draw directly into the GPU swap chain.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
use windows::canvas::{Brush, ColorF, Rect, RoundedRect, Vector2};

use super::native_graphics::canvas_result;
use super::{GroupModel, assets, canvas, layout::HEADER};
use super::{layout::Grid, theme::PanelContrast};
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::core::Result;
use windows_sys::Win32::Foundation::RECT;

mod chrome;
mod flyout;
mod flyout_shadow;
mod formats;
mod header;
mod icons;
mod ink;
mod items;
mod list;
mod redraw;
mod tabs;
mod tabview;
mod text_layer;
mod viewport;

pub(super) use flyout::{FlyoutFrame, FlyoutLayout, FlyoutRenderer};
pub(super) use flyout_shadow::FlyoutShadow;
use formats::{FontKey, Formats};
pub(super) use redraw::Redraw;
use text_layer::{Caption, Glyphs, Run};
use viewport::{Viewport, ViewportKey};

const IMAGE_UPLOADS_PER_FRAME: usize = 8;

/// Parameters shared by the content swap chain and the retained text layer.
#[derive(Clone, Copy)]
pub(super) struct Paint<'a> {
    pub target: &'a ID2D1DeviceContext,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub model: &'a GroupModel,
    pub animate: bool,
    pub composition_clip: bool,
}

impl Paint<'_> {
    fn damage(self, pending: Redraw, update: RECT) -> Option<RECT> {
        pending.update(
            update,
            self.width.try_into().ok()?,
            self.height.try_into().ok()?,
        )
    }

    fn viewport(self) -> ViewportKey {
        ViewportKey::new(self.width, self.height, self.scale, self.model)
    }
}

/// Geometry and damage agreed on before starting either D2D pass.
struct FrameLayout {
    now: Instant,
    grid: Grid,
    scroll: f32,
    content_dy: f32,
    enter: Option<(f32, f32, f32)>,
    animating: bool,
    dirty: Option<RECT>,
}

pub struct Renderer {
    frame_cache: RefCell<canvas::FrameCache>,
    brushes: canvas::Brushes<{ chrome::BRUSH_COUNT }>,
    formats: Formats,
    header: header::Header,
    items: items::Items,
    viewport: Viewport,
    monitor: Option<super::monitor::Drawing>,
    ink: ink::Ink,
    text_scene: Option<text_layer::Scene>,
    tab_page: tabview::PageEnter,
    pub(super) marquee: Option<luciddesk_core::RectDip>,
    pub(super) item_menu_active: bool,
    #[cfg(test)]
    offscreen: Option<(u32, u32, canvas::Offscreen)>,
    #[cfg(test)]
    layer_only_frames: usize,
}

impl Renderer {
    pub fn new() -> Result<Self> {
        Ok(Self {
            frame_cache: RefCell::default(),
            brushes: canvas::Brushes::default(),
            formats: Formats::new(FontKey::current())?,
            header: header::Header::default(),
            items: items::Items::default(),
            viewport: Viewport::default(),
            monitor: None,
            ink: ink::Ink::default(),
            text_scene: None,
            tab_page: tabview::PageEnter::default(),
            marquee: None,
            item_menu_active: false,
            #[cfg(test)]
            offscreen: None,
            #[cfg(test)]
            layer_only_frames: 0,
        })
    }

    pub(super) fn sync_ink(&mut self, surface: &super::composition::Surface) -> bool {
        self.ink.sync(surface.ink_sample())
    }

    pub(super) fn ink_redraw(&self) -> Redraw {
        self.ink.pending
    }

    pub(super) fn ink_delay(&self, now: Instant) -> Duration {
        self.ink.delay(now)
    }

    pub(super) fn ink_queue_busy(&mut self) {
        self.ink.queue_busy(Instant::now());
    }

    pub(super) fn release_device_resources(&mut self) {
        self.ink = ink::Ink::default();
        self.text_scene = None;
        self.viewport.reset();
        self.brushes = canvas::Brushes::default();
        *self.frame_cache.get_mut() = canvas::FrameCache::default();
        self.monitor = None;
    }

    pub(super) fn frame_scroll(&self) -> Option<f32> {
        self.viewport.frame_scroll()
    }

    fn prepare_frame(
        &mut self,
        paint: Paint<'_>,
        key: ViewportKey,
        dirty: Option<RECT>,
    ) -> Result<FrameLayout> {
        let Paint {
            target,
            model,
            animate,
            ..
        } = paint;
        if !self.frame_cache.get_mut().matches_context(target) {
            self.viewport.reset();
        }
        if self.formats.key != key.font() {
            self.formats = Formats::new(key.font())?;
            self.header.clear_title();
            self.frame_cache.get_mut().clear_text();
        }
        if model.monitor.is_some() && self.monitor.is_none() {
            self.monitor = Some(super::monitor::Drawing::new()?);
        }
        let now = Instant::now();
        let (scroll, scrolling) =
            self.viewport
                .sample_scroll(&key, now, animate && !model.scrollbar.dragging);
        let (grid, unchanged, content_dy) = self.viewport.sync(key, model, scroll);
        let (enter, entering) = self
            .tab_page
            .sample(now, animate, model.active_tab, &model.tabs);
        // Merge any wallpaper damage received after invalidation. A new layout
        // or a moving viewport requires the whole frame, including both layers.
        let dirty = dirty
            .filter(|_| {
                unchanged
                    && !scrolling
                    && !entering
                    && content_dy.abs() < 0.01
                    && model.monitor.is_none()
                    && !model.collapsed
                    && self.marquee.is_none()
                    && model.merge_preview.is_empty()
            })
            .and_then(|r| paint.damage(self.ink.pending, r));
        Ok(FrameLayout {
            now,
            grid,
            scroll,
            content_dy,
            enter,
            animating: entering || scrolling,
            dirty,
        })
    }

    fn paint_to(
        &mut self,
        paint: Paint<'_>,
        key: ViewportKey,
        budget: usize,
        dirty: Option<RECT>,
    ) -> Result<(Redraw, Option<RECT>)> {
        let layout = self.prepare_frame(paint, key, dirty)?;
        let Paint {
            target,
            width,
            height,
            scale,
            model,
            animate,
            composition_clip,
        } = paint;
        let clip = layout.dirty.map(|r| redraw::dip_rect(r, scale));
        let contrast = panel_contrast(model);
        if let Some(scene) = &mut self.text_scene {
            scene.begin(clip.is_none(), model.hovered_item);
        } else {
            self.ink.begin(
                clip.is_none(),
                scale,
                contrast.ink(),
                model.options.text_shadow == luciddesk_core::TextShadow::Auto,
                animate.then_some(layout.now),
            );
        }
        let (playing, mut next) =
            canvas::draw_cached(target, scale, &self.frame_cache, |mut pass| {
                pass.set_text_shadow(
                    contrast.light_text,
                    model.options.text_shadow.opacity(model.backdrop),
                );
                let brushes = canvas_result(self.brushes.get(
                    target,
                    &pass,
                    chrome::palette(model, &contrast),
                ))?;
                let mut frame = Frame {
                    target: &pass,
                    model,
                    grid: layout.grid,
                    scale,
                    width: width as f32 / scale,
                    height: height as f32 / scale,
                    clip,
                    content_dy: layout.content_dy,
                    scroll: layout.scroll,
                    cache: &self.frame_cache,
                    formats: &self.formats,
                    colors: chrome::Colors::new(brushes),
                    contrast,
                    ink: &mut self.ink,
                    scene: self.text_scene.as_mut(),
                    animate,
                    now: layout.now,
                    playing: layout.animating,
                    next: Redraw::Idle,
                };
                let mask = frame.background(composition_clip);
                frame.header(&mut self.header, mask)?;
                {
                    let _transition = frame.transition(layout.enter);
                    if frame.height > model.content_header() + 1.0 {
                        if let (Some(options), Some(monitor)) = (&model.monitor, &mut self.monitor)
                        {
                            monitor.paint(
                                &pass,
                                options,
                                frame.monitor_bounds(),
                                frame.contrast.light_text,
                                frame.contrast.ink(),
                            )?;
                        } else {
                            frame.items(
                                &mut self.viewport,
                                &mut self.items,
                                budget,
                                animate && self.marquee.is_none(),
                                self.item_menu_active,
                            )?;
                        }
                    }
                }
                self.items
                    .finish_frame(clip.is_none_or(|r| r.top <= layout.grid.content_top));
                if let Some(rect) = self.marquee.filter(|_| !model.collapsed) {
                    frame.marquee(rect)?;
                }
                #[cfg(test)]
                super::test_support::draw_visibility_marker(&pass, model)?;
                let result = (frame.playing, frame.next);
                pass.finish()?;
                Ok(result)
            })?;
        if self.text_scene.is_none() && self.ink.finish() {
            next.merge_ink(self.ink.pending);
        }
        Ok((if playing { Redraw::Full } else { next }, layout.dirty))
    }
}

fn panel_contrast(model: &GroupModel) -> PanelContrast {
    super::theme::panel_contrast(
        model.backdrop,
        model.dark,
        model.options.text,
        model.native_material && model.show_background,
    )
}

/// Short-lived frame data. No drawing session or borrowed brush escapes `EndDraw`.
struct Frame<'a, 'draw> {
    target: &'a canvas::DrawPass<'draw>,
    model: &'a GroupModel,
    grid: Grid,
    width: f32,
    height: f32,
    scale: f32,
    clip: Option<Rect>,
    content_dy: f32,
    scroll: f32,
    cache: &'a RefCell<canvas::FrameCache>,
    formats: &'a Formats,
    colors: chrome::Colors<'a>,
    contrast: PanelContrast,
    ink: &'a mut ink::Ink,
    scene: Option<&'a mut text_layer::Scene>,
    now: Instant,
    animate: bool,
    playing: bool,
    next: Redraw,
}

impl<'a, 'draw> Frame<'a, 'draw> {
    fn intersects(&self, rect: Rect) -> bool {
        self.clip.is_none_or(|r| {
            rect.left < r.right && rect.right > r.left && rect.top < r.bottom && rect.bottom > r.top
        })
    }

    fn monitor_bounds(&self) -> Rect {
        let header = self.model.content_header();
        Rect::from_xywh(
            6.0,
            header + 6.0,
            (self.width - 12.0).max(1.0),
            (self.height - header - 12.0).max(1.0),
        )
    }

    fn needs_text(&self) -> bool {
        self.scene.is_none() || self.clip.is_none()
    }

    fn run(&mut self, run: Run) -> Result<()> {
        if let Some(scene) = &mut self.scene {
            scene.add(run);
            Ok(())
        } else {
            run.paint(self.ink, self.target, self.contrast.ink())
        }
    }

    fn transition(&self, enter: Option<(f32, f32, f32)>) -> Option<Transition<'a, 'draw>> {
        let (dx, dy, opacity) = enter?;
        let top = self.model.content_header();
        let bounds = Rect::from_xywh(0.0, top, self.width, (self.height - top).max(0.0));
        self.target.push_clip(&bounds);
        Some(Transition {
            _clip: ContentClip(self.target),
            _fade: self.target.opacity_layer(&bounds, opacity),
            _shift: self.target.translated(dx, dy),
        })
    }
}

// Fields drop in declaration order, reversing the transform, layer and clip.
struct Transition<'a, 'draw> {
    _shift: Option<canvas::TransformGuard<'a>>,
    _fade: Option<canvas::OpacityLayer<'a>>,
    _clip: ContentClip<'a, 'draw>,
}

struct ContentClip<'a, 'b>(&'a canvas::DrawPass<'b>);
impl Drop for ContentClip<'_, '_> {
    fn drop(&mut self) {
        self.0.pop_clip();
    }
}

#[cfg(test)]
mod bench;
#[cfg(test)]
mod tests;
