//! Convert Shell and extension graphics to premultiplied BGRA on their owning STA.
//! The only cross-request cache contains small, versioned package resources.
use super::{MenuBitmap, resolve_indirect_string};
use crate::file_command::shell_item;
use luciddesk_core::ShellIdentity;
use std::{

    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Graphics::{
            Gdi::{BITMAP, GetObjectW, HBITMAP, HGDIOBJ, HPALETTE},
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource,
                IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
                WICBitmapPaletteTypeCustom, WICBitmapUsePremultipliedAlpha, WICDecodeMetadataCacheOnLoad,
            },
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::{
            Controls::IImageList,
            Shell::{
                SHDefExtractIconW, SHFILEINFOW, SHGFI_FLAGS, SHGFI_ICON, SHGFI_PIDL,
                SHGFI_SMALLICON, SHGFI_SYSICONINDEX, SHGSI_FLAGS, SHGetFileInfoW,
                SHGetImageList, SHGetStockIconInfo, SHIL_LARGE,
                SHSTOCKICONID, SHSTOCKICONINFO,
            },
            WindowsAndMessaging::HICON,
        },
    },
    core::{HSTRING, Interface, Owned, PCWSTR},
};

// SHSTOCKICONID / SHGSI flags from shellapi.h
const SIID_SHIELD: SHSTOCKICONID = SHSTOCKICONID(77);
const SHGSI_ICON_FLAG: SHGSI_FLAGS = SHGSI_FLAGS(0x0000_0100);
const SHGSI_SMALLICON_FLAG: SHGSI_FLAGS = SHGSI_FLAGS(0x0000_0001);

/// Use a source large enough for a 16 DIP slot on high-DPI monitors.
pub(super) fn extract_item_icon(identity: &ShellIdentity) -> Option<MenuBitmap> {
    unsafe {
        let item = shell_item(identity).ok()?;
        let pidl = windows::checked::Pidl::from_item(&item).ok()?;
        // Request the item's base system image list index WITHOUT link overlay
        // so `.lnk` shortcuts show the clean app icon without the shortcut arrow.
        let mut sfi = SHFILEINFOW::default();
        let ok = SHGetFileInfoW(
            PCWSTR(pidl.as_ptr().cast()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&raw mut sfi),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_SYSICONINDEX,
        );
        let _icon = Owned::new(sfi.hIcon);
        if ok != 0
            && let Ok(list) = SHGetImageList::<IImageList>(SHIL_LARGE.cast_signed())
            && let Ok(icon) = list.GetIcon(sfi.iIcon, 0)
        {
            return hicon_to_bgra(&Owned::new(icon));
        }
        // Fallback when SHGetImageList is unavailable.
        let mut sfi_icon = SHFILEINFOW::default();
        let flags: SHGFI_FLAGS = SHGFI_PIDL | SHGFI_ICON | SHGFI_SMALLICON;
        let ok = SHGetFileInfoW(
            PCWSTR(pidl.as_ptr().cast()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&raw mut sfi_icon),
            size_of::<SHFILEINFOW>() as u32,
            flags,
        );
        let icon = Owned::new(sfi_icon.hIcon);
        if ok == 0 || icon.is_invalid() {
            return None;
        }
        hicon_to_bgra(&icon)
    }
}

/// Extracts Windows' real colored UAC shield icon (`SIID_SHIELD`) for `Run as administrator`.
pub(super) fn extract_uac_shield_icon() -> Option<MenuBitmap> {
    unsafe {
        let mut info = SHSTOCKICONINFO {
            cbSize: size_of::<SHSTOCKICONINFO>() as u32,
            ..Default::default()
        };
        if SHGetStockIconInfo(
            SIID_SHIELD,
            SHGSI_ICON_FLAG | SHGSI_SMALLICON_FLAG,
            &raw mut info,
        )
        .is_err()
            || info.hIcon.is_invalid()
        {
            return None;
        }
        hicon_to_bgra(&Owned::new(info.hIcon))
    }
}

