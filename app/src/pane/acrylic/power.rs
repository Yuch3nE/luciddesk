//! Share power saver notifications for the lifetime of the UI thread's
//! composition runtime when per-window registrations retain USER objects.
use crate::window_visibility::HiddenWindow;
use std::{cell::RefCell, rc::Rc};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{
        Power::{HPOWERNOTIFY, RegisterPowerSettingNotification, UnregisterPowerSettingNotification},
        SystemServices::GUID_POWER_SAVING_STATUS,
    },
    UI::WindowsAndMessaging::{
        DEVICE_NOTIFY_WINDOW_HANDLE, HWND_MESSAGE, IsWindow, PostMessageW, WM_POWERBROADCAST,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    },
};

type Listeners = Rc<RefCell<Vec<HWND>>>;

pub(super) struct Monitor {
    // Unregister before destroying the message-only window.
    _registration: Subscription,
    window: HiddenWindow,
    listeners: Listeners,
}

impl Monitor {
    pub(super) fn for_current_renderer() -> Option<Self> {
        if !super::limit_transient_resources() { return None; }
        let listeners = Listeners::default();
        let targets = listeners.clone();
        // An activatable receiver can keep text services alive after the
        // last actual editor closes, even under HWND_MESSAGE.
        let window = HiddenWindow::create(
            "LucidDesk power notifications", (0, 0), 0, WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, HWND_MESSAGE,
            move |_, message, _, _| {
                if message != WM_POWERBROADCAST { return None; }
                // The power-setting payload belongs to the sender. Each
                // surface re-reads the current policy on its next paint.
                for &hwnd in targets.borrow().iter() {
                    unsafe { PostMessageW(hwnd, super::super::composition::SYSTEM_EFFECTS_CHANGED, 0, 0); }
                }
                Some(1)
            },
        ).ok()?;
        let registration = register(window.hwnd());
        if registration == 0 { return None; }
        Some(Self { _registration: Subscription::Direct(registration), window, listeners })
    }
}

fn register(hwnd: HWND) -> HPOWERNOTIFY {
    unsafe { RegisterPowerSettingNotification(hwnd, &GUID_POWER_SAVING_STATUS, DEVICE_NOTIFY_WINDOW_HANDLE) }
}

pub(super) enum Subscription {
    Direct(HPOWERNOTIFY),
    Shared(Listeners, HWND),
}

impl Subscription {
    pub(super) fn new(monitor: Option<&Monitor>, hwnd: HWND) -> Self {
        // Keep direct notification on Windows 11 hardware and on registration failure.
        let Some(monitor) = monitor.filter(|m| unsafe { IsWindow(m.window.hwnd()) != 0 }) else {
            return Self::Direct(register(hwnd));
        };
        monitor.listeners.borrow_mut().push(hwnd);
        Self::Shared(monitor.listeners.clone(), hwnd)
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        match self {
            Self::Direct(handle) => {
                if *handle != 0 { unsafe { UnregisterPowerSettingNotification(*handle); } }
            }
            Self::Shared(listeners, hwnd) => {
                let mut listeners = listeners.borrow_mut();
                if let Some(index) = listeners.iter().position(|window| window == hwnd) {
                    listeners.swap_remove(index);
                }
            }
        }
    }
}

#[test]
fn power_monitor_follows_renderer_switches() {
    use crate::pane::native_graphics;
    use luciddesk_core::{GraphicsPreferences, RenderMode};
    let _sta = crate::pane::test_support::apartment();
    native_graphics::configure(GraphicsPreferences { mode: RenderMode::Software, ..Default::default() });
    let runtime = super::Runtime::shared().unwrap();
    let receiver = runtime.power.as_ref().unwrap().window.hwnd();
    drop(runtime);
    assert!(native_graphics::configure(GraphicsPreferences::default()));
    assert_eq!(unsafe { IsWindow(receiver) }, 0);
    let device = native_graphics::gpu_device().unwrap();
    let runtime = super::Runtime::shared().unwrap();
    assert_eq!(runtime.power.is_some(),
        luciddesk_window::composition::windows_before_11() || device.is_software());
}

#[test]
fn power_changes_reach_only_live_surfaces() {
    use super::super::composition::SYSTEM_EFFECTS_CHANGED;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, SendMessageW};
    let _sta = crate::pane::test_support::apartment();
    let target = || HiddenWindow::create("Power test", (0, 0), 0, 0, HWND_MESSAGE, |_, _, _, _| None).unwrap();
    let first = target();
    let second = target();
    let monitor = Monitor::for_current_renderer();
    let subscription = Subscription::new(monitor.as_ref(), first.hwnd());
    let other = Subscription::new(monitor.as_ref(), second.hwnd());
    if !luciddesk_window::composition::windows_before_11()
        && !luciddesk_window::composition::graphics_status().unwrap().software
    {
        assert!(matches!(subscription, Subscription::Direct(handle) if handle != 0));
        return;
    }
    let monitor = monitor.unwrap();
    let receiver = monitor.window.hwnd();
    let changed = |hwnd| unsafe {
        let mut message = MSG::default();
        PeekMessageW(&raw mut message, hwnd, SYSTEM_EFFECTS_CHANGED, SYSTEM_EFFECTS_CHANGED, PM_REMOVE) != 0
    };
    unsafe { SendMessageW(receiver, WM_POWERBROADCAST, 0, 0); }
    assert!(changed(first.hwnd()) && changed(second.hwnd()));
    drop(subscription);
    while changed(first.hwnd()) {}
    unsafe { SendMessageW(receiver, WM_POWERBROADCAST, 0, 0); }
    assert!(!changed(first.hwnd()) && changed(second.hwnd()));
    drop(other);
    assert!(monitor.listeners.borrow().is_empty());
    drop(monitor);
    assert_eq!(unsafe { IsWindow(receiver) }, 0);
}
