//! Resolve installed families without font substitution or fallback glyphs.
use std::sync::atomic::{AtomicBool, Ordering};
use windows::{
    Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_FACE_TYPE_CFF,
        DWRITE_FONT_FACE_TYPE_OPENTYPE_COLLECTION, DWRITE_FONT_FACE_TYPE_TRUETYPE,
        DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE, DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWriteCreateFactory, IDWriteFactory,
        IDWriteFontCollection, IDWriteFontFamily,
    },
    core::{BOOL, PCWSTR, w},
};

fn collection(refresh: bool) -> Option<IDWriteFontCollection> {
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let mut fonts = None;
        factory
            .GetSystemFontCollection(&raw mut fonts, refresh)
            .ok()?;
        fonts
    }
}

// All consumers, including the native EDIT and RichEdit adapters, must be
// able to represent the same family in their 32-unit, nul-terminated fields.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('@')
        && !name.contains('\0')
        && name.encode_utf16().count() < 32
}

fn regular_face(weight: DWRITE_FONT_WEIGHT, style: DWRITE_FONT_STYLE) -> bool {
    weight == DWRITE_FONT_WEIGHT_NORMAL && style == DWRITE_FONT_STYLE_NORMAL
}

// Stable names across UI language changes. DirectWrite also accepts localized
// aliases from preferences saved by the old Windows font enumeration.
fn family_name(family: &IDWriteFontFamily) -> Option<String> {
    unsafe {
        let names = family.GetFamilyNames().ok()?;
        let mut index = 0;
        let mut found = BOOL::default();
        names
            .FindLocaleName(w!("en-us"), &raw mut index, &raw mut found)
            .ok()?;
        if !found.as_bool() {
            index = 0;
        }
        let mut buffer = [0_u16; 32];
        let length = names.GetStringLength(index).ok()? as usize;
        if length >= buffer.len() {
            return None;
        }
        names.GetString(index, &mut buffer).ok()?;
        let name = String::from_utf16(&buffer[..length]).ok()?;
        valid_name(&name).then_some(name)
    }
}

struct Sample {
    codes: Vec<u32>,
    glyphs: Vec<u16>,
}

impl Sample {
    fn new(text: &str) -> Self {
        let codes: Vec<_> = text.chars().map(u32::from).collect();
        Self {
            glyphs: vec![0; codes.len()],
            codes,
        }
    }

    fn candidate(&mut self, family: &IDWriteFontFamily) -> Option<String> {
        unsafe {
            let font = family
                .GetFirstMatchingFont(
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                )
                .ok()?;
            // The closest face can be italic, bold or simulated.
            if !regular_face(font.GetWeight(), font.GetStyle())
                || font.GetSimulations().0 != 0
                || font.IsSymbolFont().as_bool()
            {
                return None;
            }
            let face = font.CreateFontFace().ok()?;
            if !matches!(
                face.GetType(),
                DWRITE_FONT_FACE_TYPE_CFF
                    | DWRITE_FONT_FACE_TYPE_TRUETYPE
                    | DWRITE_FONT_FACE_TYPE_OPENTYPE_COLLECTION
            ) {
                return None;
            }
            face.GetGlyphIndices(
                self.codes.as_ptr(),
                u32::try_from(self.codes.len()).ok()?,
                self.glyphs.as_mut_ptr(),
            )
            .ok()?;
            if self.glyphs.contains(&0) {
                return None;
            }
            family_name(family)
        }
    }
}

#[must_use]
pub fn resolve(name: &str, sample: &str) -> Option<String> {
    if !valid_name(name) {
        return None;
    }
    let fonts = collection(false)?;
    let wide = windows_sys::wide(name);
    let mut index = 0;
    let mut found = BOOL::default();
    unsafe {
        fonts
            .FindFamilyName(PCWSTR(wide.as_ptr()), &raw mut index, &raw mut found)
            .ok()?;
        if !found.as_bool() {
            return None;
        }
        Sample::new(sample).candidate(&fonts.GetFontFamily(index).ok()?)
    }
}

pub fn enumerate_candidates(sample: &str, default: &str, cancelled: &AtomicBool) -> Vec<String> {
    let mut names = Vec::new();
    if cancelled.load(Ordering::Relaxed) {
        return names;
    }
    let Some(fonts) = collection(true) else {
        return names;
    };
    let mut probe = Sample::new(sample);
    let count = unsafe { fonts.GetFontFamilyCount() };
    for index in 0..count {
        if cancelled.load(Ordering::Relaxed) {
            return Vec::new();
        }
        if let Ok(family) = unsafe { fonts.GetFontFamily(index) }
            && let Some(name) = probe.candidate(&family)
        {
            names.push(name);
        }
    }
    names.sort_by_cached_key(|name| name.to_lowercase());
    names.dedup_by(|a, b| a.to_lowercase() == b.to_lowercase());
    if let Some(index) = names.iter().position(|name| name == default) {
        names[..=index].rotate_right(1);
    }
    names
}

#[test]
fn regular_faces_exclude_weight_variants_and_italics() {
    for weight in (100..=900).step_by(100) {
        for style in 0..=2 {
            assert_eq!(
                regular_face(DWRITE_FONT_WEIGHT(weight), DWRITE_FONT_STYLE(style)),
                weight == 400 && style == 0
            );
        }
    }
}
