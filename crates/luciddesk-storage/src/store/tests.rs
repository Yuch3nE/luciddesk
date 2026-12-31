#[test]
fn bundled_sqlite_omits_unused_extensions_but_keeps_core_safety() {
    let db = rusqlite::Connection::open_in_memory().unwrap();
    for (option, expected) in [
        ("ENABLE_FTS3", false),
        ("ENABLE_FTS5", false),
        ("ENABLE_RTREE", false),
        ("ENABLE_DBSTAT_VTAB", false),
        ("OMIT_LOAD_EXTENSION", true),
        ("ENABLE_API_ARMOR", true),
        ("THREADSAFE=1", true),
        ("DEFAULT_FOREIGN_KEYS", true),
    ] {
        let enabled: bool = db
            .query_row("SELECT sqlite_compileoption_used(?1)", [option], |row| row.get(0))
            .unwrap();
        assert_eq!(enabled, expected, "unexpected SQLite build option: {option}");
    }
}

#[test]
fn unchanged_preferences_do_not_count_as_database_changes() {
    let store = WorkspaceStore::open_in_memory().unwrap();
    store.save_preference("test", "first").unwrap();
    let changes = store.change_count();
    store.save_preference("test", "first").unwrap();
    assert_eq!(store.change_count(), changes);
    store.save_preference("test", "second").unwrap();
    assert_eq!(store.change_count(), changes + 1);
    assert_eq!(store.preference("test").unwrap().as_deref(), Some("second"));
    let options = Workspace::new().pane_options();
    store.save_pane_options(options).unwrap();
    let changes = store.change_count();
    store.save_pane_options(options).unwrap();
    assert_eq!(store.change_count(), changes);
}

#[test]
fn material_strength_round_trips_and_remembers_each_material() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let mut workspace = Workspace::new();
    workspace
        .add_panel(Panel::new(
            PanelId::new(1),
            "Material",
            RectDip::new(0.0, 0.0, 300.0, 200.0),
        ))
        .unwrap();
    for base in [Backdrop::Acrylic, Backdrop::LiquidGlass, Backdrop::Mica] {
        for strength in [0, 33, 50, 100] {
            let value = base.with_strength(strength);
            workspace.set_appearance(luciddesk_core::PanelTheme::Dark, value);
            store.save_workspace(&workspace).unwrap();
            let restored = store.load_workspace().unwrap();
            assert_eq!(restored.appearance(), workspace.appearance());
            assert_eq!(restored.panels()[0].backdrop(), value);
        }
    }
    for base in [Backdrop::Acrylic, Backdrop::LiquidGlass, Backdrop::Mica] {
        assert_eq!(
            store
                .preference(base.strength_key().unwrap())
                .unwrap()
                .as_deref(),
            Some("100")
        );
    }
    workspace.set_appearance(
        luciddesk_core::PanelTheme::Dark,
        Backdrop::Tuned {
            material: luciddesk_core::TunableMaterial::Mica,
            strength: 200,
        },
    );
    assert!(store.save_workspace(&workspace).is_err());
    assert_eq!(
        store.load_workspace().unwrap().appearance().unwrap().1,
        Backdrop::Mica.with_strength(100)
    );
    assert!(super::decode_backdrop("mica_alt_tuned", Some(0.5), None).is_err());
    assert_eq!(Backdrop::MicaAlt.strength(), None);
    assert_eq!(Backdrop::MicaAlt.strength_key(), None);
    assert!(super::decode_backdrop("mica_tuned", Some(f32::NAN), None).is_err());
}

#[test]
fn solid_style_round_trips_and_survives_switching_material() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let mut workspace = Workspace::new();
    workspace
        .add_panel(Panel::new(
            PanelId::new(1),
            "Solid",
            RectDip::new(0.0, 0.0, 300.0, 200.0),
        ))
        .unwrap();
    for opacity in [0.0, 0.5, 1.0] {
        let solid = Backdrop::Solid {
            color: 0x1234ab,
            opacity,
        };
        workspace.set_appearance(luciddesk_core::PanelTheme::Dark, solid);
        store.save_workspace(&workspace).unwrap();
        let restored = store.load_workspace().unwrap();
        assert_eq!(restored.appearance(), workspace.appearance());
        assert_eq!(restored.panels()[0].backdrop(), solid);
    }
    workspace.set_appearance(luciddesk_core::PanelTheme::Dark, Backdrop::Mica);
    store.save_workspace(&workspace).unwrap();
    assert_eq!(
        store.preference("solid_style").unwrap().as_deref(),
        Some("1193131|1")
    );
    for opacity in [f32::NAN, -0.1, 1.1] {
        workspace.set_appearance(
            luciddesk_core::PanelTheme::Dark,
            Backdrop::Solid {
                color: 0x1234ab,
                opacity,
            },
        );
        assert!(store.save_workspace(&workspace).is_err());
        assert_eq!(
            store.load_workspace().unwrap().appearance().unwrap().1,
            Backdrop::Mica
        );
    }
}

#[test]
fn search_panes_round_trip_and_do_not_retain_folder_sources() {
    use luciddesk_core::{Panel, PanelId, RectDip, Workspace};
    let mut store = super::WorkspaceStore::open_in_memory().unwrap();
    let mut panel = Panel::new(
        PanelId::new(7),
        "Everything",
        RectDip::new(120.0, 140.0, 860.0, 520.0),
    );
    panel.set_folder(Some(std::path::PathBuf::from(r"C:\folder")));
    panel.set_search(true);
    assert!(panel.folder().is_none());
    let mut workspace = Workspace::from_panels(vec![panel]).unwrap();
    store.save_workspace(&workspace).unwrap();
    let loaded = store.load_workspace().unwrap();
    assert_eq!(loaded.panels(), workspace.panels());
    assert!(loaded.desktop_items().is_empty());
    workspace
        .panel_mut(PanelId::new(7))
        .unwrap()
        .set_folder(Some(std::path::PathBuf::from(r"C:\folder")));
    assert!(!workspace.panel(PanelId::new(7)).unwrap().is_search());
    store.save_workspace(&workspace).unwrap();
    assert!(store.preference("panel_search:7").unwrap().is_none());
    workspace
        .panel_mut(PanelId::new(7))
        .unwrap()
        .set_search(true);
    store.save_workspace(&workspace).unwrap();
    workspace.remove_panel(PanelId::new(7));
    store.save_workspace(&workspace).unwrap();
    assert!(store.preference("panel_search:7").unwrap().is_none());
}
#[test]
fn folder_sources_survive_reopen_and_are_removed_with_the_panel() {
    let mut store = super::WorkspaceStore::open_in_memory().unwrap();
    let mut folder = luciddesk_core::Panel::new(
        luciddesk_core::PanelId::new(2),
        "映射",
        luciddesk_core::RectDip::default(),
    );
    let path = std::path::PathBuf::from(r"C:\资料\尚未挂载");
    folder.set_folder(Some(path.clone()));
    let mut workspace = luciddesk_core::Workspace::from_panels(vec![
        luciddesk_core::Panel::new(
            luciddesk_core::PanelId::new(1),
            "桌面",
            luciddesk_core::RectDip::default(),
        ),
        folder,
    ])
    .unwrap();
    store.save_preference("peek", "keep").unwrap();
    store.save_workspace(&workspace).unwrap();
    let loaded = store.load_workspace().unwrap();
    assert_eq!(
        loaded
            .panel(luciddesk_core::PanelId::new(2))
            .unwrap()
            .folder(),
        Some(path.as_path())
    );
    assert!(
        loaded
            .panel(luciddesk_core::PanelId::new(1))
            .unwrap()
            .folder()
            .is_none()
    );
    assert!(loaded.desktop_items().is_empty());
    assert!(
        loaded
            .panel(luciddesk_core::PanelId::new(2))
            .unwrap()
            .list_view()
    );
    workspace
        .panel_mut(luciddesk_core::PanelId::new(2))
        .unwrap()
        .set_list_view(false);
    store.save_workspace(&workspace).unwrap();
    assert!(
        !store
            .load_workspace()
            .unwrap()
            .panel(luciddesk_core::PanelId::new(2))
            .unwrap()
            .list_view()
    );
    workspace.remove_panel(luciddesk_core::PanelId::new(2));
    store.save_workspace(&workspace).unwrap();
    assert!(store.preference("panel_folder:2").unwrap().is_none());
    assert!(store.preference("panel_folder_view:2").unwrap().is_none());
    assert_eq!(store.preference("peek").unwrap().as_deref(), Some("keep"));
}
use super::WorkspaceStore;
#[test]
fn desktop_list_preference_is_per_panel_and_removed_with_panel() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let mut workspace = luciddesk_core::Workspace::default();
    let id = luciddesk_core::PanelId::new(42);
    let mut panel = luciddesk_core::Panel::new(id, "List", luciddesk_core::RectDip::new(0.0, 0.0, 400.0, 300.0));
    assert!(!panel.list_view());
    panel.set_list_view(true);
    workspace.add_panel(panel).unwrap();
    store.save_workspace(&workspace).unwrap();
    assert!(store.load_workspace().unwrap().panel(id).unwrap().list_view());
    workspace.remove_panel(id);
    store.save_workspace(&workspace).unwrap();
    assert!(store.preference("panel_desktop_list:42").unwrap().is_none());
}
use luciddesk_core::{
    Backdrop, DesktopItem, DesktopPlacement, GridPosition, Panel, PanelId, RectDip, ShellIdentity,
    Workspace,
};
use rusqlite::Connection;