pub(super) fn extract_hbitmap_bgra(hbmp: HBITMAP) -> Option<MenuBitmap> {
    // GDI can sign-extend a valid 32-bit handle. Only discard the reserved
    // HBMMENU values (including CALLBACK = -1) and NULL.
    if matches!(hbmp.0 as isize, -1..=12) {
        return None;
    }
    let mut bm = BITMAP::default();
    let got = unsafe {
        GetObjectW(
            HGDIOBJ(hbmp.0),
            size_of::<BITMAP>() as i32,
            Some((&raw mut bm).cast()),
        )
    };
    if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 || bm.bmWidth > 256 || bm.bmHeight > 256 {
        return None;
    }
    // Validate dimensions before asking WIC to copy an extension's borrowed bitmap.
    // Keep the original samples until we can distinguish straight and associated alpha.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let source = factory.CreateBitmapFromHBITMAP(hbmp, HPALETTE::default(), WICBitmapUsePremultipliedAlpha).ok()?;
        let mut image = wic_pixels(&factory, &source.cast().ok()?, 256)?;
        normalize_bgra_alpha(&mut image.bgra, bm.bmBitsPixel < 32);
        Some(image)
    }
}

fn normalize_bgra_alpha(bgra: &mut [u8], force_opaque: bool) {
    let (pixels, _) = bgra.as_chunks_mut::<4>();
    if force_opaque || pixels.iter().all(|p| p[3] == 0) {
        for pixel in pixels {
            pixel[3] = 255;
        }
        return;
    }
    // A channel above alpha proves that this bitmap has straight alpha.
    if pixels.iter().any(|[b, g, r, a]| b > a || g > a || r > a) {
        for [b, g, r, a] in pixels {
            let alpha = u16::from(*a);
            for channel in [b, g, r] {
                *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
    }
}

// Only cache decoded pixels from an extension's own installation. GetIcon
// still runs for each selection. A different path, resource index or file
// stamp misses the cache. The apartment drops the entire cache when it exits.
const PACKAGE_ICON_LIMIT: usize = 32;
type IconKey = (PathBuf, Option<i32>, std::time::SystemTime);
thread_local! {
    static PACKAGE_ICONS: std::cell::RefCell<std::collections::VecDeque<(IconKey, MenuBitmap)>> =
        const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
}

fn package_icon(key: IconKey, decode: impl FnOnce() -> Option<MenuBitmap>) -> Option<MenuBitmap> {
    if let Some(hit) = PACKAGE_ICONS.with_borrow(|icons| {
        icons
            .iter()
            .find(|(old, _)| *old == key)
            .map(|(_, bitmap)| bitmap.clone())
    }) {
        return Some(hit);
    }
    // Never hold the cache borrow across a Shell call. Limit the payload to
    // 128 KiB even if an icon provider ignores the requested size.
    let bitmap = decode()?;
    if bitmap.bgra.len() <= 32 * 32 * 4 {
        PACKAGE_ICONS.with_borrow_mut(|icons| {
            if icons.len() == PACKAGE_ICON_LIMIT {
                icons.pop_front();
            }
            icons.push_back((key, bitmap.clone()));
        });
    }
    Some(bitmap)
}

pub(super) fn load_icon_location_bgra(
    spec: &str,
    package_root: Option<&Path>,
) -> Option<MenuBitmap> {
    let resource;
    let spec = if spec.trim().starts_with("@{") {
        resource = resolve_indirect_string(spec)?;
        resource.as_str()
    } else {
        spec
    };
    // Unpackaged share providers return file://C:\... or file:///C:/...
    let spec = spec
        .strip_prefix("file:///")
        .or_else(|| spec.strip_prefix("file://"))
        .unwrap_or(spec);
    let cleaned = spec.trim().trim_start_matches('@').trim();
    if cleaned.is_empty() || cleaned.to_ascii_lowercase().starts_with("ms-resource:") {
        return None;
    }
    let (raw_path, index) = split_icon_spec(cleaned);
    let normalized = raw_path.replace('/', "\\");
    let path_obj = Path::new(&normalized);
    let resolved: PathBuf = if path_obj.is_absolute() {
        path_obj.to_path_buf()
    } else if let Some(root) = package_root {
        let candidate = root.join(path_obj);
        if candidate.exists() {
            candidate
        } else {
            PathBuf::from(&normalized)
        }
    } else {
        PathBuf::from(&normalized)
    };

    if package_root.is_some_and(|root| resolved.starts_with(root))
        && !resolved
            .components()
            .any(|part| part == std::path::Component::ParentDir)
        && let Ok(modified) = resolved.metadata().and_then(|meta| meta.modified())
    {
        return package_icon((resolved.clone(), index, modified), || {
            decode_icon(&resolved, index)
        });
    }
    decode_icon(&resolved, index)
}

fn decode_icon(resolved: &Path, index: Option<i32>) -> Option<MenuBitmap> {
    // Direct image files (.png, .bmp, .jpg, .jpeg) without resource index -> decode via WIC
    if index.is_none()
        && let Some(ext) = resolved.extension().and_then(|e| e.to_str())
        && matches!(
            ext.to_ascii_lowercase().as_str(),
            "png" | "bmp" | "jpg" | "jpeg"
        )
        && let Some(bitmap) = load_image_file_bgra(resolved)
    {
        return Some(bitmap);
    }

    let wide = windows_sys::wide(resolved);
    let mut hicon = Owned::<HICON>::default();
    let hr = unsafe {
        SHDefExtractIconW(
            PCWSTR(wide.as_ptr()),
            index.unwrap_or(0),
            0,
            Some(&raw mut *hicon),
            None,
            32,
        )
    };
    if hr.is_err() || hicon.is_invalid() {
        return None;
    }
    hicon_to_bgra(&hicon)
}

fn split_icon_spec(spec: &str) -> (&str, Option<i32>) {
    if let Some((left, right)) = spec.rsplit_once(',')
        && let Ok(index) = right.trim().parse::<i32>()
    {
        return (left.trim().trim_matches('"'), Some(index));
    }
    (spec.trim().trim_matches('"'), None)
}

fn hicon_to_bgra(icon: &Owned<HICON>) -> Option<MenuBitmap> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let bitmap = factory.CreateBitmapFromHICON(**icon).ok()?;
        wic_source_to_bgra(&factory, &bitmap.cast().ok()?)
    }
}

