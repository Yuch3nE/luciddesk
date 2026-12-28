//! Cached Canvas content. Live windows draw directly into the GPU swap chain.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
use windows::canvas::{Brush, ColorF, Rect, RoundedRect, Vector2};

use super::theme::PanelContrast;
use super::{GroupModel, assets, canvas, layout::HEADER};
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

    fn covers_tabs(self, r: RECT) -> bool {
        self.model.tabs.len() >= 2 && Redraw::covers_header(r, self.width.cast_signed(), self.scale)
    }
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
    pub(super) frame_light: Option<bool>,
    protection_sample: Option<super::acrylic::refraction::Sample>,
    protection: super::theme::ProtectionScrim,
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
            frame_light: None,
            protection_sample: None,
            protection: Default::default(),
            marquee: None,
            item_menu_active: false,
            #[cfg(test)]
            offscreen: None,
            #[cfg(test)]
            layer_only_frames: 0,
        })
    }

    pub(super) fn sync_ink(&mut self, surface: &super::composition::Surface) -> bool {
        self.ink.material = surface.ink_material();
        self.ink.host_contrast = surface.host_contrast;
        self.protection_sample = surface.protection_sample();
        self.ink.sync(surface.ink_sample())
    }

    pub(super) fn protection_scrim_changed(&mut self) -> bool {
        self.protection.needs_repaint(self.protection_sample.as_ref())
    }

    pub(super) fn menu_ink(&self, anchor: [f32; 2]) -> super::menu::MenuInk {
        super::menu::MenuInk {
            adaptive: self.ink.menu_ink(anchor),
            protection: self.protection.target(),
        }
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
        self.frame_light = None;
        self.protection_sample = None;
        self.protection = Default::default();
    }

    pub(super) fn frame_scroll(&self) -> Option<f32> {
        self.viewport.frame_scroll()
    }

    /// The temporary pane needs a complete, static frame before it can be shown.
    pub(in crate::pane) fn paint(
        &mut self, target: &ID2D1DeviceContext, width: u32, height: u32, scale: f32, model: &GroupModel,
    ) -> Result<()> {
        let paint = Paint { target, width, height, scale, model, animate: false, composition_clip: false };
        self.paint_to(paint, paint.viewport(), usize::MAX, None).map(|_| ())
    }

    pub(super) fn lift_tab(&mut self, lift: Option<super::tabs::drag::Lift>) {
        self.header.lift = lift;
    }

    fn frame_contrast(&mut self, paint: Paint<'_>, now: Instant) -> (PanelContrast, bool, bool) {
        let model = paint.model;
        let native = model.show_background && model.native_material;
        let material = self.ink.material.unwrap_or(model.backdrop);
        let mut contrast = self.ink.contrast(model, (paint.width as f32 / paint.scale, paint.height as f32 / paint.scale));
        let switched = self.frame_light.replace(contrast.light_text).is_some_and(|old| old != contrast.light_text);
        let old_target = self.protection.target();
        let old_alpha = self.ink.default_min_alpha;
        let playing = self.protection.paint(
            native && (model.options.text_protection || self.ink.host_contrast),
            &mut contrast,
            [0., 0., paint.width as f32 / paint.scale, paint.height as f32 / paint.scale],
            self.protection_sample.as_ref(),
            (paint.animate && native).then_some(now),
        );
        self.ink.default_min_alpha = if native && !self.ink.has_sample() {
            self.protection.min_alpha(&contrast, material, model.dark)
        } else {
            0.
        };
        // A new backing or a panel-wide opacity change can coincide with a
        // partial hover redraw, even if the backing settled without a fade.
        let changed = switched || self.protection.target().to_bits() != old_target.to_bits()
            || self.ink.default_min_alpha.to_bits() != old_alpha.to_bits();
        (contrast, playing, changed)
    }

    fn paint_to(
        &mut self,
        paint: Paint<'_>,
        key: ViewportKey,
        budget: usize,
        dirty: Option<RECT>,
    ) -> Result<(Redraw, Option<RECT>)> {
        let Paint {
            target,
            model,
            animate,
            scale,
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
        let (contrast, scrim_playing, contrast_changed) = self.frame_contrast(paint, now);
        let layout = self.viewport.sync(key, model, now, animate);
        let enter = self
            .tab_page
            .sample(now, animate, model.active_tab, &model.tabs);
        let scrim = contrast.scrim;
        let playing = enter.is_some() || layout.scrolling || scrim_playing;

        // Merge wallpaper damage only if both layers still have the same layout.
        let dirty = dirty
            .filter(|_| {
                layout.unchanged
                    && !playing
                    && !contrast_changed
                    && layout.content_dy.abs() < 0.01
                    && model.monitor.is_none()
                    && !model.collapsed
                    && self.marquee.is_none()
                    && model.merge_preview.is_empty()
            })
            .and_then(|r| paint.damage(self.ink.pending, r));
        let clip = dirty.map(|r| redraw::dip_rect(r, scale));
        let refresh_tabs = dirty.is_some_and(|r| paint.covers_tabs(r));
        let tabs_only = refresh_tabs && dirty.is_some_and(|r| r.bottom == Redraw::header_height(scale));
        let backing_active = scrim > 0.001;
        if let Some(scene) = &mut self.text_scene {
            scene.begin(clip.is_none(), model.hovered_item);
            if refresh_tabs {
                scene.replace_header();
            }
        } else {
            self.ink.set_shadow_scale(super::theme::adaptive_shadow_scale(
                backing_active,
                scrim,
            ));
            self.ink.begin(
                clip.is_none(),
                scale,
                contrast.ink(),
                model.options.text_shadow == luciddesk_core::TextShadow::Auto,
                model.options.adaptive_text,
                (paint.width as f32 / scale, paint.height as f32 / scale),
                animate.then_some(now),
            );
            if refresh_tabs {
                self.ink.refresh_header();
            }
        }
        let material = self.ink.material.unwrap_or(model.backdrop);
        let shadow_opacity = super::theme::panel_shadow_opacity(
            model.options.text_shadow,
            material,
            contrast.light_text,
            backing_active,
            scrim,
        );
        let (playing, mut next) = canvas::draw_cached(target, scale, &self.frame_cache, |pass| {
            pass.set_text_shadow(
                contrast.light_text,
                shadow_opacity,
                model.options.text_shadow_style,
            );
            let brushes = self.brushes.get(
                target,
                pass,
                chrome::palette(model, &contrast, material),
            )?;
            let mut frame = Frame {
                target: pass,
                model,
                material,
                layout,
                scale,
                width: paint.width as f32 / scale,
                height: paint.height as f32 / scale,
                clip,
                cache: &self.frame_cache,
                formats: &self.formats,
                colors: chrome::Colors::new(brushes),
                contrast,
                ink: &mut self.ink,
                scene: self.text_scene.as_mut(),
                animate,
                item_menu_active: self.item_menu_active,
                uploads_left: budget,
                now,
                playing,
                next: Redraw::Idle,
            };
            let _damage = clip.as_ref().map(|rect| pass.clip(rect));
            let mask = frame.background(paint.composition_clip);
            frame.header(&mut self.header, mask)?;
            if let Some(scene) = &mut frame.scene {
                scene.finish_header();
            }
            if !tabs_only {
                frame.content(
                    &mut self.viewport,
                    &mut self.items,
                    self.monitor.as_mut(),
                    enter,
                    self.marquee,
                )?;
            }
            #[cfg(test)]
            super::test_support::draw_visibility_marker(pass, model)?;
            Ok((frame.playing, frame.next))
        })?;
        if self.text_scene.is_none() && self.ink.finish() {
            next.merge_ink(self.ink.pending);
        }
        Ok((if playing { Redraw::Full } else { next }, dirty))
    }
}

