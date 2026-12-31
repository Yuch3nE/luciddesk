//! In-place rule management, drag reordering, and inline rule editing for Settings → Auto-classification.
use luciddesk_window::control_style as icon;
use super::*;
use crate::pane::window::common::{self, invalidate as redraw};
use host::{RuleDeleteRequest, RuleDrag, RuleReorderMotion, RULE_DELETE_RESULT, RULE_DRAG_TIMER};
use std::time::Instant;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SendMessageW, SetTimer, EN_CHANGE, WM_COMMAND, WM_LBUTTONDOWN, WM_LBUTTONUP};

pub(in crate::pane::settings) const DELETE_RESULT_MSG: u32 = RULE_DELETE_RESULT;
pub(in crate::pane::settings) const DRAG_TIMER_ID: usize = RULE_DRAG_TIMER;
pub(in crate::pane::settings) const INPUT_FOCUS_MSG: u32 = host::INPUT_FOCUS;

#[derive(Default)]
pub(in crate::pane::settings) struct PageController {
    editor: Editor,
    rules_raw: Option<SettingValue>,
    pending_delete: Option<RuleDeleteRequest>,
    rule_drag: Option<RuleDrag>,
    rule_motion: RuleReorderMotion,
    grip_hover: Option<usize>,
}

impl PageController {
    pub(in crate::pane::settings) fn focus_input(&mut self, field: Field) {
        self.editor.focus(field);
    }

    pub(in crate::pane::settings) fn editing(&self) -> bool {
        self.editor.editing()
    }

    pub(in crate::pane::settings) fn input_index(&self, scene: &Scene, input: HWND) -> Option<usize> {
        let field = self.editor.field_for(input)?;
        scene.controls.iter().position(|control| Command::Input(field).is_control(&control.action))
    }

    pub(in crate::pane::settings) fn needs_animation(&self) -> bool {
        let now = Instant::now();
        self.rule_drag.as_ref().is_some_and(|d| d.active)
            || self.rule_motion.playing(now)
            || self.editor.rule_presence.is_some()
    }

    pub(in crate::pane::settings) fn scene_token(&self) -> (bool, bool, usize, bool, Option<usize>, bool) {
        let deleted = self.editor.deleted.as_ref().map_or(0, |d| d.rules.len());
        (
            self.editor.editing(),
            self.editor.error.is_some(),
            deleted,
            self.editor.rule_presence.is_some(),
            self.grip_hover,
            self.rule_drag.as_ref().is_some_and(|d| d.active),
        )
    }

    pub(in crate::pane::settings) fn sync_store(&mut self, state: &PaneApp, hwnd: HWND) -> bool {
        let fresh = state.store.classification_text().ok().map(SettingValue::Text);
        if fresh == self.rules_raw {
            return false;
        }
        self.editor.clear_trial();
        let _ = self.stop_rule_drag(hwnd);
        if self.rule_motion.release.is_none() {
            self.rule_motion = RuleReorderMotion::default();
        }
        self.rules_raw = fresh;
        true
    }

    pub(in crate::pane::settings) fn draw(
        &mut self,
        scene: &mut Scene,
        width: f32,
        panels: &[Panel],
        config: Result<&Classification, String>,
    ) {
        self.editor.update_rule_presence(Instant::now());
        draw_settings_page(scene, width, panels, self.rules_raw.as_ref(), config, &self.editor);
    }

    pub(in crate::pane::settings) fn reveal_control(&mut self, scene: &Scene, focus: &mut Option<usize>, scroll: &mut f32, height: f32) {
        if let Some(command) = self.editor.take_reveal(Tab::Rules)
            && let Some(index) = scene
                .controls
                .iter()
                .position(|control| command.is_control(&control.action))
        {
            *focus = Some(index);
            let bounds = scene.controls[index].bounds;
            if !scene.fixed_control(&scene.controls[index]) {
                let bottom = height - scene.footer_height;
                if bounds.top - *scroll < scene.content_top + Tokens::GAP {
                    *scroll = (bounds.top - scene.content_top - Tokens::GAP).max(0.0);
                } else if bounds.bottom - *scroll > bottom - Tokens::GAP {
                    *scroll = (bounds.bottom - bottom + Tokens::GAP).max(0.0);
                }
            }
        }
    }

