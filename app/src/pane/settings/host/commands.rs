//! Exhaustive settings command dispatch. Commands with native or storage
//! dependencies receive a small target and the specific values they update.
use super::*;
use actions::Target;

impl SettingsWindow {
    /// Returns whether the cached scene needs a rebuild. Pure window actions
    /// and navigation use the window message or page change for their refresh.
    pub(super) fn execute(
        &mut self,
        target: Target<'_>,
        action: &Action,
        bounds: Option<Rect>,
        frame: Frame,
    ) -> bool {
        let Target { state, hwnd, appearance } = target;
        let Frame { dark, scale, .. } = frame;
        let selected = self.nav.selected;
        match action {
            Action::Change(event) => return self.apply_change(target, event, dark),
            Action::Page(page) => {
                self.select_page(hwnd, *page);
                return false;
            }
            Action::Window(command) => {
                window_command(hwnd, *command);
                return false;
            }
            Action::Dropdown(options) => {
                if let Some(bounds) = bounds {
                    controls::open_dropdown(hwnd, appearance, scale, bounds, options, self.action_sender.clone());
                }
                return false;
            }

            Action::OpenOrganizer => {
                target.open_organizer();
                return false;
            }
            Action::ClassificationAuto(enabled) => target.classification_auto(*enabled),
            Action::Classification(command) => self.classification_page.invoke(
                state,
                hwnd,
                appearance,
                *command,
                &mut self.input.focus,
                &mut self.input.hover,
            ),
            Action::OrganizeTab(_) => return false,
            Action::PluginEnabled(id, enabled) => target.plugin_enabled(id, *enabled),
            Action::PluginPage(id) => self.select_plugin(id),
            Action::PluginAction(id, action) => target.plugin_action(selected, id, action),

            Action::BackupStatus => {
                target.backup_status(&self.snapshot.backup_view);
                return false;
            }
            Action::BackupAdvanced => self.maintenance = self.maintenance.is_none().then(Rc::default),
            Action::BackupPage(direction) => self.step_backup(*direction),
            Action::BackupPolicy(value) => return target.backup_policy(&mut self.snapshot.backup_policy, *value),
            Action::BackupRecord(path) => {
                target.backup_record(path, bounds, scale);
                return false;
            }
            Action::FolderEntryMode(value) => {
                return target.folder_mode(&mut self.snapshot.folder_entry_mode, *value);
            }
            Action::LayoutDefaults(value) => {
                return target.arrangement(&mut self.snapshot.layout_defaults, *value);
            }
            Action::FolderDefaults(value) => {
                return target.folder_defaults(&mut self.snapshot.folder_defaults, *value);
            }

            Action::StyleInput(percentage) => self.input.style_input = Some((*percentage, String::new())),
            Action::SolidColor => self.open_color_page(SOLID_COLOR_PAGE),
            Action::AccentColorEdit => self.open_color_page(ACCENT_COLOR_PAGE),
            Action::AccentPreset(color) => {
                target.accent(selected, luciddesk_core::AccentColor::Custom(*color));
                return false;
            }
            Action::AccentReset => {
                if !target.accent(selected, luciddesk_core::AccentColor::System) {
                    return false;
                }
                self.open_color_page(APPEARANCE_PAGE);
            }
            Action::ColorPreset(color) => {
                if let Backdrop::Solid { opacity, .. } = appearance.1 {
                    target.material(selected, Backdrop::Solid { color: *color, opacity }, "settings.color");
                }
                return false;
            }
            Action::StrengthReset => {
                target.material(selected, appearance.1.base(), "settings.material.strength");
                return false;
            }
            Action::SolidReset => {
                target.material(selected, Backdrop::solid_default(target.panel_dark(dark)), "settings.color");
                return false;
            }
            Action::ThemePreset(preset) => {
                if let Err(error) = preset.select(state, selected, &mut self.nav.editing_theme) {
                    error_in(hwnd as isize, "settings.theme", &error);
                }
            }
            // Input events route these through PendingStyles.
            Action::GridSize(_)
            | Action::Radius(_)
            | Action::SnapGap(_)
            | Action::Opacity(_)
            | Action::Strength(_)
            | Action::Channel(_, _)
            | Action::AccentChannel(_, _) => return false,

            Action::CliEnabled(enabled) => target.cli_enabled(*enabled),
            Action::CopySkillPrompt => target.copy_prompt(&mut self.skill_prompt_copied),
            Action::LogLevel(level) => target.log_level(*level),
            Action::GraphicsMode(mode) => {
                target.graphics("graphics_mode", mode.as_str(), "settings.graphics.mode");
            }
            Action::GraphicsAdapter(id) => target.graphics("graphics_adapter", id, "settings.graphics.adapter"),
            Action::Language(code) => target.language(code),
            Action::Startup(enabled) => target.startup(&mut self.startup, *enabled),
            Action::RefreshStartup(report) => target.refresh_startup(&mut self.startup, *report),
            Action::StartupTransfer => {
                target.startup_transfer(&self.startup, &self.action_sender);
                return false;
            }
            Action::CopyDiagnostics => target.copy_diagnostics(&mut self.diagnostics_copied),
            Action::Update => return target.check_updates(&self.updates),
            Action::CurrentReleaseNotes => {
                target.notes();
                return false;
            }
            Action::ViewUpdate => {
                target.show_update(&self.updates);
                return false;
            }
            Action::CancelUpdate => target.cancel_update(&self.updates),
            Action::UpdateRoute(key) => return target.update_route(&self.updates, key),
            Action::AutoCheckUpdates(enabled) => target.automatic_updates(&self.updates, *enabled),
            Action::ProjectLink(url) => {
                target.link(url);
                return false;
            }
            Action::RefreshProgramStatus => {
                refresh_programs(self.nav.page);
                self.program_probes.wake.notify();
                return false;
            }
            Action::DesktopDoubleClick(enabled) => target.desktop_double_click(*enabled),
            Action::ShowPanelsEnable | Action::ShowPanelsReset => {
                target.panel_hotkey(matches!(action, Action::ShowPanelsReset));
                if self.input.recording == Some(ShortcutTarget::ShowPanels) {
                    self.input.recording = None;
                }
            }
            Action::ShowPanelsShortcut | Action::PeekShortcut => {
                self.input.recording = ShortcutTarget::from_action(action);
            }
            Action::PreviewProvider(_) | Action::PeekEnable | Action::PeekReset => {
                self.apply_preview_settings(state, hwnd, action);
            }
            Action::ClearFontSearch => {
                self.fonts.clear_search();
                self.scroll.offset = 0.0;
            }
            Action::FontSearch => {
                unsafe {
                    SetFocus(self.fonts.font_editor.hwnd);
                }
                return false;
            }
            Action::Font(name) => target.font(&mut self.host, name),
        }
        true
    }

