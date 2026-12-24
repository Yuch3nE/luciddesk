//! The content swap chain keeps the icons and selection chrome. Only a complete
//! layout replaces the retained glyph list. Wallpaper frames reuse its positions,
//! DirectWrite layouts and clipping rectangles on a separate transparent visual.
use super::{
    ColorF, GroupModel, ID2D1DeviceContext, RECT, Rect, Redraw, Renderer, Result, RoundedRect,
    canvas, canvas_result, ink::Ink,
};
use crate::pane::composition::Surface;
use std::{cell::RefCell, rc::Rc, time::Instant};
use windows::canvas::{TextFormat, TextLayout};

mod gpu;

pub(super) enum Glyphs {
    Color(Rc<canvas::ColorLayout>),
    Label(TextLayout),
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
    pub fn paint(&self, ink: &mut Ink, target: &canvas::DrawPass<'_>, default: f32) -> Result<()> {
        let rect = self.rect;
        let brush = |t, a| canvas_result(target.cached_solid_brush(ColorF::new(t, t, t, a)));
        if let Glyphs::Button {
            glyph,
            format,
            hover,
            pressed,
        } = &self.glyphs
        {
            let tone = ink.tone(target, self.probe);
            let pill =
                (0.035 + 0.024 * tone) * hover * (1. - pressed) + (0.024 + 0.015 * tone) * pressed;
            if pill > 0. {
                let fill = brush(tone, pill)?;
                target.fill_rounded_rect(
                    &RoundedRect {
                        rect,
                        radius_x: 4.,
                        radius_y: 4.,
                    },
                    &*fill,
                );
            }
            let color = brush(tone, self.alpha)?;
            let mut glyph_bounds = rect;
            glyph_bounds.top += 0.5 * pressed;
            glyph_bounds.bottom += 0.5 * pressed;
            target.clipped_icon(glyph, format, &glyph_bounds, &color);
            return Ok(());
        }
        let fallback = brush(default, self.alpha)?;
        ink.draw_clipped(
            target,
            self.probe,
            rect,
            self.alpha,
            &fallback,
            |color| match &self.glyphs {
                Glyphs::Color(layout) => {
                    target.draw_color_layout(layout, rect.left, rect.top, color)
                }
                Glyphs::Label(layout) => {
                    target.clipped_layout_with_size(
                        layout,
                        rect.left,
                        rect.top,
                        (rect.width(), rect.height()),
                        color,
                    );
                    Ok(())
                }
                Glyphs::Button { .. } => unreachable!(),
            },
        )
    }
}

pub(super) struct Scene {
    context: ID2D1DeviceContext,
    gpu: Option<RefCell<gpu::State>>,
    cache: RefCell<canvas::FrameCache>,
    runs: Vec<(Option<Rect>, Run)>,
    pub clip: Option<Rect>,
    recording: bool,
    hover: Option<usize>,
    scale: f32,
}

impl Scene {
    pub fn new(context: ID2D1DeviceContext, scale: f32, cache_shadows: bool) -> Self {
        Self {
            context,
            gpu: (!cache_shadows && super::debug::text_shadow_shader()).then(Default::default),
            cache: RefCell::new(if cache_shadows {
                canvas::FrameCache::text_layer()
            } else {
                canvas::FrameCache::default()
            }),
            runs: Vec::new(),
            clip: None,
            recording: true,
            hover: None,
            scale,
        }
    }

    #[cfg(test)]
    pub(super) fn enable_shader(&mut self) {
        self.gpu = Some(Default::default());
    }

    #[cfg(test)]
    pub(super) fn shader_draws(&self) -> usize {
        self.gpu.as_ref().map_or(0, |gpu| gpu.borrow().draws)
    }

    pub fn begin(&mut self, full: bool, hover: Option<usize>) {
        self.hover = hover;
        self.recording = full;
        self.clip = None;
        if full {
            self.runs.clear();
            if let Some(gpu) = &mut self.gpu {
                gpu.get_mut().invalidate();
            }
        }
    }

    pub fn add(&mut self, run: Run) {
        if self.recording {
            self.runs.push((self.clip, run));
        }
    }

    // Cache the shaped layout rather than remeasuring text as the wallpaper moves.
    pub fn tab(
        &mut self,
        cache: &RefCell<canvas::FrameCache>,
        probe: [f32; 4],
        rect: Rect,
        alpha: f32,
        text: &str,
        format: &TextFormat,
    ) -> Result<()> {
        if !self.recording || text.is_empty() || rect.width() <= 0. || rect.height() <= 0. {
            return Ok(());
        }
        let layout = cache
            .borrow_mut()
            .color_text(text, format, (rect.width(), rect.height()))?;
        self.add(Run {
            probe,
            rect,
            alpha,
            glyphs: Glyphs::Color(layout),
        });
        Ok(())
    }

