//! The content swap chain keeps the icons and selection chrome. Only a complete
//! layout replaces the retained glyph list. Wallpaper frames reuse its positions,
//! DirectWrite layouts and clipping rectangles on a separate transparent visual.
use super::{
    Brush, ColorF, Frame, GroupModel, ID2D1DeviceContext, Paint, RECT, Rect, Redraw, Renderer,
    Result, RoundedRect, canvas, canvas_result, ink::Ink,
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
                    target.draw_color_layout(layout, rect.left, rect.top, color);
                    Ok(())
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
        if let Some(scene) = &mut self.scene {
            let layout = canvas_result(self.cache.borrow_mut().text_layout(
                text,
                format,
                (rect.width(), rect.height()),
                tabular,
            ))?;
            scene.add(Run {
                probe,
                rect,
                alpha,
                glyphs: Glyphs::Label(layout),
            });
            return Ok(());
        }
        let target = self.target;
        let temporary;
        let fallback: &Brush = if let Some(brush) = brush {
            brush
        } else {
            let ink = self.contrast.ink();
            temporary =
                canvas_result(target.cached_solid_brush(ColorF::new(ink, ink, ink, alpha)))?;
            &temporary
        };
        self.ink
            .draw_clipped(target, probe, rect, alpha, fallback, |brush| {
                if tabular {
                    target.clipped_tabular_text(text, format, &rect, brush);
                } else {
                    target.clipped_cached_text(text, format, &rect, brush);
                }
                Ok(())
            })
    }
}

pub(super) struct Scene {
    context: ID2D1DeviceContext,
    gpu: RefCell<gpu::State>,
    cache: RefCell<canvas::FrameCache>,
    runs: Vec<(Option<Rect>, Run)>,
    pub clip: Option<Rect>,
    recording: bool,
    hover: Option<usize>,
    scale: f32,
}

impl Scene {
    pub fn new(context: ID2D1DeviceContext, scale: f32) -> Self {
        Self {
            context,
            gpu: RefCell::default(),
            cache: RefCell::default(),
            runs: Vec::new(),
            clip: None,
            recording: true,
            hover: None,
            scale,
        }
    }

    pub fn begin(&mut self, full: bool, hover: Option<usize>) {
        self.hover = hover;
        self.recording = full;
        self.clip = None;
        if full {
            self.runs.clear();
            self.gpu.get_mut().invalidate();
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

    pub fn paint(
        &self,
        ink: &mut Ink,
        model: &GroupModel,
        animate: bool,
        dirty: Option<RECT>,
        next: &mut Redraw,
    ) -> Result<()> {
        let contrast = super::panel_contrast(model);
        let scale = self.scale;
        let clip = dirty.map(|r| super::redraw::dip_rect(r, scale));
        ink.begin(
            clip.is_none(),
            scale,
            contrast.ink(),
            model.options.text_shadow == luciddesk_core::TextShadow::Auto,
            animate.then(Instant::now),
        );
        let opacity = model.options.text_shadow.opacity(model.backdrop);
        if let Some(damage) = dirty
            && model.options.text_shadow != luciddesk_core::TextShadow::Off
            && self.gpu.borrow_mut().paint(self, ink, damage, opacity)
        {
            if ink.finish() {
                next.merge_ink(ink.pending);
            }
            return Ok(());
        }
        canvas::draw_cached(&self.context, scale, &self.cache, |mut target| {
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
            (Some(old), Some(new)) => old.context != *new || old.scale.to_bits() != scale.to_bits(),
            (None, None) => false,
            _ => true,
        };
        if rebuild {
            self.text_scene = context.map(|context| Scene::new(context, scale));
            update = None;
        }
        let only_ink = matches!(previous, Redraw::Idle | Redraw::Ink(_))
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
