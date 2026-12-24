//! Decode the wallpaper on a worker. Only pixels and geometry cross apartments.
use crate::pane::assets::{Pixels, copy_pixels};
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, GENERIC_READ, RECT},
        Graphics::Imaging::*,
        System::Com::*,
        UI::Shell::{
            DESKTOP_WALLPAPER_POSITION, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH,
            DWPOS_TILE, DesktopWallpaper, IDesktopWallpaper,
        },
    },
    core::{Interface, PCWSTR, PWSTR, Result},
};

pub(super) struct Desktop {
    pub monitors: Vec<Monitor>,
    pub images: Vec<([f32; 2], Pixels)>,
    pub color: [f32; 3],
}

pub(super) struct Monitor {
    pub bounds: RECT,
    pub image: usize,
    pub placement: DESKTOP_WALLPAPER_POSITION,
}

impl Monitor {
    pub fn contains(&self, x: i32, y: i32, w: u32, h: u32) -> bool {
        let r = self.bounds;
        x >= r.left
            && y >= r.top
            && x.saturating_add_unsigned(w) <= r.right
            && y.saturating_add_unsigned(h) <= r.bottom
    }

    // x/y are virtual desktop coordinates, including negative monitor origins.
    pub fn mapping(&self, x: i32, y: i32, image: [f32; 2]) -> [f32; 4] {
        let r = self.bounds;
        let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        let [iw, ih] = image;
        let (dw, dh) = match self.placement {
            DWPOS_TILE => return [x as f32, y as f32, iw, ih],
            DWPOS_STRETCH => (w, h),
            DWPOS_FIT | DWPOS_FILL | DWPOS_SPAN => {
                let scale = if self.placement == DWPOS_FIT {
                    (w / iw).min(h / ih)
                } else {
                    (w / iw).max(h / ih)
                };
                (iw * scale, ih * scale)
            }
            _ => (iw, ih),
        };
        [
            (x - r.left) as f32 + (dw - w) * 0.5,
            (y - r.top) as f32 + (dh - h) * 0.5,
            dw,
            dh,
        ]
    }
}

// Retain original dimensions for centering and tiling, even when decoding
// a high-resolution photo into a smaller GPU texture.
fn texture_size(width: u32, height: u32) -> (u32, u32) {
    let divisor = width.max(height).max(4096) as u64;
    let scaled = |side: u32| ((u64::from(side) * 4096 + divisor / 2) / divisor).max(1) as u32;
    (scaled(width), scaled(height))
}

fn decode(path: &[u16], budget: &mut u64) -> Result<([f32; 2], Pixels)> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromFilename(
            PCWSTR(path.as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnLoad,
        )?;
        let frame = decoder.GetFrame(0)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&raw mut width, &raw mut height)?;
        if width == 0 || height == 0 {
            return Err(E_INVALIDARG.into());
        }
        let original = [width as f32, height as f32];
        let (tw, th) = texture_size(width, height);
        let count = u64::from(tw) * u64::from(th);
        if count > *budget {
            return Err(E_INVALIDARG.into());
        }
        let source: IWICBitmapSource = if (tw, th) != (width, height) {
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant)?;
            scaler.cast()?
        } else {
            frame.cast()?
        };
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &source,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.,
            WICBitmapPaletteTypeCustom,
        )?;
        let data = copy_pixels(&converter, tw, th)?;
        *budget -= count;
        Ok((
            original,
            Pixels {
                width: tw,
                height: th,
                data,
            },
        ))
    }
}

// Both IDesktopWallpaper string getters return a CoTaskMem allocation.
fn take_string(value: PWSTR) -> Option<Vec<u16>> {
    if value.is_null() {
        return None;
    }
    unsafe {
        let mut result = value.as_wide().to_vec();
        CoTaskMemFree(Some(value.0.cast()));
        if result.is_empty() {
            return None;
        }
        result.push(0);
        Some(result)
    }
}

fn read() -> Result<Desktop> {
    let wallpaper: IDesktopWallpaper =
        unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)? };
    let placement = unsafe { wallpaper.GetPosition()? };
    let color = unsafe { wallpaper.GetBackgroundColor()? }.0;
    let mut desktop = Desktop {
        monitors: Vec::new(),
        images: Vec::new(),
        color: [0, 8, 16].map(|shift| ((color >> shift) & 255u32) as f32 / 255.),
    };
    let mut paths = Vec::new();
    let mut budget = 8192 * 4096;
    for index in 0..unsafe { wallpaper.GetMonitorDevicePathCount()? } {
        let Some(id) = take_string(unsafe { wallpaper.GetMonitorDevicePathAt(index)? }) else {
            continue;
        };
        let monitor = PCWSTR(id.as_ptr());
        let Ok(bounds) = (unsafe { wallpaper.GetMonitorRECT(monitor) }) else {
            continue;
        };
        if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
            continue;
        }
        let Some(path) = unsafe { wallpaper.GetWallpaper(monitor) }
            .ok()
            .and_then(take_string)
        else {
            continue;
        };
        let image = if let Some(i) = paths.iter().position(|p| p == &path) {
            i
        } else {
            let Ok(pixels) = decode(&path, &mut budget).inspect_err(|e| {
                crate::pane::render_debug::render_trace(format_args!(
                    "wallpaper decode failed: {e}"
                ));
                #[cfg(test)]
                eprintln!("decode: {e:?}");
            }) else {
                continue;
            };
            paths.push(path);
            desktop.images.push(pixels);
            paths.len() - 1
        };
        desktop.monitors.push(Monitor {
            bounds,
            image,
            placement,
        });
    }
    if placement == DWPOS_SPAN
        && let Some((first, rest)) = desktop.monitors.split_first_mut()
    {
        for monitor in rest {
            let r = &mut first.bounds;
            r.left = r.left.min(monitor.bounds.left);
            r.top = r.top.min(monitor.bounds.top);
            r.right = r.right.max(monitor.bounds.right);
            r.bottom = r.bottom.max(monitor.bounds.bottom);
        }
        desktop.monitors.truncate(1);
    }
    Ok(desktop)
}

pub(super) fn load() -> Result<Desktop> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    let result = read();
    unsafe {
        CoUninitialize();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::DWPOS_CENTER;

    #[test]
    fn high_resolution_wallpapers_fit_the_texture_budget() {
        assert_eq!(texture_size(10240, 5760), (4096, 2304));
        assert_eq!(texture_size(1920, 1080), (1920, 1080));
        assert_eq!(texture_size(4800, 6400), (3072, 4096));
    }

    #[test]
    fn wallpaper_placement_in_virtual_desktop_pixels() {
        let monitor = |placement| Monitor {
            bounds: RECT {
                left: -1600,
                top: 40,
                right: 0,
                bottom: 940,
            },
            image: 0,
            placement,
        };
        let mapping = |kind| monitor(kind).mapping(-1500, 90, [800., 600.]);
        assert_eq!(mapping(DWPOS_CENTER), [-300., -100., 800., 600.]);
        assert_eq!(mapping(DWPOS_FILL), [100., 200., 1600., 1200.]);
        assert_eq!(mapping(DWPOS_FIT), [-100., 50., 1200., 900.]);
        assert_eq!(mapping(DWPOS_STRETCH), [100., 50., 1600., 900.]);
        assert_eq!(mapping(DWPOS_TILE), [-1500., 90., 800., 600.]);
        assert!(monitor(DWPOS_FILL).contains(-1600, 40, 1600, 900));
        assert!(!monitor(DWPOS_FILL).contains(-1, 40, 200, 100));
    }
}