#[test]
fn nonfinite_panel_geometry_cannot_replace_a_readable_workspace() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let id = PanelId::new(1);
    let original = RectDip::new(-1920.0, -100.0, 320.0, 240.0);
    let mut workspace = Workspace::from_panels(vec![Panel::new(id, "Left", original)]).unwrap();
    store.save_workspace(&workspace).unwrap();
    for rect in [
        RectDip { x: f32::NEG_INFINITY, ..original },
        RectDip { y: f32::NAN, ..original },
        RectDip { height: f32::INFINITY, ..original },
    ] {
        workspace.panel_mut(id).unwrap().set_rect(rect);
        assert!(store.save_workspace(&workspace).is_err());
        assert_eq!(store.load_workspace().unwrap().panel(id).unwrap().rect(), original);
    }
}

#[test]
fn nonfinite_desktop_coordinates_are_rejected_on_save_and_load() {
    use luciddesk_core::{MonitorId, PointDip};
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let mut workspace = Workspace::new();
    let mut item = DesktopItem::new(ShellIdentity::Namespace { parsing_name: "Test".into() }, "Test");
    let placement = |x| DesktopPlacement::FreeDesktop {
        monitor: MonitorId::new("Left"),
        position: PointDip::new(x, -200.0),
    };
    item.set_placement(placement(-1500.0));
    workspace.reconcile_desktop_items([item]);
    store.save_workspace(&workspace).unwrap();
    workspace.desktop_items_mut()[0].set_placement(placement(f32::INFINITY));
    assert!(store.save_workspace(&workspace).is_err());
    assert_eq!(*store.load_workspace().unwrap().desktop_items()[0].placement(), placement(-1500.0));
    store.connection.execute("UPDATE desktop_items SET y=?1", [f64::MAX]).unwrap();
    assert!(store.load_workspace().is_err());
}

#[test]
fn desktop_origins_survive_reopen_and_display_changes_but_not_release_or_deletion() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("workspace.db");
    let pane_id = PanelId::new(1);
    let mut workspace = Workspace::from_panels(vec![
        Panel::new(pane_id, "Group", RectDip::default()),
    ]).unwrap();
    let member = |path: &str, id: u128| {
        let mut item = DesktopItem::new(ShellIdentity::FileSystem {
            path: path.into(), volume_id: Some(1), file_id: Some(id),
        }, path);
        item.set_placement(DesktopPlacement::Pane {
            pane_id, position: GridPosition::new(u32::try_from(id).unwrap(), 0),
        });
        item
    };
    let a = member("A", 1);
    let b = member("B", 2);
    let first = (a.identity().persistent_key(), [250, 75]);
    let second = (b.identity().persistent_key(), [0, 0]);
    workspace.reconcile_desktop_items([a.clone(), b.clone()]);
    {
        let mut store = WorkspaceStore::open(&path).unwrap();
        store.save_workspace(&workspace).unwrap();
        assert!(store.desktop_origins("original").unwrap().is_empty());
        // A first partial batch must not erase other slots as icons become ready.
        for point in [&second, &first] {
            store.save_desktop_origins("original", std::slice::from_ref(point)).unwrap();
        }
        let count = store.change_count();
        store.save_desktop_origins("original", &[first.clone(), second.clone()]).unwrap();
        assert_eq!(store.change_count(), count);
    }
    let store = WorkspaceStore::open(&path).unwrap();
    assert_eq!(store.desktop_origins("original").unwrap(), [first.clone(), second.clone()].into());
    assert!(store.desktop_origins("different").unwrap().is_empty());
    let other = (first.0.clone(), [-960, 99]);
    store.save_desktop_origins("different", std::slice::from_ref(&other)).unwrap();
    drop(store);
    let mut store = WorkspaceStore::open(&path).unwrap();
    assert_eq!(store.desktop_origins("different").unwrap(), [other].into());
    let renamed = member("Renamed", 1);
    workspace.reconcile_desktop_items([renamed.clone(), b.clone()]);
    store.save_workspace(&workspace).unwrap();
    assert_eq!(store.desktop_origins("original").unwrap()[&renamed.identity().persistent_key()], first.1);
    let mut released = renamed;
    released.set_placement(DesktopPlacement::default());
    store.save_desktop_items(&[released]).unwrap();
    // Late confirmations must not resurrect the old slot.
    store.save_desktop_origins("original", std::slice::from_ref(&first)).unwrap();
    store.save_desktop_origins("different", std::slice::from_ref(&first)).unwrap();
    assert_eq!(store.desktop_origins("original").unwrap(), [second.clone()].into());
    assert!(store.desktop_origins("different").unwrap().is_empty());
    store.save_desktop_items(&[a]).unwrap();
    assert!(!store.desktop_origins("original").unwrap().contains_key(&first.0));
    store.save_desktop_origins("different", std::slice::from_ref(&first)).unwrap();
    assert_eq!(store.desktop_origins("different").unwrap(), [first].into());
    assert_eq!(store.desktop_origins("original").unwrap(), [second].into());
    let empty = Workspace::from_panels(workspace.panels().to_vec()).unwrap();
    store.save_workspace(&empty).unwrap();
    assert!(store.desktop_origins("different").unwrap().is_empty());
    assert!(store.desktop_origins("original").unwrap().is_empty());
}

#[test]
fn desktop_origins_keep_legacy_slots_and_bound_history_by_last_changed_write() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let id = PanelId::new(1);
    let mut workspace = Workspace::from_panels(vec![Panel::new(id, "Group", RectDip::default())]).unwrap();
    let mut item = DesktopItem::new(ShellIdentity::Namespace { parsing_name: "test:图标[*]".into() }, "A");
    item.set_placement(DesktopPlacement::Pane { pane_id: id, position: GridPosition::new(0, 0) });
    let key = item.identity().persistent_key();
    workspace.reconcile_desktop_items([item]);
    store.save_workspace(&workspace).unwrap();
    store.save_metadata_preferences(&[
        ("desktop_origin_layout_v1", "legacy"),
        (&format!("desktop_origin:{key}"), "-80,15"),
    ]).unwrap();
    let save = |layout: &str, x| store.save_desktop_origins(layout, &[(key.clone(), [x, 15])]).unwrap();
    for i in 1..8 { save(&format!("display[*]:{i}"), i); }
    assert_eq!(store.desktop_origins("legacy").unwrap()[&key], [-80, 15]);
    store.save_desktop_origins("late", &[("gone".into(), [1, 1])]).unwrap();
    save("invalid", i32::MAX);
    assert_eq!(store.desktop_origins("legacy").unwrap()[&key], [-80, 15]);
    save("legacy", -81);
    save("next", 100);
    assert_eq!(store.desktop_origins("legacy").unwrap()[&key], [-81, 15]);
    assert!(store.desktop_origins("display[*]:1").unwrap().is_empty());
    assert_eq!(store.desktop_origins("display[*]:2").unwrap()[&key], [2, 15]);
    assert_eq!(store.desktop_origins("next").unwrap()[&key], [100, 15]);
}

#[test]
fn saving_released_desktop_items_updates_only_those_rows_and_rolls_back_on_error() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let pane_id = PanelId::new(1);
    let mut workspace = Workspace::from_panels(vec![
        Panel::new(pane_id, "Group", RectDip::default()),
    ]).unwrap();
    let make_item = |name: &str, column| {
        let mut item = DesktopItem::new(ShellIdentity::Namespace {
            parsing_name: format!("test:{name}"),
        }, name);
        item.set_placement(DesktopPlacement::Pane { pane_id, position: GridPosition::new(column, 0) });
        item
    };
    let grouped = make_item("Release", 0);
    let retained = make_item("Keep", 1);
    workspace.reconcile_desktop_items([grouped.clone(), retained.clone()]);
    store.save_workspace(&workspace).unwrap();
    let before = store.change_count();

    let mut released = grouped.clone();
    released.set_placement(DesktopPlacement::default());
    store.save_desktop_items(std::slice::from_ref(&released)).unwrap();
    assert_eq!(store.change_count(), before + 1);
    let saved = store.load_workspace().unwrap();
    assert_eq!(saved.panels(), workspace.panels());
    assert_eq!(saved.desktop_item(released.identity()), Some(&released));
    assert_eq!(saved.desktop_item(retained.identity()), Some(&retained));

    let mut invalid = retained.clone();
    invalid.set_placement(DesktopPlacement::Pane {
        pane_id: PanelId::new(u64::MAX),
        position: GridPosition::new(1, 0),
    });
    assert!(store.save_desktop_items(&[grouped, invalid]).is_err());
    let saved = store.load_workspace().unwrap();
    assert_eq!(saved.desktop_item(released.identity()), Some(&released));
    assert_eq!(saved.desktop_item(retained.identity()), Some(&retained));
    assert_eq!(store.change_count(), before + 1);
}