impl ink::Ink {
    fn contrast(&mut self, model: &GroupModel, size: (f32, f32)) -> PanelContrast {
        self.prepare(model.options.text_shadow == luciddesk_core::TextShadow::Auto,
            model.options.adaptive_text, size);
        let mut contrast = super::theme::panel_contrast(
            self.material.unwrap_or(model.backdrop), model.dark, model.options.text,
            model.native_material && model.show_background,
        );
        if let Some(light) = self.panel_light() {
            contrast.light_text = light;
        }
        contrast
    }
}

/// Short-lived frame data. No drawing session or borrowed brush escapes `EndDraw`.
struct Frame<'a, 'draw> {
    target: &'a canvas::DrawPass<'draw>,
    model: &'a GroupModel,
    material: luciddesk_core::Backdrop,
    layout: viewport::ViewportFrame,
    width: f32,
    height: f32,
    scale: f32,
    clip: Option<Rect>,
    cache: &'a RefCell<canvas::FrameCache>,
    formats: &'a Formats,
    colors: chrome::Colors<'a>,
    contrast: PanelContrast,
    ink: &'a mut ink::Ink,
    scene: Option<&'a mut text_layer::Scene>,
    now: Instant,
    animate: bool,
    item_menu_active: bool,
    uploads_left: usize,
    playing: bool,
    next: Redraw,
}

impl Frame<'_, '_> {
    fn intersects(&self, rect: Rect) -> bool {
        self.clip.is_none_or(|r| {
            rect.left < r.right && rect.right > r.left && rect.top < r.bottom && rect.bottom > r.top
        })
    }

    fn content(
        &mut self,
        view: &mut Viewport,
        items: &mut items::Items,
        monitor: Option<&mut super::monitor::Drawing>,
        enter: Option<(f32, f32, f32)>,
        marquee: Option<luciddesk_core::RectDip>,
    ) -> Result<()> {
        let top = HEADER;
        let height = self.height - top;
        if height > 1.0 {
            // Reverse drop order restores the transform, opacity layer and clip.
            let (_clip, _fade, _shift);
            if let Some((dx, dy, opacity)) = enter {
                let bounds = Rect::from_xywh(0.0, top, self.width, height);
                _clip = self.target.clip(&bounds);
                _fade = self.target.opacity_layer(&bounds, opacity);
                _shift = self.target.translated(dx, dy);
            }
            if let (Some(options), Some(monitor)) = (&self.model.monitor, monitor) {
                let bounds = Rect::from_xywh(
                    6.0,
                    top + 6.0,
                    (self.width - 12.0).max(1.0),
                    (height - 12.0).max(1.0),
                );
                monitor.paint(
                    self.target,
                    options,
                    bounds,
                    self.contrast.light_text,
                    self.contrast.ink(),
                )?;
            } else {
                self.items(view, items, self.animate && marquee.is_none())?;
            }
        }
        items.finish_frame(
            self.clip
                .is_none_or(|r| r.top <= self.layout.grid.content_top),
        );
        if let Some(rect) = marquee.filter(|_| !self.model.collapsed) {
            self.marquee(rect)?;
        }
        Ok(())
    }

    fn needs_text(&self) -> bool {
        self.scene.as_ref().is_none_or(|scene| scene.recording())
    }
}

#[cfg(test)]
mod tests;
