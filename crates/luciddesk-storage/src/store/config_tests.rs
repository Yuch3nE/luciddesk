use luciddesk_core::{DesktopItem, DesktopPlacement, GridPosition, ShellIdentity};
use super::*;

#[test]
fn classification_settings_validate_and_round_trip() {
    let (dir, store) = open();
    let key = "desktop.classification";
    let valid = r#"{"enabled":true,"rules":[{"target_panel":1,"extensions":["pdf"]},{"target_panel":2,"name_regex":"^Report[0-9]+$","item_type":"file"},{"target_panel":3,"item_type":"folder"},{"target_panel":4,"item_type":"shortcut"}]}"#;
    let config: luciddesk_core::Classification = serde_json::from_str(valid).unwrap();
    assert!(config.rules[0].item_type.is_none());
    assert!(serde_json::to_value(&config).unwrap()["rules"][0].get("item_type").is_none());
    let valid = SettingValue::Text(valid.into());
    store.save_settings(&[(key.into(), valid.clone())].into_iter().collect()).unwrap();
    let (raw, loaded) = store.classification().unwrap();
    assert_eq!(SettingValue::Text(raw), valid);
    assert_eq!(loaded.rules, config.rules);
    assert!(loaded.enabled);
    for invalid in [
        "{",
        r#"{"rules":[{"target_panel":1}]}"#,
        r#"{"enabeld":true}"#,
        r#"{"rules":[{"target_panel":1,"name_regex":"["}]}"#,
        r#"{"rules":[{"target_panel":1,"item_type":"document","extensions":["pdf"]}]}"#,
        r#"{"rules":[{"target_panel":1,"name_contains":"Report","name_regex":"^Report"}]}"#,
        r#"{"rules":[{"target_panel":9223372036854775807,"extensions":["pdf"]}]}"#,
        r#"{"rules":[{"target_panel":18446744073709551615,"extensions":["pdf"]}]}"#,
    ] {
        let updates = [(key.into(), SettingValue::Text(invalid.into()))].into_iter().collect();
        assert!(store.preview_settings(&updates).is_err());
        assert!(store.save_settings(&updates).is_err());
        assert_eq!(store.settings().unwrap()[key], valid);
    }
    drop(store);
    let reopened = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(reopened.settings().unwrap()[key], valid);
}

#[test]
fn classification_snapshots_change_only_after_successful_save_or_reload() {
    let (_dir, store) = open();
    let path = store.config_path().unwrap();
    let original = std::fs::read_to_string(&path).unwrap();
    let defaults = store.classification_rules().unwrap();
    let raw = r#"{"enabled":true,"rules":[{"target_panel":1,"extensions":["PDF"]}]}"#;
    let update = [("desktop.classification".to_owned(), SettingValue::Text(raw.into()))].into();
    store.preview_settings(&update).unwrap();
    assert!(std::sync::Arc::ptr_eq(&defaults, &store.classification_rules().unwrap()));
    store.save_settings(&update).unwrap();
    let active = store.classification_rules().unwrap();
    assert!(!defaults.enabled && active.enabled);
    assert_eq!(store.classification_text().unwrap(), raw);
    assert_eq!(active.rules[0].extensions, ["PDF"]);
    let key = "desktop.double_click_hide";
    store.save_settings(&[(key.into(), SettingValue::Boolean(true))].into()).unwrap();
    assert_eq!(store.settings().unwrap()[key], SettingValue::Boolean(true));
    assert!(std::sync::Arc::ptr_eq(&active, &store.classification_rules().unwrap()));
    std::fs::write(&path, "[desktop]\nclassification = 'invalid'\n").unwrap();
    assert!(store.reload_config().is_err());
    assert!(std::sync::Arc::ptr_eq(&active, &store.classification_rules().unwrap()));
    std::fs::write(path, original).unwrap();
    store.reload_config().unwrap();
    assert!(!store.classification_rules().unwrap().enabled);
    assert_eq!(store.classification_rules().unwrap().rules, defaults.rules);
}

#[test]
fn desktop_and_show_panels_reject_non_table_sections_without_replacing_valid_config() {
    for section in ["desktop", "show_panels"] {
        for invalid in ["false", "1", "'text'", "[]", "[{ enabled = true }]"] {
            let (dir, store) = open();
            let path = dir.path().join("config.toml");
            let before = store.settings().unwrap();
            let source = format!("config_version = 1\n{section} = {invalid}\n");
            std::fs::write(&path, &source).unwrap();
            assert!(store.reload_config().is_err(), "{source}");
            assert_eq!(store.settings().unwrap(), before);
            assert!(WorkspaceStore::open(&dir.path().join("workspace.db")).is_err(), "{source}");
            assert_eq!(std::fs::read_to_string(path).unwrap(), source);
        }
    }
}

#[test]
fn omitted_and_inline_desktop_sections_remain_editable() {
    for source in ["config_version = 1\n", "config_version = 1\ndesktop = {}\nshow_panels = {}\n"] {
        let (dir, store) = open();
        std::fs::write(dir.path().join("config.toml"), source).unwrap();
        store.reload_config().unwrap();
        let (raw, defaults) = store.classification().unwrap();
        assert_eq!(store.settings().unwrap()["desktop.classification"], SettingValue::Text(raw));
        assert!(!defaults.enabled && defaults.rules.is_empty());
        for key in ["desktop.double_click_hide", "show_panels.enabled"] {
            store.save_settings(&[(key.into(), SettingValue::Boolean(true))].into_iter().collect()).unwrap();
            assert_eq!(store.settings().unwrap()[key], SettingValue::Boolean(true));
        }
    }
}

fn open() -> (tempfile::TempDir, WorkspaceStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    (dir, store)
}

#[test]
fn material_strength_validates_before_rounding_and_preserves_the_last_valid_setting() {
    let (_dir, store) = open();
    for (fraction, strength) in [("0", "0"), ("0.124", "12"), ("0.125", "13"), ("1", "100")] {
        store.save_preference("appearance", &format!("system|mica_tuned|{fraction}|")).unwrap();
        assert_eq!(store.preference("material_strength_mica").unwrap().as_deref(), Some(strength));
    }
    let before = store.change_count();
    for invalid in ["-0.001", "1.001", "NaN", "inf"] {
        assert!(store.save_preference("appearance", &format!("dark|mica_tuned|{invalid}|")).is_err());
    }
    assert_eq!(store.change_count(), before);
    assert_eq!(store.preference("material_strength_mica").unwrap().as_deref(), Some("100"));
}

