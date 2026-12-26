//! Native monitor content, hosted with its sampling worker in a dedicated process.
pub(super) mod process;
mod drawing;
mod sampling;
#[cfg(test)]
mod tests;
use super::GroupModel;
#[cfg(test)]
use super::Event;
pub(super) use drawing::Drawing;
#[cfg(test)]
use luciddesk_core::PanelId;
pub(super) use sampling::Client;
pub(super) const PLUGIN_ID: &str = "system-monitor";
pub(super) fn available() -> bool {
    crate::plugins::supports(PLUGIN_ID, "system-monitor.v1")
}
use serde::{Deserialize, Serialize};
#[cfg(test)]
use std::{cell::RefCell, rc::Rc};
use windows_sys::Win32::Foundation::HWND;

pub(super) const TIMER: usize = 71;

/// Layout changes run after the menu callback releases application/model borrows.
pub(super) fn resize_layout(hwnd: HWND, compact: bool) -> Option<luciddesk_core::RectDip> {
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        },
        UI::{
            WindowsAndMessaging::{
                GetWindowRect, IsWindow, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
            },
        },
    };
    unsafe {
        if IsWindow(hwnd) == 0 {
            return None;
        }
        let mut current = RECT::default();
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetWindowRect(hwnd, &raw mut current) == 0
            || GetMonitorInfoW(
                MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                &raw mut monitor,
            ) == 0
        {
            return None;
        }
        let scale = crate::pane::window::common::scale(hwnd);
        let (width, height) = if compact {
            (320.0, 280.0)
        } else {
            (360.0, 600.0)
        };
        let work = monitor.rcWork;
        let width = ((width * scale).round() as i32)
            .min(work.right - work.left)
            .max(1);
        let height = ((height * scale).round() as i32)
            .min(work.bottom - work.top)
            .max(1);
        let x = current.left.clamp(work.left, work.right - width);
        let y = current.top.clamp(work.top, work.bottom - height);
        if SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        ) == 0
        {
            return None;
        }
        Some(luciddesk_core::RectDip::from_bounds(
            x as f32 / scale,
            y as f32 / scale,
            width as f32 / scale,
            height as f32 / scale,
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Metric {
    Cpu,
    Memory,
    Gpu,
    Network,
    Disk,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub enabled: bool,
    pub metrics: Vec<Metric>,
    pub compact: bool,
    pub paused: bool,
    pub interval: u64,
    pub network: Option<String>,
    pub disk: Option<String>,
    pub gpu: Option<String>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: true,
            metrics: vec![
                Metric::Cpu,
                Metric::Memory,
                Metric::Gpu,
                Metric::Network,
                Metric::Disk,
            ],
            compact: false,
            paused: false,
            interval: 1,
            network: None,
            disk: None,
            gpu: None,
        }
    }
}
impl Preferences {
    pub(super) fn load() -> Result<Self, String> {
        let config = crate::plugins::request(PLUGIN_ID, serde_json::json!({"op":"config_get"}))?;
        serde_json::from_value(config["options"].clone()).map_err(|e| e.to_string())
    }
    pub(super) fn save(&self) -> Result<(), String> {
        crate::plugins::request(PLUGIN_ID, serde_json::json!({"op":"save_options", "options":self})).map(|_| ())
    }
    pub(super) fn minimum(&self, collapsed: bool) -> (f32, f32) {
        (
            300.0,
            if collapsed {
                super::layout::HEADER
            } else if self.compact {
                240.0
            } else {
                400.0
            },
        )
    }
}
