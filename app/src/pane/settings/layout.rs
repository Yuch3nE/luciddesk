use super::*;

pub(super) struct GeneralSettings<'a> {
    pub startup: crate::startup::State,
    pub startup_busy: bool,
    pub desktop_double_click: bool,
    pub show_panels_enabled: bool,
    pub show_panels_shortcut: show_hotkey::Shortcut,
    pub cli_enabled: bool,
    pub skill_prompt_copied: bool,
    pub language: &'a str,
    pub graphics: graphics::View<'a>,
}

pub(super) fn general(s: &mut Scene, width: f32, settings: GeneralSettings<'_>) {
    let status = settings.startup.status;
    let can_transfer = settings.startup.can_transfer();
    let mut form = SettingsForm::new(s, width, "");
    form.dropdown(
        crate::i18n::text("language-title"),
        "",
        crate::i18n::LANGUAGES.iter().map(|&(code, name)| (
            if code == "system" { crate::i18n::text("language-system") } else { name },
            Action::Language(code), settings.language == code,
        )).collect(),
    );
    settings.graphics.draw(&mut form);
    form.section(crate::i18n::text("startup-section"));
    form.group(|form| {
        let description = if settings.startup_busy {
            crate::i18n::text("startup-working").into()
        } else if can_transfer {
            crate::i18n::text("startup-transfer-toggle").into()
        } else {
            settings.startup.description()
        };
        form.toggle_enabled(
            crate::i18n::text("startup-title"),
            description.as_ref(),
            status.effective_enabled(),
            settings.startup.can_toggle() && !settings.startup_busy,
            if can_transfer {
                Action::StartupTransfer
            } else {
                Action::Startup(!status.effective_enabled())
            },
        );
        if status == crate::startup::Status::DisabledByWindows && !settings.startup_busy {
            form.button(
                crate::i18n::text("startup-status"),
                "",
                crate::i18n::text("startup-remove-entry"),
                Action::Startup(false),
            );
        }
        if status == crate::startup::Status::Unknown && !settings.startup_busy {
            form.button(
                crate::i18n::text("startup-status"),
                "",
                crate::i18n::text("ui-refresh"),
                Action::RefreshStartup(true),
            );
        }
    });
    form.footer_link(crate::i18n::text("startup-manage"),
        Action::ProjectLink("ms-settings:startupapps"));
    form.section(crate::i18n::text("desktop-gesture-section"));
    form.group(|form| {
        form.toggle(
            crate::i18n::text("desktop-gesture-title"),
            crate::i18n::text("desktop-gesture-description"),
            settings.desktop_double_click,
            Action::DesktopDoubleClick(!settings.desktop_double_click),
        );
        form.toggle(
            crate::i18n::text("show-panels-enable"),
            crate::i18n::text("show-panels-description"),
            settings.show_panels_enabled,
            Action::ShowPanelsEnable,
        );
        form.reveal("show-panels-shortcut", settings.show_panels_enabled, |form| {
            let status = show_hotkey::status();
            form.shortcut(
                crate::i18n::text("ui-global-shortcut"),
                if status.is_empty() {
                    crate::i18n::text("ui-works-globally-esc-cancels-recording")
                } else {
                    &status
                },
                &show_hotkey::label(settings.show_panels_shortcut),
                Action::ShowPanelsShortcut,
                Action::ShowPanelsReset,
            );
        });
    });
    form.section(crate::i18n::text("agent-section"));
    form.group(|form| {
        form.toggle(
            crate::i18n::text("agent-cli-title"),
            crate::i18n::text("agent-cli-description"),
            settings.cli_enabled,
            Action::CliEnabled(!settings.cli_enabled),
        );
        form.reveal("agent-skill", settings.cli_enabled, |form| {
            form.button(
                crate::i18n::text("agent-skill-title"),
                crate::i18n::text("agent-skill-description"),
                crate::i18n::text(if settings.skill_prompt_copied {
                    "ui-copied"
                } else {
                    "agent-copy-prompt"
                }),
                Action::CopySkillPrompt,
            );
        });
    });
    form.diagnostics();
}

#[cfg(test)]
mod compatibility_tests {
    use super::*;

