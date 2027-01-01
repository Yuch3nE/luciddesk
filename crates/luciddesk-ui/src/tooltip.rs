//! Shared native hover text; callers supply a client rectangle in physical pixels.
use crate::native_edit::EditFont;
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUNDSMALL,
    DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    UI::{
        Controls::{
            SetWindowTheme, TOOLTIPS_CLASSW, TTF_SUBCLASS, TTM_ACTIVATE, TTM_ADDTOOLW,
            TTM_NEWTOOLRECTW, TTM_POP, TTM_SETMARGIN, TTM_SETMAXTIPWIDTH, TTM_UPDATETIPTEXTW,
            TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW,
        },
        WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SendMessageW, WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_POPUP,
        },
    },
};

fn owner_is_dark(owner: HWND, fallback: fn() -> bool) -> bool {
    let mut dark = 0i32;
    let queried = unsafe {
        DwmGetWindowAttribute(
            windows::Win32::Foundation::HWND(owner),
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw mut dark).cast(),
            crate::native_size::<i32>(),
        )
        .is_ok()
    };
    if queried { dark != 0 } else { fallback() }
}

pub struct Tooltip {
    owner: HWND,
    hwnd: HWND,
    tool: TTTOOLINFOW,
    text: Vec<u16>,
    font: Option<EditFont>,
    font_family: String,
    dpi: u32,
    dark: Option<bool>,
    family: fn() -> String,
    fallback_dark: fn() -> bool,
}
impl Tooltip {
    /// Refresh host preferences on show so an existing tooltip follows theme and font changes.
    #[expect(
        clippy::not_unsafe_ptr_arg_deref,
        reason = "CreateWindowExW takes an opaque owner HWND"
    )]
    pub fn new(owner: HWND, family: fn() -> String, fallback_dark: fn() -> bool) -> Option<Self> {
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                TOOLTIPS_CLASSW,
                std::ptr::null(),
                WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
                0,
                0,
                0,
                0,
                owner,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let corner = DWMWCP_ROUNDSMALL;
            let _ = DwmSetWindowAttribute(
                windows::Win32::Foundation::HWND(hwnd),
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corner).cast(),
                crate::native_size::<windows::Win32::Graphics::Dwm::DWM_WINDOW_CORNER_PREFERENCE>(),
            );
            let mut text = vec![0u16];
            let mut tool = TTTOOLINFOW {
                cbSize: crate::native_size::<TTTOOLINFOW>(),
                uFlags: TTF_SUBCLASS,
                hwnd: owner,
                uId: 1,
                lpszText: text.as_mut_ptr(),
                ..Default::default()
            };
            if SendMessageW(hwnd, TTM_ADDTOOLW, 0, (&raw mut tool) as isize) == 0 {
                DestroyWindow(hwnd);
                return None;
            }
            let mut tip = Self {
                owner,
                hwnd,
                tool,
                text,
                font: None,
                font_family: String::new(),
                dpi: 0,
                dark: None,
                family,
                fallback_dark,
            };
            tip.sync_appearance();
            Some(tip)
        }
    }
    fn sync_appearance(&mut self) {
        let dark = owner_is_dark(self.owner, self.fallback_dark);
        let dpi = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(self.owner) }.max(96);
        let family = (self.family)();
        if self.dark != Some(dark) {
            unsafe {
                let dark_flag = i32::from(dark);
                let _ = DwmSetWindowAttribute(
                    windows::Win32::Foundation::HWND(self.hwnd),
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    (&raw const dark_flag).cast(),
                    crate::native_size::<i32>(),
                );
                let theme = if dark {
                    windows_sys::w!("DarkMode_Explorer")
                } else {
                    windows_sys::w!("Explorer")
                };
                let _ = SetWindowTheme(self.hwnd, theme, std::ptr::null());
            }
            self.dark = Some(dark);
        }
        if self.dpi != dpi || self.font_family != family {
            let pixels = |dip: u32| {
                i32::try_from((u64::from(dip) * u64::from(dpi) + 48) / 96).unwrap_or(i32::MAX)
            };
            if let Some(font) = EditFont::new(&family, pixels(12)) {
                font.apply(self.hwnd, false);
                self.font = Some(font);
                self.font_family = family;
            }
            let margin = RECT {
                left: pixels(6),
                top: pixels(4),
                right: pixels(6),
                bottom: pixels(4),
            };
            unsafe {
                SendMessageW(
                    self.hwnd,
                    TTM_SETMAXTIPWIDTH,
                    0,
                    isize::try_from(560 * u64::from(dpi) / 96).unwrap_or(isize::MAX),
                );
                SendMessageW(self.hwnd, TTM_SETMARGIN, 0, (&raw const margin) as isize);
            }
            self.dpi = dpi;
        }
    }
    pub fn hide(&mut self) {
        unsafe {
            SendMessageW(self.hwnd, TTM_POP, 0, 0);
            SendMessageW(self.hwnd, TTM_ACTIVATE, 0, 0);
        }
    }
    pub fn show(&mut self, text: &str, rect: RECT) {
        self.hide();
        self.sync_appearance();
        self.text.clear();
        self.text.extend(text.encode_utf16().chain(Some(0)));
        self.tool.lpszText = self.text.as_mut_ptr();
        self.tool.rect = rect;
        unsafe {
            SendMessageW(
                self.hwnd,
                TTM_NEWTOOLRECTW,
                0,
                (&raw mut self.tool) as isize,
            );
            SendMessageW(
                self.hwnd,
                TTM_UPDATETIPTEXTW,
                0,
                (&raw mut self.tool) as isize,
            );
            SendMessageW(self.hwnd, TTM_ACTIVATE, 1, 0);
        }
    }
}
impl Drop for Tooltip {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}
