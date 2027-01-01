//! Windows Shell artwork and premultiplied pixel buffers.
//! Load images on a COM-initialized thread. Only the decoded CPU pixels
//! cross apartment boundaries.

mod pixels;
mod system;
pub use pixels::{PixelScaler, Pixels, copy_pixels, icon_pixels};
pub use system::{FileIconKind, FileIconSource, file_icon, shortcut_overlays};

use luciddesk_core::ShellIdentity;
use windows::Win32::Foundation::{E_INVALIDARG, SIZE};
use windows::Win32::Graphics::Gdi::HPALETTE;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, IWICImagingFactory, WICBitmapUsePremultipliedAlpha,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{IShellItem, IShellItemImageFactory, SIIGBF_BIGGERSIZEOK};
use windows::core::{Interface, Owned, PCWSTR};

/// Windows Shell parsing name for the virtual Recycle Bin, not a filesystem path.
/// Its CLSID is fixed across Windows versions, display languages, and architectures.
pub const RECYCLE_BIN_PARSING_NAME: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

/// Load an icon or thumbnail at the requested physical size. The Shell can
/// return larger artwork, so the caller controls the final cache resolution.
///
/// # Errors
/// Returns a Windows error for invalid sizes, inaccessible items or unavailable image data.
pub fn load_icon(identity: &ShellIdentity, size: i32) -> windows::core::Result<Pixels> {
    if !(1..=i32::from(u16::MAX)).contains(&size) {
        return Err(E_INVALIDARG.into());
    }
    if identity
        .activation_name()
        .eq_ignore_ascii_case(RECYCLE_BIN_PARSING_NAME)
    {
        return recycle_icon(size);
    }
    let item = crate::shell_item(identity)?;
    unsafe {
        if item
            .GetAttributes(windows::Win32::System::SystemServices::SFGAO_LINK)
            .is_ok_and(|a| a.0 != 0)
            && let Ok(pixels) = link_icon(&item, size)
        {
            return Ok(pixels);
        }
        // Folder previews and executable thumbnails can contain a baked-in
        // frame or an opaque background. Use their actual Shell icon instead.
        let icon_only = identity.file_system_path().is_some_and(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        }) || item
            .GetAttributes(windows::Win32::System::SystemServices::SFGAO_FOLDER)
            .is_ok_and(|attributes| attributes.0 != 0);
        if icon_only {
            return shell_icon(&item, size);
        }
        let factory: IShellItemImageFactory = item.cast()?;
        let bitmap =
            Owned::new(factory.GetImage(SIZE { cx: size, cy: size }, SIIGBF_BIGGERSIZEOK)?);
        let imaging: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let image = imaging.CreateBitmapFromHBITMAP(
            *bitmap,
            HPALETTE::default(),
            WICBitmapUsePremultipliedAlpha,
        )?;
        let (mut width, mut height) = (0, 0);
        image.GetSize(&raw mut width, &raw mut height)?;
        let data = copy_pixels(&image, width, height)?;
        Ok(Pixels {
            width,
            height,
            data,
        })
    }
}

// The namespace image factory may keep returning an empty-bin bitmap even when
// a fresh Shell query reports items (observed with files recycled from C:).
// Query all drives on the caller’s Shell thread and extract the explicit
// stock state at the requested resolution, bypassing that dynamic image cache.
fn recycle_icon(size: i32) -> windows::core::Result<Pixels> {
    use windows::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};
    let mut info = SHQUERYRBINFO {
        cbSize: u32::try_from(size_of::<SHQUERYRBINFO>()).expect("Shell structure fits DWORD"),
        ..Default::default()
    };
    unsafe {
        SHQueryRecycleBinW(PCWSTR::null(), &raw mut info)?;
    }
    // An empty file is still an item in the Recycle Bin.
    recycle_state_icon(info.i64NumItems > 0, size)
}

fn recycle_state_icon(full: bool, size: i32) -> windows::core::Result<Pixels> {
    use windows::Win32::UI::{
        Shell::{
            SHDefExtractIconW, SHGSI_ICONLOCATION, SHGetStockIconInfo, SHSTOCKICONINFO,
            SIID_RECYCLER, SIID_RECYCLERFULL,
        },
        WindowsAndMessaging::HICON,
    };
    let mut info = SHSTOCKICONINFO {
        cbSize: u32::try_from(size_of::<SHSTOCKICONINFO>()).expect("Shell structure fits DWORD"),
        ..Default::default()
    };
    unsafe {
        SHGetStockIconInfo(
            if full {
                SIID_RECYCLERFULL
            } else {
                SIID_RECYCLER
            },
            SHGSI_ICONLOCATION,
            &raw mut info,
        )?;
        let mut icon = Owned::<HICON>::default();
        SHDefExtractIconW(
            PCWSTR(info.szPath.as_ptr()),
            info.iIcon,
            0,
            Some(&raw mut *icon),
            None,
            size.cast_unsigned(),
        )
        .ok()?;
        icon_pixels(*icon)
    }
}

// Cache the shortcut's own icon. The optional arrow is drawn separately so
// changing the preference never requires extracting custom icons again.
fn link_icon(item: &IShellItem, size: i32) -> windows::core::Result<Pixels> {
    if let Ok(pixels) = extract_link_icon(item, size) {
        return Ok(pixels);
    }
    shell_icon(item, size)
}