#[test]
fn liquid_glass_strength_survives_reopening_config_and_panel_override() {
    let (dir, mut store) = open();
    let mut workspace = Workspace::new();
    let id = PanelId::new(1);
    workspace.add_panel(Panel::new(id, "Glass", RectDip::new(0., 0., 300., 200.))).unwrap();
    let global = Backdrop::LiquidGlass.with_strength(31);
    workspace.set_appearance(luciddesk_core::PanelTheme::Dark, global);
    workspace.panel_mut(id).unwrap().set_backdrop(Backdrop::LiquidGlass.with_strength(68));
    store.save_workspace(&workspace).unwrap();
    drop(store);
    let mut store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    let mut restored = store.load_workspace().unwrap();
    assert_eq!(restored.appearance().unwrap().1, global);
    assert_eq!(restored.panel(id).unwrap().backdrop(), Backdrop::LiquidGlass.with_strength(68));
    restored.panel_mut(id).unwrap().set_backdrop(Backdrop::Acrylic);
    store.save_workspace(&restored).unwrap();
    assert_eq!(store.load_workspace().unwrap().panel(id).unwrap().backdrop(), Backdrop::Acrylic);
}

#[test]
fn initial_solid_color_is_unselected_and_explicit_colors_are_preserved() {
    let (dir, store) = open();
    assert_eq!(store.preference("solid_style").unwrap(), None);
    let patch = std::collections::BTreeMap::from([(
        "appearance.solid.color".into(), SettingValue::Text("#202020".into()),
    )]);
    store.save_settings(&patch).unwrap();
    assert!(store.preference("solid_style").unwrap().is_some());
    let before = store.change_count();
    store.save_settings(&patch).unwrap();
    assert_eq!(store.change_count(), before);
    store.save_preference("solid_style", "2373195|0.85").unwrap(); // Former default #24364B.
    drop(store);
    let reopened = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(reopened.preference("solid_style").unwrap().as_deref(), Some("2373195|0.85"));
    for (theme, color) in [("dark", 0x202020), ("light", 0xe9edf2)] {
        let doc = format!("config_version=1\n[appearance]\ntheme='{theme}'\nmaterial='solid'\n").parse().unwrap();
        assert_eq!(config::decode(&doc).unwrap()["solid_style"], format!("{color}|0.85"));
    }
}

#[test]
fn text_shadow_is_independent_from_backing_and_defaults_to_auto() {
    use luciddesk_core::{PaneOptions, TextShadow, TextShadowStyle};
    let (dir, store) = open();
    for mode in [TextShadow::On, TextShadow::Off, TextShadow::Auto] {
        for style in [TextShadowStyle::Windows, TextShadowStyle::Soft] {
            for adaptive in [
                luciddesk_core::AdaptiveText::Off,
                luciddesk_core::AdaptiveText::Panel,
                luciddesk_core::AdaptiveText::Local,
            ] {
                let options = PaneOptions {
                    text_shadow: mode,
                    text_shadow_style: style,
                    adaptive_text: adaptive,
                    text_protection: true,
                    ..PaneOptions::DEFAULT
                };
                store.save_pane_options(options).unwrap();
                let reopened = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
                assert_eq!(reopened.load_workspace().unwrap().pane_options(), options);
            }
        }
    }
    let invalid = "config_version=1\n[panel_defaults]\ntext_shadow='invalid'\n".parse().unwrap();
    assert!(config::decode(&invalid).is_err());
    let invalid = "config_version=1\n[panel_defaults]\ntext_shadow_style='invalid'\n".parse().unwrap();
    assert!(config::decode(&invalid).is_err());
    let invalid = "config_version=1\n[panel_defaults]\nadaptive_text='invalid'\n".parse().unwrap();
    assert!(config::decode(&invalid).is_err());
}

#[test]
fn icon_grid_settings_round_trip_and_reject_invalid_dimensions() {
    let (dir, store) = open();
    let options = luciddesk_core::PaneOptions {
        grid_scale: 150.0,
        ..luciddesk_core::PaneOptions::DEFAULT
    };
    store.save_pane_options(options).unwrap();
    drop(store);
    let reopened = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(reopened.load_workspace().unwrap().pane_options(), options);
    let source = std::fs::read_to_string(dir.path().join("config.toml")).unwrap();
    assert!(source.contains("grid_scale = 150.0"));
    for value in ["0.0", "201.0", "nan", "inf"] {
        let invalid = source.replace("grid_scale = 150.0", &format!("grid_scale = {value}"));
        assert!(config::ConfigFile::parse(dir.path().join("config.toml"), invalid).is_err());
    }
}

#[test]
fn documented_config_matches_fresh_workspace() {
    let (_dir, store) = open();
    let source = include_str!("../../../../docs/config.example.toml");
    let example: toml_edit::DocumentMut = source.parse().unwrap();
    let defaults = store.settings().unwrap();
    std::fs::write(store.config_path().unwrap(), source).unwrap();
    store.reload_config().unwrap();
    assert_eq!(store.settings().unwrap(), defaults);
    // Decoding alone would silently fill in omitted fields.
    for path in defaults.keys() {
        let item = path.split('.').try_fold(example.as_item(), |item, key| item.get(key));
        assert_eq!(item.is_some(), path != "appearance.solid.color", "{path}");
    }
    assert_eq!(store.load_workspace().unwrap().pane_options(), luciddesk_core::PaneOptions::DEFAULT);
}