#[test]
fn snapshot_removes_only_obsolete_keys_after_a_patch_and_same_path_replacement() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let id = PanelId::new(1);
    let mut workspace = Workspace::from_panels(vec![Panel::new(id, "Group", RectDip::default())]).unwrap();
    let file = |name: &str, file_id| DesktopItem::new(ShellIdentity::FileSystem {
        path: name.into(), volume_id: Some(1), file_id: Some(file_id),
    }, name);
    let mut old = file("Editor.lnk", 1);
    old.set_placement(DesktopPlacement::Pane { pane_id: id, position: GridPosition::new(3, 2) });
    let retained = file("Keep.txt", 2);
    workspace.reconcile_desktop_items([old, retained.clone(), file("Deleted.txt", 3)]);
    store.save_workspace(&workspace).unwrap();
    let mut renamed = retained;
    renamed.set_display_name("Keep");
    store.save_desktop_items(std::slice::from_ref(&renamed)).unwrap();
    let mut patched = store.load_workspace().unwrap();
    assert_eq!(patched.desktop_items().len(), 3);
    patched.reconcile_desktop_items([renamed.clone(), file("Editor.lnk", 4), file("New.txt", 5)]);
    let before = store.change_count();
    store.save_workspace(&patched).unwrap();
    assert_eq!(store.change_count(), before + 4); // Two new keys and two obsolete keys.
    let saved = store.load_workspace().unwrap();
    assert_eq!(saved.desktop_items().len(), 3);
    for item in patched.desktop_items() {
        assert_eq!(saved.desktop_item(item.identity()), Some(item));
    }
    assert_eq!(saved.desktop_item(renamed.identity()), Some(&renamed));
    store.save_workspace(&patched).unwrap();
    assert_eq!(store.change_count(), before + 4);
}

#[test]
fn missing_shortcuts_are_not_persisted_or_restored_after_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("workspace.db");
    let mut store = WorkspaceStore::open(&path).unwrap();
    let mut workspace = store.load_workspace().unwrap();
    workspace.add_panel(Panel::new(PanelId::new(42), "Music", RectDip::default())).unwrap();
    let identity = ShellIdentity::from_path("Music.lnk");
    let mut item = DesktopItem::new(identity.clone(), "Music");
    item.set_placement(DesktopPlacement::Pane { pane_id: PanelId::new(42), position: GridPosition::new(2, 3) });
    workspace.reconcile_desktop_items([item]);
    store.save_workspace(&workspace).unwrap();
    workspace.reconcile_desktop_items([]);
    store.save_workspace(&workspace).unwrap();
    let backup = directory.path().join("backup.db");
    store.export_backup(&backup).unwrap();
    let restored = WorkspaceStore::read_backup(&backup).unwrap().load_workspace().unwrap();
    assert_eq!(restored.panels(), workspace.panels());
    assert!(restored.desktop_items().is_empty());
    assert_eq!(store.connection.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE name='shortcut_history'", [], |r| r.get::<_, i64>(0),
    ).unwrap(), 0);
    drop(store);
    let store = WorkspaceStore::open(&path).unwrap();
    let mut reopened = store.load_workspace().unwrap();
    assert_eq!(reopened.panels(), workspace.panels());
    assert!(reopened.desktop_items().is_empty());
    reopened.reconcile_desktop_items([DesktopItem::new(identity, "Music")]);
    assert!(matches!(reopened.desktop_items()[0].placement(), DesktopPlacement::FreeDesktop { .. }));
}

#[test]
fn workspace_round_trips() {
    let mut panel = Panel::new(
        PanelId::new(42),
        "Downloads",
        RectDip::new(-300.0, 75.0, 540.0, 480.0),
    );
    panel.set_backdrop(Backdrop::Translucent { opacity: 0.72 });
    panel.set_collapsed(true);
    panel.set_auto_hide(true);
    panel.set_always_on_top(true);
    panel.set_theme(luciddesk_core::PanelTheme::Light);

    let mut workspace = Workspace::from_panels(vec![panel]).unwrap();
    let mut desktop_item = DesktopItem::new(
        ShellIdentity::Namespace {
            parsing_name: "::{645FF040-5081-101B-9F08-00AA002F954E}".into(),
        },
        "Recycle Bin",
    );
    desktop_item.set_placement(DesktopPlacement::Pane {
        pane_id: PanelId::new(42),
        position: GridPosition::new(1, 2),
    });
    workspace.reconcile_desktop_items([desktop_item]);
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    for (theme, backdrop) in [
        (luciddesk_core::PanelTheme::System, Backdrop::MicaAlt),
        (luciddesk_core::PanelTheme::Light, Backdrop::Translucent { opacity: 0.72 }),
        (luciddesk_core::PanelTheme::Dark, Backdrop::Mica),
        (luciddesk_core::PanelTheme::Wallpaper, Backdrop::Acrylic),
    ] {
        let panel = workspace.panel_mut(PanelId::new(42)).unwrap();
        panel.set_theme(theme);
        panel.set_backdrop(backdrop);
        store.save_workspace(&workspace).unwrap();
        assert_eq!(store.load_workspace().unwrap(), workspace);
    }
}

#[test]
fn panel_theme_defaults_survive_backup_without_changing_the_app_or_pinned_panels() {
    use luciddesk_core::PanelTheme;
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("workspace.db");
    let backup = dir.path().join("themes.db");
    std::fs::write(dir.path().join("config.toml"), "config_version=1\n[appearance]\ntheme='light'\n").unwrap();
    let mut store = WorkspaceStore::open(&db).unwrap();
    let mut workspace = store.load_workspace().unwrap();
    assert_eq!(workspace.panel_theme_override(), None);
    assert_eq!(workspace.panel_defaults().0, PanelTheme::Light);
    let [one, two, three] = [1, 2, 3].map(PanelId::new);
    for id in [one, two] {
        workspace.add_panel(Panel::new(id, "Panel", RectDip::default())).unwrap();
    }
    workspace.panel_mut(two).unwrap().set_theme(PanelTheme::System);
    workspace.set_panel_theme_override(Some(PanelTheme::Wallpaper));
    store.save_workspace(&workspace).unwrap();
    store.export_backup(&backup).unwrap();
    workspace.set_panel_theme_override(None);
    workspace.set_appearance(PanelTheme::Dark, Backdrop::Acrylic);
    store.save_workspace(&workspace).unwrap();
    store.restore_backup(&backup).unwrap();
    drop(store);
    let mut store = WorkspaceStore::open(&db).unwrap();
    let mut restored = store.load_workspace().unwrap();
    assert_eq!(restored.appearance_or_default().0, PanelTheme::Light);
    assert_eq!(restored.panel_theme_override(), Some(PanelTheme::Wallpaper));
    restored.add_panel(Panel::new(three, "New", RectDip::default())).unwrap();
    restored.set_appearance(PanelTheme::Dark, Backdrop::Mica);
    for id in [one, three] {
        assert_eq!(restored.panel(id).unwrap().theme(), PanelTheme::Wallpaper);
    }
    restored.set_panel_theme_override(None);
    store.save_workspace(&restored).unwrap();
    let loaded = store.load_workspace().unwrap();
    assert_eq!(loaded.panel_theme_override(), None);
    assert_eq!(loaded.panel(one).unwrap().theme(), PanelTheme::Dark);
    assert_eq!(loaded.panel(two).unwrap().theme(), PanelTheme::System);
    assert_eq!(loaded.panel(three).unwrap().theme(), PanelTheme::Dark);
}

#[test]
fn wallpaper_theme_preserves_global_and_explicit_choices_through_backup() {
    use luciddesk_core::PanelTheme;
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("wallpaper.db");
    let mut store = WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    let mut workspace = Workspace::new();
    let [one, two] = [1, 2].map(PanelId::new);
    for id in [one, two] {
        workspace.add_panel(Panel::new(id, "Panel", RectDip::default())).unwrap();
    }
    workspace.set_appearance(PanelTheme::Wallpaper, Backdrop::Acrylic);
    workspace.panel_mut(two).unwrap().set_theme(PanelTheme::Wallpaper);
    store.save_workspace(&workspace).unwrap();
    store.export_backup(&backup).unwrap();
    workspace.set_appearance(PanelTheme::Dark, Backdrop::Mica);
    workspace.panel_mut(two).unwrap().set_theme(PanelTheme::Light);
    store.save_workspace(&workspace).unwrap();
    store.restore_backup(&backup).unwrap();
    let mut loaded = store.load_workspace().unwrap();
    assert_eq!(loaded.appearance_or_default().0, PanelTheme::Wallpaper);
    assert_eq!(loaded.panel(one).unwrap().theme(), PanelTheme::Wallpaper);
    loaded.set_appearance(PanelTheme::Light, Backdrop::Mica);
    assert_eq!(loaded.panel(one).unwrap().theme(), PanelTheme::Light);
    assert_eq!(loaded.panel(two).unwrap().theme(), PanelTheme::Wallpaper);
    loaded.panel_mut(one).unwrap().set_theme(PanelTheme::System);
    loaded.remove_panel(two);
    store.save_workspace(&loaded).unwrap();
    for id in [one, two] {
        assert_eq!(store.preference(&format!("panel_wallpaper_theme:{id}")).unwrap(), None);
    }
    assert_eq!(store.load_workspace().unwrap().panel(one).unwrap().theme(), PanelTheme::System);
}

