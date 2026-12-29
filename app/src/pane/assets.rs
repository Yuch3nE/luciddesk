use luciddesk_core::ShellIdentity;
use windows::Win32::Foundation::{E_INVALIDARG, SIZE};
use windows::Win32::Graphics::Gdi::HPALETTE;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, IWICBitmapSource, IWICImagingFactory, WICBitmapUsePremultipliedAlpha,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK,
};
use windows::core::{Interface, Owned, PCWSTR};

#[derive(Clone, Debug)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl Pixels {
    pub(super) fn icon_dimensions(&self, extent: f32) -> (u32, u32) {
        let ratio = extent / self.width.max(self.height).max(1) as f32;
        let scaled = |side: u32| (side as f32 * ratio).round().max(1.0) as u32;
        (scaled(self.width), scaled(self.height))
    }
}

/// Windows Shell parsing name for the virtual Recycle Bin, not a filesystem path.
/// Its CLSID is fixed across Windows versions, display languages, and architectures.
pub(super) const RECYCLE_BIN_PARSING_NAME: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

/// Folder cache entries can be smaller than the nearest Shell thumbnail size.
pub(super) fn load_folder(identity: &ShellIdentity, edge: i32) -> windows::core::Result<Pixels> {
    let request = icon_resolution(edge as f32);
    fit_pixels(load_shell(identity, request)?, edge.max(1) as u32)
}

/// Keep requesting detailed Shell artwork for small desktop cells. Scale the
/// original once on the loader STA so the UI can upload the retained pixels directly.
pub(super) fn load_desktop(identity: &ShellIdentity, edge: u32) -> windows::core::Result<Pixels> {
    let request = icon_resolution(edge as f32).max(128);
    fit_pixels(load_shell(identity, request)?, edge)
}

/// Limit the long edge after Shell's jumbo/padding checks, without upscaling.
fn fit_pixels(pixels: Pixels, limit: u32) -> windows::core::Result<Pixels> {
    let edge = pixels.width.max(pixels.height);
    if edge <= limit { return Ok(pixels); }
    let scaled = |length| ((u64::from(length) * u64::from(limit) + u64::from(edge) / 2)
        / u64::from(edge)).max(1) as u32;
    Ok(super::scaled_icons::Scaler::default()
        .resample(&pixels, scaled(pixels.width), scaled(pixels.height))?
        .into_owned())
}

pub(super) fn icon_resolution(physical_size: f32) -> i32 {
    [64, 96, 128, 192, 256].into_iter().find(|size| *size as f32 >= physical_size).unwrap_or(256)
}

fn load_shell(identity: &ShellIdentity, size: i32) -> windows::core::Result<Pixels> {
    let name = match identity {
        ShellIdentity::FileSystem { path, .. } => path.to_string_lossy().into_owned(),
        ShellIdentity::Namespace { parsing_name } => parsing_name.clone(),
    };
    if name.eq_ignore_ascii_case(RECYCLE_BIN_PARSING_NAME) {
        return recycle_icon(size);
    }
    let name = windows_sys::wide(&name);
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None)?;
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
// Query all drives on the existing notification worker and extract the explicit
// stock state at the requested resolution, bypassing that dynamic image cache.
fn recycle_icon(size: i32) -> windows::core::Result<Pixels> {
    use windows::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};
    let mut info = SHQUERYRBINFO {
        cbSize: size_of::<SHQUERYRBINFO>() as u32,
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
        cbSize: size_of::<SHSTOCKICONINFO>() as u32,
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
            size.clamp(1, 65535) as u32,
        )
        .ok()?;
        icon_pixels(*icon)
    }
}

// Request the shortcut's own base icon, without an overlay. This preserves custom
// shortcut icons while hiding the arrow in LucidDesk only.
#[allow(clippy::wildcard_imports)]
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
            Default::default(),
            Some(&raw mut info),
            size_of::<SHFILEINFOW>() as u32,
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
                && pixels.data.chunks_exact(4).any(|pixel| pixel[3] != 0)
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
    for (index, pixel) in pixels.data.chunks_exact(4).enumerate() {
        if pixel[3] == 0 {
            continue;
        }
        visible = true;
        let x = index as u32 % pixels.width;
        let y = index as u32 / pixels.width;
        if x >= pixels.width / 2 || y >= pixels.height / 2 {
            return false;
        }
    }
    visible
}

#[cfg(test)]
mod padding_tests {
    #[test]
    fn wic_resample_fills_every_pixel_in_the_output_buffer() {
        let _apartment = crate::pane::test_support::apartment();
        let pixel = [17, 34, 51, 255];
        let source = super::Pixels {
            width: 2,
            height: 2,
            data: pixel.repeat(4),
        };
        let resized = crate::pane::scaled_icons::Scaler::default().resample(&source, 3, 3).unwrap();
        assert_eq!((resized.width, resized.height), (3, 3));
        assert_eq!(resized.data, pixel.repeat(9));
    }

    use super::*;

    #[test]
    fn decoded_pixels_keep_aspect_ratio_and_respect_the_physical_resolution() {
        let _sta = crate::pane::test_support::apartment();
        let source = Pixels { width: 256, height: 192, data: [28, 45, 55, 80].repeat(256 * 192) };
        for (physical, expected) in [(48.0, 64), (72.0, 96), (128.0, 128), (144.0, 192), (256.0, 256)] {
            let resolution = icon_resolution(physical);
            assert_eq!(resolution, expected);
            let pixels = fit_pixels(source.clone(), resolution as u32).unwrap();
            assert_eq!((pixels.width, pixels.height), (expected as u32, expected as u32 * 3 / 4));
            assert!(pixels.data.chunks_exact(4).all(|pixel| pixel[..3].iter().all(|&c| c <= pixel[3])));
        }
        let address = source.data.as_ptr();
        assert_eq!(fit_pixels(source, 256).unwrap().data.as_ptr(), address);
    }