#[test]
fn new_workspace_uses_system_theme_and_accent_with_acrylic() {
    use luciddesk_core::PanelTheme;
    let (dir, mut store) = open();
    let settings = store.settings().unwrap();
    assert_eq!(settings["appearance.theme"], SettingValue::Text("system".into()));
    assert_eq!(settings["appearance.panel_theme"], SettingValue::Text("app".into()));
    assert_eq!(settings["appearance.accent"], SettingValue::Text("system".into()));
    assert_eq!(settings["appearance.material"], SettingValue::Text("acrylic".into()));
    let defaults = (PanelTheme::System, Backdrop::Acrylic);
    assert_eq!(Workspace::new().appearance_or_default(), defaults);
    let mut workspace = store.load_workspace().unwrap();
    assert_eq!(workspace.appearance_or_default(), defaults);
    assert_eq!(workspace.panel_theme_override(), None);
    let id = PanelId::new(1);
    workspace.add_panel(Panel::new(id, "Default", RectDip::default())).unwrap();
    store.save_workspace(&workspace).unwrap();
    drop(store);

    let store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    let loaded = store.load_workspace().unwrap();
    assert_eq!(loaded.appearance_or_default(), defaults);
    assert_eq!(loaded.panel_theme_override(), None);
    let panel = loaded.panel(id).unwrap();
    assert!(panel.inherits_theme() && panel.inherits_backdrop());
    assert_eq!((panel.theme(), panel.backdrop()), defaults);
    assert_eq!(store.preference("accent_color").unwrap().as_deref(), Some("system"));
}

#[test]
fn existing_appearance_survives_database_creation_and_reopen() {
    use luciddesk_core::PanelTheme;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let source = "config_version=1\n[appearance]\ntheme='system'\npanel_theme='wallpaper'\nmaterial='mica'\naccent='#E3008C'\n";
    std::fs::write(&path, source).unwrap();
    for _ in 0..2 {
        let store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
        let workspace = store.load_workspace().unwrap();
        assert_eq!(workspace.appearance_or_default(), (PanelTheme::System, Backdrop::Mica));
        assert_eq!(workspace.panel_defaults(), (PanelTheme::Wallpaper, Backdrop::Mica));
        assert_eq!(store.preference("accent_color").unwrap().as_deref(), Some("#E3008C"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    }
}

#[test]
fn saving_panel_changes_keeps_legacy_config_and_omitted_defaults_intact() {
    use luciddesk_core::{PaneOptions, PanelTheme};
    for (section, material) in [
        ("", Backdrop::Mica),
        ("material='mica'\n", Backdrop::Mica),
        ("material='acrylic'\n", Backdrop::Acrylic),
        ("material='liquid_glass'\n", Backdrop::LiquidGlass),
        ("material='translucent'\n[appearance.translucent]\nopacity=0.8123456789\n",
         Backdrop::Translucent { opacity: 0.812_345_7 }),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("workspace.db");
        let path = dir.path().join("config.toml");
        let source = format!(
            "config_version=1\n[appearance]\ntheme='light' # keep\n{section}[panel_defaults]\nborder=false\ncorner_radius=6.00000001\ncustom=123\n"
        );
        std::fs::write(&path, &source).unwrap();
        let mut store = WorkspaceStore::open(&db).unwrap();
        let mut workspace = store.load_workspace().unwrap();
        assert_eq!(workspace.appearance_or_default(), (PanelTheme::Light, material));
        assert_eq!(workspace.pane_options(), PaneOptions { border: false, ..PaneOptions::DEFAULT });
        workspace.add_panel(Panel::new(PanelId::new(1), "Files", RectDip::default())).unwrap();
        store.save_workspace(&workspace).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
        workspace.set_panel_theme_override(Some(PanelTheme::Dark));
        store.save_workspace(&workspace).unwrap();
        let edited = std::fs::read_to_string(&path).unwrap();
        assert!(edited.contains("theme='light' # keep"));
        assert!(edited.ends_with("[panel_defaults]\nborder=false\ncorner_radius=6.00000001\ncustom=123\n"));
        drop(store);
        let store = WorkspaceStore::open(&db).unwrap();
        assert_eq!(store.load_workspace().unwrap(), workspace);
    }
}

#[test]
fn existing_workspace_without_config_keeps_the_legacy_panel_default() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.db");
    drop(WorkspaceStore::open_database(&path).unwrap());
    let store = WorkspaceStore::open(&path).unwrap();
    assert_eq!(store.settings().unwrap()["appearance.panel_theme"], SettingValue::Text("app".into()));
    assert_eq!(store.settings().unwrap()["appearance.material"], SettingValue::Text("mica".into()));
    assert_eq!(store.load_workspace().unwrap().panel_theme_override(), None);
}

#[test]
fn new_files_ignore_legacy_database_and_keep_preferences_out_of_sqlite() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("hook-desktop.db");
    std::fs::write(&old, b"old development database").unwrap();
    let store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(std::fs::read(old).unwrap(), b"old development database");
    store.save_preference("search_enabled", "0").unwrap();
    let doc = std::fs::read_to_string(dir.path().join("config.toml")).unwrap();
    assert!(doc.contains("enabled = false"));
    assert_eq!(store.connection.query_row("SELECT count(*) FROM metadata WHERE key IN ('search_enabled','pane_options','appearance')",[],|r|r.get::<_,u32>(0)).unwrap(),0);
}

#[test]
fn external_edits_require_reload_preserve_comments_and_reject_invalid_values() {
    let (_dir, store) = open();
    store.save_preference("search_enabled", "1").unwrap();
    let path = store.config_path().unwrap();
    let original = std::fs::read_to_string(&path).unwrap();
    let edited = original.replace(
        "corner_radius = 6.0",
        "corner_radius = 3.25 # personal choice",
    );
    std::fs::write(&path, &edited).unwrap();
    assert!(
        store
            .save_preference("search_enabled", "0")
            .unwrap_err()
            .to_string()
            .contains("重新加载")
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
    store.reload_config().unwrap();
    assert_eq!(
        store.load_workspace().unwrap().pane_options().corner_radius,
        3.25
    );
    store.save_preference("search_enabled", "0").unwrap();
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("# personal choice")
    );
    let invalid = edited.replace("3.25", "100.0");
    std::fs::write(&path, &invalid).unwrap();
    assert!(
        store
            .reload_config()
            .unwrap_err()
            .to_string()
            .contains("panel_defaults.corner_radius")
    );
    assert_eq!(
        store.load_workspace().unwrap().pane_options().corner_radius,
        3.25
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), invalid);
}