    fn test_general(startup: crate::startup::State, startup_busy: bool) -> GeneralSettings<'static> {
        GeneralSettings {
            startup,
            startup_busy,
            desktop_double_click: false,
            show_panels_enabled: false,
            show_panels_shortcut: show_hotkey::default_shortcut(),
            cli_enabled: true,
            skill_prompt_copied: false,
            language: "system",
            graphics: graphics::View::default(),
        }
    }

    #[test]
    fn startup_policy_enabled_keeps_the_conflict_guidance_and_windows_link() {
        use crate::startup::{State, Status};
        let mut body = Scene::empty(Backdrop::Mica, 212.0, 32.0);
        let startup = State::with_desktop_startup_enabled(Status::EnabledByPolicy);
        general(&mut body, 900.0, test_general(startup, false));
        assert!(body.text.iter().any(|(_, text, _)| {
            text.contains(crate::i18n::text("startup-policy-enabled"))
                && text.contains(crate::i18n::text("startup-msix-desktop-enabled"))
        }));
        assert!(body.controls.iter().any(|control| {
            control.selected && !control.enabled && matches!(control.action, Action::Startup(false))
        }));
        assert!(body.controls.iter().any(|control| {
            control.enabled
                && matches!(control.action, Action::ProjectLink("ms-settings:startupapps"))
        }));
    }

    #[test]
    fn startup_toggle_requests_transfer_before_enabling_another_location() {
        use crate::startup::Status;
        for (status, busy, transfers, selected, enabled) in [
            (Status::OtherLocation, false, true, false, true),
            (Status::OtherLocation, true, true, false, false),
            (Status::Off, false, false, false, true),
            (Status::Enabled, false, false, true, true),
            (Status::DisabledByWindows, false, false, false, false),
            (Status::DisabledByWindows, true, false, false, false),
            (Status::DisabledByUser, false, false, false, false),
            (Status::DisabledByPolicy, false, false, false, false),
        ] {
            let mut body = Scene::empty(Backdrop::Mica, 212.0, 32.0);
            general(&mut body, 900.0, test_general(status.into(), busy));
            let mut startup_controls = body.controls.iter().filter(|control| {
                control.is_toggle() && matches!(control.action, Action::Startup(_) | Action::StartupTransfer)
            });
            let toggle = startup_controls.next().unwrap();
            assert!(startup_controls.next().is_none());
            assert!(matches!(toggle.kind, ControlKind::Toggle));
            assert_eq!(matches!(toggle.action, Action::StartupTransfer), transfers);
            assert_eq!(toggle.selected, selected);
            assert_eq!(toggle.enabled, enabled);
            assert_eq!(body.controls.iter().any(|control| {
                !control.is_toggle() && control.enabled && matches!(control.action, Action::Startup(false))
            }), status == Status::DisabledByWindows && !busy);
            if !transfers {
                assert!(matches!(toggle.action, Action::Startup(value) if value != selected));
            }
            assert_eq!(
                body.text
                    .iter()
                    .any(|(_, text, _)| text == crate::i18n::text("startup-transfer-toggle")),
                transfers && !busy,
            );
        }
    }

    #[test]
    fn startup_row_changes_keep_focus_on_the_same_action_and_cancel_stale_clicks() {
        use crate::startup::Status;
        let build = |status: Status, busy| {
            let mut body = Scene::empty(Backdrop::Mica, 212.0, 32.0);
            general(&mut body, 900.0, test_general(status.into(), busy));
            body
        };
        let enabled = build(Status::Enabled, false);
        let disabled = build(Status::DisabledByWindows, false);
        let unknown = build(Status::Unknown, false);
        let pending = build(Status::DisabledByWindows, true);
        let link = |scene: &Scene| scene.controls.iter().position(|c|
            matches!(c.action, Action::ProjectLink("ms-settings:startupapps"))).unwrap();
        let remove = disabled.controls.iter().position(|c|
            !c.is_toggle() && matches!(c.action, Action::Startup(false))).unwrap();
        assert_eq!(link(&enabled), remove);
        assert_eq!(disabled.general_focus(&enabled, link(&enabled)), Some(link(&disabled)));
        assert_eq!(pending.general_focus(&disabled, link(&disabled)), Some(link(&pending)));
        assert_eq!(enabled.general_focus(&disabled, remove), None);
        assert_eq!(unknown.general_focus(&disabled, remove), None);
        assert!(!disabled.general_pointer_still_valid(&enabled, link(&enabled)));
        assert!(!enabled.general_pointer_still_valid(&disabled, remove));
        for (i, control) in enabled.controls.iter().enumerate() {
            if control.enabled && !matches!(control.action, Action::Startup(_)) {
                let moved = disabled.general_focus(&enabled, i).unwrap();
                assert_eq!(enabled.general_focus(&disabled, moved), Some(i));
            }
        }
    }

    #[test]
    fn startup_unknown_offers_manual_refresh_with_status_title() {
        let mut body = Scene::empty(Backdrop::Mica, 212.0, 32.0);
        general(
            &mut body,
            900.0,
            test_general(crate::startup::Status::Unknown.into(), false),
        );
        assert!(body.controls.iter().any(|control| {
            control.enabled && matches!(control.action, Action::RefreshStartup(true))
        }));
        assert!(body.text.iter().any(|(_, text, _)| text == crate::i18n::text("startup-status")));
    }

    #[test]
    fn windows10_material_page_hides_mica_in_choices_and_preview() {
        for show_mica in [false, true] {
            for material in [
                Backdrop::Mica,
                Backdrop::MicaAlt,
                Backdrop::Mica.with_strength(75),
            ] {
                let page = scene_with_mica(
                    900.0,
                    700.0,
                    0,
                    false,
                    (PanelTheme::Light, material),
                    luciddesk_core::PaneOptions::default(),
                    SceneOptions { show_mica, ..Default::default() },
                );
                let choices: Vec<_> = page
                    .controls
                    .iter()
                    .flat_map(|control| match &control.action {
                        Action::Dropdown(options) => options.as_ref(),
                        _ => &[][..],
                    })
                    .filter_map(|(_, action, selected)| {
                        if let Action::Change(Event::Material(value)) = action {
                            Some((*value, *selected))
                        } else {
                            None
                        }
                    })
                    .collect();
                assert_eq!(choices.len(), if show_mica { 5 } else { 3 });
                if !show_mica {
                    assert!(
                        choices
                            .iter()
                            .all(|(value, _)| !matches!(value, Backdrop::Mica | Backdrop::MicaAlt))
                    );
                    assert!(
                        choices
                            .iter()
                            .any(|(value, selected)| *value == Backdrop::Acrylic && *selected)
                    );
                    assert!(page.text.iter().all(|(_, text, _)| !text.contains("Mica")));
                    assert!(
                        page.previews
                            .iter()
                            .all(|(_, value)| value.base() == Backdrop::Acrylic)
                    );
                    assert_eq!(page.material, Backdrop::Acrylic);
                    assert_eq!(page.previews[0].1.strength(), material.strength().or(Some(50)));
                }
            }
        }
    }

    #[test]
    fn settings_chrome_uses_default_strength_while_preview_tracks_the_slider() {
        for base in [Backdrop::Mica, Backdrop::Acrylic, Backdrop::LiquidGlass] {
            for strength in [0, 50, 100] {
                let tuned = base.with_strength(strength);
                let page = scene_with_mica(
                    900.0, 700.0, 0, false, (PanelTheme::Dark, tuned),
                    luciddesk_core::PaneOptions::default(), SceneOptions { show_mica: true, ..Default::default() },
                );
                assert_eq!(page.material, base);
                assert_eq!(page.previews[0].1, tuned);
            }
        }
    }

    #[test]
    fn windows10_hides_rendering_mode_and_system_corner_style_without_overwriting_flag() {
        let store = luciddesk_storage::WorkspaceStore::open_in_memory().unwrap();
        struct Restore(bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                interface_flags::PANEL_SHADOW
                    .save(&luciddesk_storage::WorkspaceStore::open_in_memory().unwrap(), self.0)
                    .unwrap();
            }
        }
        let _restore = Restore(interface_flags::PANEL_SHADOW.get());
        interface_flags::PANEL_SHADOW.save(&store, true).unwrap();

        let appearance = scene_with_mica(
            900.0,
            700.0,
            0,
            false,
            (PanelTheme::Dark, Backdrop::Acrylic),
            luciddesk_core::PaneOptions::default(),
            SceneOptions { show_mica: false, ..Default::default() },
        );
        assert!(
            !appearance
                .controls
                .iter()
                .any(|c| matches!(c.action, Action::Change(Event::SetSystemRendering(_))))
        );

        let panel_layout = scene_with_mica(
            900.0,
            700.0,
            1,
            false,
            (PanelTheme::Dark, Backdrop::Acrylic),
            luciddesk_core::PaneOptions {
                corner_radius: 14.0,
                ..Default::default()
            },
            SceneOptions { show_mica: false, ..Default::default() },
        );
        assert!(!panel_layout.controls.iter().any(|c| matches!(
            &c.action,
            Action::Dropdown(choices)
                if choices.iter().any(|(_, action, _)| matches!(action, Action::Change(Event::SetSystemCorners(_))))
        )));
        assert!(
            panel_layout
                .controls
                .iter()
                .any(|c| matches!(c.action, Action::Radius(14.0)))
        );
        assert!(
            panel_layout
                .controls
                .iter()
                .any(|c| matches!(c.action, Action::Change(Event::ToggleBorder)))
        );
        assert!(
            !panel_layout
                .controls
                .iter()
                .any(|c| matches!(c.action, Action::Change(Event::ToggleCompactMenu)))
        );
        // Saved Windows 11 preference stays intact for portable profiles.
        assert!(interface_flags::PANEL_SHADOW.get());
    }
}

// The global row edits its default. The panel row uses the same toggle and edits only the override.
fn display_toggle(
    form: &mut SettingsForm<'_>,
    title: &str,
    description: &str,
    global: bool,
    change: Event,
    local: Option<(&Panel, Option<bool>)>,
    edit: fn(Option<bool>) -> PanelOption,
) {
    if let Some((panel, value)) = local {
        let effective = value.unwrap_or(global);
        form.global_state(value.is_none(), Event::PanelOptions(panel.id(), edit(None)));
        form.toggle(title, "", effective, Action::Change(Event::PanelOptions(panel.id(), edit(Some(!effective)))));
    } else {
        form.toggle(title, description, global, Action::Change(change));
    }
}

pub(super) fn shortcut_arrows(form: &mut SettingsForm<'_>, panel: Option<&Panel>) {
    let enabled = interface_flags::SHORTCUT_ARROWS.get();
    display_toggle(
        form, crate::i18n::text("shortcut-arrows-title"), "", enabled, Event::SetShortcutArrows(!enabled),
        panel.map(|p| (p, p.display_overrides().shortcut_arrows)), PanelOption::ShortcutArrows,
    );
}

fn title_appearance(form: &mut SettingsForm<'_>, folder: bool, panel: Option<&Panel>) {
    use crate::i18n::text;
    let bold = interface_flags::title_bold(folder).get();
    display_toggle(
        form, text("pane-title-bold"), if folder { "" } else { text("pane-title-bold-description") },
        bold, Event::SetTitleBold { folder, bold: !bold },
        panel.map(|p| (p, p.display_overrides().title_bold)), PanelOption::TitleBold,
    );
    if folder {
        let color = interface_flags::FOLDER_TITLE_ICON_COLOR.get();
        display_toggle(
            form, text("folder-title-icon-color"), text("folder-title-icon-color-description"),
            color, Event::SetFolderTitleIconColor(!color),
            panel.map(|p| (p, p.display_overrides().folder_title_icon_color)), PanelOption::FolderTitleIconColor,
        );
    }
}

fn header_divider(form: &mut SettingsForm<'_>, panel: Option<&Panel>) {
    display_toggle(
        form, crate::i18n::text("ui-header-divider"), "",
        interface_flags::HEADER_DIVIDER.get(), Event::ToggleHeaderDivider,
        panel.map(|p| (p, p.display_overrides().header_divider)), PanelOption::HeaderDivider,
    );
}

pub(super) fn folder_navigation(form: &mut SettingsForm<'_>, mode: folder::EntryMode, panel: Option<&Panel>) {
    use crate::i18n::text;
    let mut choices = [
        (text("ui-this-panel"), folder::EntryMode::Inline),
        (text("ui-file-explorer"), folder::EntryMode::Explorer),
    ].into_iter().map(|(label, choice)| {
        let action = match panel {
            Some(p) => Action::Change(Event::PanelOptions(p.id(), PanelOption::FolderEntryMode(Some(choice)))),
            None => Action::FolderEntryMode(choice),
        };
        (label, action, mode == choice)
    }).collect();
    if let Some(p) = panel {
        form.add_global_choice(
            &mut choices,
            Event::PanelOptions(p.id(), PanelOption::FolderEntryMode(None)),
            p.display_overrides().open_subfolders_in_explorer.is_none(),
        );
    }
    if panel.is_none() { form.section(text("ui-folder-navigation")); }
    form.dropdown(text("ui-open-subfolders-in"), if panel.is_some() { "" } else { text("folder-entry-mode-hint") }, choices);
}

pub(super) fn folder_columns(
    form: &mut SettingsForm<'_>, visible: u8, description: &str,
    toggle: impl Fn(luciddesk_api::FolderColumn) -> Action,
) {
    use crate::pane::columns;
    form.checkboxes(crate::i18n::text("folder-columns-title"), description,
        columns::ORDER.into_iter().skip(1).map(|column| (
            columns::label(column), toggle(column), visible & columns::bit(column) != 0,
        )).collect());
}

