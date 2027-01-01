//! Input shared by the settings hosts. The caller owns the action and its commit policy.
use super::*;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, RECT};

#[derive(Default)]
pub(super) struct HoverTip {
    native: Option<crate::pane::tooltip::Tooltip>,
    current: Option<([i32; 4], String)>,
}

impl HoverTip {
    pub fn hide(&mut self) {
        if self.current.take().is_some() && let Some(tip) = &mut self.native {
            tip.hide();
        }
    }

    pub fn on_message(&mut self, msg: u32) {
        match msg {
            WM_CLOSE | WM_DESTROY => *self = Self::default(),
            WM_LBUTTONDOWN | WM_MOUSELEAVE | WM_NCMOUSEMOVE | WM_MOUSEWHEEL
            | WM_SIZE | WM_DPICHANGED | WM_ACTIVATE | WM_KEYDOWN | WM_SYSKEYDOWN
            | WM_SHOWWINDOW | WM_CANCELMODE | SELECT_PLUGIN | crate::i18n::CHANGED => self.hide(),
            _ => {}
        }
    }

    pub fn update(&mut self, hwnd: HWND, scale: f32, target: Option<(Rect, &str)>) {
        let Some((bounds, text)) = target else {
            self.hide();
            return;
        };
        let pixels = [bounds.left, bounds.top, bounds.right, bounds.bottom]
            .map(|v| (v * scale).round() as i32);
        // Re-registering on every mouse move restarts the native hover delay.
        if self.current.as_ref().is_some_and(|(r, label)| *r == pixels && label == text) {
            return;
        }
        if self.native.is_none() {
            self.native = crate::pane::tooltip::create(hwnd);
        }
        if let Some(tip) = &mut self.native {
            let [left, top, right, bottom] = pixels;
            tip.show(text, RECT { left, top, right, bottom });
            self.current = Some((pixels, text.to_owned()));
        }
    }
}

impl Scene {
    pub(super) fn description_tip(&self, x: f32, y: f32) -> Option<(Rect, &str)> {
        self.description_tips.iter().find_map(|(index, full)| {
            self.description_at(*index, x, y).map(|bounds| (bounds, full.as_str()))
        })
    }

    pub(super) fn scroll_label_at(&self, x: f32, y: f32, hit: Option<usize>) -> Option<(usize, Rect, &str)> {
        self.scroll_labels.iter().find_map(|label| {
            let control = &self.controls[label.control];
            let bounds = if hit == Some(label.control) {
                control.bounds
            } else {
                self.description_at(label.text?, x, y)?
            };
            let text = label.text.map_or(control.label.as_str(), |i| self.text[i].1.as_str());
            Some((label.control, bounds, text))
        })
    }

    fn description_at(&self, index: usize, x: f32, y: f32) -> Option<Rect> {
        let mut bounds = self.text[index].0;
        if !contains(&bounds, x, y) {
            return None;
        }
        if let Some(region) = self.reveal_region(index, |r| &r.text) {
            if region.leaving {
                return None;
            }
            bounds.left = bounds.left.max(region.bounds.left);
            bounds.top = bounds.top.max(region.bounds.top);
            bounds.right = bounds.right.min(region.bounds.right);
            bounds.bottom = bounds.bottom.min(region.bounds.bottom);
        }
        let viewport = self.viewport.filter(|_| !self.fixed_list());
        for clip in viewport.iter().chain(self.disclosure_text_clip(index)) {
            bounds.left = bounds.left.max(clip.left);
            bounds.top = bounds.top.max(clip.top);
            bounds.right = bounds.right.min(clip.right);
            bounds.bottom = bounds.bottom.min(clip.bottom);
        }
        contains(&bounds, x, y).then_some(bounds)
    }

    pub(super) fn hit_test(
        &self,
        x: f32,
        y: f32,
        allowed: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        self.controls
            .iter()
            .enumerate()
            .find_map(|(index, control)| {
                let reveal_ok = match self.reveal_region(index, |r| &r.controls) {
                    Some(region) => !region.leaving && contains(&region.bounds, x, y),
                    None => true,
                };
                (allowed(index)
                    && control.enabled
                    && reveal_ok
                    && self.accepts_pointer(control, x, y))
                    .then_some(index)
            })
    }

    pub(super) fn next_focus(&self, current: Option<usize>, key: u16) -> Option<usize> {
        let backwards =
            key == VK_UP || (key == VK_TAB && unsafe { GetKeyState(VK_SHIFT as i32) } < 0);
        input::next_focus(self.controls.len(), current, backwards, |index| {
            self.controls[index].enabled
                && self.reveal_region(index, |r| &r.controls).is_none_or(|region| !region.leaving)
        })
    }

