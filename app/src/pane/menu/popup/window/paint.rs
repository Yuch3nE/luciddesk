//! Compositing, reveal and hover animation for one popup.
use super::{Input, Slide, Visuals, Window};
use crate::pane::{
    composition::Surface,
    dropdown,
    menu::{
        CORNER_RADIUS,
        popup::{Content, HOVER_TIMER, Level, PopupFrame, REVEAL_TIMER, SUBMENU_SLIDE_MS, SUBMENU_SLIDE_TIMER},
        submenu_slide_offset,
    },
    render::FlyoutFrame,
    theme,
    window::{WindowShape, common},
};
use luciddesk_ui::controls::motion::{PointerMotion, ScalarMotion};
use luciddesk_window::composition::FirstFrame;
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT},
    UI::WindowsAndMessaging::{KillTimer, SetTimer, USER_TIMER_MINIMUM},
};

// The renderer reads contiguous opacity values. Keep the corresponding
// motion state on the popup and advance only the visible rows.
pub(super) struct Highlights {
    current_item: Option<usize>,
    row_motion: Vec<PointerMotion>,
    rows: Vec<f32>,
    action_motion: Vec<PointerMotion>,
    actions: Vec<f32>,
    timer_running: bool,
}

impl Highlights {
    fn new(level: &Level, content: &Content, selected: Option<usize>) -> Self {
        let rows = level.entries.rows();
        let current_item = content.picker().and_then(|popup| popup.model.current);
        let mut row_motion: Vec<_> = (0..rows.len()).map(|_| PointerMotion::default()).collect();
        if let Some(i) = selected.filter(|&i| Some(i) != current_item) {
            let _ = row_motion[i].frame(true, false, Instant::now(), false);
        }
        let actions = level.action_bar.as_ref().map_or(0, |bar| bar.buttons.len());
        Self {
            current_item,
            row_motion,
            rows: vec![0.0; rows.len()],
            action_motion: (0..actions).map(|_| PointerMotion::default()).collect(),
            actions: vec![0.0; actions],
            timer_running: false,
        }
    }

    fn update(
        &mut self,
        hwnd: HWND,
        level: &Level,
        content: &mut Content,
        input: &Input,
        dismissing: bool,
    ) {
        let animate = level.animate;
        let now = Instant::now();
        let mut hovering = content
            .picker_mut()
            .is_some_and(|popup| popup.model.scroll.frame(now, animate));
        let visible = content.picker().map_or_else(
            || input.metrics.visible(level.entries.rows()),
            |popup| popup.model.range(),
        );
        let focused_row = input.row();
        let focused_action = input.action();
        for i in visible {
            let (value, moving) = self.row_motion[i].frame(
                focused_row == Some(i) && (input.pointer_selected || self.current_item != Some(i)),
                false,
                now,
                animate,
            );
            hovering |= moving;
            self.rows[i] = value;
        }
        for (i, motion) in self.action_motion.iter_mut().enumerate() {
            let (value, moving) = motion.frame(focused_action == Some(i), false, now, animate);
            hovering |= moving;
            self.actions[i] = value;
        }
        if !dismissing && hovering != self.timer_running {
            unsafe {
                self.timer_running =
                    hovering && SetTimer(hwnd, HOVER_TIMER, USER_TIMER_MINIMUM, None) != 0;
                if !self.timer_running {
                    KillTimer(hwnd, HOVER_TIMER);
                }
            }
        }
    }
}

impl Visuals {
    pub(super) fn new(
        level: &Level,
        content: &Content,
        selected: Option<usize>,
        downlevel: bool,
    ) -> Self {
        let bounds = level.bounds;
        let slide_offset = submenu_slide_offset(
            level.parent_row,
            bounds.top,
            bounds.bottom - bounds.top,
            level.file_menu,
            level.animate,
        );
        // The root displays its complete shadow immediately. Only a cascade slides.
        let fade_in = level.animate && !level.file_menu && content.picker().is_none();
        let opacity = if fade_in || slide_offset.is_some() {
            0.0
        } else {
            1.0
        };
        Self {
            surface: None,
            shape: WindowShape::default(),
            shadow: level.appearance.backdrop.text_shadow(),
            dark: theme::is_dark(level.appearance.theme),
            prepare_first_frame: downlevel,
            opacity,
            fade: ScalarMotion::settled(opacity),
            slide: slide_offset.map_or(Slide::Idle, Slide::Pending),
            reveal: if level.animate && content.picker().is_some() {
                0.0
            } else {
                1.0
            },
            painted_band: 0..0,
            dismissing: false,
            highlights: Highlights::new(level, content, selected),
        }
    }
}

