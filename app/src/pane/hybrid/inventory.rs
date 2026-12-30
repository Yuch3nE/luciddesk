//! Source membership is independent of the reduced Explorer view.
use crate::pane::diagnostics::{self, Operation};
use luciddesk_core::{ShellIdentity, ShellIdentityIndex};
use luciddesk_shell::{NativeDesktopRevision, ShellEntry};

pub(in crate::pane) struct Inventory {
    pub icon_size: i32,
    pub spacing: (i32, i32),
    pub dpi: u32,
    pub items: Vec<ShellEntry>,
}
// Stable file IDs deliberately survive rename. An in-flight audit of the old
// parsing name must nevertheless not overwrite a newly committed identity.
pub(super) fn revision_keys(managed: &[ShellIdentity]) -> Vec<String> {
    managed
        .iter()
        .map(|identity| {
            format!(
                "{}\0{}",
                identity.persistent_key(),
                identity.activation_name().to_string_lossy()
            )
        })
        .collect()
}

pub(super) fn managed_source(managed: &[ShellIdentity]) -> Result<Vec<ShellEntry>, String> {
    luciddesk_shell::enumerate_managed_desktop_source(managed)
        .inspect_err(|error| diagnostics::failure(Operation::EnumerateSource, error))
        .map_err(|_| crate::i18n::text("ui-desktop-read-failed").to_owned())
}

pub(super) fn capture(
    managed: &[ShellIdentity],
) -> Result<(Inventory, NativeDesktopRevision, Vec<ShellEntry>), String> {
    capture_with_revision(managed, None)
}

pub(in crate::pane) fn capture_for_view(
    managed: &[ShellIdentity],
    parent: isize,
) -> Result<Inventory, String> {
    capture_with_revision(managed, Some(parent)).map(|(inventory, _, _)| inventory)
}

fn capture_with_revision(
    managed: &[ShellIdentity],
    initial_view: Option<isize>,
) -> Result<(Inventory, NativeDesktopRevision, Vec<ShellEntry>), String> {
    let native = luciddesk_shell::native_desktop_snapshot()
        .inspect_err(|error| diagnostics::failure(Operation::NativeSnapshot, error))
        .map_err(crate::pane::desktop_ready::desktop_inventory_error)?;
    if !native.is_complete() || initial_view.is_some_and(|parent| native.revision.view_window() != parent) {
        let error = crate::i18n::text("ui-desktop-is-changing-group-refresh-deferred");
        diagnostics::failure(Operation::ValidateSnapshot, error);
        return Err(error.into());
    }
    let mut items: Vec<_> = native.items.into_iter().map(|(item, _, _)| item).collect();
    // Before the first filter most desktops still show every managed item.
    // Audits always need a source snapshot, including already hidden items.
    let source = if initial_view.is_some() && all_managed_visible(&items, managed) {
        Vec::new()
    } else {
        managed_source(managed)?
    };
    merge_managed(&mut items, &source);
    items.sort_by_cached_key(|item| item.identity.persistent_key());
    let mut seen = std::collections::HashSet::new();
    if !items
        .iter()
        .all(|item| seen.insert(item.identity.persistent_key()))
    {
        let error = crate::i18n::text("ui-duplicate-desktop-identities-group-refresh-deferred");
        diagnostics::failure(Operation::ValidateIdentities, error);
        return Err(error.into());
    }
    Ok((
        Inventory {
            icon_size: native.icon_size,
            spacing: native.spacing,
            dpi: native.dpi,
            items,
        },
        native.revision,
        source,
    ))
}

fn all_managed_visible(visible: &[ShellEntry], managed: &[ShellIdentity]) -> bool {
    if managed.is_empty() {
        return true;
    }
    // A rename or replacement can match by file ID or path alone. In either
    // case keep the full source check until the inventory has reconciled.
    let exact: std::collections::HashSet<_> = visible.iter().map(|item| &item.identity).collect();
    managed.iter().all(|id| exact.contains(id))
}

