//! The content swap chain keeps the icons and selection chrome. Tab animations
//! replace only the header glyphs. Wallpaper frames reuse their positions,
//! DirectWrite layouts and clipping rectangles on a separate transparent visual.
use super::{
    Brush, ColorF, Frame, GroupModel, ID2D1DeviceContext, Paint, RECT, Rect, Redraw, Renderer,
    Result, RoundedRect, canvas, ink::Ink,
};
use crate::pane::composition::Surface;
use std::{cell::RefCell, collections::VecDeque, rc::Rc, time::Instant};
use windows::canvas::{TextFormat, TextLayout};

mod gpu;

pub(super) enum Glyphs {
    Color {
        layout: Rc<canvas::ColorLayout>,
        /// Horizontal positions of the transparent and opaque ends, in DIPs.
        fade: Option<(f32, f32)>,
    },
    Label(TextLayout),
    TabIndicator,
    Button {
        glyph: &'static str,
        format: TextFormat,
        hover: f32,
        pressed: f32,
    },
}

pub(super) struct Run {
    pub probe: [f32; 4],
    pub rect: Rect,
    pub alpha: f32,
    pub glyphs: Glyphs,
}

impl Run {
    fn paint(
        &self,
        ink: &mut Ink,
        target: &canvas::DrawPass<'_>,
        fallback: Option<&Brush>,
        mask_pad: f32,
    ) -> Result<()> {
        let rect = self.rect;
        match &self.glyphs {
            Glyphs::TabIndicator => {
                let tone = ink.indicator_tone(self.probe, rect);
                super::tabview::paint_indicator(target, rect, ColorF::new(tone, tone, tone, self.alpha))
            }
            Glyphs::Label(layout) => {
                let clip = Rect { top: rect.top - mask_pad, ..rect };
                ink.draw(target, self.probe, rect, self.alpha, fallback, |color| {
                    target.layout_with_shadow(layout, rect.left, rect.top, &clip, color);
                })
            }
            Glyphs::Color { layout, fade } => {
                let _fade = fade.and_then(|(clear, opaque)| {
                    target.text_edge_fade(layout, rect, clear, opaque)
                });
                ink.draw(target, self.probe, rect, self.alpha, fallback, |color| {
                    target.draw_color_layout(layout, rect.left, rect.top, color, crate::pane::interface_flags::TITLE_EMOJI.get());
                })
            }
            Glyphs::Button {
                glyph,
                format,
                hover,
                pressed,
            } => {
                let tone = ink.tone_for_alpha(target, self.probe, self.alpha);
                let brush = |alpha| {
                    target.cached_solid_brush(ColorF::new(tone, tone, tone, alpha))
                };
                let pill = (0.035 + 0.024 * tone) * hover * (1. - pressed)
                    + (0.024 + 0.015 * tone) * pressed;
                if pill > 0. {
                    let fill = brush(pill)?;
                    target.fill_rounded_rect(&RoundedRect::uniform(rect, 4.), &*fill);
                }
                let mut bounds = rect;
                bounds.top += 0.5 * pressed;
                bounds.bottom += 0.5 * pressed;
                let color = brush(self.alpha)?;
                target.clipped_icon(glyph, format, &bounds, &color);
                Ok(())
            }
        }
    }
}

/// The same measured caption is used for immediate drawing and retained ink.
#[derive(Clone, Copy)]
pub(super) struct Caption<'a> {
    pub text: &'a str,
    pub format: &'a TextFormat,
    pub tabular: bool,
    pub alpha: f32,
    pub brush: Option<&'a Brush>,
}

impl Frame<'_, '_> {
    pub(super) fn run(&mut self, run: Run, fallback: Option<&Brush>) -> Result<()> {
        if let Some(scene) = &mut self.scene {
            scene.add(run);
            Ok(())
        } else {
            run.paint(self.ink, self.target, fallback, 0.)
        }
    }

    pub(super) fn caption(
        &mut self,
        probe: [f32; 4],
        rect: Rect,
        caption: Caption<'_>,
    ) -> Result<()> {
        let Caption {
            text,
            format,
            tabular,
            alpha,
            brush,
        } = caption;
        if !self.needs_text() || text.is_empty() || rect.width() <= 0.0 || rect.height() <= 0.0 {
            return Ok(());
        }
        let size = (rect.width(), rect.height());
        let layout = self
            .cache
            .borrow_mut()
            .text_layout(text, format, size, tabular);
        // Preserve the immediate path's plain DrawText fallback on a layout error.
        if layout.is_err() && self.scene.is_none() {
            let target = self.target;
            return self.ink.draw(target, probe, rect, alpha, brush, |color| {
                target.draw_plain_text(text, format, &rect, color);
            });
        }
        self.run(
            Run {
                probe,
                rect,
                alpha,
                glyphs: Glyphs::Label(layout?),
            },
            brush,
        )
    }
}