impl Window {
    pub(super) fn paint(&mut self, hwnd: HWND) -> windows::core::Result<()> {
        let level = &self.level;
        let owner = level.owner;
        let rows = level.entries.rows();
        let action_bar = &level.action_bar;
        let metrics = self.input.metrics;
        let scale = level.screen.scale();
        let bounds = level.bounds;
        let (width, height) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            BeginPaint(hwnd, &raw mut paint);
            EndPaint(hwnd, &raw const paint);
        }
        if let Some(old) = self.visual.surface.take_if(|s| !s.is_current()) {
            old.retire();
            if matches!(*level.first_frame.borrow(), PopupFrame::Committing(_)) {
                *level.first_frame.borrow_mut() = PopupFrame::AwaitingPaint;
            }
        }
        let first_frame = self.visual.surface.is_none();
        let window = windows::Win32::Foundation::HWND(hwnd);
        let backdrop = level.appearance.backdrop;
        let dark = self.visual.dark;
        let value = match &mut self.visual.surface {
            Some(surface) => surface,
            slot @ None => {
                if let Some(popup) = self.content.picker_mut() {
                    popup.watch_owner(owner, hwnd)?;
                }
                slot.insert(Surface::new_flyout_with_glass(
                    window, self.visual.opacity, backdrop.floating_glass(),
                )?)
            }
        };
        value.theme(window, dark);
        let material = backdrop.resolve(dark);
        value.material(window, material)?;
        if first_frame && metrics.win11 {
            value.inset_file_menu_material(width as u32, height as u32, scale);
        }
        let Some(target) = value.try_begin_frame(width as u32, height as u32)? else {
            return Ok(());
        };
        // Resizing selects the corner mask or its geometric fallback.
        if let Some(popup) = self.content.picker() {
            value.reveal(&popup.band(self.visual.reveal))?;
        }
        self.visual.shape.update(
            hwnd,
            width,
            height,
            value.fallback_corner_radius(CORNER_RADIUS),
            scale,
        );
        self.visual.highlights.update(
            hwnd,
            level,
            &mut self.content,
            &self.input,
            self.visual.dismissing,
        );
        let clipped = value.has_composition_clip();
        let glass = value.uses_glass();
        // An opaque system fallback uses theme colors even for immersive menus.
        let immersive = if value.native && (value.has_live_backdrop()
            || matches!(material, luciddesk_core::Backdrop::Solid { .. }))
        {
            backdrop.immersive_ink().map(|ink| (ink, value.ink_material().unwrap_or(material)))
        } else {
            None
        };