#[allow(clippy::wildcard_imports)]
fn shell_icon(item: &IShellItem, size: i32) -> windows::core::Result<Pixels> {
    use windows::Win32::UI::{Controls::IImageList, Shell::*};
    unsafe {
        let pidl = windows::checked::Pidl::from_item(item)?;
        let mut info = SHFILEINFOW::default();
        let result = SHGetFileInfoW(
            PCWSTR(pidl.as_ptr().cast()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES::default(),
            Some(&raw mut info),
            u32::try_from(size_of::<SHFILEINFOW>()).expect("Shell structure fits DWORD"),
            SHGFI_PIDL | SHGFI_SYSICONINDEX,
        );
        let _icon = Owned::new(info.hIcon);
        if result == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let mut lists = Vec::new();
        for kind in [SHIL_SMALL, SHIL_LARGE, SHIL_EXTRALARGE, SHIL_JUMBO] {
            if let Ok(list) = SHGetImageList::<IImageList>(kind.cast_signed()) {
                let (mut w, mut h) = (0, 0);
                if list.GetIconSize(&raw mut w, &raw mut h).is_ok() {
                    lists.push((w, list));
                }
            }
        }
        lists.sort_by_key(|(w, _)| {
            if *w >= size {
                (0, *w - size)
            } else {
                (1, size - *w)
            }
        });
        for (_, list) in lists {
            let Ok(icon) = list.GetIcon(info.iIcon, 0) else {
                continue;
            };
            let icon = Owned::new(icon);
            if let Ok(pixels) = icon_pixels(*icon)
                && pixels
                    .data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[3] != 0)
                && !is_padded_jumbo(&pixels)
            {
                return Ok(pixels);
            }
        }
        Err(windows::core::Error::from_hresult(
            windows::Win32::Foundation::E_FAIL,
        ))
    }
}

// Shell can put a legacy icon in the upper-left of a jumbo slot instead of
// providing high-resolution artwork. Reject that slot and use the next list;
// do not crop normal centered artwork or its intentional transparent margins.
fn is_padded_jumbo(pixels: &Pixels) -> bool {
    if pixels.width < 256 || pixels.height < 256 {
        return false;
    }
    let mut visible = false;
    for (index, pixel) in pixels.data.as_chunks::<4>().0.iter().enumerate() {
        if pixel[3] == 0 {
            continue;
        }
        visible = true;
        let x = index % pixels.width as usize;
        let y = index / pixels.width as usize;
        if x >= pixels.width as usize / 2 || y >= pixels.height as usize / 2 {
            return false;
        }
    }
    visible
}

// Ask the shortcut's icon handler for the requested size before falling back to
// fixed system-image-list sizes. No shortcut overlay is added by this path.
#[allow(clippy::wildcard_imports)]
fn extract_link_icon(item: &IShellItem, size: i32) -> windows::core::Result<Pixels> {
    use windows::Win32::UI::{Shell::*, WindowsAndMessaging::HICON};
    unsafe {
        let extractor: IExtractIconW = item.BindToHandler(None, &BHID_SFUIObject)?;
        let mut path = vec![0u16; 32768];
        let (mut index, mut flags) = (0, 0);
        extractor.GetIconLocation(0, &mut path, &raw mut index, &raw mut flags)?;
        let mut icon = Owned::<HICON>::default();
        let result = extractor.Extract(
            PCWSTR(path.as_ptr()),
            index.cast_unsigned(),
            Some(&raw mut *icon),
            None,
            size.cast_unsigned(),
        );
        if result.is_err() || icon.is_invalid() {
            icon = Owned::default();
            if flags & GIL_NOTFILENAME == 0 {
                SHDefExtractIconW(
                    PCWSTR(path.as_ptr()),
                    index,
                    0,
                    Some(&raw mut *icon),
                    None,
                    size.cast_unsigned(),
                )
                .ok()?;
            }
        }
        if icon.is_invalid() {
            return Err(windows::core::Error::from_hresult(
                windows::Win32::Foundation::E_FAIL,
            ));
        }
        icon_pixels(*icon)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_request_sizes_are_rejected_before_resolving_an_item() {
        let item = ShellIdentity::FileSystem {
            path: std::path::PathBuf::new(),
            volume_id: None,
            file_id: None,
        };
        for size in [i32::MIN, 0, 65536, i32::MAX] {
            assert_eq!(load_icon(&item, size).unwrap_err().code(), E_INVALIDARG);
        }
    }

    #[test]
    fn recycle_states_have_distinct_high_resolution_pixels() {
        let _sta = crate::ShellApartment::initialize_sta().unwrap();
        let empty = recycle_state_icon(false, 128).unwrap();
        let full = recycle_state_icon(true, 128).unwrap();
        assert_eq!((empty.width, empty.height), (128, 128));
        assert_eq!((full.width, full.height), (128, 128));
        assert_ne!(empty.data, full.data);
        assert!(
            empty
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] == 0)
        );
        assert!(
            full.data
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] == 255)
        );
    }

    fn image(size: u32, start: u32, end: u32) -> Pixels {
        let mut pixels = Pixels {
            width: size,
            height: size,
            data: vec![0; (size * size * 4) as usize],
        };
        for y in start..end {
            for x in start..end {
                pixels.data[((y * size + x) * 4 + 3) as usize] = 255;
            }
        }
        pixels
    }

    #[test]
    fn rejects_legacy_icon_in_jumbo_slot_without_cropping_centered_artwork() {
        assert!(is_padded_jumbo(&image(256, 2, 48)));
        assert!(!is_padded_jumbo(&image(256, 8, 248)));
        assert!(!is_padded_jumbo(&image(256, 104, 152)));
        assert!(!is_padded_jumbo(&image(48, 2, 46)));
        assert!(!is_padded_jumbo(&image(256, 0, 0)));
    }
}