    pub(in crate::pane::settings) fn apply_overlays(&mut self, scene: &mut Scene) {
        if scene.rule_rows.is_empty() {
            self.rule_motion = RuleReorderMotion::default();
            return;
        }
        let drag = self.rule_drag.as_ref().filter(|drag| drag.active);
        if drag.is_some() || self.rule_motion.release.is_some() || !self.rule_motion.offsets.is_empty() {
            self.rule_motion.place(scene, drag, Instant::now(), animations_enabled());
        }
        scene.rule_grip_pressed = self.rule_drag.as_ref().map(|drag| drag.from);
        scene.rule_grip_hover = self.grip_hover;
    }

    /// Return the active EDIT's scene index so mouse focus also gets a field outline.
    pub(in crate::pane::settings) fn sync_inputs(
        &mut self,
        page: usize,
        scene: &Scene,
        scale: f32,
        dark: bool,
        enter: Option<(f32, f32)>,
    ) -> Option<usize> {
        if page != 16 {
            self.editor.hide_inputs();
            return None;
        }
        self.editor.sync(scene, scale, dark, enter);
        self.input_index(scene, unsafe { GetFocus() })
    }

    pub(in crate::pane::settings) fn on_leave_page(&mut self, hwnd: HWND) {
        let _ = self.stop_rule_drag(hwnd);
        self.rule_motion = RuleReorderMotion::default();
        self.grip_hover = None;
        self.pending_delete = None;
        self.editor.discard();
    }

    pub(in crate::pane::settings) fn handle_window_message(
        &mut self,
        state: &Rc<RefCell<PaneApp>>,
        hwnd: HWND,
        page: usize,
        msg: u32,
        wp: usize,
        lp: isize,
        scene: Option<&Scene>,
        focus: &mut Option<usize>,
        keyboard_focus: &mut bool,
        scroll: &mut f32,
    ) -> Option<bool> {
        if msg == WM_COMMAND
            && (wp >> 16) as u32 == EN_CHANGE
            && self.editor.field_for(lp as _).is_some()
        {
            if self.editor.clear_trial() || self.editor.error.is_some() {
                self.editor.error = None;
                return Some(true);
            }
            return Some(false);
        }
        if msg == INPUT_FOCUS_MSG {
            if let Some(index) = scene.and_then(|scene| self.input_index(scene, lp as _)) {
                *focus = Some(index);
                *keyboard_focus = false;
                return Some(true);
            }
            return Some(false);
        }
        if msg == DELETE_RESULT_MSG {
            if page == 16 {
                self.finish_delete(state, hwnd, wp != 0, focus);
                return Some(true);
            }
            self.pending_delete = None;
            return Some(false);
        }
        if msg == windows_sys::Win32::UI::WindowsAndMessaging::WM_TIMER && wp == DRAG_TIMER_ID {
            if let Some(scene) = scene
                && let Some(drag) = self.rule_drag.as_ref().filter(|d| d.active)
                && let (Some(viewport), Some(row)) = (scene.viewport, scene.rule_rows.first())
            {
                let (x, y) = drag.pointer;
                if contains(&viewport, x, y) && x >= row.bounds.left && x < row.bounds.right {
                    let delta = if y - viewport.top < Tokens::MARGIN && *scroll > 0.0 {
                        -Tokens::INSET
                    } else if viewport.bottom - y < Tokens::MARGIN && *scroll < scene.scroll_max {
                        Tokens::INSET
                    } else {
                        0.0
                    };
                    if delta != 0.0 {
                        *scroll = (*scroll + delta).clamp(0.0, scene.scroll_max);
                        return Some(true);
                    }
                }
            }
            return Some(false);
        }
        None
    }

    fn rule_grip_at(&self, scene: &Scene, x: f32, y: f32) -> Option<(usize, Rect, Rect)> {
        if scene.rule_rows.len() < 2 || !scene.viewport.is_some_and(|viewport| contains(&viewport, x, y)) {
            return None;
        }
        let floating = scene.floating_rule_at(x, y);
        scene.rule_rows.iter().enumerate().find_map(|(index, row)| {
            let grip = row.grip();
            (floating.is_none_or(|raised| raised == index)
                && contains(&grip, x, y)
                && scene.rule_transition(row.controls.start, |row| &row.controls).is_none())
                .then_some((index, grip, row.bounds))
        })
    }

    pub(in crate::pane::settings) fn update_grip_hover(&mut self, scene: &Scene, x: f32, y: f32, pressed: bool) -> bool {
        let next = if pressed || self.rule_drag.is_some() {
            None
        } else {
            self.rule_grip_at(scene, x, y).map(|(index, _, _)| index)
        };
        if next != self.grip_hover {
            self.grip_hover = next;
            return true;
        }
        false
    }