#[test]
fn explicit_appearance_equal_to_defaults_survives_reload_and_tab_switches() {
    use luciddesk_core::{PaneTabs, PanelTheme};
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let mut workspace = Workspace::new();
    let theme = PanelTheme::Dark;
    let material = Backdrop::Mica.with_strength(22);
    workspace.set_appearance(theme, material);
    let [one, two, three, four] = [1, 2, 3, 4].map(PanelId::new);
    for id in [one, two, three, four] {
        workspace.add_panel(Panel::new(id, "Panel", RectDip::default())).unwrap();
    }
    workspace.panel_mut(one).unwrap().set_theme(theme);
    workspace.panel_mut(two).unwrap().set_backdrop(material);
    workspace.panel_mut(three).unwrap().set_theme(theme);
    workspace.panel_mut(three).unwrap().set_backdrop(material);
    workspace.set_tab_groups(vec![PaneTabs { members: vec![one, two], active: one }]).unwrap();
    store.save_workspace(&workspace).unwrap();
    let mut loaded = store.load_workspace().unwrap();
    loaded.set_tab_groups(vec![PaneTabs { members: vec![one, two], active: two }]).unwrap();
    let solid = Backdrop::Solid { color: 0x123456, opacity: 0.65 };
    loaded.set_appearance(PanelTheme::Light, solid);
    store.save_workspace(&loaded).unwrap();
    let restored = store.load_workspace().unwrap();
    for (id, follow_theme, follow_material) in [
        (one, false, true), (two, true, false), (three, false, false), (four, true, true),
    ] {
        let panel = restored.panel(id).unwrap();
        assert_eq!((panel.inherits_theme(), panel.inherits_backdrop()), (follow_theme, follow_material));
        assert_eq!(panel.theme(), if follow_theme { PanelTheme::Light } else { theme });
        assert_eq!(panel.backdrop(), if follow_material { solid } else { material });
    }
}

#[test]
fn global_appearance_survives_empty_workspace_and_new_panels() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let mut workspace = Workspace::new();
    workspace.set_appearance(luciddesk_core::PanelTheme::Dark, Backdrop::MicaAlt);
    store.save_workspace(&workspace).unwrap();
    let mut restored = store.load_workspace().unwrap();
    assert_eq!(restored.appearance(), workspace.appearance());
    restored
        .add_panel(Panel::new(PanelId::new(1), "New", RectDip::default()))
        .unwrap();
    assert_eq!(restored.panels()[0].theme(), luciddesk_core::PanelTheme::Dark);
    assert_eq!(restored.panels()[0].backdrop(), Backdrop::MicaAlt);
    store.save_workspace(&restored).unwrap();
    assert_eq!(store.load_workspace().unwrap(), restored);
}

#[test]
fn save_replaces_previous_snapshot() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let first =
        Workspace::from_panels(vec![Panel::new(PanelId::new(1), "One", RectDip::default())])
            .unwrap();
    store.save_workspace(&first).unwrap();
    store.save_workspace(&Workspace::new()).unwrap();
    assert!(store.load_workspace().unwrap().panels().is_empty());
}

#[test]
fn rejects_incompatible_structure_without_modifying_data() {
    let connection = Connection::open_in_memory().unwrap();
    connection.execute_batch("CREATE TABLE metadata(key TEXT PRIMARY KEY, value TEXT NOT NULL); INSERT INTO metadata VALUES ('sentinel','keep');").unwrap();
    assert!(super::initialize_schema(&connection, super::SchemaCheck::Version).is_err());
    let value: String = connection
        .query_row("SELECT value FROM metadata WHERE key='sentinel'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(value, "keep");
    let count: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type='table'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn size_sort_upgrades_existing_databases_and_survives_reopen() {
    for (legacy, has_folder_view) in [(true, false), (false, false), (false, true), (true, true)] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("workspace.db");
        let connection = Connection::open(&path).unwrap();
        let schema = if legacy {
            super::schema::SCHEMA.replace("sort_column BETWEEN 0 AND 3", "sort_column BETWEEN 0 AND 2")
        } else {
            super::schema::SCHEMA.to_owned()
        };
        connection.execute_batch(&schema).unwrap();
        if has_folder_view {
            connection.execute_batch(super::folder_view::SCHEMA).unwrap();
        }
        // Seed through the old store directly so the upgrade is exercised with
        // real mappings, view options, and pre-existing sort values.
        let mut old = WorkspaceStore { connection, snapshot_directory: None, config: None, on_change: None, committed_changes: std::cell::Cell::new(0) };
        let mut panel = Panel::new(PanelId::new(2), "Folder", RectDip::default());
        panel.set_folder(Some(std::path::PathBuf::from(r"C:\Downloads")));
        panel.set_list_view(false);
        let workspace = Workspace::from_panels(vec![panel]).unwrap();
        old.save_workspace(&workspace).unwrap();
        old.save_preference("panel_folder_sort:2", "2:desc").unwrap();
        if has_folder_view {
            old.save_preference("panel_folder_visible_columns:2", "5").unwrap();
        }
        old.connection.execute("INSERT INTO metadata VALUES (?1,?2)", ["panel_folder_columns:2", "0.4,0.2,0.3,0.1"]).unwrap();
        drop(old);
        let mut store = WorkspaceStore::open_database(&path).unwrap();
        assert_eq!(store.load_workspace().unwrap(), workspace);
        if has_folder_view {
            assert_eq!(store.preference("panel_folder_visible_columns:2").unwrap().as_deref(), Some("5"));
        }
        assert_eq!(
            store.folder_preferences(PanelId::new(2)).unwrap().column_widths,
            Some([0.4, 0.2, 0.3, 0.1]),
        );
        assert_eq!(store.preference("panel_folder_sort:2").unwrap().as_deref(), Some("2:desc"));
        for value in ["3:asc", "3:desc", "0:asc", "3:desc"] {
            store.save_preference("panel_folder_sort:2", value).unwrap();
            store.save_workspace(&workspace).unwrap();
            drop(store);
            store = WorkspaceStore::open_database(&path).unwrap();
            assert_eq!(store.preference("panel_folder_sort:2").unwrap().as_deref(), Some(value));
            assert_eq!(store.load_workspace().unwrap(), workspace);
        }
        for value in ["4:asc", "-1:asc", "3:invalid"] {
            assert!(store.save_preference("panel_folder_sort:2", value).is_err());
        }
        assert_eq!(store.preference("panel_folder_sort:2").unwrap().as_deref(), Some("3:desc"));
        assert_eq!(store.preference("panel_folder_columns:2").unwrap().as_deref(), Some("0.400000,0.200000,0.300000,0.100000"));
        store.save_workspace(&Workspace::new()).unwrap();
        assert_eq!(store.preference("panel_folder_sort:2").unwrap(), None);
    }
}

#[test]
fn folder_sort_upgrade_does_not_modify_an_incompatible_database() {
    let connection = Connection::open_in_memory().unwrap();
    connection.execute_batch(&super::schema::SCHEMA.replace(
        "sort_column BETWEEN 0 AND 3", "sort_column BETWEEN 0 AND 2"
    )).unwrap();
    connection.execute_batch("ALTER TABLE monitor_layouts ADD COLUMN unexpected TEXT;").unwrap();
    let snapshot = || connection.prepare("SELECT sql FROM sqlite_schema ORDER BY name").unwrap()
        .query_map([], |row| row.get::<_, Option<String>>(0)).unwrap()
        .collect::<Result<Vec<_>, _>>().unwrap();
    let before = snapshot();
    assert!(super::initialize_schema(&connection, super::SchemaCheck::Version).is_err());
    assert_eq!(snapshot(), before);
}

#[test]
fn option_update_does_not_rewrite_workspace_rows() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let workspace = Workspace::from_panels(vec![Panel::new(
        PanelId::new(1),
        "Keep",
        RectDip::default(),
    )])
    .unwrap();
    store.save_workspace(&workspace).unwrap();
    store.connection.execute_batch("CREATE TRIGGER forbid_panel_delete BEFORE DELETE ON panels BEGIN SELECT RAISE(ABORT, 'unexpected workspace rewrite'); END;").unwrap();
    let options = luciddesk_core::PaneOptions {
        corner_radius: 24.0,
        ..luciddesk_core::PaneOptions::DEFAULT
    };
    store.save_pane_options(options).unwrap();
    let restored = store.load_workspace().unwrap();
    assert_eq!(restored.panels(), workspace.panels());
    assert_eq!(restored.pane_options(), options);
}

#[test]
fn pane_options_round_trip_without_panels() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    assert_eq!(
        store.load_workspace().unwrap().pane_options(),
        luciddesk_core::PaneOptions::DEFAULT
    );
    for bits in 0..8 {
        let options = luciddesk_core::PaneOptions {
            corner_radius: if bits & 1 != 0 { 24.0 } else { 0.0 },
            border: bits & 2 != 0,
            snap: bits & 4 != 0,
            text: luciddesk_core::PanelText::Auto,
            text_protection: true,
            ..luciddesk_core::PaneOptions::DEFAULT
        };
        let mut workspace = Workspace::new();
        workspace.set_pane_options(options);
        store.save_workspace(&workspace).unwrap();
        let reopened =
            WorkspaceStore::from_connection(store.connection, super::SchemaCheck::Version).unwrap();
        assert_eq!(reopened.load_workspace().unwrap().pane_options(), options);
        store = reopened;
    }
}