fn load_image_file_bgra(path: &Path) -> Option<MenuBitmap> {
    const GENERIC_READ_ACCESS: u32 = 0x8000_0000;
    let wide = HSTRING::from(path.as_os_str());
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = factory
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_ACCESS_RIGHTS(GENERIC_READ_ACCESS),
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        wic_source_to_bgra(&factory, &frame.cast().ok()?)
    }
}

fn wic_source_to_bgra(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
) -> Option<MenuBitmap> {
    wic_pixels(factory, source, 32)
}

fn wic_pixels(factory: &IWICImagingFactory, source: &IWICBitmapSource, max_dim: u32) -> Option<MenuBitmap> {
    unsafe {
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                source,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let (mut width, mut height) = (0u32, 0u32);
        converter.GetSize(&raw mut width, &raw mut height).ok()?;
        if width == 0 || height == 0 {
            return None;
        }
        let final_source: IWICBitmapSource = if width > max_dim || height > max_dim {
            let edge = width.max(height);
            width = ((u64::from(width) * u64::from(max_dim) + u64::from(edge) / 2)
                / u64::from(edge))
            .max(1) as u32;
            height = ((u64::from(height) * u64::from(max_dim) + u64::from(edge) / 2)
                / u64::from(edge))
            .max(1) as u32;
            let scaler = factory.CreateBitmapScaler().ok()?;
            scaler
                .Initialize(&converter, width, height, WICBitmapInterpolationModeFant)
                .ok()?;
            scaler.cast().ok()?
        } else {
            converter.cast().ok()?
        };
        let stride = width.checked_mul(4)?;
        let size = stride.checked_mul(height)? as usize;
        let mut bgra = vec![0u8; size];
        final_source
            .CopyPixels(std::ptr::null(), stride, &mut bgra)
            .ok()?;
        Some(MenuBitmap {
            width,
            height,
            bgra,
        })
    }
}

#[test]
fn menu_bitmap_preserves_native_size_orientation_and_alpha() {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut dib = windows::checked::DibSection::new(1, 40).unwrap();
    for (first, expected) in [(0x8080_0000, 0x8080_0000u32), (0x80ff_0000, 0x8080_0000), (0x00ff_0000, 0xffff_0000)] {
        dib.pixels()[0] = first;
        dib.pixels()[39] = if first >> 24 == 0 { 0x0000_00ff } else { 0xff00_00ff };
        let icon = extract_hbitmap_bgra(dib.handle()).unwrap();
        assert_eq!((icon.width, icon.height), (1, 40));
        assert_eq!(icon.bgra[..4], expected.to_le_bytes());
        assert_eq!(icon.bgra[156..], [255, 0, 0, 255]);
    }
    if initialized.is_ok() { unsafe { CoUninitialize(); } }
}
