//! Decode the wallpaper on a worker. Only pixels and geometry cross apartments.
use luciddesk_shell::icons::{Pixels, copy_pixels};
use std::rc::Rc;
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, GENERIC_READ, RECT},
        Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource,
            IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
            WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad, WICRect,
        },
        System::Com::{CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Shell::{
            DESKTOP_WALLPAPER_POSITION, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH,
            DWPOS_TILE, DesktopWallpaper, IDesktopWallpaper,
        },
    },
    core::{Interface, PCWSTR, PWSTR, Result, WIN32_ERROR},
};
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION,
};

mod cache;
mod tone;
use tone::Tone;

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

use luciddesk_window::materials::glass::Region;

pub(super) struct Layout {
    pub image: usize,
    pub mapping: [f32; 4],
    pub tile: bool,
    pub regions: Option<Rc<[Region]>>,
}

pub(super) fn layout(
    monitors: &[Monitor],
    [x, y]: [i32; 2],
    [w, h]: [u32; 2],
    image_size: impl FnOnce(usize) -> [f32; 2],
) -> Option<Layout> {
    let mut visible = monitors
        .iter()
        .filter_map(|m| m.intersection(x, y, w, h).map(|bounds| (m, bounds)));
    let (first, bounds) = visible.next()?;
    let image = first.image;
    let size = image_size(image);
    let mapping = first.mapping(x, y, size);
    let tile = first.placement == DWPOS_TILE;
    let mut regions = Vec::new();
    if !first.contains(x, y, w, h) {
        for (monitor, rect) in visible {
            // Different images still use the transparent fallback. Tiled images
            // share one virtual origin and Windows Span is already a single monitor.
            if monitor.image != image {
                return None;
            }
            if tile {
                continue;
            }
            if regions.is_empty() {
                regions.push(Region { bounds, mapping });
            }
            regions.push(Region {
                bounds: rect,
                mapping: monitor.mapping(x, y, size),
            });
        }
    }
    Some(Layout {
        image,
        mapping,
        tile,
        regions: (!regions.is_empty()).then(|| regions.into()),
    })
}

impl Monitor {
    pub fn contains(&self, x: i32, y: i32, width: u32, height: u32) -> bool {
        let bounds = self.bounds;
        x >= bounds.left
            && y >= bounds.top
            && x.saturating_add_unsigned(width) <= bounds.right
            && y.saturating_add_unsigned(height) <= bounds.bottom
    }

    fn intersection(&self, x: i32, y: i32, width: u32, height: u32) -> Option<[f32; 4]> {
        let bounds = self.bounds;
        let left = x.max(bounds.left);
        let top = y.max(bounds.top);
        let right = x.saturating_add_unsigned(width).min(bounds.right);
        let bottom = y.saturating_add_unsigned(height).min(bounds.bottom);
        (right > left && bottom > top).then(|| {
            [
                (left - x) as f32,
                (top - y) as f32,
                (right - x) as f32,
                (bottom - y) as f32,
            ]
        })
    }

    // x/y are virtual desktop coordinates, including negative monitor origins.
    pub fn mapping(&self, x: i32, y: i32, image: [f32; 2]) -> [f32; 4] {
        let bounds = self.bounds;
        let (width, height) = (
            (bounds.right - bounds.left) as f32,
            (bounds.bottom - bounds.top) as f32,
        );
        let [iw, ih] = image;
        let (dw, dh) = match self.placement {
            DWPOS_TILE => return [x as f32, y as f32, iw, ih],
            DWPOS_STRETCH => (width, height),
            DWPOS_FIT | DWPOS_FILL | DWPOS_SPAN => {
                let scale = if self.placement == DWPOS_FIT {
                    (width / iw).min(height / ih)
                } else {
                    (width / iw).max(height / ih)
                };
                (iw * scale, ih * scale)
            }
            _ => (iw, ih),
        };
        [
            (x - bounds.left) as f32 + (dw - width) * 0.5,
            (y - bounds.top) as f32 + (dh - height) * 0.5,
            dw,
            dh,
        ]
    }
}