#[test]
fn unchanged_workspace_does_not_rewrite_database_or_config() {
    let (_dir, mut store) = open();
    let mut workspace = store.load_workspace().unwrap();
    let id = PanelId::new(1);
    workspace
        .add_panel(Panel::new(
            id,
            "Example",
            RectDip::new(10.0, 20.0, 300.0, 200.0),
        ))
        .unwrap();
    store.save_workspace(&workspace).unwrap();
    let changes = store.change_count();
    let path = store.config_path().unwrap();
    let stamp = std::fs::metadata(&path).unwrap().modified().unwrap();
    store.save_workspace(&workspace).unwrap();
    assert_eq!(store.change_count(), changes);
    assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), stamp);
}

#[test]
fn backup_contains_config_and_restore_replaces_both() {
    let (dir, mut store) = open();
    let mut workspace = store.load_workspace().unwrap();
    workspace
        .add_panel(Panel::new(
            PanelId::new(1),
            "Keep",
            RectDip::new(10.0, 20.0, 300.0, 200.0),
        ))
        .unwrap();
    store.save_workspace(&workspace).unwrap();
    store.save_preference("search_enabled", "0").unwrap();
    let backup = dir.path().join("snapshot.db");
    store.export_backup(&backup).unwrap();
    let bytes = std::fs::read(&backup).unwrap();
    store.save_preference("search_enabled", "1").unwrap();
    store.save_workspace(&Workspace::new()).unwrap();
    store.restore_backup(&backup).unwrap();
    assert_eq!(
        store.preference("search_enabled").unwrap().as_deref(),
        Some("0")
    );
    assert_eq!(store.load_workspace().unwrap().panels().len(), 1);
    assert_eq!(std::fs::read(&backup).unwrap(), bytes);
    drop(store);
    let store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(
        store.preference("search_enabled").unwrap().as_deref(),
        Some("0")
    );
}

#[test]
fn background_snapshot_is_independent_and_export_replaces_only_when_requested() {
    let (dir, store) = open();
    store.save_preference("search_enabled", "0").unwrap();
    let snapshot = store.backup_snapshot().unwrap();
    let original = store.backup_snapshot().unwrap();
    store.save_preference("search_enabled", "1").unwrap();
    assert!(snapshot.same_backup_content(&original).unwrap());
    let path = dir.path().join("export.db");
    snapshot.export_backup(&path).unwrap();
    assert!(WorkspaceStore::read_backup(&path).unwrap().same_backup_content(&original).unwrap());
    assert_eq!(WorkspaceStore::inspect_backup(&path).unwrap(), 0);
    assert!(store.export_backup(&path).is_err());
    store.export_backup_replace(&path).unwrap();
    assert!(!WorkspaceStore::read_backup(&path).unwrap().same_backup_content(&original).unwrap());
    let original = std::fs::read(&path).unwrap();
    std::fs::write(store.config_path().unwrap(), "invalid configuration").unwrap();
    assert!(store.export_backup_replace(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), original);
}

#[test]
fn corrupted_backup_config_is_rejected_before_changing_live_state() {
    let (dir, mut store) = open();
    let backup = dir.path().join("snapshot.db");
    store.export_backup(&backup).unwrap();
    let conn = Connection::open(&backup).unwrap();
    conn.execute(
        "UPDATE metadata SET value='config_version = 999' WHERE key='backup_config'",
        [],
    )
    .unwrap();
    drop(conn);
    let before = std::fs::read(store.config_path().unwrap()).unwrap();
    let changes = store.change_count();
    assert!(store.restore_backup(&backup).is_err());
    assert_eq!(store.change_count(), changes);
    assert_eq!(std::fs::read(store.config_path().unwrap()).unwrap(), before);
}

#[cfg(windows)]
#[test]
fn restore_config_write_failure_rolls_back_database_and_preserves_source() {
    use std::os::windows::fs::OpenOptionsExt;
    let (dir, mut store) = open();
    store.save_preference("search_enabled", "0").unwrap();
    let backup = dir.path().join("snapshot.db");
    store.export_backup(&backup).unwrap();
    let source = std::fs::read(&backup).unwrap();
    store.save_preference("search_enabled", "1").unwrap();
    let before = store.backup_snapshot().unwrap();
    let config_path = store.config_path().unwrap();
    let config = std::fs::read(&config_path).unwrap();
    let revision = store.change_count();
    let locked = std::fs::OpenOptions::new().read(true).share_mode(1)
        .open(&config_path).unwrap();
    assert!(store.restore_backup(&backup).is_err());
    drop(locked);
    assert_eq!(store.change_count(), revision);
    assert!(store.backup_snapshot().unwrap().same_backup_content(&before).unwrap());
    assert_eq!(std::fs::read(&config_path).unwrap(), config);
    assert_eq!(std::fs::read(&backup).unwrap(), source);
    drop(store);
    let store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(store.preference("search_enabled").unwrap().as_deref(), Some("1"));
}

#[test]
fn missing_fields_default_and_malformed_tables_do_not() {
    let doc = "config_version = 1\n[panel_defaults]\ncorner_radius=2.5"
        .parse()
        .unwrap();
    let values = config::decode(&doc).unwrap();
    assert_eq!(
        values["pane_options"],
        "2.5|true|true|auto|false|100|auto|panel|windows"
    );
    for invalid in [
        "config_version=1\nappearance=2",
        "config_version=1\n[appearance.solid]\ncolor='blue'",
        "config_version=1\n[appearance.mica]\nstrength=3.5",
        "config_version=1\n[panel_defaults]\ngrid_scale=9223372036854775807",
    ] {
        assert!(config::decode(&invalid.parse().unwrap()).is_err());
    }
}