    #[test]
    fn retained_pixels_upload_without_a_second_scaled_copy() {
        use std::sync::Arc;
        let _sta = crate::pane::test_support::apartment();
        let mut scaler = crate::pane::scaled_icons::Scaler::default();
        let original = Pixels { width: 256, height: 256, data: [10, 40, 80, 128].repeat(256 * 256) };
        for edge in [30, 48, 72, 84, 144] {
            let pixels = Arc::new(fit_pixels(original.clone(), edge).unwrap());
            assert_eq!(pixels.data.len(), (edge * edge * 4) as usize);
            assert!(Arc::ptr_eq(&pixels, &scaler.cached(&pixels, edge, edge).unwrap()));
        }
        let identity = ShellIdentity::FileSystem {
            path: std::env::current_exe().unwrap(), volume_id: None, file_id: None,
        };
        let icon = load_folder(&identity, 30).unwrap();
        assert!(!icon.data.is_empty() && icon.width.max(icon.height) <= 30);
    }

    #[test]
    fn recycle_states_have_distinct_high_resolution_pixels() {
        let _sta = crate::pane::test_support::apartment();
        let empty = recycle_state_icon(false, 128).unwrap();
        let full = recycle_state_icon(true, 128).unwrap();
        assert_eq!((empty.width, empty.height), (128, 128));
        assert_eq!((full.width, full.height), (128, 128));
        assert_ne!(empty.data, full.data);
        assert!(empty.data.chunks_exact(4).any(|pixel| pixel[3] == 0));
        assert!(full.data.chunks_exact(4).any(|pixel| pixel[3] == 255));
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

#[cfg(test)]
pub const UI_FONT: &str = "Microsoft YaHei UI";

pub fn use_ui_font(font: &mut windows_sys::Win32::Graphics::Gdi::LOGFONTW) {
    font.lfFaceName.fill(0);
    for (out, unit) in font.lfFaceName.iter_mut().zip(super::fonts::family().encode_utf16()) {
        *out = unit;
    }
}

static FONT_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub(super) fn font_revision() -> u64 { FONT_REVISION.load(std::sync::atomic::Ordering::Relaxed) }
static FONT_SIZE: std::sync::Mutex<Option<f32>> = std::sync::Mutex::new(None);

pub(super) fn invalidate_font() {
    *FONT_SIZE.lock().unwrap() = None;
    FONT_REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub(super) fn with_font<T>(read: impl FnOnce(&str, f32) -> T) -> T {
    let size = *FONT_SIZE.lock().unwrap().get_or_insert_with(system_font_size);
    super::fonts::with_family(|family| read(family, size))
}

pub fn font() -> (String, f32) {
    let size = *FONT_SIZE.lock().unwrap().get_or_insert_with(system_font_size);
    (super::fonts::family(), size)
}

fn system_font_size() -> f32 {
    use windows_sys::Win32::Graphics::Gdi::LOGFONTW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETICONTITLELOGFONT, SystemParametersInfoW,
    };
    let mut font = LOGFONTW::default();
    if unsafe {
        SystemParametersInfoW(
            SPI_GETICONTITLELOGFONT,
            size_of::<LOGFONTW>() as u32,
            (&raw mut font).cast(),
            0,
        )
    } != 0
    {
        let dpi = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem() }.max(96);
        #[allow(clippy::cast_precision_loss)]
        let size = (font.lfHeight.unsigned_abs() as f32 * 96.0 / dpi as f32).max(11.0);
        size
    } else {
        12.0
    }
}

// Ask the shortcut's icon handler for the requested size before falling back to
// fixed system-image-list sizes. No shortcut overlay is added by this path.
fn extract_link_icon(item: &IShellItem, size: i32) -> windows::core::Result<Pixels> {
    use windows::Win32::UI::{
        Shell::*,
        WindowsAndMessaging::HICON,
    };
    unsafe {
        let extractor: IExtractIconW = item.BindToHandler(None, &BHID_SFUIObject)?;
        let mut path = [0u16; 32768];
        let (mut index, mut flags) = (0, 0);
        extractor.GetIconLocation(
            0,
            &mut path,
            &raw mut index,
            &raw mut flags,
        )?;
        let mut icon = Owned::<HICON>::default();
        let result = extractor.Extract(
            PCWSTR(path.as_ptr()),
            index as u32,
            Some(&raw mut *icon),
            None,
            size as u32,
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
                    size as u32,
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

pub(super) fn icon_pixels(
    icon: windows::Win32::UI::WindowsAndMessaging::HICON,
) -> windows::core::Result<Pixels> {
    use windows::Win32::Graphics::Imaging::*;
    unsafe {
        let imaging: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap = imaging.CreateBitmapFromHICON(icon)?;
        let converter = imaging.CreateFormatConverter()?;
        converter.Initialize(
            &bitmap,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let (mut width, mut height) = (0, 0);
        converter.GetSize(&raw mut width, &raw mut height)?;
        let data = copy_pixels(&converter, width, height)?;
        Ok(Pixels {
            width,
            height,
            data,
        })
    }
}

pub(super) fn copy_pixels(
    source: &IWICBitmapSource,
    width: u32,
    height: u32,
) -> windows::core::Result<Vec<u8>> {
    let stride = width.checked_mul(4).ok_or(E_INVALIDARG)?;
    let size = stride.checked_mul(height).ok_or(E_INVALIDARG)?;
    let mut data = vec![0; size as usize];
    // Every caller supplies a 32-bit BGRA source and space for all its rows.
    unsafe { source.CopyPixels(std::ptr::null(), stride, &mut data)? };
    Ok(data)
}
