//! Execute settings controls; local UI changes stay separate from app borrows.
use luciddesk_ui::control_style as icon;
use super::*;
use crate::error_report::{error_in, open_failed, with_cause};
use crate::updates::dialog::{self, ShowError};
use windows_sys::Win32::Foundation::HWND;
use windows::{Win32::Foundation::HWND as WindowHandle, checked::copy_text};

#[track_caller]
fn setting_failure(
    hwnd: HWND, component: &str, message: &'static str, cause: &(dyn std::error::Error + 'static),
) {
    with_cause(hwnd as isize, component, crate::i18n::text("error-operation-title"),
        crate::i18n::text(message), cause);
}

#[track_caller]
fn copy_setting(hwnd: HWND, component: &str, text: &str) -> bool {
    if let Err(error) = copy_text(WindowHandle(hwnd), text) {
        setting_failure(hwnd, component, "error-copy-clipboard", &error);
        return false;
    }
    true
}

pub(super) struct Context<'a> {
    pub action_sender: &'a std::sync::mpsc::Sender<Action>,
    pub program_wake: &'a wake::Wake,
    pub state: &'a Rc<RefCell<PaneApp>>,
    pub hwnd: windows_sys::Win32::Foundation::HWND,
    pub selected: PanelId,
    pub appearance: (PanelTheme, Backdrop),
    pub dark: bool,
    pub scale: f32,
    pub backup_view: &'a recovery::View,
    pub maintenance: &'a mut Option<Rc<std::cell::Cell<bool>>>,
    pub font_search: windows_sys::Win32::Foundation::HWND,
    pub all_fonts: &'a [String],

    pub page: &'a mut usize,
    pub editing_theme: &'a mut bool,
    pub selected_plugin: &'a mut Option<String>,
    pub focus: &'a mut Option<usize>,
    pub hover: &'a mut Option<usize>,
    pub backup_policy: &'a mut recovery::Policy,
    pub backup_offset: &'a mut usize,
    pub classification_page: &'a mut classification::PageController,
    pub scroll_offset: &'a mut f32,
    pub folder_entry_mode: &'a mut folder::EntryMode,
    pub folder_defaults: &'a mut folder::Defaults,
    pub layout_defaults: &'a mut layout_defaults::Mode,
    pub style_input: &'a mut Option<(bool, String)>,
    pub startup: &'a mut crate::startup::Controller,
    pub diagnostics_copied: &'a mut bool,
    pub skill_prompt_copied: &'a mut bool,
    pub updates: &'a Rc<RefCell<crate::updates::Controller>>,
    pub recording_show_panels: &'a mut bool,
    pub recording_peek: &'a mut bool,
    pub host: &'a mut WindowHost,
    pub font_choices: &'a mut Vec<String>,
    pub fonts_loaded: &'a mut bool,
    pub font_load_failed: &'a mut bool,
    pub toggle_motion: &'a mut motions::ToggleMotions,
}