    pub(in crate::pane::settings) fn clear_hover(&mut self) -> bool {
        self.grip_hover.take().is_some()
    }

    pub(in crate::pane::settings) fn handle_drag_pointer(
        &mut self,
        state: &Rc<RefCell<PaneApp>>,
        hwnd: HWND,
        msg: u32,
        point: POINT,
        scale: f32,
        scene: &Scene,
        hover: &mut Option<usize>,
        pressed: &mut Option<usize>,
        focus: &mut Option<usize>,
    ) -> bool {
        let pointer = (point.x as f32 / scale, point.y as f32 / scale);
        if let Some(drag) = &mut self.rule_drag {
            drag.pointer = pointer;
            if !drag.active && (drag.start_y - pointer.1).abs() >= 4.0 {
                drag.active = true;
                unsafe { SetTimer(hwnd, DRAG_TIMER_ID, 50, None); }
            }
            if msg == WM_LBUTTONUP {
                if let Some(drag) = self.stop_rule_drag(hwnd)
                    && let Some(expected) = &self.rules_raw
                    && drag.active
                {
                    let saved = drag.drop_target(scene).filter(|&to| {
                        state.try_borrow().is_ok_and(|owner| self.editor.drop_rule(&owner, drag.from, to, expected))
                    });
                    if animations_enabled() {
                        let mut tops: Vec<_> = scene
                            .rule_rows
                            .iter()
                            .map(|row| row.visual_bounds().top + scene.scroll_offset)
                            .collect();
                        let mut floating = drag.from;
                        if let Some(to) = saved {
                            let top = tops.remove(drag.from);
                            tops.insert(to, top);
                            floating = to;
                        }
                        self.rule_motion.release = Some(tops);
                        self.rule_motion.floating = Some(floating);
                    }
                    if saved.is_some() {
                        notify_organizer(state);
                    }
                }
            }
            return true;
        }
        if msg != WM_LBUTTONDOWN {
            return false;
        }
        let Some((from, _, row_bounds)) = self.rule_grip_at(scene, pointer.0, pointer.1) else {
            return false;
        };
        let grab_offset = pointer.1 - row_bounds.top;
        self.grip_hover = None;
        *hover = None;
        *pressed = None;
        *focus = None;
        unsafe {
            SetFocus(hwnd);
            SetCapture(hwnd);
        }
        if unsafe { GetCapture() } == hwnd {
            self.rule_motion = RuleReorderMotion::default();
            self.rule_drag = Some(RuleDrag { from, start_y: pointer.1, grab_offset, pointer, active: false });
        }
        true
    }

    pub(in crate::pane::settings) fn cancel_rule_drag(&mut self, hwnd: HWND) -> bool {
        self.stop_rule_drag(hwnd).is_some()
    }

    fn stop_rule_drag(&mut self, hwnd: HWND) -> Option<RuleDrag> {
        let drag = self.rule_drag.take()?;
        self.rule_motion = RuleReorderMotion::default();
        unsafe {
            KillTimer(hwnd, DRAG_TIMER_ID);
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
        }
        Some(drag)
    }

    pub(in crate::pane::settings) fn keyboard_reorder(
        &mut self,
        state: &Rc<RefCell<PaneApp>>,
        hwnd: HWND,
        scene: &Scene,
        focus: Option<usize>,
        up: bool,
    ) -> bool {
        if self.editor.editing() {
            return false;
        }
        let (Some(expected), Some(focus_index)) = (&self.rules_raw, focus) else {
            return false;
        };
        let Some(from) = scene
            .rule_rows
            .iter()
            .position(|row| row.controls.contains(&focus_index))
        else {
            return false;
        };
        let to = if up {
            from.checked_sub(1)
        } else {
            (from + 1 < scene.rule_rows.len()).then_some(from + 1)
        };
        let Some(to) = to else {
            return true;
        };
        let follow = match scene.controls[focus_index].action {
            Action::Classification(Command::Toggle(_)) => Command::Toggle(to),
            Action::Classification(Command::Edit(_)) => Command::Edit(to),
            Action::Classification(Command::Delete(_)) => Command::Delete(to),
            _ => Command::Toggle(to),
        };
        let saved = state
            .try_borrow()
            .is_ok_and(|owner| self.editor.drop_rule(&owner, from, to, expected));
        if saved {
            if animations_enabled() {
                let mut tops: Vec<_> = scene
                    .rule_rows
                    .iter()
                    .map(|row| row.visual_bounds().top + scene.scroll_offset)
                    .collect();
                let top = tops.remove(from);
                tops.insert(to, top);
                self.rule_motion.release = Some(tops);
                self.rule_motion.floating = Some(to);
            }
            self.editor.reveal(follow);
            notify_organizer(state);
            redraw(hwnd);
        }
        true
    }

