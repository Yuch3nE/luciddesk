//! Resolve the exact desktop item for Peek, even after a view reorder.
use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
    sync::{Mutex, OnceLock},
};
use windows::Win32::UI::Shell::{
    IFolderView2, IShellFolder, IShellItem, SHCreateItemFromParsingName, SHCreateItemWithParent,
    SICHINT_CANONICAL, SICHINT_TEST_FILESYSPATH_IF_NOT_EQUAL, SVGIO_ALLVIEW, SVSI_DESELECTOTHERS,
};
use windows::Win32::{Foundation::E_POINTER, System::Com::CoTaskMemFree};
use windows::core::{HSTRING, Result};

static INDEX_HINTS: OnceLock<Mutex<HashMap<OsString, i32>>> = OnceLock::new();

/// Refresh from an already captured desktop inventory, without extra Shell calls.
pub(crate) fn update_hints(items: impl Iterator<Item = (OsString, i32)>) {
    let next = items.collect();
    if let Ok(mut cache) = INDEX_HINTS.get_or_init(Mutex::default).lock() {
        *cache = next;
    }
}

pub(super) fn matches(item: &IShellItem, target: &IShellItem) -> Result<bool> {
    unsafe {
        Ok(item.Compare(
            target,
            (SICHINT_CANONICAL.0 | SICHINT_TEST_FILESYSPATH_IF_NOT_EQUAL.0).cast_unsigned(),
        )? == 0)
    }
}

pub(super) fn item_at(folder: &IFolderView2, index: i32) -> Result<IShellItem> {
    let parent: IShellFolder = unsafe { folder.GetFolder()? };
    item_with_parent(folder, &parent, index)
}

fn item_with_parent(
    folder: &IFolderView2,
    parent: &IShellFolder,
    index: i32,
) -> Result<IShellItem> {
    unsafe {
        let pidl = folder.Item(index)?;
        if pidl.is_null() {
            return Err(E_POINTER.into());
        }
        let item = SHCreateItemWithParent(None, parent, pidl);
        CoTaskMemFree(Some(pidl.cast()));
        item
    }
}

fn find(folder: &IFolderView2, target: &IShellItem) -> Result<Option<i32>> {
    let parent: IShellFolder = unsafe { folder.GetFolder()? };
    let count = unsafe { folder.ItemCount(SVGIO_ALLVIEW)? };
    let mut first_error = None;
    for index in 0..count {
        // The merged desktop namespace and a filesystem path can have different PIDLs.
        match item_with_parent(folder, &parent, index).and_then(|item| matches(&item, target)) {
            Ok(true) => return Ok(Some(index)),
            Ok(false) => {}
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    first_error.map_or(Ok(None), Err)
}

pub(super) fn resolve(folder: &IFolderView2, name: impl AsRef<OsStr>) -> Result<i32> {
    let name = name.as_ref();
    let target: IShellItem = unsafe { SHCreateItemFromParsingName(&HSTRING::from(name), None)? };
    // Never trust cached indices after sorting, deletion or an Explorer restart.
    // Release the lock before every COM call (COM can re-enter the message loop).
    let hint = INDEX_HINTS
        .get()
        .and_then(|cache| cache.lock().ok()?.get(name).copied());
    if let Some(index) = hint
        && item_at(folder, index)
            .and_then(|item| matches(&item, &target))
            .unwrap_or(false)
    {
        return Ok(index);
    }
    let index = find(folder, &target)?.ok_or_else(|| {
        windows::core::Error::new(
            windows::Win32::Foundation::E_INVALIDARG,
            "Requested Shell item is not in the desktop view; refusing a different target",
        )
    })?;
    if let Ok(mut cache) = INDEX_HINTS.get_or_init(Mutex::default).lock() {
        // Bound fallback-only use when no inventory publisher is present.
        if cache.len() >= 1024 {
            cache.clear();
        }
        cache.insert(name.to_os_string(), index);
    }
    Ok(index)
}

/// Pane input owns the selection. Never refocus an old desktop item.
pub(super) struct TemporarySelection<'a>(Option<&'a IFolderView2>);

impl<'a> TemporarySelection<'a> {
    pub(super) fn new(folder: &'a IFolderView2) -> Self {
        Self(Some(folder))
    }

    pub(super) fn clear(&mut self) -> Result<()> {
        if let Some(folder) = self.0.take() {
            unsafe { folder.SelectItem(-1, SVSI_DESELECTOTHERS.0.cast_unsigned())? };
        }
        Ok(())
    }
}

impl Drop for TemporarySelection<'_> {
    fn drop(&mut self) {
        if let Err(error) = self.clear() {
            luciddesk_diagnostics::emit!(
                luciddesk_diagnostics::Level::Warn,
                "shell.selection",
                "Failed to clear temporary Peek selection: {error}"
            );
        }
    }
}