#[test]
fn panel_text_modes_round_trip_and_legacy_options_default_to_auto() {
    use luciddesk_core::PanelText;
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    store
        .save_preference("pane_options", "6|true|false")
        .unwrap();
    assert_eq!(
        store.load_workspace().unwrap().pane_options().text,
        PanelText::Auto
    );
    for value in ["6|true|false", "6|true|false|dark", "6|true|false|dark|false|100"] {
        store.save_preference("pane_options", value).unwrap();
        assert_eq!(store.load_workspace().unwrap().pane_options().text_shadow, luciddesk_core::TextShadow::Auto);
        assert!(
            !store
                .load_workspace()
                .unwrap()
                .pane_options()
                .text_protection
        );
    }
    for (text, text_protection) in [PanelText::Auto, PanelText::Light, PanelText::Dark]
        .into_iter()
        .flat_map(|text| [true, false].map(|enabled| (text, enabled)))
    {
        let options = luciddesk_core::PaneOptions {
            text,
            text_protection,
            ..Default::default()
        };
        store.save_pane_options(options).unwrap();
        let workspace = store.load_workspace().unwrap();
        assert_eq!(workspace.pane_options(), options);
        store.save_workspace(&workspace).unwrap();
        assert_eq!(store.load_workspace().unwrap().pane_options(), options);
    }
}

#[test]
fn fractional_corner_radius_round_trips_and_rejects_non_finite_values() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let options = luciddesk_core::PaneOptions {
        corner_radius: 6.375,
        ..Default::default()
    };
    store.save_pane_options(options).unwrap();
    let workspace = store.load_workspace().unwrap();
    assert_eq!(workspace.pane_options().corner_radius, 6.375);
    store.save_workspace(&workspace).unwrap();
    assert_eq!(
        store.load_workspace().unwrap().pane_options().corner_radius,
        6.375
    );
    for radius in ["NaN", "inf", "-0.5", "24.1"] {
        store
            .save_preference("pane_options", &format!("{radius}|true|true"))
            .unwrap();
        assert!(store.load_workspace().is_err());
    }
}

#[test]
fn current_database_reopens_without_reinitializing_it() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let workspace = Workspace::from_panels(vec![Panel::new(
        PanelId::new(1),
        "Current",
        RectDip::default(),
    )])
    .unwrap();
    store.save_workspace(&workspace).unwrap();
    let reopened =
        WorkspaceStore::from_connection(store.connection, super::SchemaCheck::Version).unwrap();
    assert_eq!(reopened.load_workspace().unwrap(), workspace);
}
#[test]
fn successful_changes_notify_without_notifying_for_noops_or_failed_writes() {
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let notified = count.clone();
    store.set_change_callback(move || { notified.fetch_add(1, Ordering::Relaxed); });
    store.save_preference("notification-test", "one").unwrap();
    assert_eq!(count.load(Ordering::Relaxed), 1);
    store.save_preference("notification-test", "one").unwrap();
    assert_eq!(count.load(Ordering::Relaxed), 1);
    store.connection.execute_batch("PRAGMA query_only=ON").unwrap();
    assert!(store.save_preference("notification-test", "two").is_err());
    assert_eq!(count.load(Ordering::Relaxed), 1);
    store.connection.execute_batch("PRAGMA query_only=OFF").unwrap();
    let snapshot = store.backup_snapshot().unwrap();
    snapshot.save_preference("notification-test", "snapshot").unwrap();
    assert_eq!(count.load(Ordering::Relaxed), 1, "background copies must not notify the live store");
}

#[test]
fn combined_geometry_save_is_one_commit_and_unchanged_save_is_read_only() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("workspace.db");
    let mut store = WorkspaceStore::open(&path).unwrap();
    let id = PanelId::new(1);
    let mut workspace = Workspace::from_panels(vec![Panel::new(id,"Test",RectDip::default())]).unwrap();
    store.save_workspace(&workspace).unwrap();
    workspace = store.load_workspace().unwrap();
    let observer = rusqlite::Connection::open(&path).unwrap();
    let version = || observer.query_row("PRAGMA data_version", [], |row| row.get::<_,u64>(0)).unwrap();
    let before = version();
    let rect = RectDip::new(100.0,200.0,480.0,360.0);
    workspace.panel_mut(id).unwrap().set_rect(rect);
    store.save_workspace_with_layout(&workspace,Some(("single",&[(id,rect)]))).unwrap();
    assert_eq!(version(),before+1);
    let changed = store.change_count();
    let bytes = std::fs::read(&path).unwrap();
    let timestamp = std::fs::metadata(&path).unwrap().modified().unwrap();
    store.save_workspace_with_layout(&workspace,Some(("single",&[(id,rect)]))).unwrap();
    assert_eq!(version(),before+1);
    assert_eq!(store.change_count(),changed);
    assert_eq!(std::fs::read(&path).unwrap(),bytes);
    assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(),timestamp);
    let original = store.load_workspace().unwrap();
    workspace.panel_mut(id).unwrap().set_title("Should roll back");
    assert!(store.save_workspace_with_layout(&workspace,Some(("single",&[(PanelId::new(999),rect)]))).is_err());
    assert_eq!(store.load_workspace().unwrap(),original);
    assert_eq!(store.monitor_layout("single").unwrap(),vec![(id,rect)]);
    assert_eq!(version(),before+1);
}

#[test]
fn sqlite_creation_leaves_existing_json_untouched() {
    let directory = tempfile::tempdir().unwrap();
    let json = directory.path().join("workspace.json");
    std::fs::write(&json,b"existing JSON is preserved").unwrap();
    let path = directory.path().join("workspace.db");
    let store = WorkspaceStore::open(&path).unwrap();
    assert!(store.load_workspace().unwrap().panels().is_empty());
    assert!(std::fs::read(path).unwrap().starts_with(b"SQLite format 3\0"));
    assert_eq!(std::fs::read(json).unwrap(),b"existing JSON is preserved");
}


#[test]
fn legacy_layout_index_is_added_once_without_changing_rows() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("workspace.db");
    let mut store = WorkspaceStore::open_database(&path).unwrap();
    let id = PanelId::new(1);
    let rect = RectDip::default();
    let workspace = Workspace::from_panels(vec![Panel::new(id, "Keep", rect)]).unwrap();
    store.save_workspace_with_layout(&workspace, Some(("dual", &[(id, rect)]))).unwrap();
    store.connection
        .execute_batch("DROP INDEX monitor_layouts_panel; PRAGMA user_version = 0;")
        .unwrap();
    drop(store);
    let store = WorkspaceStore::open_database(&path).unwrap();
    assert_eq!(store.load_workspace().unwrap(), workspace);
    assert_eq!(store.monitor_layout("dual").unwrap(), vec![(id, rect)]);
    let columns: Vec<String> = store.connection.prepare("PRAGMA index_info(monitor_layouts_panel)").unwrap()
        .query_map([], |r| r.get(2)).unwrap().collect::<Result<_, _>>().unwrap();
    assert_eq!(columns, vec!["panel_id"]);
    drop(store);
    let bytes = std::fs::read(&path).unwrap();
    let store = WorkspaceStore::open_database(&path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(store.change_count(), 0);
}

#[test]
fn missing_layout_index_does_not_partially_upgrade_incompatible_schema() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    connection.execute_batch(super::schema::SCHEMA).unwrap();
    connection.execute_batch("DROP INDEX monitor_layouts_panel; DROP INDEX desktop_items_pane;").unwrap();
    assert!(super::schema::validate_and_upgrade(&connection).is_err());
    let count: i64 = connection.query_row("SELECT count(*) FROM sqlite_schema WHERE name='monitor_layouts_panel'", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 0);
    let version: i32 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 0);
}

#[test]
fn unchanged_appearance_and_layout_do_not_write_or_notify() {
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let id = PanelId::new(1);
    let rect = RectDip::default();
    let mut workspace = Workspace::from_panels(vec![Panel::new(id, "Test", rect)]).unwrap();
    workspace.set_appearance_defaults(luciddesk_core::PanelTheme::Dark, Backdrop::Mica);
    store.save_workspace_with_layout(&workspace, Some(("single", &[(id, rect)]))).unwrap();
    let changes = store.change_count();
    let count = Arc::new(AtomicUsize::new(0));
    let notified = count.clone();
    store.set_change_callback(move || { notified.fetch_add(1, Ordering::Relaxed); });
    for _ in 0..10 {
        store.save_workspace_with_layout(&workspace, Some(("single", &[(id, rect)]))).unwrap();
        store.save_monitor_layout("single", &[(id, rect)]).unwrap();
    }
    assert_eq!(store.change_count(), changes);
    assert_eq!(count.load(Ordering::Relaxed), 0);
    workspace.panel_mut(id).unwrap().set_title("Changed");
    store.save_workspace(&workspace).unwrap();
    assert_eq!(store.change_count(), changes + 1, "only the renamed panel should change");
    assert_eq!(count.load(Ordering::Relaxed), 1);
}

