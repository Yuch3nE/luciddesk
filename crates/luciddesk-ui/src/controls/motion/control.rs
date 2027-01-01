use super::{
    PointerMotion, ScalarMotion, SelectionMotion, SliderMotion, SliderThumb, WINDOW_FADE_DURATION,
};
use std::time::{Duration, Instant};

/// Host-supplied targets. Omit channels the control does not use.
#[derive(Default, Clone, Copy)]
pub struct ControlTargets {
    pub pointer: Option<PointerState>,
    pub disclosure: Option<bool>,
    pub checked: Option<bool>,
    pub selected: Option<bool>,
    pub slider: bool,
}

#[derive(Clone, Copy)]
pub struct PointerState {
    pub hovered: bool,
    pub pressed: bool,
}

/// Paint overrides for one frame. Settled discrete values come from the host.
#[derive(Clone, Copy, Default)]
pub struct ControlMotion {
    pub hover: Option<f32>,
    pub press: f32,
    pub disclosure: Option<f32>,
    pub check: Option<f32>,
    pub selection: Option<f32>,
    pub slider: Option<SliderThumb>,
}

#[derive(Default)]
pub struct ControlAnimator {
    hover: PointerMotion,
    press: Option<ScalarMotion>,
    disclosure: Option<ScalarMotion>,
    check: Option<ScalarMotion>,
    selection: Option<SelectionMotion>,
    slider: SliderMotion,
}

impl ControlAnimator {
    pub const PRESS_DURATION: Duration = Duration::from_millis(75);
    pub const CHECK_DURATION: Duration = Duration::from_millis(90);

    /// The second result requests another frame, independent of any settled overrides.
    pub fn frame(
        &mut self,
        targets: ControlTargets,
        now: Instant,
        animate: bool,
    ) -> (Option<ControlMotion>, bool) {
        let hovered = targets.pointer.is_some_and(|p| p.hovered);
        let pressed = targets.pointer.is_some_and(|p| p.pressed);
        let (hover, mut playing) =
            self.hover
                .frame(hovered, pressed, now, animate && targets.pointer.is_some());
        let mut style = ControlMotion {
            hover: (playing || hover > 0.0).then_some(hover),
            ..ControlMotion::default()
        };
        if pressed || self.press.is_some() {
            let (value, moving) = self
                .press
                .get_or_insert_with(|| ScalarMotion::settled(0.0))
                .retarget(
                    f32::from(u8::from(pressed)),
                    now,
                    animate,
                    Self::PRESS_DURATION,
                );
            style.press = value;
            playing |= moving;
            if !moving && !pressed {
                self.press = None;
            }
        }

        let transition = |channel: &mut Option<ScalarMotion>, target: bool, duration| {
            let to = f32::from(u8::from(target));
            let (value, moving) = channel
                .get_or_insert_with(|| ScalarMotion::settled(to))
                .retarget(to, now, animate, duration);
            (moving || (value - to).abs() > 0.0001).then_some(value)
        };
        if let Some(open) = targets.disclosure {
            style.disclosure = transition(&mut self.disclosure, open, WINDOW_FADE_DURATION);
        }
        if let Some(checked) = targets.checked {
            style.check = transition(&mut self.check, checked, Self::CHECK_DURATION);
        }
        if let Some(selected) = targets.selected {
            let (fraction, moving) = self
                .selection
                .get_or_insert_with(|| SelectionMotion::settled(selected))
                .frame(selected, now, animate);
            style.selection = moving.then_some(fraction);
        }
        playing |= style.disclosure.is_some() || style.check.is_some() || style.selection.is_some();
        if targets.slider && targets.pointer.is_some() {
            let (thumb, moving) = self.slider.frame(hovered, pressed, now, animate);
            playing |= moving;
            style.slider = Some(thumb);
        }
        let visible =
            playing || style.hover.is_some() || style.press > 0.0 || style.slider.is_some();
        (visible.then_some(style), playing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabling_animation_settles_feedback_without_an_extra_frame() {
        let start = Instant::now();
        let mut animator = ControlAnimator::default();
        let targets = |active| ControlTargets {
            pointer: Some(PointerState {
                hovered: active,
                pressed: active,
            }),
            checked: Some(active),
            selected: Some(active),
            disclosure: Some(active),
            slider: false,
        };
        let (initial, playing) = animator.frame(targets(false), start, true);
        assert!(!playing && initial.is_none());
        assert!(animator.frame(targets(true), start, true).1);
        let now = start + ControlAnimator::PRESS_DURATION / 2;
        let (mid, playing) = animator.frame(targets(true), now, true);
        let mid = mid.unwrap();
        assert!(playing && mid.press > 0.0 && mid.press < 1.0);
        assert!(mid.selection.is_some() && mid.check.is_some() && mid.disclosure.is_some());
        let (settled, playing) = animator.frame(targets(false), now, false);
        assert!(!playing && settled.is_none());
    }
}
