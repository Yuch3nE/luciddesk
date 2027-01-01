//! Modeless window lifetime, background work and input forwarding.
use super::*;

impl SettingsWindow {
    pub(super) fn frame_message(&mut self, hwnd: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        if let Some(result) = self.host.frame_message(hwnd, msg, lp) {
            return Some(result);
        }
        #[cfg(test)]
        if msg == INSPECT_SNAPSHOT_READS {
            return Some(self.snapshot.reads);
        }
        #[cfg(test)]
        if msg == INSPECT_REVEAL {
            return Some(self.animation.reveal_motions.is_playing() as isize);
        }
        if msg == WM_TIMER && wp == CONTROL_MOTION_TIMER {
            if self.animation.timer.tick(hwnd) {
                common::invalidate(hwnd);
            }
            return Some(0);
        }
        let probe_timer = msg == WM_TIMER && wp == PROGRAM_PROBE_TIMER;
        if msg == wake::READY {
            self.program_probes.wake.received();
        }
        if matches!(msg, WM_ACTIVATE | WM_CLOSE | WM_DESTROY | WM_NCDESTROY)
            || self.host.prepared.get()
                && (probe_timer
                    || matches!(msg, wake::READY | WM_PAINT | WM_SIZE | WM_SHOWWINDOW | WM_WINDOWPOSCHANGED))
        {
            self.program_probes.sync(hwnd, self.nav.page, msg, wp);
        }
        if msg == wake::READY || probe_timer {
            if self.program_probes.poll(hwnd) {
                self.scene_key = None;
                common::invalidate(hwnd);
            }
            return Some(0);
        }
        None
    }

    pub(super) fn lifecycle_message(&mut self, state: &Rc<RefCell<PaneApp>>, message: Message) -> Option<isize> {
        let Message { hwnd, msg, wp, lp, retry_setting } = message;
        if msg == SELECT_SETTING && state.try_borrow_mut().is_err() {
            controls::receive_setting_action(hwnd, &self.action_receiver, false, retry_setting);
            return Some(0);
        }
        if (GestureEnd::from_message(msg, wp) == Some(GestureEnd::Interrupted) && msg != WM_CLOSE)
            || matches!(msg, SELECT_PANEL | SELECT_PLUGIN | crate::i18n::CHANGED)
        {
            self.input.scroll_drag.cancel(hwnd);
            if self.classification_page.cancel_rule_drag(hwnd) {
                self.scene_key = None;
                common::invalidate(hwnd);
            }
            if self.input.pressed.take().is_some() {
                common::invalidate(hwnd);
            }
            input::release_capture(hwnd);
            self.input.pending_styles.finish(state, hwnd);
        }
        if matches!(msg, WM_DISPLAYCHANGE | WM_DEVICECHANGE) && self.snapshot.graphics_adapters.take().is_some() {
            self.scene_key = None;
            common::invalidate(hwnd);
        }
        if msg == REFRESH_SNAPSHOT {
            self.nav.editing_theme = false;
            self.snapshot.preference_revision = None;
            self.nav.plugin_dirty = true;
            self.scene_key = None;
            self.program_probes.wake.notify();
            common::invalidate(hwnd);
            return Some(0);
        }
        self.input.hover_tip.on_message(msg);
        #[cfg(test)]
        if msg == INSPECT_STARTUP {
            return Some(isize::from(match wp {
                1 => {
                    let state = self.startup.state();
                    state.editable() || state.can_transfer() || state.status == crate::startup::Status::Unknown
                }
                2 => self.host.revealing(),
                _ => self.startup.busy(),
            }));
        }
        if msg == WM_TIMER && wp == UPDATE_TIMER {
            if state.borrow().runtime.is_none() {
                self.updates.borrow_mut().poll();
            }
            if !self.updates.borrow().busy() {
                unsafe {
                    KillTimer(hwnd, UPDATE_TIMER);
                }
            }
            self.scene_key = None;
            common::invalidate(hwnd);
            return Some(0);
        }
        if msg == REFRESH_STARTUP {
            if let Err(error) =
                start_login_operation(&mut self.startup, hwnd, crate::startup::Request::AUTO_REFRESH)
            {
                crate::error_report::startup_error_in(hwnd as isize, "startup.refresh", &error);
            }
            return Some(0);
        }
        if msg == WM_TIMER && wp == STARTUP_TIMER {
            if let Some(error) = self.startup.poll() {
                crate::error_report::startup_error_in(hwnd as isize, "startup.apply", &error);
            }
            if !self.startup.needs_poll() {
                unsafe {
                    KillTimer(hwnd, STARTUP_TIMER);
                }
            }
            self.scene_key = None;
            common::invalidate(hwnd);
            return Some(0);
        }
        self.font_and_system_message(hwnd, msg, wp, lp)
    }