        match &mut self.content {
            Content::Picker(popup) => popup.paint(
                &target,
                scale,
                &self.visual.highlights.rows,
                value.native,
                dark,
                glass,
                clipped,
                self.visual.reveal,
            )?,
            Content::Menu { renderer, layout } => renderer.paint(
                &target,
                &FlyoutFrame {
                    layout,
                    size: (width as u32, height as u32),
                    rows,
                    highlights: &self.visual.highlights.rows,
                    action_bar: action_bar.as_ref(),
                    action_highlights: &self.visual.highlights.actions,
                    metrics,
                    native: value.native,
                    dark,
                    immersive,
                    glass,
                    composition_clip: clipped,
                },
                &mut self.visual.shadow,
            )?,
        }
        if !value.end_frame()? {
            return Ok(());
        }
        // A timer tick can arrive before its frame has been presented.
        if let Some(popup) = self.content.picker() {
            self.visual.painted_band = popup.band(self.visual.reveal);
        }
        if matches!(*level.first_frame.borrow(), PopupFrame::AwaitingPaint) {
            let commit = (self.visual.prepare_first_frame || value.uses_glass())
                .then(|| value.commit_ready().ok()).flatten();
            *level.first_frame.borrow_mut() = commit
                .map_or(PopupFrame::Ready, |ready| PopupFrame::Committing(FirstFrame::new(ready)));
        }
        Ok(())
    }

    pub(super) fn show_file_menu(&mut self, hwnd: HWND) {
        let level = &self.level;
        let Some(value) = self.visual.surface.as_mut() else {
            return;
        };
        let from_y = match self.visual.slide {
            Slide::Idle => {
                let _ = value.show_file_menu_shadow();
                return;
            }
            Slide::Pending(offset) => offset,
            Slide::Playing => return,
        };
        let duration = Duration::from_millis(u64::from(SUBMENU_SLIDE_MS));
        // The compositor advances both visuals. The timer releases the edge clip.
        self.visual.slide = if value.slide_file_menu(from_y, duration)
            && unsafe { SetTimer(hwnd, SUBMENU_SLIDE_TIMER, SUBMENU_SLIDE_MS, None) != 0 }
        {
            Slide::Playing
        } else {
            let _ = value.finish_file_menu_slide();
            Slide::Idle
        };
        self.visual.opacity = 1.0;
        if let Err(error) = value.opacity(self.visual.opacity) {
            luciddesk_diagnostics::emit!(
                luciddesk_diagnostics::Level::Error,
                "shell.menu",
                "Win11 menu reveal failed: {:?}",
                error.code()
            );
            level.done.set(true);
        }
    }

    pub(super) fn finish_slide(&mut self, hwnd: HWND) {
        unsafe {
            KillTimer(hwnd, SUBMENU_SLIDE_TIMER);
        }
        self.visual.slide = Slide::Idle;
        if let Some(value) = &mut self.visual.surface {
            let _ = value.finish_file_menu_slide();
        }
        common::invalidate(hwnd);
    }

    pub(super) fn reveal(&mut self, hwnd: HWND) {
        let level = &self.level;
        // The opening timer is armed only after the popup is shown.
        let now = Instant::now();
        let playing = if self.content.picker().is_some() {
            let t = now
                .saturating_duration_since(level.reveal_start.get())
                .as_secs_f32()
                / dropdown::REVEAL_DURATION.as_secs_f32();
            self.visual.reveal = if t >= 1.0 {
                1.0
            } else {
                dropdown::split_open(t)
            };
            common::invalidate(hwnd);
            t < 1.0
        } else {
            let (next, running) = self.visual.fade.retarget(
                1.0,
                now,
                luciddesk_ui::controls::motion::animations_enabled(),
                crate::pane::animation::MENU_DURATION,
            );
            self.visual.opacity = next;
            let failed = self
                .visual
                .surface
                .as_ref()
                .is_some_and(|canvas| canvas.opacity(self.visual.opacity).is_err());
            if failed {
                level.done.set(true);
            }
            running && !failed
        };
        if !playing {
            unsafe {
                KillTimer(hwnd, REVEAL_TIMER);
            }
        }
    }

    pub(super) fn opacity(&mut self, hwnd: HWND, wparam: usize) -> isize {
        let scale = self.level.screen.scale();
        if wparam == 0 && !self.visual.dismissing {
            self.input.cancel_hover(hwnd);
            if let Some(tip) = &mut self.input.action_tip {
                tip.hide();
            }
            self.visual.dismissing = true;
            if let Some(popup) = self.content.picker_mut() {
                popup.hide_tip();
                popup.begin_close(self.visual.painted_band.clone(), scale);
                self.visual.reveal = 1.0;
            }
            return self.visual.opacity.to_bits().cast_signed() as isize;
        }
        let applied = self
            .visual
            .surface
            .as_mut()
            .is_some_and(|canvas| canvas.opacity(f32::from_bits(wparam as u32)).is_ok());
        if applied {
            self.visual.opacity = f32::from_bits(wparam as u32);
            if self.visual.dismissing && self.content.picker().is_some() {
                self.visual.reveal = self.visual.opacity;
                common::invalidate(hwnd);
            }
        }
        isize::from(applied)
    }
}
