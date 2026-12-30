//! Execute settings controls; local UI changes stay separate from app borrows.
use super::*;
use windows::{Win32::Foundation::HWND as WindowHandle, checked::copy_text};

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
    pub reload_succeeded: &'a Rc<std::cell::Cell<bool>>,
    pub font_search: windows_sys::Win32::Foundation::HWND,
    pub all_fonts: &'a [String],

    pub page: &'a mut usize,
    pub editing_theme: &'a mut bool,
    pub selected_plugin: &'a mut Option<String>,
    pub focus: &'a mut Option<usize>,
    pub hover: &'a mut Option<usize>,
    pub backup_policy: &'a mut recovery::Policy,
    pub backup_offset: &'a mut usize,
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
            if let Err(error) = classification::show_rules(state) {
                window::error_for(hwnd, &error);
            }
        }
        Action::ClassificationAuto(enabled) => {
            if let Err(error) = classification::set_auto_organize(state, *enabled) {
                window::error_for(hwnd, &error);
            }
            invalidate = true;
        }
        Action::Classification(_) | Action::OrganizeTab(_) => {}
        Action::Dropdown(options) => {
            if let Some(bounds) = bounds {
                controls::open_dropdown(hwnd, appearance, scale, bounds, options, context.action_sender.clone());
            }
        }
        Action::PluginEnabled(id, enabled) => {
            if let Err(error) = plugin_page::set_enabled(state, id, *enabled) { window::error_for(hwnd, &error); }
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
            if let Err(error) = plugin_content::execute(state, selected, id, action.clone()) { window::error_for(hwnd, &error); }
            invalidate = true;
        }
        Action::BackupStatus => {
            let message = backup_view.status.clone();
            window::defer_action(move || {
                crate::error_report::show(hwnd as isize, "settings.backup", crate::i18n::text("ui-view-details"), &message.render(), luciddesk_window::MessageKind::Information);
            });
        }
        Action::Change(Event::ReloadConfig) => {
            context.reload_succeeded.set(false);
            let feedback = Rc::downgrade(context.reload_succeeded);
            recovery::request_with_success(state, &Event::ReloadConfig, move || {
                if let Some(feedback) = feedback.upgrade() {
                    feedback.set(true);
                    unsafe { InvalidateRect(hwnd, std::ptr::null(), 0); }
                }
            });
        }
        Action::BackupAdvanced => {
            *context.page = 10;
            invalidate = true;
            *context.focus = None;
        }
        Action::BackupPage(direction) => {
            let count = 6;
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
                Err(error) => window::error_for(hwnd, &error),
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
            window::defer_action(move || {
                if unsafe { IsWindow(hwnd) } == 0 {
                    return;
                }
                let rows = vec![
                    crate::pane::menu::entry(1, crate::i18n::text("ui-restore-06f9"), "\u{e777}", ""),
                    crate::pane::menu::entry(2, crate::i18n::text("ui-export"), "\u{ede1}", ""),
                    crate::pane::menu::entry(0, "", "", ""),
                    crate::pane::menu::entry(3, crate::i18n::text("ui-delete"), "\u{e74d}", ""),
                ];
                let result = crate::pane::menu::show_entries(
                    hwnd,
                    anchor,
                    appearance.0,
                    crate::pane::menu::FlyoutMaterial::Standard(appearance.1),
                    rows,
                );
                let event = match result {
                    1 => Some(Event::RestoreBackupPath(path)),
                    2 => Some(Event::ExportBackupPath(path)),
                    3 => Some(Event::DeleteBackup(path)),
                    _ => None,
                };
                if let Some(event) = event {
                    recovery::request(&state, &event);
                }
            });
        }
        Action::FolderEntryMode(value) => {
            let saved = value.save(&state.borrow().store);
            match saved {
                Ok(()) => {
                    *context.folder_entry_mode = *value;
                    state.borrow().refresh_panel_settings();
                    invalidate = true;
                }
                Err(error) => window::error_for(hwnd, &error),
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
                Err(error) => window::error_for(hwnd, &error),
            }
        }
        Action::FolderDefaults(value) => {
            let saved = events::view_defaults::folders(&mut state.borrow_mut(), *value);
            match saved {
                Ok(()) => {
                    *context.folder_defaults = *value;
                    invalidate = true;
                }
                Err(error) => window::error_for(hwnd, &error),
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
                window::error_for(hwnd, &error);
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
                Err(error) => window::error_for(hwnd, &error),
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
                    window::error_for(hwnd, &error);
                }
            }
        }
        Action::StrengthReset => {
            if let Err(error) = handle(&state, selected, Event::Material(appearance.1.base())) {
                window::error_for(hwnd, &error);
            }
        }
        Action::SolidReset => {
            let value = Backdrop::solid_default(panel_dark());
            if let Err(error) = handle(&state, selected, Event::Material(value)) {
                window::error_for(hwnd, &error);
            }
        }
        Action::Change(Event::Material(Backdrop::Solid { .. })) => {
            let value = solid_style(&state.borrow().store, panel_dark());
            if let Err(error) = handle(&state, selected, Event::Material(value)) {
                window::error_for(hwnd, &error);
            }
        }
        Action::CliEnabled(enabled) => {
            let result = state
                .borrow()
                .store
                .save_preference("cli_enabled", &enabled.to_string());
            if let Err(error) = result {
                window::error_for(hwnd, &error.to_string());
            }
            invalidate = true;
        }
        Action::CopySkillPrompt => {
            let result = agent::installation_prompt().and_then(|prompt| {
                copy_text(WindowHandle(hwnd), &prompt).map_err(|e| e.to_string())
            });
            match result {
                Ok(()) => *context.skill_prompt_copied = true,
                Err(error) => window::error_for(hwnd, &error),
            }
            invalidate = true;
        }
        Action::LogLevel(level) => {
            let result = state
                .borrow()
                .store
                .save_preference("log_level", &level.label().to_ascii_lowercase());
            match result {
                Ok(()) => luciddesk_diagnostics::set_level(*level),
                Err(error) => window::error_for(hwnd, &error.to_string()),
            }
            invalidate = true;
        }
        Action::GraphicsMode(mode) => {
            if let Err(error) = graphics::save(state, "graphics_mode", mode.as_str()) {
                window::error_for(hwnd, &error);
            }
            invalidate = true;
        }
        Action::GraphicsAdapter(id) => {
            if let Err(error) = graphics::save(state, "graphics_adapter", id) {
                window::error_for(hwnd, &error);
            }
            invalidate = true;
        }
        Action::Language(code) => {
            let result = state.borrow().store.save_preference("language", code);
            if let Err(error) = result {
                window::error_for(hwnd, &error.to_string());
            }
            invalidate = true;
        }
        Action::Startup(enabled) => {
            let request = crate::startup::Request::SetEnabled {
                enabled: *enabled,
                expected: context.startup.state().status,
            };
            if let Err(error) = start_login_operation(context.startup, hwnd, request) {
                window::error_for(hwnd, &error);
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
                window::error_for(hwnd, &error);
            }
            invalidate = true;
        }
        Action::StartupTransfer => {
            let sender = context.action_sender.clone();
            let confirmation = context.startup.confirmation();
            if !window::defer_action(move || {
                if unsafe { IsWindow(hwnd) == 0 || IsWindowEnabled(hwnd) == 0 } { return; }
                let transfer = match crate::startup::Transfer::preview() {
                    Ok(transfer) => transfer,
                    Err(error) => {
                        controls::post_setting_action(hwnd, &sender, Action::RefreshStartup(false));
                        window::error_for(hwnd, &error);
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
                        luciddesk_window::ConfirmDetail {
                            label: crate::i18n::text("startup-transfer-from"),
                            value: &from,
                        },
                        luciddesk_window::ConfirmDetail {
                            label: crate::i18n::text("startup-transfer-to"),
                            value: &to,
                        },
                    ],
                    crate::i18n::text("startup-transfer-note"),
                    luciddesk_window::MessageKind::Information,
                    crate::i18n::text("startup-transfer-action"),
                ) && let Err(error) = confirmation.submit(transfer, || watch_startup(hwnd)) {
                    if unsafe { IsWindow(hwnd) != 0 } {
                        window::error_for(hwnd, &error);
                    } else {
                        crate::error_report::log("startup.transfer", &error);
                    }
                }
            }) {
                window::error_for(hwnd, crate::i18n::text("error-operation-title"));
            }
        }
        Action::CopyDiagnostics => {
            let snapshot = diagnostics::Snapshot::capture(&state.borrow());
            let report = snapshot.report();
            match copy_text(WindowHandle(hwnd), &report) {
                Ok(()) => {
                    *context.diagnostics_copied = true;
                    invalidate = true;
                }
                Err(error) => window::error_for(hwnd, &error.to_string()),
            }
        }
        Action::Update => {
            if !context.updates.borrow().busy() {
                if state.borrow().runtime.is_none()
                    && unsafe { SetTimer(hwnd, UPDATE_TIMER, 200, None) } == 0
                {
                    window::error_for(hwnd, crate::i18n::text("update-failed"));
                } else {
                    let result = context.updates.borrow_mut().check();
                    if let Err(error) = result {
                        window::error_for(hwnd, &error);
                    }
                    state.borrow().wake.notify();
                }
                invalidate = true;
            }
        }
        Action::CurrentReleaseNotes => {
            if !window::defer_action(move || {
                if unsafe { IsWindow(hwnd) == 0 || IsWindowEnabled(hwnd) == 0 } { return; }
                if !crate::updates::dialog::show_current_notes(hwnd as isize, appearance.1.kind()) {
                    window::error_for(hwnd, crate::i18n::text("error-operation-title"));
                }
            }) {
                window::error_for(hwnd, crate::i18n::text("error-operation-title"));
            }
        }
        Action::ViewUpdate => {
            let updates = Rc::clone(context.updates);
            let state = Rc::clone(state);
            if !window::defer_action(move || {
                if unsafe { IsWindow(hwnd) == 0 || IsWindowEnabled(hwnd) == 0 } { return; }
                let owner = hwnd as isize;
                let result = crate::updates::dialog::show(owner, &updates, appearance.1.kind()).and_then(|open_download| {
                    if open_download { crate::updates::dialog::open_release_page(owner, updates.borrow().release_page()) } else { Ok(()) }
                });
                if unsafe { IsWindow(hwnd) } == 0 { return; }
                if let Err(error) = result {
                    window::error_for(hwnd, &error);
                }
                if state.borrow().runtime.is_none() && updates.borrow().busy() {
                    unsafe { SetTimer(hwnd, UPDATE_TIMER, 200, None); }
                }
                state.borrow().wake.notify();
                refresh_snapshot(hwnd);
            }) {
                window::error_for(hwnd, crate::i18n::text("error-operation-title"));
            }
        }
        Action::CancelUpdate => {
            let result = context.updates.borrow_mut().cancel_install();
            if let Err(error) = result {
                window::error_for(hwnd, &error);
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
                    Err(error) => window::error_for(hwnd, &error.to_string()),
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
                Err(error) => window::error_for(hwnd, &error.to_string()),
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
                window::error_for(hwnd, &error.to_string());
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
                window::error_for(hwnd, &error);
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
                window::error_for(hwnd, &error.to_string());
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
                window::error_for(hwnd, &error);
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
                window::error_for(hwnd, &error);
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
                window::error_for(hwnd, &error);
            }
            invalidate = true;
        }
        Action::Page(value) => {
            *context.selected_plugin = None;
            if *value == 13 {
                if let Err(error) = start_login_operation(context.startup, hwnd, crate::startup::Request::AUTO_REFRESH) {
                    window::error_for(hwnd, &error);
                }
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
                window::error_for(hwnd, &error);
            }
        }
        Action::ThemePreset(preset) => {
            if let Err(error) = preset.select(state, selected, context.editing_theme) {
                window::error_for(hwnd, &error);
            }
            invalidate = true;
        }
        Action::Change(event) => {
            if let Err(e) = handle(&state, selected, event.clone()) {
                window::error_for(hwnd, &e);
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