    fn font_and_system_message(&mut self, hwnd: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        if msg == WM_TIMER && wp == FONT_LOAD_TIMER {
            if let Some(load) = &self.fonts.font_load {
                match load.poll() {
                    Err(std::sync::mpsc::TryRecvError::Empty) => return Some(0),
                    result => {
                        self.fonts.font_load_failed = result.is_err();
                        self.fonts.all_fonts = result.unwrap_or_default();
                        self.fonts.font_choices =
                            filter_fonts(&self.fonts.all_fonts, &native_edit::text(self.fonts.font_editor.hwnd));
                        self.fonts.fonts_loaded = true;
                        self.fonts.font_load = None;
                        self.scene_key = None;
                    }
                }
            }
            unsafe {
                KillTimer(hwnd, FONT_LOAD_TIMER);
            }
            common::invalidate(hwnd);
            return Some(0);
        }
        if self.nav.page == FONTS_PAGE
            && !self.fonts.fonts_loaded
            && self.fonts.font_load.is_none()
            && msg == WM_PAINT
        {
            match fonts::CandidateLoad::start() {
                Ok(load) => {
                    if unsafe { SetTimer(hwnd, FONT_LOAD_TIMER, 100, None) } != 0 {
                        self.fonts.font_load = Some(load);
                    } else {
                        self.fonts.fonts_loaded = true;
                        self.fonts.font_load_failed = true;
                    }
                }
                Err(_) => {
                    self.fonts.fonts_loaded = true;
                    self.fonts.font_load_failed = true;
                }
            }
            self.scene_key = None;
        }
        if let Some(result) = theme::handle_system_message(hwnd, msg, self.host.surface.as_ref(), || {
            self.snapshot.resolved_theme = None;
            self.scene_key = None;
        }) {
            if msg == WM_FONTCHANGE {
                self.fonts.font_load = None;
                self.fonts.fonts_loaded = false;
                self.fonts.font_load_failed = false;
                self.fonts.all_fonts.clear();
                self.fonts.font_choices =
                    filter_fonts(&self.fonts.all_fonts, &native_edit::text(self.fonts.font_editor.hwnd));
                self.scroll.jump(0.0);
                self.input.focus = None;
                return Some(result);
            }
            // Preserve default processing of native settings and power messages.
            if msg == composition::SYSTEM_EFFECTS_CHANGED {
                return Some(result);
            }
        }
        if msg == crate::i18n::CHANGED {
            self.scene_key = None;
            self.nav.plugin_dirty = true;
            self.fonts.font_load = None;
            self.fonts.fonts_loaded = false;
            self.fonts.font_load_failed = false;
            self.fonts.all_fonts.clear();
            self.fonts.font_choices.clear();
            // Keep the query and page position. The new language's background
            // scan reapplies the current query when its results arrive.
            unsafe {
                KillTimer(hwnd, FONT_LOAD_TIMER);
            }
            self.input.focus = None;
            self.input.hover = None;
            self.animation.toggle_motion.clear();
            unsafe {
                SetWindowTextW(hwnd, crate::i18n::wide("ui-luciddesk-settings"));
                common::invalidate(hwnd);
            }
            return Some(0);
        }
        if msg == WM_COMMAND
            && !self.fonts.font_editor.hwnd.is_null()
            && lp == self.fonts.font_editor.hwnd as isize
            && (wp >> 16) as u32 == EN_CHANGE
        {
            let query = native_edit::text(self.fonts.font_editor.hwnd);
            self.fonts.font_choices = filter_fonts(&self.fonts.all_fonts, &query);
            self.scroll.jump(0.0);
            self.scene_key = None;
            common::invalidate(hwnd);
            return Some(0);
        }
        None
    }

