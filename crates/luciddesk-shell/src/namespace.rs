//! Shell namespace enumeration, display names, and stable file identity.
use crate::{ShellError, ShellIdentity};
use luciddesk_core::ShellIdentityIndex;
use std::borrow::Cow;
use std::os::windows::{ffi::{OsStrExt, OsStringExt}, fs::OpenOptionsExt, io::AsRawHandle};
use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    ops::ControlFlow,
    path::{Component, Path, PathBuf, Prefix},
    ptr,
    time::SystemTime,
};
use windows::checked::{Pidl, TaskMemWide};
use windows::Win32::{
    Foundation::HWND as WindowsHwnd,
    System::{
        SystemServices::{
            SFGAO_CANDELETE, SFGAO_CANRENAME, SFGAO_FILESYSTEM, SFGAO_FOLDER, SFGAO_HIDDEN,
            SFGAO_LINK,
        },
    },
    UI::Shell::{
        IEnumIDList, IShellFolder, IShellItem, SHCONTF_FOLDERS, SHCONTF_NONFOLDERS, SHCreateItemWithParent,
        SHGetDesktopFolder, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
    },
};
use windows_sys::Win32::{
    Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdInfo, GetFileInformationByHandleEx,
    },
    UI::Shell::{FOLDERID_LocalAppData, SHGetKnownFolderPath},
};

