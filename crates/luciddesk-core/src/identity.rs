//! Stable panel, monitor, and Shell identifiers.
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PanelId(u64);

impl PanelId {
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ShellIdentity {
    FileSystem {
        path: PathBuf,
        volume_id: Option<u64>,
        file_id: Option<u128>,
    },
    Namespace {
        parsing_name: String,
    },
}

impl ShellIdentity {
    /// A file or folder known only by its path. No filesystem lookup is performed.
    #[must_use]
    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        Self::FileSystem {
            path: path.into(),
            volume_id: None,
            file_id: None,
        }
    }

    fn stable_id(&self) -> Option<(u64, u128)> {
        match self {
            Self::FileSystem { volume_id: Some(volume), file_id: Some(file), .. } => {
                Some((*volume, *file))
            }
            _ => None,
        }
    }

    #[must_use]
    pub fn persistent_key(&self) -> String {
        match self {
            Self::FileSystem { path, .. } => match self.stable_id() {
                Some((volume_id, file_id)) => {
                    format!("fsid:{volume_id:016x}:{file_id:032x}")
                }
                None => format!("fs:{}", path_key(path)),
            },
            Self::Namespace { parsing_name } => {
                format!("shell:{}", parsing_name.to_lowercase())
            }
        }
    }

    /// Compares Shell identities by stable file ID or path. Path matching also handles
    /// filesystems without file IDs and files recreated at the same location.
    #[must_use]
    pub fn equivalent_to(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::FileSystem { path: left, .. }, Self::FileSystem { path: right, .. }) => {
                self.stable_id().is_some_and(|id| other.stable_id() == Some(id))
                    || paths_equal(left, right)
            }
            (
                Self::Namespace { parsing_name: left },
                Self::Namespace {
                    parsing_name: right,
                },
            ) => left.eq_ignore_ascii_case(right),
            _ => false,
        }
    }

    #[must_use]
    pub fn file_system_path(&self) -> Option<&Path> {
        match self {
            Self::FileSystem { path, .. } => Some(path),
            Self::Namespace { .. } => None,
        }
    }

    #[must_use]
    pub fn activation_name(&self) -> &OsStr {
        match self {
            Self::FileSystem { path, .. } => path.as_os_str(),
            Self::Namespace { parsing_name } => OsStr::new(parsing_name),
        }
    }
}

fn path_key(path: &Path) -> String {
    path.as_os_str().to_string_lossy().to_lowercase()
}

/// Batch lookup with the same first-match semantics as [`ShellIdentity::equivalent_to`].
/// Positions refer to insertion order. Rebuild after changing identities or reordering.
#[derive(Default)]
pub struct ShellIdentityIndex {
    files: HashMap<(u64, u128), usize>,
    paths: HashMap<String, usize>,
    namespaces: HashMap<String, usize>,
    len: usize,
}

impl<'a> FromIterator<&'a ShellIdentity> for ShellIdentityIndex {
    fn from_iter<T: IntoIterator<Item = &'a ShellIdentity>>(iter: T) -> Self {
        let iter = iter.into_iter();
        let capacity = iter.size_hint().0;
        let mut index = Self {
            files: HashMap::with_capacity(capacity),
            paths: HashMap::with_capacity(capacity),
            ..Self::default()
        };
        for identity in iter {
            index.push(identity);
        }
        index
    }
}

impl ShellIdentityIndex {
    pub fn push(&mut self, identity: &ShellIdentity) {
        if let Some(id) = identity.stable_id() {
            self.files.entry(id).or_insert(self.len);
        }
        match identity {
            ShellIdentity::FileSystem { path, .. } => {
                self.paths.entry(path_key(path)).or_insert(self.len);
            }
            ShellIdentity::Namespace { parsing_name } => {
                self.namespaces.entry(parsing_name.to_ascii_lowercase()).or_insert(self.len);
            }
        }
        self.len += 1;
    }

    #[must_use]
    pub fn position(&self, identity: &ShellIdentity) -> Option<usize> {
        match identity {
            ShellIdentity::FileSystem { path, .. } => {
                // A rename and a replacement can match different old entries.
                let by_id = identity.stable_id().and_then(|id| self.files.get(&id));
                let by_path = self.paths.get(&path_key(path));
                by_id.into_iter().chain(by_path).min().copied()
            }
            ShellIdentity::Namespace { parsing_name } => {
                self.namespaces.get(&parsing_name.to_ascii_lowercase()).copied()
            }
        }
    }
}

fn paths_equal(left: &Path, right: &Path) -> bool {
    if left.as_os_str() == right.as_os_str() { return true; }
    let left = left.as_os_str().to_string_lossy();
    let right = right.as_os_str().to_string_lossy();
    if left.is_ascii() && right.is_ascii() {
        left.eq_ignore_ascii_case(&right)
    } else {
        left.to_lowercase() == right.to_lowercase()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MonitorId(String);

impl MonitorId {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<u64> for PanelId {
    fn from(value: u64) -> Self {
        Self::new(value)
    }
}

impl From<PanelId> for u64 {
    fn from(value: PanelId) -> Self {
        value.get()
    }
}

impl std::fmt::Display for PanelId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

impl From<String> for MonitorId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for MonitorId {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl AsRef<str> for MonitorId {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl std::fmt::Display for MonitorId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Default for MonitorId {
    fn default() -> Self {
        Self::new("primary")
    }
}

#[cfg(test)]
mod path_comparison_tests {
    use super::*;

    #[test]
    fn index_matches_linear_search_even_when_id_and_path_disagree() {
        let file = |name: &str, volume_id, file_id| ShellIdentity::FileSystem {
            path: name.into(),
            volume_id,
            file_id,
        };
        let namespace = |name: &str| ShellIdentity::Namespace { parsing_name: name.into() };
        let identities = [
            file("Ä.txt", Some(1), Some(1)),
            file("Other", Some(1), Some(2)),
            file("ä.TXT", Some(1), Some(2)),
            file("Other", Some(1), Some(1)),
            file("Renamed", Some(1), Some(1)),
            file("DifferentVolume", Some(2), Some(1)),
            file("NoVolume", None, Some(1)),
            file("NoFile", Some(1), None),
            file("Ä.txt", None, None),
            namespace("Ä.txt"),
            namespace("Ä.TXT"),
            namespace("ä.txt"),
        ];
        let mut index = ShellIdentityIndex::default();
        for (at, identity) in identities.iter().enumerate() {
            index.push(identity);
            for query in &identities {
                let expected = identities[..=at].iter().position(|old| old.equivalent_to(query));
                assert_eq!(index.position(query), expected, "{query:?} at {at}");
            }
        }
    }

    #[test]
    fn fast_paths_preserve_unicode_and_ascii_comparison() {
        let paths = ["C:/Folder/File.txt", "c:/folder/file.TXT", "C:/OTHER.txt",
            "C:/\u{6587}\u{4ef6}.txt", "C:/\u{c4}.txt", "C:/\u{e4}.txt", "C:/\u{39f}\u{3a3}.txt",
            "C:/\u{3bf}\u{3c2}.txt", "C:/\u{130}.txt", "C:/i\u{307}.txt", "C:/a/../b", "C:/b"];
        for left in paths {
            for right in paths {
                assert_eq!(paths_equal(Path::new(left), Path::new(right)),
                    left.to_lowercase() == right.to_lowercase(), "{left} / {right}");
            }
        }
    }
}