#[test]
fn deleting_panel_cascades_layouts_and_cleans_only_its_preferences() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let id = PanelId::new(1);
    let rect = RectDip::default();
    let mut panel = Panel::new(id, "Folder", rect);
    panel.set_folder(Some(std::path::PathBuf::from("C:/Example")));
    store.save_workspace(&Workspace::from_panels(vec![panel]).unwrap()).unwrap();
    for topology in ["single", "dual"] {
        store.save_monitor_layout(topology, &[(id, rect)]).unwrap();
    }
    for key in ["panel_desktop_list:1", "panel_folder_columns:1", "panel_folder_visible_columns:1", "panel_folder_columns:11"] {
        store.save_preference(key, match key { "panel_folder_columns:1"=>"0.4,0.2,0.3,0.1", "panel_folder_visible_columns:1"=>"15", _=>"keep until removed" }).unwrap();
    }
    store.save_workspace(&Workspace::new()).unwrap();
    for topology in ["single", "dual"] {
        assert!(store.monitor_layout(topology).unwrap().is_empty());
    }
    for key in ["panel_desktop_list:1", "panel_folder_columns:1", "panel_folder_visible_columns:1", "panel_folder_sort:1"] {
        assert_eq!(store.preference(key).unwrap(), None);
    }
    assert_eq!(store.preference("panel_folder_columns:11").unwrap().as_deref(), Some("keep until removed"));
    assert_eq!(store.connection.query_row("SELECT count(*) FROM panel_folder_settings", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}


#[test]
fn failed_commit_does_not_advance_backup_revision() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let id = PanelId::new(1);
    let rect = RectDip::default();
    let mut workspace = Workspace::from_panels(vec![Panel::new(id, "Original", rect)]).unwrap();
    store.save_workspace(&workspace).unwrap();
    let before = store.change_count();
    workspace.panel_mut(id).unwrap().set_title("Rolled back");
    assert!(store.save_workspace_with_layout(&workspace, Some(("test", &[(PanelId::new(999), rect)]))).is_err());
    assert_eq!(store.change_count(), before);
    workspace.panel_mut(id).unwrap().set_title("Original");
    store.save_workspace(&workspace).unwrap();
    assert_eq!(store.change_count(), before, "a later no-op must not count rolled-back changes");
    workspace.panel_mut(id).unwrap().set_title("Committed");
    store.save_workspace(&workspace).unwrap();
    assert_eq!(store.change_count(), before + 1);
}

#[test]
fn metadata_batch_commits_once_and_rolls_back_as_a_unit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.db");
    let store = WorkspaceStore::open(&path).unwrap();
    let observer = rusqlite::Connection::open(&path).unwrap();
    let version = || observer.query_row("PRAGMA data_version", [], |r| r.get::<_, u64>(0)).unwrap();
    let before = version();
    store.save_metadata_preferences(&[("a", "one"), ("b", "two"), ("c", "three")]).unwrap();
    assert_eq!(version(), before + 1);
    let changes = store.change_count();
    store.save_metadata_preferences(&[("a", "one"), ("b", "two")]).unwrap();
    assert_eq!(version(), before + 1);
    assert_eq!(store.change_count(), changes);
    store.connection.execute_batch("CREATE TEMP TRIGGER reject_b BEFORE UPDATE ON metadata WHEN NEW.key='b' BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
    assert!(store.save_metadata_preferences(&[("a", "changed"), ("b", "changed")]).is_err());
    assert_eq!(store.preference("a").unwrap().as_deref(), Some("one"));
    assert_eq!(store.change_count(), changes);
    assert_eq!(version(), before + 1);
    assert!(store.save_metadata_preferences(&[("a", "changed"), ("language", "en-US")]).is_err());
    assert_eq!(store.preference("a").unwrap().as_deref(), Some("one"));
}

#[test]
fn tab_selection_changes_only_tab_metadata_and_rejects_stale_selection() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let one = PanelId::new(1);
    let two = PanelId::new(2);
    let mut workspace = Workspace::from_panels(vec![Panel::new(one, "One", RectDip::default()), Panel::new(two, "Two", RectDip::default())]).unwrap();
    workspace.set_tab_groups(vec![luciddesk_core::PaneTabs { members: vec![one, two], active: one }]).unwrap();
    store.save_workspace(&workspace).unwrap();
    store.connection.execute_batch("CREATE TEMP TRIGGER no_panel_update BEFORE UPDATE ON panels BEGIN SELECT RAISE(ABORT,'unexpected panel update'); END;").unwrap();
    let before = store.change_count();
    store.save_active_tab(one, two).unwrap();
    assert_eq!(store.change_count(), before + 1);
    assert_eq!(store.load_workspace().unwrap().tab_groups()[0].active, two);
    store.save_active_tab(two, two).unwrap();
    assert_eq!(store.change_count(), before + 1);
    assert!(store.save_active_tab(one, two).is_err());
    assert!(store.save_active_tab(two, PanelId::new(999)).is_err());
    assert_eq!(store.change_count(), before + 1);
    store.save_active_tab(two, one).unwrap();
    assert_eq!(store.load_workspace().unwrap(), workspace);
}

#[test]
fn folder_view_is_structured_noop_safe_and_cascades() {
    let mut store=WorkspaceStore::open_in_memory().unwrap();
    let id=PanelId::new(1);let mut panel=Panel::new(id,"folder",RectDip::default());panel.set_folder(Some("C:/test".into()));
    store.save_workspace(&Workspace::from_panels(vec![panel]).unwrap()).unwrap();
    store.save_preference("panel_folder_columns:1","0.4,0.2,0.3,0.1").unwrap();
    store.save_preference("panel_folder_visible_columns:1","7").unwrap();
    let count=store.change_count();
    store.save_preference("panel_folder_columns:1","0.400000,0.200000,0.300000,0.100000").unwrap();
    store.save_preference("panel_folder_visible_columns:1","7").unwrap();
    assert_eq!(store.change_count(),count);
    assert!(store.save_preference("panel_folder_columns:1","NaN,0.2,0.3,0.1").is_err());
    assert!(store.save_preference("panel_folder_visible_columns:1","2").is_err());
    assert_eq!(store.connection.query_row("SELECT count(*) FROM metadata WHERE key LIKE 'panel_folder_%'",[],|r|r.get::<_,u64>(0)).unwrap(),0);
    store.save_workspace(&Workspace::new()).unwrap();
    assert_eq!(store.connection.query_row("SELECT count(*) FROM panel_folder_view",[],|r|r.get::<_,u64>(0)).unwrap(),0);
}
#[test]
fn geometry_only_save_preserves_other_state_rolls_back_and_skips_disk_writes() {
    let dir=tempfile::tempdir().unwrap();let path=dir.path().join("workspace.db");let mut store=WorkspaceStore::open(&path).unwrap();
    let id=PanelId::new(1);let mut panel=Panel::new(id,"Search",RectDip::default());panel.set_search(true);
    store.save_workspace(&Workspace::from_panels(vec![panel]).unwrap()).unwrap();
    let rect=RectDip::new(10.0,20.0,400.0,200.0);let entries=[(id,rect)];
    store.save_panel_geometry(&entries,Some(("single",&entries))).unwrap();
    let count=store.change_count();let bytes=std::fs::read(&path).unwrap();let config=std::fs::read(dir.path().join("config.toml")).unwrap();
    for _ in 0..20 {store.save_panel_geometry(&entries,Some(("single",&entries))).unwrap();}
    assert_eq!(store.change_count(),count);assert_eq!(std::fs::read(&path).unwrap(),bytes);assert_eq!(std::fs::read(dir.path().join("config.toml")).unwrap(),config);
    let bad=[(id,RectDip::new(99.0,99.0,500.0,300.0)),(PanelId::new(999),rect)];
    assert!(store.save_panel_geometry(&bad,None).is_err());assert_eq!(store.change_count(),count);
    let loaded=store.load_workspace().unwrap();assert_eq!(loaded.panel(id).unwrap().rect(),rect);assert!(loaded.panel(id).unwrap().is_search());assert_eq!(loaded.panel(id).unwrap().title(),"Search");
}
#[test]
fn folder_view_survives_backup_restore() {
    let dir=tempfile::tempdir().unwrap();let backup=dir.path().join("backup.db");let mut store=WorkspaceStore::open_in_memory().unwrap();
    let mut panel=Panel::new(PanelId::new(1),"folder",RectDip::default());panel.set_folder(Some("C:/test".into()));
    store.save_workspace(&Workspace::from_panels(vec![panel]).unwrap()).unwrap();
    store.save_preference("panel_folder_visible_columns:1","3").unwrap();store.export_backup(&backup).unwrap();
    store.save_preference("panel_folder_visible_columns:1","15").unwrap();store.restore_backup(&backup).unwrap();
    assert_eq!(store.preference("panel_folder_visible_columns:1").unwrap().as_deref(),Some("3"));
}

