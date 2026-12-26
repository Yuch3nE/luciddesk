//! Preserve the command offsets assigned by each `IContextMenu`, including
//! for nested menus. Only Shell can translate that offset into a canonical verb.
use crate::{
    FileCommand,
    file_command::{clipboard_verb, command_completed, file_command_completed},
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

/// Leave dynamic submenus to Shell and filter Explorer-only commands by verb.
pub(super) fn prune(menu: HMENU, context: &IContextMenu) {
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
        if item.hSubMenu.0.is_null()
            && let Some(offset) = shell_menu_command_offset(item.wID.cast_signed())
            && canonical_verb(context, offset)
                .as_deref()
                .is_some_and(explorer_only)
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