    pub(super) fn editor_message(&mut self, state: &Rc<RefCell<PaneApp>>, message: &mut Message) -> Option<isize> {
        let Message { hwnd, msg, wp, lp, .. } = *message;
        // Native rule inputs forward navigation and submit keys after IME processing.
        let msg = if msg == CLASSIFICATION_KEY {
            let Some(index) =
                self.cached_scene.as_ref().and_then(|scene| self.classification_page.input_index(scene, lp as _))
            else {
                return Some(0);
            };
            self.input.focus = Some(index);
            if wp as u16 == VK_RETURN {
                self.classification_page.invoke(
                    state,
                    hwnd,
                    self.snapshot.appearance,
                    classification::Command::Save,
                    &mut self.input.focus,
                    &mut self.input.hover,
                );
                self.scene_key = None;
                return Some(0);
            }
            unsafe {
                SetFocus(hwnd);
            }
            WM_KEYDOWN
        } else {
            msg
        };
        message.msg = msg;
        if let Some(changed) = self.classification_page.handle_window_message(
            state,
            hwnd,
            self.nav.page,
            msg,
            wp,
            lp,
            self.cached_scene.as_ref(),
            &mut self.input.focus,
            &mut self.input.keyboard_focus,
            &mut self.scroll.offset,
        ) {
            if changed {
                self.scroll.jump(self.scroll.offset);
                self.scene_key = None;
                common::invalidate(hwnd);
            }
            return Some(0);
        }
        if let Some((percentage, text)) = &mut self.input.style_input {
            if msg == WM_CHAR {
                edit_style_char(text, wp);
                self.scene_key = None;
                common::invalidate(hwnd);
                return Some(0);
            }
            if msg == WM_KEYDOWN {
                if wp == VK_ESCAPE as usize {
                    self.input.style_input = None;
                } else if wp == VK_RETURN as usize {
                    if self.nav.page == ACCENT_COLOR_PAGE {
                        let hex = text.trim().trim_prefix('#');
                        if let Some(color) = luciddesk_core::AccentColor::parse_rgb(hex) {
                            if let Err(error) = handle(state, self.nav.selected, Event::SetAccentColor(color)) {
                                error_in(hwnd as isize, "settings.accent", &error);
                            }
                            self.input.style_input = None;
                        } else {
                            crate::error_report::input_hint(hwnd, crate::i18n::text("ui-invalid-hex-color"));
                        }
                    } else if let Some(value) = edited_solid(self.snapshot.appearance.1, *percentage, text) {
                        if let Err(error) = handle(state, self.nav.selected, Event::Material(value)) {
                            error_in(hwnd as isize, "settings.material", &error);
                        }
                        self.input.style_input = None;
                    } else {
                        crate::error_report::input_hint(hwnd, crate::i18n::text("ui-invalid-hex-color"));
                    }
                } else {
                    return Some(0);
                }
                self.scene_key = None;
                common::invalidate(hwnd);
                return Some(0);
            }
            if msg == WM_LBUTTONDOWN {
                self.input.style_input = None;
                self.scene_key = None;
            }
        }
        None
    }

    pub(super) fn route_message(&mut self, state: &Rc<RefCell<PaneApp>>, message: Message) -> Option<isize> {
        let Message { hwnd, msg, wp, lp, .. } = message;
        let page_before = self.nav.page;
        if self.host.reveal_message(hwnd, msg, wp) {
            self.program_probes.sync(hwnd, self.nav.page, msg, wp);
            return Some(0);
        }
        let requested_page = match msg {
            SELECT_PLUGIN => {
                let Some(id) = PLUGIN_SELECTION.with(|pending| pending.borrow_mut().take()) else {
                    return Some(0);
                };
                self.nav.selected_plugin = Some(id);
                self.nav.plugin_dirty = true;
                Some(PLUGINS_PAGE)
            }
            SELECT_PANEL => {
                if wp != 0 {
                    self.nav.selected = PanelId::new(wp as u64);
                }
                Some(lp as usize)
            }
            #[cfg(test)]
            SELECT_TEST_PAGE => Some(wp),
            #[cfg(test)]
            INSPECT_PAGE => {
                return Some(if self.nav.selected_plugin.is_some() { -1 } else { self.nav.page as isize });
            }
            _ => None,
        };
        if let Some(target) = requested_page {
            controls::cancel_dropdown(hwnd);
            // Selecting another panel on the same page preserves its scroll and editor.
            if msg != SELECT_PANEL || self.nav.page != target || self.nav.selected_plugin.is_some() {
                if msg == SELECT_PANEL {
                    self.nav.selected_plugin = None;
                    self.nav.plugin_document = None;
                }
                self.animation.toggle_motion.clear();
                self.nav.page = target;
                self.program_probes.sync(hwnd, self.nav.page, msg, wp);
                sync_backup_page(
                    state,
                    page_before,
                    self.nav.page,
                    &mut self.maintenance,
                    &mut self.nav.backup_offset,
                );
                if page_before == CLASSIFICATION_PAGE && self.nav.page != CLASSIFICATION_PAGE {
                    self.classification_page.on_leave_page(hwnd);
                }
                self.scene_key = None;
                self.scroll.jump(0.0);
                self.input.focus = None;
                if msg != SELECT_PLUGIN {
                    self.input.hover = None;
                }
                if matches!(msg, SELECT_PANEL | SELECT_PLUGIN) {
                    self.nav.reveal_selected = true;
                    self.input.recording = None;
                    self.input.style_input = None;
                }
                if msg == SELECT_PANEL
                    && self.nav.page == GENERAL_PAGE
                    && let Err(error) =
                        start_login_operation(&mut self.startup, hwnd, crate::startup::Request::AUTO_REFRESH)
                {
                    crate::error_report::startup_error_in(hwnd as isize, "startup.refresh", &error);
                }
            }
            common::invalidate(hwnd);
            return Some(0);
        }
        None
    }

