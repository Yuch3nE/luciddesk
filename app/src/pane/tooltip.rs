//! Shared native hover text; callers supply a client rectangle in physical pixels.
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUNDSMALL,
    DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{
        ANTIALIASED_QUALITY, CreateFontW, DEFAULT_CHARSET, DeleteObject, FW_NORMAL, HFONT,
    },
    UI::{
        Controls::{
            TOOLTIPS_CLASSW, TTF_SUBCLASS, TTM_ACTIVATE, TTM_ADDTOOLW, TTM_NEWTOOLRECTW, TTM_POP,
            TTM_SETMAXTIPWIDTH, TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW,
        },
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SendMessageW, WM_SETFONT, WS_EX_NOACTIVATE,
            WS_EX_TOPMOST, WS_POPUP,
        },
    },
};

const TTM_SETMARGIN: u32 = 0x0400 + 26;

windows_link::link!("uxtheme.dll" "system" fn SetWindowTheme(hwnd: HWND, app_name: *const u16, id_list: *const u16) -> i32);

fn owner_is_dark(owner: HWND) -> bool {
    let mut dark = 0i32;
    let queried = unsafe {
        DwmGetWindowAttribute(
            windows::Win32::Foundation::HWND(owner),
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw mut dark).cast(),
            size_of::<i32>() as u32,
        )
        .is_ok()
    };
    if queried {
        dark != 0
    } else {
        super::theme::is_dark(luciddesk_core::PanelTheme::System)
    }
}

pub(super) struct Tooltip {
    owner: HWND,
    hwnd: HWND,
    tool: TTTOOLINFOW,
    text: Vec<u16>,
    font: HFONT,
    font_family: String,
    dpi: u32,
    dark: Option<bool>,
}
impl Tooltip {
    pub(super) fn new(owner: HWND) -> Option<Self> {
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
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corner).cast(),
                size_of_val(&corner) as u32,
            );
            let mut text = vec![0u16];
            let mut tool = TTTOOLINFOW {
                cbSize: size_of::<TTTOOLINFOW>() as u32,
                uFlags: TTF_SUBCLASS,
                hwnd: owner,
                uId: 1,
                lpszText: text.as_mut_ptr(),
                ..Default::default()
            };
            SendMessageW(hwnd, TTM_ADDTOOLW, 0, (&raw mut tool) as isize);
            let mut tip = Self {
                owner,
                hwnd,
                tool,
                text,
                font: std::ptr::null_mut(),
                font_family: String::new(),
                dpi: 0,
                dark: None,
            };
            tip.sync_appearance();
            Some(tip)
        }
    }
    fn sync_appearance(&mut self) {
        let dark = owner_is_dark(self.owner);
        let dpi = unsafe { GetDpiForWindow(self.owner) }.max(96);
        let family = super::fonts::family();
        if self.dark != Some(dark) {
            unsafe {
                let dark_flag = i32::from(dark);
                let _ = DwmSetWindowAttribute(
                    windows::Win32::Foundation::HWND(self.hwnd),
                    DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                    (&raw const dark_flag).cast(),
                    size_of_val(&dark_flag) as u32,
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
            let scale = dpi as f32 / 96.0;
            let face: Vec<u16> = family.encode_utf16().chain([0]).collect();
            let font = unsafe {
                CreateFontW(
                    -((12.0 * scale).round() as i32),
                    0,
                    0,
                    0,
                    FW_NORMAL as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    ANTIALIASED_QUALITY as u32,
                    0,
                    face.as_ptr(),
                )
            };
            if !font.is_null() {
                unsafe {
                    SendMessageW(self.hwnd, WM_SETFONT, font as usize, 0);
                    if !self.font.is_null() {
                        DeleteObject(self.font);
                    }
                }
                self.font = font;
                self.font_family = family;
            }
            let margin = RECT {
                left: (6.0 * scale).round() as i32,
                top: (4.0 * scale).round() as i32,
                right: (6.0 * scale).round() as i32,
                bottom: (4.0 * scale).round() as i32,
            };
            unsafe {
                SendMessageW(
                    self.hwnd,
                    TTM_SETMAXTIPWIDTH,
                    0,
                    (560.0 * scale) as isize,
                );
                SendMessageW(self.hwnd, TTM_SETMARGIN, 0, (&raw const margin) as isize);
            }
            self.dpi = dpi;
        }
    }
    pub(super) fn hide(&mut self) {
        unsafe {
            SendMessageW(self.hwnd, TTM_POP, 0, 0);
            SendMessageW(self.hwnd, TTM_ACTIVATE, 0, 0);
        }
    }
    pub(super) fn show(&mut self, text: &str, rect: RECT) {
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
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
        }
    }
}