pub(super) fn folder_defaults(
    s: &mut Scene,
    width: f32,
    value: folder::Defaults,
    mode: folder::EntryMode,
) {
    let mut form = SettingsForm::new(s, width, "");
    folder_navigation(&mut form, mode, None);
    form.section(crate::i18n::text("ui-appearance"));
    form.group(|form| title_appearance(form, true, None));
    form.section(crate::i18n::text("folder-view-section"));
    form.group(|form| {
        form.choices(
            crate::i18n::text("ui-default-view"),
            crate::i18n::text("folder-default-view-description"),
            [
                (crate::i18n::text("ui-icons"), false),
                (crate::i18n::text("ui-list"), true),
            ]
            .into_iter()
            .map(|(label, list)| {
                (
                    label,
                    Action::FolderDefaults(folder::Defaults { list, ..value }),
                    value.list == list,
                )
            })
            .collect(),
        );
        if value.list {
            folder_columns(form, value.columns, crate::i18n::text("folder-columns-description"), |column| {
                Action::FolderDefaults(folder::Defaults {
                    columns: value.columns ^ crate::pane::columns::bit(column), ..value
                })
            });
        }
        form.button(
            crate::i18n::text("ui-reset-view-defaults"),
            crate::i18n::text("folder-reset-view-description"),
            crate::i18n::text("ui-reset"),
            Action::FolderDefaults(folder::Defaults::default()),
        );
    });
}

// Page IDs stay stable; display order is independent of routing.
pub(super) fn pages() -> Vec<(usize, &'static str, &'static str)> {
    let mut pages = vec![
        (GENERAL_PAGE, crate::i18n::text("startup-general"), "\u{e713}"),
        (11, crate::i18n::text("ui-fonts"), "\u{e8d2}"),
        (0, crate::i18n::text("ui-theme-materials"), "\u{e790}"),
        (PANEL_LAYOUT_PAGE, crate::i18n::text("ui-panel-layout"), "\u{f0e2}"),
        (FOLDER_PANELS_PAGE, crate::i18n::text("ui-folder-panels"), "\u{e8b7}"),
        (EVERYTHING_SEARCH_PAGE, crate::i18n::text("ui-everything-search"), "\u{e721}"),
        (16, crate::i18n::text("classification-title"), "\u{e8fd}"),
        (3, crate::i18n::text("ui-file-preview"), "\u{e890}"),
        (6, crate::i18n::text("ui-backup-restore"), "\u{e81c}"),
        (5, crate::i18n::text("ui-about"), "\u{e946}"),
    ];
    if !crate::plugins::installed().is_empty() {
        pages.push((15, crate::i18n::text("plugins-manage"), "\u{e8cb}"));
    }
    pages
}

pub(super) struct Navigation {
    pub action: Action,
    pub label: String,
    pub icon: &'static str,
    pub section: Option<&'static str>,
}

pub(super) fn navigation() -> Vec<Navigation> {
    let mut entries: Vec<_> = pages()
        .into_iter()
        .map(|(id, name, icon)| Navigation {
            action: Action::Page(id),
            label: name.into(),
            icon,
            section: match id {
                GENERAL_PAGE => Some(crate::i18n::text("settings-nav-basics")),
                0 => Some(crate::i18n::text("settings-nav-appearance")),
                EVERYTHING_SEARCH_PAGE => Some(crate::i18n::text("settings-nav-files")),
                6 => Some(crate::i18n::text("settings-nav-maintenance")),
                15 => Some(crate::i18n::text("plugins-title")),
                _ => None,
            },
        })
        .collect();
    entries.extend(plugin_content::pages().into_iter().map(|p| Navigation {
        action: Action::PluginPage(p.id),
        label: p.name,
        icon: "\u{e9d9}",
        section: None,
    }));
    entries
}

pub(super) struct SceneOptions<'a> {
    pub show_mica: bool,
    pub plugin: Option<&'a str>,
    pub panel_theme: Option<PanelTheme>,
    pub editing_theme: bool,
    pub arrangement: layout_defaults::Mode,
}

impl Default for SceneOptions<'_> {
    fn default() -> Self {
        Self {
            show_mica: !windows_before_11(),
            plugin: None,
            panel_theme: None,
            editing_theme: false,
            arrangement: layout_defaults::Mode::default(),
        }
    }
}

pub(super) fn plugin_scene(
    width: f32,
    height: f32,
    id: &str,
    appearance: (PanelTheme, Backdrop),
    options: luciddesk_core::PaneOptions,
) -> Scene {
    scene_with_mica(
        width,
        height,
        15,
        false,
        appearance,
        options,
        SceneOptions { plugin: Some(id), ..Default::default() },
    )
}

#[cfg(test)]
pub(super) fn scene(
    width: f32,
    _height: f32,
    page: usize,
    search_enabled: bool,
    appearance: (PanelTheme, Backdrop),
    options: luciddesk_core::PaneOptions,
) -> Scene {
    scene_with_mica(
        width,
        _height,
        page,
        search_enabled,
        appearance,
        options,
        SceneOptions::default(),
    )
}

fn text_readability(
    form: &mut SettingsForm<'_>,
    options: luciddesk_core::PaneOptions,
    panel: Option<&Panel>,
) {
    use luciddesk_core::{AdaptiveText, PanelText};
    if panel.is_none() { form.section(crate::i18n::text("ui-text-readability")); }
    form.group(|form| {
        let color_event = |text: PanelText, adaptive: Option<AdaptiveText>| match panel {
            Some(panel) => Event::PanelOptions(
                panel.id(), PanelOption::Text(Some((text, adaptive.unwrap_or(AdaptiveText::Off)))),
            ),
            None => Event::SetTextColor(text, adaptive),
        };
        let mut color_choices = Vec::with_capacity(6);
        if !options.text_protection {
            color_choices.push((
                crate::i18n::text("ui-panel-text-adaptive-panel"),
                Action::Change(color_event(PanelText::Auto, Some(AdaptiveText::Panel))),
                options.text == PanelText::Auto && options.adaptive_text == AdaptiveText::Panel,
            ));
            color_choices.push((
                crate::i18n::text("ui-panel-text-adaptive-local"),
                Action::Change(color_event(PanelText::Auto, Some(AdaptiveText::Local))),
                options.text == PanelText::Auto && options.adaptive_text == AdaptiveText::Local,
            ));
            color_choices.push((
                crate::i18n::text("ui-follow-theme"),
                Action::Change(color_event(PanelText::Auto, Some(AdaptiveText::Off))),
                options.text == PanelText::Auto && options.adaptive_text == AdaptiveText::Off,
            ));
        } else {
            color_choices.push((
                crate::i18n::text("ui-follow-theme"),
                Action::Change(color_event(PanelText::Auto, None)),
                options.text == PanelText::Auto,
            ));
        }
        color_choices.push((
            crate::i18n::text("ui-light-text"),
            Action::Change(color_event(PanelText::Light, None)),
            options.text == PanelText::Light,
        ));
        color_choices.push((
            crate::i18n::text("ui-dark-text"),
            Action::Change(color_event(PanelText::Dark, None)),
            options.text == PanelText::Dark,
        ));
        if let Some(panel) = panel {
            form.add_global_choice(
                &mut color_choices,
                Event::PanelOptions(panel.id(), PanelOption::Text(None)),
                panel.pane_options().unwrap_or_default().inherits_text(),
            );
        }
        let description = if panel.is_some() {
            ""
        } else if options.text_protection {
            crate::i18n::text("ui-panel-text-protected-description")
        } else {
            crate::i18n::text("ui-panel-text-description")
        };
        form.dropdown(
            crate::i18n::text("ui-panel-text"),
            description,
            color_choices,
        );
        text_effects(form, options, panel);
    });
}