#[test]
fn reloaded_appearance_updates_inherited_panels_and_preserves_overrides() {
    let (_dir, mut store) = open();
    let mut workspace = store.load_workspace().unwrap();
    let inherited = Panel::new(
        PanelId::new(1),
        "Default",
        RectDip::new(0.0, 0.0, 300.0, 200.0),
    );
    let mut custom = Panel::new(
        PanelId::new(2),
        "Custom",
        RectDip::new(400.0, 0.0, 300.0, 200.0),
    );
    custom.set_theme(luciddesk_core::PanelTheme::Light);
    custom.set_backdrop(Backdrop::Solid {
        color: 0xff0000,
        opacity: 0.8,
    });
    workspace.add_panel(inherited).unwrap();
    workspace.add_panel(custom.clone()).unwrap();
    store.save_workspace(&workspace).unwrap();
    let path = store.config_path().unwrap();
    let text = std::fs::read_to_string(&path)
        .unwrap()
        .replace("theme = \"system\"", "theme = \"dark\"")
        .replace("material = \"acrylic\"", "material = \"mica\"")
        .replace("strength = 50", "strength = 25");
    std::fs::write(path, text).unwrap();
    store.reload_config().unwrap();
    let loaded = store.load_workspace().unwrap();
    assert_eq!(
        loaded.panel(PanelId::new(1)).unwrap().theme(),
        luciddesk_core::PanelTheme::Dark
    );
    assert_eq!(
        loaded.panel(PanelId::new(1)).unwrap().backdrop(),
        Backdrop::Mica.with_strength(25)
    );
    assert_eq!(loaded.panel(PanelId::new(2)).unwrap(), &custom);
}

#[test]
fn interrupted_restore_finishes_config_write_on_reopen() {
    let (dir, store) = open();
    let pending = std::fs::read_to_string(store.config_path().unwrap())
        .unwrap()
        .replace("corner_radius = 6.0", "corner_radius = 9.0");
    store
        .connection
        .execute(
            "INSERT INTO metadata VALUES ('pending_config',?1)",
            [&pending],
        )
        .unwrap();
    drop(store);
    let store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(
        store.load_workspace().unwrap().pane_options().corner_radius,
        9.0
    );
    assert!(store.preference("pending_config").unwrap().is_none());
}

#[test]
fn failed_workspace_commit_preserves_configuration() {
    let (_dir, mut store) = open();
    let path = store.config_path().unwrap();
    let before = std::fs::read(&path).unwrap();
    let mut workspace = store.load_workspace().unwrap();
    let mut options = workspace.pane_options();
    options.corner_radius = 10.0;
    workspace.set_pane_options(options);
    let mut item = DesktopItem::new(
        ShellIdentity::Namespace {
            parsing_name: "test:orphan".into(),
        },
        "Orphan",
    );
    item.set_placement(DesktopPlacement::Pane {
        pane_id: PanelId::new(999),
        position: GridPosition::new(0, 0),
    });
    workspace.reconcile_desktop_items([item]);
    assert!(store.save_workspace(&workspace).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(
        store.load_workspace().unwrap().pane_options().corner_radius,
        6.0
    );
    assert!(store.load_workspace().unwrap().desktop_items().is_empty());
}


#[test]
fn language_round_trip_and_legacy_default() {
    let (dir, store) = open();
    assert_eq!(store.preference("language").unwrap().as_deref(), Some("system"));
    for language in ["zh-CN", "zh-TW", "en-US", "ja-JP", "ko-KR", "de-DE", "ru-RU", "system"] {
        store.save_preference("language", language).unwrap();
        let reopened = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
        assert_eq!(reopened.preference("language").unwrap().as_deref(), Some(language));
    }
    let config = dir.path().join("config.toml");
    let original = std::fs::read_to_string(&config).unwrap();
    assert!(store.save_preference("language", "invalid").is_err());
    assert_eq!(std::fs::read_to_string(&config).unwrap(), original);
    drop(store);
    std::fs::write(&config, original.replace("language = \"system\"\n", "")).unwrap();
    let reopened = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(reopened.preference("language").unwrap().as_deref(), Some("system"));
}

#[test]
fn show_panels_hotkey_defaults_disabled_and_persists_independently() {
    let (dir, store) = open();
    assert_eq!(store.preference("show_panels_enabled").unwrap().as_deref(), Some("0"));
    assert_eq!(store.preference("show_panels_hotkey").unwrap().as_deref(), Some("68:3"));
    store.save_preference("show_panels_hotkey", "74:5").unwrap();
    store.save_preference("show_panels_enabled", "1").unwrap();
    let reopened = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(reopened.preference("show_panels_hotkey").unwrap().as_deref(), Some("74:5"));
    assert_eq!(reopened.preference("show_panels_enabled").unwrap().as_deref(), Some("1"));
    assert_eq!(reopened.preference("search_enabled").unwrap().as_deref(), Some("0"));
    assert!(store.save_preference("show_panels_enabled", "yes").is_err());
    assert!(store.save_preference("show_panels_hotkey", "32:4").is_err());
    drop(reopened);
    drop(store);
    let path = dir.path().join("config.toml");
    let mut doc = std::fs::read_to_string(&path).unwrap().parse::<toml_edit::DocumentMut>().unwrap();
    doc.remove("show_panels");
    std::fs::write(&path, doc.to_string()).unwrap();
    let legacy = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(legacy.preference("show_panels_enabled").unwrap().as_deref(), Some("0"));
}

#[test]
fn desktop_double_click_defaults_off_and_roundtrips_through_config_and_settings() {
    let (dir, store) = open();
    assert_eq!(store.preference("desktop_double_click_hide").unwrap().as_deref(), Some("0"));
    store.save_preference("desktop_double_click_hide", "1").unwrap();
    assert_eq!(store.settings().unwrap()["desktop.double_click_hide"], crate::SettingValue::Boolean(true));
    assert!(store.save_preference("desktop_double_click_hide", "yes").is_err());
    let reopened = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(reopened.preference("desktop_double_click_hide").unwrap().as_deref(), Some("1"));
    reopened.save_settings(&[("desktop.double_click_hide".into(), crate::SettingValue::Boolean(false))].into_iter().collect()).unwrap();
    assert_eq!(reopened.preference("desktop_double_click_hide").unwrap().as_deref(), Some("0"));
}

#[test]
fn graphics_defaults_survive_upgrades_and_gpu_changes_are_atomic() {
    use crate::SettingValue::Text;
    use luciddesk_core::{GraphicsPreferences, RenderMode};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.db");
    let file = dir.path().join("config.toml");
    std::fs::write(&file, "config_version = 1\n# existing configuration\n").unwrap();
    let store = super::WorkspaceStore::open(&path).unwrap();
    assert_eq!(store.graphics_preferences().unwrap(), GraphicsPreferences::default());
    let defaults = store.settings().unwrap();
    assert_eq!(defaults["graphics.mode"], Text("auto".into()));
    assert_eq!(defaults["graphics.adapter"], Text("auto".into()));
    let gpu = r"pnp:pci\ven_10de&dev_2702\card1";
    store.save_preference("graphics_adapter", gpu).unwrap();
    for mode in [RenderMode::Hardware, RenderMode::Software, RenderMode::Auto] {
        store.save_preference("graphics_mode", mode.as_str()).unwrap();
        let saved = super::WorkspaceStore::open(&path).unwrap().graphics_preferences().unwrap();
        assert_eq!(saved, GraphicsPreferences { mode, adapter: gpu.into() });
    }
    let before = std::fs::read_to_string(&file).unwrap();
    assert!(before.contains("# existing configuration"));
    for (key, val) in [("graphics_mode", "invalid"), ("graphics_adapter", "bad\nid")] {
        assert!(store.save_preference(key, val).is_err());
    }
    assert!(store.save_settings(&std::collections::BTreeMap::from([
        ("graphics.mode".into(), Text("hardware".into())),
        ("graphics.adapter".into(), Text(" bad ".into())),
    ])).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    store.save_preference("graphics_adapter", "").unwrap();
    assert_eq!(store.settings().unwrap()["graphics.adapter"], Text("auto".into()));
    let reopened = super::WorkspaceStore::open(&path).unwrap();
    assert_eq!(reopened.graphics_preferences().unwrap(), GraphicsPreferences::default());
}

#[test]
fn log_level_defaults_persists_and_rejects_unknown_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.db");
    let store = super::WorkspaceStore::open(&path).unwrap();
    assert_eq!(store.preference("log_level").unwrap().as_deref(),Some("error"));
    for level in ["warn","info","debug","trace","error"] {
        store.save_preference("log_level",level).unwrap();
        assert_eq!(super::WorkspaceStore::open(&path).unwrap().preference("log_level").unwrap().as_deref(),Some(level));
    }
    let config = std::fs::read(dir.path().join("config.toml")).unwrap();
    let count = store.change_count();
    store.save_preference("log_level","error").unwrap();
    assert_eq!(store.change_count(),count);
    assert_eq!(std::fs::read(dir.path().join("config.toml")).unwrap(),config);
    assert!(store.save_preference("log_level","verbose").is_err());
    assert_eq!(store.preference("log_level").unwrap().as_deref(),Some("error"));
}

#[test]
fn named_settings_patch_is_atomic_typed_and_noop_aware() {
    use crate::SettingValue::{Boolean, Number, Text};
    let (_dir, mut store) = open();
    let notifications = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let observed = notifications.clone();
    store.set_change_callback(move || { observed.fetch_add(1, std::sync::atomic::Ordering::Relaxed); });
    let path = store.config_path().unwrap();
    let before = std::fs::read(&path).unwrap();
    let revision = store.change_count();
    let patch = std::collections::BTreeMap::from([
        ("diagnostics.level".into(), Text("debug".into())),
        ("panel_defaults.grid_scale".into(), Number(125.0)),
        ("search.enabled".into(), Boolean(true)),
    ]);
    let next = store.preview_settings(&patch).unwrap();
    assert_eq!(next["search.enabled"], Boolean(true));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(store.change_count(), revision);
    store.save_settings(&patch).unwrap();
    assert_eq!(store.change_count(), revision + 1);
    assert_eq!(store.settings().unwrap(), next);
    assert_eq!(store.preference("log_level").unwrap().as_deref(), Some("debug"));
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    store.save_settings(&patch).unwrap();
    assert_eq!(store.change_count(), revision + 1);
    assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), modified);
    for (key, value) in [
        ("diagnostics.level", Text("invalid".into())),
        ("search.enabled", Number(1.0)),
        ("panel_defaults.grid_scale", Number(f64::NAN)),
        ("appearance.mica.strength", Number(0.5)),
        ("config_version", Number(2.0)),
        ("unknown.setting", Boolean(true)),
    ] {
        let mut invalid = patch.clone();
        invalid.insert("language".into(), Text("en-US".into()));
        invalid.insert(key.into(), value);
        assert!(store.preview_settings(&invalid).is_err(), "{key}");
        assert!(store.save_settings(&invalid).is_err(), "{key}");
        assert_eq!(store.settings().unwrap(), next);
        assert_eq!(store.change_count(), revision + 1);
    }
    assert_eq!(notifications.load(std::sync::atomic::Ordering::Relaxed), 1);
    let reopened = WorkspaceStore::open(&path.with_file_name("workspace.db")).unwrap();
    assert_eq!(reopened.settings().unwrap(), next);
}

