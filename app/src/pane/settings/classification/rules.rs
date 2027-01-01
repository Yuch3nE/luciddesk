//! Rule movement, row motion and deferred deletion shared by both rule editors.
use super::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, SetCapture, SetFocus};

pub(super) const RULE_DELETE_RESULT: u32 = WM_APP + 103;
pub(super) const RULE_DRAG_TIMER: usize = 0x4c4f44;

/// A rendered list and the stored rules from which its indices were built.
#[derive(Clone, Copy)]
pub(super) struct RuleScene<'a> {
    pub(super) scene: &'a Scene,
    pub(super) expected: &'a SettingValue,
}

pub(super) struct RuleDrag {
    pub(super) from: usize,
    pub(super) start_y: f32,
    pub(super) grab_offset: f32,
    pub(super) pointer: (f32, f32),
    pub(super) active: bool,
}

impl RuleDrag {
    pub(super) fn track(&mut self, hwnd: HWND, pointer: (f32, f32)) {
        self.pointer = pointer;
        if !self.active && (self.start_y - pointer.1).abs() >= 4.0 {
            self.active = true;
            unsafe {
                SetTimer(hwnd, RULE_DRAG_TIMER, 50, None);
            }
        }
    }

    pub(super) fn drop_target(&self, scene: &Scene) -> Option<usize> {
        let (x, y) = self.pointer;
        scene.viewport.filter(|viewport| contains(viewport, x, y))?;
        let first = scene.rule_rows.first()?.bounds;
        let last = scene.rule_rows.last()?.bounds;
        if self.from >= scene.rule_rows.len()
            || !self.active
            || x < first.left
            || x >= first.right
            || y < first.top
            || y > last.bottom
        {
            return None;
        }
        // Use the layout positions so the animated rows do not move their drop thresholds.
        let slot = scene.rule_rows.partition_point(|row| y >= (row.bounds.top + row.bounds.bottom) * 0.5);
        let to = slot - usize::from(slot > self.from);
        (to != self.from).then_some(to)
    }
}

#[derive(Default)]
pub(super) struct RuleReorderMotion {
    pub(super) offsets: HashMap<usize, Motion>,
    // The visible row tops in the new order before the layout catches up.
    pub(super) release: Option<Vec<f32>>,
    pub(super) floating: Option<usize>,
}

impl RuleReorderMotion {
    pub(super) fn playing(&self, now: Instant) -> bool {
        self.release.is_some()
            || self.offsets.values().any(|motion| motion.sample(now).is_ok_and(|value| value != motion.to))
    }

    pub(super) fn place(&mut self, scene: &mut Scene, drag: Option<&RuleDrag>, now: Instant, animate: bool) {
        if !animate {
            *self = Self::default();
        }
        if let Some(tops) = self.release.take() {
            for (index, (row, top)) in scene.rule_rows.iter().zip(tops).enumerate() {
                let mut offset = Motion::settled(top - (row.bounds.top + scene.scroll_offset), now);
                offset.retarget_with_duration(0.0, now, animate, SETTINGS_DURATION);
                self.offsets.insert(index, offset);
            }
        }
        let drag = drag.filter(|drag| drag.from < scene.rule_rows.len());
        let displacement = drag.map(|drag| {
            let to = drag.drop_target(scene).unwrap_or(drag.from);
            let source = scene.rule_rows[drag.from].bounds;
            let height = source.bottom - source.top;
            let y = scene
                .viewport
                .map_or(drag.pointer.1, |viewport| drag.pointer.1.clamp(viewport.top, viewport.bottom));
            (drag.from, to, height, y - drag.grab_offset - source.top)
        });
        for index in 0..scene.rule_rows.len() {
            let mut goal = 0.0;
            if let Some((from, to, height, dragged)) = displacement {
                if index == from {
                    scene.set_rule_row_offset(index, dragged);
                    continue;
                }
                if from < index && index <= to {
                    goal = -height;
                } else if to <= index && index < from {
                    goal = height;
                }
            }
            let offset = if animate && (goal != 0.0 || self.offsets.contains_key(&index)) {
                self.offsets.entry(index).or_insert_with(|| Motion::settled(0.0, now)).retarget_with_duration(
                    goal,
                    now,
                    true,
                    SETTINGS_DURATION,
                )
            } else {
                goal
            };
            scene.set_rule_row_offset(index, offset);
        }
        self.offsets.retain(|&index, motion| {
            index < scene.rule_rows.len()
                && (motion.to != 0.0 || motion.sample(now).is_ok_and(|value| value != 0.0))
        });
        self.floating = self.floating.filter(|index| self.offsets.contains_key(index));
        scene.floating_rule = drag.map(|drag| drag.from).or(self.floating);
    }
}

pub(super) struct RuleDeleteRequest {
    pub(super) index: usize,
    pub(super) expected: SettingValue,
}

#[derive(Clone, Copy)]
pub(super) enum RuleHost {
    Organizer,
    Settings,
}

impl RuleHost {
    fn owns(self, app: &PaneApp, hwnd: HWND) -> bool {
        match self {
            Self::Organizer => app.organizer.as_ref().is_some_and(|w| w.hwnd().cast() == hwnd),
            Self::Settings => app.settings.as_ref().is_some_and(|w| w.hwnd().cast() == hwnd),
        }
    }
}

