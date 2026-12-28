//! Classic item menus, including the handoff from the Windows 11 flyout.
use super::{
    ActiveMenu, Menu, batch,
    commands::{
        ItemMenuAction, LAST_SHELL_MENU_COMMAND_ID, canonical_verb, invoke_item,
        normalize_menu_label, prune, shell_menu_command_offset,
    },
    popup::PopupOwner,
    site::{PendingShareTargets, SiteBinding},
};
use crate::{
    ShellIdentity,
    file_command::{open_location, shell_item, shell_items},
};
use windows::checked::Pidl;
use std::ptr;
use windows::{
    Win32::{
        Foundation::{E_POINTER, HWND, POINT},
        UI::{
            Shell::{
                BHID_SFUIObject, CMF_ASYNCVERBSTATE, CMF_CANRENAME, CMF_EXTENDEDVERBS,
                CMF_ITEMMENU, IContextMenu, IParentAndItem,
            },
            WindowsAndMessaging::{
                GetMenuItemCount, GetMenuItemInfoW, HMENU, InsertMenuW, MENU_ITEM_MASK,
                MENUITEMINFOW, MF_BYPOSITION, MF_SEPARATOR, MF_STRING, MFT_SEPARATOR, MIIM_FTYPE,
            },
        },
    },
    core::{HSTRING, Interface, Result},
};

/// The pane captures keyboard state before handing the request to the menu STA.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ClassicMenuOptions<'a> {
    /// Part of the button-down prediction so changing themes invalidates it.
    #[serde(default)]
    pub theme: luciddesk_core::PanelTheme,
    pub open_location_label: &'a str,
    pub allow_rename: bool,
    pub extended: bool,
    #[serde(borrow)]
    pub batch: Option<crate::BatchMenuLabels<'a>>,
}

impl ClassicMenuOptions<'_> {
    fn flags(self, count: usize) -> u32 {
        // Keep asynchronous state evaluation confined to the warm-up. It does
        // not reliably distinguish the two kinds of Shell extension.
        let mut flags = CMF_ITEMMENU;
        if self.allow_rename && count == 1 {
            flags |= CMF_CANRENAME;
        }
        if self.extended {
            flags |= CMF_EXTENDEDVERBS;
        }
        flags
    }
}

// IShellFolder::GetUIObjectOf requires children of one folder. Use the
// selection-wide binding for mixed folders, namespace items and drive roots.
fn has_common_parent(items: &[ShellIdentity]) -> bool {
    let Some(parent) = items
        .first()
        .and_then(ShellIdentity::file_system_path)
        .and_then(std::path::Path::parent)
    else {
        return false;
    };
    parent.is_absolute()
        && parent.to_str().is_some()
        && items.iter().all(|item| {
            item.file_system_path().is_some_and(|path| {
                path.parent() == Some(parent)
                    && path.file_name().and_then(|name| name.to_str()).is_some()
            })
        })
}

// Some extensions (including Defender) omit their verbs without a valid owner.
// Keep all child PIDLs alive until their common parent has built the context.
fn item_context(window: HWND, items: &[ShellIdentity]) -> Result<IContextMenu> {
    let mut children = Vec::with_capacity(items.len());
    let mut source = None;
    unsafe {
        for item in items {
            let pair: IParentAndItem = shell_item(item)?.cast()?;
            let mut child = ptr::null_mut();
            pair.GetParentAndItem(
                None,
                source.is_none().then_some(&raw mut source),
                Some(&raw mut child),
            )?;
            children.push(Pidl::new(child)?);
        }
        let pointers: Vec<_> = children.iter().map(Pidl::as_ptr).collect();
        source
            .ok_or(E_POINTER)?
            .GetUIObjectOf(window, &pointers, None)
    }
}

fn local_item_context(popup: HWND, selected: &[ShellIdentity]) -> Result<IContextMenu> {
    // Use the popup's own STA for extension UI. The selection-wide binding
    // also handles namespace items that have no filesystem parent.
    if has_common_parent(selected)
        && let Ok(context) = item_context(popup, selected)
    {
        return Ok(context);
    }
    unsafe { shell_items(selected)?.BindToHandler(None, &BHID_SFUIObject) }
}

/// Load classic handlers on the disposable host STA using the running executable.
/// Never pass a user's selection here. No popup, activation or command invocation.
/// # Errors
/// Returns an error if the sample item or its context menu cannot be created.
pub(crate) fn prewarm() -> Result<()> {
    let _active = ActiveMenu::acquire()?;
    let path = std::env::current_exe()
        .map_err(|_| windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))?;
    let sample = ShellIdentity::FileSystem {
        path,
        file_id: None,
        volume_id: None,
    };
    let popup = PopupOwner::for_warmup()?;
    let context = local_item_context(popup.hwnd, &[sample])?;
    let _site = SiteBinding::for_popup(&context, popup.hwnd);
    let menu = Menu::new()?;
    unsafe {
        context
            .QueryContextMenu(
                menu.0,
                0,
                1,
                LAST_SHELL_MENU_COMMAND_ID,
                CMF_ITEMMENU | CMF_ASYNCVERBSTATE,
            )
            .ok()
    }
}