    pub(in crate::pane::settings) fn invoke(
        &mut self,
        state: &Rc<RefCell<PaneApp>>,
        hwnd: HWND,
        appearance: (PanelTheme, Backdrop),
        command: Command,
        focus: &mut Option<usize>,
        hover: &mut Option<usize>,
    ) {
        if let Command::Delete(index) = command {
            self.request_delete(state, hwnd, appearance, index);
            return;
        }
        if state.try_borrow_mut().is_err() {
            return;
        }
        self.editor.execute(state, hwnd, command);
        if command == Command::UndoDelete && self.editor.error.is_none() {
            *focus = None;
            *hover = None;
            self.grip_hover = None;
        }
        if (matches!(command, Command::Save | Command::Cancel) && !self.editor.editing())
            || matches!(self.editor.reveal[Tab::Rules as usize], Some(Command::Target(_)))
        {
            unsafe { SetFocus(hwnd); }
        }
        if matches!(
            command,
            Command::Toggle(_) | Command::Save | Command::UndoDelete | Command::Enable(_)
        ) && self.editor.error.is_none()
        {
            notify_organizer(state);
        }
        common::invalidate(hwnd);
    }

    fn request_delete(
        &mut self,
        state: &Rc<RefCell<PaneApp>>,
        hwnd: HWND,
        appearance: (PanelTheme, Backdrop),
        index: usize,
    ) {
        if self.editor.editing() || self.pending_delete.is_some() {
            return;
        }
        let Some(expected) = self.rules_raw.clone() else { return; };
        let Ok(config) = decode(Some(&expected)) else { return; };
        let Some(rule) = config.rules.get(index) else { return; };
        let group = target_labels(targets(state.borrow().workspace.panels()).map(|p| (p.id(), p.title())))
            .remove(&PanelId::new(rule.target_panel))
            .map_or_else(|| t("classification-missing").to_owned(), std::borrow::Cow::into_owned);
        let body = crate::i18n::format(
            "classification-delete-confirm-body",
            &[("position", (index + 1).to_string()), ("group", group)],
        );
        let owner = Rc::downgrade(state);
        let (theme, backdrop) = appearance;
        if window::defer_action(move || {
            let still_open = || owner.upgrade().is_some_and(|state| {
                state.try_borrow().is_ok_and(|state| {
                    state.settings.as_ref().is_some_and(|window| window.hwnd().cast() == hwnd)
                })
            });
            if !still_open() {
                return;
            }
            theme::set_message_appearance(theme, backdrop);
            let confirmed = crate::error_report::confirm_action(
                hwnd as isize,
                t("classification-delete-confirm-title"),
                &body,
                t("classification-delete"),
            );
            if still_open() {
                unsafe { SendMessageW(hwnd, DELETE_RESULT_MSG, usize::from(confirmed), 0); }
            }
        }) {
            self.pending_delete = Some(RuleDeleteRequest { index, expected });
        }
    }

    fn finish_delete(&mut self, state: &Rc<RefCell<PaneApp>>, hwnd: HWND, confirmed: bool, focus: &mut Option<usize>) {
        let Some(request) = self.pending_delete.take() else { return; };
        if !confirmed || self.editor.editing() {
            return;
        }
        let current = state.borrow().store.classification_text().map(|raw| Some(SettingValue::Text(raw)));
        if current.is_ok_and(|value| value.as_ref() == Some(&request.expected)) {
            if state.try_borrow_mut().is_ok() {
                self.editor.execute(state, hwnd, Command::Delete(request.index));
                if self.editor.error.is_none() {
                    *focus = None;
                    self.grip_hover = None;
                    notify_organizer(state);
                }
            }
        } else {
            self.editor.error = Some(t("classification-conflict").into());
        }
        redraw(hwnd);
    }
}

fn notify_organizer(state: &Rc<RefCell<PaneApp>>) {
    if let Ok(owner) = state.try_borrow()
        && let Some(window) = owner.organizer.as_ref()
    {
        unsafe {
            InvalidateRect(window.hwnd().cast(), std::ptr::null(), 0);
        }
    }
}