#[test]
fn named_settings_preserve_comments_extensions_and_external_changes() {
    use crate::SettingValue::Text;
    let (_dir, store) = open();
    let path = store.config_path().unwrap();
    let original = std::fs::read_to_string(&path).unwrap();
    let edited = format!("{original}\n[extension]\nprivate = 'keep' # future\n");
    std::fs::write(&path, &edited).unwrap();
    let patch = std::collections::BTreeMap::from([("language".into(), Text("en-US".into()))]);
    assert!(store.save_settings(&patch).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
    store.reload_config().unwrap();
    store.save_settings(&patch).unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("private = 'keep' # future"));
    assert!(!store.settings().unwrap().contains_key("extension.private"));
    assert!(WorkspaceStore::open_in_memory().unwrap().settings().is_err());
}

#[test]
fn cli_control_defaults_persists_and_skips_repeated_writes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.db");
    let store = super::WorkspaceStore::open(&path).unwrap();
    assert_eq!(store.preference("cli_enabled").unwrap().as_deref(), Some("true"));
    store.save_preference("cli_enabled", "false").unwrap();
    let config = std::fs::read(dir.path().join("config.toml")).unwrap();
    let changes = store.change_count();
    store.save_preference("cli_enabled", "false").unwrap();
    assert_eq!(store.change_count(), changes);
    assert_eq!(std::fs::read(dir.path().join("config.toml")).unwrap(), config);
    assert_eq!(super::WorkspaceStore::open(&path).unwrap().preference("cli_enabled").unwrap().as_deref(), Some("false"));
    assert!(store.save_preference("cli_enabled", "yes").is_err());
    let update = [("cli.enabled".into(), crate::SettingValue::Boolean(true))].into_iter().collect();
    store.save_settings(&update).unwrap();
    assert_eq!(store.preference("cli_enabled").unwrap().as_deref(), Some("true"));
}

