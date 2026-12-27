//! Preserve the command offsets assigned by each `IContextMenu`, including
//! for nested menus. Only Shell can translate that offset into a canonical verb.
use crate::{
    FileCommand,
    file_command::{clipboard_verb, command_completed, file_command_completed},
    modern_menu::ExplorerVerbs,
};
use windows::{
    Win32::{
        Foundation::{HWND, POINT},
        UI::{
            Shell::{
                CMIC_MASK_CONTROL_DOWN, CMIC_MASK_PTINVOKE, CMIC_MASK_SHIFT_DOWN,
                CMINVOKECOMMANDINFOEX, GCS_VERBA, GCS_VERBW, IContextMenu, SEE_MASK_NOASYNC,
                SEE_MASK_UNICODE,
            },
            WindowsAndMessaging::{
                DeleteMenu, GetMenuItemCount, GetMenuItemInfoW, HMENU, MENUITEMINFOW,
                MF_BYPOSITION, MFS_DISABLED, MFS_GRAYED, MFT_SEPARATOR, MIIM_FTYPE, MIIM_ID,
                MIIM_STATE, MIIM_SUBMENU, SW_SHOWNORMAL,
            },
        },
    },
    core::{PCSTR, PCWSTR, PSTR, Result},
};

/// Both item menus report the same result. Clipboard ownership and inline
/// editing stay on the pane's long-lived UI thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[must_use]
pub enum ItemMenuAction {
    None,
    Invoked,
    Deleted,
    Rename,
    ShowMoreOptions,
    Clipboard(FileCommand),
}

pub(crate) const LAST_SHELL_MENU_COMMAND_ID: u32 = 0x7fff;

pub(crate) fn shell_menu_command_offset(chosen: i32) -> Option<usize> {
    let id = u32::try_from(chosen).ok()?;
    (1..=LAST_SHELL_MENU_COMMAND_ID)
        .contains(&id)
        .then(|| (id - 1) as usize)
}

/// Invoke an offset only on the `IContextMenu` that assigned it. An inline
/// rename or clipboard operation is returned to the pane without invoking it.
pub(crate) fn invoke_item(
    owner: HWND,
    context: &IContextMenu,
    offset: usize,
    verb: Option<&str>,
    point: POINT,
    allow_rename: bool,
) -> Result<ItemMenuAction> {
    if allow_rename && verb.is_some_and(|name| name.eq_ignore_ascii_case("rename")) {
        return Ok(ItemMenuAction::Rename);
    }
    if let Some(command) = clipboard_verb(verb) {
        return Ok(ItemMenuAction::Clipboard(command));
    }
    let info = menu_invocation(owner, offset, Some(point));
    let result = unsafe { context.InvokeCommand((&raw const info).cast()) };
    let deleted = verb.is_some_and(|name| name.eq_ignore_ascii_case("delete"));
    let completed = if deleted {
        file_command_completed(FileCommand::Delete, result)?
    } else {
        command_completed(result)?
    };
    Ok(if !completed {
        ItemMenuAction::None
    } else if deleted {
        ItemMenuAction::Deleted
    } else {
        ItemMenuAction::Invoked
    })
}

pub(crate) fn menu_invocation(
    owner: HWND,
    offset: usize,
    point: Option<POINT>,
) -> CMINVOKECOMMANDINFOEX {
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_SHIFT},
        WindowsAndMessaging::GetWindowThreadProcessId,
    };
    let mut flags = SEE_MASK_UNICODE;
    // A disposable host must not exit while Shell is still starting the verb.
    let mut owner_pid = 0;
    if unsafe { GetWindowThreadProcessId(owner.0, &raw mut owner_pid) } != 0
        && owner_pid != std::process::id()
    {
        flags |= SEE_MASK_NOASYNC;
    }
    if point.is_some() {
        flags |= CMIC_MASK_PTINVOKE;
        if unsafe { GetKeyState(i32::from(VK_SHIFT)) } < 0 {
            flags |= CMIC_MASK_SHIFT_DOWN;
        }
        if unsafe { GetKeyState(i32::from(VK_CONTROL)) } < 0 {
            flags |= CMIC_MASK_CONTROL_DOWN;
        }
    }
    CMINVOKECOMMANDINFOEX {
        cbSize: size_of::<CMINVOKECOMMANDINFOEX>().try_into().unwrap(),
        fMask: flags,
        hwnd: owner,
        lpVerb: PCSTR(offset as *const u8),
        lpVerbW: PCWSTR(offset as *const u16),
        nShow: SW_SHOWNORMAL.0,
        ptInvoke: point.unwrap_or_default(),
        ..Default::default()
    }
}