fn text_effects(
    form: &mut SettingsForm<'_>, options: luciddesk_core::PaneOptions, panel: Option<&Panel>,
) {
    use luciddesk_core::{TextShadow, TextShadowStyle};
    use crate::i18n::text;
    let shadows = [
        ("ui-automatic", TextShadow::Auto),
        ("ui-text-shadow-on", TextShadow::On),
        ("ui-text-shadow-off", TextShadow::Off),
    ].into_iter().map(|(label, mode)| {
        let event = match panel {
            Some(p) => Event::PanelOptions(p.id(), PanelOption::TextShadow(Some(mode))),
            None => Event::SetTextShadow(mode),
        };
        (text(label), Action::Change(event), options.text_shadow == mode)
    }).collect();
    let local = panel.and_then(Panel::pane_options).unwrap_or_default();
    let hint = |key| if panel.is_some() { "" } else { text(key) };
    layout_choices(form, text("ui-text-shadow"), hint("ui-text-shadow-description"), shadows, panel.map(|p| {
        (Event::PanelOptions(p.id(), PanelOption::TextShadow(None)), local.text_shadow.is_none())
    }));
    form.reveal("text-shadow-style", options.text_shadow != TextShadow::Off, |form| {
        let styles = [
            ("ui-text-shadow-style-windows", TextShadowStyle::Windows),
            ("ui-text-shadow-style-soft", TextShadowStyle::Soft),
        ].into_iter().map(|(label, style)| {
            let event = match panel {
                Some(p) => Event::PanelOptions(p.id(), PanelOption::TextShadowStyle(Some(style))),
                None => Event::SetTextShadowStyle(style),
            };
            (text(label), Action::Change(event), options.text_shadow_style == style)
        }).collect();
        layout_choices(form, text("ui-text-shadow-style"), hint("ui-text-shadow-style-description"), styles,
            panel.map(|p| (Event::PanelOptions(p.id(), PanelOption::TextShadowStyle(None)),
                local.display.text_shadow_style.is_none())));
    });
    display_toggle(
        form, text("ui-text-contrast-backing"), text("ui-improve-text-readability-disable-to-preserve-full-transparency"),
        options.text_protection, Event::ToggleTextProtection,
        panel.map(|p| (p, local.text_protection)), PanelOption::TextProtection,
    );
}

pub(super) fn sidebar(
    s: &mut Scene, content_x: f32, height: f32, entries: &[Navigation],
    selected: impl Fn(&Action) -> bool,
) -> f32 {
    let heading_height = 22.0;
    let section_gap = 10.0;
    let stride = NavigationItem::HEIGHT + 2.0;
    let start = s.text.len();
    let top = 8.0;
    let left = Tokens::NAV_LEFT;
    let mut y = top;
    for entry in entries {
        if let Some(section) = entry.section {
            if y > top {
                y += section_gap;
            }
            s.text(Rect::from_xywh(Tokens::NAV_LEADING, y,
                content_x - Tokens::MARGIN - Tokens::NAV_LEADING, heading_height), section, 8);
            y += heading_height;
        }
        s.control(
            ControlKind::Navigation(entry.icon),
            Rect::from_xywh(left, y, content_x - Tokens::NAV_RIGHT_GAP - left, NavigationItem::HEIGHT),
            &entry.label,
            entry.action.clone(),
            selected(&entry.action),
        );
        y += stride;
    }
    s.navigation_text = start..s.text.len();
    s.navigation_viewport = Some(Rect::from_xywh(
        left, top, content_x - Tokens::MARGIN - left, (height - top - Tokens::GAP).max(0.0),
    ));
    y
}

pub(super) fn color_editor(s: &mut Scene, width: f32, material: Backdrop, back: Action) {
    let Backdrop::Solid { color, opacity } = material else {
        return;
    };
    let mut form = SettingsForm::new(s, width, "");
    form.back(back);
    form.preview(
        &crate::i18n::format(
            "ui-panel-preview",
            &[("arg0", format!("{}", (opacity * 100.0).round() as u8))],
        ),
        color,
        opacity,
    );
    form.colors(color);
    form.section(crate::i18n::text("ui-custom-color"));
    form.group(|form| {
        for (channel, name) in [
            crate::i18n::text("ui-red-r"),
            crate::i18n::text("ui-green-g"),
            crate::i18n::text("ui-blue-b"),
        ]
        .into_iter()
        .enumerate()
        {
            let value = ((color >> ((2 - channel) * 8)) & 255) as u8;
            form.slider(
                name,
                "",
                Slider {
                    channel: Some(channel as u8),
                    ..Slider::linear(f32::from(value), 255.0)
                },
                &value.to_string(),
                Action::Channel(channel as u8, value),
            );
        }
        form.button(
            crate::i18n::text("ui-hex-color"),
            crate::i18n::text("ui-enter-a-six-digit-hex-color-and-press-enter"),
            &format!("#{color:06X}"),
            Action::StyleInput(false),
        );
        form.button(
            crate::i18n::text("ui-reset-solid-color"),
            crate::i18n::text("ui-restore-the-default-color-and-opacity"),
            crate::i18n::text("ui-reset"),
            Action::SolidReset,
        );
    });
}

pub(super) fn accent_color_editor(s: &mut Scene, width: f32, back: Action) {
    let color = interface_flags::last_custom_accent();
    let mut form = SettingsForm::new(s, width, "");
    form.back(back);
    form.accent_presets(color);
    form.section(crate::i18n::text("ui-custom-color"));
    form.group(|form| {
        for (channel, name) in [
            crate::i18n::text("ui-red-r"),
            crate::i18n::text("ui-green-g"),
            crate::i18n::text("ui-blue-b"),
        ]
        .into_iter()
        .enumerate()
        {
            let value = ((color >> ((2 - channel) * 8)) & 255) as u8;
            form.slider(
                name,
                "",
                Slider {
                    channel: Some(channel as u8),
                    ..Slider::linear(f32::from(value), 255.0)
                },
                &value.to_string(),
                Action::AccentChannel(channel as u8, value),
            );
        }
        form.button(
            crate::i18n::text("ui-hex-color"),
            crate::i18n::text("ui-enter-a-six-digit-hex-color-and-press-enter"),
            &format!("#{color:06X}"),
            Action::StyleInput(false),
        );
        form.button(
            crate::i18n::text("ui-reset-accent-color"),
            "",
            crate::i18n::text("ui-reset"),
            Action::AccentReset,
        );
    });
}

fn appearance_choices(
    form: &mut SettingsForm<'_>,
    title: &str,
    inheritance: Option<(Event, bool)>,
    mut choices: Vec<(&'static str, Action, bool)>,
) {
    if let Some((event, follows)) = inheritance {
        form.add_global_choice(&mut choices, event, follows);
    }
    form.dropdown(title, "", choices);
}

#[derive(Clone, Copy)]
pub(super) enum ThemeTarget<'a> {
    Global { panel_theme: Option<PanelTheme>, editing: bool },
    Panel(&'a Panel),
}

fn theme_presets(form: &mut SettingsForm<'_>, selected: ThemePreset) {
    use crate::i18n::text;
    use ThemePreset::{Custom, Unified, WallpaperPanels};
    let whole_app = Unified(PanelTheme::Wallpaper);
    let wallpaper = if selected == whole_app { whole_app } else { WallpaperPanels };
    let choice = |label, preset| (text(label), Action::ThemePreset(preset), selected == preset);
    form.dropdown(text("ui-theme"), "", vec![
        choice("ui-system-default", Unified(PanelTheme::System)),
        choice("ui-theme-wallpaper", wallpaper),
        choice("ui-light", Unified(PanelTheme::Light)),
        choice("ui-dark", Unified(PanelTheme::Dark)),
        choice("ui-theme-custom", Custom),
    ]);
    form.reveal("theme-wallpaper-scope", selected == wallpaper, |form| {
        let description = if selected == whole_app {
            text("ui-wallpaper-scope-app-description")
        } else {
            text("ui-wallpaper-scope-panels-description")
        };
        form.choices(text("ui-wallpaper-scope"), description, vec![
            choice("ui-wallpaper-scope-panels", WallpaperPanels),
            choice("ui-wallpaper-scope-app", whole_app),
        ]);
    });
}

impl ThemeTarget<'_> {
    fn choices(self, form: &mut SettingsForm<'_>, selected: PanelTheme) {
        let modes = [
            (crate::i18n::text("ui-system-default"), PanelTheme::System),
            (crate::i18n::text("ui-light"), PanelTheme::Light),
            (crate::i18n::text("ui-dark"), PanelTheme::Dark),
            (crate::i18n::text("ui-theme-wallpaper"), PanelTheme::Wallpaper),
        ];
        let title = crate::i18n::text("ui-panel-theme");
        match self {
            ThemeTarget::Global { panel_theme, editing } => {
                let preset = if editing { ThemePreset::Custom } else { ThemePreset::current(selected, panel_theme) };
                theme_presets(form, preset);
                form.reveal("theme-custom", preset == ThemePreset::Custom, |form| {
                    form.dropdown(
                        crate::i18n::text("ui-app-theme"),
                        crate::i18n::text("ui-app-theme-description"),
                        modes.into_iter().map(|(name, mode)| {
                            (name, Action::Change(Event::Theme(mode)), selected == mode)
                        }).collect(),
                    );
                    let mut choices = vec![(
                        crate::i18n::text("ui-follow-app"),
                        Action::Change(Event::DefaultPanelTheme(None)),
                        panel_theme.is_none(),
                    )];
                    choices.extend(modes.map(|(name, mode)| {
                        (name, Action::Change(Event::DefaultPanelTheme(Some(mode))), panel_theme == Some(mode))
                    }));
                    form.dropdown(title, "", choices);
                });
            }
            ThemeTarget::Panel(p) => appearance_choices(
                form, title, Some((Event::PanelInheritTheme(p.id()), p.inherits_theme())),
                modes.into_iter().map(|(name, mode)| {
                    (name, Action::Change(Event::PanelTheme(p.id(), mode)), selected == mode)
                }).collect(),
            ),
        }
    }
}

