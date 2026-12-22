//! Connect scene controls to their animation state.
use super::*;
use crate::pane::animation::{HOVER_DURATION, SETTINGS_DURATION};
use luciddesk_window::controls::motion::{
    ActivityMotion, PointerMotion, ScalarMotion, SelectionMotion, SliderMotion, SliderThumb,
};
use std::time::{Duration, Instant};

const PRESS_DURATION: Duration = Duration::from_millis(75);
const SLIDE_DURATION: Duration = SETTINGS_DURATION;
const PAGE_ENTER_DURATION: Duration = Duration::from_millis(135);
const NAV_DURATION: Duration = Duration::from_millis(600);
const NAV_MORPH: f32 = 0.333;
const INDICATOR_HEIGHT: f32 = 16.0;

// Window-local timer. Only arm on the transition to active, so frequent
// pointer messages cannot continuously postpone a pending animation tick.
#[derive(Default)]
pub(super) struct FrameTimer {
    running: bool,
}

impl FrameTimer {
    pub fn sync(&mut self, hwnd: windows_sys::Win32::Foundation::HWND, active: bool) -> bool {
        let active = active && unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 };
        if active != self.running {
            self.running = if active {
                unsafe { SetTimer(hwnd, CONTROL_MOTION_TIMER, USER_TIMER_MINIMUM, None) != 0 }
            } else {
                unsafe { KillTimer(hwnd, CONTROL_MOTION_TIMER); }
                false
            };
        }
        self.running
    }

    pub fn tick(&mut self, hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
        self.sync(hwnd, self.running)
    }
}

#[derive(Default)]
pub(super) struct ToggleMotions {
    tracks: HashMap<usize, (Control, ToggleMotion)>,
    pub positions: HashMap<usize, f32>,
}

impl ToggleMotions {
    pub fn clear(&mut self) {
        self.tracks.clear();
        self.positions.clear();
    }