/// Show a classic menu with an optional pending folder catalog, owned by this request.
///
/// # Errors
/// Returns menu construction, readiness or command invocation errors.
pub(crate) fn show(
    owner: HWND,
    selected: &[ShellIdentity],
    options: ClassicMenuOptions<'_>,
    catalog: Option<PendingShareTargets>,
    ready: impl FnOnce(HWND) -> Result<Option<POINT>>,
) -> Result<ItemMenuAction> {
    if selected.is_empty() {
        return Ok(ItemMenuAction::None);
    }
    let _active = ActiveMenu::acquire()?;
    let mut popup = PopupOwner::new(owner, options.theme)?;
    if let Some(labels) = options.batch {
        return batch::show(&mut popup, selected, labels, ready);
    }
    unsafe {
        let context = local_item_context(popup.hwnd, selected)?;
        let _site = SiteBinding::for_item(&context, popup.hwnd, catalog.clone());
        let menu = Menu::new()?;
        let flags = options.flags(selected.len());
        let result = context.QueryContextMenu(menu.0, 0, 1, LAST_SHELL_MENU_COMMAND_ID, flags);
        if let Some(catalog) = catalog {
            catalog.disarm();
        }
        result.ok()?;
        let verbs = crate::modern_menu::ExplorerVerbs::for_items(selected);
        prune(menu.0, &context, &verbs);
        add_location_command(menu.0, selected, options.open_location_label)?;
        let Some((chosen, point)) = popup.track(menu.0, Some(&context), ready)? else {
            return Ok(ItemMenuAction::None);
        };
        if chosen.cast_unsigned() == OPEN_LOCATION {
            open_location(&selected[0])?;
            return Ok(ItemMenuAction::Invoked);
        }
        let Some(offset) = shell_menu_command_offset(chosen) else {
            return Ok(ItemMenuAction::None);
        };
        let verb = canonical_verb(&context, offset);
        let action = invoke_item(
            owner,
            &context,
            offset,
            verb.as_deref(),
            point,
            flags & CMF_CANRENAME != 0,
        )?;
        if action == ItemMenuAction::Rename {
            popup.release_for_rename();
        }
        Ok(action)
    }
}

// Outside the range assigned to Shell extensions by QueryContextMenu.
const OPEN_LOCATION: u32 = LAST_SHELL_MENU_COMMAND_ID + 1;

fn menu_item_is_separator(menu: HMENU, position: u32) -> bool {
    let mut item = MENUITEMINFOW {
        cbSize: size_of::<MENUITEMINFOW>().try_into().unwrap(),
        fMask: MIIM_FTYPE,
        ..Default::default()
    };
    unsafe { GetMenuItemInfoW(menu, position, true, &raw mut item) }.is_ok()
        && (item.fType & MFT_SEPARATOR).0 != 0
}

fn menu_has_label(menu: HMENU, label: &str) -> bool {
    const MIIM_STRING_FLAG: MENU_ITEM_MASK = MENU_ITEM_MASK(0x0000_0040);
    let count = unsafe { GetMenuItemCount(Some(menu)) };
    if count <= 0 {
        return false;
    }
    let target = normalize_menu_label(label);
    let mut buffer = Vec::new();
    for position in 0..count.cast_unsigned() {
        let mut item = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>().try_into().unwrap(),
            fMask: MIIM_FTYPE | MIIM_STRING_FLAG,
            ..Default::default()
        };
        if unsafe { GetMenuItemInfoW(menu, position, true, &raw mut item) }.is_err()
            || (item.fType & MFT_SEPARATOR).0 != 0
            || item.cch == 0
        {
            continue;
        }
        let Some(capacity) = item.cch.checked_add(1) else {
            continue;
        };
        buffer.resize(capacity as usize, 0u16);
        item.dwTypeData = windows::core::PWSTR(buffer.as_mut_ptr());
        item.cch = capacity;
        if unsafe { GetMenuItemInfoW(menu, position, true, &raw mut item) }.is_ok()
            && let Some(text) = buffer.get(..item.cch as usize)
            && normalize_menu_label(&String::from_utf16_lossy(text)) == target
        {
            return true;
        }
    }
    false
}

fn add_location_command(menu: HMENU, selected: &[ShellIdentity], label: &str) -> Result<()> {
    if selected.len() != 1 {
        return Ok(());
    }
    let Some(path) = selected[0]
        .file_system_path()
        .filter(|path| path.parent().is_some())
    else {
        return Ok(());
    };
    // Shell shortcuts already provide a native "Open file location" pointing to
    // the shortcut target; skip injecting a conflicting same-named entry.
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        || menu_has_label(menu, label)
    {
        return Ok(());
    }
    unsafe {
        let count = GetMenuItemCount(Some(menu)).max(0).cast_unsigned();
        let insert_at = 1.min(count);
        let needs_separator = insert_at < count && !menu_item_is_separator(menu, insert_at);
        let label = HSTRING::from(label);
        InsertMenuW(
            menu,
            insert_at,
            MF_BYPOSITION | MF_STRING,
            OPEN_LOCATION as usize,
            &label,
        )?;
        if needs_separator {
            InsertMenuW(menu, insert_at + 1, MF_BYPOSITION | MF_SEPARATOR, 0, None)?;
        }
    }
    Ok(())
}
