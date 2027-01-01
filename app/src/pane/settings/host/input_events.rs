//! Route input against one immutable scene, then apply the resulting action.
use super::*;

enum Input {
    Handled,
    Forward,
    Apply { activate: Option<usize>, slider: Option<Action> },
}

impl SettingsWindow {
    pub(super) fn interact(
        &mut self,
        state: &Rc<RefCell<PaneApp>>,
        message: Message,
        frame: Frame,
        available: bool,
        page_before: usize,
    ) -> Option<isize> {
        let Message { hwnd, msg, wp, .. } = message;
        let scene = self.cached_scene.as_ref().unwrap();
        let interaction_before = (
            self.input.hover,
            self.input.focus,
            self.input.keyboard_focus,
            self.input.pressed,
            self.input.scroll_hover,
        );
        let over_brand = self.animation.interface_motion.over_brand(scene);
        if matches!(msg, WM_MOUSELEAVE | WM_NCMOUSEMOVE | WM_SIZE | WM_CANCELMODE | WM_SHOWWINDOW)
            || (msg == WM_ACTIVATE && wp & 0xffff == WA_INACTIVE as usize)
        {
            self.animation.interface_motion.brand_pointer = None;
        }
        let (activate, slider) = match self.dispatch_input(state, message, frame) {
            Input::Handled => return Some(0),
            Input::Forward => return None,
            Input::Apply { activate, slider } => (activate, slider),
        };
        if let Some(action) = slider.as_ref().filter(|_| available) {
            self.input.pending_styles.apply(
                state,
                hwnd,
                self.nav.selected,
                action,
                matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN),
            );
        }
        if msg == WM_LBUTTONUP || (msg == WM_PAINT && self.input.pressed.is_none()) {
            self.input.pending_styles.finish(state, hwnd);
        }
        let queued = self.activate(state, message, frame, available, activate);
        if self.nav.page != page_before {
            controls::cancel_dropdown(hwnd);
            if page_before == CLASSIFICATION_PAGE {
                self.classification_page.on_leave_page(hwnd);
            }
            self.program_probes.sync(hwnd, self.nav.page, msg, wp);
            sync_backup_page(
                state,
                page_before,
                self.nav.page,
                &mut self.maintenance,
                &mut self.nav.backup_offset,
            );
        } else if matches!(self.nav.page, BACKUP_PAGE | BACKUP_HISTORY_PAGE) && msg == WM_ACTIVATEAPP && wp != 0 {
            recovery::refresh_history(state);
        }
        let scene = self.cached_scene.as_ref().unwrap();
        if msg != WM_PAINT
            && (frame.scene_changed
                || interaction_before
                    != (
                        self.input.hover,
                        self.input.focus,
                        self.input.keyboard_focus,
                        self.input.pressed,
                        self.input.scroll_hover,
                    )
                || over_brand != self.animation.interface_motion.over_brand(scene)
                || activate.is_some()
                || queued
                || slider.is_some()
                || matches!(msg, WM_SIZE | WM_ACTIVATE | WM_ACTIVATEAPP | WM_TIMER))
        {
            common::invalidate(hwnd);
        }
        Some(0)
    }

    fn dispatch_input(&mut self, state: &Rc<RefCell<PaneApp>>, message: Message, frame: Frame) -> Input {
        let Message { hwnd, msg, wp, lp, .. } = message;
        let scale = frame.scale;
        let scene = self.cached_scene.as_ref().unwrap();
        match msg {
            SELECT_SETTING => {}
            WM_MOUSEWHEEL if scene.viewport.is_some() => {
                let mut pointer = common::point(lp);
                unsafe {
                    ScreenToClient(hwnd, &raw mut pointer);
                }
                let delta = interaction::wheel_delta(wp);
                if pointer.x as f32 / scale < Tokens::content_x() {
                    self.nav.offset = (self.nav.offset + delta).clamp(0.0, scene.navigation_max);
                } else {
                    self.scroll.request(self.scroll.target + delta, scene.scroll_max);
                }
                self.scene_key = None;
                self.input.hover = None;
                self.input.pressed = None;
                common::invalidate(hwnd);
                return Input::Handled;
            }
            WM_PAINT => self.paint(hwnd, frame),
            WM_SIZE => {
                self.input.hover = None;
            }
            WM_ACTIVATE => {
                self.scene_key = None;
                if wp & 0xffff == WA_INACTIVE as usize {
                    self.input.hover = None;
                    self.input.scroll_hover = None;
                    self.input.keyboard_focus = false;
                }
            }
            WM_ACTIVATEAPP => {
                // Owned flyouts activate/deactivate this HWND without leaving
                // the application. Only an external application switch needs
                // to recheck changes made in Windows startup settings.
                if wp != 0 && self.nav.page == GENERAL_PAGE {
                    if let Err(error) =
                        start_login_operation(&mut self.startup, hwnd, crate::startup::Request::AUTO_REFRESH)
                    {
                        crate::error_report::startup_error_in(hwnd as isize, "startup.refresh", &error);
                    }
                    self.scene_key = None;
                }
            }
            WM_MOUSELEAVE | WM_NCMOUSEMOVE => {
                self.input.hover = None;
                self.input.scroll_hover = None;
                if self.classification_page.clear_hover() {
                    self.scene_key = None;
                    common::invalidate(hwnd);
                }
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => return self.pointer(state, message, frame),
            WM_CAPTURECHANGED | WM_CANCELMODE => {}
            WM_KEYDOWN | WM_SYSKEYDOWN => return self.key(state, message),
            _ => return Input::Forward,
        }
        Input::Apply { activate: None, slider: None }
    }

    fn pointer(&mut self, state: &Rc<RefCell<PaneApp>>, message: Message, frame: Frame) -> Input {
        let Message { hwnd, msg, wp, lp, .. } = message;
        let Frame { scale, anim_enabled, .. } = frame;
        let scene = self.cached_scene.as_ref().unwrap();
        if msg == WM_MOUSEMOVE {
            input::track_leave(hwnd);
        }
        let point = common::point(lp);
        let x = point.x as f32 / scale;
        let y = point.y as f32 / scale;
        self.animation.interface_motion.brand_pointer =
            (scene.hero_banner.is_some() && anim_enabled).then_some((x, y));
        if self.nav.page == CLASSIFICATION_PAGE
            && self.classification_page.handle_drag_pointer(
                state,
                hwnd,
                msg,
                point,
                scale,
                scene,
                &mut self.input.hover,
                &mut self.input.pressed,
                &mut self.input.focus,
            )
        {
            self.scene_key = None;
            common::invalidate(hwnd);
            return Input::Handled;
        }
        let bars = scene.scrollbars();
        self.input.scroll_hover = input::scrollbar_at(&bars, x, y);
        if self.nav.page == CLASSIFICATION_PAGE
            && msg == WM_MOUSEMOVE
            && self.classification_page.update_grip_hover(scene, x, y, self.input.pressed.is_some())
        {
            self.scene_key = None;
            common::invalidate(hwnd);
        }
        if msg == WM_LBUTTONDOWN && !self.fonts.font_editor.hwnd.is_null() && font_search_hit(scene, x, y) {
            if scene
                .controls
                .iter()
                .any(|c| matches!(c.action, Action::FontSearch) && c.selected && x >= c.bounds.right - 40.0)
            {
                unsafe {
                    SetWindowTextW(self.fonts.font_editor.hwnd, windows_sys::w!(""));
                    SetFocus(self.fonts.font_editor.hwnd);
                }
                self.fonts.font_choices = self.fonts.all_fonts.clone();
                self.scroll.jump(0.0);
                self.scene_key = None;
                common::invalidate(hwnd);
                return Input::Handled;
            }
            self.input.focus = scene.controls.iter().position(|c| matches!(c.action, Action::FontSearch));
            native_edit::forward_press(hwnd, self.fonts.font_editor.hwnd, point, wp);
            return Input::Handled;
        }
        if let Some((bar, offset)) = self.input.scroll_drag.pointer(hwnd, &bars, msg, self.input.scroll_hover, y) {
            if bar == 0 {
                self.scroll.jump(offset);
            } else {
                self.nav.offset = offset;
            }
            self.scene_key = None;
            self.input.hover = None;
            self.input.pressed = None;
            common::invalidate(hwnd);
            return Input::Handled;
        }
        let hit = scene.hit_test_with_rules(x, y);
        if msg == WM_LBUTTONDOWN
            && let Some(index) = hit
            && let Action::Classification(classification::Command::Input(field)) = scene.controls[index].action
        {
            self.input.focus = Some(index);
            self.input.keyboard_focus = false;
            if !field.press(hwnd, point, wp) {
                self.classification_page.focus_input(field);
            }
            common::invalidate(hwnd);
            return Input::Handled;
        }
        if msg == WM_MOUSEMOVE && self.input.pressed.is_none() {
            let target = hit
                .and_then(|index| scene.controls.get(index))
                .filter(|control| matches!(control.kind, ControlKind::IconButton(_)))
                .map(|control| (control.bounds, control.label.as_str()))
                .or_else(|| scene.description_tip(x, y));
            self.input.hover_tip.update(hwnd, scale, target);
        }
        self.input.hover = hit;
        if msg == WM_LBUTTONDOWN {
            self.input.pressed = hit;
            self.input.focus = hit;
            self.input.keyboard_focus = false;
            unsafe {
                SetFocus(hwnd);
                SetCapture(hwnd);
            }
        }
        let slider = self
            .input
            .pressed
            .and_then(|index| scene.controls.get(index))
            .filter(|control| control.enabled)
            .and_then(|control| control.action.slider_at(control.bounds, x));
        let mut activate = None;
        if msg == WM_LBUTTONUP {
            if self.input.pressed.take() == hit {
                activate = hit;
            }
            input::release_capture(hwnd);
        }
        Input::Apply { activate, slider }
    }

    fn record_shortcut(&mut self, state: &Rc<RefCell<PaneApp>>, message: Message, target: ShortcutTarget) {
        let Message { hwnd, wp, lp, .. } = message;
        let key = wp as u16;
        if lp & (1 << 30) != 0 || matches!(key, VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN | VK_RWIN) {
            return;
        }
        if key != VK_ESCAPE {
            let modifiers = peek::modifier_bits(&keyboard::Modifiers::current());
            match target {
                ShortcutTarget::ShowPanels => {
                    let value = show_hotkey::Shortcut { key, modifiers };
                    let result = show_hotkey::save(&state.borrow().store, value);
                    if let Err(error) = result {
                        error_in(hwnd as isize, "settings.hotkey", &error);
                        return;
                    }
                }
                ShortcutTarget::Peek => {
                    if !peek::valid_shortcut(key, modifiers) {
                        crate::error_report::input_hint(
                            hwnd,
                            crate::i18n::text(
                                "ui-shortcut-conflicts-or-is-unsupported-use-letters-digits-function-key",
                            ),
                        );
                        return;
                    }
                    let value = peek::Settings { key, modifiers, ..peek::settings() };
                    let saved = peek::save(&state.borrow().store, value);
                    if let Err(error) = saved {
                        error_in(hwnd as isize, "settings.preview.hotkey", &error);
                    }
                }
            }
        }
        self.input.recording = None;
        common::invalidate(hwnd);
    }

    fn key(&mut self, state: &Rc<RefCell<PaneApp>>, message: Message) -> Input {
        if let Some(target) = self.input.recording {
            self.record_shortcut(state, message, target);
            return Input::Handled;
        }
        let Message { hwnd, msg, wp, lp, .. } = message;
        let scene = self.cached_scene.as_ref().unwrap();
        let current = self.input.focus.and_then(|i| scene.controls.get(i));
        let open_combo = controls::combo_shortcut(current, msg, wp as u16);
        if self.nav.page == CLASSIFICATION_PAGE
            && msg == WM_SYSKEYDOWN
            && matches!(wp as u16, VK_UP | VK_DOWN)
            && self.classification_page.keyboard_reorder(state, hwnd, scene, self.input.focus, wp as u16 == VK_UP)
        {
            self.input.keyboard_focus = true;
            self.scene_key = None;
            common::invalidate(hwnd);
            return Input::Handled;
        }
        if msg == WM_SYSKEYDOWN && !open_combo {
            return Input::Forward;
        }
        if wp == VK_ESCAPE as usize {
            if self.nav.page == CLASSIFICATION_PAGE && self.classification_page.editing() {
                self.classification_page.invoke(
                    state,
                    hwnd,
                    self.snapshot.appearance,
                    classification::Command::Cancel,
                    &mut self.input.focus,
                    &mut self.input.hover,
                );
                self.scene_key = None;
                common::invalidate(hwnd);
                return Input::Handled;
            }
            if matches!(self.nav.page, SOLID_COLOR_PAGE | ACCENT_COLOR_PAGE) {
                self.nav.page = APPEARANCE_PAGE;
                self.scene_key = None;
                self.input.focus = None;
                common::invalidate(hwnd);
                return Input::Handled;
            }
            unsafe {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            return Input::Handled;
        }
        let slider =
            current.filter(|control| control.enabled).and_then(|control| control.action.slider_step(wp as u16));
        let mut activate = None;
        if let Some(viewport) = scene.viewport
            && (wp == VK_NEXT as usize || wp == VK_PRIOR as usize)
        {
            let step = viewport.bottom - viewport.top - 16.0;
            self.scroll
                .request(self.scroll.target + if wp == VK_NEXT as usize { step } else { -step }, scene.scroll_max);
            self.scene_key = None;
            common::invalidate(hwnd);
        } else if !open_combo && (wp == VK_TAB as usize || wp == VK_DOWN as usize || wp == VK_UP as usize) {
            self.input.keyboard_focus = true;
            self.input.focus = scene.next_focus(self.input.focus, wp as u16);
            if let Some(index) = self.input.focus {
                let c = &scene.controls[index];
                if matches!(c.kind, ControlKind::Navigation(_))
                    && let Some(viewport) = scene.navigation_viewport
                {
                    let delta = if c.bounds.top < viewport.top {
                        c.bounds.top - viewport.top
                    } else if c.bounds.bottom > viewport.bottom {
                        c.bounds.bottom - viewport.bottom
                    } else {
                        0.0
                    };
                    if delta != 0.0 {
                        self.nav.offset = (self.nav.offset + delta).clamp(0.0, scene.navigation_max);
                        self.scene_key = None;
                    }
                }
                if self.nav.page == CLASSIFICATION_PAGE
                    && let Action::Classification(classification::Command::Input(field)) = c.action
                {
                    self.classification_page.focus_input(field);
                    self.scene_key = None;
                }
                if !matches!(c.kind, ControlKind::Caption)
                    && c.bounds.left >= Tokens::content_x()
                    && (!scene.fixed_list() || Scene::list_row(c))
                {
                    if self.scroll.reveal(scene, c.bounds) {
                        self.scene_key = None;
                    }
                }
            }
        } else if open_combo || wp == VK_SPACE as usize || wp == VK_RETURN as usize {
            if lp & (1 << 30) == 0 || !current.is_some_and(|c| matches!(c.kind, ControlKind::Combo)) {
                activate = self.input.focus;
            }
        }
        Input::Apply { activate, slider }
    }

    fn activate(
        &mut self,
        state: &Rc<RefCell<PaneApp>>,
        message: Message,
        frame: Frame,
        available: bool,
        activate: Option<usize>,
    ) -> bool {
        let Message { hwnd, msg, retry_setting, .. } = message;
        let scene = self.cached_scene.as_ref().unwrap();
        let queued_action = if msg == SELECT_SETTING {
            controls::receive_setting_action(
                hwnd,
                &self.action_receiver,
                available && state.try_borrow_mut().is_ok(),
                retry_setting,
            )
        } else {
            None
        };
        let clicked = activate.and_then(|i| scene.controls.get(i)).filter(|c| c.enabled && available);
        let queued = queued_action.is_some();
        if let Some((action, bounds)) = queued_action.map(|action| (action, None)).or_else(|| {
            clicked.map(|c| {
                let bounds = self.scroll.activation_bounds(scene, c, matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN));
                if self.scroll.offset != scene.scroll_offset {
                    self.scene_key = None;
                }
                (c.action.clone(), Some(bounds))
            })
        }) {
            self.nav.plugin_dirty |= matches!(
                action,
                Action::Page(_) | Action::PluginPage(_) | Action::PluginAction(..) | Action::PluginEnabled(..)
            );
            let scroll_before_action = self.scroll.offset;
            let target = actions::Target { state, hwnd, appearance: self.snapshot.appearance };
            if self.execute(target, &action, bounds, frame) {
                self.scene_key = None;
            }
            if (self.scroll.offset - scroll_before_action).abs() > 0.001 {
                self.scroll.jump(self.scroll.offset);
            }
        }
        queued
    }
}