    pub fn frame(&mut self, scene: &Scene, now: Instant, enabled: bool) -> bool {
        self.tracks.retain(|index, (old, _)| {
            scene.controls.get(*index).is_some_and(|new| old.same_toggle(new))
        });
        self.positions.clear();
        let mut playing = false;
        for (index, control) in scene.controls.iter().enumerate().filter(|(_, c)| c.is_toggle()) {
            let to = f32::from(u8::from(control.selected));
            let (_, motion) = self.tracks.entry(index)
                .or_insert_with(|| (control.clone(), ToggleMotion::settled(to, now)));
            let value = motion.retarget(to, now, enabled);
            playing |= (value - to).abs() > 0.0001;
            self.positions.insert(index, value);
        }
        playing
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct ControlMotion {
    pub hover: Option<f32>,
    pub press: f32,
    pub disclosure: Option<f32>,
    pub check: Option<f32>,
    pub selection: Option<f32>,
    pub slider: Option<SliderThumb>,
}

#[derive(Default)]
pub(super) struct MotionFrame {
    pub controls: HashMap<usize, ControlMotion>,
    pub open_dropdown: Option<usize>,
    pub nav_indicator: Option<Rect>,
    pub nav_tail: Option<(Rect, f32)>,
    pub segment_pills: HashMap<usize, Rect>,
    pub page_enter: Option<(f32, f32)>,
    pub grip: Option<(usize, f32)>,
    pub scrollbars: [f32; 2],
    pub activity: Option<f32>,
}

impl MotionFrame {
    fn clear(&mut self) {
        self.controls.clear();
        self.open_dropdown = None;
        self.nav_indicator = None;
        self.nav_tail = None;
        self.segment_pills.clear();
        self.page_enter = None;
        self.grip = None;
        self.scrollbars = [0.0; 2];
        self.activity = None;
    }
}

pub(super) struct MotionInput {
    pub owner: windows_sys::Win32::Foundation::HWND,
    pub hover: Option<usize>,
    pub pressed: Option<usize>,
    pub scrollbar: Option<usize>,
    pub now: Instant,
    pub enabled: bool,
}

#[derive(Default)]
struct SlideTrack {
    from: (f32, f32),
    target: (f32, f32),
    started: Option<Instant>,
    initialized: bool,
}

impl SlideTrack {
    fn sample(&self, now: Instant) -> ((f32, f32), f32, bool) {
        let Some(started) = self.started else {
            return (self.target, 1.0, false);
        };
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= SLIDE_DURATION {
            return (self.target, 1.0, false);
        }
        let t = (elapsed.as_secs_f32() / SLIDE_DURATION.as_secs_f32()).clamp(0.0, 1.0);
        let inv = 1.0 - t;
        let eased = 1.0 - inv * inv * inv;
        let value = (
            self.from.0 + (self.target.0 - self.from.0) * eased,
            self.from.1 + (self.target.1 - self.from.1) * eased,
        );
        (value, eased, true)
    }

    fn frame(&mut self, target: (f32, f32), now: Instant, animate: bool) -> ((f32, f32), f32, bool) {
        if !self.initialized || !animate {
            self.initialized = true;
            self.from = target;
            self.target = target;
            self.started = None;
            return (target, 1.0, false);
        }
        let (current, progress, playing) = self.sample(now);
        if (self.target.0 - target.0).abs() > 0.25 || (self.target.1 - target.1).abs() > 0.25 {
            self.from = current;
            self.target = target;
            self.started = Some(now);
            (current, 0.0, true)
        } else {
            if !playing {
                self.started = None;
            }
            (current, progress, playing)
        }
    }
}

fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.0 || x >= 1.0 {
        return x;
    }
    let sample = |a: f32, b: f32, t: f32| {
        let inv = 1.0 - t;
        3.0 * inv * inv * t * a + 3.0 * inv * t * t * b + t * t * t
    };
    let (mut low, mut high, mut t) = (0.0_f32, 1.0_f32, x);
    for _ in 0..16 {
        let px = sample(x1, x2, t);
        if (px - x).abs() < 0.0005 {
            break;
        }
        if px < x {
            low = t;
        } else {
            high = t;
        }
        t = (low + high) * 0.5;
    }
    sample(y1, y2, t)
}

/// WinUI NavigationView selection indicator: stretches across rows, then snaps with a spring.
#[derive(Default)]
struct NavTrack {
    from: f32,
    to: f32,
    started: Option<Instant>,
    initialized: bool,
}

impl NavTrack {
    fn frame(&mut self, target: f32, now: Instant, animate: bool, height: f32) -> bool {
        if !self.initialized || !animate {
            self.initialized = true;
            self.from = target;
            self.to = target;
            self.started = None;
            return false;
        }
        if (self.to - target).abs() > 0.25 {
            let (pill, _, _) = self.sample(now, height);
            self.from = (pill.top + pill.bottom) * 0.5;
            self.to = target;
            self.started = Some(now);
            return true;
        }
        if self.started.is_some_and(|started| now.saturating_duration_since(started) >= NAV_DURATION) {
            self.started = None;
            self.from = self.to;
        }
        self.started.is_some()
    }

    fn pill(top: f32, height: f32) -> Rect {
        Rect::from_xywh(0.0, top, 0.0, height.max(0.0))
    }

    fn sample(&self, now: Instant, height: f32) -> (Rect, Option<(Rect, f32)>, bool) {
        let h = height.max(1.0);
        let Some(started) = self.started else {
            return (Self::pill(self.to - h * 0.5, h), None, false);
        };
        let elapsed = now.saturating_duration_since(started).as_secs_f32();
        let t = elapsed / NAV_DURATION.as_secs_f32();
        let d = self.to - self.from;
        if t >= 1.0 || d.abs() < 0.5 {
            return (Self::pill(self.to - h * 0.5, h), None, false);
        }
        let s_mid = 1.0 + d.abs() / h;
        let (top_old, bottom_old) = (self.from - h * 0.5, self.from + h * 0.5);
        let (top_new, bottom_new) = (self.to - h * 0.5, self.to + h * 0.5);
        let down = d > 0.0;
        if t <= NAV_MORPH {
            let scale = 1.0 + (s_mid - 1.0) * cubic_bezier(0.9, 0.1, 1.0, 0.2, t / NAV_MORPH);
            let height = h * scale;
            let rect = if down {
                Self::pill(top_old, height)
            } else {
                Self::pill(bottom_old - height, height)
            };
            (rect, None, true)
        } else {
            let p = (t - NAV_MORPH) / (1.0 - NAV_MORPH);
            let ease = cubic_bezier(0.1, 0.9, 0.2, 1.0, p);
            let height = h * (s_mid + (1.0 - s_mid) * ease);
            let main = if down {
                Self::pill(bottom_new - height, height)
            } else {
                Self::pill(top_new, height)
            };
            let slide = d * (1.0 - p);
            let tail = if down {
                Self::pill(bottom_old + slide - height, height)
            } else {
                Self::pill(top_old + slide, height)
            };
            (main, Some((tail, 1.0 - ease)), true)
        }
    }
}

#[derive(Default)]
pub(super) struct InterfaceMotion {
    frame: MotionFrame,
    activity: ActivityMotion,
    controls: HashMap<ControlSlot, ControlTrack>,
    nav_indicator: NavTrack,
    nav_last_scroll: f32,
    segment_tracks: HashMap<usize, (usize, SlideTrack)>,
    page_signature: Option<(Option<usize>, String)>,
    page_enter: Option<Instant>,
    grip: Option<(usize, PointerMotion)>,
    scrollbars: [PointerMotion; 2],
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum ControlSlot {
    Navigation(usize),
    Content(usize),
}

struct ControlTrack {
    kind: std::mem::Discriminant<ControlKind>,
    action: controls::ControlId,
    label: String,
    hover: PointerMotion,
    press: Option<ScalarMotion>,
    disclosure: Option<ScalarMotion>,
    check: Option<ScalarMotion>,
    selection: Option<SelectionMotion>,
    slider: SliderMotion,
}

impl ControlTrack {
    fn label(control: &Control) -> &str {
        if let (ControlKind::Combo, Action::Dropdown(options)) = (control.kind, &control.action)
            && let Some((label, _, _)) = options.first()
        {
            return label;
        }
        &control.label
    }

