use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
    os::windows::ffi::OsStrExt,
    path::Path,
};
use windows_sys::Win32::{
    Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
    UI::Shell::{SHFILEINFOW, SHGFI_DISPLAYNAME, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW},
};

#[derive(Default)]
pub(super) struct Extensions {
    hidden: HashMap<OsString, bool>,
}

impl Extensions {
    pub(super) fn apply(&mut self, path: &Path, name: &mut String) {
        let Some(extension) = path.extension().filter(|ext| !ext.is_empty()) else {
            return;
        };
        let Some(dot) = name.rfind('.').filter(|&dot| dot > 0) else {
            return;
        };
        let hidden = if let Some(&hidden) = self.hidden.get(extension) {
            hidden
        } else {
            let mut extension = extension.to_owned();
            extension.make_ascii_lowercase();
            *self.hidden.entry(extension).or_insert_with_key(|ext| shell_hides_extension(ext))
        };
        if hidden {
            name.truncate(dot);
        }
    }
}

// Let the Shell resolve known file types and their individual visibility rules.
// A synthetic file name makes the answer reusable without opening real files.
fn shell_hides_extension(extension: &OsStr) -> bool {
    const STEM: &str = "LucidDeskFile";
    let probe: Vec<_> = STEM.encode_utf16()
        .chain(Some(u16::from(b'.')))
        .chain(extension.encode_wide())
        .chain(Some(0))
        .collect();
    let mut info = SHFILEINFOW::default();
    let result = unsafe {
        SHGetFileInfoW(
            probe.as_ptr(),
            FILE_ATTRIBUTE_NORMAL,
            &raw mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_DISPLAYNAME | SHGFI_USEFILEATTRIBUTES,
        )
    };
    result != 0
        && info.szDisplayName.iter().copied().take_while(|&c| c != 0).eq(STEM.encode_utf16())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_suffix_is_removed_after_the_last_dot_only() {
        let mut extensions = Extensions {
            hidden: HashMap::from([("txt".into(), true), ("example".into(), false)]),
        };
        for (name, expected) in [
            ("report.final.txt", "report.final"),
            ("报告.TXT", "报告"),
            ("file.example", "file.example"),
            (".txt", ".txt"),
            ("LICENSE", "LICENSE"),
        ] {
            let mut display_name = name.to_owned();
            extensions.apply(Path::new(name), &mut display_name);
            assert_eq!(display_name, expected);
        }
    }
}
