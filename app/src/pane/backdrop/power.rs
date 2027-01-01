//! Share power saver notifications for the lifetime of the UI thread's
//! composition runtime when per-window registrations retain USER objects.
use luciddesk_window::visibility::HiddenWindow;
use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{
        Power::{
            HPOWERNOTIFY, RegisterPowerSettingNotification, UnregisterPowerSettingNotification,
        },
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

thread_local! {
    // Cache both the per-window and shared paths until the renderer changes.
    static SHARED: RefCell<OnceCell<Option<Rc<Monitor>>>> = const { RefCell::new(OnceCell::new()) };
}

pub(super) fn clear_thread_cache() {
    drop(SHARED.take());
}

impl Monitor {
    fn shared() -> Option<Rc<Self>> {
        if let Some(cached) = SHARED.with_borrow(|slot| slot.get().cloned()) {
            return cached;
        }
        // Creating the receiver can dispatch messages. Publish the result
        // only after creation and release any losing receiver outside TLS.
        let monitor = Self::for_current_renderer().map(Rc::new);
        SHARED.with_borrow(|slot| slot.get_or_init(|| monitor.clone()).clone())
    }

    fn for_current_renderer() -> Option<Self> {
        if !crate::pane::native_graphics::limit_transient_resources() {
            return None;
        }
        let listeners = Listeners::default();
        let targets = listeners.clone();
        // An activatable receiver can keep text services alive after the
        // last actual editor closes, even under HWND_MESSAGE.
        let window = HiddenWindow::create(
            "LucidDesk power notifications",
            (0, 0),
            0,
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            HWND_MESSAGE,
            move |_, message, _, _| {
                if message != WM_POWERBROADCAST {
                    return None;
                }
                // The power-setting payload belongs to the sender. Each
                // surface re-reads the current policy on its next paint.
                for &hwnd in targets.borrow().iter() {
                    unsafe {
                        PostMessageW(
                            hwnd,
                            super::super::composition::SYSTEM_EFFECTS_CHANGED,
                            0,
                            0,
                        );
                    }
                }
                Some(1)
            },
        )
        .ok()?;
        let registration = register(window.hwnd());
        if registration == 0 {
            return None;
        }
        Some(Self {
            _registration: Subscription::Direct(registration),
            window,
            listeners,
        })
    }
}

fn register(hwnd: HWND) -> HPOWERNOTIFY {
    unsafe {
        RegisterPowerSettingNotification(
            hwnd,
            &GUID_POWER_SAVING_STATUS,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        )
    }
}

pub(super) enum Subscription {
    Direct(HPOWERNOTIFY),
    Shared(Rc<Monitor>, HWND),
}

impl Subscription {
    pub(super) fn for_window(hwnd: HWND) -> Self {
        Self::new(Monitor::shared(), hwnd)
    }

    fn new(monitor: Option<Rc<Monitor>>, hwnd: HWND) -> Self {
        // Keep direct notification on Windows 11 hardware and on registration failure.
        let Some(monitor) = monitor.filter(|m| unsafe { IsWindow(m.window.hwnd()) != 0 }) else {
            return Self::Direct(register(hwnd));
        };
        monitor.listeners.borrow_mut().push(hwnd);
        Self::Shared(monitor, hwnd)
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        match self {
            Self::Direct(handle) => {
                if *handle != 0 {
                    unsafe {
                        UnregisterPowerSettingNotification(*handle);
                    }
                }
            }
            Self::Shared(monitor, hwnd) => {
                let mut listeners = monitor.listeners.borrow_mut();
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
    native_graphics::configure(GraphicsPreferences {
        mode: RenderMode::Software,
        ..Default::default()
    });
    let monitor = Monitor::shared().unwrap();
    assert!(Rc::ptr_eq(&monitor, &Monitor::shared().unwrap()));
    let receiver = monitor.window.hwnd();
    drop(monitor);
    assert!(native_graphics::configure(GraphicsPreferences::default()));
    assert_eq!(unsafe { IsWindow(receiver) }, 0);
    let device = native_graphics::gpu_device().unwrap();
    assert_eq!(
        Monitor::shared().is_some(),
        luciddesk_window::composition::windows_before_11() || device.is_software()
    );
}

#[test]
fn power_changes_reach_only_live_surfaces() {
    use super::super::composition::SYSTEM_EFFECTS_CHANGED;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, SendMessageW};
    let _sta = crate::pane::test_support::apartment();
    let target = || {
        HiddenWindow::create("Power test", (0, 0), 0, 0, HWND_MESSAGE, |_, _, _, _| None).unwrap()
    };
    let first = target();
    let second = target();
    let monitor = Monitor::for_current_renderer().map(Rc::new);
    let subscription = Subscription::new(monitor.clone(), first.hwnd());
    let other = Subscription::new(monitor.clone(), second.hwnd());
    if !luciddesk_window::composition::windows_before_11()
        && !luciddesk_window::composition::graphics_status()
            .unwrap()
            .software
    {
        assert!(matches!(subscription, Subscription::Direct(handle) if handle != 0));
        return;
    }
    let monitor = monitor.unwrap();
    let receiver = monitor.window.hwnd();
    let changed = |hwnd| unsafe {
        let mut message = MSG::default();
        PeekMessageW(
            &raw mut message,
            hwnd,
            SYSTEM_EFFECTS_CHANGED,
            SYSTEM_EFFECTS_CHANGED,
            PM_REMOVE,
        ) != 0
    };
    unsafe {
        SendMessageW(receiver, WM_POWERBROADCAST, 0, 0);
    }
    assert!(changed(first.hwnd()) && changed(second.hwnd()));
    drop(subscription);
    while changed(first.hwnd()) {}
    unsafe {
        SendMessageW(receiver, WM_POWERBROADCAST, 0, 0);
    }
    assert!(!changed(first.hwnd()) && changed(second.hwnd()));
    drop(other);
    assert!(monitor.listeners.borrow().is_empty());
    drop(monitor);
    assert_eq!(unsafe { IsWindow(receiver) }, 0);
}