    pub(super) fn close_message(&mut self, state: &Rc<RefCell<PaneApp>>, hwnd: HWND, msg: u32) -> Option<isize> {
        if msg == WM_CLOSE {
            if !lifecycle::close(state, hwnd, &mut self.input.pending_styles) {
                unsafe {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
            return Some(0);
        }
        if msg == WM_DESTROY {
            self.classification_page.on_leave_page(hwnd);
            self.animation.glass_warmup = None;
            self.animation.reveal_motions.clear();
            self.animation.timer.sync(hwnd, false);
            unsafe {
                KillTimer(hwnd, UPDATE_TIMER);
                KillTimer(hwnd, STARTUP_TIMER);
                KillTimer(hwnd, SELECT_SETTING_TIMER);
                KillTimer(hwnd, FONT_LOAD_TIMER);
                KillTimer(hwnd, REVEAL_TIMER);
            }
            return Some(0);
        }
        None
    }

    pub(super) fn cursor_message(&self, message: Message, scale: f32) -> Option<isize> {
        let Message { hwnd, msg, lp, .. } = message;
        if msg == WM_SETCURSOR
            && u32::from(lp as u16) == HTCLIENT
            && matches!(self.nav.page, FONTS_PAGE | CLASSIFICATION_PAGE)
            && let Some(scene) = self.cached_scene.as_ref()
        {
            let mut point = windows_sys::Win32::Foundation::POINT::default();
            unsafe {
                GetCursorPos(&raw mut point);
                ScreenToClient(hwnd, &raw mut point);
            }
            let x = point.x as f32 / scale;
            let y = point.y as f32 / scale;
            if self.nav.page == CLASSIFICATION_PAGE
                && scene.hit_test_with_rules(x, y).is_some_and(|i| {
                    matches!(scene.controls[i].action, Action::Classification(classification::Command::Input(_)))
                })
            {
                unsafe {
                    SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_IBEAM));
                }
                return Some(1);
            }
            if self.nav.page == FONTS_PAGE && font_search_hit(scene, x, y) {
                let clear = scene
                    .controls
                    .iter()
                    .any(|c| matches!(c.action, Action::FontSearch) && c.selected && x >= c.bounds.right - 40.0);
                unsafe {
                    SetCursor(LoadCursorW(std::ptr::null_mut(), if clear { IDC_ARROW } else { IDC_IBEAM }));
                }
                return Some(1);
            }
        }
        None
    }

    pub(super) fn needs_scene(&mut self, message: Message) -> bool {
        let Message { hwnd, msg, wp, .. } = message;
        // Hook synchronization can repaint/activate this window while the
        // workspace is mutably borrowed. Render the last complete snapshot
        // during that reentry; unrelated native messages need no snapshot.
        if !matches!(
            msg,
            WM_PAINT
                | SELECT_SETTING
                | WM_SIZE
                | WM_ACTIVATE
                | WM_ACTIVATEAPP
                | WM_WINDOWPOSCHANGED
                | WM_SHOWWINDOW
                | WM_MOUSEWHEEL
                | WM_MOUSEMOVE
                | WM_MOUSELEAVE
                | WM_NCMOUSEMOVE
                | WM_LBUTTONDOWN
                | WM_LBUTTONUP
                | WM_CAPTURECHANGED
                | WM_CANCELMODE
                | WM_KEYDOWN
                | WM_SYSKEYDOWN
        ) {
            return false;
        }
        // WindowHost handles minimized paints. Position and activation
        // messages can also trigger layout. Keep queued selections flowing.
        if !matches!(msg, WM_PAINT | SELECT_SETTING)
            && ((msg == WM_SIZE && wp == SIZE_MINIMIZED as usize) || unsafe { IsIconic(hwnd) != 0 })
        {
            if msg == WM_SIZE {
                // A focused EDIT is a separate popup. Hide it before skipping
                // layout, which normally synchronizes its visibility.
                self.fonts.font_editor.set_visible(false);
                self.animation.timer.sync(hwnd, false);
                self.input.hover = None;
                self.input.scroll_hover = None;
                self.animation.interface_motion.brand_pointer = None;
                self.scene_key = None;
            }
            return false;
        }
        true
    }
}