fn panel_border(form: &mut SettingsForm<'_>, effective: bool, panel: Option<&Panel>) {
    display_toggle(
        form, crate::i18n::text("ui-show-border"), "", effective, Event::ToggleBorder,
        panel.map(|p| (p, p.pane_options().and_then(|o| o.border))), PanelOption::Border,
    );
}

pub(super) fn panel_text(form: &mut SettingsForm<'_>, options: luciddesk_core::PaneOptions, panel: &Panel, grouped: bool) {
    if !panel.is_search() {
        form.group(|form| {
            // Tab captions have their own typography and do not draw a standalone title.
            if !grouped {
                title_appearance(form, panel.folder().is_some(), Some(panel));
            }
            header_divider(form, Some(panel));
        });
    }
    text_readability(form, options, Some(panel));
}

pub(super) fn theme_materials(
    s: &mut Scene, width: f32, appearance: (PanelTheme, Backdrop),
    options: luciddesk_core::PaneOptions, show_mica: bool, target: ThemeTarget<'_>,
) {
    let (panel, preview_theme) = match target {
        ThemeTarget::Panel(panel) => (Some(panel), panel.theme()),
        ThemeTarget::Global { panel_theme, .. } => (None, panel_theme.unwrap_or(appearance.0)),
    };
    let show_background = panel.is_none_or(Panel::show_background);
    let preview_dark = theme::is_dark(preview_theme);
    s.preview_dark = Some(preview_dark);
    // A portable configuration may have been saved on Windows 11. Reflect the
    // downlevel acrylic fallback without rewriting the persisted preference.
    let material_strength = appearance.1.strength();
    let appearance = (appearance.0, visible_material(appearance.1, show_mica));
    let mut form = if panel.is_some() { SettingsForm::panel(s, width) } else { SettingsForm::new(s, width, "") };
    // Rendering mode controls the window manager for every panel.
    if show_mica && panel.is_none() {
        form.choices(
            crate::i18n::text("ui-rendering-mode"),
            crate::i18n::text("ui-rendering-mode-description"),
            vec![
                (crate::i18n::text("ui-custom-rendering"), Action::Change(Event::SetSystemRendering(false)), !interface_flags::PANEL_SHADOW.get()),
                (crate::i18n::text("ui-system-rendering"), Action::Change(Event::SetSystemRendering(true)), interface_flags::PANEL_SHADOW.get()),
            ],
        );
    }
    form.section(crate::i18n::text("ui-appearance"));
    form.group(|form| {
        target.choices(form, appearance.0);
        if panel.is_none() {
            let current_accent = accent_color();
            let custom_rgb = interface_flags::last_custom_accent();
            form.choices(
                crate::i18n::text("ui-accent-color"),
                "",
                vec![
                    (
                        crate::i18n::text("ui-system-default"),
                        Action::Change(Event::SetAccentColor(luciddesk_core::AccentColor::System)),
                        current_accent == luciddesk_core::AccentColor::System,
                    ),
                    (
                        crate::i18n::text("ui-accent-custom"),
                        Action::Change(Event::SetAccentColor(luciddesk_core::AccentColor::Custom(
                            custom_rgb,
                        ))),
                        matches!(current_accent, luciddesk_core::AccentColor::Custom(_)),
                    ),
                ],
            );
            form.reveal(
                "accent-custom",
                matches!(current_accent, luciddesk_core::AccentColor::Custom(_)),
                |form| {
                    form.accent_presets(custom_rgb);
                    form.accent_color_button(
                        crate::i18n::text("ui-accent-custom-color"),
                        custom_rgb,
                    );
                },
            );
        }
        if let Some(panel) = panel {
            panel_border(form, options.border, Some(panel));
            form.toggle(
                crate::i18n::text("ui-panel-background"),
                if show_background { "" } else { crate::i18n::text("ui-panel-background-description") },
                show_background,
                Action::Change(Event::PanelShowBackground(panel.id(), !show_background)),
            );
            if !show_background {
                return;
            }
        }
        let solid = if matches!(appearance.1, Backdrop::Solid { .. }) {
            appearance.1
        } else {
            Backdrop::solid_default(preview_dark)
        };
        appearance_choices(
            form,
            crate::i18n::text("ui-window-material"),
            panel.map(|p| (Event::PanelInheritMaterial(p.id()), p.inherits_backdrop())),
            [
                (crate::i18n::text("ui-acrylic"), Backdrop::Acrylic),
                (crate::i18n::text("ui-liquid-glass"), Backdrop::LiquidGlass),
                ("Mica", Backdrop::Mica),
                ("Mica Alt", Backdrop::MicaAlt),
                (crate::i18n::text("ui-solid-color"), solid),
            ]
            .into_iter()
            .filter(|(_, material)| {
                show_mica || !matches!(material, Backdrop::Mica | Backdrop::MicaAlt)
            })
            .map(|(name, value)| {
                let selected = appearance.1.kind() == value.kind();
                (
                    name,
                    Action::Change(match panel {
                        // Re-selecting the current material must not reset a tuned strength.
                        Some(panel) => Event::PanelMaterial(panel.id(), if selected { panel.backdrop() } else { value }),
                        None => Event::Material(value),
                    }),
                    selected,
                )
            })
            .collect(),
        );
    });
    if !show_background {
        return;
    }
    form.section(crate::i18n::text("ui-effects-preview"));
    form.group(|form| {
        let name = match appearance.1.base() {
            Backdrop::LiquidGlass => crate::i18n::text("ui-liquid-glass"),
            Backdrop::Mica => crate::i18n::text("ui-mica-soft-tones"),
            Backdrop::MicaAlt => crate::i18n::text("ui-mica-alt-vivid-depth"),
            Backdrop::Solid { .. } => crate::i18n::text("ui-solid-color-panel"),
            _ => crate::i18n::text("ui-acrylic-frosted-glass"),
        };
        form.material_preview(name, appearance.1);
        let (solid_color, solid_opacity) = match appearance.1 {
            Backdrop::Solid { color, opacity } => (color, opacity),
            _ => match Backdrop::solid_default(preview_dark) {
                Backdrop::Solid { color, opacity } => (color, opacity),
                _ => (0x202020, 0.85),
            },
        };
        form.reveal(
            "solid-style",
            matches!(appearance.1, Backdrop::Solid { .. }),
            |form| {
                form.color_button(crate::i18n::text("ui-background-color"), solid_color);
                let value = (solid_opacity * 100.0).round() as u8;
                form.slider(
                    crate::i18n::text("ui-panel-opacity"),
                    "",
                    Slider::linear(f32::from(value), 100.0),
                    &format!("{value}%"),
                    Action::Opacity(value),
                );
                // Keep the row stable during slider previews by using the saved panel value.
                if panel.is_none_or(|p| p.backdrop() != Backdrop::solid_default(preview_dark)) {
                    form.footer_link(crate::i18n::text("ui-reset-solid-color"), Action::SolidReset);
                }
            },
        );
        form.reveal("material-strength", material_strength.is_some(), |form| {
            let value = material_strength.unwrap_or(50);
            form.slider(
                crate::i18n::text("ui-effect-strength"),
                if panel.is_some() { "" } else { crate::i18n::text("ui-from-transparent-to-dense-the-center-is-the-default") },
                Slider::centered(f32::from(value), 100.0),
                &if value == 50 {
                    crate::i18n::text("ui-default").into()
                } else {
                    format!("{:+}", i16::from(value) - 50)
                },
                Action::Strength(value),
            );
            if panel.is_none_or(|p| p.backdrop().strength() != Some(50)) {
                form.footer_link(crate::i18n::text("ui-reset-material"), Action::StrengthReset);
            }
        });
    });
    if panel.is_none() {
        form.group(|form| {
            form.toggle(
                crate::i18n::text("ui-glass-live"),
                crate::i18n::text("ui-glass-live-description"),
                interface_flags::LIVE_REFRACTION.get(),
                Action::Change(Event::ToggleLiveRefraction),
            );
            form.toggle(
                crate::i18n::text("ui-glass-refraction"),
                crate::i18n::text("ui-glass-refraction-description"),
                interface_flags::WALLPAPER_REFRACTION.get(),
                Action::Change(Event::ToggleWallpaperRefraction),
            );
        });
        let immersive = interface_flags::immersive_menu();
        form.choices(
            crate::i18n::text("ui-menu-appearance"),
            crate::i18n::text(if immersive { "ui-menu-immersive-description" } else { "ui-menu-standard-description" }),
            vec![
                (crate::i18n::text("ui-menu-standard"), Action::Change(Event::SetImmersiveMenu(false)), !immersive),
                (crate::i18n::text("ui-menu-immersive"), Action::Change(Event::SetImmersiveMenu(true)), immersive),
            ],
        );
        text_readability(&mut form, options, None);
    }
}