    pub(super) fn scrollbars(&self) -> [Option<luciddesk_ui::controls::Scrollbar>; 2] {
        [self.scrollbar(), self.navigation_scrollbar()]
    }
}

pub(super) fn wheel_delta(wp: usize) -> f32 {
    input::wheel_delta(wp, 64.0)
}

pub(super) struct ScrollState {
    pub offset: f32,
    pub target: f32,
    motion: ToggleMotion,
}

impl Default for ScrollState {
    fn default() -> Self {
        Self {
            offset: 0.0,
            target: 0.0,
            motion: ToggleMotion::settled(0.0, Instant::now()),
        }
    }
}

impl ScrollState {
    pub fn jump(&mut self, offset: f32) {
        self.offset = offset;
        self.target = offset;
        self.motion = ToggleMotion::settled(offset, Instant::now());
    }

    pub fn request(&mut self, target: f32, max: f32) {
        self.target = target.clamp(0.0, max);
        if cfg!(test) || !animations_enabled() {
            self.jump(self.target);
        }
    }

    pub fn frame(&mut self, now: Instant, enabled: bool) -> bool {
        let value = self.motion.retarget_with_duration(
            self.target,
            now,
            !cfg!(test) && enabled,
            Duration::from_millis(240),
        );
        let playing = (value - self.target).abs() > 0.01;
        self.offset = if playing { value } else { self.target };
        playing
    }

    pub fn constrain(&mut self, max: f32) {
        if self.target > max {
            self.target = max;
            self.motion = ToggleMotion::settled(self.offset, Instant::now());
        }
    }

    // A pointer activates the field where it was clicked. Keyboard activation
    // can arrive before the focused field has finished scrolling into view.
    pub fn activation_bounds(&mut self, scene: &Scene, control: &Control, keyboard: bool) -> Rect {
        let mut bounds = control.bounds;
        if !matches!(control.action, Action::Dropdown(_)) { return bounds; }
        let offset = if keyboard && let Some(viewport) = scene.viewport {
            input::focus_scroll_target(bounds, viewport, scene.scroll_offset, self.target, scene.scroll_max)
        } else {
            scene.scroll_offset
        };
        self.jump(offset);
        bounds.top += scene.scroll_offset - offset;
        bounds.bottom += scene.scroll_offset - offset;
        bounds
    }

    pub fn reveal(&mut self, scene: &Scene, bounds: Rect) -> bool {
        let Some(viewport) = scene.viewport else {
            return false;
        };
        let next = input::focus_scroll_target(
            bounds,
            viewport,
            scene.scroll_offset,
            self.target,
            scene.scroll_max,
        );
        if next == self.target {
            return false;
        }
        self.request(next, scene.scroll_max);
        true
    }
}

#[cfg(test)]
#[test]
fn dropdown_anchor_stops_pointer_scroll_but_finishes_keyboard_reveal() {
    let mut scene = Scene::empty(Backdrop::Mica, 0.0, 0.0);
    scene.viewport = Some(Rect::from_xywh(0.0, 40.0, 400.0, 200.0));
    scene.scroll_offset = 20.0;
    scene.scroll_max = 500.0;
    scene.control(ControlKind::Combo, Rect::from_xywh(16.0, 200.0, 232.0, 32.0),
        "A", Action::Dropdown(vec![("A".into(), Action::Page(0), true)].into()), false);
    let mut scroll = ScrollState::default();
    for (keyboard, top, offset) in [(false, 200.0, 20.0), (true, 160.0, 60.0)] {
        scroll.jump(scene.scroll_offset);
        scroll.target = 60.0;
        let anchor = scroll.activation_bounds(&scene, &scene.controls[0], keyboard);
        assert_eq!((anchor.top, anchor.bottom), (top, top + 32.0));
        assert_eq!((scroll.offset, scroll.target), (offset, offset));
    }
}

#[cfg(test)]
#[test]
fn focus_wraps_skips_disabled_and_handles_an_empty_scene() {
    let mut scene = Scene::empty(Backdrop::Mica, 0.0, 0.0);
    assert_eq!(scene.next_focus(None, VK_DOWN), None);
    let bounds = Rect::from_xywh(0.0, 0.0, 50.0, 30.0);
    scene.toggle(bounds, Action::Page(0), false, false);
    assert_eq!(scene.next_focus(Some(5), VK_UP), None);
    scene.button(bounds, "A", Action::Page(1), false);
    scene.button(bounds, "B", Action::Page(2), false);
    assert_eq!(scene.next_focus(None, VK_DOWN), Some(1));
    assert_eq!(scene.next_focus(Some(1), VK_UP), Some(2));
    assert_eq!(scene.next_focus(Some(2), VK_DOWN), Some(1));
}
