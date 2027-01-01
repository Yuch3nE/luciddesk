//! Small and large system icons and the optional shortcut overlay.
use super::{Pixels, icon_pixels};
use windows::{
    Win32::UI::{
        Controls::IImageList,
        Shell::{
            IDO_SHGIOI_LINK, SHGetIconOverlayIndexW, SHGetImageList, SHIL_EXTRALARGE, SHIL_JUMBO,
            SHIL_LARGE, SHIL_SMALL,
        },
    },
    core::Owned,
};

/// Resolve an existing path or use a file extension without touching the filesystem.
#[derive(Clone, Copy, Debug)]
pub enum FileIconSource<'a> {
    Path(&'a std::path::Path),
    Extension(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileIconKind {
    File,
    Folder,
    /// Request an undecorated icon so the host can optionally draw the link overlay.
    Shortcut,
}

/// Request the closest small or large system image for a file or directory.
///
/// # Errors
/// Returns a Windows error if the Shell or WIC cannot provide an icon.
pub fn file_icon(
    source: FileIconSource<'_>,
    kind: FileIconKind,
    size: i32,
) -> windows::core::Result<Pixels> {
    use windows::Win32::{
        Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL},
        UI::Shell::{
            SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_SMALLICON, SHGFI_SYSICONINDEX,
            SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW,
        },
    };
    let mut info = SHFILEINFOW::default();
    let link = kind == FileIconKind::Shortcut;
    let mut flags = if link { SHGFI_SYSICONINDEX } else { SHGFI_ICON };
    let name = match source {
        FileIconSource::Path(path) => windows_sys::wide(path.as_os_str()),
        FileIconSource::Extension(extension) => {
            flags |= SHGFI_USEFILEATTRIBUTES;
            windows_sys::wide(std::ffi::OsStr::new(&format!("luciddesk.{extension}")))
        }
    };
    let attributes = if kind == FileIconKind::Folder {
        FILE_ATTRIBUTE_DIRECTORY
    } else {
        FILE_ATTRIBUTE_NORMAL
    };
    let (flag, list) = if size <= 16 {
        (SHGFI_SMALLICON, SHIL_SMALL)
    } else {
        (SHGFI_LARGEICON, SHIL_LARGE)
    };
    let bytes = u32::try_from(size_of::<SHFILEINFOW>())
        .map_err(|_| windows::Win32::Foundation::E_INVALIDARG)?;
    unsafe {
        let found = SHGetFileInfoW(
            windows::core::PCWSTR(name.as_ptr()),
            attributes,
            Some(&raw mut info),
            bytes,
            flags | flag,
        );
        let icon = Owned::new(info.hIcon);
        if found == 0 {
            return Err(windows::core::Error::from_thread());
        }
        if link {
            let base = Owned::new(
                SHGetImageList::<IImageList>(list.cast_signed())?.GetIcon(info.iIcon, 0)?,
            );
            icon_pixels(*base)
        } else {
            icon_pixels(*icon)
        }
    }
}

/// Return each available native-size shortcut overlay including transparent cell margins.
#[must_use]
pub fn shortcut_overlays() -> Vec<Pixels> {
    // GetOverlayImage translates the registered one-based link overlay
    // slot into an image index for this list, including Shell customizations.
    let slot = unsafe { SHGetIconOverlayIndexW(None, IDO_SHGIOI_LINK.cast_signed()) };
    if slot <= 0 {
        return Vec::new();
    }

    [SHIL_SMALL, SHIL_LARGE, SHIL_EXTRALARGE, SHIL_JUMBO]
        .into_iter()
        .filter_map(|kind| unsafe {
            let list = SHGetImageList::<IImageList>(kind.cast_signed()).ok()?;
            let index = list.GetOverlayImage(slot).ok()?;
            let icon = Owned::new(list.GetIcon(index, 0).ok()?);
            icon_pixels(*icon).ok()
        })
        .collect()
}