pub(super) fn scene_with_mica(
    width: f32,
    height: f32,
    page: usize,
    search_enabled: bool,
    appearance: (PanelTheme, Backdrop),
    options: luciddesk_core::PaneOptions,
    SceneOptions { show_mica, plugin, panel_theme, editing_theme, arrangement }: SceneOptions<'_>,
) -> Scene {
    let content_x = Tokens::content_x();
    let mut s = Scene::empty(visible_material(appearance.1, show_mica), content_x, TITLE_HEIGHT);
    let entries = navigation();
    sidebar(&mut s, content_x, height, &entries, |action| match action {
        Action::PluginPage(id) => plugin == Some(id.as_str()),
        Action::Page(id) => {
            plugin.is_none()
                && (page == *id
                    || (matches!(page, 7 | ACCENT_COLOR_PAGE) && *id == 0)
                    || (matches!(page, 9 | 10) && *id == 6))
        }
        _ => false,
    });
    s.page_title(
        width,
        plugin.and_then(|id| entries.iter().find(|entry| matches!(&entry.action, Action::PluginPage(target) if target == id)).map(|entry| entry.label.clone())).unwrap_or_else(|| pages().iter().find(|(id, _, _)| *id == page).map_or(
            match page {
                9 => crate::i18n::text("ui-manage-backups"),
                10 => crate::i18n::text("ui-advanced-options"),
                ACCENT_COLOR_PAGE => crate::i18n::text("ui-accent-color"),
                _ => crate::i18n::text("ui-colors"),
            },
            |(_, name, _)| *name).to_owned()),
    );
    if plugin.is_some() { return s; }
    if page == 7 {
        color_editor(&mut s, width, appearance.1, Action::Page(0));
        return s;
    }
    if page == ACCENT_COLOR_PAGE {
        accent_color_editor(&mut s, width, Action::Page(0));
        return s;
    }
    if page == 0 {
        theme_materials(&mut s, width, appearance, options, show_mica,
            ThemeTarget::Global { panel_theme, editing: editing_theme });
    } else if page == PANEL_LAYOUT_PAGE {
        panel_layout(&mut SettingsForm::new(&mut s, width, ""), show_mica, options, arrangement);
    } else if page == 3 {
        let value = peek::settings();
        file_preview(&mut s, width, value, peek::cached_availability(value.provider));
    } else if page == 4 {
        let running = everything_settings::cached_availability();
        let mut form = SettingsForm::new(&mut s, width, "");
        form.section(crate::i18n::text("ui-search-service"));
        form.group(|form| {
            form.toggle_enabled(
                crate::i18n::text("ui-enable-search-panel"),
                "",
                search_enabled,
                search_enabled || running == Some(true),
                Action::Change(Event::ToggleSearch),
            );
            let status = match running {
                Some(true) => "ui-everything-running",
                Some(false) => "ui-start-everything-enable-ipc-then-refresh",
                None => "ui-checking-program-status",
            };
            let mut status = crate::i18n::text(status).to_owned();
            if let Some(details) = everything_settings::connection_details().filter(|s| !s.is_empty()) {
                status = format!("{status} · {details}");
            }
            form.actions(crate::i18n::text("ui-status"), &status, vec![
                (crate::i18n::text("ui-refresh"), Action::RefreshProgramStatus),
            ]);
        });
    }

    s
}

pub(super) fn file_preview(
    s: &mut Scene,
    width: f32,
    value: peek::Settings,
    availability: Option<peek::Availability>,
) {
    let mut form = SettingsForm::new(s, width, "");
    form.section(crate::i18n::text("ui-preview-service"));
    form.group(|form| {
        form.toggle_enabled(
            crate::i18n::text("ui-enable-file-preview"),
            "",
            value.enabled,
            value.enabled || availability == Some(peek::Availability::Ready),
            Action::PeekEnable,
        );
        form.dropdown(
            crate::i18n::text("ui-preview-app"),
            "",
            [peek::Provider::Peek, peek::Provider::QuickLook]
                .into_iter()
                .map(|provider| {
                    (
                        provider.name(),
                        Action::PreviewProvider(provider),
                        value.provider == provider,
                    )
                })
                .collect(),
        );
        let status = match availability {
            Some(availability) => availability.message(value.provider),
            None => crate::i18n::text("ui-checking-program-status"),
        };
        let label = peek::cached_version(value.provider)
            .filter(|_| availability == Some(peek::Availability::Ready))
            .map(|version| format!("{status} · {version}"));
        form.actions(crate::i18n::text("ui-status"), label.as_deref().unwrap_or(status), vec![
            (crate::i18n::text("ui-refresh"), Action::RefreshProgramStatus),
        ]);
    });
    form.reveal("peek-shortcut", value.enabled, |form| {
        form.section(crate::i18n::text("ui-keyboard-shortcut"));
        form.shortcut(
            crate::i18n::text("ui-preview-shortcut"),
            crate::i18n::text("ui-works-only-within-panels"),
            &peek::shortcut_label(&value),
            Action::PeekShortcut,
            Action::PeekReset,
        );
    });
}

// Shared by the live page and raster tests so status and actions use the same layout.
#[cfg(test)]
pub(super) fn about_status(s: &mut Scene, width: f32, copied: bool) {
    about_updates(
        s,
        width,
        runtime::DesktopStatus::Connected,
        copied,
        &crate::updates::Controller::default(),
        true,
    );
}

pub(super) fn about_updates(
    s: &mut Scene,
    width: f32,
    desktop: runtime::DesktopStatus,
    copied: bool,
    updates: &crate::updates::Controller,
    auto_check: bool,
) {
    s.update_available = updates.has_update();
    let mut form = SettingsForm::continuation(s, width, 64.0);
    form.brand(updates.edition());
    let title = crate::i18n::text("update-title");
    let notes = crate::i18n::text("update-view-current-notes");
    match updates.channel() {
        crate::updates::Channel::Store => {
            form.primary_button(
                title,
                &updates.status(),
                crate::i18n::text("update-open-store"),
                Action::ProjectLink(crate::updates::STORE_PAGE),
            );
            form.footer_button(notes, Action::CurrentReleaseNotes);
        }
        crate::updates::Channel::Managed => {
            form.button(title, &updates.status(), notes, Action::CurrentReleaseNotes);
        }
        crate::updates::Channel::GitHub => github_update_card(&mut form, updates, auto_check, notes),
    }
    form.about_section(crate::i18n::text("ui-status"));
    form.desktop_connection(desktop, copied);
    form.about_section(crate::i18n::text("ui-project-resources"));
    use luciddesk_window::control_style as icon;
    form.resource_grid(vec![
        (icon::GLOBE_ICON, crate::i18n::text("ui-homepage"), Action::ProjectLink("https://luciddesk.bbkingdom365.com/")),
        (icon::BOOK_ICON, crate::i18n::text("ui-user-guide"), Action::ProjectLink("https://luciddesk.bbkingdom365.com/guide/")),
        (icon::HISTORY_ICON, crate::i18n::text("ui-release-history"), Action::ProjectLink(crate::i18n::text("ui-changelog-url"))),
        (icon::CODE_ICON, crate::i18n::text("ui-project-website"), Action::ProjectLink("https://github.com/Yuch3nE/luciddesk")),
        (icon::FEEDBACK_ICON, crate::i18n::text("ui-report-an-issue"), Action::ProjectLink("https://github.com/Yuch3nE/luciddesk/issues")),
        (icon::SHIELD_ICON, crate::i18n::text("ui-privacy-policy"), Action::ProjectLink("https://luciddesk.bbkingdom365.com/privacy/")),
    ]);
}