#[test]
fn automatic_updates_default_on_and_persist_for_old_and_new_configs() {
    for source in ["config_version = 1\nupdates = false", "config_version = 1\n[updates]\nauto_check = 'yes'"] {
        assert!(config::decode(&source.parse().unwrap()).is_err());
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.db");
    // Existing installations have no updates table.
    std::fs::write(dir.path().join("config.toml"), "config_version = 1\n[cli]\nenabled = false\n").unwrap();
    let store = WorkspaceStore::open(&path).unwrap();
    assert_eq!(store.preference("auto_check_updates").unwrap().as_deref(), Some("true"));
    assert_eq!(store.settings().unwrap()["updates.auto_check"], crate::SettingValue::Boolean(true));
    assert_eq!(store.preference("update_route").unwrap().as_deref(), Some("auto"));
    store.save_preference("update_route", "cnb").unwrap();
    assert!(store.save_preference("update_route", "https://other.example").is_err());
    store.save_preference("auto_check_updates", "false").unwrap();
    let changes = store.change_count();
    store.save_preference("auto_check_updates", "false").unwrap();
    assert_eq!(store.change_count(), changes);
    assert_eq!(store.preference("cli_enabled").unwrap().as_deref(), Some("false"));
    assert!(store.save_preference("auto_check_updates", "yes").is_err());
    let reopened = WorkspaceStore::open(&path).unwrap();
    assert_eq!(reopened.preference("update_route").unwrap().as_deref(), Some("cnb"));
    assert_eq!(reopened.preference("auto_check_updates").unwrap().as_deref(), Some("false"));
    reopened.save_settings(&[("updates.auto_check".into(), crate::SettingValue::Boolean(true))].into_iter().collect()).unwrap();
    assert_eq!(reopened.preference("auto_check_updates").unwrap().as_deref(), Some("true"));
    let fresh = tempfile::tempdir().unwrap();
    let store = WorkspaceStore::open(&fresh.path().join("workspace.db")).unwrap();
    assert_eq!(store.preference("auto_check_updates").unwrap().as_deref(), Some("true"));
}

#[test]
fn legacy_program_paths_are_retired_on_preference_change_only() {
    use crate::SettingValue::{Boolean, Text};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.db");
    let config_path = dir.path().join("config.toml");
    let legacy = r#"
config_version = 1
[search]
enabled = true
everything_path = 'D:/工具/Everything.exe'
[preview]
enabled = true
provider = 'quicklook'
shortcut = 'Ctrl+Shift+P'
peek_path = 42
quicklook_path = "D:/工具/QuickLook.exe\nignored"
"#;
    std::fs::write(&config_path, legacy).unwrap();
    let store = WorkspaceStore::open(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&config_path).unwrap(), legacy);
    assert_eq!(store.preference("search_enabled").unwrap().as_deref(), Some("1"));
    assert_eq!(store.preference("peek").unwrap().as_deref(), Some("v3\n1\n80\n3\nQuickLook"));
    let settings = store.settings().unwrap();
    assert_eq!(settings["search.enabled"], Boolean(true));
    assert_eq!(settings["preview.enabled"], Boolean(true));
    assert_eq!(settings["preview.provider"], Text("quicklook".into()));
    assert_eq!(settings["preview.shortcut"], Text("Ctrl+Shift+P".into()));
    for key in ["search.everything_path", "preview.peek_path", "preview.quicklook_path"] {
        assert!(!settings.contains_key(key));
        let update = [(key.into(), Text(String::new()))].into_iter().collect();
        assert!(store.preview_settings(&update).is_err());
        assert!(store.save_settings(&update).is_err());
    }
    store.save_preference("search_enabled", "1").unwrap();
    assert_eq!(std::fs::read_to_string(&config_path).unwrap(), legacy);
    store.save_preference("peek", "v2\n1\n80\n3\nPeek\nE:/OldPeek.exe\nE:/OldQuickLook.exe").unwrap();
    drop(store);
    let store = WorkspaceStore::open(&path).unwrap();
    assert_eq!(store.preference("search_enabled").unwrap().as_deref(), Some("1"));
    assert_eq!(store.preference("peek").unwrap().as_deref(), Some("v3\n1\n80\n3\nPeek"));
    let saved = std::fs::read_to_string(&config_path).unwrap();
    assert!(!saved.contains("_path"));
    assert!(store.save_preference("peek", "1\n32\n0\nD:/Peek.exe").is_err());
}

#[test]
fn retired_fields_wait_for_a_real_edit_and_keep_comments_and_extensions() {
    use crate::SettingValue::Text;
    let (dir, store) = open();
    let path = store.config_path().unwrap();
    let original = r#"config_version = 1
# header
[plugins] # plugin note
disabled = " "
[search]
enabled = true
# user note
shortcut = "Ctrl+Shift+Space" # key note
custom = "mine" # custom note
[preview]
shortcut = "Ctrl+Shift+P"
peek_path = 'C:/Peek.exe'
[extension]
peek_path = "keep"
# footer"#.replace('\n', "\r\n");
    std::fs::write(&path, &original).unwrap();
    store.reload_config().unwrap();
    let before = store.change_count();
    let updates = [("language".into(), Text("en-US".into()))].into_iter().collect();
    let expected = store.preview_settings(&updates).unwrap();
    store.save_settings(&[("language".into(), Text("system".into()))].into_iter().collect()).unwrap();
    assert!(store.save_settings(&[("language".into(), Text("invalid".into()))].into_iter().collect()).is_err());
    let backup = dir.path().join("legacy.db");
    store.export_backup(&backup).unwrap();
    assert_eq!(store.change_count(), before);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);

    store.save_settings(&updates).unwrap();
    assert_eq!(store.change_count(), before + 1);
    let saved = std::fs::read_to_string(&path).unwrap();
    let doc = saved.parse::<toml_edit::DocumentMut>().unwrap();
    assert!(!doc.contains_key("plugins"));
    assert!(doc["search"].get("shortcut").is_none());
    assert!(doc["preview"].get("peek_path").is_none());
    assert_eq!(doc["extension"]["peek_path"].as_str(), Some("keep"));
    assert!(saved.contains("custom = \"mine\" # custom note"));
    for comment in ["# header", "# plugin note", "# user note", "# key note", "# footer"] {
        assert_eq!(saved.matches(comment).count(), 1, "{saved}");
    }
    drop(store);
    let mut reopened = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(reopened.settings().unwrap(), expected);
    reopened.restore_backup(&backup).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
}