pub(crate) fn canonical_verb(context: &IContextMenu, offset: usize) -> Option<String> {
    const CAPACITY: u32 = 256;
    let mut wide = [0u16; CAPACITY as usize];
    if unsafe {
        context.GetCommandString(
            offset,
            GCS_VERBW,
            None,
            PSTR(wide.as_mut_ptr().cast()),
            CAPACITY,
        )
    }
    .is_ok()
        && let Some(end) = wide
            .iter()
            .position(|&unit| unit == 0)
            .filter(|&end| end != 0)
        && let Ok(verb) = String::from_utf16(&wide[..end])
    {
        return Some(verb);
    }

    let mut ansi = [0u8; CAPACITY as usize];
    unsafe { context.GetCommandString(offset, GCS_VERBA, None, PSTR(ansi.as_mut_ptr()), CAPACITY) }
        .ok()?;
    let end = ansi
        .iter()
        .position(|&byte| byte == 0)
        .filter(|&end| end != 0)?;
    // The canonical verbs we recognize contain only ASCII.
    std::str::from_utf8(&ansi[..end]).ok().map(str::to_owned)
}

pub(crate) fn normalize_menu_label(label: &str) -> String {
    let without_hotkey = label.split('\t').next().unwrap_or(label).replace('&', "");
    let trimmed = without_hotkey.trim();
    let stripped = trimmed
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once('('))
        .filter(|(_, key)| key.len() == 1 && key.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map_or(trimmed, |(prefix, _)| prefix.trim_end());
    stripped.to_lowercase()
}

// Keyboard file commands may be nested. A disabled parent disables its children.
pub(crate) fn find_menu_command(
    menu: HMENU,
    context: &IContextMenu,
    last_id: u32,
    verb: &str,
) -> Result<Option<(usize, bool)>> {
    let count = unsafe { GetMenuItemCount(Some(menu)) };
    if count < 0 {
        return Err(windows::core::Error::from_thread());
    }
    for position in 0..count.cast_unsigned() {
        let mut item = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>().try_into().unwrap(),
            fMask: MIIM_FTYPE | MIIM_ID | MIIM_STATE | MIIM_SUBMENU,
            ..Default::default()
        };
        unsafe { GetMenuItemInfoW(menu, position, true, &raw mut item) }?;
        if (item.fType & MFT_SEPARATOR).0 != 0 {
            continue;
        }
        let enabled = (item.fState & (MFS_DISABLED | MFS_GRAYED)).0 == 0;
        if !item.hSubMenu.0.is_null() {
            if let Some((offset, child_enabled)) =
                find_menu_command(item.hSubMenu, context, last_id, verb)?
            {
                return Ok(Some((offset, enabled && child_enabled)));
            }
        } else if (1..=last_id).contains(&item.wID) {
            let offset = item.wID as usize - 1;
            if canonical_verb(context, offset).is_some_and(|v| v.eq_ignore_ascii_case(verb)) {
                return Ok(Some((offset, enabled)));
            }
        }
    }
    Ok(None)
}

fn explorer_only(verb: &str) -> bool {
    let verb = verb.trim();
    [
        "taskbarpin",
        "taskbarunpin",
        "pintostartscreen",
        "windows.pintostartscreen",
        "unpinfromstartscreen",
        "startpin",
        "startunpin",
    ]
    .iter()
    .any(|name| verb.eq_ignore_ascii_case(name))
}

pub(super) fn prune(menu: HMENU, context: &IContextMenu, verbs: &ExplorerVerbs) {
    filter_extensions(menu, context, verbs, true);
}

pub(crate) fn prune_background(menu: HMENU, context: &IContextMenu) {
    filter_extensions(menu, context, &ExplorerVerbs::background(), false);
}

struct RootCommand {
    offset: usize,
    verb: Option<String>,
    label: String,
    modern: bool,
    enabled: bool,
}

impl RootCommand {
    fn has_traditional_peer(
        &self,
        submenu: bool,
        rows: &[Option<Self>],
        mut same_provider: impl FnMut(&str, Option<&str>) -> bool,
    ) -> bool {
        let Some(verb) = self
            .verb
            .as_deref()
            .filter(|_| self.modern && !self.label.is_empty())
        else {
            return false;
        };
        // A traditional handler can flatten a cascade into several actions
        // and name the provider on just one of them, e.g. "Open with <app>".
        rows.iter().flatten().any(|other| {
            !other.modern
                && other.enabled
                && (other.label == self.label
                    || (submenu && mentions_provider(&other.label, &self.label)))
                && same_provider(verb, other.verb.as_deref())
        })
    }
}