pub(super) fn execute(context: Context<'_>, action: &Action, bounds: Option<Rect>) -> bool {
    let state = context.state;
    let hwnd = context.hwnd;
    let selected = context.selected;
    let appearance = context.appearance;
    let panel_dark = || state.borrow().workspace.panel_theme_override().map_or(context.dark, theme::is_dark);
    let scale = context.scale;
    let backup_view = context.backup_view;
    let font_search = context.font_search;
    let all_fonts = context.all_fonts;
    let mut invalidate = false;
    match action {
        Action::OpenOrganizer => {
            if let Err(error) = classification::show_organize_preview(state, hwnd) {
                error_in(hwnd as isize, "settings.organizer.open", &error);
            }
        }
        Action::ClassificationAuto(enabled) => {
            if let Err(error) = classification::set_auto_organize(state, *enabled) {
                error_in(hwnd as isize, "settings.classification.auto", &error);
            }
            invalidate = true;
        }
        Action::Classification(command) => {
            context.classification_page.invoke(state, hwnd, appearance, *command, context.focus, context.hover);
            invalidate = true;
        }
        Action::OrganizeTab(_) => {}
        Action::Dropdown(options) => {
            if let Some(bounds) = bounds {
                controls::open_dropdown(hwnd, appearance, scale, bounds, options, context.action_sender.clone());
            }
        }
        Action::PluginEnabled(id, enabled) => {
            if let Err(error) = plugin_page::set_enabled(state, id, *enabled) { crate::error_report::plugin_error_in(hwnd as isize, "settings.plugin.enable", &error); }
            invalidate = true;
        }
        Action::PluginPage(id) => {
            *context.recording_peek = false; *context.recording_show_panels = false;
            *context.style_input = None;
            *context.selected_plugin = Some(id.clone());
            *context.page = 15;
            *context.scroll_offset = 0.0;
            *context.focus = None;
            *context.hover = None;
            context.toggle_motion.clear();
            invalidate = true;
        }
        Action::PluginAction(id, action) => {
            if let Err(error) = plugin_content::execute(state, selected, id, action.clone()) { crate::error_report::plugin_error_in(hwnd as isize, "settings.plugin.action", &error); }
            invalidate = true;
        }
        Action::BackupStatus => {
            let message = backup_view.status.clone();
            if let Err(error) = window::try_defer_action(move || {
                crate::error_report::show(hwnd as isize, "settings.backup", crate::i18n::text("ui-view-details"), &message.render(), luciddesk_ui::dialogs::MessageKind::Information);
            }) {
                setting_failure(hwnd, "settings.backup.status", "backup-request-not-scheduled", &error);
            }
        }
        Action::Change(Event::ReloadConfig) => {
            let Some(feedback) = context.maintenance.as_ref() else { return false; };
            feedback.set(false);
            let feedback = Rc::downgrade(feedback);
            recovery::request_with_success(state, &Event::ReloadConfig, move || {
                if let Some(feedback) = feedback.upgrade() {
                    feedback.set(true);
                    unsafe { InvalidateRect(hwnd, std::ptr::null(), 0); }
                }
            });
        }
        Action::BackupAdvanced => {
            *context.maintenance = context.maintenance.is_none().then(Rc::default);
            invalidate = true;
        }
        Action::BackupPage(direction) => {
            let count = BACKUP_PAGE_SIZE;
            *context.backup_offset = if *direction < 0 {
                context.backup_offset.saturating_sub(count)
            } else {
                *context.backup_offset + count
            };
            invalidate = true;
            *context.scroll_offset = 0.0;
            *context.focus = None;
        }
        Action::BackupPolicy(value) => {
            let saved = value.save(&state.borrow().store);
            match saved {
                Ok(()) => {
                    *context.backup_policy = *value;
                    invalidate = true;
                }
                Err(error) => error_in(hwnd as isize, "settings.backup.policy", &error),
            }
        }
        Action::BackupRecord(path) => {
            let state = Rc::clone(&state);
            let path = path.clone();
            let anchor = if let Some(bounds) = bounds {
                crate::pane::menu::Anchor::Button(controls::screen_anchor(hwnd, bounds, scale))
            } else {
                let mut point = windows_sys::Win32::Foundation::POINT::default();
                unsafe {
                    GetCursorPos(&raw mut point);
                }
                crate::pane::menu::Anchor::Point(point)
            };
            if let Err(error) = window::try_defer_action(move || {
                if unsafe { IsWindow(hwnd) } == 0 {
                    return;
                }
                let rows = vec![
                    crate::pane::menu::entry(2, crate::i18n::text("ui-export"), icon::EXPORT_ICON, ""),
                    crate::pane::menu::entry(0, "", "", ""),
                    crate::pane::menu::entry(3, crate::i18n::text("ui-delete"), icon::DELETE, ""),
                ];
                let result = crate::pane::menu::show_entries(
                    hwnd,
                    anchor,
                    appearance.0,
                    crate::pane::menu::FlyoutMaterial::Standard(appearance.1),
                    rows,
                );
                let event = match result {
                    2 => Some(Event::ExportBackupPath(path)),
                    3 => Some(Event::DeleteBackup(path)),
                    _ => None,
                };
                if let Some(event) = event {
                    recovery::request(&state, &event);
                }
            }) {
                setting_failure(hwnd, "settings.backup.menu", "backup-request-not-scheduled", &error);
            }
        }
        Action::FolderEntryMode(value) => {
            let saved = value.save(&state.borrow().store);
            match saved {
                Ok(()) => {
                    *context.folder_entry_mode = *value;
                    state.borrow().refresh_panel_settings();
                    invalidate = true;
                }
                Err(error) => error_in(hwnd as isize, "settings.folder.entry", &error),
            }
        }
        Action::LayoutDefaults(value) => {
            if *context.layout_defaults == *value { return false; }
            let saved = events::view_defaults::arrangement(&mut state.borrow_mut(), *value);
            match saved {
                Ok(()) => {
                    *context.layout_defaults = *value;
                    invalidate = true;
                }
                Err(error) => error_in(hwnd as isize, "settings.layout", &error),
            }
        }
        Action::FolderDefaults(value) => {
            let saved = events::view_defaults::folders(&mut state.borrow_mut(), *value);
            match saved {
                Ok(()) => {
                    *context.folder_defaults = *value;
                    invalidate = true;
                }
                Err(error) => error_in(hwnd as isize, "settings.folder.defaults", &error),
            }
        }
        Action::StyleInput(percentage) => {
            *context.style_input = Some((*percentage, String::new()));
            invalidate = true;
        }
        Action::SolidColor => {
            *context.page = 7;
            *context.focus = None;
            *context.hover = None;
            invalidate = true;
        }
        Action::AccentColorEdit => {
            *context.page = ACCENT_COLOR_PAGE;
            *context.focus = None;
            *context.hover = None;
            invalidate = true;
        }
        Action::AccentPreset(color) => {
            if let Err(error) = handle(
                &state,
                selected,
                Event::SetAccentColor(luciddesk_core::AccentColor::Custom(*color)),
            ) {
                error_in(hwnd as isize, "settings.accent", &error);
            }
        }
        Action::AccentReset => {
            match handle(
                &state,
                selected,
                Event::SetAccentColor(luciddesk_core::AccentColor::System),
            ) {
                Ok(_) => {
                    *context.page = 0;
                    *context.focus = None;
                    *context.hover = None;
                    invalidate = true;
                }
                Err(error) => error_in(hwnd as isize, "settings.accent", &error),
            }
        }
        Action::ColorPreset(color) => {
            if let Backdrop::Solid { opacity, .. } = appearance.1 {
                if let Err(error) = handle(
                    &state,
                    selected,
                    Event::Material(Backdrop::Solid {
                        color: *color,
                        opacity,
                    }),
                ) {
                    error_in(hwnd as isize, "settings.color", &error);
                }
            }
        }
        Action::StrengthReset => {
            if let Err(error) = handle(&state, selected, Event::Material(appearance.1.base())) {
                error_in(hwnd as isize, "settings.material.strength", &error);
            }
        }
        Action::SolidReset => {
            let value = Backdrop::solid_default(panel_dark());
            if let Err(error) = handle(&state, selected, Event::Material(value)) {
                error_in(hwnd as isize, "settings.color", &error);
            }
        }
        Action::Change(Event::Material(Backdrop::Solid { .. })) => {
            let value = solid_style(&state.borrow().store, panel_dark());
            if let Err(error) = handle(&state, selected, Event::Material(value)) {
                error_in(hwnd as isize, "settings.material", &error);
            }
        }
        Action::CliEnabled(enabled) => {
            let result = state
                .borrow()
                .store
                .save_preference("cli_enabled", &enabled.to_string());
            if let Err(error) = result {
                setting_failure(hwnd, "settings.cli", "error-save-setting", &error);
            }
            invalidate = true;
        }
        Action::CopySkillPrompt => {
            *context.skill_prompt_copied = match agent::installation_prompt() {
                Ok(prompt) => copy_setting(hwnd, "settings.skill.copy", &prompt),
                Err(error) => {
                    error_in(hwnd as isize, "settings.skill.prepare", &error);
                    false
                }
            };
            invalidate = true;
        }
        Action::LogLevel(level) => {
            let result = state
                .borrow()
                .store
                .save_preference("log_level", &level.label().to_ascii_lowercase());
            match result {
                Ok(()) => luciddesk_diagnostics::set_level(*level),
                Err(error) => setting_failure(hwnd, "settings.log_level", "error-save-setting", &error),
            }
            invalidate = true;
        }
        Action::GraphicsMode(mode) => {
            if let Err(error) = graphics::save(state, "graphics_mode", mode.as_str()) {
                error_in(hwnd as isize, "settings.graphics.mode", &error);
            }
            invalidate = true;
        }
        Action::GraphicsAdapter(id) => {
            if let Err(error) = graphics::save(state, "graphics_adapter", id) {
                error_in(hwnd as isize, "settings.graphics.adapter", &error);
            }
            invalidate = true;
        }
        Action::Language(code) => {
            let result = state.borrow().store.save_preference("language", code);
            if let Err(error) = result {
                setting_failure(hwnd, "settings.language", "error-save-setting", &error);
            }
            invalidate = true;
        }
        Action::Startup(enabled) => {
            let request = crate::startup::Request::SetEnabled {
                enabled: *enabled,
                expected: context.startup.state().status,
            };
            if let Err(error) = start_login_operation(context.startup, hwnd, request) {
                crate::error_report::startup_error_in(hwnd as isize, "startup.set", &error);
            }
            invalidate = true;
        }
        Action::RefreshStartup(report_error) => {
            if let Err(error) = start_login_operation(
                context.startup,
                hwnd,
                crate::startup::Request::Refresh {
                    report_error: *report_error,
                },
            ) {
                crate::error_report::startup_error_in(hwnd as isize, "startup.refresh", &error);
            }
            invalidate = true;
        }
        Action::StartupTransfer => {
            let sender = context.action_sender.clone();
            let confirmation = context.startup.confirmation();
            if let Err(error) = window::try_defer_action(move || {
                if unsafe { IsWindow(hwnd) == 0 || IsWindowEnabled(hwnd) == 0 } { return; }
                let transfer = match crate::startup::Transfer::preview() {
                    Ok(transfer) => transfer,
                    Err(error) => {
                        controls::post_setting_action(hwnd, &sender, Action::RefreshStartup(false));
                        crate::error_report::startup_error_in(hwnd as isize, "startup.transfer.preview", &error);
                        return;
                    }
                };
                let from = transfer.from().display().to_string();
                let to = transfer.to().display().to_string();
                if crate::error_report::confirm_details(
                    hwnd as isize,
                    crate::i18n::text("startup-transfer-title"),
                    crate::i18n::text("startup-transfer-intro"),
                    &[
                        luciddesk_ui::dialogs::ConfirmDetail {
                            label: crate::i18n::text("startup-transfer-from"),
                            value: &from,
                        },
                        luciddesk_ui::dialogs::ConfirmDetail {
                            label: crate::i18n::text("startup-transfer-to"),
                            value: &to,
                        },
                    ],
                    crate::i18n::text("startup-transfer-note"),
                    luciddesk_ui::dialogs::MessageKind::Information,
                    crate::i18n::text("startup-transfer-action"),
                ) && let Err(error) = confirmation.submit(transfer, || watch_startup(hwnd)) {
                    if unsafe { IsWindow(hwnd) != 0 } {
                        crate::error_report::startup_error_in(hwnd as isize, "startup.transfer", &error);
                    } else {
                        crate::error_report::log("startup.transfer", &error);
                    }
                }
            }) {
                with_cause(hwnd as isize, "startup.transfer.schedule", crate::i18n::text("error-operation-title"),
                    &open_failed(crate::i18n::text("startup-transfer-title")), &error);
            }
        }
        Action::CopyDiagnostics => {
            let snapshot = diagnostics::Snapshot::capture(&state.borrow());
            let report = snapshot.report();
            *context.diagnostics_copied = copy_setting(hwnd, "settings.diagnostics.copy", &report);
            invalidate = true;
        }
        Action::Update => {
            if !context.updates.borrow().busy() {
                if state.borrow().runtime.is_none()
                    && unsafe { SetTimer(hwnd, UPDATE_TIMER, 200, None) } == 0
                {
                    setting_failure(hwnd, "update.check.timer", "update-failed", &std::io::Error::last_os_error());
                } else {
                    let result = context.updates.borrow_mut().check();
                    if let Err(error) = result {
                        crate::error_report::reason_in(hwnd as isize, "update.check", crate::i18n::text("update-failed"), &error);
                    }
                    state.borrow().wake.notify();
                }
                invalidate = true;
            }
        }
        Action::CurrentReleaseNotes => {
            if let Err(error) = window::try_defer_action(move || {
                if unsafe { IsWindow(hwnd) == 0 || IsWindowEnabled(hwnd) == 0 } { return; }
                if !crate::updates::dialog::show_current_notes(hwnd as isize, appearance.1.kind()) {
                    crate::error_report::with_detail(hwnd as isize, "update.notes.open", crate::i18n::text("error-operation-title"),
                        &open_failed(crate::i18n::text("update-current-notes")), "Could not open current release notes");
                }
            }) {
                with_cause(hwnd as isize, "update.notes.schedule", crate::i18n::text("error-operation-title"),
                    &open_failed(crate::i18n::text("update-current-notes")), &error);
            }
        }
        Action::ViewUpdate => {
            let updates = Rc::clone(context.updates);
            let state = Rc::clone(state);
            if let Err(error) = window::try_defer_action(move || {
                if unsafe { IsWindow(hwnd) == 0 || IsWindowEnabled(hwnd) == 0 } { return; }
                let owner = hwnd as isize;
                let result = dialog::show(owner, &updates, appearance.1.kind());
                if unsafe { IsWindow(hwnd) } == 0 { return; }
                match result {
                    Err(ShowError::Create) => crate::error_report::with_detail(owner, "update.dialog", crate::i18n::text("error-operation-title"),
                        &open_failed(crate::i18n::text("update-title")), "Could not open the update dialog"),
                    Err(ShowError::Action(error)) => crate::error_report::reason_in(owner, "update.dialog", crate::i18n::text("update-operation-failed"), &error),
                    Ok(()) => {}
                }
                if state.borrow().runtime.is_none() && updates.borrow().busy()
                    && unsafe { SetTimer(hwnd, UPDATE_TIMER, 200, None) } == 0
                {
                    setting_failure(hwnd, "update.dialog.timer", "update-failed", &std::io::Error::last_os_error());
                }
                state.borrow().wake.notify();
                refresh_snapshot(hwnd);
            }) {
                with_cause(hwnd as isize, "update.dialog.schedule", crate::i18n::text("error-operation-title"),
                    &open_failed(crate::i18n::text("update-title")), &error);
            }
        }
        Action::CancelUpdate => {
            let result = context.updates.borrow_mut().cancel_install();
            if let Err(error) = result {
                crate::error_report::reason_in(hwnd as isize, "update.cancel", crate::i18n::text("update-operation-failed"), &error);
            }
            state.borrow().wake.notify();
            invalidate = true;
        }
        Action::UpdateRoute(key) => {
            if !context.updates.borrow().installer_running() {
                let result = state.borrow().store.save_preference("update_route", key);
                match result {
                    Ok(()) => {
                        context.updates.borrow_mut().set_route(key);
                        state.borrow().wake.notify();
                    }
                    Err(error) => setting_failure(hwnd, "update.route", "error-save-setting", &error),
                }
                invalidate = true;
            }
        }
        Action::AutoCheckUpdates(enabled) => {
            let result = state.borrow().store.save_preference("auto_check_updates", &enabled.to_string());
            match result {
                Ok(()) => {
                    context.updates.borrow_mut().set_automatic_enabled(*enabled, std::time::Instant::now());
                    state.borrow().wake.notify();
                }
                Err(error) => setting_failure(hwnd, "update.automatic", "error-save-setting", &error),
            }
            invalidate = true;
        }
        Action::ProjectLink(url) => {
            let open = |url: &str| luciddesk_shell::open_shell_identity(
                hwnd as isize,
                &luciddesk_core::ShellIdentity::Namespace {
                    parsing_name: url.into(),
                },
            );
            let result = match open(url) {
                Err(_) if *url == crate::updates::STORE_PAGE => open(crate::updates::STORE_WEB_PAGE),
                result => result,
            };
            if let Err(error) = result {
                setting_failure(hwnd, "settings.link.open", "error-open-link", &error);
            }
        }
        Action::RefreshProgramStatus => {
            host::refresh_programs(*context.page);
            context.program_wake.notify();
        }
        Action::DesktopDoubleClick(enabled) => {
            let result = state.borrow().store.save_preference(desktop_toggle::PREFERENCE,
                if *enabled { "1" } else { "0" }).map_err(|error| error.to_string());
            if let Err(error) = result.and_then(|()| desktop_toggle::maintain(state)) {
                error_in(hwnd as isize, "settings.desktop_gesture", &error);
            }
            invalidate = true;
        }
        Action::ShowPanelsEnable => {
            let saved = {
                let s = state.borrow();
                let enabled = !show_hotkey::enabled(&s.store);
                show_hotkey::set_enabled(&s.store, enabled)
            };
            if let Err(error) = saved {
                error_in(hwnd as isize, "settings.hotkey", &error);
            }
            *context.recording_show_panels = false;
            invalidate = true;
        }
        Action::ShowPanelsShortcut => {
            *context.recording_show_panels = true;
            *context.recording_peek = false;
            invalidate = true;
        }
        Action::ShowPanelsReset => {
            let saved = show_hotkey::save(&state.borrow().store, show_hotkey::default_shortcut());
            if let Err(error) = saved {
                error_in(hwnd as isize, "settings.hotkey.reset", &error);
            }
            *context.recording_show_panels = false;
            invalidate = true;
        }
        Action::PeekShortcut => {
            *context.recording_peek = true;
            *context.recording_show_panels = false;
            invalidate = true;
        }
        Action::PreviewProvider(_)
        | Action::PeekEnable
        | Action::PeekReset => {
            let mut value = peek::settings();
            let result = (|| -> Result<(), String> {
                match action {
                    Action::PreviewProvider(provider) => value.provider = *provider,
                    Action::PeekEnable => {
                        value.enabled = !value.enabled;
                        *context.recording_peek = false;
                    }
                    Action::PeekReset => {
                        value.key = VK_SPACE;
                        value.modifiers = 0;
                    }
                    _ => unreachable!(),
                }
                if let Err(error) = peek::check_provider(value) {
                    peek::refresh_availability();
                    context.program_wake.notify();
                    return Err(error);
                }
                peek::save(&state.borrow().store, value)?;
                if matches!(action, Action::PreviewProvider(_)) {
                    peek::refresh_availability();
                    context.program_wake.notify();
                }
                Ok(())
            })();
            if let Err(error) = result {
                error_in(hwnd as isize, "settings.preview", &error);
            }
            invalidate = true;
        }
        Action::Window(command) => window_command(hwnd, *command),
        Action::ClearFontSearch => unsafe {
            SetWindowTextW(font_search, windows_sys::w!(""));
            SetFocus(font_search);
            *context.font_choices = all_fonts.to_vec();
            *context.scroll_offset = 0.0;
            invalidate = true;
        },
        Action::FontSearch => unsafe {
            SetFocus(font_search);
        },
        Action::Font(name) => {
            let result = (|| -> Result<(), String> {
                fonts::save(&state.borrow().store, name)?;
                context.host.refresh_typography().map_err(|e| e.to_string())?;
                refresh_font_views(state, rename::cancel);
                Ok(())
            })();
            if let Err(error) = result {
                error_in(hwnd as isize, "settings.font", &error);
            }
            invalidate = true;
        }
        Action::Page(value) => {
            *context.selected_plugin = None;
            if *value == 13
                && let Err(error) = start_login_operation(context.startup, hwnd, crate::startup::Request::AUTO_REFRESH)
            {
                crate::error_report::startup_error_in(hwnd as isize, "startup.refresh", &error);
            }
            if *value == 11 {
                *context.font_choices = all_fonts.to_vec();
                if *context.font_load_failed {
                    *context.fonts_loaded = false;
                    *context.font_load_failed = false;
                }
                if !font_search.is_null() {
                    unsafe {
                        SetWindowTextW(font_search, windows_sys::w!(""));
                    }
                }
            }
            *context.recording_peek = false;
            *context.recording_show_panels = false;
            *context.diagnostics_copied = false;
            *context.page = *value;
            context.toggle_motion.clear();
            *context.focus = None;
        }
        Action::GridSize(_)
        | Action::Radius(_)
        | Action::SnapGap(_)
        | Action::Opacity(_)
        | Action::Strength(_)
        | Action::Channel(_, _)
        | Action::AccentChannel(_, _) => {}
        Action::Change(Event::Material(value)) if value.strength().is_some() => {
            let backdrop = material_style(&state.borrow().store, *value);
            if let Err(error) = handle(&state, selected, Event::Material(backdrop)) {
                error_in(hwnd as isize, "settings.material", &error);
            }
        }
        Action::ThemePreset(preset) => {
            if let Err(error) = preset.select(state, selected, context.editing_theme) {
                error_in(hwnd as isize, "settings.theme", &error);
            }
            invalidate = true;
        }
        Action::Change(event) => {
            if let Err(e) = handle(&state, selected, event.clone()) {
                error_in(hwnd as isize, "settings.change", &e);
            } else if matches!(event, Event::Theme(_) | Event::DefaultPanelTheme(_)) {
                // Keep both controls visible even if an intermediate choice matches a preset.
                *context.editing_theme = true;
            }
        }
    }
    // A settings action must not depend on a future timer or an unrelated
    // snapshot change to display its result.
    invalidate || matches!(action, Action::Change(_))
}

/// Destroying a focused editor can synchronously reenter the owning pane.
pub(super) fn refresh_font_views(
    state: &Rc<RefCell<PaneApp>>,
    mut cancel: impl FnMut(windows_sys::Win32::Foundation::HWND),
) {
    let windows: Vec<_> = state
        .borrow()
        .views
        .iter()
        .map(|view| view.window.hwnd().cast())
        .collect();
    for hwnd in windows {
        cancel(hwnd);
    }
    let mut owner = state.borrow_mut();
    refresh_changed_views(&mut owner, true);
    for view in &owner.views {
        unsafe {
            InvalidateRect(view.window.hwnd().cast(), std::ptr::null(), 0);
        }
    }
    if let Some((_, panel)) = &owner.panel_settings {
        window::common::invalidate(panel.hwnd());
    }
    if let Some(organizer) = &owner.organizer {
        window::common::invalidate(organizer.hwnd().cast());
    }
    owner.wake.notify();
}