fn github_update_card(form: &mut SettingsForm<'_>, updates: &crate::updates::Controller, auto_check: bool, notes: &str) {
    use luciddesk_window::control_style as icon;
    use luciddesk_window::controls::BadgeTone;

    let status = updates.status();
    let installing = updates.installer_running();
    let busy = updates.busy();
    let primary = if installing {
        (crate::i18n::text("dialog-cancel"), Action::CancelUpdate)
    } else if !busy && updates.check_needs_retry() {
        (crate::i18n::text("update-retry-check"), Action::Update)
    } else if !busy && updates.available_version().is_some() {
        (crate::i18n::text("update-view"), Action::ViewUpdate)
    } else {
        (crate::i18n::text("update-check"), Action::Update)
    };
    let primary_enabled = if installing { updates.can_cancel_install() } else { !busy };
    let (status_style, badge_icon, badge_tone) = if busy {
        (6, icon::SYNC_ICON, BadgeTone::Accent)
    } else if updates.check_needs_retry() || updates.install_failed() {
        (Tokens::STATUS_ERROR_SMALL, icon::WARNING, BadgeTone::Danger)
    } else if updates.available_version().is_some() {
        (Tokens::STATUS_ACCENT_SMALL, icon::DOWNLOAD_ICON, BadgeTone::Accent)
    } else if updates.is_up_to_date() {
        (Tokens::STATUS_GOOD_SMALL, icon::CHECK_MARK, BadgeTone::Success)
    } else {
        (6, icon::SYNC_ICON, BadgeTone::Neutral)
    };
    let routes = [
        (crate::i18n::text("update-route-auto"), "auto"), ("CNB", "cnb"), ("GitHub", "github"),
    ];
    let selected = routes.iter().find(|(_, key)| *key == updates.route_key()).unwrap().0;
    let route_label = format!("{} · {selected}", crate::i18n::text("update-route"));
    let route = Action::Dropdown(routes.into_iter().map(|(label, key)| {
        (label.to_owned(), Action::UpdateRoute(key), updates.route_key() == key)
    }).collect());
    form.update_card(
        crate::i18n::text("update-title"),
        &status,
        updates.last_checked().map(|time| crate::i18n::format("update-last-checked", &[("time", time.into())])),
        status_style,
        badge_icon,
        badge_tone,
        busy,
        vec![primary, (notes, Action::CurrentReleaseNotes)],
        (crate::i18n::text("update-auto-check"), Action::AutoCheckUpdates(!auto_check), auto_check),
        (&route_label, route, !installing),
        !installing,
        primary_enabled,
    );
}

fn backup_failure(form: &mut SettingsForm<'_>, view: &recovery::View) -> bool {
    let recovery::Status::Failed(message) = &view.status else { return false; };
    form.button(
        crate::i18n::text("ui-backup-status"),
        &message.render(),
        crate::i18n::text("ui-view-details"),
        Action::BackupStatus,
    );
    true
}

pub(super) fn backup_page(
    s: &mut Scene,
    width: f32,
    view: &recovery::View,
    policy: recovery::Policy,
    advanced: bool,
    reload_succeeded: bool,
) {
    let first_control = s.controls.len();
    let mut form = SettingsForm::new(
        s,
        width,
        crate::i18n::text("ui-backups-contain-settings-and-layouts-not-your-actual-files"),
    );
    if advanced {
        form.back(Action::Page(6));
        backup_failure(&mut form, view);
        form.section(crate::i18n::text("ui-configuration-maintenance"));
        form.group(|form| {
            form.button(
                crate::i18n::text("ui-configuration-folder"),
                "",
                crate::i18n::text("ui-open-folder"),
                Action::Change(Event::OpenConfigDirectory),
            );
            form.button(
                crate::i18n::text("ui-reload-configuration"),
                crate::i18n::text(if reload_succeeded {
                    "configuration-reloaded"
                } else {
                    "ui-read-configuration-from-disk-and-apply-it-to-this-workspace"
                }),
                crate::i18n::text("ui-reload"),
                Action::Change(Event::ReloadConfig),
            );
            form.button(
                crate::i18n::text("ui-export-configuration"),
                "",
                crate::i18n::text("ui-export"),
                Action::Change(Event::ExportBackup),
            );
        });
    } else {
        if !backup_failure(&mut form, view) {
            let status = view.status.render();
            if view.busy {
                form.busy(crate::i18n::text("ui-backup-status"), &status);
            } else {
                form.info(crate::i18n::text("ui-backup-status"), &status);
            }
        }
        form.group(|form| {
            form.toggle(
                crate::i18n::text("ui-automatic-backups"),
                crate::i18n::text("ui-save-settings-and-layouts-at-the-chosen-interval"),
                policy.enabled,
                Action::BackupPolicy(recovery::Policy { enabled: !policy.enabled, ..policy }),
            );
            form.reveal("backup-policy", policy.enabled, |form| {
                form.dropdown(
                    crate::i18n::text("ui-backup-interval"),
                    "",
                    [
                        (5, "ui-5-minutes"),
                        (15, "ui-15-minutes"),
                        (30, "ui-30-minutes"),
                        (60, "ui-60-minutes"),
                    ]
                    .into_iter()
                    .map(|(minutes, key)| (
                        crate::i18n::text(key),
                        Action::BackupPolicy(recovery::Policy { minutes, ..policy }),
                        policy.minutes == minutes,
                    ))
                    .collect(),
                );
                form.dropdown(
                    crate::i18n::text("ui-keep-automatic-backups"),
                    crate::i18n::text("ui-older-automatic-backups-beyond-this-limit-are-removed"),
                    [
                        (10, "ui-last-10"),
                        (20, "ui-last-20"),
                        (50, "ui-last-50"),
                    ]
                    .into_iter()
                    .map(|(keep, key)| (
                        crate::i18n::text(key),
                        Action::BackupPolicy(recovery::Policy { keep, ..policy }),
                        policy.keep == keep,
                    ))
                    .collect(),
                );
            });
        });
        form.section(crate::i18n::text("ui-backup-restore"));
        form.group(|form| {
            form.actions(
                crate::i18n::text("ui-manual-actions"),
                "",
                vec![
                    (
                        crate::i18n::text("ui-back-up-now"),
                        Action::Change(Event::CreateBackup),
                    ),
                    (
                        crate::i18n::text("ui-restore-from-file"),
                        Action::Change(Event::RestoreBackup),
                    ),
                ],
            );
            form.link(
                crate::i18n::text("ui-manage-backups"),
                crate::i18n::text("ui-view-restore-export-or-delete-existing-backups"),
                Action::Page(9),
            );
            if let Some(path) = &view.undo {
                form.button(
                    crate::i18n::text("ui-undo-this-restore"),
                    crate::i18n::text("ui-return-to-the-configuration-before-this-restore"),
                    crate::i18n::text("ui-undo-restore"),
                    Action::Change(Event::RestoreBackupPath(path.clone())),
                );
            }
        });
        form.footer_link(crate::i18n::text("ui-advanced-options"), Action::BackupAdvanced);
    }
    if view.busy {
        for control in &mut s.controls[first_control..] {
            if !matches!(
                control.action,
                Action::BackupPolicy(_)
                    | Action::Dropdown(_)
                    | Action::Page(_)
                    | Action::BackupAdvanced
                    | Action::BackupStatus
            ) {
                control.enabled = false;
            }
        }
    }
}
pub(super) fn backup_history(s: &mut Scene, width: f32, view: &recovery::View, offset: usize) {
    let mut form = SettingsForm::new(
        s,
        width,
        crate::i18n::text("ui-newest-first-manual-backups-are-not-automatically-removed"),
    );
    form.back(Action::Page(6));
    backup_failure(&mut form, view);
    form.button(
        crate::i18n::text("ui-backup-folder"),
        "",
        crate::i18n::text("ui-open-folder"),
        Action::Change(Event::OpenBackups),
    );
    form.section(crate::i18n::text("ui-backup-history"));
    if view.records.is_empty() {
        form.info(
            crate::i18n::text("ui-no-backups"),
            "",
        );
    } else {
        form.group(|form| {
            for record in view.records.iter().skip(offset).take(6) {
                form.button(
                    &record.date,
                    &format!(
                        "{} · {}",
                        record.kind.label(),
                        folder::size_text(Some(record.bytes), false)
                    ),
                    crate::i18n::text("ui-manage"),
                    Action::BackupRecord(record.path.clone()),
                );
            }
        });
    }
    if view.records.len() > 6 {
        form.pager(
            &crate::i18n::format(
                "ui-total",
                &[
                    ("arg0", format!("{}", offset / 6 + 1)),
                    ("arg1", format!("{}", view.records.len().div_ceil(6).max(1))),
                    ("arg2", format!("{}", view.records.len())),
                ],
            ),
            (Action::BackupPage(-1), offset > 0),
            (Action::BackupPage(1), offset + 6 < view.records.len()),
        );
    }
    if view.busy {
        for c in &mut s.controls {
            if matches!(c.action, Action::BackupRecord(_)) {
                c.enabled = false;
            }
        }
    }
}

#[cfg(test)]
pub(super) fn fonts(s: &mut Scene, width: f32, choices: &[String], _offset: usize) {
    fonts_status(s, width, choices, None);
}

pub(super) fn fonts_status(
    s: &mut Scene,
    width: f32,
    choices: &[String],
    status: Option<&'static str>,
) {
    let selected = super::super::fonts::family();
    let mut form = SettingsForm::new(s, width, "");
    form.font_summary(&selected);
    form.font_section(
        &format!(
            "{} · {}",
            crate::i18n::text("ui-available-fonts"),
            choices.len()
        ),
        crate::i18n::text("font-list-hint"),
    );
    form.font_search(crate::i18n::text("font-search"));
    for name in choices {
        form.font_option(name, name == &selected);
    }
    if let Some(status) = status {
        form.info(crate::i18n::text(status), "");
    } else if choices.is_empty() {
        form.button(
            crate::i18n::text("ui-no-fonts-available"),
            crate::i18n::text("font-search-empty"),
            crate::i18n::text("font-clear-search"), Action::ClearFontSearch,
        );
    }
}