#[test]
fn old_folder_backup_infers_view_and_columns_once_and_preserves_local_sort_and_widths() {
    use crate::{FolderDefaults, FolderPreferences};
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("workspace.db");
    let backup = dir.path().join("folders.db");
    let mut store = WorkspaceStore::open(&db).unwrap();
    let [one, two] = [1, 2].map(PanelId::new);
    let mut workspace = store.load_workspace().unwrap();
    for id in [one, two] {
        let mut panel = Panel::new(id, "Folder", RectDip::default());
        panel.set_folder(Some(dir.path().to_path_buf()));
        panel.set_list_view(id == one);
        workspace.add_panel(panel).unwrap();
    }
    let local = FolderPreferences {
        sort_column: 2, descending: true, column_widths: Some([0.4, 0.2, 0.2, 0.2]),
        visible_columns: 3, inherit_columns: false,
    };
    FolderDefaults { list: true, columns: 3 }.save(&store).unwrap();
    store.save_workspace_with_folder_preferences(&workspace, None, &[
        (one, local.clone()), (two, FolderPreferences { visible_columns: 5, ..local.clone() }),
    ]).unwrap();
    store.export_backup(&backup).unwrap();
    // Old releases wrote effective values but did not mark the overrides.
    Connection::open(&backup).unwrap().execute(
        "DELETE FROM metadata WHERE key LIKE 'panel_view_inheritance:%'", [],
    ).unwrap();
    FolderDefaults { list: false, columns: 5 }.save(&store).unwrap();
    store.restore_backup(&backup).unwrap();
    let loaded = store.load_workspace().unwrap();
    assert!(loaded.panel(one).unwrap().view_inheritance().mode);
    assert!(!loaded.panel(two).unwrap().view_inheritance().mode);
    assert!(store.folder_preferences(one).unwrap().inherit_columns);
    assert!(!store.folder_preferences(two).unwrap().inherit_columns);
    FolderDefaults { list: false, columns: 5 }.save(&store).unwrap();
    let mut loaded = store.load_workspace().unwrap();
    assert!(loaded.panels().iter().all(|panel| !panel.list_view()));
    assert_eq!(store.folder_preferences(one).unwrap(),
        FolderPreferences { inherit_columns: true, visible_columns: 5, ..local.clone() });
    loaded.panel_mut(two).unwrap().set_list_view(false);
    store.save_workspace(&loaded).unwrap();
    let backup = dir.path().join("folders-with-overrides.db");
    store.export_backup(&backup).unwrap();
    store.restore_backup(&backup).unwrap();
    drop(store);
    let store = WorkspaceStore::open(&db).unwrap();
    FolderDefaults { list: true, columns: 9 }.save(&store).unwrap();
    let loaded = store.load_workspace().unwrap();
    assert!(loaded.panel(one).unwrap().list_view());
    assert!(!loaded.panel(two).unwrap().list_view());
    assert_eq!(store.folder_preferences(one).unwrap(),
        FolderPreferences { inherit_columns: true, visible_columns: 9, ..local.clone() });
    assert_eq!(store.folder_preferences(two).unwrap(),
        FolderPreferences { visible_columns: 5, ..local });
}

#[test]
fn workspace_and_folder_preferences_commit_together_and_rollback_invalid_batches() {
    let mut store=WorkspaceStore::open_in_memory().unwrap();
    let mut workspace=Workspace::new();
    let mut panel=Panel::new(PanelId::new(1),"mapped",RectDip::default());
    panel.set_folder(Some(std::env::temp_dir()));
    workspace.add_panel(panel).unwrap();
    let valid=crate::FolderPreferences{sort_column:2,descending:true,column_widths:Some([0.4,0.2,0.2,0.2]),visible_columns:3,inherit_columns:false};
    let invalid=crate::FolderPreferences{visible_columns:2,..valid.clone()};
    assert!(store.save_workspace_with_preferences(
        &workspace, None, &[(PanelId::new(1), invalid)], &[("desktop_panel_layout", "free")],
    ).is_err());
    assert!(store.preference("desktop_panel_layout").unwrap().is_none());
    assert!(store.load_workspace().unwrap().panels().is_empty());
    store.save_workspace_with_folder_preferences(&workspace,None,&[(PanelId::new(1),valid.clone())]).unwrap();
    assert_eq!(store.folder_preferences(PanelId::new(1)).unwrap(),valid);
    let count=store.change_count();
    store.save_workspace_with_folder_preferences(&workspace,None,&[(PanelId::new(1),valid)]).unwrap();
    assert_eq!(store.change_count(),count);
}

#[test]
fn measured_small_panel_bounds_survive_database_roundtrip() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let mut workspace = Workspace::new();
    let id = PanelId::new(1);
    let mut panel = Panel::new(id, "Single icon", RectDip::default());
    let measured = RectDip::from_bounds(-100.0, 40.0, 112.0, 135.0);
    panel.set_rect(measured);
    workspace.add_panel(panel).unwrap();
    store.save_workspace(&workspace).unwrap();
    assert_eq!(store.load_workspace().unwrap().panel(id).unwrap().rect(), measured);
    let count = store.change_count();
    store.save_workspace(&store.load_workspace().unwrap()).unwrap();
    assert_eq!(store.change_count(), count);
}

#[test]
fn failed_workspace_load_rolls_back_inheritance_and_folder_column_migration() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let id = PanelId::new(1);
    let mut panel = Panel::new(id, "Files", RectDip::default());
    panel.set_folder(Some("C:/Files".into()));
    store.save_workspace(&Workspace::from_panels(vec![panel]).unwrap()).unwrap();
    store.save_preference("panel_folder_visible_columns:1", "15").unwrap();
    store.connection.execute_batch(
        "DELETE FROM metadata WHERE key IN ('panel_view_inheritance:1','panel_icon_display:1');
         INSERT INTO metadata VALUES ('pane_tabs_v1','invalid');"
    ).unwrap();
    let check_rollback = || {
        assert!(store.load_workspace().is_err());
        assert_eq!(store.preference("panel_view_inheritance:1").unwrap(), None);
        assert_eq!(store.preference("panel_icon_display:1").unwrap(), None);
        assert_eq!(store.preference("panel_folder_visible_columns:1").unwrap().as_deref(), Some("15"));
    };
    check_rollback();

    store.save_preference("pane_tabs_v1", "").unwrap();
    // Fail the final migration after the view and column updates have run.
    store.save_preference("panel_options:1", r#"{"border":false}"#).unwrap();
    store.connection.execute_batch(
        "CREATE TRIGGER fail_options BEFORE UPDATE ON metadata
         WHEN OLD.key='panel_options:1' BEGIN SELECT RAISE(ABORT,'injected failure'); END;"
    ).unwrap();
    check_rollback();
    store.connection.execute_batch("DROP TRIGGER fail_options;").unwrap();
    store.load_workspace().unwrap();
    assert!(store.preference("panel_view_inheritance:1").unwrap().is_some());
    assert_eq!(store.preference("panel_folder_visible_columns:1").unwrap(), None);
    let changes = store.raw_change_count();
    store.load_workspace().unwrap();
    assert_eq!(store.raw_change_count(), changes);
}

