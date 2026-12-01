//! Crossfade background brushes without fading the content visual.
use super::{Acrylic, effects, material::Background};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use windows::{
    Foundation::TimeSpan,
    UI::Composition::{
        CompositionBatchTypes, CompositionBrush, CompositionScopedBatch, Compositor,
        CubicBezierEasingFunction,
    },
    core::{EventRevoker, HSTRING, Interface, Result},
};
use windows_numerics::Vector2;

pub(super) const DURATION: TimeSpan = TimeSpan {
    Duration: 2_000_000,
}; // 200 ms

pub(super) fn ease_out(compositor: &Compositor) -> Result<CubicBezierEasingFunction> {
    compositor.CreateCubicBezierEasingFunction(
        Vector2 { x: 0.0, y: 0.0 },
        Vector2 { x: 0.58, y: 1.0 },
    )
}

pub(super) struct Pending {
    _subscription: EventRevoker,
    _batch: CompositionScopedBatch,
    id: u64,
    completed: Arc<AtomicBool>,
}

#[derive(Default)]
pub(super) struct TransitionState {
    next: u64,
    active: Option<u64>,
}

impl Acrylic {
    pub(super) fn animate_material(&self) -> bool {
        if !self.material_initialized.get() || !self.effects_enabled() || self.disable_backdrop {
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

    pub(super) fn replace_background(&self, next: Background, animate: bool) -> Result<()> {
        let old = self.target_brush.borrow().clone();
        if old.as_ref().is_some_and(|old| old.brush == next.brush) {
            if !animate {
                self.clear_transition()?;
            }
            return Ok(());
        }
        let prepared = if animate && let Some(old) = old.as_ref() {
            // Never nest transition graphs. Animation failure must not hide the material.
            match self.crossfade(old, &next) {
                Ok(prepared) => Some(prepared),
                Err(error) => {
                    crate::pane::render_debug::render_trace(format_args!(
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
            match self.install_background(fade) {
                Ok(()) => Some(pending.id),
                Err(error) => {
                    crate::pane::render_debug::render_trace(format_args!(
                        "could not install material transition: {error}"
                    ));
                    None
                }
            }
        } else {
            None
        };
        if active.is_none() {
            self.install_background(&next.brush)?;
        }
        // Publish only after the visual switches. On failure the previous fade stays active.
        state.active = active;
        drop(state);
        *self.transition.borrow_mut() = prepared
            .filter(|_| active.is_some())
            .map(|(_, pending)| pending);
        *self.target_brush.borrow_mut() = Some(next);
        self.material_initialized.set(true);
        Ok(())
    }

    fn install_background(&self, brush: &CompositionBrush) -> Result<()> {
        #[cfg(test)]
        if let Some(remaining) = self.fail_brush_installs.get().checked_sub(1) {
            self.fail_brush_installs.set(remaining);
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        self.backdrop.SetBrush(brush)
    }

    fn crossfade(&self, old: &Background, next: &Background) -> Result<(CompositionBrush, Pending)> {
        let compositor = &self.runtime.compositor;
        let mut factory = self.runtime.transition_factory.borrow_mut();
        if factory.is_none() {
            *factory = Some(effects::transition_factory(compositor)?);
        }
        let fade = factory.as_ref().unwrap().CreateBrush()?;
        fade.SetSourceParameter(&HSTRING::from("From"), &old.brush)?;
        fade.SetSourceParameter(&HSTRING::from("To"), &next.brush)?;
        let animation = compositor.CreateScalarKeyFrameAnimation()?;
        animation.InsertKeyFrame(0.0, 0.0)?;
        animation.InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease_out(compositor)?)?;
        animation.SetDuration(DURATION)?;
        let visual = self.backdrop.clone();
        let transition_state = self.transition_state.clone();
        let id = {
            let mut state = transition_state.lock().unwrap();
            state.next = state.next.wrapping_add(1);
            state.next
        };
        let target = next.brush.clone();
        let outgoing_host = Mutex::new(old.host.clone());
        let completed = Arc::new(AtomicBool::new(false));
        let completion = completed.clone();
        let batch = compositor.CreateScopedBatch(CompositionBatchTypes::Animation)?;
        let registered = batch.Completed(move |_, _| {
            let mut state = transition_state.lock().unwrap();
            completion.store(true, Ordering::Relaxed);
            if state.active == Some(id) && visual.SetBrush(&target).is_ok() {
                state.active = None;
                drop(state);
                // Release the outgoing backdrop as soon as the animation finishes.
                drop(outgoing_host.lock().unwrap().take());
            }
        });
        let token = match registered {
            Ok(token) => token,
            Err(error) => {
                let _ = batch.End();
                return Err(error);
            }
        };
        // Prepare and end the batch before exposing its brush to the visual.
        let started = fade.StartAnimation(&HSTRING::from("Fade.Weight"), &animation);
        let ended = batch.End();
        started?;
        ended?;
        Ok((
            fade.cast()?,
            Pending { _subscription: token, _batch: batch, id, completed },
        ))
    }

    pub(super) fn clear_transition(&self) -> Result<()> {
        let mut state = self.transition_state.lock().unwrap();
        if state.active.is_some() && let Some(background) = self.target_brush.borrow().as_ref() {
            self.install_background(&background.brush)?;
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
