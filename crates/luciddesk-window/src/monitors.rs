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
        (work.left < work.right && work.top < work.bottom).then(|| Self {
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
        let width = width.min(work.right - work.left);
        let height = height.min(work.bottom - work.top);
        let (left, top) = centered_origin(work, work, width, height);
        RECT { left, top, right: left + width, bottom: top + height }
    }
}

pub(crate) fn centered_origin(work: RECT, anchor: RECT, width: i32, height: i32) -> (i32, i32) {
    let x = anchor.left + (anchor.right - anchor.left - width) / 2;
    let y = anchor.top + (anchor.bottom - anchor.top - height) / 2;
    (
        x.clamp(work.left, (work.right - width).max(work.left)),
        y.clamp(work.top, (work.bottom - height).max(work.top)),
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl PixelRect {
    const fn from_rect(rect: RECT) -> Self {
        Self {
            x: rect.left,
            y: rect.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
        }
    }
}

/// Enumerates active display monitors with stable device names and effective DPI.
#[must_use]
pub fn enumerate_monitors() -> Vec<MonitorDescriptor> {
    unsafe extern "system" fn callback(
        monitor: HMONITOR,
        _device_context: HDC,
        _bounds: *mut RECT,
        data: LPARAM,
    ) -> i32 {
        let monitors = unsafe { &mut *(data as *mut Vec<MonitorDescriptor>) };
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
            return 1;
        }
        let length = info
            .szDevice
            .iter()
            .position(|character| *character == 0)
            .unwrap_or(info.szDevice.len());
        let id = String::from_utf16_lossy(&info.szDevice[..length]);
        monitors.push(MonitorDescriptor {
            id: MonitorId::new(id),
            bounds: PixelRect::from_rect(info.monitorInfo.rcMonitor),
            work_area: PixelRect::from_rect(info.monitorInfo.rcWork),
            dpi: monitor_dpi(monitor),
            primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        });
        1
    }

    let mut monitors: Vec<MonitorDescriptor> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(callback),
            (&raw mut monitors) as LPARAM,
        );
    }
    monitors.sort_by_key(|monitor| !monitor.primary);
    monitors
}

#[cfg(test)]
mod tests {
    use super::*;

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
                assert_eq!(PixelRect::from_rect(screen.work), monitor.work_area);
                assert_eq!(screen.dpi, monitor.dpi);
            }
        }
        assert!(PlacementScreen::at_cursor().is_some());
    }
}
