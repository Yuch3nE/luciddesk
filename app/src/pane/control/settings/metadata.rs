//! Typed workspace preferences. Conversion is pure; saving is one metadata transaction.
use super::*;
use luciddesk_api::FolderColumn;
use std::sync::LazyLock;
use SettingValue::{Boolean, Number, Text};

const MENU_MODE: &str = "interface.menu_appearance";
const LEGACY_FOLLOW: &str = "interface.menu_follows_strength";
static FLAGS: LazyLock<[(&str, &str, bool); 8]> = LazyLock::new(|| [
    ("interface.title_emoji_color", "pane_title_emoji_color", true),
    ("interface.shortcut_arrows", "pane_shortcut_arrows", false),
    ("interface.compact_menu", "pane_compact_menu", interface_flags::compact_menu_default()),
    ("panel_defaults.icon_only", "pane_icon_only", false),
    ("interface.header_divider", "pane_header_divider", true),
    ("interface.tab_left_aligned", "pane_tab_left_aligned", false),
    ("interface.tab_underline_accent", "pane_tab_underline_accent", false),
    ("interface.panel_shadow", "pane_shadow", false),
]);
const FOLDER_COLUMN_FLAGS: [(FolderColumn, &str); 3] = [
    (FolderColumn::Type, "folder_defaults.show_type"),
    (FolderColumn::Modified, "folder_defaults.show_modified"),
    (FolderColumn::Size, "folder_defaults.show_size"),
];
pub(super) fn contains(key: &str) -> bool {
    FLAGS.iter().any(|(name, _, _)| *name == key)
        || FOLDER_COLUMN_FLAGS.iter().any(|&(_, name)| name == key)
        || matches!(
            key,
            MENU_MODE | LEGACY_FOLLOW | "interface.system_corners"
                | "interface.tab_style"
                | "panel_defaults.icon_size"
                | "interface.snap_gap"
                | "font.family"
                | "folder_defaults.list_view"
                | "folder_defaults.entry_mode"
                | "backup.enabled"
                | "backup.interval_minutes"
                | "backup.keep"
        )
}
pub(super) fn menu_name(immersive: bool) -> &'static str {
    if immersive { "immersive" } else { "standard" }
}

fn set_menu(values: &mut BTreeMap<String, SettingValue>, immersive: bool) {
    values.insert(MENU_MODE.into(), Text(menu_name(immersive).into()));
    values.insert(LEGACY_FOLLOW.into(), Boolean(immersive));
}