fn merge_managed(visible: &mut Vec<ShellEntry>, source: &[ShellEntry]) {
    if source.is_empty() {
        return;
    }
    let mut index: ShellIdentityIndex = visible.iter().map(|item| &item.identity).collect();
    for item in source {
        if index.position(&item.identity).is_none() {
            index.push(&item.identity);
            visible.push(item.clone());
        }
    }
}

pub(super) fn same(a: &Inventory, b: &Inventory) -> bool {
    a.icon_size == b.icon_size
        && a.spacing == b.spacing
        && a.dpi == b.dpi
        && a.items.len() == b.items.len()
        && a.items.iter().zip(&b.items).all(|(a, b)| {
            a.identity == b.identity
                && a.display_name == b.display_name
                && a.attributes.filesystem_directory == b.attributes.filesystem_directory
                && a.attributes.link == b.attributes.link
                && a.created == b.created
                && a.modified == b.modified
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(name: &str, file_id: u128) -> ShellEntry {
        ShellEntry {
            identity: ShellIdentity::FileSystem {
                path: name.into(),
                volume_id: Some(1),
                file_id: Some(file_id),
            },
            display_name: name.into(),
            attributes: Default::default(),
            created: None,
            modified: None,
            size: None,
        }
    }
    #[test]
    fn audit_revision_changes_on_rename_even_when_file_id_does_not() {
        let old = item("old.lnk", 1).identity;
        let renamed = item("new.lnk", 1).identity;
        assert_eq!(old.persistent_key(), renamed.persistent_key());
        assert_ne!(revision_keys(&[old]), revision_keys(&[renamed]));
    }
    #[test]
    fn inventory_refreshes_when_only_classification_attributes_change() {
        let capture = |entry| Inventory {
            icon_size: 32,
            spacing: (64, 64),
            dpi: 96,
            items: vec![entry],
        };
        let original = item("Share.pdf", 1);
        let mut known_directory = original.clone();
        known_directory.attributes.filesystem_directory = Some(true);
        assert!(!same(&capture(original.clone()), &capture(known_directory)));

        let mut shortcut = original.clone();
        shortcut.attributes.link = true;
        assert!(!same(&capture(original), &capture(shortcut)));
    }
    #[test]
    fn initial_inventory_only_skips_the_source_scan_for_exact_visible_identities() {
        let visible = [item("visible.lnk", 1), item("other.lnk", 2)];
        let managed = [visible[0].identity.clone()];
        assert!(all_managed_visible(&visible, &managed));
        assert!(all_managed_visible(&visible, &[]));
        assert!(!all_managed_visible(&[], &managed));
        for missing in [item("hidden.lnk", 3), item("renamed.lnk", 1), item("visible.lnk", 4)] {
            assert!(!all_managed_visible(&visible, &[missing.identity]));
        }
    }
    #[test]
    fn skipped_aliases_do_not_hide_later_source_entries() {
        let visible = item("visible.lnk", 1);
        let replacement = item("renamed.lnk", 2);
        let mut combined = vec![visible.clone()];
        merge_managed(&mut combined, &[
            item("renamed.lnk", 1),
            replacement.clone(),
            item("RENAMED.lnk", 3),
            item("alias.lnk", 2),
        ]);
        assert_eq!(combined, [visible, replacement]);
    }

    #[test]
    fn managed_source_adds_filtered_members_and_keeps_the_native_entry_for_visible_members() {
        let renamed = item("renamed.lnk", 1);
        let visible = item("visible.lnk", 3);
        let mut combined = vec![visible.clone()];
        let mut visible_source = visible.clone();
        visible_source.display_name = "Source label".into();
        merge_managed(&mut combined, &[renamed.clone(), visible_source]);
        assert_eq!(combined, [visible, renamed]);
    }
}
