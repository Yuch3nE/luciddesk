//! Crossfade only the material visual. The host decides when animation is allowed.
use super::{
    Background, MaterialResources, cache::effect_brush, graph::fade_factory, layer::Layer,
    solid_color,
};
use crate::composition::NineGridTexture;
use luciddesk_core::Backdrop;
use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use std::{cell::RefCell, rc::Rc};
use windows::{
    Foundation::TypedEventHandler,
    UI::Composition::{
        CompositionBatchTypes, CompositionBrush, CompositionColorBrush, CompositionScopedBatch,
        Compositor, CubicBezierEasingFunction, SpriteVisual,
    },
    core::{Error, HSTRING, Interface, Result},
};
use windows_numerics::Vector2;

pub(super) const DURATION: Duration = Duration::from_millis(200);
const EASE_X: f32 = 0.58;

/// Create the shared ease-out curve for tint, fade and visual animations.
///
/// # Errors
/// Returns the compositor error if the easing function cannot be created.
pub fn ease_out(compositor: &Compositor) -> Result<CubicBezierEasingFunction> {
    compositor
        .CreateCubicBezierEasingFunction(Vector2 { x: 0.0, y: 0.0 }, Vector2 { x: EASE_X, y: 1.0 })
}

struct Pending {
    subscription: i64,
    batch: CompositionScopedBatch,
    id: u64,
    completed: Arc<AtomicBool>,
    from: Backdrop,
    started: Instant,
    initial: f32,
    duration: Duration,
}