    fn new(control: &Control) -> Self {
        Self {
            kind: std::mem::discriminant(&control.kind),
            action: control.id(),
            label: Self::label(control).into(),
            hover: PointerMotion::default(),
            press: None,
            disclosure: None,
            check: None,
            selection: None,
            slider: SliderMotion::default(),
        }
    }

    fn matches(&self, control: &Control) -> bool {
        self.kind == std::mem::discriminant(&control.kind)
            && self.action == control.id()
            && self.label == Self::label(control)
    }
}

fn track(
    motion: &mut Option<ScalarMotion>,
    to: f32,
    initial: f32,
    duration: Duration,
    input: &MotionInput,
    playing: &mut bool,
) -> Option<f32> {
    let (value, moving) = motion
        .get_or_insert_with(|| ScalarMotion::settled(initial))
        .retarget(to, input.now, input.enabled, duration);
    if moving || (value - to).abs() > 0.0001 {
        *playing = true;
        Some(value)
    } else {
        None
    }
}

impl InterfaceMotion {
    pub fn frame(&mut self, scene: &Scene, input: MotionInput) -> (&MotionFrame, bool) {
        let mut playing = false;
        self.frame.clear();
        let mut nav_index = 0;
        for (index, control) in scene.controls.iter().enumerate() {
            let navigation = matches!(
                control.kind,
                ControlKind::Tab(_) | ControlKind::Navigation(_)
            );
            // Content can change length without changing the tabs or sidebar items.
            let slot = if navigation {
                let slot = ControlSlot::Navigation(nav_index);
                nav_index += 1;
                slot
            } else {
                ControlSlot::Content(index)
            };
            let hoverable = control.enabled
                && matches!(
                    control.kind,
                    ControlKind::Button
                        | ControlKind::PrimaryButton
                        | ControlKind::Segment
                        | ControlKind::IconButton(_)
                        | ControlKind::QuietButton(_)
                        | ControlKind::Combo
                        | ControlKind::Checkbox
                        | ControlKind::RuleDisclosure { .. }
                        | ControlKind::SectionDisclosure { .. }
                        | ControlKind::Tab(_)
                        | ControlKind::Navigation(_)
                        | ControlKind::Caption
                );
            let disclosure = match control.kind {
                ControlKind::Combo | ControlKind::IconButton(_)
                    if matches!(control.action, Action::Dropdown(_)) =>
                {
                    let open = controls::dropdown_is_open(input.owner, control.bounds);
                    if open {
                        self.frame.open_dropdown = Some(index);
                    }
                    Some(open)
                }
                ControlKind::SectionDisclosure { .. } | ControlKind::RuleDisclosure { .. } => {
                    Some(control.selected)
                }
                _ => None,
            };
            let check = matches!(control.kind, ControlKind::Checkbox);
            let slider = matches!(control.kind, ControlKind::Slider(_));
            let row = matches!(control.kind, ControlKind::Row | ControlKind::ForwardRow);
            let selectable = navigation || row || matches!(control.kind, ControlKind::Segment);
            let hoverable = hoverable
                || (control.enabled
                    && matches!(
                        control.kind,
                        ControlKind::Toggle
                            | ControlKind::Slider(_)
                            | ControlKind::Row
                            | ControlKind::ForwardRow
                            | ControlKind::BackButton
                            | ControlKind::FooterLink
                            | ControlKind::ResourceTile(_)
                    ));
            if !hoverable && disclosure.is_none() && !check && !selectable {
                self.controls.remove(&slot);
                continue;
            }
            let current = self
                .controls
                .entry(slot)
                .or_insert_with(|| ControlTrack::new(control));
            if !current.matches(control) {
                *current = ControlTrack::new(control);
            }
            let mut style = ControlMotion::default();
            let (hover, transitioning) = current.hover.frame(
                hoverable && input.hover == Some(index),
                hoverable && input.pressed == Some(index),
                input.now,
                input.enabled && hoverable,
            );
            playing |= transitioning;
            style.hover = (transitioning || hover > 0.0).then_some(hover);
            let is_pressed = hoverable && input.pressed == Some(index);
            let press_target = f32::from(u8::from(is_pressed));
            if is_pressed || current.press.is_some() {
                let (press_value, press_moving) = current
                    .press
                    .get_or_insert_with(|| ScalarMotion::settled(0.0))
                    .retarget(press_target, input.now, input.enabled, PRESS_DURATION);
                playing |= press_moving;
                style.press = press_value;
                if !press_moving && press_target == 0.0 {
                    current.press = None;
                }
            }
            if let Some(open) = disclosure {
                let target = u8::from(open) as f32;
                style.disclosure = track(
                    &mut current.disclosure,
                    target,
                    target,
                    SETTINGS_DURATION,
                    &input,
                    &mut playing,
                );
            }
            if check {
                let target = u8::from(control.selected) as f32;
                style.check = track(
                    &mut current.check,
                    target,
                    target,
                    HOVER_DURATION,
                    &input,
                    &mut playing,
                );
            }
            if selectable {
                let selected = control.selected && control.enabled;
                let (fraction, transitioning) = current
                    .selection
                    .get_or_insert_with(|| SelectionMotion::settled(selected))
                    .frame(selected, input.now, input.enabled);
                playing |= transitioning;
                style.selection = transitioning.then_some(fraction);
            }
            if slider && control.enabled {
                let (thumb, transitioning) = current.slider.frame(
                    input.hover == Some(index),
                    input.pressed == Some(index),
                    input.now,
                    input.enabled,
                );
                playing |= transitioning;
                style.slider = Some(thumb);
            }
            if style.hover.is_some()
                || style.press > 0.0
                || style.disclosure.is_some()
                || style.check.is_some()
                || style.selection.is_some()
                || style.slider.is_some()
            {
                self.frame.controls.insert(index, style);
            }
        }
        self.controls.retain(|slot, state| match *slot {
            ControlSlot::Navigation(index) => index < nav_index,
            ControlSlot::Content(index) => scene
                .controls
                .get(index)
                .is_some_and(|control| state.matches(control)),
        });

        // WinUI sticky/elastic indicator for the sidebar navigation rail.
        if let Some((selected_nav_index, selected_nav)) = scene
            .controls
            .iter()
            .enumerate()
            .find(|(_, control)| matches!(control.kind, ControlKind::Navigation(_)) && control.selected && control.enabled)
        {
            let scroll_delta = scene.navigation_offset - self.nav_last_scroll;
            self.nav_last_scroll = scene.navigation_offset;
            if scroll_delta.abs() > 0.01 && self.nav_indicator.initialized {
                self.nav_indicator.from -= scroll_delta;
                self.nav_indicator.to -= scroll_delta;
            }
            let center_y = (selected_nav.bounds.top + selected_nav.bounds.bottom) * 0.5;
            let press = self.frame.controls.get(&selected_nav_index).map_or(0.0, |m| m.press);
            let height = (INDICATOR_HEIGHT - 2.0 * press).max(12.0);
            playing |= self.nav_indicator.frame(center_y, input.now, input.enabled, height);
            let (pill, tail, moving) = self.nav_indicator.sample(input.now, height);
            playing |= moving;
            let left = selected_nav.bounds.left + 3.0;
            let place = |rect: Rect| Rect::from_xywh(left, rect.top, 3.0, rect.bottom - rect.top);
            self.frame.nav_indicator = Some(place(pill));
            self.frame.nav_tail = tail.map(|(rect, alpha)| (place(rect), alpha));
        } else {
            self.nav_indicator = NavTrack::default();
        }

        // Subtle upward entrance when switching between settings pages or organizer tabs.
        let page_signature = if scene.navigation_viewport.is_some() {
            let active_nav = scene
                .controls
                .iter()
                .position(|c| matches!(c.kind, ControlKind::Navigation(_)) && c.selected);
            let title = scene
                .text
                .iter()
                .find(|(_, _, style)| *style == 3)
                .map_or("", |(_, text, _)| text.as_str());
            Some(((active_nav, title), false))
        } else {
            scene
                .controls
                .iter()
                .position(|c| matches!(c.kind, ControlKind::Tab(_)) && c.selected)
                .map(|active_tab| {
                    let has_native_inputs = scene.controls.iter().any(|c| {
                        matches!(c.action, Action::Classification(classification::Command::Input(_)))
                    });
                    ((Some(active_tab), ""), has_native_inputs)
                })
        };
        if let Some(((active_slot, title), has_native_inputs)) = page_signature {
            if let Some((prev_slot, prev_title)) = &mut self.page_signature {
                if *prev_slot != active_slot || prev_title != title {
                    *prev_slot = active_slot;
                    prev_title.clear();
                    prev_title.push_str(title);
                    self.segment_tracks.clear();
                    self.page_enter = (input.enabled && !has_native_inputs).then_some(input.now);
                }
            } else {
                self.page_signature = Some((active_slot, title.to_owned()));
            }
            if has_native_inputs {
                self.page_enter = None;
            }
            if let Some(started) = self.page_enter {
                if !input.enabled {
                    self.page_enter = None;
                } else {
                    let elapsed = input.now.saturating_duration_since(started);
                    if elapsed >= PAGE_ENTER_DURATION {
                        self.page_enter = None;
                    } else {
                        let t = (elapsed.as_secs_f32() / PAGE_ENTER_DURATION.as_secs_f32()).clamp(0.0, 1.0);
                        let inv = 1.0 - t;
                        let eased = 1.0 - inv * inv * inv;
                        self.frame.page_enter = Some((8.0 * (1.0 - eased), 0.55 + 0.45 * eased));
                        playing = true;
                    }
                }
            }
        }

        // Sliding horizontal pill for each segmented control track.
        for (track_index, track) in scene.segment_tracks.iter().enumerate() {
            let members = &scene.controls[track.members.clone()];
            if let Some(selected) = members.iter().rfind(|control| control.selected) {
                let count = members.len();
                let bounds = selected.bounds;
                let target = (bounds.left - track.bounds.left, bounds.right - bounds.left);
                let entry = self
                    .segment_tracks
                    .entry(track_index)
                    .or_insert_with(|| (count, SlideTrack::default()));
                if entry.0 != count {
                    *entry = (count, SlideTrack::default());
                }
                let ((offset_x, width), _, moving) = entry.1.frame(target, input.now, input.enabled);
                playing |= moving;
                self.frame.segment_pills.insert(
                    track_index,
                    Rect::from_xywh(
                        track.bounds.left + offset_x,
                        bounds.top,
                        width,
                        bounds.bottom - bounds.top,
                    ),
                );
            }
        }
        self.segment_tracks.retain(|index, _| self.frame.segment_pills.contains_key(index));
        if let Some(index) = scene.rule_grip_hover
            && self.grip.as_ref().is_none_or(|(old, _)| *old != index)
        {
            self.grip = Some((index, PointerMotion::default()));
        }
        if let Some((index, motion)) = &mut self.grip {
            let (hover, transitioning) = motion.frame(
                scene.rule_grip_hover == Some(*index),
                false,
                input.now,
                input.enabled,
            );
            playing |= transitioning;
            if transitioning || hover > 0.0 {
                self.frame.grip = Some((*index, hover));
            } else {
                self.grip = None;
            }
        }
        for (index, slot) in self.scrollbars.iter_mut().enumerate() {
            let (hover, transitioning) = slot.frame(
                input.scrollbar == Some(index),
                false,
                input.now,
                input.enabled,
            );
            self.frame.scrollbars[index] = hover;
            playing |= transitioning;
        }
        self.frame.activity = self
            .activity
            .frame(scene.activity.is_some(), input.now, input.enabled);
        playing |= self.frame.activity.is_some() && input.enabled;
        (&self.frame, playing)
    }
}

pub(super) fn scrollbar_at(scene: &Scene, x: f32, y: f32) -> Option<usize> {
    [
        (scene.scrollbar(), scene.viewport),
        (scene.navigation_scrollbar(), scene.navigation_viewport),
    ]
    .into_iter()
    .position(|(bar, viewport)| {
        bar.is_some()
            && viewport.is_some_and(|viewport| {
                contains(&viewport, x, y)
                    && x >= viewport.right - luciddesk_window::controls::Scrollbar::GUTTER
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_a_toggle_at_the_same_slot_starts_at_its_own_value() {
        let _sta = crate::pane::test_support::apartment();
        let now = Instant::now();
        let mut scene = Scene::empty(Backdrop::Mica, 16.0, 48.0);
        scene.toggle(Rect::from_xywh(10.0, 40.0, 46.0, 24.0), Action::CliEnabled(true), false, true);
        let mut tracks = ToggleMotions::default();
        assert!(!tracks.frame(&scene, now, true));
        scene.controls[0].action = Action::AutoCheckUpdates(false);
        scene.controls[0].selected = true;
        assert!(!tracks.frame(&scene, now, true));
        assert_eq!(tracks.positions.get(&0), Some(&1.0));
        scene.controls.clear();
        assert!(!tracks.frame(&scene, now, true));
        assert!(tracks.positions.is_empty() && tracks.tracks.is_empty());
    }

    #[test]
    fn controls_transition_then_settle_without_system_animation() {
        let _sta = crate::pane::test_support::apartment();
        let device = windows_canvas::GpuDevice::new_warp().unwrap();
        let target = canvas::Offscreen::new(&device, 640, 400).unwrap();
        let painter = Painter::new().unwrap();
        let mut scene = Scene::empty(Backdrop::Mica, 16.0, 48.0);
        for (kind, top, label) in [
            (
                ControlKind::SectionDisclosure { summary_width: 0.0 },
                64.0,
                "Skipped icons",
            ),
            (ControlKind::Checkbox, 112.0, "Regular expression"),
            (ControlKind::Slider(Slider::linear(50.0, 100.0)), 160.0, ""),
        ] {
            scene.control(
                kind,
                Rect::from_xywh(32.0, top, 240.0, 32.0),
                label,
                Action::Page(0),
                false,
            );
        }
        let start = Instant::now();
        let entered = start + SETTINGS_DURATION;
        let input = |now, enabled| MotionInput {
            owner: std::ptr::null_mut(),
            hover: Some(0),
            pressed: (now >= entered).then_some(2),
            scrollbar: Some(0),
            now,
            enabled,
        };
        let mut motion = InterfaceMotion::default();
        motion.frame(&scene, input(start, true));
        scene.controls[0].selected = true;
        scene.controls[1].selected = true;
        scene.activity = Some(Rect::from_xywh(280.0, 64.0, 32.0, 32.0));
        motion.frame(&scene, input(entered, true));

        let midway = entered + HOVER_DURATION / 2;
        let (frame, playing) = motion.frame(&scene, input(midway, true));
        assert!(playing);
        assert!(
            frame.controls[&0]
                .disclosure
                .is_some_and(|value| value > 0.0 && value < 1.0)
        );
        assert!(
            frame.controls[&1]
                .check
                .is_some_and(|value| value > 0.0 && value < 1.0)
        );
        assert!(frame.activity.is_some_and(|phase| phase > 0.0));
        assert!(frame.controls[&2].slider.is_some_and(
            |thumb| (8.0..9.5).contains(&thumb.outer) && (4.0..5.0).contains(&thumb.inner)
        ));
        for dark in [false, true] {
            painter
                .paint_animated(
                    &target.target,
                    &scene,
                    640.0,
                    400.0,
                    1.0,
                    dark,
                    false,
                    Some(0),
                    None,
                    &HashMap::new(),
                    &frame,
                    false,
                )
                .unwrap();
            assert!(!target.pixels().unwrap().is_empty());
        }

        let (settled, playing) = motion.frame(&scene, input(midway, false));
        assert!(!playing);
        assert_eq!(settled.controls[&0].disclosure, None);
        assert_eq!(settled.scrollbars, [1.0, 0.0]);
        assert_eq!(settled.activity, Some(0.0));
    }

    #[test]
    fn replacing_content_does_not_animate_it_or_reset_navigation_feedback() {
        let _sta = crate::pane::test_support::apartment();
        let mut scene = Scene::empty(Backdrop::Mica, 16.0, 48.0);
        let bounds = Rect::from_xywh(32.0, 64.0, 200.0, 36.0);
        scene.control(
            ControlKind::Navigation(""),
            bounds,
            "General",
            Action::Page(1),
            true,
        );
        scene.control(
            ControlKind::Navigation(""),
            bounds,
            "Appearance",
            Action::Page(2),
            false,
        );
        let mut motion = InterfaceMotion::default();
        let start = Instant::now();
        let input = |now| MotionInput {
            owner: std::ptr::null_mut(),
            hover: None,
            pressed: None,
            scrollbar: None,
            now,
            enabled: true,
        };
        assert!(!motion.frame(&scene, input(start)).1);

        scene.control(
            ControlKind::Button,
            bounds,
            "New result",
            Action::Update,
            false,
        );
        scene.controls.rotate_right(1);
        assert!(!motion.frame(&scene, input(start)).1);

        scene.controls[1].selected = false;
        scene.controls[2].selected = true;
        assert!(motion.frame(&scene, input(start)).1);
        let (frame, playing) = motion.frame(&scene, input(start + SETTINGS_DURATION / 2));
        assert!(playing && !frame.controls.contains_key(&0));
        for index in [1, 2] {
            assert!(
                frame.controls[&index]
                    .selection
                    .is_some_and(|progress| progress > 0.0 && progress < 1.0)
            );
        }
        assert!(!motion.frame(&scene, input(start + SETTINGS_DURATION)).1);
    }

    #[test]
    fn toggle_press_nav_indicator_segment_pill_and_page_enter_animate_and_settle() {
        let _sta = crate::pane::test_support::apartment();
        let mut scene = Scene::empty(Backdrop::Mica, 220.0, 40.0);
        scene.navigation_viewport = Some(Rect::from_xywh(0.0, 40.0, 200.0, 500.0));
        scene.text(Rect::from_xywh(220.0, 60.0, 200.0, 32.0), "Theme", 3);
        scene.control(
            ControlKind::Navigation(""),
            Rect::from_xywh(8.0, 48.0, 180.0, 36.0),
            "Theme",
            Action::Page(0),
            true,
        );
        scene.control(
            ControlKind::Navigation(""),
            Rect::from_xywh(8.0, 86.0, 180.0, 36.0),
            "General",
            Action::Page(1),
            false,
        );
        let track = Rect::from_xywh(220.0, 120.0, 206.0, 32.0);
        scene.segment_tracks.push(super::SegmentTrack { bounds: track, members: 2..4 });
        scene.control(
            ControlKind::Segment,
            Rect::from_xywh(223.0, 123.0, 100.0, 26.0),
            "Auto",
            Action::Page(0),
            true,
        );
        scene.control(
            ControlKind::Segment,
            Rect::from_xywh(323.0, 123.0, 100.0, 26.0),
            "Dark",
            Action::Page(0),
            false,
        );
        scene.control(
            ControlKind::Toggle,
            Rect::from_xywh(220.0, 170.0, 40.0, 20.0),
            "",
            Action::Page(0),
            false,
        );

        let mut motion = InterfaceMotion::default();
        let start = Instant::now();
        let input = |now, hover, pressed, enabled| MotionInput {
            owner: std::ptr::null_mut(),
            hover,
            pressed,
            scrollbar: None,
            now,
            enabled,
        };
        let (initial, playing) = motion.frame(&scene, input(start, None, None, true));
        assert!(!playing);
        assert!(initial.nav_indicator.is_some());
        assert_eq!(initial.segment_pills[&0].left, 223.0);
        assert!(initial.page_enter.is_none());

        // Press toggle & switch active segment.
        scene.controls[2].selected = false;
        scene.controls[3].selected = true;
        let _ = motion.frame(&scene, input(start, Some(4), Some(4), true));
        let mid = start + PRESS_DURATION / 2;
        let (frame, playing) = motion.frame(&scene, input(mid, Some(4), Some(4), true));
        assert!(playing);
        assert!(frame.controls[&4].press > 0.0 && frame.controls[&4].press < 1.0);
        assert!(frame.segment_pills[&0].left > 223.0 && frame.segment_pills[&0].left < 323.0);
        let (settled, _) = motion.frame(&scene, input(start + SLIDE_DURATION, None, None, true));
        assert!((settled.segment_pills[&0].left - 323.0).abs() < 0.01);

        // Switch page: WinUI indicator stretches across rows, then snaps with a fading tail.
        let t_switch = start + Duration::from_secs(1);
        scene.controls[0].selected = false;
        scene.controls[1].selected = true;
        scene.text[0].1 = "General".into();
        let (at_switch, playing) = motion.frame(&scene, input(t_switch, None, None, true));
        assert!(playing);
        assert!(at_switch.page_enter.is_some_and(|(dy, op)| dy > 7.5 && op < 0.6));
        let (mid_switch, playing) =
            motion.frame(&scene, input(t_switch + SLIDE_DURATION / 2, None, None, true));
        assert!(playing);
        let pill = mid_switch.nav_indicator.unwrap();
        assert!(pill.bottom - pill.top > 16.0 && pill.top < 59.0 && pill.bottom > 74.0);
        assert!(mid_switch.nav_tail.is_none());
        assert!(mid_switch.page_enter.is_some_and(|(dy, op)| dy > 0.0 && dy < 8.0 && op > 0.55 && op < 1.0));
        let t_morph = t_switch + Duration::from_millis(300);
        let (morph, playing) = motion.frame(&scene, input(t_morph, None, None, true));
        assert!(playing);
        let pill = morph.nav_indicator.unwrap();
        assert!((pill.bottom - 112.0).abs() < 0.01 && pill.top < 96.0);
        let (tail, opacity) = morph.nav_tail.unwrap();
        assert!(opacity > 0.0 && opacity < 1.0 && tail.bottom - tail.top > 16.0);
        let (done, playing) = motion.frame(&scene, input(t_switch + NAV_DURATION, None, None, true));
        assert!(!playing);
        assert!(done.page_enter.is_none() && done.nav_tail.is_none());
        let pill = done.nav_indicator.unwrap();
        assert!(((pill.bottom - pill.top) - 16.0).abs() < 0.01 && (pill.top - 96.0).abs() < 0.01);

        // Reduced motion disables entrance and settles immediately.
        let t_reduced = t_switch + Duration::from_secs(1);
        scene.controls[0].selected = true;
        scene.controls[1].selected = false;
        scene.text[0].1 = "Theme".into();
        let (instant, playing) = motion.frame(&scene, input(t_reduced, None, None, false));
        assert!(!playing);
        assert!(instant.page_enter.is_none());
    }

    #[test]
    fn organizer_tab_switch_animates_page_enter_except_with_native_inputs() {
        let _sta = crate::pane::test_support::apartment();
        let mut scene = Scene::empty(Backdrop::Mica, 24.0, 108.0);
        scene.control(
            ControlKind::Tab(""),
            Rect::from_xywh(24.0, 60.0, 100.0, 32.0),
            "Organize",
            Action::Page(0),
            true,
        );
        scene.control(
            ControlKind::Tab(""),
            Rect::from_xywh(132.0, 60.0, 100.0, 32.0),
            "Rules",
            Action::Page(1),
            false,
        );
        let mut motion = InterfaceMotion::default();
        let start = Instant::now();
        let input = |now| MotionInput {
            owner: std::ptr::null_mut(),
            hover: None,
            pressed: None,
            scrollbar: None,
            now,
            enabled: true,
        };
        let (initial, playing) = motion.frame(&scene, input(start));
        assert!(!playing);
        assert!(initial.page_enter.is_none());

        // Switching from Organize to Rules triggers page_enter and settles cleanly.
        let t_switch = start + Duration::from_secs(1);
        scene.controls[0].selected = false;
        scene.controls[1].selected = true;
        let (at_switch, playing) = motion.frame(&scene, input(t_switch));
        assert!(playing);
        assert!(at_switch.page_enter.is_some_and(|(dy, op)| dy > 7.5 && op < 0.6));
        let (done, _) = motion.frame(&scene, input(t_switch + PAGE_ENTER_DURATION));
        assert!(done.page_enter.is_none());
        let (_, playing) = motion.frame(&scene, input(t_switch + SLIDE_DURATION));
        assert!(!playing);

        // Switching when native EDIT inputs exist suppresses page_enter so Win32 child windows do not lag.
        let t_edit = t_switch + Duration::from_secs(1);
        scene.controls[0].selected = true;
        scene.controls[1].selected = false;
        scene.control(
            ControlKind::Button,
            Rect::from_xywh(24.0, 140.0, 240.0, 32.0),
            "",
            Action::Classification(classification::Command::Input(classification::Field::Keyword)),
            false,
        );
        let (with_input, _) = motion.frame(&scene, input(t_edit));
        assert!(with_input.page_enter.is_none());
    }
}