fn mentions_provider(label: &str, provider: &str) -> bool {
    label.match_indices(provider).any(|(start, name)| {
        let before = label[..start].chars().next_back();
        let after = label[start + name.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// Inspect both groups before deleting anything: the Shell can interleave them.
/// A cascade's `MIIM_ID` belongs to the parent. Never expand its children.
fn filter_extensions(menu: HMENU, context: &IContextMenu, verbs: &ExplorerVerbs, item_menu: bool) {
    use windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_MASK;
    let count = unsafe { GetMenuItemCount(Some(menu)) }
        .max(0)
        .cast_unsigned();
    let mut text = [0u16; 512];
    let rows: Vec<_> = (0..count)
        .map(|index| {
            let mut info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>().try_into().unwrap(),
                fMask: MIIM_ID | MIIM_STATE | MIIM_FTYPE | MENU_ITEM_MASK(0x40),
                dwTypeData: windows::core::PWSTR(text.as_mut_ptr()),
                cch: text.len().try_into().unwrap(),
                ..Default::default()
            };
            unsafe { GetMenuItemInfoW(menu, index, true, &raw mut info) }.ok()?;
            if (info.fType & MFT_SEPARATOR).0 != 0 {
                return None;
            }
            let offset = shell_menu_command_offset(info.wID.cast_signed())?;
            let verb = canonical_verb(context, offset);
            let label = text
                .get(..info.cch as usize)
                .filter(|s| s.len() < text.len() - 1)
                .map_or_else(String::new, |s| {
                    normalize_menu_label(&String::from_utf16_lossy(s))
                });
            Some(RootCommand {
                offset,
                modern: verb.as_deref().is_some_and(|v| verbs.is_extension(v)),
                enabled: (info.fState & (MFS_DISABLED | MFS_GRAYED)).0 == 0,
                verb,
                label,
            })
        })
        .collect();
    let mut providers = None;
    prune_rows(menu, |index, offset, submenu| {
        let Some(Some(row)) = rows.get(index as usize) else {
            return false;
        };
        if row.offset != offset {
            return false;
        }
        (item_menu && !submenu && row.verb.as_deref().is_some_and(explorer_only))
            || row.has_traditional_peer(submenu, &rows, |modern, classic| {
                providers
                    .get_or_insert_with(|| verbs.classic_providers())
                    .overlaps(modern, classic)
            })
    });
}

fn prune_rows(menu: HMENU, mut remove: impl FnMut(u32, usize, bool) -> bool) {
    let count = unsafe { GetMenuItemCount(Some(menu)) };
    if count <= 0 {
        return;
    }

    // Walk backwards so deletion never changes an unexamined index. Keep at
    // most one separator between groups, including when a whole group vanishes.
    let mut boundary = true;
    for index in (0..count.cast_unsigned()).rev() {
        let mut item = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>().try_into().unwrap(),
            fMask: MIIM_FTYPE | MIIM_ID | MIIM_SUBMENU,
            ..Default::default()
        };
        if unsafe { GetMenuItemInfoW(menu, index, true, &raw mut item) }.is_err() {
            // Do not clean across a row we could not classify.
            boundary = false;
            continue;
        }
        if (item.fType & MFT_SEPARATOR).0 != 0 {
            if boundary {
                let _ = unsafe { DeleteMenu(menu, index, MF_BYPOSITION) };
            }
            boundary = true;
            continue;
        }
        if let Some(offset) = shell_menu_command_offset(item.wID.cast_signed())
            && remove(index, offset, !item.hSubMenu.0.is_null())
            && unsafe { DeleteMenu(menu, index, MF_BYPOSITION) }.is_ok()
        {
            continue;
        }
        boundary = false;
    }
    if boundary && unsafe { GetMenuItemCount(Some(menu)) } > 0 {
        let _ = unsafe { DeleteMenu(menu, 0, MF_BYPOSITION) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_menu::Menu;
    use windows::Win32::UI::WindowsAndMessaging::{AppendMenuW, MF_SEPARATOR, MF_STRING};
    use windows::core::w;

    fn command(label: &str, modern: bool) -> RootCommand {
        RootCommand {
            offset: usize::from(modern),
            label: normalize_menu_label(label),
            verb: modern.then(|| "vendor.modern".to_owned()),
            modern,
            enabled: true,
        }
    }

    #[test]
    fn modern_only_commands_survive_even_with_unrelated_or_unavailable_peers() {
        let modern = command("Rename", true);
        assert!(!modern.has_traditional_peer(false, &[], |_, _| true));
        let unrelated = [Some(command("Rename(&R)", false))];
        assert!(!modern.has_traditional_peer(false, &unrelated, |_, _| false));
        let mut disabled = command("Rename", false);
        disabled.enabled = false;
        assert!(!modern.has_traditional_peer(false, &[Some(disabled)], |_, _| true));
        let other_modern = [Some(command("Rename", true))];
        assert!(!modern.has_traditional_peer(false, &other_modern, |_, _| true));
    }

    #[test]
    fn prefer_live_traditional_commands_and_flattened_cascades_from_the_same_app() {
        let old = command("Rename(&R)", false);
        let new = command("Rename", true);
        assert!(!old.has_traditional_peer(false, &[Some(new)], |_, _| true));
        assert!(command("Rename", true).has_traditional_peer(false, &[Some(old)], |_, _| true));
        let cascade = command("Archiver (&A)", true);
        for label in [
            "新建压缩包 (Archiver)(&B)...",
            "用 Archiver 打开...",
            "Archiver",
        ] {
            let rows = [Some(command(label, false))];
            assert!(cascade.has_traditional_peer(true, &rows, |_, _| true));
            assert!(!cascade.has_traditional_peer(true, &rows, |_, _| false));
        }
        let other = [Some(command("Open with OtherArchiver", false))];
        assert!(!cascade.has_traditional_peer(true, &other, |_, _| true));
    }

    #[test]
    fn lazy_cascades_are_filtered_by_parent_id_without_touching_their_children() {
        windows_core::link!("user32.dll" "system" fn InsertMenuItemW(
            menu: HMENU, position: u32, by_position: i32, item: *const MENUITEMINFOW
        ) -> i32);
        let root = Menu::new().unwrap();
        for id in [41, 42] {
            let child = Menu::new().unwrap();
            let mut label = [u16::from(b'X'), 0];
            let string = windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_MASK(0x40);
            let info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>().try_into().unwrap(),
                fMask: MIIM_ID | MIIM_SUBMENU | string,
                dwTypeData: windows::core::PWSTR(label.as_mut_ptr()),
                cch: 1,
                wID: id,
                hSubMenu: child.0,
                ..Default::default()
            };
            unsafe {
                AppendMenuW(child.0, MF_STRING, 99, w!("Lazy placeholder")).unwrap();
                assert_ne!(InsertMenuItemW(root.0, id - 41, 1, &raw const info), 0);
            }
            std::mem::forget(child); // The root menu now owns this cascade.
        }
        let mut queried = Vec::new();
        prune_rows(root.0, |_, offset, submenu| {
            assert!(submenu);
            queried.push(offset);
            offset == 40
        });
        assert_eq!(queried, [41, 40]);
        assert_eq!(unsafe { GetMenuItemCount(Some(root.0)) }, 1);
        let mut kept = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>().try_into().unwrap(),
            fMask: MIIM_ID | MIIM_SUBMENU,
            ..Default::default()
        };
        unsafe {
            GetMenuItemInfoW(root.0, 0, true, &raw mut kept).unwrap();
            assert_eq!(kept.wID, 42);
            assert_eq!(GetMenuItemCount(Some(kept.hSubMenu)), 1);
        }
    }

    #[test]
    fn filtering_preserves_original_offsets_and_cleans_empty_groups() {
        let menu = Menu::new().unwrap();
        unsafe {
            for id in [7, 0, 12, 0, 25, 0, 31, 0, 55] {
                if id == 0 {
                    AppendMenuW(menu.0, MF_SEPARATOR, 0, PCWSTR::null()).unwrap();
                } else {
                    // Identical labels can belong to unrelated providers.
                    AppendMenuW(menu.0, MF_STRING, id, w!("Same label")).unwrap();
                }
            }
        }
        prune_rows(menu.0, |_, offset, _| matches!(offset, 6 | 24 | 54));
        assert_eq!(unsafe { GetMenuItemCount(Some(menu.0)) }, 3);
        let mut kept = Vec::new();
        prune_rows(menu.0, |_, offset, _| {
            kept.push(offset);
            false
        });
        assert_eq!(kept, [30, 11]);
    }
}
