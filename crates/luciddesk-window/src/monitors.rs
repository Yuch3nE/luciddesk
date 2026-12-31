use luciddesk_core::MonitorId;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MONITORINFOEXW, MonitorFromPoint, MonitorFromRect, MonitorFromWindow,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, MONITORINFOF_PRIMARY,
};

fn monitor_dpi(monitor: HMONITOR) -> u32 {
    let (mut x, mut y) = (96, 96);
    if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut x, &raw mut y) } < 0 {
        return 96;
    }
    x.max(96)
}

/// A single monitor's work area and DPI, captured before creating a window or menu.
#[derive(Clone, Copy)]
pub struct PlacementScreen {
    pub work: RECT,
    pub dpi: u32,
}

impl PlacementScreen {
    fn read(monitor: HMONITOR) -> Option<Self> {
        let mut info = MONITORINFO {
            cbSize: u32::try_from(size_of::<MONITORINFO>()).ok()?,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(monitor, &raw mut info) } == 0 {
            return None;
        }
        let work = info.rcWork;
        PixelRect::from_rect(work)?;
        Some(Self {
            work,
            dpi: monitor_dpi(monitor),
        })
    }

    #[must_use]
    pub fn for_window(hwnd: isize) -> Option<Self> {
        Self::read(unsafe { MonitorFromWindow(hwnd as HWND, MONITOR_DEFAULTTONEAREST) })
    }

    #[must_use]
    pub fn at(point: POINT) -> Option<Self> {
        Self::read(unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) })
    }

    /// Use the largest intersection, including when a control ends at a display seam.
    #[must_use]
    pub fn for_rect(bounds: RECT) -> Option<Self> {
        Self::read(unsafe { MonitorFromRect(&raw const bounds, MONITOR_DEFAULTTONEAREST) })
    }

    #[must_use]
    pub fn at_cursor() -> Option<Self> {
        let mut point = POINT::default();
        if unsafe { GetCursorPos(&raw mut point) } != 0 {
            return Self::at(point);
        }
        Self::for_window(unsafe { GetForegroundWindow() } as isize)
    }

    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn scale(self) -> f32 {
        self.dpi as f32 / 96.0
    }

    #[must_use]
    pub fn centered(self, width: i32, height: i32) -> RECT {
        let work = self.work;
        let Some(area) = PixelRect::from_rect(work) else { return RECT::default(); };
        let width = width.clamp(1, area.width);
        let height = height.clamp(1, area.height);
        let (left, top) = centered_origin(work, work, width, height);
        RECT { left, top, right: left + width, bottom: top + height }
    }
}

