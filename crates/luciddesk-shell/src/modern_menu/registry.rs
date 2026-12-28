//! Read-only Shell registrations. Missing or inaccessible entries are skipped.
use windows_registry::{CLASSES_ROOT, CURRENT_USER, LOCAL_MACHINE, Type, Value};

pub(super) struct Key(windows_registry::Key);

impl Key {
    pub(super) fn classes(path: &str) -> Option<Self> {
        CLASSES_ROOT.open(path).ok().map(Self)
    }

    pub(super) fn machine(path: &str) -> Option<Self> {
        LOCAL_MACHINE.open(path).ok().map(Self)
    }

    pub(super) fn user(path: &str) -> Option<Self> {
        CURRENT_USER.open(path).ok().map(Self)
    }

    pub(super) fn subkey(&self, path: &str) -> Option<Self> {
        self.0.open(path).ok().map(Self)
    }

    pub(super) fn subkeys(&self) -> impl Iterator<Item = String> {
        self.0.keys().into_iter().flatten()
    }

    pub(super) fn string(&self, name: &str) -> Option<String> {
        decode_string(&self.0.get_value(name).ok()?)
    }

    pub(super) fn dword(&self, name: &str) -> Option<u32> {
        decode_dword(&self.0.get_value(name).ok()?)
    }

    pub(super) fn string_values(&self) -> impl Iterator<Item = String> {
        self.0
            .values()
            .into_iter()
            .flatten()
            .filter_map(|(_, value)| decode_string(&value))
            .filter(|value| !value.is_empty())
    }
}

// Shell strings stop at the first NUL. Keep expandable paths unexpanded.
fn decode_string(value: &Value) -> Option<String> {
    let wide = value.as_wide();
    if wide.is_empty() || !matches!(value.ty(), Type::String | Type::ExpandString) {
        return None;
    }
    let end = wide.iter().position(|&u| u == 0).unwrap_or(wide.len());
    Some(String::from_utf16_lossy(&wide[..end]))
}

// get_u32 also accepts small QWORDs. Shell package IDs must be DWORDs.
fn decode_dword(value: &Value) -> Option<u32> {
    if value.ty() != Type::U32 {
        return None;
    }
    Some(u32::from_le_bytes(value.as_ref().try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_strings_preserve_expansions_and_stop_at_the_first_nul() {
        let mut path = Value::from(r"%USERPROFILE%\文件");
        path.set_ty(Type::ExpandString);
        assert_eq!(decode_string(&path).as_deref(), Some(r"%USERPROFILE%\文件"));
        let mut padded = Value::from([b'a', 0, 0, 0, b'b', 0]);
        padded.set_ty(Type::String);
        assert_eq!(decode_string(&padded).as_deref(), Some("a"));
        assert_eq!(decode_string(&Value::from("")), Some(String::new()));
        assert_eq!(decode_string(&Value::from(42u32)), None);
    }

    #[test]
    fn package_ids_require_a_four_byte_dword() {
        assert_eq!(decode_dword(&Value::from(42u32)), Some(42));
        assert_eq!(decode_dword(&Value::from(42u64)), None);
        assert_eq!(decode_dword(&Value::from([42, 0, 0, 0])), None);
        let mut short = Value::from([42]);
        short.set_ty(Type::U32);
        assert_eq!(decode_dword(&short), None);
    }
}