// Retain original dimensions for centering and tiling, even when decoding
// a high-resolution photo into a smaller GPU texture capped to monitor resolution.
#[cfg(test)]
fn texture_size(width: u32, height: u32) -> (u32, u32) {
    texture_size_capped(width, height, 4096)
}

fn texture_size_capped(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    let cap = u64::from(max_side.clamp(1, 4096));
    let divisor = u64::from(width.max(height)).max(cap);
    let scaled = |side: u32| ((u64::from(side) * cap + divisor / 2) / divisor).max(1) as u32;
    (scaled(width), scaled(height))
}

fn decode_scaled<T>(
    path: &[u16],
    max_side: u32,
    budget: u64,
    read: impl FnOnce(&IWICBitmapSource, [f32; 2], u32, u32) -> Result<T>,
) -> Result<T> {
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
        let (tw, th) = texture_size_capped(width, height, max_side);
        let count = u64::from(tw) * u64::from(th);
        if count > budget {
            return Err(E_INVALIDARG.into());
        }
        let source: IWICBitmapSource = if (tw, th) == (width, height) {
            frame.cast()?
        } else {
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant)?;
            scaler.cast()?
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
        read(&converter, original, tw, th)
    }
}

fn decode(path: &[u16], max_side: u32, budget: &mut u64) -> Result<([f32; 2], Pixels)> {
    decode_scaled(
        path,
        max_side,
        *budget,
        |source, original, width, height| {
            let data = copy_pixels(source, width, height)?;
            *budget -= u64::from(width) * u64::from(height);
            Ok((
                original,
                Pixels {
                    width,
                    height,
                    data,
                },
            ))
        },
    )
}

// Both IDesktopWallpaper string getters return a CoTaskMem allocation.
fn take_string(value: PWSTR) -> Option<Vec<u16>> {
    let value = unsafe { windows::checked::TaskMemWide::new(value) }.ok()?;
    let wide = value.as_wide();
    (!wide.is_empty()).then(|| wide.iter().copied().chain([0]).collect())
}

struct Source {
    placement: DESKTOP_WALLPAPER_POSITION,
    color: u32,
    monitors: Vec<(RECT, Vec<u16>)>,
}

fn source() -> Result<Source> {
    let wallpaper: IDesktopWallpaper =
        unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)? };
    let placement = unsafe { wallpaper.GetPosition()? };
    let color = unsafe { wallpaper.GetBackgroundColor()? }.0;
    let mut raw_monitors: Vec<(RECT, Vec<u16>)> = Vec::new();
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
        let Ok(path) = (unsafe { wallpaper.GetWallpaper(monitor) }) else {
            continue;
        };
        // An empty path is a valid solid desktop, distinct from a failed query.
        raw_monitors.push((bounds, take_string(path).unwrap_or_default()));
    }
    Ok(Source {
        placement,
        color,
        monitors: raw_monitors,
    })
}

fn switching(monitors: &[(RECT, Vec<u16>)], expected: &str) -> bool {
    // Windows has only one global WallPaper value. Never use it to
    // override a per-monitor image or as a path to decode.
    match monitors {
        [] => !expected.is_empty(),
        [(_, path)] => !String::from_utf16_lossy(path.strip_suffix(&[0]).unwrap_or(path))
            .eq_ignore_ascii_case(expected),
        _ => false,
    }
}

fn settled_source() -> Result<Source> {
    // The settings write and Explorer's COM update are not atomic. Allow
    // one more query on this worker before decoding a potentially old file.
    let current = source();
    let expected = windows_registry::CURRENT_USER
        .open(r"Control Panel\Desktop")
        .and_then(|key| key.get_string("WallPaper"))
        .ok();
    let retry = match &current {
        Ok(s) => expected
            .as_deref()
            .is_some_and(|path| switching(&s.monitors, path)),
        Err(_) => true,
    };
    if retry {
        std::thread::sleep(std::time::Duration::from_millis(400));
        source().or(current)
    } else {
        current
    }
}

