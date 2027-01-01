//! Application icon resolution, retained size and UI font preferences.
use luciddesk_core::ShellIdentity;
pub(super) use luciddesk_shell::icons::Pixels;
use luciddesk_shell::icons::{PixelScaler, load_icon};

/// Folder cache entries can be smaller than the nearest Shell thumbnail size.
pub(super) fn load_folder(identity: &ShellIdentity, edge: i32) -> windows::core::Result<Pixels> {
    let request = icon_resolution(edge as f32);
    fit_pixels(load_icon(identity, request)?, edge.max(1) as u32)
}

/// Keep requesting detailed Shell artwork for small desktop cells. Scale the
/// original once on the loader STA so the UI can upload the retained pixels directly.
pub(super) fn load_desktop(identity: &ShellIdentity, edge: u32) -> windows::core::Result<Pixels> {
    let request = icon_resolution(edge as f32).max(128);
    fit_pixels(load_icon(identity, request)?, edge)
}

/// Limit the long edge after Shell's jumbo/padding checks, without upscaling.
fn fit_pixels(pixels: Pixels, limit: u32) -> windows::core::Result<Pixels> {
    let edge = pixels.width.max(pixels.height);
    if edge <= limit {
        return Ok(pixels);
    }
    let scaled = |length| {
        ((u64::from(length) * u64::from(limit) + u64::from(edge) / 2) / u64::from(edge)).max(1)
            as u32
    };
    Ok(PixelScaler::default()
        .resample(&pixels, scaled(pixels.width), scaled(pixels.height))?
        .into_owned())
}

pub(super) fn icon_resolution(physical_size: f32) -> i32 {
    [64, 96, 128, 192, 256]
        .into_iter()
        .find(|size| *size as f32 >= physical_size)
        .unwrap_or(256)
}

#[cfg(test)]
pub const UI_FONT: &str = "Microsoft YaHei UI";

pub fn use_ui_font(font: &mut windows_sys::Win32::Graphics::Gdi::LOGFONTW) {
    font.lfFaceName.fill(0);
    for (out, unit) in font
        .lfFaceName
        .iter_mut()
        .zip(super::fonts::family().encode_utf16())
    {
        *out = unit;
    }
}

static FONT_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub(super) fn font_revision() -> u64 {
    FONT_REVISION.load(std::sync::atomic::Ordering::Relaxed)
}
static FONT_SIZE: std::sync::Mutex<Option<f32>> = std::sync::Mutex::new(None);

pub(super) fn invalidate_font() {
    *FONT_SIZE.lock().unwrap() = None;
    FONT_REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub(super) fn with_font<T>(read: impl FnOnce(&str, f32) -> T) -> T {
    let size = *FONT_SIZE
        .lock()
        .unwrap()
        .get_or_insert_with(system_font_size);
    super::fonts::with_family(|family| read(family, size))
}

pub fn font() -> (String, f32) {
    let size = *FONT_SIZE
        .lock()
        .unwrap()
        .get_or_insert_with(system_font_size);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoded_pixels_keep_aspect_ratio_and_respect_the_physical_resolution() {
        let _sta = crate::pane::test_support::apartment();
        let source = Pixels {
            width: 256,
            height: 192,
            data: [28, 45, 55, 80].repeat(256 * 192),
        };
        for (physical, expected) in [
            (48.0, 64),
            (72.0, 96),
            (128.0, 128),
            (144.0, 192),
            (256.0, 256),
        ] {
            let resolution = icon_resolution(physical);
            assert_eq!(resolution, expected);
            let pixels = fit_pixels(source.clone(), resolution as u32).unwrap();
            assert_eq!(
                (pixels.width, pixels.height),
                (expected as u32, expected as u32 * 3 / 4)
            );
            assert!(
                pixels
                    .data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|pixel| pixel[..3].iter().all(|&c| c <= pixel[3]))
            );
        }
        let address = source.data.as_ptr();
        assert_eq!(fit_pixels(source, 256).unwrap().data.as_ptr(), address);
    }

    #[test]
    fn retained_pixels_upload_without_a_second_scaled_copy() {
        use std::sync::Arc;
        let _sta = crate::pane::test_support::apartment();
        let mut scaler = crate::pane::scaled_icons::Scaler::default();
        let original = Pixels {
            width: 256,
            height: 256,
            data: [10, 40, 80, 128].repeat(256 * 256),
        };
        for edge in [30, 48, 72, 84, 144] {
            let pixels = Arc::new(fit_pixels(original.clone(), edge).unwrap());
            assert_eq!(pixels.data.len(), (edge * edge * 4) as usize);
            assert!(Arc::ptr_eq(
                &pixels,
                &scaler.cached(&pixels, edge, edge).unwrap()
            ));
        }
        let identity = ShellIdentity::FileSystem {
            path: std::env::current_exe().unwrap(),
            volume_id: None,
            file_id: None,
        };
        let icon = load_folder(&identity, 30).unwrap();
        assert!(!icon.data.is_empty() && icon.width.max(icon.height) <= 30);
    }
}
