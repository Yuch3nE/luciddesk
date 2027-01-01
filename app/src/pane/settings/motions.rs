//! Connect scene controls to their animation state.
use super::*;
use crate::pane::animation::SETTINGS_DURATION;
use luciddesk_ui::controls::motion::{
    ActivityMotion, ControlAnimator, ControlMotion, ControlTargets, NavigationMotion, PointerMotion,
    PointerState, ScalarMotion, SegmentMotion,
};
use std::time::{Duration, Instant};

const PAGE_ENTER_DURATION: Duration = Duration::from_millis(135);
const BRAND_ENTER: Duration = Duration::from_millis(400);
const BRAND_HOVER: Duration = Duration::from_millis(320);
// Window-local timer. Only arm on the transition to active, so frequent
// pointer messages cannot continuously postpone a pending animation tick.
#[derive(Default)]
pub(super) struct FrameTimer {
    running: bool,
}

impl FrameTimer {
    pub fn sync(&mut self, hwnd: windows_sys::Win32::Foundation::HWND, active: bool) -> bool {
        let active = active && visibility::drawable(hwnd);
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
    tracks: Vec<(Control, ToggleMotion)>,
    pub positions: HashMap<usize, f32>,
}

/// Animates conditional setting blocks (expand/collapse height + fade) per page.
#[derive(Default)]
pub(super) struct RevealMotions {
    page: Option<usize>,
    tracks: HashMap<&'static str, (ScalarMotion, f32)>,
    seen: Vec<&'static str>,
    now: Option<Instant>,
    enabled: bool,
    playing: bool,
}

#[derive(Clone, Copy)]
struct ActiveReveal {
    ptr: *mut RevealMotions,
    readonly: bool,
}

thread_local! {
    static ACTIVE_REVEAL: std::cell::Cell<Option<ActiveReveal>> = const { std::cell::Cell::new(None) };
}

impl RevealMotions {
    pub fn clear(&mut self) {
        self.page = None;
        self.tracks.clear();
        self.seen.clear();
        self.playing = false;
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Evaluate conditional blocks during a paint/layout rebuild, advancing animations.
    pub fn scope<R>(
        &mut self,
        page: usize,
        now: Instant,
        enabled: bool,
        build: impl FnOnce() -> R,
    ) -> R {
        if self.page != Some(page) {
            self.page = Some(page);
            self.tracks.clear();
        }
        self.seen.clear();
        self.now = Some(now);
        self.enabled = enabled;
        self.playing = false;
        let previous = ACTIVE_REVEAL.replace(Some(ActiveReveal {
            ptr: std::ptr::from_mut(self),
            readonly: false,
        }));
        struct Guard(Option<ActiveReveal>);
        impl Drop for Guard {
            fn drop(&mut self) {
                ACTIVE_REVEAL.set(self.0.take());
            }
        }
        let _guard = Guard(previous);
        let result = build();
        self.tracks.retain(|key, _| self.seen.contains(key));
        result
    }

    /// Sample the last painted reveal progress without starting or advancing animations.
    pub fn sample_scope<R>(&self, build: impl FnOnce() -> R) -> R {
        let previous = ACTIVE_REVEAL.replace(Some(ActiveReveal {
            ptr: std::ptr::from_ref(self).cast_mut(),
            readonly: true,
        }));
        struct Guard(Option<ActiveReveal>);
        impl Drop for Guard {
            fn drop(&mut self) {
                ACTIVE_REVEAL.set(self.0.take());
            }
        }
        let _guard = Guard(previous);
        build()
    }

    pub fn progress(key: &'static str, visible: bool) -> f32 {
        let target = f32::from(u8::from(visible));
        let Some(active) = ACTIVE_REVEAL.get() else {
            return target;
        };
        if active.readonly {
            let motions = unsafe { &*active.ptr };
            return motions.tracks.get(key).map_or(target, |(_, value)| *value);
        }
        let motions = unsafe { &mut *active.ptr };
        if !motions.seen.contains(&key) {
            motions.seen.push(key);
        }
        let now = motions.now.unwrap_or_else(Instant::now);
        let enabled = motions.enabled;
        let (motion, last) = motions
            .tracks
            .entry(key)
            .or_insert_with(|| (ScalarMotion::settled(target), target));
        let (value, moving) = motion.retarget(target, now, enabled, SETTINGS_DURATION);
        *last = value;
        if moving || (value - target).abs() > 0.0001 {
            motions.playing = true;
        }
        value
    }
}

impl ToggleMotions {
    pub fn clear(&mut self) {
        self.tracks.clear();
        self.positions.clear();
    }