impl RuleDeleteRequest {
    pub(super) fn defer(
        state: &Rc<RefCell<PaneApp>>,
        hwnd: HWND,
        host: RuleHost,
        appearance: (PanelTheme, Backdrop),
        index: usize,
        expected: Option<&SettingValue>,
    ) -> Option<Self> {
        let expected = expected?;
        let config = decode(Some(expected)).ok()?;
        let rule = config.rules.get(index)?;
        let group =
            target_labels(targets(state.try_borrow().ok()?.workspace.panels()).map(|p| (p.id(), p.title())))
                .remove(&PanelId::new(rule.target_panel))
                .map_or_else(|| t("classification-missing").to_owned(), std::borrow::Cow::into_owned);
        let body = crate::i18n::format(
            "classification-delete-confirm-body",
            &[("position", (index + 1).to_string()), ("group", group)],
        );
        let owner = Rc::downgrade(state);
        let token = window::WindowToken::capture(hwnd);
        // The modal dialog pumps messages. Recheck both the owner and HWND
        // identity before starting it and before delivering its result.
        window::defer_action(move || {
            let still_open = || {
                token.is_current()
                    && owner
                        .upgrade()
                        .is_some_and(|state| state.try_borrow().is_ok_and(|app| host.owns(&app, hwnd)))
            };
            if !still_open() {
                return;
            }
            theme::set_message_appearance(appearance.0, appearance.1);
            let confirmed = crate::error_report::confirm_action(
                hwnd as isize,
                t("classification-delete-confirm-title"),
                &body,
                t("classification-delete"),
            );
            if still_open() {
                unsafe {
                    SendMessageW(hwnd, RULE_DELETE_RESULT, usize::from(confirmed), 0);
                }
            }
        })
        .then(|| Self { index, expected: expected.clone() })
    }

    pub(super) fn still_current(&self, state: &Rc<RefCell<PaneApp>>) -> bool {
        state.try_borrow().is_ok_and(|app| {
            app.store.classification_text().is_ok_and(|raw| SettingValue::Text(raw) == self.expected)
        })
    }
}

pub(super) enum KeyMove {
    Unhandled,
    Boundary,
    Failed,
    Moved,
}

impl RuleReorderMotion {
    pub(super) fn start_drag(
        &mut self,
        hwnd: HWND,
        from: usize,
        grab_offset: f32,
        pointer: (f32, f32),
    ) -> Option<RuleDrag> {
        unsafe {
            SetFocus(hwnd);
            SetCapture(hwnd);
        }
        if unsafe { GetCapture() } != hwnd {
            return None;
        }
        *self = Self::default();
        Some(RuleDrag { from, start_y: pointer.1, grab_offset, pointer, active: false })
    }

    pub(super) fn stop_drag(&mut self, hwnd: HWND, drag: &mut Option<RuleDrag>) -> Option<RuleDrag> {
        let drag = drag.take()?;
        *self = Self::default();
        unsafe {
            KillTimer(hwnd, RULE_DRAG_TIMER);
        }
        input::release_capture(hwnd);
        Some(drag)
    }

    fn release_rows(&mut self, scene: &Scene, from: usize, to: Option<usize>) {
        if !animations_enabled() {
            *self = Self::default();
            return;
        }
        let mut tops: Vec<_> =
            scene.rule_rows.iter().map(|row| row.visual_bounds().top + scene.scroll_offset).collect();
        if let Some(to) = to {
            let top = tops.remove(from);
            tops.insert(to, top);
        }
        self.release = Some(tops);
        self.floating = Some(to.unwrap_or(from));
    }

    pub(super) fn finish_drag(
        &mut self,
        state: &Rc<RefCell<PaneApp>>,
        editor: &mut Editor,
        RuleScene { scene, expected }: RuleScene<'_>,
        drag: &RuleDrag,
    ) -> bool {
        let saved = drag
            .drop_target(scene)
            .filter(|&to| state.try_borrow().is_ok_and(|owner| editor.drop_rule(&owner, drag.from, to, expected)));
        self.release_rows(scene, drag.from, saved);
        saved.is_some()
    }

    pub(super) fn keyboard(
        &mut self,
        state: &Rc<RefCell<PaneApp>>,
        editor: &mut Editor,
        host: RuleHost,
        RuleScene { scene, expected }: RuleScene<'_>,
        focus: usize,
        up: bool,
    ) -> KeyMove {
        let Some(from) = scene.rule_rows.iter().position(|row| row.controls.contains(&focus)) else {
            return KeyMove::Unhandled;
        };
        let to = if up { from.checked_sub(1) } else { (from + 1 < scene.rule_rows.len()).then_some(from + 1) };
        let Some(to) = to else { return KeyMove::Boundary };
        let follow = match scene.controls[focus].action {
            Action::Classification(Command::Toggle(_)) => Command::Toggle(to),
            Action::Classification(Command::Edit(_)) => Command::Edit(to),
            Action::Classification(Command::Delete(_)) => Command::Delete(to),
            _ => match host {
                RuleHost::Organizer => Command::ToggleDetails(to),
                RuleHost::Settings => Command::Toggle(to),
            },
        };
        if !state.try_borrow().is_ok_and(|owner| editor.drop_rule(&owner, from, to, expected)) {
            return KeyMove::Failed;
        }
        self.release_rows(scene, from, Some(to));
        if matches!(host, RuleHost::Organizer) {
            editor.collapse_details();
        }
        editor.reveal(follow);
        KeyMove::Moved
    }
}