pub(crate) fn centered_origin(work: RECT, anchor: RECT, width: i32, height: i32) -> (i32, i32) {
    fn axis(low: i32, high: i32, start: i32, end: i32, size: i32) -> i32 {
        let size = size.max(1);
        let centered = i64::from(start) + (i64::from(end) - i64::from(start) - i64::from(size)) / 2;
        let limit = high.saturating_sub(size).max(low);
        i32::try_from(centered.clamp(i64::from(low), i64::from(limit))).unwrap_or(low)
    }
    (
        axis(work.left, work.right, anchor.left, anchor.right, width),
        axis(work.top, work.bottom, anchor.top, anchor.bottom, height),
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonitorDescriptor {
    pub id: MonitorId,
    pub bounds: PixelRect,
    pub work_area: PixelRect,
    pub dpi: u32,
    pub primary: bool,
}

impl MonitorDescriptor {
    #[must_use]
    pub fn is_usable(&self) -> bool {
        self.dpi > 0 && self.bounds.is_usable() && self.work_area.is_usable()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl PixelRect {
    fn is_usable(self) -> bool {
        self.width > 0 && self.height > 0
            && self.x.checked_add(self.width).is_some()
            && self.y.checked_add(self.height).is_some()
    }

    fn from_rect(rect: RECT) -> Option<Self> {
        let area = Self {
            x: rect.left,
            y: rect.top,
            width: rect.right.checked_sub(rect.left)?,
            height: rect.bottom.checked_sub(rect.top)?,
        };
        area.is_usable().then_some(area)
    }
}

/// Enumerates active displays. Return an empty list on a partial read so
/// transient display changes cannot be mistaken for a disconnected monitor.
#[must_use]
pub fn enumerate_monitors() -> Vec<MonitorDescriptor> {
    fn read_descriptor(monitor: HMONITOR) -> Option<MonitorDescriptor> {
        const MONITOR_INFO_SIZE: u32 = {
            assert!(size_of::<MONITORINFOEXW>() <= u32::MAX as usize);
            #[allow(clippy::cast_possible_truncation)]
            {
                size_of::<MONITORINFOEXW>() as u32
            }
        };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = MONITOR_INFO_SIZE;
        if unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast()) } == 0 {
            return None;
        }
        let bounds = PixelRect::from_rect(info.monitorInfo.rcMonitor)?;
        let work_area = PixelRect::from_rect(info.monitorInfo.rcWork)?;
        let length = info
            .szDevice
            .iter()
            .position(|character| *character == 0)
            .unwrap_or(info.szDevice.len());
        let id = String::from_utf16_lossy(&info.szDevice[..length]);
        Some(MonitorDescriptor {
            id: MonitorId::new(id),
            bounds,
            work_area,
            dpi: monitor_dpi(monitor),
            primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        })
    }

    unsafe extern "system" fn callback(
        monitor: HMONITOR,
        _device_context: HDC,
        _bounds: *mut RECT,
        data: LPARAM,
    ) -> i32 {
        let monitors = unsafe { &mut *(data as *mut Vec<MonitorDescriptor>) };
        let Some(descriptor) = read_descriptor(monitor) else {
            monitors.clear();
            return 0;
        };
        monitors.push(descriptor);
        1
    }

    let mut monitors: Vec<MonitorDescriptor> = Vec::new();
    let complete = unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(callback),
            (&raw mut monitors) as LPARAM,
        )
    };
    if complete == 0 { return Vec::new(); }
    monitors.sort_by_key(|monitor| !monitor.primary);
    monitors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centering_handles_a_transient_zero_size_and_large_offscreen_anchors() {
        let work = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
        let screen = PlacementScreen { work, dpi: 96 };
        let small = screen.centered(-1, 0);
        assert_eq!((small.right - small.left, small.bottom - small.top), (1, 1));
        let huge = RECT { left: i32::MIN, top: 0, right: i32::MAX, bottom: 1080 };
        assert_eq!(centered_origin(work, huge, 400, 220), (-400, 430));
        assert_eq!(centered_origin(work, work, i32::MAX, i32::MAX), (work.left, work.top));
    }

    #[test]
    fn dialog_centers_on_its_parent_and_stays_inside_the_work_area() {
        let work = RECT { left: -1872, top: -860, right: 0, bottom: 180 };
        let parent = RECT { left: -1600, top: -800, right: -600, bottom: -100 };
        assert_eq!(centered_origin(work, parent, 400, 220), (-1300, -560));
        let edge = RECT { left: -2010, top: 40, right: -1690, bottom: 240 };
        assert_eq!(centered_origin(work, edge, 400, 220), (-1872, -40));
        let edge = RECT { left: -100, top: -920, right: 80, bottom: -780 };
        assert_eq!(centered_origin(work, edge, 400, 220), (-400, -860));
        assert_eq!(centered_origin(work, work, 400, 220), (-1136, -450));
    }

    #[test]
    fn monitor_edges_and_cursor_resolve_work_area_and_dpi_together() {
        let monitors = enumerate_monitors();
        assert!(monitors.first().is_some_and(|monitor| monitor.primary));
        for monitor in monitors {
            let bounds = monitor.bounds;
            let right = bounds.x + bounds.width;
            let bottom = bounds.y + bounds.height;
            let control = RECT { left: right - 96, top: bottom - 32, right, bottom };
            let point = POINT { x: right - 1, y: bottom - 1 };
            for screen in [PlacementScreen::for_rect(control), PlacementScreen::at(point)] {
                let screen = screen.unwrap();
                assert_eq!(PixelRect::from_rect(screen.work), Some(monitor.work_area));
                assert_eq!(screen.dpi, monitor.dpi);
            }
        }
        assert!(PlacementScreen::at_cursor().is_some());
    }
}
