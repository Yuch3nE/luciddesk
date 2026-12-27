//! Build the Windows 11 toolbar and primary commands in display order.
//! Keep Shell offsets on their original handlers, even when labels coincide.
use super::{
    CommandBinding, CommandTable, MenuBitmap, MenuOffset, ModernMenuItem, ModernMenuOptions,
    ModernMenuSession, QuickAction, QuickActionKind, RawMenuItem, ShellIdentity,
    extensions::{
        CommandStore, ExplorerSource, initialized_share_command, query_command_store_command,
        query_live_explorer_command, try_bind_modern_share,
    },
    find_open_with_index, find_raw_by_verb, find_share_with_index,
    icons::{extract_item_icon, extract_uac_shield_icon},
    matches_verb, normalize_menu_label, populate_lazy_submenu,
    query::LOCATION_VERBS,
};
use std::collections::HashSet;
use windows::Win32::UI::Shell::{IContextMenu, IShellItemArray};

impl RawMenuItem {
    fn binding(&self) -> Option<CommandBinding> {
        if !self.enabled {
            return None;
        }
        Some(CommandBinding::ContextMenu {
            offset: self.offset?,
            verb: self.verb.clone(),
        })
    }

    fn row(
        &self,
        commands: &mut CommandTable,
        shortcut: &str,
        icon: Option<MenuBitmap>,
    ) -> Option<ModernMenuItem> {
        if self.label.is_empty() {
            return None;
        }
        let children: Vec<_> = self
            .children
            .iter()
            .filter_map(|child| child.row(commands, "", None))
            .collect();
        let binding = if children.is_empty() {
            self.binding()
        } else {
            None
        };
        let id = commands.add(binding);
        if children.is_empty() && self.offset.is_none() {
            return None;
        }
        Some(ModernMenuItem::Command {
            id,
            label: self.label.clone(),
            enabled: self.enabled,
            // Windows 11 uses the default verb to choose the first row, without bolding it.
            is_default: false,
            checked: self.checked,
            icon: self.bitmap.clone().or(icon),
            canonical_verb: self.verb.clone(),
            trailing: if self.shortcut.is_empty() {
                shortcut.to_owned()
            } else {
                self.shortcut.clone()
            },
            children,
        })
    }
}

pub(super) fn quick_actions(
    store: &mut CommandStore,
    selected: &[ShellIdentity],
    items: &IShellItemArray,
    raw: &[RawMenuItem],
    options: ModernMenuOptions<'_>,
    commands: &mut CommandTable,
) -> Vec<QuickAction> {
    use QuickActionKind::{Copy, Cut, Delete, Rename, Share};

    let mut actions = Vec::with_capacity(5);
    for (kind, verbs, fallback) in [
        (Cut, &["cut"][..], options.cut_label),
        (Copy, &["copy"], options.copy_label),
        (Rename, &["rename"], options.rename_label),
        (
            Share,
            &["Windows.ModernShare", "ModernShare", "share"],
            options.share_label,
        ),
        (Delete, &["delete"], options.delete_label),
    ] {
        let item = find_raw_by_verb(raw, verbs);
        let mut binding = if kind == Rename {
            (options.allow_rename && selected.len() == 1 && item.is_some_and(|row| row.enabled))
                .then_some(CommandBinding::Rename)
        } else {
            item.and_then(RawMenuItem::binding)
        };
        let label = if kind == Share && binding.is_none() {
            try_bind_modern_share(store, items).and_then(|(command, title, enabled)| {
                binding = enabled.then_some(CommandBinding::ExplorerCommand(command));
                title
            })
        } else {
            item.map(|row| row.label.clone())
        }
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| fallback.to_owned());
        actions.push(QuickAction {
            kind,
            enabled: binding.is_some(),
            id: commands.add(binding),
            label,
        });
    }
    actions
}

/// Duplicate labels are suppressed across root groups. Offset deduplication
/// applies only to the primary Shell rows and includes the assigning handler.
pub(super) struct PrimaryMenu<'a> {
    context: &'a IContextMenu,
    commands: &'a mut CommandTable,
    labels: &'a mut HashSet<String>,
    offsets: HashSet<MenuOffset>,
    rows: Vec<ModernMenuItem>,
}