#[test]
fn retired_fields_support_inline_and_dotted_tables_without_removing_unrelated_data() {
    for (source, expected) in [
        ("search = { shortcut = 'old' }\n[preview]", "[preview]"),
        ("plugins = { disabled = '', # keep inline note\n}", "# keep inline note"),
        ("search.shortcut = 'old'\n[plugins]\ndisabled = 'example.echo'", "disabled = 'example.echo'"),
        ("plugins = { disabled = '', custom = 7 }\n[preview]\npeek_path = 'old'", "custom = 7"),
        ("plugins.disabled = ''\n[search]\neverything_path = 'old'\n[search.extra]\na = 7", "[search.extra]"),
        ("preview = { quicklook_path = 'old', enabled = true }\n[plugins]\ndisabled = false", "disabled = false"),
    ] {
        let (_dir, store) = open();
        let path = store.config_path().unwrap();
        std::fs::write(&path, format!("config_version = 1\n{source}\n")).unwrap();
        store.reload_config().unwrap();
        let preview = store.settings().unwrap()["preview.enabled"].clone();
        store.save_preference("language", "zh-CN").unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("old") && !saved.contains("disabled = ''"), "{saved}");
        assert!(saved.contains(expected), "{saved}");
        store.reload_config().unwrap();
        assert_eq!(store.settings().unwrap()["preview.enabled"], preview);
    }
}

#[test]
fn obsolete_search_shortcut_is_ignored_when_loading_config() {
    let (dir, store) = open();
    drop(store);
    let path = dir.path().join("config.toml");
    let original = std::fs::read_to_string(&path).unwrap();
    assert!(!original.contains("Ctrl+Shift+Space"));
    std::fs::write(&path, original.replace("[search]", "[search]\nshortcut = \"obsolete\"" )).unwrap();
    let reopened = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(reopened.preference("search_enabled").unwrap().as_deref(), Some("0"));
    assert!(reopened.preference("search_hotkey").unwrap().is_none());
}

#[test]
fn deleted_panel_ids_remain_reserved_across_restart_and_legacy_rules() {
    let (dir, mut store) = open();
    let panel = Panel::new(PanelId::new(42), "Removed", RectDip::default());
    store.save_workspace(&Workspace::from_panels(vec![panel]).unwrap()).unwrap();
    store.save_workspace(&Workspace::new()).unwrap();
    drop(store);
    let store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(store.panel_id_high_water().unwrap(), 42);
    store.save_settings(&[("desktop.classification".into(), SettingValue::Text(
        r#"{"rules":[{"target_panel":99,"extensions":["pdf"]}]}"#.into()))].into_iter().collect()).unwrap();
    assert_eq!(store.panel_id_high_water().unwrap(), 42);
    assert_eq!(store.classification_panel_ids().unwrap(), HashSet::from([99]));
}

#[test]
fn classification_recovers_a_legacy_exhausted_panel_counter() {
    let (dir, store) = open();
    let path = dir.path().join("workspace.db");
    store.save_preference("panel_id_high_water", &u64::MAX.to_string()).unwrap();
    drop(store);
    std::fs::write(dir.path().join("config.toml"), r#"config_version = 1
[desktop]
classification = '{"rules":[{"target_panel":9223372036854775807,"extensions":["pdf"]}]}'
"#).unwrap();

    let mut store = WorkspaceStore::open(&path).unwrap();
    assert_eq!(store.panel_id_high_water().unwrap(), 0);
    let original = store.classification_text().unwrap();
    let unrelated = [("desktop.double_click_hide".into(), SettingValue::Boolean(true))].into();
    store.preview_settings(&unrelated).unwrap();
    store.save_settings(&unrelated).unwrap();
    assert_eq!(store.classification_text().unwrap(), original);
    store.save_workspace(&Workspace::new()).unwrap();
    assert!(store.preference("panel_id_high_water").unwrap().is_none());
    let panel = Panel::new(PanelId::new(1), "New", RectDip::default());
    store.save_workspace(&Workspace::from_panels(vec![panel]).unwrap()).unwrap();
    store.save_settings(&[("desktop.classification".into(), SettingValue::Text("{}".into()))].into_iter().collect()).unwrap();
    drop(store);

    let store = WorkspaceStore::open(&path).unwrap();
    assert_eq!(store.panel_id_high_water().unwrap(), 1);
    assert!(store.classification_panel_ids().unwrap().is_empty());
}

#[test]
fn allocated_panel_counter_keeps_a_real_last_id_after_deletion() {
    let (dir, mut store) = open();
    let id = PanelId::new(i64::MAX as u64);
    let panel = Panel::new(id, "Last", RectDip::default());
    store.save_workspace(&Workspace::from_panels(vec![panel]).unwrap()).unwrap();
    store.save_workspace(&Workspace::new()).unwrap();
    drop(store);

    let store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(store.panel_id_high_water().unwrap(), id.get());
}

#[test]
fn accent_color_defaults_to_system_round_trips_and_rejects_invalid_values() {
    let (dir, store) = open();
    assert_eq!(store.preference("accent_color").unwrap().as_deref(), Some("system"));

    store.save_preference("accent_color", "#E3008C").unwrap();
    drop(store);
    let reopened = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(reopened.preference("accent_color").unwrap().as_deref(), Some("#E3008C"));
    let toml = std::fs::read_to_string(dir.path().join("config.toml")).unwrap();
    assert!(toml.contains("accent = \"#E3008C\""));

    reopened.save_preference("accent_color", "system").unwrap();
    drop(reopened);
    let reopened = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    assert_eq!(reopened.preference("accent_color").unwrap().as_deref(), Some("system"));

    for invalid in ["'auto'", "'#123'", "'0078D4'", "'#GGGGGG'", "123"] {
        let doc = format!("config_version = 1\n[appearance]\naccent = {invalid}\n")
            .parse()
            .unwrap();
        assert!(config::decode(&doc).is_err(), "expected invalid accent {invalid}");
    }
}