    fn select_plugin(&mut self, id: &str) {
        self.input.recording = None;
        self.input.style_input = None;
        self.nav.selected_plugin = Some(id.to_owned());
        self.nav.page = PLUGINS_PAGE;
        self.scroll.offset = 0.0;
        self.input.focus = None;
        self.input.hover = None;
        self.animation.toggle_motion.clear();
    }

    fn step_backup(&mut self, direction: isize) {
        self.nav.backup_offset = if direction < 0 {
            self.nav.backup_offset.saturating_sub(BACKUP_PAGE_SIZE)
        } else {
            self.nav.backup_offset + BACKUP_PAGE_SIZE
        };
        self.scroll.offset = 0.0;
        self.input.focus = None;
    }

    fn open_color_page(&mut self, page: usize) {
        self.nav.page = page;
        self.input.focus = None;
        self.input.hover = None;
    }

    fn apply_change(&mut self, target: Target<'_>, event: &Event, dark: bool) -> bool {
        let Target { state, hwnd, .. } = target;
        let selected = self.nav.selected;
        match event {
            Event::ReloadConfig => {
                let Some(feedback) = &self.maintenance else {
                    return false;
                };
                target.reload_config(feedback);
            }
            Event::Material(Backdrop::Solid { .. }) => {
                let value = solid_style(&state.borrow().store, target.panel_dark(dark));
                target.material(selected, value, "settings.material");
            }
            Event::Material(value) if value.strength().is_some() => {
                let backdrop = material_style(&state.borrow().store, *value);
                target.material(selected, backdrop, "settings.material");
            }
            _ => {
                if let Err(error) = handle(state, selected, event.clone()) {
                    error_in(hwnd as isize, "settings.change", &error);
                } else if matches!(event, Event::Theme(_) | Event::DefaultPanelTheme(_)) {
                    // Both controls stay visible even if an intermediate choice matches a preset.
                    self.nav.editing_theme = true;
                }
            }
        }
        true
    }

    fn select_page(&mut self, hwnd: HWND, page: usize) {
        let font_search = self.fonts.font_editor.hwnd;
        self.nav.selected_plugin = None;
        if page == GENERAL_PAGE
            && let Err(error) =
                start_login_operation(&mut self.startup, hwnd, crate::startup::Request::AUTO_REFRESH)
        {
            crate::error_report::startup_error_in(hwnd as isize, "startup.refresh", &error);
        }
        if page == FONTS_PAGE {
            self.fonts.font_choices.clone_from(&self.fonts.all_fonts);
            if self.fonts.font_load_failed {
                self.fonts.fonts_loaded = false;
                self.fonts.font_load_failed = false;
            }
            if !font_search.is_null() {
                unsafe {
                    SetWindowTextW(font_search, windows_sys::w!(""));
                }
            }
        }
        self.input.recording = None;
        self.diagnostics_copied = false;
        self.nav.page = page;
        self.animation.toggle_motion.clear();
        self.input.focus = None;
    }

    fn apply_preview_settings(&mut self, state: &Rc<RefCell<PaneApp>>, hwnd: HWND, action: &Action) {
        let mut value = peek::settings();
        let result = (|| -> Result<(), String> {
            match action {
                Action::PreviewProvider(provider) => value.provider = *provider,
                Action::PeekEnable => {
                    value.enabled = !value.enabled;
                    if self.input.recording == Some(ShortcutTarget::Peek) {
                        self.input.recording = None;
                    }
                }
                Action::PeekReset => {
                    value.key = VK_SPACE;
                    value.modifiers = 0;
                }
                _ => unreachable!(),
            }
            if let Err(error) = peek::check_provider(value) {
                peek::refresh_availability();
                self.program_probes.wake.notify();
                return Err(error);
            }
            peek::save(&state.borrow().store, value)?;
            if matches!(action, Action::PreviewProvider(_)) {
                peek::refresh_availability();
                self.program_probes.wake.notify();
            }
            Ok(())
        })();
        if let Err(error) = result {
            error_in(hwnd as isize, "settings.preview", &error);
        }
    }
}

impl FontPicker {
    fn clear_search(&mut self) {
        unsafe {
            SetWindowTextW(self.font_editor.hwnd, windows_sys::w!(""));
            SetFocus(self.font_editor.hwnd);
        }
        self.font_choices.clone_from(&self.all_fonts);
    }
}