impl<'a> PrimaryMenu<'a> {
    pub(super) fn new(
        context: &'a IContextMenu,
        commands: &'a mut CommandTable,
        labels: &'a mut HashSet<String>,
    ) -> Self {
        Self {
            context,
            commands,
            labels,
            offsets: HashSet::new(),
            rows: Vec::new(),
        }
    }

    fn push(&mut self, raw: &RawMenuItem, shortcut: &str, icon: Option<MenuBitmap>) -> bool {
        if raw.offset.is_some_and(|off| self.offsets.contains(&off)) {
            return false;
        }
        let label = normalize_menu_label(&raw.label);
        if label.is_empty() || self.labels.contains(&label) {
            return false;
        }
        let Some(row) = raw.row(self.commands, shortcut, icon) else {
            return false;
        };
        self.labels.insert(label);
        if let Some(offset) = raw.offset {
            self.offsets.insert(offset);
        }
        self.rows.push(row);
        true
    }

    fn verb(&mut self, raw: &[RawMenuItem], verbs: &[&str], shortcut: &str) -> bool {
        find_raw_by_verb(raw, verbs).is_some_and(|row| self.push(row, shortcut, None))
    }

    fn submenu(&mut self, row: &mut RawMenuItem) -> bool {
        if !row.submenu.0.is_null() {
            populate_lazy_submenu(self.context, row);
            if row.children.is_empty() && row.offset.is_none() {
                return false;
            }
        }
        self.push(row, "", None)
    }

    // Use only Shell-approved rows with an explicit ExplorerCommandHandler.
    // Keep their original positions for lazy cascades and offsets for invocation.
    pub(super) fn named_extensions(
        mut self,
        raw: &mut [RawMenuItem],
        verbs: &super::ExplorerVerbs,
        packaged_classes: &HashSet<windows::core::GUID>,
    ) -> Vec<ModernMenuItem> {
        for row in raw {
            if !matches!(row.offset, Some(MenuOffset::Selection(_))) {
                continue;
            }
            let Some(id) = row.verb.as_deref().and_then(|name| verbs.handler(name)) else {
                continue;
            };
            if packaged_classes.contains(&id) {
                continue;
            }
            self.submenu(row);
        }
        self.rows
    }

    fn store_verb(
        &mut self,
        store: &mut CommandStore,
        name: &'static str,
        items: &IShellItemArray,
    ) -> bool {
        if let Some(row) =
            query_command_store_command(store, name, items, self.commands, self.labels)
        {
            self.rows.push(row);
            true
        } else {
            false
        }
    }

    fn builtin(&mut self, binding: CommandBinding, label: &str, verb: &str, shortcut: &str) {
        let key = normalize_menu_label(label);
        if key.is_empty() || !self.labels.insert(key) {
            return;
        }
        self.rows.push(ModernMenuItem::Command {
            id: self.commands.add(Some(binding)),
            label: label.to_owned(),
            enabled: true,
            is_default: false,
            checked: false,
            icon: None,
            canonical_verb: Some(verb.to_owned()),
            trailing: shortcut.to_owned(),
            children: Vec::new(),
        });
    }

    fn share(
        &mut self,
        session: &mut ModernMenuSession,
        items: &IShellItemArray,
        raw: &mut [RawMenuItem],
    ) {
        // Use the app share targets when available. Older handlers expose a
        // lazy permissions submenu instead.
        let flyout = initialized_share_command(&mut session.store, "Windows.ModernShareFlyout")
            .and_then(|command| {
                query_live_explorer_command(
                    command,
                    ExplorerSource::Share(session.pending_share.as_ref()),
                    items,
                    self.commands,
                    self.labels,
                    0,
                )
            });
        if let Some(row) = flyout {
            self.rows.push(row);
        } else if let Some(index) = find_share_with_index(raw)
            && self.submenu(&mut raw[index])
            && let Some(ModernMenuItem::Command { canonical_verb, .. }) = self.rows.last_mut()
            && canonical_verb.is_none()
        {
            *canonical_verb = Some("Windows.Share".to_owned());
        }
    }