// Invert the x coordinate of the compositor's (0,0)-(0.58,1) easing
// curve only when reversing a running fade. No per-frame CPU polling.
fn reverse_weight(initial: f32, elapsed: f32) -> f32 {
    if elapsed >= 1.0 {
        return 0.0;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..14 {
        let t = f32::midpoint(lo, hi);
        if t * t * (3.0 * (1.0 - t) * EASE_X + t) < elapsed {
            lo = t;
        } else {
            hi = t;
        }
    }
    (1.0 - initial) * (1.0 - lo * lo * (3.0 - 2.0 * lo))
}

impl Drop for Pending {
    fn drop(&mut self) {
        let _ = self.batch.RemoveCompleted(self.subscription);
    }
}

// The outgoing brush keeps the HWND policy alive. A NineGridTexture disconnects
// its source on drop, so a reference to its composition brush alone is insufficient.
struct Outgoing {
    id: u64,
    _background: Background,
    _texture: Option<Arc<NineGridTexture>>,
}

struct State {
    layer: Layer,
    next: u64,
    active: Option<Outgoing>,
    #[cfg(test)]
    fail_brush_installs: u8,
}

impl State {
    fn install(&mut self, brush: &CompositionBrush) -> Result<()> {
        #[cfg(test)]
        if let Some(remaining) = self.fail_brush_installs.checked_sub(1) {
            self.fail_brush_installs = remaining;
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        self.layer.install(brush)
    }
}

/// One background visual and its in-flight animation. The UI thread owns
/// the target and subscription. Completion sees only the synchronized layer.
pub struct MaterialTransition {
    resources: Rc<MaterialResources>,
    state: Arc<Mutex<State>>,
    pending: RefCell<Option<Pending>>,
    target: RefCell<Option<(Backdrop, Background)>>,
}

impl MaterialTransition {
    /// Attach a transparent background to one visual on this compositor.
    ///
    /// # Errors
    /// Returns an error if the initial transparent brush or mask cannot be installed.
    pub fn new(
        resources: Rc<MaterialResources>,
        visual: &SpriteVisual,
        mask_in_effect: bool,
    ) -> Result<Self> {
        let opaque = mask_in_effect
            .then(|| resources.opaque_mask())
            .transpose()?;
        let layer = Layer::new(resources.compositor(), visual, opaque)?;
        Ok(Self {
            resources,
            state: Arc::new(Mutex::new(State {
                layer,
                next: 0,
                active: None,
                #[cfg(test)]
                fail_brush_installs: 0,
            })),
            pending: RefCell::new(None),
            target: RefCell::new(None),
        })
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[must_use]
    pub fn target_material(&self) -> Option<Backdrop> {
        self.target.borrow().as_ref().map(|(material, _)| *material)
    }

    #[must_use]
    pub fn target_brush(&self) -> Option<CompositionBrush> {
        self.target
            .borrow()
            .as_ref()
            .map(|(_, target)| target.brush.clone())
    }

    #[must_use]
    pub fn is_running(&self) -> bool {
        self.lock_state().active.is_some()
    }

    #[must_use]
    pub fn mask_in_effect(&self) -> bool {
        self.lock_state().layer.mask_in_effect()
    }

    #[must_use]
    pub fn mask_failed(&self) -> bool {
        self.lock_state().layer.mask_failed
    }

    /// Apply the new corner mask to the current brush, including a running fade.
    ///
    /// # Errors
    /// Returns an error when the host needs to fall back to geometric clipping.
    pub fn apply_mask(&self, mask: Option<CompositionBrush>) -> Result<()> {
        self.lock_state().layer.apply_mask(mask)
    }

    /// A slider may update the installed color in place after ending a fade.
    ///
    /// # Errors
    /// Returns the error from settling the animation or updating the color.
    pub fn preview_solid(&self, color: u32, opacity: f32) -> Result<bool> {
        let Some(current) = self
            .target_brush()
            .and_then(|brush| brush.cast::<CompositionColorBrush>().ok())
        else {
            return Ok(false);
        };
        self.settle()?;
        current.SetColor(solid_color(color, opacity))?;
        if let Some((material, _)) = self.target.borrow_mut().as_mut() {
            *material = Backdrop::Solid { color, opacity };
        }
        Ok(true)
    }

    /// Use the last target as the next source, never a nested fade graph.
    /// A failed animation falls back to a direct install. If that also fails,
    /// the previous target, completion subscription and outgoing resources survive.
    ///
    /// # Errors
    /// Returns an error when the requested brush could not be installed.
    pub fn replace(
        &self,
        next: Background,
        material: Backdrop,
        animate: bool,
        outgoing_texture: Option<Arc<NineGridTexture>>,
        on_fallback: impl FnOnce(Error),
    ) -> Result<()> {
        let previous = self.target.borrow().clone();
        if previous
            .as_ref()
            .is_some_and(|(_, old)| old.brush == next.brush)
        {
            if !animate {
                self.settle()?;
            }
            self.target.replace(Some((material, next)));
            return Ok(());
        }

        let mut failure = None;
        let prepared = if animate && let Some((from, old)) = previous.as_ref() {
            self.crossfade(old, &next, *from, material)
                .map_err(|error| failure = Some(error))
                .ok()
        } else {
            None
        };
        let mut state = self.lock_state();
        let mut active = None;
        if let Some((fade, pending)) = prepared.as_ref()
            && !pending.completed.load(Ordering::Relaxed)
            && let Some((_, old)) = previous
        {
            match state.install(fade) {
                Ok(()) => {
                    state.layer.unmask_inputs(&old.brush, &next.brush);
                    active = Some(Outgoing {
                        id: pending.id,
                        _background: old,
                        _texture: outgoing_texture,
                    });
                }
                Err(error) => failure = Some(error),
            }
        }
        let fading = active.is_some();
        if !fading {
            state.install(&next.brush)?;
        }
        // Publish only after SetBrush succeeds. Release old resources outside
        // the lock: the final HWND policy release can reenter the window.
        let retired = std::mem::replace(&mut state.active, active);
        drop(state);
        let pending = prepared.filter(|_| fading).map(|(_, pending)| pending);
        let old_subscription = self.pending.replace(pending);
        let old_target = self.target.replace(Some((material, next)));
        drop((old_subscription, retired, old_target));
        if let Some(error) = failure {
            on_fallback(error);
        }
        Ok(())
    }

    fn crossfade(
        &self,
        old: &Background,
        next: &Background,
        from: Backdrop,
        to: Backdrop,
    ) -> Result<(CompositionBrush, Pending)> {
        let compositor = self.resources.compositor();
        let mask = self.lock_state().layer.fade_mask();
        let fade = effect_brush(
            compositor,
            &self.resources.fades,
            fade_factory,
            mask.as_ref(),
        )?;
        fade.SetSourceParameter(&HSTRING::from("From"), &old.brush)?;
        fade.SetSourceParameter(&HSTRING::from("To"), &next.brush)?;
        let animation = compositor.CreateScalarKeyFrameAnimation()?;
        let initial = self
            .pending
            .borrow()
            .as_ref()
            .filter(|p| from != to && p.from == to && !p.completed.load(Ordering::Relaxed))
            .map_or(0.0, |p| {
                let t = p.started.elapsed().as_secs_f32() / p.duration.as_secs_f32();
                reverse_weight(p.initial, t)
            });
        // Scale the return time by remaining distance, with a 16 ms minimum.
        let duration = DURATION
            .mul_f32(1.0 - initial)
            .max(Duration::from_millis(16));
        animation.InsertKeyFrame(0.0, initial)?;
        animation.InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease_out(compositor)?)?;
        animation.SetDuration(crate::composition::time_span(duration))?;
        let transition_state = Arc::clone(&self.state);
        let id = {
            let mut state = self.lock_state();
            state.next = state.next.wrapping_add(1);
            state.next
        };
        let target = next.brush.clone();
        let completed = Arc::new(AtomicBool::new(false));
        let completion = completed.clone();
        let batch = compositor.CreateScopedBatch(CompositionBatchTypes::Animation)?;
        let registered = batch.Completed(&TypedEventHandler::new(move |_, _| {
            let mut state = transition_state
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            completion.store(true, Ordering::Relaxed);
            if state
                .active
                .as_ref()
                .is_some_and(|outgoing| outgoing.id == id)
                && state.layer.install(&target).is_ok()
            {
                let retired = state.active.take();
                drop(state);
                drop(retired);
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

    /// End a fade on its target. A failed install leaves the previous fade live.
    ///
    /// # Errors
    /// Returns the compositor error if the target cannot replace the fade.
    pub fn settle(&self) -> Result<()> {
        let mut state = self.lock_state();
        if state.active.is_some()
            && let Some(brush) = self.target_brush()
        {
            state.install(&brush)?;
        }
        let retired = state.active.take();
        drop(state);
        drop(self.pending.take());
        drop(retired);
        Ok(())
    }

    /// Hide the material without touching the content visual. Keep the current
    /// mask dimensions for a later show at the same size.
    ///
    /// # Errors
    /// Returns the compositor error if the visual rejects removal of its brush.
    pub fn clear(&self) -> Result<()> {
        let mut state = self.lock_state();
        state.layer.clear()?;
        let retired = state.active.take();
        drop(state);
        drop(self.pending.take());
        drop(self.target.take());
        drop(retired);
        Ok(())
    }
}

impl Drop for MaterialTransition {
    fn drop(&mut self) {
        let retired = self.lock_state().active.take();
        self.pending.get_mut().take();
        drop(retired);
    }
}

#[cfg(test)]
mod tests;
