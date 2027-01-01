use super::{ProgressDialogNote, normalized};
use crate::dialogs::ProgressNoteTone;
use std::{fmt::Write, ptr::null_mut};
use windows::{Win32::Foundation::HMODULE, core::Owned};
use windows_sys::Win32::{
    Foundation::{COLORREF, HWND},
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

pub(super) fn load_library() -> Option<Owned<HMODULE>> {
    let handle = unsafe {
        LoadLibraryExW(
            windows_sys::w!("Msftedit.dll"),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    (!handle.is_null()).then(|| unsafe { Owned::new(HMODULE(handle)) })
}

pub(super) fn plain_text(notes: &[ProgressDialogNote]) -> String {
    let mut plain = String::new();
    for note in notes {
        if !plain.is_empty() {
            plain.push('\n');
            if matches!(
                note,
                ProgressDialogNote::Heading(_)
                    | ProgressDialogNote::Section { .. }
                    | ProgressDialogNote::Callout { .. }
            ) {
                plain.push('\n');
            }
        }
        match note {
            ProgressDialogNote::Bullet(text) => {
                plain.push_str("• ");
                plain.push_str(text);
            }
            ProgressDialogNote::Heading(text) | ProgressDialogNote::Paragraph(text) => {
                plain.push_str(text);
            }
            ProgressDialogNote::Summary { meta, counts } => {
                plain.push_str(meta);
                for (label, _) in counts {
                    let _ = write!(plain, "  ·  {label}");
                }
            }
            ProgressDialogNote::Section { title, count } => {
                let _ = write!(plain, "{title} ({count})");
            }
            ProgressDialogNote::TaggedBullet { tag, text, .. } => {
                let _ = write!(plain, "[{tag}] ");
                push_plain_inline(&mut plain, text);
            }
            ProgressDialogNote::Callout { title, text } => {
                let _ = write!(plain, "[{title}] ");
                push_plain_inline(&mut plain, text);
            }
        }
    }
    normalized(&plain)
}

pub(super) unsafe fn set_text(
    edit: HWND,
    notes: &[ProgressDialogNote],
    family: &[u16],
    ink: COLORREF,
    heading: COLORREF,
    accent: COLORREF,
    background: COLORREF,
) -> bool {
    #[repr(C)]
    struct SetTextEx {
        flags: u32,
        codepage: u32,
    }
    let settings = SetTextEx {
        flags: 0,
        codepage: 0,
    };
    let rtf = document(notes, ink, heading, accent, background);
    unsafe {
        SendMessageW(edit, EM_SETBKGNDCOLOR, 0, background as isize);
        if SendMessageW(
            edit,
            EM_SETTEXTEX,
            (&raw const settings) as usize,
            rtf.as_ptr() as isize,
        ) == 0
        {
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
        SendMessageW(
            edit,
            EM_SETCHARFORMAT,
            SCF_ALL,
            (&raw const format) as isize,
        ) != 0
    }
}

fn is_dark_colorref(color: COLORREF) -> bool {
    let [r, g, b, _] = color.to_le_bytes();
    (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) < 128_000
}

fn rgb_colorref(r: u8, g: u8, b: u8) -> COLORREF {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)
}

fn tone_cf(tone: ProgressNoteTone) -> u8 {
    match tone {
        ProgressNoteTone::Feature => 5,
        ProgressNoteTone::Improvement => 4,
        ProgressNoteTone::Fix => 6,
        ProgressNoteTone::Performance => 7,
        ProgressNoteTone::Docs => 8,
        ProgressNoteTone::Packaging => 9,
        ProgressNoteTone::Removed => 10,
        ProgressNoteTone::Warning => 6,
        ProgressNoteTone::Neutral => 3,
    }
}

fn document(
    notes: &[ProgressDialogNote],
    ink: COLORREF,
    heading: COLORREF,
    accent: COLORREF,
    background: COLORREF,
) -> String {
    let dark = is_dark_colorref(background);
    // Color table indices (1-based) — calm, high-contrast semantic colors without boxy highlight fills:
    // 1: body ink, 2: heading ink, 3: muted, 4: accent/improvement,
    // 5: feature (emerald), 6: fix/warning (amber), 7: performance (violet),
    // 8: docs (cyan), 9: packaging (indigo), 10: removed (rose).
    let palette = if dark {
        [
            ink,
            heading,
            rgb_colorref(160, 171, 188),
            accent,
            rgb_colorref(110, 231, 183),
            rgb_colorref(252, 211, 77),
            rgb_colorref(196, 181, 253),
            rgb_colorref(103, 232, 249),
            rgb_colorref(165, 180, 252),
            rgb_colorref(253, 164, 175),
        ]
    } else {
        [
            ink,
            heading,
            rgb_colorref(96, 108, 124),
            accent,
            rgb_colorref(5, 122, 85),
            rgb_colorref(180, 83, 9),
            rgb_colorref(109, 40, 217),
            rgb_colorref(14, 116, 144),
            rgb_colorref(67, 56, 202),
            rgb_colorref(190, 18, 60),
        ]
    };

    let mut rtf = String::from("{\\rtf1\\ansi\\uc1{\\colortbl ;");
    for color in palette {
        let [r, g, b, _] = color.to_le_bytes();
        let _ = write!(rtf, "\\red{r}\\green{g}\\blue{b};");
    }
    rtf.push('}');
    // RTF sizes are half-points. RichEdit scales them with the monitor DPI.
    let (size, meta_size, heading_size) = (19, 18, 22);

    for (index, note) in notes.iter().enumerate() {
        if index > 0 {
            rtf.push_str("\\par\n");
        }
        let _ = write!(rtf, "\\pard\\plain\\fs{size}\\cf1");
        match note {
            ProgressDialogNote::Heading(text) => {
                let before = if index == 0 { 0 } else { 130 };
                let _ = write!(rtf, "\\b\\cf2\\fs{heading_size}\\sb{before}\\sa60 ");
                escape(&mut rtf, text.encode_utf16());
            }
            ProgressDialogNote::Bullet(text) => {
                rtf.push_str("\\li330\\fi-225\\tx330\\sa66 \\u8226?\\tab ");
                escape(&mut rtf, text.encode_utf16());
            }
            ProgressDialogNote::Paragraph(text) => {
                rtf.push_str("\\sa75 ");
                escape(&mut rtf, text.encode_utf16());
            }
            ProgressDialogNote::Summary { meta, counts } => {
                let _ = write!(rtf, "\\sa75\\fs{meta_size}\\cf3 ");
                escape(&mut rtf, meta.encode_utf16());
                for (label, tone) in counts {
                    let cf = tone_cf(*tone);
                    let _ = write!(rtf, "   {{\\cf{cf}\\b \\u9679? }}");
                    rtf.push_str("{\\cf3 ");
                    escape(&mut rtf, label.encode_utf16());
                    rtf.push('}');
                }
            }
            ProgressDialogNote::Section { title, count } => {
                let before = if index == 0 { 0 } else { 150 };
                let _ = write!(
                    rtf,
                    "\\sb{before}\\sa60\\fs{heading_size}\\b\\cf4 \\u9613? \\cf2 "
                );
                escape(&mut rtf, title.encode_utf16());
                let _ = write!(rtf, "\\b0\\cf3\\fs{meta_size}  ({count})");
            }
            ProgressDialogNote::TaggedBullet { tag, tone, text } => {
                let cf = tone_cf(*tone);
                // Align wrapped lines cleanly under the sentence using a tab stop after the tag.
                let cjk = tag.chars().any(|c| u32::from(c) >= 0x2E80);
                let indent = if cjk { 660 } else { 1360 };
                let _ = write!(
                    rtf,
                    "\\li{indent}\\fi-{indent}\\tx{indent}\\sa66\\sl258\\slmult1 {{\\fs{meta_size}\\b\\cf{cf} "
                );
                escape(&mut rtf, tag.encode_utf16());
                rtf.push_str("}\\tab ");
                write_rich_inline(&mut rtf, text);
            }
            ProgressDialogNote::Callout { title, text } => {
                let before = if index == 0 { 0 } else { 60 };
                let _ = write!(
                    rtf,
                    "\\sb{before}\\sa60\\sl258\\slmult1 {{\\b\\cf6 \\u9613? "
                );
                escape(&mut rtf, title.encode_utf16());
                rtf.push_str("}  ");
                write_rich_inline(&mut rtf, text);
            }
        }
    }
    rtf.push_str("}\0");
    rtf
}

fn write_rich_inline(rtf: &mut String, mut text: &str) {
    while !text.is_empty() {
        let next_bold = text.find("**");
        let next_code = text.find('`');
        let pick_bold = match (next_bold, next_code) {
            (Some(b), Some(c)) => b < c,
            (Some(_), None) => true,
            _ => false,
        };
        if pick_bold {
            let b = next_bold.unwrap();
            if b > 0 {
                escape(rtf, text[..b].encode_utf16());
            }
            let rest = &text[b + 2..];
            if let Some(end) = rest.find("**") {
                if end > 0 {
                    rtf.push_str("{\\b\\cf2 ");
                    escape(rtf, rest[..end].encode_utf16());
                    rtf.push('}');
                }
                text = &rest[end + 2..];
            } else {
                escape(rtf, "**".encode_utf16());
                text = rest;
            }
        } else if let Some(c) = next_code {
            if c > 0 {
                escape(rtf, text[..c].encode_utf16());
            }
            let rest = &text[c + 1..];
            if let Some(end) = rest.find('`') {
                if end > 0 {
                    rtf.push_str("{\\cf4 ");
                    escape(rtf, rest[..end].encode_utf16());
                    rtf.push('}');
                }
                text = &rest[end + 1..];
            } else {
                escape(rtf, "`".encode_utf16());
                text = rest;
            }
        } else {
            escape(rtf, text.encode_utf16());
            break;
        }
    }
}

fn push_plain_inline(out: &mut String, text: &str) {
    let stripped = text.replace("**", "").replace('`', "");
    out.push_str(&stripped);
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
            _ => {
                let _ = write!(rtf, "\\u{}?", ch as i16);
            }
        }
    }
}

#[cfg(test)]
pub(super) unsafe fn format_at(edit: HWND, index: usize) -> CharacterFormat {
    use windows_sys::Win32::UI::Controls::EM_SETSEL;
    const EM_GETCHARFORMAT: u32 = WM_USER + 58;
    const SCF_SELECTION: usize = 1;
    let mut format = CharacterFormat {
        size: size_of::<CharacterFormat>() as u32,
        ..Default::default()
    };
    unsafe {
        SendMessageW(edit, EM_SETSEL, index, (index + 1) as isize);
        SendMessageW(
            edit,
            EM_GETCHARFORMAT,
            SCF_SELECTION,
            (&raw mut format) as isize,
        );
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
        let _library = load_library().expect("Msftedit.dll");
        let edit = unsafe {
            CreateWindowExW(
                0,
                windows_sys::w!("RICHEDIT50W"),
                null(),
                WS_POPUP | ES_MULTILINE as u32 | ES_READONLY as u32,
                0,
                0,
                640,
                320,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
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
            let ok = set_text(
                edit, &notes, &family, 0xeeeeee, 0xffffff, 0xffaa00, 0x202020,
            );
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

    #[test]
    fn renders_rich_sections_tags_callouts_and_inline_markup() {
        let _library = load_library().expect("Msftedit.dll");
        let edit = unsafe {
            CreateWindowExW(
                0,
                windows_sys::w!("RICHEDIT50W"),
                null(),
                WS_POPUP | ES_MULTILINE as u32 | ES_READONLY as u32,
                0,
                0,
                640,
                320,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        assert!(!edit.is_null());
        let notes = [
            ProgressDialogNote::Summary {
                meta: "1 个主题 · 1 项更新".into(),
                counts: vec![("新增 1".into(), ProgressNoteTone::Feature)],
            },
            ProgressDialogNote::Section {
                title: "全新液态玻璃材质".into(),
                count: 1,
            },
            ProgressDialogNote::TaggedBullet {
                tag: "新增".into(),
                tone: ProgressNoteTone::Feature,
                text: "选择 **液态玻璃** 并按 `Esc` 取消。".into(),
            },
            ProgressDialogNote::Callout {
                title: "升级提示".into(),
                text: "保留原有 `data` 文件夹。".into(),
            },
        ];
        let family = super::super::wide("Segoe UI");
        let mut text = [0u16; 256];
        let (ok, count) = unsafe {
            let ok = set_text(
                edit, &notes, &family, 0x222222, 0x111111, 0xd86325, 0xffffff,
            );
            let count = GetWindowTextW(edit, text.as_mut_ptr(), text.len() as i32);
            DestroyWindow(edit);
            (ok, count as usize)
        };
        assert!(ok);
        let rendered = String::from_utf16_lossy(&text[..count]);
        assert!(rendered.contains("1 个主题 · 1 项更新"));
        assert!(rendered.contains("新增 1"));
        assert!(rendered.contains("全新液态玻璃材质 (1)"));
        assert!(rendered.contains("新增\t选择 液态玻璃 并按 Esc 取消。"));
        assert!(!rendered.contains("**"));
        assert!(!rendered.contains('`'));
    }
}
