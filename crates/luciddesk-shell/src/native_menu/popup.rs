//! Own the native popup window, Shell subclass and foreground handoff on the host STA.
use windows::{
    Win32::{
        Foundation::{HWND, POINT},
        UI::{
            Shell::IContextMenu,
            WindowsAndMessaging::{
                GetSystemMetrics, HMENU, SM_MENUDROPALIGNMENT, TPM_NOANIMATION, TPM_RETURNCMD,
                TPM_RIGHTALIGN, TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_NULL,
            },
        },
    },
    core::Result,
};

/// A stationary pointer may never receive `WM_SETCURSOR` during menu handoff.
/// Only reset temporary busy cursors on the calling input queue. Preserve
/// hidden, text, resize and custom pointers for keyboard-initiated menus.
pub fn clear_file_menu_busy_cursor() {
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursor, IDC_APPSTARTING, IDC_ARROW, IDC_WAIT, LoadCursorW, SetCursor,
    };
    unsafe {
        let cursor = GetCursor();
        if !cursor.is_null()
            && (cursor == LoadCursorW(null_mut(), IDC_WAIT)
                || cursor == LoadCursorW(null_mut(), IDC_APPSTARTING))
        {
            let arrow = LoadCursorW(null_mut(), IDC_ARROW);
            if !arrow.is_null() {
                SetCursor(arrow);
            }
        }
    }
}

// A slow extension query has already consumed the feedback interval. Skip
// only the opening animation in that case. Never change system-wide settings
// or suppress notifications for delayed and owner-drawn submenus.
fn popup_flags(right_align: bool, build: std::time::Duration) -> u32 {
    let mut flags = (TPM_RETURNCMD | TPM_RIGHTBUTTON).0;
    if right_align {
        flags |= TPM_RIGHTALIGN.0;
    }
    if build >= std::time::Duration::from_millis(250) {
        flags |= TPM_NOANIMATION.0;
    }
    flags
}

// A separate owner avoids joining the pane's input queue. Keep it alive
// until command invocation and detach the COM site before destroying it.
pub(crate) struct PopupOwner {
    pub(crate) hwnd: HWND,
    pub(super) pane: HWND,
    pane_pid: u32,
    theme: Option<luciddesk_menu::ScopedTheme>,
    created: std::time::Instant,
}

impl PopupOwner {
    pub(crate) fn new(pane: HWND, theme: luciddesk_core::PanelTheme) -> Result<Self> {
        use luciddesk_core::PanelTheme;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

        let mut pane_pid = 0;
        if unsafe { GetWindowThreadProcessId(pane.0, &raw mut pane_pid) } == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let dark = match theme {
            PanelTheme::System | PanelTheme::Wallpaper => None,
            PanelTheme::Light => Some(false),
            PanelTheme::Dark => Some(true),
        };
        Self::proxy(
            pane,
            pane_pid,
            luciddesk_menu::apply_scoped_theme(pane.0, dark),
        )
    }

    pub(super) fn for_warmup() -> Result<Self> {
        Self::proxy(HWND::default(), 0, None)
    }

    fn proxy(
        pane: HWND,
        pane_pid: u32,
        theme: Option<luciddesk_menu::ScopedTheme>,
    ) -> Result<Self> {
        use std::ptr::null_mut;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, WS_EX_TOOLWINDOW, WS_POPUP,
        };
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                windows_sys::w!("STATIC"),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        Ok(Self {
            hwnd: HWND(hwnd),
            pane,
            pane_pid,
            theme,
            created: std::time::Instant::now(),
        })
    }

    pub(crate) fn track(
        &mut self,
        menu: HMENU,
        context: Option<&IContextMenu>,
        ready: impl FnOnce(HWND) -> Result<Option<POINT>>,
    ) -> Result<Option<(i32, POINT)>> {
        // The wait for button-up is intentional, not Shell build time.
        let build = self.created.elapsed();
        let Some(point) = ready(self.hwnd)? else {
            return Ok(None);
        };
        clear_file_menu_busy_cursor();
        let theme = self.theme.take();
        let _messages = match context {
            Some(context) => luciddesk_menu::MenuMessages::install(self.hwnd, context)?,
            None => None,
        };
        let _frame = luciddesk_menu::MenuFrame::install(self.pane, point, theme.as_ref());
        if !self.activate() {
            return Ok(None);
        }
        let right_align = unsafe { GetSystemMetrics(SM_MENUDROPALIGNMENT) } != 0;
        let choice = unsafe {
            TrackPopupMenuEx(
                menu,
                popup_flags(right_align, build),
                point.x,
                point.y,
                self.hwnd,
                None,
            )
        };
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(self.hwnd.0, WM_NULL, 0, 0);
        }
        Ok((choice.0 != 0 && self.pane_exists()).then_some((choice.0, point)))
    }

    fn pane_exists(&self) -> bool {
        let mut pid = 0;
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                self.pane.0,
                &raw mut pid,
            ) != 0
                && pid == self.pane_pid
        }
    }

    pub(super) fn release_for_rename(&self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, GetForegroundWindow,
        };
        if self.pane_pid != std::process::id()
            && unsafe { GetForegroundWindow() } == self.hwnd.0
            && self.pane_exists()
        {
            // Only the verified pane process can activate its inline editor.
            unsafe { AllowSetForegroundWindow(self.pane_pid) };
        }
    }

    fn activate(&self) -> bool {
        use windows_sys::Win32::UI::{
            Input::KeyboardAndMouse::{GetFocus, SetFocus},
            WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow},
        };
        unsafe {
            SetForegroundWindow(self.hwnd.0);
            let foreground = GetForegroundWindow();
            if !foreground.is_null() && foreground != self.hwnd.0 {
                return false;
            }
            SetFocus(self.hwnd.0);
            GetFocus() == self.hwnd.0
        }
    }
}

impl Drop for PopupOwner {
    fn drop(&mut self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DestroyWindow, GetForegroundWindow, IsWindowVisible, SetForegroundWindow,
        };
        unsafe {
            if GetForegroundWindow() == self.hwnd.0
                && self.pane_exists()
                && IsWindowVisible(self.pane.0) != 0
            {
                SetForegroundWindow(self.pane.0);
            }
            DestroyWindow(self.hwnd.0);
        }
    }
}