// Shell parsing rejects verbatim prefixes, even though FindFirstFileW needs
// them on long paths. Keep the original path for storage and filesystem I/O.
pub(crate) fn parsing_path(path: &Path) -> Cow<'_, Path> {
    let original = Cow::Borrowed(path);
    let Some(Component::Prefix(prefix)) = path.components().next() else { return original };
    let Some(text) = path.to_str() else { return original };
    if let Some(dos) = text.strip_prefix(r"\\?\") {
        if matches!(prefix.kind(), Prefix::VerbatimDisk(_))
            && let Some((_, tail)) = dos.split_once(r":\")
            && ordinary_names(tail)
        {
            return Cow::Borrowed(Path::new(dos));
        }
        if let Prefix::VerbatimUNC(server, share) = prefix.kind()
            && !server.is_empty() && !share.is_empty()
            && let Some(unc) = dos.strip_prefix(r"UNC\")
            && ordinary_names(unc)
        {
            return Cow::Owned(PathBuf::from(format!(r"\\{unc}")));
        }
    } else if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::UNC(..)) && text.contains('/') {
        return Cow::Owned(PathBuf::from(text.replace('/', r"\")));
    }
    original
}

// Stripping the prefix must never turn a literal filename into another file
// or a DOS device. Leave unsupported names to fail in the Shell.
fn ordinary_names(tail: &str) -> bool {
    tail.split('\\').all(|part| {
        if part.ends_with([' ', '.'])
            || part.bytes().any(|b| matches!(b, 0..=31 | b'/' | b':' | b'*' | b'?' | b'"' | b'<' | b'>' | b'|'))
        {
            return false;
        }
        let stem = part.split('.').next().unwrap_or_default().trim_end_matches(' ');
        if stem.len() > 7 { return true; }
        if ["CON", "PRN", "NUL", "AUX", "CONIN$", "CONOUT$"].iter().any(|s| stem.eq_ignore_ascii_case(s)) {
            return false;
        }
        !stem.split_at_checked(3).is_some_and(|(port, n)| {
            (port.eq_ignore_ascii_case("COM") || port.eq_ignore_ascii_case("LPT"))
                && (matches!(n.as_bytes(), [b'0'..=b'9']) || matches!(n, "¹" | "²" | "³"))
        })
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct ShellAttributes {
    pub folder: bool,
    /// Physical directory status when available. Shell folders may include browsable files.
    pub filesystem_directory: Option<bool>,
    pub file_system: bool,
    pub link: bool,
    pub hidden: bool,
    pub system: bool,
    pub can_rename: bool,
    pub can_delete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellEntry {
    pub identity: ShellIdentity,
    pub display_name: String,
    pub attributes: ShellAttributes,
    pub created: Option<SystemTime>,
    pub modified: Option<SystemTime>,
    /// File length from the directory snapshot; no recursive folder sizing.
    pub size: Option<u64>,
}

/// Resolves LocalAppData without assuming its physical location.
///
/// # Errors
///
/// Returns an error when Windows cannot resolve the requested folder.
pub fn local_app_data_path() -> Result<PathBuf, ShellError> {
    let mut raw_path = ptr::null_mut();
    let result = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_LocalAppData,
            0,
            ptr::null_mut(),
            &raw mut raw_path,
        )
    };
    // A failure can still leave an allocation for the caller to release.
    let raw_path = unsafe { TaskMemWide::new(windows::core::PWSTR(raw_path)) };
    if result < 0 {
        return Err(ShellError::Windows(result));
    }

    Ok(PathBuf::from(std::ffi::OsString::from_wide(
        raw_path?.as_wide(),
    )))
}

/// Reads only source entries that match managed desktop identities, including hidden items.
///
/// # Errors
/// Fails if the source cannot be enumerated or a candidate cannot be identified.
pub fn enumerate_managed_desktop_source(
    managed: &[ShellIdentity],
) -> Result<Vec<ShellEntry>, ShellError> {
    if managed.is_empty() {
        return Ok(Vec::new());
    }
    use windows::Win32::UI::Shell::{SHCONTF_INCLUDEHIDDEN, SHCONTF_INCLUDESUPERHIDDEN};

    let index: ShellIdentityIndex = managed.iter().collect();
    let hidden = SHCONTF_INCLUDEHIDDEN.0 | SHCONTF_INCLUDESUPERHIDDEN.0;
    enumerate_shell_folder(hidden, |item| {
        let parsing = shell_item_name(item, SIGDN_DESKTOPABSOLUTEPARSING)?;
        let path = shell_item_path(item);
        let identity = shell_item_identity(Ok(parsing), path.as_deref())?;
        if index.position(&identity).is_none() {
            return Ok(None);
        }
        let display_name = shell_item_name(item, SIGDN_NORMALDISPLAY)?;
        Ok(Some(shell_entry_with_identity(
            item,
            identity,
            display_name.to_string_lossy().into_owned(),
            path.as_deref(),
        )))
    })
}

/// Enumerates every direct filesystem child, including hidden and system entries.
/// # Errors
/// Returns an I/O error if the folder cannot be opened or enumerated.
pub fn enumerate_folder(path: &Path) -> Result<Vec<ShellEntry>, ShellError> {
    let mut items = Vec::new();
    visit_folder(path, |entry| {
        items.push(entry);
        ControlFlow::Continue(())
    })?;
    Ok(items)
}

/// Visit each direct child as it is enumerated, including hidden and system
/// entries. Returning `Break` closes the search handle immediately.
/// # Errors
/// Returns an I/O error if opening or enumerating the folder fails.
pub fn visit_folder(
    path: &Path,
    mut visit: impl FnMut(ShellEntry) -> ControlFlow<()>,
) -> Result<(), ShellError> {
    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, GetLastError, HANDLE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM,
            FindClose, FindFirstFileW, FindNextFileW, WIN32_FIND_DATAW,
        },
    };
    struct Search(HANDLE);
    impl Drop for Search {
        fn drop(&mut self) { unsafe { FindClose(self.0); } }
    }
    // Find data contains type/hidden attributes and timestamps in the same read.
    // No per-child metadata fallback can turn an unknown directory into a file.
    let pattern = windows_sys::wide_file_path(path.join("*"));
    let mut data = WIN32_FIND_DATAW::default();
    let handle = unsafe { FindFirstFileW(pattern.as_ptr(), &raw mut data) };
    if handle == INVALID_HANDLE_VALUE {
        let code = unsafe { GetLastError() };
        if code == ERROR_FILE_NOT_FOUND && path.is_dir() { return Ok(()); }
        return Err(std::io::Error::from_raw_os_error(code.cast_signed()).into());
    }
    let _search = Search(handle);
    loop {
        let end = data.cFileName.iter().position(|c| *c == 0).unwrap_or(data.cFileName.len());
        let name = std::ffi::OsString::from_wide(&data.cFileName[..end]);
        if name != "." && name != ".." {
            let child = path.join(&name);
            let folder = data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0;
            let file_time = |time: windows_sys::Win32::Foundation::FILETIME| {
                let ticks = (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
                if ticks == 0 { return None; }
                let epoch_ticks = 116_444_736_000_000_000u64;
                let delta = ticks.abs_diff(epoch_ticks);
                let duration = std::time::Duration::from_nanos(delta % 10_000_000 * 100)
                    + std::time::Duration::from_secs(delta / 10_000_000);
                if ticks >= epoch_ticks {
                    std::time::UNIX_EPOCH.checked_add(duration)
                } else {
                    std::time::UNIX_EPOCH.checked_sub(duration)
                }
            };
            let entry = ShellEntry {
                display_name: name.to_string_lossy().into_owned(),
                attributes: ShellAttributes {
                    folder, hidden: data.dwFileAttributes & FILE_ATTRIBUTE_HIDDEN != 0,
                    system: data.dwFileAttributes & FILE_ATTRIBUTE_SYSTEM != 0,
                    filesystem_directory: Some(folder),
                    file_system: true, link: child.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("lnk")),
                    can_rename: true, can_delete: true,
                },
                size: (!folder).then_some((u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow)),
                created: file_time(data.ftCreationTime),
                modified: file_time(data.ftLastWriteTime),
                identity: ShellIdentity::from_path(child),
            };
            if visit(entry).is_break() { break; }
        }
        if unsafe { FindNextFileW(handle, &raw mut data) } == 0 {
            let code = unsafe { GetLastError() };
            if code != ERROR_NO_MORE_FILES {
                return Err(std::io::Error::from_raw_os_error(code.cast_signed()).into());
            }
            break;
        }
    }
    Ok(())
}

fn enum_objects(
    folder: &IShellFolder,
    flags: u32,
) -> windows::core::Result<Option<IEnumIDList>> {
    use windows::core::Interface;

    // The Shell can return S_FALSE and a null enumerator for an empty folder.
    let mut enumerator = None;
    unsafe {
        (folder.vtable().EnumObjects)(
            folder.as_raw(),
            WindowsHwnd::default(),
            flags,
            (&raw mut enumerator).cast(),
        )
        .ok()?;
    }
    Ok(enumerator)
}

fn enumerate_shell_folder(
    extra_flags: i32,
    resolve: impl Fn(&IShellItem) -> Result<Option<ShellEntry>, ShellError>,
) -> Result<Vec<ShellEntry>, ShellError> {
    let desktop = unsafe { SHGetDesktopFolder() }?;
    let flags = (SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0 | extra_flags) as u32;
    let enumerator = enum_objects(&desktop, flags)?;
    let Some(enumerator) = enumerator else {
        return Ok(Vec::new());
    };

    let mut items = Vec::new();
    loop {
        let mut child = [ptr::null_mut()];
        let mut fetched = 0_u32;
        let result = unsafe { enumerator.Next(&mut child, Some(&raw mut fetched)) };
        if fetched == 0 {
            if result.is_err() {
                return Err(windows::core::Error::from(result).into());
            }
            break;
        }
        let child = unsafe { Pidl::new(child[0]) }?;
        let shell_item: IShellItem = unsafe { SHCreateItemWithParent(None, &desktop, child.as_ptr()) }?;
        if let Some(entry) = resolve(&shell_item)? {
            items.push(entry);
        }
    }

    items.sort_by_cached_key(|item| {
        (
            !item.attributes.folder,
            item.display_name.to_lowercase(),
            item.display_name.clone(),
        )
    });
    Ok(items)
}

pub(crate) fn shell_entry(item: &IShellItem) -> Result<ShellEntry, ShellError> {
    shell_entry_with_display_fallback(item, None)
}

pub(crate) fn shell_entry_with_display_fallback(
    item: &IShellItem,
    fallback: Option<&str>,
) -> Result<ShellEntry, ShellError> {
    let parsing_name = shell_item_name(item, SIGDN_DESKTOPABSOLUTEPARSING);
    let display_name = shell_item_name(item, SIGDN_NORMALDISPLAY)
        .map(|name| name.to_string_lossy().into_owned())
        .or_else(|error| fallback.map(str::to_owned).ok_or(error))?;
    let path = shell_item_path(item);
    let identity = shell_item_identity(parsing_name, path.as_deref())?;
    Ok(shell_entry_with_identity(item, identity, display_name, path.as_deref()))
}

fn shell_item_identity(
    parsing_name: Result<OsString, ShellError>,
    path: Option<&Path>,
) -> Result<ShellIdentity, ShellError> {
    let mut identity = shell_identity_from_names(parsing_name, || path.map(Path::to_owned))?;
    if let ShellIdentity::FileSystem {
        path,
        volume_id,
        file_id,
    } = &mut identity
        && let Some((volume, file)) = stable_file_identity(path)
    {
        *volume_id = Some(volume);
        *file_id = Some(file);
    }
    Ok(identity)
}

fn shell_entry_with_identity(
    item: &IShellItem,
    identity: ShellIdentity,
    display_name: String,
    path: Option<&Path>,
) -> ShellEntry {
    let attribute_mask = SFGAO_FOLDER
        | SFGAO_FILESYSTEM
        | SFGAO_LINK
        | SFGAO_HIDDEN
        | SFGAO_CANRENAME
        | SFGAO_CANDELETE;
    let raw_attributes =
        unsafe { item.GetAttributes(attribute_mask) }.map_or(0, |attributes| attributes.0);
    shell_entry_from_attributes(identity, display_name, path, raw_attributes)
}

pub(crate) fn shell_item_path(item: &IShellItem) -> Option<PathBuf> {
    shell_item_name(item, SIGDN_FILESYSPATH)
        .ok()
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

pub(crate) fn shell_identity_from_names(
    parsing_name: Result<OsString, ShellError>,
    file_system_path: impl FnOnce() -> Option<PathBuf>,
) -> Result<ShellIdentity, ShellError> {
    // Known-folder desktop objects can have distinct icons and verbs even
    // when the Shell also exposes the path of their underlying directory.
    if !parsing_name.as_ref().is_ok_and(|name| {
        name.encode_wide().take(3).eq("::{".encode_utf16())
    })
        && let Some(path) = file_system_path()
    {
        return Ok(ShellIdentity::from_path(path));
    }
    let parsing_name = parsing_name?.into_string().map_err(|_| {
        windows::core::Error::new(
            windows::Win32::Foundation::E_INVALIDARG,
            "Shell namespace parsing name is not valid Unicode",
        )
    })?;
    Ok(ShellIdentity::Namespace { parsing_name })
}

pub(crate) fn shell_entry_from_attributes(
    identity: ShellIdentity,
    display_name: String,
    path: Option<&Path>,
    raw_attributes: u32,
) -> ShellEntry {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_SYSTEM;
    let metadata = path.and_then(|path| fs::metadata(path).ok());
    let path_is_link = path.is_some_and(|path| {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
    });
    let attributes = ShellAttributes {
        folder: raw_attributes & SFGAO_FOLDER.0 != 0
            || metadata.as_ref().is_some_and(fs::Metadata::is_dir),
        filesystem_directory: metadata.as_ref().map(fs::Metadata::is_dir),
        file_system: raw_attributes & SFGAO_FILESYSTEM.0 != 0 || path.is_some(),
        link: raw_attributes & SFGAO_LINK.0 != 0 || path_is_link,
        hidden: raw_attributes & SFGAO_HIDDEN.0 != 0,
        system: metadata.as_ref().is_some_and(|value| value.file_attributes() & FILE_ATTRIBUTE_SYSTEM != 0),
        can_rename: raw_attributes & SFGAO_CANRENAME.0 != 0,
        can_delete: raw_attributes & SFGAO_CANDELETE.0 != 0,
    };
    let size = metadata
        .as_ref()
        .filter(|value| value.is_file())
        .map(fs::Metadata::len);
    let created = metadata.as_ref().and_then(|metadata| metadata.created().ok());
    let modified = metadata.and_then(|metadata| metadata.modified().ok());
    ShellEntry {
        identity,
        display_name,
        attributes,
        created,
        modified,
        size,
    }
}

pub(crate) fn stable_file_identity(path: &Path) -> Option<(u64, u128)> {
    let file = OpenOptions::new()
        .access_mode(0)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        // The desktop entry owns the identity, including a dangling link.
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    const FILE_ID_INFO_SIZE: u32 = {
        assert!(size_of::<FILE_ID_INFO>() <= u32::MAX as usize);
        #[allow(clippy::cast_possible_truncation)]
        {
            size_of::<FILE_ID_INFO>() as u32
        }
    };
    let mut info = FILE_ID_INFO::default();
    let succeeded = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&raw mut info).cast(),
            FILE_ID_INFO_SIZE,
        )
    };
    (succeeded != 0).then(|| {
        (
            info.VolumeSerialNumber,
            u128::from_le_bytes(info.FileId.Identifier),
        )
    })
}

pub(crate) fn shell_item_name(
    item: &IShellItem,
    kind: windows::Win32::UI::Shell::SIGDN,
) -> Result<OsString, ShellError> {
    let raw = unsafe { TaskMemWide::new(item.GetDisplayName(kind)?)? };
    Ok(OsString::from_wide(raw.as_wide()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_parsing_names_keep_filesystem_and_namespace_targets_distinct() {
        for (input, expected) in [
            (r"\\?\C:\", r"C:\"),
            (r"\\?\C:\面板 1\foo.txt", r"C:\面板 1\foo.txt"),
            (r"\\?\UNC\server\share\文件", r"\\server\share\文件"),
            ("C:/example/bar.txt", r"C:\example\bar.txt"),
        ] {
            assert_eq!(parsing_path(Path::new(input)).as_os_str(), expected);
        }
        for name in [
            r"\\?\C:", r"\\?\C:\file.", r"\\?\C:\a \b", r"\\?\C:\a\..\b",
            r"\\?\C:\cOn.log", r"\\?\C:\LPT²", r"\\?\C:\COM1 .log", r"\\?\C:\file:stream",
            r"\\?\UNC\server\share\item.", r"\\?\Volume{data}\file", r"\\.\pipe\fixture",
            "shell:AppsFolder", "::{645FF040-5081-101B-9F08-00AA002F954E}",
        ] {
            assert_eq!(parsing_path(Path::new(name)).as_os_str(), name);
        }
    }

    #[test]
    fn desktop_namespace_provides_stable_shell_identities() {
        let _apartment = crate::ShellApartment::initialize_sta().unwrap();
        let items = enumerate_shell_folder(0, |item| Ok(shell_entry(item).ok())).unwrap();
        assert!(!items.is_empty());
        let keys: std::collections::HashSet<_> =
            items.iter().map(|item| item.identity.persistent_key()).collect();
        assert_eq!(keys.len(), items.len());
        assert!(items.iter().all(|item| !item.display_name.is_empty()));
    }

    #[test]
    fn null_pidl_is_rejected_before_reading_its_size() {
        assert!(matches!(unsafe { Pidl::new(ptr::null_mut()) }, Err(error)
            if error.code() == windows::Win32::Foundation::E_POINTER));
    }

    #[test]
    fn desktop_namespace_identity_takes_precedence_over_its_file_system_path() {
        let parsing_name = "::{59031A47-3F72-44A7-89C5-5595FE6B30EE}".to_owned();
        let identity = shell_identity_from_names(Ok(parsing_name.clone().into()), || {
            Some(PathBuf::from(r"C:\Users\Test"))
        })
        .unwrap();
        assert_eq!(identity, ShellIdentity::Namespace { parsing_name });
    }

    #[test]
    fn filesystem_identity_preserves_unpaired_surrogates() {
        let path = PathBuf::from(r"C:\Desktop").join(OsString::from_wide(&[0xd800]));
        let identity = shell_identity_from_names(Ok(path.as_os_str().to_os_string()), || {
            Some(path.clone())
        }).unwrap();
        assert_eq!(identity.file_system_path(), Some(path.as_path()));
    }
}
