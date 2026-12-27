//! Crossfade background brushes without fading the content visual.
use super::{Acrylic, effects, material::Background};
use luciddesk_core::Backdrop;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    UI::Composition::{
        CompositionBatchTypes, CompositionBrush, CompositionMaskBrush, CompositionScopedBatch,
        Compositor, CubicBezierEasingFunction,
    },
    core::{HSTRING, Interface, Result},
};
use windows_numerics::Vector2;

pub(super) const DURATION: TimeSpan = TimeSpan {
    Duration: 2_000_000,
}; // 200 ms
const EASE_X: f32 = 0.58;

pub(super) fn ease_out(compositor: &Compositor) -> Result<CubicBezierEasingFunction> {
    compositor.CreateCubicBezierEasingFunction(
        Vector2 { x: 0.0, y: 0.0 },
        Vector2 { x: EASE_X, y: 1.0 },
    )
}

pub(super) struct Pending {
    subscription: i64,
    batch: CompositionScopedBatch,
    id: u64,
    completed: Arc<AtomicBool>,
    from: Backdrop,
    started: Instant,
    initial: f32,
    duration: TimeSpan,
}

// Invert the x coordinate of the compositor's (0,0)-(0.58,1) easing
// curve only when reversing a running fade. No per-frame CPU polling.
fn reverse_weight(initial: f32, elapsed: f32) -> f32 {
    if elapsed >= 1.0 {
        return 0.0;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..14 {
        let t = (lo + hi) * 0.5;
        if t * t * (3.0 * (1.0 - t) * EASE_X + t) < elapsed {
            lo = t;
        } else {
            hi = t;
        }
    }
    (1.0 - initial) * (1.0 - lo * lo * (3.0 - 2.0 * lo))
}

#[test]
fn reversing_twice_preserves_the_intermediate_mix() {
    // At curve parameter 0.5, x is elapsed time and y is exactly 0.5.
    let halfway = 0.375 * EASE_X + 0.125;
    assert!((reverse_weight(0.0, halfway) - 0.5).abs() < 0.001);
    let back = reverse_weight(0.5, halfway);
    assert!((back - 0.25).abs() < 0.001);
    assert!((reverse_weight(back, 0.0) - 0.75).abs() < 0.001);
    assert_eq!(reverse_weight(back, 1.0), 0.0);
}

impl Drop for Pending {
    fn drop(&mut self) {
        let _ = self.batch.RemoveCompleted(self.subscription);
    }
}

#[derive(Default)]
pub(super) struct TransitionState {
    next: u64,
    active: Option<u64>,
    pub(super) mask_in_effect: bool,
    pub(super) mask_failed: bool,
    pub(super) active_mask: Option<CompositionBrush>,
    pub(super) opaque_mask: Option<CompositionBrush>,
    pub(super) backdrop_mask: Option<CompositionMaskBrush>,
    pub(super) current_source: Option<CompositionBrush>,
}

impl TransitionState {
    pub(super) fn new(
        initial: CompositionBrush,
        mask_in_effect: bool,
        opaque_mask: Option<CompositionBrush>,
    ) -> Self {
        Self {
            mask_in_effect,
            opaque_mask,
            current_source: Some(initial),
            ..Self::default()
        }
    }

    fn apply_brush(
        &mut self,
        compositor: &Compositor,
        visual: &windows::UI::Composition::SpriteVisual,
        brush: &CompositionBrush,
    ) -> Result<()> {
        if self.mask_in_effect {
            if brush
                .cast::<windows::UI::Composition::CompositionEffectBrush>()
                .is_ok()
            {
                if let Some(mask) = &self.backdrop_mask {
                    let _ = mask.SetSource(None::<&CompositionBrush>);
                }
                if let Some(mask) = self.active_mask.as_ref().filter(|_| !self.mask_failed) {
                    if effects::set_mask(brush, mask).is_err() {
                        self.mask_failed = true;
                        if let Some(opaque) = &self.opaque_mask {
                            effects::set_mask(brush, opaque)?;
                        }
                    }
                } else if let Some(opaque) = &self.opaque_mask {
                    effects::set_mask(brush, opaque)?;
                }
                visual.SetBrush(brush)?;
            } else if let Some(mask) = self.active_mask.as_ref().filter(|_| !self.mask_failed) {
                let mask_brush = match self.backdrop_mask.as_ref() {
                    Some(existing) => existing.clone(),
                    None => {
                        let created = compositor.CreateMaskBrush()?;
                        self.backdrop_mask = Some(created.clone());
                        created
                    }
                };
                mask_brush.SetMask(mask)?;
                mask_brush.SetSource(brush)?;
                visual.SetBrush(&mask_brush)?;
            } else {
                if let Some(mask) = &self.backdrop_mask {
                    let _ = mask.SetSource(None::<&CompositionBrush>);
                }
                visual.SetBrush(brush)?;
            }
        } else if let Some(mask) = &self.backdrop_mask {
            mask.SetSource(brush)?;
            visual.SetBrush(mask)?;
        } else {
            visual.SetBrush(brush)?;
        }
        self.current_source = Some(brush.clone());
        Ok(())
    }

    pub(super) fn apply_mask(
        &mut self,
        compositor: &Compositor,
        visual: &windows::UI::Composition::SpriteVisual,
        mask: Option<CompositionBrush>,
    ) -> Result<()> {
        self.active_mask = mask.clone();
        if self.mask_in_effect {
            if let Some(source) = self.current_source.clone() {
                self.apply_brush(compositor, visual, &source)?;
                if self.mask_failed {
                    return Err(windows::Win32::Foundation::E_INVALIDARG.into());
                }
            } else {
                if let Some(mask_brush) = &self.backdrop_mask {
                    let _ = mask_brush.SetSource(None::<&CompositionBrush>);
                }
                visual.SetBrush(None::<&CompositionBrush>)?;
            }
            if mask.is_none() {
                self.backdrop_mask = None;
            }
            return Ok(());
        }
        if let Some(mask) = mask {
            let mask_brush = match self.backdrop_mask.as_ref() {
                Some(existing) => existing.clone(),
                None => {
                    let created = compositor.CreateMaskBrush()?;
                    self.backdrop_mask = Some(created.clone());
                    created
                }
            };
            mask_brush.SetMask(&mask)?;
            if let Some(source) = &self.current_source {
                mask_brush.SetSource(source)?;
                visual.SetBrush(&mask_brush)?;
            } else {
                let _ = mask_brush.SetSource(None::<&CompositionBrush>);
                visual.SetBrush(None::<&CompositionBrush>)?;
            }
        } else {
            if let Some(mask_brush) = self.backdrop_mask.take() {
                let _ = mask_brush.SetSource(None::<&CompositionBrush>);
                let _ = mask_brush.SetMask(None::<&CompositionBrush>);
            }
            match &self.current_source {
                Some(source) => visual.SetBrush(source)?,
                None => visual.SetBrush(None::<&CompositionBrush>)?,
            }
        }
        Ok(())
    }
}

impl Acrylic {
    pub(super) fn animate_material(&self) -> bool {
        if self.target_material.get().is_none() || !self.effects_enabled() || self.disable_backdrop {
            return false;
        }
        #[cfg(test)]
        if let Some(enabled) = self.animations_override.get() {
            return enabled;
        }
        self.ui_settings
            .as_ref()
            .is_some_and(|settings| settings.AnimationsEnabled().unwrap_or(false))
    }

    pub(super) fn replace_background(&self, next: Background, material: Backdrop, animate: bool) -> Result<()> {
        let old = self.target_brush.borrow().clone();
        if old.as_ref().is_some_and(|old| old.brush == next.brush) {
            if !animate {
                self.clear_transition()?;
            }
            self.target_material.set(Some(material));
            return Ok(());
        }
        let prepared = if animate && let (Some(old), Some(from)) = (old.as_ref(), self.target_material.get()) {
            // Never nest transition graphs. Animation failure must not hide the material.
            match self.crossfade(old, &next, from, material) {
                Ok(prepared) => Some(prepared),
                Err(error) => {
                    crate::pane::render_trace(format_args!(
                        "material transition unavailable: {error}"
                    ));
                    None
                }
            }
        } else {
            None
        };
        let mut state = self.transition_state.lock().unwrap();
        let active = if let Some((fade, pending)) = prepared.as_ref()
            && !pending.completed.load(Ordering::Relaxed)
        {
            if state.mask_in_effect
                && let Some(opaque) = &state.opaque_mask
            {
                if let Some(old) = old.as_ref() {
                    let _ = effects::set_mask(&old.brush, opaque);
                }
                let _ = effects::set_mask(&next.brush, opaque);
            }
            match self.install_background_locked(&mut state, fade) {
                Ok(()) => Some(pending.id),
                Err(error) => {
                    crate::pane::render_trace(format_args!(
                        "could not install material transition: {error}"
                    ));
                    None
                }
            }
        } else {
            None
        };
        if active.is_none() {
            self.install_background_locked(&mut state, &next.brush)?;
        }
        // Publish only after the visual switches. On failure the previous fade stays active.
        state.active = active;
        drop(state);
        *self.transition.borrow_mut() = prepared
            .filter(|_| active.is_some())
            .map(|(_, pending)| pending);
        *self.target_brush.borrow_mut() = Some(next);
        self.target_material.set(Some(material));
        Ok(())
    }

    pub(super) fn clear_backdrop_brush(&self) -> Result<()> {
        let mut state = self.transition_state.lock().unwrap();
        if let Some(mask) = &state.backdrop_mask {
            let _ = mask.SetSource(None::<&CompositionBrush>);
        }
        state.current_source = None;
        self.backdrop.SetBrush(None::<&CompositionBrush>)
    }

    fn install_background_locked(
        &self,
        state: &mut TransitionState,
        brush: &CompositionBrush,
    ) -> Result<()> {
        #[cfg(test)]
        if let Some(remaining) = self.fail_brush_installs.get().checked_sub(1) {
            self.fail_brush_installs.set(remaining);
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        state.apply_brush(&self.runtime.compositor, &self.backdrop, brush)
    }

    fn crossfade(&self, old: &Background, next: &Background, from: Backdrop, to: Backdrop) -> Result<(CompositionBrush, Pending)> {
        let compositor = &self.runtime.compositor;
        let fade = if self.mask_in_effect {
            let mut factory = self.runtime.masked_transition_factory.borrow_mut();
            if factory.is_none() {
                *factory = Some(effects::masked_transition_factory(compositor)?);
            }
            let fade = factory.as_ref().unwrap().CreateBrush()?;
            let mask = {
                let state = self.transition_state.lock().unwrap();
                state
                    .active_mask
                    .as_ref()
                    .filter(|_| !state.mask_failed)
                    .cloned()
                    .or_else(|| state.opaque_mask.clone())
            };
            let mask = match mask {
                Some(mask) => mask,
                None => self.runtime.opaque_mask()?,
            };
            fade.SetSourceParameter(&HSTRING::from("Mask"), &mask)?;
            fade
        } else {
            let mut factory = self.runtime.transition_factory.borrow_mut();
            if factory.is_none() {
                *factory = Some(effects::transition_factory(compositor)?);
            }
            factory.as_ref().unwrap().CreateBrush()?
        };
        fade.SetSourceParameter(&HSTRING::from("From"), &old.brush)?;
        fade.SetSourceParameter(&HSTRING::from("To"), &next.brush)?;
        let animation = compositor.CreateScalarKeyFrameAnimation()?;
        let initial = self.transition.borrow().as_ref()
            .filter(|p| from != to && p.from == to && !p.completed.load(Ordering::Relaxed))
            .map_or(0.0, |p| {
                let t = p.started.elapsed().as_secs_f32() * 10_000_000.0 / p.duration.Duration as f32;
                reverse_weight(p.initial, t)
            });
        // Scale the return time by remaining distance, with a 16 ms minimum.
        let duration = TimeSpan {
            Duration: ((1.0 - initial) * DURATION.Duration as f32).max(160_000.0) as i64,
        };
        animation.InsertKeyFrame(0.0, initial)?;
        animation.InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease_out(compositor)?)?;
        animation.SetDuration(duration)?;
        let visual = self.backdrop.clone();
        let completion_compositor = compositor.clone();
        let transition_state = self.transition_state.clone();
        let id = {
            let mut state = transition_state.lock().unwrap();
            state.next = state.next.wrapping_add(1);
            state.next
        };
        let target = next.brush.clone();
        // NineGridTexture::drop disconnects its source. Keeping the effect
        // brush alone would leave the entire fade graph with an empty input.
        let rim = self.glass.borrow().as_ref()
            .filter(|glass| glass.brush == old.brush)
            .and_then(|glass| glass.rim.clone());
        let outgoing = Mutex::new(Some((old.host.clone(), rim)));
        let completed = Arc::new(AtomicBool::new(false));
        let completion = completed.clone();
        let batch = compositor.CreateScopedBatch(CompositionBatchTypes::Animation)?;
        let registered = batch.Completed(&TypedEventHandler::new(move |_, _| {
            let mut state = transition_state.lock().unwrap();
            completion.store(true, Ordering::Relaxed);
            if state.active == Some(id)
                && state
                    .apply_brush(&completion_compositor, &visual, &target)
                    .is_ok()
            {
                state.active = None;
                drop(state);
                // Release the outgoing backdrop as soon as the animation finishes.
                drop(outgoing.lock().unwrap().take());
            }
            Ok(())
        }));
        let token = match registered {
            Ok(token) => token,
            Err(error) => {
                let _ = batch.End();
                return Err(error);
            }
        };
        let pending = Pending {
            subscription: token,
            batch,
            id,
            completed,
            from,
            started: Instant::now(),
            initial,
            duration,
        };
        // Prepare and end the batch before exposing its brush to the visual.
        let started = fade.StartAnimation(&HSTRING::from("Fade.Weight"), &animation);
        let ended = pending.batch.End();
        started?;
        ended?;
        Ok((fade.cast()?, pending))
    }

    pub(super) fn clear_transition(&self) -> Result<()> {
        let mut state = self.transition_state.lock().unwrap();
        if state.active.is_some() && let Some(background) = self.target_brush.borrow().as_ref() {
            self.install_background_locked(&mut state, &background.brush)?;
        }
        state.active = None;
        drop(state);
        self.transition.borrow_mut().take();
        Ok(())
    }
}

impl TransitionState {
    pub(super) fn cancel(&mut self) {
        self.active = None;
    }
}