#[test]
fn released_schemas_preserve_workspace_and_upgrade_once() {
    for schema in [include_str!("fixtures/v0.8.1.sql"), include_str!("fixtures/v0.19.1.sql"), include_str!("fixtures/v0.20.4.sql")] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("workspace.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(schema).unwrap();
        db.execute_batch("INSERT INTO panels(id,title,x,y,width,height,collapsed,locked,backdrop_kind,kind)
            VALUES(1,'Files',10,20,400,300,0,0,'mica','folder');
            INSERT INTO panel_folder_settings(panel_id,path,sort_column) VALUES(1,'C:/Files',2);
            INSERT INTO metadata VALUES('keep','original');").unwrap();
        drop(db);
        let store = WorkspaceStore::open_database(&path).unwrap();
        let workspace = store.load_workspace().unwrap();
        assert_eq!(workspace.panels().len(), 1);
        assert_eq!(workspace.panels()[0].title(), "Files");
        assert_eq!(workspace.panels()[0].folder(), Some(std::path::Path::new("C:/Files")));
        assert_eq!(store.preference("keep").unwrap().as_deref(), Some("original"));
        assert_eq!(store.preference("panel_folder_sort:1").unwrap().as_deref(), Some("2:asc"));
        let version: i32 = store.connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, super::schema::VERSION);
        drop(store);
        let bytes = std::fs::read(&path).unwrap();
        let reopened = WorkspaceStore::open_database(&path).unwrap();
        assert_eq!(reopened.load_workspace().unwrap(), workspace);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn newer_schema_is_rejected_before_writing() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("workspace.db");
    {
        let store = WorkspaceStore::open_database(&path).unwrap();
        store.connection.pragma_update(None, "user_version", super::schema::VERSION + 1).unwrap();
    }
    let before = std::fs::read(&path).unwrap();
    assert!(matches!(
        WorkspaceStore::open(&path),
        Err(crate::StoreError::InvalidData(_)),
    ));
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(!path.with_file_name("config.toml").exists());
}

#[test]
fn panel_display_choices_survive_reopen_and_backup_without_reactivating_legacy_fields() {
    use luciddesk_core::{Panel, PanelDisplayOverrides, PanelId, RectDip, TextShadowStyle};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.db");
    let id = PanelId::new(1);
    let mut store = WorkspaceStore::open(&path).unwrap();
    let mut workspace = Workspace::new();
    let mut panel = Panel::new(id, "Files", RectDip::default());
    panel.set_folder(Some(dir.path().to_owned()));
    panel.set_header_divider(Some(false));
    workspace.add_panel(panel).unwrap();
    store.save_workspace(&workspace).unwrap();
    store.save_preference("panel_options:1", r#"{"v":2,"text_shadow_style":"soft","border":false}"#).unwrap();
    let mut workspace = store.load_workspace().unwrap();
    let panel = workspace.panel(id).unwrap();
    assert_eq!(panel.header_divider(), Some(false));
    assert_eq!(panel.display_overrides(), PanelDisplayOverrides::default());
    assert_eq!(workspace.panel_options(id).text_shadow_style, TextShadowStyle::Windows);

    let display = PanelDisplayOverrides {
        shortcut_arrows: Some(true), title_bold: Some(false), header_divider: Some(true),
        folder_title_icon_color: Some(false), open_subfolders_in_explorer: Some(true),
        text_shadow_style: Some(TextShadowStyle::Soft),
    };
    let mut options = panel.pane_options().unwrap();
    options.display = display;
    workspace.panel_mut(id).unwrap().set_pane_options(Some(options));
    store.save_workspace(&workspace).unwrap();
    drop(store);

    let mut store = WorkspaceStore::open(&path).unwrap();
    let backup = store.capture_backup().unwrap().finish().unwrap();
    for loaded in [store.load_workspace().unwrap(), backup.load_workspace().unwrap()] {
        assert_eq!(loaded.panel(id).unwrap().display_overrides(), display);
        assert_eq!(loaded.panel_options(id).text_shadow_style, TextShadowStyle::Soft);
        assert!(!loaded.panel_options(id).border);
    }
    options.display = PanelDisplayOverrides::default();
    workspace.panel_mut(id).unwrap().set_pane_options(Some(options));
    store.save_workspace(&workspace).unwrap();
    let raw = store.preference("panel_options:1").unwrap().unwrap();
    assert!(!raw.contains("display"));
    let loaded = store.load_workspace().unwrap();
    assert_eq!(loaded.panel_options(id).text_shadow_style, TextShadowStyle::Windows);
    assert!(!loaded.panel_options(id).border);
}

#[test]
fn sparse_panel_options_round_trip_and_legacy_snapshots_inherit_matching_globals() {
    use luciddesk_core::{PaneOptions, PaneOptionsOverride, Panel, PanelId, RectDip, TextShadow};
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let mut workspace = Workspace::new();
    let mut p1 = Panel::new(PanelId::new(1), "Games", RectDip::default());
    p1.set_pane_options(Some(PaneOptionsOverride {
        grid_scale: Some(125.0),
        text_protection: Some(false),
        ..Default::default()
    }));
    let p2 = Panel::new(PanelId::new(2), "Legacy", RectDip::default());
    workspace.add_panel(p1).unwrap();
    workspace.add_panel(p2).unwrap();
    workspace.set_pane_options(PaneOptions {
        text_protection: true,
        text_shadow: TextShadow::On,
        ..PaneOptions::DEFAULT
    });
    store.save_workspace(&workspace).unwrap();

    // Only grid_scale differs from the saved workspace settings.
    store
        .save_preference(
            "panel_options:2",
            r#"{"corner_radius":6.0,"grid_scale":140.0,"border":true,"snap":true,"text":"Auto","text_protection":true,"text_shadow":"on"}"#,
        )
        .unwrap();

    let loaded = store.load_workspace().unwrap();
    // v2 explicit false override on panel 1 stays false even though global is true.
    assert!(!loaded.panel_options(PanelId::new(1)).text_protection);
    assert_eq!(loaded.panel_options(PanelId::new(1)).grid_scale, 125.0);
    assert_eq!(loaded.panel_options(PanelId::new(1)).text_shadow, TextShadow::On);

    // Legacy snapshot on panel 2 keeps its custom grid_scale (140) and inherits global text_protection & text_shadow.
    assert_eq!(
        loaded.panel(PanelId::new(2)).unwrap().pane_options(),
        Some(PaneOptionsOverride {
            grid_scale: Some(140.0),
            ..Default::default()
        })
    );
    assert!(loaded.panel_options(PanelId::new(2)).text_protection);
    assert_eq!(loaded.panel_options(PanelId::new(2)).grid_scale, 140.0);
    assert_eq!(loaded.panel_options(PanelId::new(2)).text_shadow, TextShadow::On);

    // A global-only save must not reclassify the original snapshot on next load.
    store.save_pane_options(PaneOptions::DEFAULT).unwrap();
    let again = store.load_workspace().unwrap();
    assert_eq!(again.panel_options(PanelId::new(2)).text_shadow, TextShadow::Auto);
    assert_eq!(again.panel_options(PanelId::new(2)).grid_scale, 140.0);
    assert_eq!(again.panel(PanelId::new(1)).unwrap().pane_options().unwrap().text_protection, Some(false));
}

#[test]
fn partial_panel_text_choices_keep_their_adaptive_mode_across_global_edits() {
    use luciddesk_core::{AdaptiveText, PaneOptions, Panel, PanelId, PanelText, RectDip};
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let [one, two] = [1, 2].map(PanelId::new);
    let mut workspace = Workspace::new();
    for id in [one, two] {
        workspace.add_panel(Panel::new(id, "Text", RectDip::default())).unwrap();
    }
    workspace.set_pane_options(PaneOptions {
        text: PanelText::Dark, adaptive_text: AdaptiveText::Local, ..PaneOptions::DEFAULT
    });
    store.save_workspace(&workspace).unwrap();
    store.save_preference("panel_options:1", r#"{"v":2,"text":"Auto","snap":false}"#).unwrap();
    let partial = luciddesk_core::PaneOptionsOverride {
        adaptive_text: Some(AdaptiveText::Panel), ..Default::default()
    };
    store.save_preference("panel_options:2", &super::encode_panel_options(partial).unwrap()).unwrap();
    let mut loaded = store.load_workspace().unwrap();
    let before = store.connection.total_changes();
    assert_eq!(store.load_workspace().unwrap(), loaded);
    assert_eq!(store.connection.total_changes(), before);
    loaded.set_pane_options(PaneOptions {
        text: PanelText::Light, adaptive_text: AdaptiveText::Off, ..PaneOptions::DEFAULT
    });
    store.save_workspace(&loaded).unwrap();
    let reloaded = store.load_workspace().unwrap();
    for (id, mode) in [(one, AdaptiveText::Local), (two, AdaptiveText::Panel)] {
        let resolved = reloaded.panel_options(id);
        assert_eq!((resolved.text, resolved.adaptive_text), (PanelText::Auto, mode));
        assert!(resolved.snap);
    }
    assert_eq!(reloaded.panel(one).unwrap().pane_options().unwrap().snap, Some(false));
}

#[test]
fn legacy_panel_keeps_factory_values_that_differ_from_workspace() {
    use luciddesk_core::{PaneOptions, Panel, PanelId, RectDip, TextShadow};
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let mut workspace = Workspace::new();
    let id = PanelId::new(1);
    let inherited = PanelId::new(2);
    for panel in [id, inherited] {
        workspace.add_panel(Panel::new(panel, "Legacy", RectDip::default())).unwrap();
    }
    let global = PaneOptions {
        border: false,
        grid_scale: 150.0,
        text_protection: true,
        text_shadow: TextShadow::On,
        ..PaneOptions::DEFAULT
    };
    workspace.set_pane_options(global);
    store.save_workspace(&workspace).unwrap();
    store.save_preference("panel_options:1",
        r#"{"corner_radius":6.0,"grid_scale":100.0,"border":true,"snap":true,"text":"Auto","text_protection":false,"text_shadow":"auto"}"#,
    ).unwrap();
    store.save_preference("panel_options:2", &serde_json::to_string(&global).unwrap()).unwrap();

    let loaded = store.load_workspace().unwrap();
    assert_eq!(loaded.panel_options(id), PaneOptions::DEFAULT);
    assert_eq!(loaded.panel(inherited).unwrap().pane_options(), None);
    assert!(store.preference("panel_options:2").unwrap().is_none());
    let saved: serde_json::Value = serde_json::from_str(&store.preference("panel_options:1").unwrap().unwrap()).unwrap();
    assert_eq!(saved, serde_json::json!({
        "v": 2, "border": true, "grid_scale": 100.0, "text_protection": false, "text_shadow": "auto"
    }));
    assert_eq!(store.load_workspace().unwrap().panel_options(id), PaneOptions::DEFAULT);
}

#[test]
fn free_icon_layers_follow_the_item_and_clear_on_release_grid_or_removal() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("layers.db");
    let id = PanelId::new(1);
    let mut p = Panel::new(id, "Free", RectDip::default());
    p.inherit_arrangement(true, true);
    let mut w = Workspace::from_panels(vec![p]).unwrap();
    w.reconcile_desktop_items(["a", "b", "c"].map(|name| {
        let mut it = DesktopItem::new(ShellIdentity::Namespace { parsing_name: name.into() }, name);
        it.set_placement(DesktopPlacement::Pane { pane_id: id, position: GridPosition::new(0, 0) });
        it.set_pane_position(Some(luciddesk_core::PointDip::new(5.5, 20.0)));
        it.set_pane_layer(42);
        it
    }));
    WorkspaceStore::open(&path).unwrap().save_workspace(&w).unwrap();
    let mut store = WorkspaceStore::open(&path).unwrap();
    let mut loaded = store.load_workspace().unwrap();
    assert!(loaded.panel(id).unwrap().free_layout());
    assert_eq!(loaded.desktop_items(), w.desktop_items());
    let revision = store.change_count();
    store.save_workspace(&loaded).unwrap();
    assert_eq!(store.change_count(), revision);
    store.save_desktop_items(&loaded.desktop_items()[..1]).unwrap();
    assert_eq!(store.change_count(), revision);
    loaded.desktop_items_mut()[0].set_pane_layer(43);
    store.save_desktop_items(&loaded.desktop_items()[..1]).unwrap();
    assert_eq!(store.load_workspace().unwrap().desktop_items(), loaded.desktop_items());
    loaded.desktop_items_mut()[0].set_placement(DesktopPlacement::default());
    store.save_desktop_items(&loaded.desktop_items()[..1]).unwrap();
    assert_eq!(store.load_workspace().unwrap(), loaded);
    loaded.desktop_items_mut()[1].set_pane_position(None);
    loaded.reconcile_desktop_items(loaded.desktop_items()[..2].to_vec());
    store.save_workspace(&loaded).unwrap();
    assert_eq!(store.load_workspace().unwrap(), loaded);
    assert_eq!(store.connection.query_row(
        "SELECT count(*) FROM metadata WHERE key GLOB 'pane_layer:*'", [], |row| row.get::<_, u32>(0),
    ).unwrap(), 0);
}