    pub fn frame(&mut self, scene: &Scene, now: Instant, enabled: bool) -> bool {
        self.positions.clear();
        let mut playing = false;
        // A reset button may shift control indices without changing the order of switches.
        let switches = scene.controls.iter().enumerate().filter(|(_, c)| c.is_toggle());
        for (slot, (index, control)) in switches.enumerate() {
            let to = f32::from(u8::from(control.selected));
            let settled = || (control.clone(), ToggleMotion::settled(to, now));
            if slot == self.tracks.len() {
                self.tracks.push(settled());
            } else if !self.tracks[slot].0.same_toggle(control) {
                self.tracks[slot] = settled();
            }
            let value = self.tracks[slot].1.retarget(to, now, enabled);
            playing |= (value - to).abs() > 0.0001;
            self.positions.insert(index, value);
        }
        self.tracks.truncate(self.positions.len());
        playing
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct BrandFrame {
    pub slide: [f32; 3],
    pub hover: f32,
    pub sweep: Option<f32>,
}

#[derive(Default)]
struct BrandMotion {
    entered: Option<Instant>,
    hovered_at: Option<Instant>,
    hover: ScalarMotion,
}

impl Scene {
    fn visible_art(&self) -> Option<Rect> {
        let mut art = self.hero_banner?;
        art.left = art.right - self.brand_art_width;
        if let Some(view) = self.viewport {
            art.top = art.top.max(view.top);
            art.bottom = art.bottom.min(view.bottom);
        }
        (art.right > art.left && art.bottom > art.top).then_some(art)
    }
}

#[derive(Default)]
pub(super) struct MotionFrame {
    pub brand: BrandFrame,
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
pub(super) struct InterfaceMotion {
    frame: MotionFrame,
    brand: Option<BrandMotion>,
    pub brand_pointer: Option<(f32, f32)>,
    activity: ActivityMotion,
    controls: HashMap<ControlSlot, ControlTrack>,
    nav_indicator: NavigationMotion,
    segment_tracks: HashMap<usize, SegmentMotion>,
    page_signature: Option<(PageSlot, String)>,
    page_enter: Option<Instant>,
    grip: Option<(usize, PointerMotion)>,
    scrollbars: [PointerMotion; 2],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PageSlot {
    Navigation(Option<usize>),
    Tab(usize),
    RuleEditor,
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
    animation: ControlAnimator,
}

impl ControlTrack {
    fn label(control: &Control) -> &str {
        // A slider's changing readout must not restart its thumb animation.
        if matches!(control.kind, ControlKind::Slider(_)) {
            return "";
        }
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
            animation: ControlAnimator::default(),
        }
    }

    fn matches(&self, control: &Control) -> bool {
        self.kind == std::mem::discriminant(&control.kind)
            && self.action == control.id()
            && self.label == Self::label(control)
    }
}

impl InterfaceMotion {
    pub fn over_brand(&self, scene: &Scene) -> bool {
        self.brand_pointer.is_some_and(|(x, y)| scene.visible_art().is_some_and(|r| contains(&r, x, y)))
    }

    fn animate_brand(&mut self, scene: &Scene, now: Instant, enabled: bool) -> bool {
        self.frame.brand = BrandFrame::default();
        if scene.hero_banner.is_none() {
            self.brand = None;
            self.brand_pointer = None;
            return false;
        }
        let hovered = self.over_brand(scene);
        let state = self.brand.get_or_insert_with(|| BrandMotion { entered: Some(now), ..Default::default() });
        if !enabled || scene.visible_art().is_none() {
            *state = BrandMotion::default();
            return false;
        }
        let (hover, moving) = state.hover.retarget(if hovered { 1.0 } else { 0.0 }, now, true, BRAND_HOVER);
        self.frame.brand.hover = hover;
        if hovered {
            let elapsed = now.saturating_duration_since(*state.hovered_at.get_or_insert(now));
            if elapsed < BRAND_HOVER {
                self.frame.brand.sweep = Some(elapsed.as_secs_f32() / BRAND_HOVER.as_secs_f32());
            }
        } else {
            state.hovered_at = None;
        }
        if let Some(start) = state.entered {
            let elapsed = now.saturating_duration_since(start);
            if elapsed < BRAND_ENTER {
                // Three 300 ms slides, staggered by 50 ms.
                let t = elapsed.as_secs_f32();
                self.frame.brand.slide = [0.0, 0.05, 0.10].map(|delay| (1.0 - (t - delay) / 0.30).clamp(0.0, 1.0).powi(3));
                return true;
            }
            state.entered = None;
        }
        moving || self.frame.brand.sweep.is_some()
    }

    pub fn frame(&mut self, scene: &Scene, input: MotionInput) -> (&MotionFrame, bool) {
        self.frame.clear();
        let mut playing = self.animate_brand(scene, input.now, input.enabled);
        let mut nav_index = 0;
        let mut rule_editor = false;
        for (index, control) in scene.controls.iter().enumerate() {
            rule_editor |= matches!(control.action, Action::Classification(classification::Command::Input(_)));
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
                        | ControlKind::Toggle
                        | ControlKind::Slider(_)
                        | ControlKind::Row
                        | ControlKind::BackButton
                        | ControlKind::FooterLink
                        | ControlKind::ResetPill
                        | ControlKind::ResourceTile(_)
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
            let row = matches!(control.kind, ControlKind::Row);
            let selectable = navigation || row || matches!(control.kind, ControlKind::Segment);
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
            let targets = ControlTargets {
                pointer: hoverable.then_some(PointerState {
                    hovered: input.hover == Some(index),
                    pressed: input.pressed == Some(index),
                }),
                disclosure,
                checked: check.then_some(control.selected),
                selected: selectable.then_some(control.selected && control.enabled),
                slider,
            };
            let (style, moving) = current.animation.frame(targets, input.now, input.enabled);
            playing |= moving;
            if let Some(style) = style {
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
            let press = self.frame.controls.get(&selected_nav_index).map_or(0.0, |m| m.press);
            let (shape, moving) = self.nav_indicator.frame(
                selected_nav.bounds, scene.navigation_offset, press, input.now, input.enabled,
            );
            playing |= moving;
            self.frame.nav_indicator = Some(shape.pill);
            self.frame.nav_tail = shape.tail;
        } else {
            self.nav_indicator = NavigationMotion::default();
        }

        // The rules overview and editor share a navigation item and page title.
        let page_signature = if rule_editor {
            Some((PageSlot::RuleEditor, ""))
        } else if scene.navigation_viewport.is_some() {
            let active_nav = scene
                .controls
                .iter()
                .position(|c| matches!(c.kind, ControlKind::Navigation(_)) && c.selected);
            let title = scene
                .text
                .iter()
                .find(|(_, _, style)| *style == 3)
                .map_or("", |(_, text, _)| text.as_str());
            Some((PageSlot::Navigation(active_nav), title))
        } else {
            scene
                .controls
                .iter()
                .position(|c| matches!(c.kind, ControlKind::Tab(_)) && c.selected)
                .map(|tab| (PageSlot::Tab(tab), ""))
        };
        if let Some((active_slot, title)) = page_signature {
            if let Some((prev_slot, prev_title)) = &mut self.page_signature {
                if *prev_slot != active_slot || prev_title != title {
                    *prev_slot = active_slot;
                    prev_title.clear();
                    prev_title.push_str(title);
                    self.segment_tracks.clear();
                    self.page_enter = input.enabled.then_some(input.now);
                }
            } else {
                self.page_signature = Some((active_slot, title.to_owned()));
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
            if let Some(selected) = members.iter().rfind(|control| control.selected && control.enabled) {
                let (pill, moving) = self.segment_tracks.entry(track_index).or_default().frame(
                    track.bounds, selected.bounds, members.len(), input.now, input.enabled,
                );
                playing |= moving;
                self.frame.segment_pills.insert(track_index, pill);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_motion_stops_when_hidden_disabled_or_interrupted() {
        let mut scene = Scene::empty(Backdrop::Mica, 16.0, 0.0);
        let mut motion = InterfaceMotion::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let card = Rect::from_xywh(16.0, 20.0, 660.0, 104.0);
        scene.hero_banner = Some(card);
        assert!(!motion.animate_brand(&scene, start, true)); // no room for the artwork
        scene.brand_art_width = 250.0;
        motion.brand_pointer = Some((120.0, 60.0));
        assert!(!motion.over_brand(&scene));
        motion.brand_pointer = Some((580.0, 60.0));
        assert!(motion.animate_brand(&scene, at(10), true));
        motion.brand_pointer = None;
        assert!(motion.animate_brand(&scene, at(80), true));
        let reversing = motion.frame.brand.hover;
        assert!(reversing > 0.0 && reversing < 1.0 && motion.frame.brand.sweep.is_none());
        motion.brand_pointer = Some((580.0, 60.0));
        assert!(motion.animate_brand(&scene, at(80), true));
        assert!((motion.frame.brand.hover - reversing).abs() < f32::EPSILON);
        scene.viewport = Some(Rect::from_xywh(0.0, 130.0, 720.0, 240.0));
        assert!(!motion.over_brand(&scene));
        assert!(!motion.animate_brand(&scene, at(90), true));
        scene.viewport = None;
        assert!(!motion.animate_brand(&scene, at(100), false));
        assert!(motion.frame.brand.sweep.is_none() && motion.frame.brand.hover.abs() < f32::EPSILON);
        scene.hero_banner = None;
        assert!(!motion.animate_brand(&scene, at(110), true));
        assert!(motion.brand_pointer.is_none());
        scene.hero_banner = Some(card);
        assert!(motion.animate_brand(&scene, at(120), true));
        assert!(!motion.animate_brand(&scene, at(130), false));
        assert!(!motion.animate_brand(&scene, at(140), true));
    }

    #[test]
    fn reset_button_insertion_and_removal_preserve_switch_motion() {
        use crate::pane::animation::TOGGLE_DURATION;
        let _sta = crate::pane::test_support::apartment();
        let now = Instant::now();
        let mut scene = Scene::empty(Backdrop::Mica, 16.0, 48.0);
        let bounds = Rect::from_xywh(240.0, 40.0, 46.0, 24.0);
        let mut tracks = ToggleMotions::default();
        scene.toggle(bounds, Action::CliEnabled(true), false, true);
        assert!(!tracks.frame(&scene, now, true));
        scene.controls.clear();
        scene.control(ControlKind::ResetPill, Rect::from_xywh(80.0, 40.0, 80.0, 20.0),
            "Use global", Action::Page(0), false);
        scene.toggle(bounds, Action::CliEnabled(false), true, true);
        assert!(tracks.frame(&scene, now, true));
        let halfway = now + TOGGLE_DURATION / 2;
        assert!(tracks.frame(&scene, halfway, true));
        let progress = tracks.positions[&1];
        assert!(progress > 0.0 && progress < 1.0);
        scene.controls.remove(0);
        assert!(tracks.frame(&scene, halfway, true));
        assert_eq!(tracks.positions[&0], progress);
        assert!(!tracks.positions.contains_key(&1));
        assert!(!tracks.frame(&scene, now + TOGGLE_DURATION, true));
        assert_eq!(tracks.positions[&0], 1.0);
    }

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
        let device = crate::pane::native_graphics::GpuDevice::new_warp().unwrap();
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
            (ControlKind::Slider(Slider::linear(50.0, 100.0)), 160.0, "50%"),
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

        scene.controls[2].label = "100%".into();
        let midway = entered + ControlAnimator::CHECK_DURATION / 2;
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
        let mid = start + ControlAnimator::PRESS_DURATION / 2;
        let (frame, playing) = motion.frame(&scene, input(mid, Some(4), Some(4), true));
        assert!(playing);
        assert!(frame.controls[&4].press > 0.0 && frame.controls[&4].press < 1.0);
        assert!(frame.segment_pills[&0].left > 223.0 && frame.segment_pills[&0].left < 323.0);
        let (settled, _) = motion.frame(&scene, input(start + SETTINGS_DURATION, None, None, true));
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
            motion.frame(&scene, input(t_switch + SETTINGS_DURATION / 2, None, None, true));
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
        scene.navigation_viewport = Some(Rect::from_xywh(0.0, 40.0, 200.0, 70.0));
        let mut offset = 12.0;
        scene.scroll_navigation(&mut offset);
        let (scrolled, _) = motion.frame(&scene, input(t_morph, None, None, true));
        let (scrolled_tail, alpha) = scrolled.nav_tail.unwrap();
        assert_eq!(alpha, opacity);
        assert!((scrolled_tail.top + offset - tail.top).abs() < 0.01);
        assert!((scrolled.nav_indicator.unwrap().top + offset - pill.top).abs() < 0.01);
        let (done, playing) = motion.frame(&scene, input(t_switch + NavigationMotion::DURATION, None, None, true));
        assert!(!playing);
        assert!(done.page_enter.is_none() && done.nav_tail.is_none());
        let pill = done.nav_indicator.unwrap();
        assert!(((pill.bottom - pill.top) - 16.0).abs() < 0.01 && (pill.top + offset - 96.0).abs() < 0.01);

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
    fn organizer_tabs_and_rule_editor_animate_on_entry() {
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
        let (_, playing) = motion.frame(&scene, input(t_switch + SETTINGS_DURATION));
        assert!(!playing);

        // Entering the editor on the same tab is also a page change.
        let t_edit = t_switch + Duration::from_secs(1);
        scene.control(
            ControlKind::Button,
            Rect::from_xywh(24.0, 140.0, 240.0, 32.0),
            "",
            Action::Classification(classification::Command::Input(classification::Field::Keyword)),
            false,
        );
        let (with_input, _) = motion.frame(&scene, input(t_edit));
        assert!(with_input.page_enter.is_some());
    }
}
