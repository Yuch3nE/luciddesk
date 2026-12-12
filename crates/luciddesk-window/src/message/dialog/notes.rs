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
const EM_SETCHARFORMAT: u32 = WM_USER + 68;
const EM_SETTEXTEX: u32 = WM_USER + 97;
const SCF_ALL: usize = 4;
const CFM_FACE: u32 = 0x2000_0000;

// Win32 CHARFORMATW.
#[repr(C)]
#[derive(Default)]
pub(super) struct CharacterFormat {
    size: u32,
    mask: u32,
    pub(super) effects: u32,
    pub(super) height: i32,
    offset: i32,
    color: u32,
    charset: u8,
    pitch_and_family: u8,
    face: [u16; 32],
}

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
    let rtf = document(notes, ink, heading);
    unsafe {
        SendMessageW(edit, EM_SETBKGNDCOLOR, 0, background as isize);
        if SendMessageW(edit, EM_SETTEXTEX, (&raw const settings) as usize, rtf.as_ptr() as isize) == 0 {
            return false;
        }
        // RichEdit can emit Unicode escapes in the RTF font table as visible text.
        // Set only the face via UTF-16, preserving the per-run size, weight and color.
        let mut format = CharacterFormat {
            size: size_of::<CharacterFormat>() as u32,
            mask: CFM_FACE,
            ..Default::default()
        };
        let len = family.len().min(format.face.len() - 1);
        format.face[..len].copy_from_slice(&family[..len]);
        SendMessageW(edit, EM_SETCHARFORMAT, SCF_ALL, (&raw const format) as isize) != 0
    }
}

fn document(notes: &[ProgressDialogNote], ink: COLORREF, heading: COLORREF) -> String {
    let mut rtf = String::from("{\\rtf1\\ansi\\uc1{\\colortbl ;");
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
        let _ = write!(rtf, "\\pard\\plain\\fs{size}\\cf1");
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

#[cfg(test)]
pub(super) unsafe fn format_at(edit: HWND, index: usize) -> CharacterFormat {
    use windows_sys::Win32::UI::Controls::EM_SETSEL;
    const EM_GETCHARFORMAT: u32 = WM_USER + 58;
    const SCF_SELECTION: usize = 1;
    let mut format = CharacterFormat { size: size_of::<CharacterFormat>() as u32, ..Default::default() };
    unsafe {
        SendMessageW(edit, EM_SETSEL, index, (index + 1) as isize);
        SendMessageW(edit, EM_GETCHARFORMAT, SCF_SELECTION, (&raw mut format) as isize);
    }
    format
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    #[test]
    fn localized_font_names_stay_out_of_release_notes() {
        let _library = Library::load().expect("Msftedit.dll");
        let edit = unsafe {
            CreateWindowExW(
                0, windows_sys::w!("RICHEDIT50W"), null(),
                WS_POPUP | ES_MULTILINE as u32 | ES_READONLY as u32,
                0, 0, 640, 320, null_mut(), null_mut(), null_mut(), null(),
            )
        };
        assert!(!edit.is_null());
        let notes = [
            ProgressDialogNote::Paragraph("汇总自 0.28.9 以来的更新。".into()),
            ProgressDialogNote::Heading("桌面拖放、排序与自动分类".into()),
            ProgressDialogNote::Bullet(r"Windows {11} \ 🙂".into()),
        ];
        let family = super::super::wide("苹方-简");
        let mut text = [0u16; 128];
        let (ok, count, format) = unsafe {
            let ok = set_text(edit, &notes, &family, 0xeeeeee, 0xffffff, 0x202020);
            let count = GetWindowTextW(edit, text.as_mut_ptr(), text.len() as i32);
            let format = format_at(edit, 0);
            DestroyWindow(edit);
            (ok, count as usize, format)
        };
        assert!(ok);
        assert_eq!(
            String::from_utf16_lossy(&text[..count]),
            "汇总自 0.28.9 以来的更新。\r\n桌面拖放、排序与自动分类\r\n•\tWindows {11} \\ 🙂",
        );
        assert_eq!(format.color, 0xeeeeee);
        assert_eq!(&format.face[..family.len()], family.as_slice());
    }
}