    pub fn caption(
        &mut self,
        cache: &RefCell<canvas::FrameCache>,
        probe: [f32; 4],
        rect: Rect,
        alpha: f32,
        text: &str,
        format: &TextFormat,
        tabular: bool,
    ) -> Result<()> {
        if !self.recording || text.is_empty() || rect.width() <= 0. || rect.height() <= 0. {
            return Ok(());
        }
        let layout = canvas_result(cache.borrow_mut().text_layout(
            text,
            format,
            (rect.width(), rect.height()),
            tabular,
        ))?;
        self.add(Run {
            probe,
            rect,
            alpha,
            glyphs: Glyphs::Label(layout),
        });
        Ok(())
    }

    pub fn paint(
        &self,
        ink: &mut Ink,
        model: &GroupModel,
        animate: bool,
        dirty: Option<RECT>,
        next: &mut Redraw,
    ) -> Result<()> {
        let contrast = crate::pane::theme::panel_contrast(
            model.backdrop,
            model.dark,
            model.options.text,
            model.native_material && model.show_background,
        );
        let scale = self.scale;
        let clip = dirty.map(|r| Rect {
            left: r.left as f32 / scale,
            top: r.top as f32 / scale,
            right: r.right as f32 / scale,
            bottom: r.bottom as f32 / scale,
        });
        ink.begin(
            clip.is_none(),
            scale,
            contrast.ink(),
            model.options.text_shadow == luciddesk_core::TextShadow::Auto,
            animate.then(Instant::now),
        );
        let opacity = model.options.text_shadow.opacity(model.backdrop);
        if let (Some(gpu), Some(damage)) = (&self.gpu, dirty)
            && model.options.text_shadow != luciddesk_core::TextShadow::Off
            && gpu.borrow_mut().paint(self, ink, damage, opacity)
        {
            if ink.finish() {
                next.merge_ink(ink.pending);
            }
            return Ok(());
        }
        canvas::draw_cached(&self.context, scale, &self.cache, |mut target| {
            // A full layout can be a scroll, resize or one-off redraw. Only
            // allocate shadow textures once local wallpaper animation needs them.
            if dirty.is_none() {
                self.cache.borrow_mut().reuse_shadows_only();
            }
            if let Some(clip) = &clip {
                target.push_clip(clip);
            }
            target.clear(ColorF::new(0., 0., 0., 0.));
            target.set_text_shadow(contrast.light_text, opacity);
            for (outer, run) in &self.runs {
                let r = run.rect;
                if clip.is_some_and(|c| {
                    r.right < c.left
                        || r.left > c.right
                        || r.bottom + 1. < c.top
                        || r.top > c.bottom
                }) {
                    continue;
                }
                if let Some(outer) = outer {
                    target.push_clip(outer);
                }
                run.paint(ink, &target, contrast.ink())?;
                if outer.is_some() {
                    target.pop_clip();
                }
            }
            target.finish()
        })?;
        if ink.finish() {
            next.merge_ink(ink.pending);
        }
        Ok(())
    }
}
impl Renderer {
    /// Only ink-driven WM_PAINTs may skip the content pass. Hover/scroll and
    /// model changes always visit the normal renderer, even with overlapping damage.
    pub(in crate::pane) fn paint_surface(
        &mut self,
        surface: &mut Surface,
        target: &ID2D1DeviceContext,
        width: u32,
        height: u32,
        scale: f32,
        model: &GroupModel,
        animate: bool,
        moving_or_sizing: bool,
        previous: Redraw,
        mut update: Option<RECT>,
    ) -> Result<(Redraw, bool)> {
        let eligible = !moving_or_sizing
            && surface.auto_ink
            && self.ink.has_live_sample()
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
        let rebuild = match (&self.text_scene, &context) {
            (Some(old), Some(new)) => old.context != *new || old.scale != scale,
            (None, None) => false,
            _ => true,
        };
        if rebuild {
            self.text_scene = context
                .map(|context| Scene::new(context, scale, super::debug::text_shadow_cache()));
            update = None;
        }
        let only_ink = matches!(previous, Redraw::Idle | Redraw::Ink(_))
            && self
                .text_scene
                .as_ref()
                .is_some_and(|s| s.hover == model.hovered_item)
            && self
                .target
                .as_ref()
                .is_some_and(|(w, h, _, ctx)| *w == width && *h == height && ctx == target)
            && update.zip(self.ink.pending.region()).is_some_and(|(r, i)| {
                i.left <= r.left && i.top <= r.top && i.right >= r.right && i.bottom >= r.bottom
            });
        let (mut next, dirty) = if only_ink {
            #[cfg(test)]
            {
                self.layer_only_frames += 1;
            }
            (
                Redraw::Idle,
                update.and_then(|r| self.ink.pending.update(r, width as i32, height as i32)),
            )
        } else {
            let (next, dirty) = self.paint_window(
                target,
                width,
                height,
                scale,
                model,
                animate,
                surface.has_composition_clip(),
                update,
            )?;
            if !surface.end_pane_frame(dirty)? {
                return Ok((Redraw::Full, false));
            }
            (next, dirty)
        };
        if let Some(scene) = &self.text_scene
            && (dirty.is_none() || !matches!(self.ink.pending, Redraw::Idle))
        {
            scene.paint(&mut self.ink, model, animate, dirty, &mut next)?;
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
        Ok((next, true))
    }
}
