use super::{ProgressDialogNote, normalized};
use crate::control_style as style;
use std::{fmt::Write, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{COLORREF, FreeLibrary, HMODULE, HWND},
    System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    UI::WindowsAndMessaging::SendMessageW,
};

const WM_USER: u32 = 0x0400;
const EM_SETBKGNDCOLOR: u32 = WM_USER + 67;
const EM_SETTEXTEX: u32 = WM_USER + 97;

pub(super) struct Library(HMODULE);

impl Library {
    pub fn load() -> Option<Self> {
        let handle = unsafe { LoadLibraryExW(windows_sys::w!("Msftedit.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        (!handle.is_null()).then(|| Self(handle))
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.0); }
    }
}

pub(super) fn plain_text(notes: &[ProgressDialogNote]) -> String {
    let mut plain = String::new();
    for note in notes {
        if !plain.is_empty() {
            plain.push('\n');
            if matches!(note, ProgressDialogNote::Heading(_)) {
                plain.push('\n');
            }
        }
        match note {
            ProgressDialogNote::Bullet(text) => {
                plain.push_str("• ");
                plain.push_str(text);
            }
            ProgressDialogNote::Heading(text) | ProgressDialogNote::Paragraph(text) => plain.push_str(text),
        }
    }
    normalized(&plain)
}

pub(super) unsafe fn set_text(edit: HWND, notes: &[ProgressDialogNote], family: &[u16], ink: COLORREF, heading: COLORREF, background: COLORREF) -> bool {
    #[repr(C)]
    struct SetTextEx {
        flags: u32,
        codepage: u32,
    }
    let settings = SetTextEx { flags: 0, codepage: 0 };
    let rtf = document(notes, family, ink, heading);
    unsafe {
        SendMessageW(edit, EM_SETBKGNDCOLOR, 0, background as isize);
        SendMessageW(edit, EM_SETTEXTEX, (&raw const settings) as usize, rtf.as_ptr() as isize) != 0
    }
}

fn document(notes: &[ProgressDialogNote], family: &[u16], ink: COLORREF, heading: COLORREF) -> String {
    let mut rtf = String::from("{\\rtf1\\ansi\\deff0\\uc1{\\fonttbl{\\f0\\fnil ");
    escape(&mut rtf, family.iter().copied().take_while(|&ch| ch != 0));
    rtf.push_str(";}}{\\colortbl ;");
    for color in [ink, heading] {
        let [r, g, b, _] = color.to_le_bytes();
        let _ = write!(rtf, "\\red{r}\\green{g}\\blue{b};");
    }
    rtf.push('}');
    let size = (style::TEXT * 1.5).round() as i32;
    for (index, note) in notes.iter().enumerate() {
        if index > 0 {
            rtf.push_str("\\par\n");
        }
        let _ = write!(rtf, "\\pard\\plain\\f0\\fs{size}\\cf1");
        let text = match note {
            ProgressDialogNote::Heading(text) => {
                let before = if index == 0 { 0 } else { 180 };
                let _ = write!(rtf, "\\b\\cf2\\fs{}\\sb{before}\\sa75 ", size + 3);
                text
            }
            ProgressDialogNote::Bullet(text) => {
                rtf.push_str("\\li330\\fi-225\\tx330\\sa66 \\u8226?\\tab ");
                text
            }
            ProgressDialogNote::Paragraph(text) => {
                rtf.push_str("\\sa75 ");
                text
            }
        };
        escape(&mut rtf, text.encode_utf16());
    }
    rtf.push_str("}\0");
    rtf
}

fn escape(rtf: &mut String, units: impl Iterator<Item = u16>) {
    for ch in units {
        match ch {
            0x5c | 0x7b | 0x7d => {
                rtf.push('\\');
                rtf.push(ch as u8 as char);
            }
            0x20..=0x7e => rtf.push(ch as u8 as char),
            0x00 => rtf.push_str("\\u9216?"),
            _ => { let _ = write!(rtf, "\\u{}?", ch as i16); }
        }
    }
}