pub(super) fn read(store: &WorkspaceStore) -> Result<BTreeMap<String, SettingValue>, String> {
    let mut values = BTreeMap::new();
    set_menu(&mut values, interface_flags::read_immersive_menu(store)?);
    values.insert("panel_defaults.icon_size".into(), Text(interface_flags::read_icon_size(store)?.name().into()));
    values.insert("interface.system_corners".into(), Text(interface_flags::read_system_corners(store)?.name().into()));
    values.insert("interface.tab_style".into(), Text(interface_flags::read_tab_style(store)?.name().into()));
    values.insert("interface.snap_gap".into(), Number(snap::read_gap(store)? as f64));
    for &(name, key, default) in FLAGS.iter() {
        values.insert(
            name.into(),
            Boolean(store.preference(key).map_err(|e| e.to_string())?.as_deref().map_or(default, |value| value != "false")),
        );
    }
    values.insert(
        "font.family".into(),
        Text(
            store
                .preference("ui_font_family")
                .map_err(|e| e.to_string())?
                .unwrap_or_default(),
        ),
    );
    let defaults = folder::Defaults::load(store).map_err(|e| e.to_string())?;
    values.insert("folder_defaults.list_view".into(), Boolean(defaults.list));
    for (column, key) in FOLDER_COLUMN_FLAGS {
        values.insert(key.into(), Boolean(defaults.columns & columns::bit(column) != 0));
    }
    values.insert(
        "folder_defaults.entry_mode".into(),
        Text(
            if folder::EntryMode::load(store)? == folder::EntryMode::Explorer {
                "explorer"
            } else {
                "inline"
            }
            .into(),
        ),
    );
    let policy = recovery::Policy::load(store)?;
    values.insert("backup.enabled".into(), Boolean(policy.enabled));
    values.insert(
        "backup.interval_minutes".into(),
        Number(policy.minutes as f64),
    );
    values.insert("backup.keep".into(), Number(policy.keep as f64));
    Ok(values)
}
pub(super) fn patch(
    before: &BTreeMap<String, SettingValue>,
    updates: &BTreeMap<String, SettingValue>,
) -> Result<BTreeMap<String, SettingValue>, String> {
    let mut after = before.clone();
    for (key, value) in updates {
        let old = before.get(key).ok_or_else(|| {
            format!("unknown workspace setting or mixed persistence domains: {key}")
        })?;
        if std::mem::discriminant(old) != std::mem::discriminant(value) {
            return Err(format!("invalid setting type: {key}"));
        }
        let valid = match (key.as_str(), value) {
            (MENU_MODE, Text(name)) => matches!(name.as_str(), "standard" | "immersive" | "follow"),
            ("panel_defaults.icon_size", Text(name)) => interface_flags::IconSize::parse(name).is_some(),
            ("interface.system_corners", Text(name)) => interface_flags::SystemCorners::parse(name).is_some(),
            ("interface.tab_style", Text(name)) => PanelTabStyle::parse(name).is_some(),
            ("font.family", Text(name)) => {
                name.is_empty() || name == crate::i18n::default_font() || fonts::available(name)
            }
            ("folder_defaults.entry_mode", Text(mode)) => {
                matches!(mode.as_str(), "inline" | "explorer")
            }
            ("backup.interval_minutes", Number(n)) => [5.0, 15.0, 30.0, 60.0].contains(n),
            ("interface.snap_gap", Number(n)) => n.fract() == 0.0 && (0.0..=snap::MAX_GAP as f64).contains(n),
            ("backup.keep", Number(n)) => [10.0, 20.0, 50.0].contains(n),
            (_, Boolean(_)) => true,
            _ => false,
        };
        if !valid {
            return Err(format!("invalid setting value: {key}"));
        }
        after.insert(key.clone(), value.clone());
    }
    if let Some(Text(name)) = updates.get(MENU_MODE) {
        // Validate the original pair before migrating old follow/true snapshots.
        if let Some(Boolean(follow)) = updates.get(LEGACY_FOLLOW)
            && *follow != (name != "standard")
        {
            return Err("conflicting menu appearance settings".into());
        }
        set_menu(&mut after, name == "immersive");
    } else if updates.contains_key(LEGACY_FOLLOW) {
        // Neither value of the former switch opted into immersive menus.
        set_menu(&mut after, false);
    }
    Ok(after)
}
fn encode(values: &BTreeMap<String, SettingValue>) -> BTreeMap<String, String> {
    let flag = |key: &str| values[key] == Boolean(true);
    let text = |key: &str| match &values[key] {
        Text(v) => v.clone(),
        _ => unreachable!(),
    };
    let number = |key: &str| match values[key] {
        Number(v) => v as u64,
        _ => unreachable!(),
    };
    let mut result = BTreeMap::new();
    result.insert(
        interface_flags::MENU_APPEARANCE_KEY.into(),
        interface_flags::stored_menu_appearance(text(MENU_MODE) == "immersive").into(),
    );
    result.insert("pane_icon_size".into(), text("panel_defaults.icon_size"));
    result.insert("pane_system_corners".into(), text("interface.system_corners"));
    result.insert("pane_tab_style".into(), text("interface.tab_style"));
    result.insert("pane_snap_gap".into(), number("interface.snap_gap").to_string());
    for &(name, key, _) in FLAGS.iter() {
        result.insert(key.into(), flag(name).to_string());
    }
    result.insert("ui_font_family".into(), text("font.family"));
    result.insert(
        "folder_entry_mode".into(),
        text("folder_defaults.entry_mode"),
    );
    let defaults = folder::Defaults {
        list: flag("folder_defaults.list_view"),
        columns: FOLDER_COLUMN_FLAGS.into_iter()
            .filter(|&(_, key)| flag(key))
            .fold(columns::bit(FolderColumn::Name), |visible, (column, _)| visible | columns::bit(column)),
    };
    result.insert(folder::Defaults::KEY.into(), defaults.encode());
    let policy = recovery::Policy {
        enabled: flag("backup.enabled"),
        minutes: number("backup.interval_minutes"),
        keep: number("backup.keep") as usize,
    };
    result.insert(recovery::Policy::KEY.into(), policy.encode());
    result
}
pub(super) fn encode_changes(
    before: &BTreeMap<String, SettingValue>,
    after: &BTreeMap<String, SettingValue>,
) -> Vec<(String, String)> {
    let old = encode(before);
    encode(after)
        .into_iter()
        .filter(|(key, value)| old.get(key) != Some(value))
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_menu_uses_the_platform_default_until_overridden() {
        let store = WorkspaceStore::open_in_memory().unwrap();
        let key = "interface.compact_menu";
        let default = !luciddesk_window::composition::windows_before_11();
        assert_eq!(read(&store).unwrap()[key], Boolean(default));
        for enabled in [!default, default] {
            super::super::save(&store, &BTreeMap::from([(key.into(), Boolean(enabled))])).unwrap();
            assert_eq!(read(&store).unwrap()[key], Boolean(enabled));
        }
    }

    #[test]
    fn tab_alignment_and_underline_are_independent_boolean_preferences() {
        let store = WorkspaceStore::open_in_memory().unwrap();
        for key in ["interface.tab_left_aligned", "interface.tab_underline_accent"] {
            assert_eq!(read(&store).unwrap()[key], Boolean(false));
            let updates = BTreeMap::from([(key.into(), Boolean(true))]);
            super::super::save(&store, &updates).unwrap();
            let invalid = BTreeMap::from([(key.into(), Text("true".into()))]);
            assert!(super::super::save(&store, &invalid).is_err());
            assert_eq!(read(&store).unwrap()[key], Boolean(true));
        }
        assert_eq!(read(&store).unwrap()["interface.tab_left_aligned"], Boolean(true));
    }
    #[test]
    fn menu_appearance_and_legacy_flag_share_one_preference() {
        let store = WorkspaceStore::open_in_memory().unwrap();
        let patch_mode = |mode: &str| BTreeMap::from([(MENU_MODE.into(), Text(mode.into()))]);
        assert_eq!(read(&store).unwrap()[MENU_MODE], Text("standard".into()));
        super::super::save(&store, &patch_mode("immersive")).unwrap();
        let before = read(&store).unwrap();
        assert_eq!(before[MENU_MODE], Text("immersive".into()));
        assert_eq!(before[LEGACY_FOLLOW], Boolean(true));
        assert!(patch(&before, &patch_mode("unknown")).is_err());
        let mut both = patch_mode("immersive");
        both.insert(LEGACY_FOLLOW.into(), Boolean(false));
        assert!(patch(&before, &both).is_err());
        both.insert(LEGACY_FOLLOW.into(), Boolean(true));
        assert_eq!(patch(&before, &both).unwrap(), before);
        both.insert(MENU_MODE.into(), Text("follow".into()));
        let migrated = patch(&before, &both).unwrap();
        assert_eq!(migrated[MENU_MODE], Text("standard".into()));
        assert_eq!(migrated[LEGACY_FOLLOW], Boolean(false));
        assert_eq!(patch(&before, &patch_mode("follow")).unwrap(), migrated);
        for follow in [true, false] {
            super::super::save(&store, &patch_mode("immersive")).unwrap();
            super::super::save(&store, &BTreeMap::from([(LEGACY_FOLLOW.into(), Boolean(follow))])).unwrap();
            assert_eq!(read(&store).unwrap(), migrated);
        }
    }

    #[test]
    fn menu_appearance_restored_from_backups_requires_explicit_opt_in() {
        let dir = tempfile::tempdir().unwrap();
        let mut source = WorkspaceStore::open_in_memory().unwrap();
        source.save_workspace(&luciddesk_core::Workspace::new()).unwrap();
        let mut target = WorkspaceStore::open_in_memory().unwrap();
        for (raw, expected) in [
            ("immersive", "immersive"),
            ("true", "standard"),
            ("follow", "standard"),
            ("false", "standard"),
        ] {
            let path = dir.path().join(format!("{raw}.db"));
            source.save_preference(interface_flags::MENU_APPEARANCE_KEY, raw).unwrap();
            source.export_backup(&path).unwrap();
            target.restore_backup_tracked(&path).unwrap();
            assert_eq!(read(&target).unwrap()[MENU_MODE], Text(expected.into()));
            assert_eq!(interface_flags::read_immersive_menu(&target).unwrap(), raw == "immersive");
        }
    }

    #[test]
    fn tab_style_metadata_accepts_tab_and_button_only() {
        let store = WorkspaceStore::open_in_memory().unwrap();
        assert_eq!(read(&store).unwrap()["interface.tab_style"], Text("tab".into()));
        let updates = BTreeMap::from([("interface.tab_style".into(), Text("button".into()))]);
        super::super::save(&store, &updates).unwrap();
        assert_eq!(read(&store).unwrap()["interface.tab_style"], Text("button".into()));
        let invalid = BTreeMap::from([("interface.tab_style".into(), Text("raised".into()))]);
        assert!(super::super::save(&store, &invalid).is_err());
        assert_eq!(read(&store).unwrap()["interface.tab_style"], Text("button".into()));
    }
    #[test]
    fn metadata_settings_are_typed_atomic_and_noop_aware() {
        let mut store = WorkspaceStore::open_in_memory().unwrap();
        let notifications = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let observed = notifications.clone();
        store.set_change_callback(move || {
            observed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        let before = read(&store).unwrap();
        assert_eq!(before["interface.tab_left_aligned"], Boolean(false));
        assert_eq!(before["interface.panel_shadow"], Boolean(false));
        assert_eq!(before["interface.shortcut_arrows"], Boolean(false));
        assert_eq!(before["interface.menu_follows_strength"], Boolean(false));
        assert_eq!(before["interface.system_corners"], Text("round".into()));
        assert_eq!(before["interface.snap_gap"], Number(5.0));
        assert_eq!(before["panel_defaults.icon_size"], Text("large".into()));
        let count = store.change_count();
        let updates = BTreeMap::from([
            ("interface.header_divider".into(), Boolean(false)),
            ("panel_defaults.icon_size".into(), Text("small".into())),
            ("interface.panel_shadow".into(), Boolean(true)),
            ("interface.shortcut_arrows".into(), Boolean(true)),
            (MENU_MODE.into(), Text("immersive".into())),
            ("interface.snap_gap".into(), Number(32.0)),
            ("interface.system_corners".into(), Text("square".into())),
            ("folder_defaults.show_type".into(), Boolean(false)),
            ("folder_defaults.entry_mode".into(), Text("explorer".into())),
            ("backup.interval_minutes".into(), Number(30.0)),
        ]);
        let (_, after) = super::super::preview(&store, &updates).unwrap();
        assert_eq!(after["interface.shortcut_arrows"], Boolean(true));
        assert_eq!(read(&store).unwrap(), before);
        assert_eq!(store.change_count(), count);
        super::super::save(&store, &updates).unwrap();
        assert_eq!(read(&store).unwrap(), after);
        assert_eq!(store.change_count(), count + updates.len() as u64);
        super::super::save(&store, &updates).unwrap();
        assert_eq!(store.change_count(), count + updates.len() as u64);
        for (key, value) in [
            ("interface.panel_shadow", Text("true".into())),
            ("interface.system_corners", Text("invalid".into())),
            ("panel_defaults.icon_size", Text("invalid".into())),
            ("panel_defaults.icon_size", Number(64.0)),
            ("interface.snap_gap", Number(-1.0)),
            ("interface.snap_gap", Number(65.0)),
            ("interface.snap_gap", Number(1.5)),
            ("backup.keep", Number(11.0)),
            ("backup.enabled", Text("true".into())),
            ("language", Text("en-US".into())),
            ("folder_defaults.entry_mode", Text("other".into())),
        ] {
            let mut invalid = updates.clone();
            invalid.insert(key.into(), value);
            assert!(super::super::save(&store, &invalid).is_err());
            assert_eq!(read(&store).unwrap(), after);
            assert_eq!(store.change_count(), count + updates.len() as u64);
        }
        assert_eq!(notifications.load(std::sync::atomic::Ordering::Relaxed), 1);
        let defaults = folder::Defaults::load(&store).unwrap();
        assert_eq!(defaults.columns, 13);
        assert_eq!(recovery::Policy::load(&store).unwrap().minutes, 30);
    }
}