pub(super) struct Scene {
    context: ID2D1DeviceContext,
    gpu: RefCell<gpu::State>,
    cache: RefCell<canvas::FrameCache>,
    runs: VecDeque<(Option<Rect>, Run)>,
    header_len: usize,
    pub clip: Option<Rect>,
    recording: Recording,
    hover: Option<usize>,
    scale: f32,
}

enum Recording {
    Full,
    Header { retained: usize },
    Reuse,
}

impl Scene {
    pub fn new(context: ID2D1DeviceContext, scale: f32) -> Self {
        Self {
            context,
            gpu: RefCell::default(),
            cache: RefCell::default(),
            runs: VecDeque::new(),
            header_len: 0,
            clip: None,
            recording: Recording::Full,
            hover: None,
            scale,
        }
    }

    pub fn begin(&mut self, full: bool, hover: Option<usize>) {
        self.hover = hover;
        self.recording = if full { Recording::Full } else { Recording::Reuse };
        self.clip = None;
        if full {
            self.header_len = 0;
            self.runs.clear();
            self.gpu.get_mut().invalidate();
        }
    }

    pub fn replace_header(&mut self) {
        self.runs.drain(..self.header_len);
        self.recording = Recording::Header { retained: self.runs.len() };
        self.gpu.get_mut().invalidate();
    }

    pub fn finish_header(&mut self) {
        match self.recording {
            Recording::Full => self.header_len = self.runs.len(),
            Recording::Header { retained } => {
                // New runs were appended in painter order. Move just that short
                // suffix in front of the unchanged body without copying layouts.
                self.header_len = self.runs.len() - retained;
                self.runs.rotate_right(self.header_len);
                self.recording = Recording::Reuse;
            }
            Recording::Reuse => {}
        }
    }

    pub fn recording(&self) -> bool {
        !matches!(self.recording, Recording::Reuse)
    }

    pub fn add(&mut self, run: Run) {
        if self.recording() {
            self.runs.push_back((self.clip, run));
        }
    }

    // Only an offscreen mask can keep extra ink above a label for its shadow.
    fn draw_runs(
        &self,
        target: &canvas::DrawPass<'_>,
        ink: &mut Ink,
        clip: Option<Rect>,
        mask_pad: impl Fn(usize) -> f32,
    ) -> Result<()> {
        let count = if self.header_len > 0
            && clip.is_some_and(|r| r.bottom <= Redraw::header_height(self.scale) as f32 / self.scale)
        {
            self.header_len
        } else {
            self.runs.len()
        };
        for (i, (outer, run)) in self.runs.iter().take(count).enumerate() {
            let r = run.rect;
            if clip.is_some_and(|c| {
                r.right < c.left || r.left > c.right || r.bottom + 1. < c.top || r.top > c.bottom
            }) {
                continue;
            }
            let _clip = outer.as_ref().map(|r| target.clip(r));
            run.paint(ink, target, None, mask_pad(i))?;
        }
        Ok(())
    }