// Panel rows keep the same segmented control as global settings, prepending
// "Use global" and displaying the active global value in a title pill when inheriting.
fn layout_choices<'a>(
    form: &mut SettingsForm<'a>,
    title: &str,
    description: &str,
    mut choices: Vec<(&'a str, Action, bool)>,
    inheritance: Option<(Event, bool)>,
) {
    if let Some((event, follows)) = inheritance {
        form.add_global_choice(&mut choices, event, follows);
    }
    form.choices(title, description, choices);
}

pub(super) fn arrangement(
    form: &mut SettingsForm<'_>,
    mode: layout_defaults::Mode,
    panel: Option<&Panel>,
) {
    use crate::i18n::text;
    use layout_defaults::Mode;

    let choices = [
        (Mode::Compact, "panel-layout-compact"),
        (Mode::Grid, "panel-layout-grid"),
        (Mode::Free, "panel-layout-free"),
    ].into_iter().map(|(choice, key)| {
        let action = match panel {
            Some(panel) => Action::Change(Event::PanelArrangement(panel.id(), Some(choice))),
            None => Action::LayoutDefaults(choice),
        };
        (text(key), action, mode == choice)
    }).collect();
    let description = if panel.is_some() {
        ""
    } else {
        text(match mode {
            Mode::Compact => "panel-layout-compact-description",
            Mode::Grid => "panel-layout-grid-description",
            Mode::Free => "panel-layout-free-description",
        })
    };
    layout_choices(form, text("panel-arrangement"), description, choices, panel.map(|p| {
        (Event::PanelArrangement(p.id(), None), p.view_inheritance().arrangement)
    }));
}

pub(super) fn icon_size(form: &mut SettingsForm<'_>, panel: Option<&Panel>) {
    use crate::i18n::text;
    use luciddesk_core::IconSize;

    let current = panel.map_or_else(interface_flags::icon_size, |p| p.icon_display().size);
    let choices = [
        ("icon-size-small", IconSize::Small),
        ("icon-size-medium", IconSize::Medium),
        ("icon-size-large", IconSize::Large),
    ].into_iter().map(|(key, size)| {
        let event = match panel {
            Some(p) => Event::SetPanelIconSize(p.id(), size),
            None => Event::SetIconSize(size),
        };
        (text(key), Action::Change(event), current == size)
    }).collect();
    layout_choices(form, text("icon-size-title"), "", choices, panel.map(|p| {
        (Event::PanelInheritIconSize(p.id()), p.view_inheritance().icon_size)
    }));
}

pub(super) fn tab_layout(form: &mut SettingsForm<'_>, panel: Option<&Panel>) {
    use crate::i18n::text;

    let style = interface_flags::panel_tab_style(panel.and_then(Panel::tab_style));
    let styles = [
        ("ui-tab-style-tab", PanelTabStyle::Tab),
        ("ui-tab-style-button", PanelTabStyle::Button),
    ].into_iter().map(|(key, value)| {
        let event = match panel {
            Some(p) => Event::PanelTabStyle(p.id(), Some(value)),
            None => Event::SetTabStyle(value),
        };
        (text(key), Action::Change(event), style == value)
    }).collect();
    layout_choices(form, text("ui-tab-style"), "", styles, panel.map(|p| {
        (Event::PanelTabStyle(p.id(), None), p.tab_style().is_none())
    }));

    let left = panel.and_then(Panel::tab_left_aligned)
        .unwrap_or_else(|| interface_flags::TAB_LEFT_ALIGNED.get());
    let alignments = [("ui-tab-alignment-fill", false), ("ui-tab-alignment-left", true)]
        .into_iter().map(|(key, value)| {
            let event = match panel {
                Some(p) => Event::PanelTabLeftAligned(p.id(), Some(value)),
                None => Event::SetTabLeftAligned(value),
            };
            (text(key), Action::Change(event), left == value)
        }).collect();
    layout_choices(form, text("ui-tab-alignment"), "", alignments, panel.map(|p| {
        (Event::PanelTabLeftAligned(p.id(), None), p.tab_left_aligned().is_none())
    }));
}

pub(super) fn grid_scale(form: &mut SettingsForm<'_>, scale: f32, description: &str) {
    use crate::i18n::text;
    form.slider(
        text("ui-icon-grid-scale"),
        description,
        Slider::centered(grid_slider_position(scale), 1.0),
        &format!("{scale:.0}%"),
        Action::GridSize(scale),
    );
}

fn panel_shape(form: &mut SettingsForm<'_>, options: luciddesk_core::PaneOptions, show_mica: bool) {
    use crate::i18n::text;
    let system_rendering = show_mica && interface_flags::PANEL_SHADOW.get();
    form.section(text("ui-panel-shape"));
    form.group(|form| {
        if system_rendering {
            form.dropdown(
                text("ui-corner-style"),
                text("ui-system-corner-style-description"),
                vec![
                    (text("ui-corners-square"), Action::Change(Event::SetSystemCorners(interface_flags::SystemCorners::Square)), interface_flags::system_corners() == interface_flags::SystemCorners::Square),
                    (text("ui-corners-standard"), Action::Change(Event::SetSystemCorners(interface_flags::SystemCorners::Round)), interface_flags::system_corners() == interface_flags::SystemCorners::Round),
                    (text("ui-corners-small"), Action::Change(Event::SetSystemCorners(interface_flags::SystemCorners::Small)), interface_flags::system_corners() == interface_flags::SystemCorners::Small),
                ],
            );
        } else {
            form.slider(
                text("ui-corner-radius"),
                "",
                Slider::linear(options.corner_radius, luciddesk_core::PaneOptions::MAX_CORNER_RADIUS),
                &format!("{:.1}", options.corner_radius),
                Action::Radius(options.corner_radius),
            );
        }
        panel_border(form, options.border, None);
        header_divider(form, None);
        title_appearance(form, false, None);
        form.toggle(
            text("title-emoji-rendering"),
            text("title-emoji-rendering-description"),
            interface_flags::TITLE_EMOJI.get(),
            Action::Change(Event::SetTitleEmojiColor(
                !interface_flags::TITLE_EMOJI.get(),
            )),
        );
    });
}

fn panel_layout(
    form: &mut SettingsForm<'_>,
    show_mica: bool,
    options: luciddesk_core::PaneOptions,
    mode: layout_defaults::Mode,
) {
    use crate::i18n::text;

    form.section(text("panel-view-defaults-section"));
    form.group(|form| {
        arrangement(form, mode, None);
        grid_scale(form, options.grid_scale, text("ui-adjust-icon-size-and-spacing-together"));
        let icon_only = interface_flags::ICON_ONLY.get();
        form.toggle(
            text("icon-only-title"),
            text("icon-only-description"),
            icon_only,
            Action::Change(Event::ToggleIconOnly),
        );
        form.reveal("layout-icon-size", icon_only, |form| icon_size(form, None));
        shortcut_arrows(form, None);
    });

    form.section(text("panel-snapping-section"));
    form.group(|form| {
        form.toggle(
            text("ui-edge-snapping"),
            text("ui-snap-to-nearby-panels-and-screen-edges-when-moving"),
            options.snap,
            Action::Change(Event::ToggleSnap),
        );
        form.reveal("layout-snap-gap", options.snap, |form| {
            let gap = snap::gap();
            form.slider(
                text("ui-snap-gap"),
                text("ui-snap-gap-description"),
                Slider::linear(gap as f32, snap::MAX_GAP as f32),
                &format!("{gap} px"),
                Action::SnapGap(gap),
            );
        });
    });

    panel_shape(form, options, show_mica);
    form.section(text("ui-tabs"));
    form.group(|form| {
        tab_layout(form, None);
        form.toggle(
            text("ui-tab-underline-accent"),
            text("ui-tab-underline-accent-description"),
            interface_flags::TAB_UNDERLINE_ACCENT.get(),
            Action::Change(Event::ToggleTabUnderlineAccent),
        );
    });

    form.section(text("panel-window-behavior"));
    form.group(|form| {
        form.toggle(
            text("ui-hover-restore"),
            text("ui-hover-restore-description"),
            interface_flags::AUTO_HIDE_HOVER.get(),
            Action::Change(Event::ToggleAutoHideHover),
        );
        if show_mica {
            form.toggle(
                text("compact-menu-title"),
                text("compact-menu-description"),
                interface_flags::COMPACT_MENU.get(),
                Action::Change(Event::ToggleCompactMenu),
            );
        }
    });

    form.button(
        text("ui-reset-panel-layout"),
        text("panel-reset-description"),
        text("ui-reset"),
        Action::Change(Event::ResetPaneOptions),
    );
}