/// Renders the Settings → Auto-classification page (either the overview + full dual-line rule list,
/// or the in-page rule editor subview when adding/editing a rule).
pub(super) fn draw_settings_page(
    scene: &mut Scene,
    width: f32,
    panels: &[Panel],
    value: Option<&SettingValue>,
    config: Result<&Classification, String>,
    editor: &Editor,
) {
    let mut form = SettingsForm::new(scene, width, "");
    let config = match config {
        Ok(config) => config,
        Err(error) => {
            form.status(&error, Tokens::STATUS_ERROR, None);
            return;
        }
    };
    if let Some(draft) = &editor.draft {
        form.back(Action::Classification(Command::Cancel));
        let (scene, bounds) = form.into_content();
        table::draw_editor(scene, bounds, panels, draft, editor.error.as_deref());
        let editor_bottom = scene.cards.last().map_or(bounds.top, |card| card.bottom);
        let actions_top = editor_bottom + Tokens::INSET;
        let _ = table::draw_editor_actions(scene, bounds.left, actions_top, bounds.right - bounds.left);
        return;
    }

    let valid_targets: std::collections::HashSet<PanelId> = targets(panels).map(Panel::id).collect();
    let has_targets = !valid_targets.is_empty();
    let enabled_rules = config.rules.iter().filter(|rule| rule.enabled).count();
    let missing_targets = config
        .rules
        .iter()
        .filter(|rule| !valid_targets.contains(&PanelId::new(rule.target_panel)))
        .count();

    form.classification_overview(config.enabled, enabled_rules, config.rules.len(), missing_targets, has_targets);

    if let Some(error) = &editor.error {
        form.status(error, Tokens::STATUS_ERROR, None);
    }

    let template_choices: std::sync::Arc<[(String, Action, bool)]> = Template::ALL
        .map(|template| {
            (
                template.label().into(),
                Action::Classification(Command::AddTemplate(template)),
                false,
            )
        })
        .into();
    let count_badge = (!config.rules.is_empty()).then(|| {
        crate::i18n::format(
            "classification-enabled-badge",
            &[
                ("enabled", enabled_rules.to_string()),
                ("total", config.rules.len().to_string()),
            ],
        )
    });
    form.backup_section_header(
        t("classification-rules"),
        count_badge.as_deref(),
        vec![
            (icon::RULES_ICON, t("organizer-rule-templates"), Action::Dropdown(template_choices), has_targets),
            (icon::ADD_ICON, t("classification-add"), Action::Classification(Command::Add), has_targets),
        ],
    );

    let presence = editor.rule_presence(value, Instant::now());
    let has_list = !config.rules.is_empty() || presence.is_some();
    let mut tail = if has_list {
        let (scene, bounds) = form.into_content();
        let list_bottom = table::draw_settings_rules(scene, bounds, panels, &config.rules, editor, presence);
        SettingsForm::continuation(scene, width, list_bottom + Tokens::GAP)
    } else {
        form
    };
    if let Some(deleted) = &editor.deleted {
        let count = deleted.rules.len();
        let label = if count == 1 {
            t("classification-deleted").to_owned()
        } else {
            crate::i18n::format("classification-deleted-count", &[("count", count.to_string())])
        };
        let enabled = matches!(value, Some(SettingValue::Text(raw)) if *raw == deleted.after);
        tail.undo_delete_bar(&label, t("classification-undo"), Action::Classification(Command::UndoDelete), enabled);
    }
    if !has_list {
        if has_targets {
            let items = Template::ALL
                .into_iter()
                .map(|template| {
                    (
                        template.icon(),
                        template.label(),
                        Action::Classification(Command::AddTemplate(template)),
                    )
                })
                .collect();
            tail.classification_template_grid(
                t("classification-templates-heading"),
                t("classification-templates-hint"),
                items,
            );
        } else {
            tail.info(t("classification-empty"), t("classification-no-target"));
        }
    } else {
        let (scene, bounds) = tail.into_content();
        let hint_top = bounds.top + 2.0;
        let hint_h = components::text_height(t("classification-priority"), 12.0, bounds.right - bounds.left).max(18.0);
        scene.text(
            Rect::from_xywh(bounds.left, hint_top, bounds.right - bounds.left, hint_h),
            t("classification-priority"),
            Tokens::SUPPORTING_TEXT,
        );
    }
}