    pub fn paint(
        &self,
        ink: &mut Ink,
        model: &GroupModel,
        panel_size: (f32, f32),
        animate: bool,
        dirty: Option<RECT>,
        next: &mut Redraw,
    ) -> Result<()> {
        let contrast = ink.contrast(model, panel_size);
        let shadow_scrim = if model.native_material { contrast.scrim } else { 0.0 };
        let scale = self.scale;
        let clip = dirty.map(|r| super::redraw::dip_rect(r, scale));
        ink.set_shadow_scale(crate::pane::theme::adaptive_shadow_scale(
            model.options.text_protection,
            shadow_scrim,
        ));
        ink.begin(
            clip.is_none(),
            scale,
            contrast.ink(),
            model.options.text_shadow == luciddesk_core::TextShadow::Auto,
            model.options.adaptive_text,
            panel_size,
            animate.then(Instant::now),
        );
        let opacity = crate::pane::theme::panel_shadow_opacity(
            model.options.text_shadow,
            ink.material.unwrap_or(model.backdrop),
            contrast.light_text,
            model.options.text_protection,
            shadow_scrim,
        );
        let shadow_style = model.options.text_shadow_style;
        // Moving labels invalidate the cached masks. Rasterize the strip
        // directly instead of rebuilding two full-size masks on every tick.
        let width = (panel_size.0 * scale).round() as i32;
        let tabs = model.tabs.len() >= 2 && dirty.is_some_and(|r| Redraw::covers_header(r, width, scale));
        if tabs {
            ink.refresh_header();
        }
        let drawn = !tabs && model.options.text_shadow != luciddesk_core::TextShadow::Off
            && dirty.is_some_and(|r| {
                self.gpu
                    .borrow_mut()
                    .paint(self, ink, r, contrast.light_text, opacity, shadow_style)
            });
        if !drawn {
            canvas::draw_cached(&self.context, scale, &self.cache, |target| {
                target.set_text_shadow(contrast.light_text, opacity, shadow_style);
                let _damage = clip.as_ref().map(|rect| target.clip(rect));
                target.clear(ColorF::new(0., 0., 0., 0.));
                self.draw_runs(target, ink, clip, |_| 0.)
            })?;
        }
        if ink.finish() {
            next.merge_ink(ink.pending);
        }
        Ok(())
    }
}
impl Renderer {
    /// Only ink-driven `WM_PAINT` messages may skip the content pass. Hover/scroll and
    /// model changes always visit the normal renderer, even with overlapping damage.
    pub(in crate::pane) fn paint_surface(
        &mut self,
        surface: &mut Surface,
        paint: Paint<'_>,
        moving_or_sizing: bool,
        previous: Redraw,
        mut update: Option<RECT>,
    ) -> Result<(Redraw, bool)> {
        let Paint {
            target,
            scale,
            model,
            animate,
            ..
        } = paint;
        let key = paint.viewport();
        let eligible = !moving_or_sizing
            && surface.auto_ink
            && self.ink.has_live_sample()
            && (model.options.adaptive_text == luciddesk_core::AdaptiveText::Local
                || model.options.text_shadow == luciddesk_core::TextShadow::Auto)
            && self.marquee.is_none()
            && model.monitor.is_none()
            && !model.free_layout
            && !model.collapsed
            && model.merge_preview.is_empty()
            && model.renaming.is_none()
            && model.title_editing.is_none()
            && !self
                .tab_page
                .transitioning(model.active_tab, animate && model.tabs.len() > 1);
        let context = surface.text_target(eligible, scale)?;
        let text_first = context.is_some() && surface.text_needs_first_frame();
        let rebuild = match (&self.text_scene, &context) {
            (Some(old), Some(new)) => old.context != *new || old.scale.to_bits() != scale.to_bits(),
            (None, None) => false,
            _ => true,
        };
        if rebuild {
            self.text_scene = context.map(|context| Scene::new(context, scale));
        }
        if rebuild || text_first {
            update = None;
        }
        let only_ink = matches!(previous, Redraw::Idle | Redraw::Ink(_))
            && !update.is_some_and(|r| paint.covers_tabs(r))
            && self
                .text_scene
                .as_ref()
                .is_some_and(|s| s.hover == model.hovered_item)
            && self.frame_cache.get_mut().matches_context(target)
            && update.zip(self.ink.pending.region()).is_some_and(|(r, i)| {
                i.left <= r.left && i.top <= r.top && i.right >= r.right && i.bottom >= r.bottom
            })
            && self.viewport.matches(&key);
        let (mut next, dirty) = if only_ink {
            #[cfg(test)]
            {
                self.layer_only_frames += 1;
            }
            (
                Redraw::Idle,
                update.and_then(|r| paint.damage(self.ink.pending, r)),
            )
        } else {
            let (next, dirty) =
                self.paint_to(paint, key, super::IMAGE_UPLOADS_PER_FRAME, update)?;
            // Keep the last inline glyphs on screen until the overlay has a frame.
            if !text_first && !surface.end_pane_frame(dirty)? {
                return Ok((Redraw::Full, false));
            }
            if self.text_scene.is_none() {
                surface.retire_text()?;
            }
            (next, dirty)
        };
        let refresh_tabs = !only_ink && dirty.is_some_and(|r| paint.covers_tabs(r));
        if let Some(scene) = &self.text_scene
            && (refresh_tabs || dirty.is_none() || !matches!(self.ink.pending, Redraw::Idle))
        {
            scene.paint(
                &mut self.ink,
                model,
                (paint.width as f32 / scale, paint.height as f32 / scale),
                animate,
                dirty,
                &mut next,
            )?;
            if !surface.end_text_frame(only_ink, dirty)? {
                if only_ink
                    && surface.partial_present()
                    && let Some(rect) = dirty
                {
                    // The display still has the previous pixels. Include the entire
                    // failed update even if its last fade just finished.
                    self.ink.pending.include_rect(rect);
                    let mut retry = Redraw::Idle;
                    retry.merge_ink(self.ink.pending);
                    return Ok((retry, false));
                }
                return Ok((Redraw::Full, false));
            }
        }
        if text_first && !surface.end_pane_frame(dirty)? {
            return Ok((Redraw::Full, false));
        }
        Ok((next, true))
    }
}