fn decode_with_retry<T>(mut read: impl FnMut() -> Result<T>) -> Result<T> {
    let mut decoded = read();
    // A file may still be getting replaced. Only retry transient I/O
    // failures; invalid images and texture budget failures are final.
    if let Err(error) = &decoded
        && [
            ERROR_FILE_NOT_FOUND,
            ERROR_LOCK_VIOLATION,
            ERROR_SHARING_VIOLATION,
        ]
        .into_iter()
        .any(|code| error.code() == WIN32_ERROR(code).to_hresult())
    {
        std::thread::sleep(std::time::Duration::from_millis(250));
        decoded = read();
    }
    decoded
}

fn span(monitors: &[(RECT, Vec<u16>)]) -> RECT {
    let mut bounds = monitors[0].0;
    for (r, _) in &monitors[1..] {
        bounds.left = bounds.left.min(r.left);
        bounds.top = bounds.top.min(r.top);
        bounds.right = bounds.right.max(r.right);
        bounds.bottom = bounds.bottom.max(r.bottom);
    }
    bounds
}

fn background(color: u32) -> [f32; 3] {
    [0, 8, 16].map(|shift| ((color >> shift) & 255u32) as f32 / 255.)
}

fn read() -> Result<Desktop> {
    let Source {
        placement,
        color,
        monitors: mut raw_monitors,
    } = settled_source()?;
    raw_monitors.retain(|(_, path)| !path.is_empty());
    let mut desktop = Desktop {
        monitors: Vec::new(),
        images: Vec::new(),
        color: background(color),
    };
    if placement == DWPOS_SPAN && !raw_monitors.is_empty() {
        raw_monitors[0].0 = span(&raw_monitors);
        raw_monitors.truncate(1);
    }
    // Decode each unique wallpaper capped to the largest monitor displaying it
    // (avoiding decoding 4K/8K photos into 4096px VRAM textures on 1080p screens).
    let mut paths: Vec<(Vec<u16>, u32)> = Vec::new();
    for (bounds, path) in &raw_monitors {
        let side = if placement == DWPOS_TILE {
            4096
        } else {
            (bounds.right - bounds.left)
                .max(bounds.bottom - bounds.top)
                .clamp(1, 4096) as u32
        };
        if let Some((_, max_side)) = paths.iter_mut().find(|(p, _)| p == path) {
            *max_side = (*max_side).max(side);
        } else {
            paths.push((path.clone(), side));
        }
    }
    let mut budget = 8192 * 4096;
    let mut decoded_index: Vec<Option<usize>> = Vec::with_capacity(paths.len());
    for (path, max_side) in &paths {
        match decode_with_retry(|| decode(path, *max_side, &mut budget)) {
            Ok(pixels) => {
                decoded_index.push(Some(desktop.images.len()));
                desktop.images.push(pixels);
            }
            Err(e) => {
                crate::pane::render_trace(format_args!("wallpaper decode failed: {e}"));
                decoded_index.push(None);
            }
        }
    }
    for (bounds, path) in raw_monitors {
        if let Some(slot) = paths.iter().position(|(p, _)| p == &path)
            && let Some(image) = decoded_index[slot]
        {
            desktop.monitors.push(Monitor {
                bounds,
                image,
                placement,
            });
        }
    }
    Ok(desktop)
}

fn in_apartment<T>(read: impl FnOnce() -> Result<T>) -> Result<T> {
    let _apartment = windows_core::init_sta()?;
    read()
}

pub(super) fn load() -> Result<Desktop> {
    in_apartment(read)
}

fn decode_tone(path: &[u16], screen: RECT, monitor: &Monitor, base: [f32; 3]) -> Result<Tone> {
    let budget = u64::from(tone::SIDE).pow(2);
    decode_scaled(
        path,
        tone::SIDE,
        budget,
        |source, original, width, height| {
            Tone::sample(
                screen,
                monitor,
                original,
                [width, height],
                base,
                |first, rows, buffer| {
                    // Every dimension is capped to tone::SIDE. The buffer holds
                    // exactly these rows of the converter's 32-bit PBGRA output.
                    let region = WICRect {
                        X: 0,
                        Y: first.cast_signed(),
                        Width: width.cast_signed(),
                        Height: rows.cast_signed(),
                    };
                    unsafe { source.CopyPixels(&raw const region, width * 4, buffer) }
                },
            )
        },
    )
}