    fn location(
        &mut self,
        raw: &[RawMenuItem],
        selected: &[ShellIdentity],
        options: ModernMenuOptions<'_>,
    ) {
        let label = options.open_location_label;
        let key = normalize_menu_label(label);
        if raw
            .iter()
            .find(|row| {
                matches_verb(row, LOCATION_VERBS)
                    || (!key.is_empty() && normalize_menu_label(&row.label) == key)
            })
            .is_some_and(|row| self.push(row, "", None))
        {
            return;
        }
        // The target of a shortcut can differ from the shortcut's own folder.
        if options.include_open_location
            && let [single] = selected
            && let Some(path) = single.file_system_path()
            && path.parent().is_some()
            && !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        {
            self.builtin(CommandBinding::OpenLocation, label, "openlocation", "");
        }
    }

    pub(super) fn build(
        mut self,
        session: &mut ModernMenuSession,
        selected: &[ShellIdentity],
        items: &IShellItemArray,
        raw: &mut [RawMenuItem],
        options: ModernMenuOptions<'_>,
    ) -> Vec<ModernMenuItem> {
        if let Some(row) = raw
            .iter()
            .find(|r| r.is_default && !r.label.is_empty() && r.offset.is_some())
            .or_else(|| {
                raw.iter()
                    .find(|r| r.offset.is_some() && matches_verb(r, &["open", "explore"]))
            })
        {
            let icon = if row.bitmap.is_none() {
                selected.first().and_then(extract_item_icon)
            } else {
                None
            };
            self.push(row, "Enter", icon);
        }
        self.store_verb(&mut session.store, "Windows.SendToMyPhone", items);
        self.share(session, items, raw);
        if let Some(row) = find_raw_by_verb(raw, &["runas"]) {
            let icon = if row.bitmap.is_none() {
                extract_uac_shield_icon()
            } else {
                None
            };
            self.push(row, "", icon);
        }
        if let Some(index) = find_open_with_index(raw) {
            self.submenu(&mut raw[index]);
        }
        self.location(raw, selected, options);
        self.verb(raw, &["opennewwindow"], "");
        self.verb(raw, &["pintostartscreen", "unpinfromstartscreen"], "");

        // Preserve the Shell's offset and state when the selection query
        // supplied the verb. Only ask CommandStore for missing commands.
        if !self.verb(raw, HOME_VERBS, "") {
            self.store_verb(&mut session.store, "Windows.PinToHomeFile", items);
        }
        for verb in [
            "edit",
            "print",
            "empty",
            "manage",
            "mount",
            "eject",
            "Windows.Play",
        ] {
            self.verb(raw, &[verb], "");
        }
        self.verb(raw, &["extract", "Windows.CompressedFolder.ExtractAll"], "");
        if !self.store_verb(&mut session.store, "Windows.CompressTo", items)
            && let Some(row) = raw
                .iter_mut()
                .find(|row| matches_verb(row, COMPRESSION_VERBS))
        {
            self.submenu(row);
        }
        if !self.verb(raw, &["copyaspath", "Windows.CopyAsPath"], "Ctrl+Shift+C")
            && options.include_copy_as_path
            && selected
                .iter()
                .all(|item| item.file_system_path().is_some())
        {
            self.builtin(
                CommandBinding::CopyAsPath,
                options.copy_as_path_label,
                "copyaspath",
                "Ctrl+Shift+C",
            );
        }
        self.verb(raw, &["properties"], "Alt+Enter");
        self.rows
    }
}

const HOME_VERBS: &[&str] = &[
    "pintohome",
    "unpinfromhome",
    "pintohomefile",
    "unpinfromhomefile",
    "Windows.PinToHomeFile",
];
const COMPRESSION_VERBS: &[&str] = &[
    "Windows.CompressTo",
    "Windows.CompressedFolder.CompressTo",
    "compress",
];