// Resolve one application-wide tone from the primary screen. Do not include
// material tint, window contents or live video frames in the decision.
pub(in crate::pane) fn primary_is_dark(previous: Option<bool>) -> Result<bool> {
    in_apartment(|| {
        let Source {
            placement,
            color,
            monitors,
        } = settled_source()?;
        let (screen, path) = monitors
            .iter()
            .find(|(r, _)| r.left == 0 && r.top == 0)
            .ok_or(E_INVALIDARG)?;
        let base = background(color);
        if path.is_empty() {
            return Ok(Tone::color(base).is_dark(previous));
        }
        let bounds = if placement == DWPOS_SPAN {
            span(&monitors)
        } else {
            *screen
        };
        let monitor = Monitor {
            bounds,
            image: 0,
            placement,
        };
        let tone = cache::sample(path, *screen, &monitor, color, || {
            decode_with_retry(|| decode_tone(path, *screen, &monitor, base))
        })?;
        Ok(tone.is_dark(previous))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::DWPOS_CENTER;

    #[test]
    fn stale_single_monitor_source_is_rechecked_without_overriding_individual_wallpapers() {
        let image = |path: &str| (RECT::default(), windows_sys::wide(path));
        assert!(switching(&[image("red.jpg")], "blue.jpg"));
        assert!(switching(&[], "blue.jpg"));
        assert!(!switching(&[], ""));
        assert!(!switching(&[image("BLUE.jpg")], "blue.jpg"));
        assert!(!switching(
            &[image("red.jpg"), image("green.jpg")],
            "blue.jpg"
        ));
    }

    #[test]
    fn high_resolution_wallpapers_fit_the_texture_budget() {
        assert_eq!(texture_size(10240, 5760), (4096, 2304));
        assert_eq!(texture_size(1920, 1080), (1920, 1080));
        assert_eq!(texture_size(4800, 6400), (3072, 4096));
        // Monitor-capped decoding shrinks 4K/8K photos to monitor size without upscaling.
        assert_eq!(texture_size_capped(3840, 2160, 1920), (1920, 1080));
        assert_eq!(texture_size_capped(1280, 720, 1920), (1280, 720));
    }

    #[test]
    fn split_only_independently_placed_copies_of_the_same_image() {
        let monitor = |top, image, placement| Monitor {
            bounds: RECT {
                left: -100,
                top,
                right: 100,
                bottom: top + 100,
            },
            image,
            placement,
        };
        let stacked = [monitor(-100, 0, DWPOS_FILL), monitor(0, 0, DWPOS_FILL)];
        let place = |screens: &[Monitor], y| layout(screens, [-50, y], [100, 60], |_| [200., 100.]);
        let split = place(&stacked, -20).unwrap().regions.unwrap();
        assert_eq!(split.len(), 2);
        assert_eq!(split[0].bounds, [0., 0., 100., 20.]);
        assert_eq!(split[1].bounds, [0., 20., 100., 60.]);
        assert_eq!(split[0].mapping, [50., 80., 200., 100.]);
        assert_eq!(split[1].mapping, [50., -20., 200., 100.]);
        assert!(place(&stacked, -60).unwrap().regions.is_none());
        assert!(place(&stacked, 90).unwrap().regions.is_none());
        assert!(place(&stacked, 100).is_none());
        let tiled = [monitor(-100, 0, DWPOS_TILE), monitor(0, 0, DWPOS_TILE)];
        assert!(place(&tiled, -20).unwrap().regions.is_none());
        let different = [monitor(-100, 0, DWPOS_FILL), monitor(0, 1, DWPOS_FILL)];
        assert!(place(&different, -20).is_none());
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
