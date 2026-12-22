//! Versioned inventory shared by Settings, the CLI installer and the ZIP updater.
use ring::digest::{SHA256, digest};
use semver::Version;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::Path,
    sync::LazyLock,
};

pub const NAME: &str = "luciddesk-control";
pub const MANIFEST: &str = "references/manifest.md";
const BUNDLED: &[u8] = include_bytes!("../../../skills/luciddesk-control/references/manifest.md");
const MAX_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub manifest_version: u32,
    pub name: String,
    pub skill_version: Version,
    pub protocol_version: u32,
    pub files: BTreeMap<String, String>,
}

#[must_use]
pub fn bundled() -> &'static Manifest {
    static VALUE: LazyLock<Manifest> =
        LazyLock::new(|| serde_json::from_slice(BUNDLED).expect("compiled skill inventory"));
    &VALUE
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn metadata(path: &Path) -> io::Result<fs::Metadata> {
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    let linked = {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & REPARSE_POINT != 0
    };
    #[cfg(not(windows))]
    let linked = meta.is_symlink();
    if linked {
        return Err(invalid(format!("Linked Skill path: {}", path.display())));
    }
    Ok(meta)
}

fn read(path: &Path, remaining: &mut u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(*remaining + 1)
        .read_to_end(&mut bytes)?;
    *remaining = remaining
        .checked_sub(bytes.len() as u64)
        .ok_or_else(|| invalid("Oversized Skill"))?;
    Ok(bytes)
}

fn hash(bytes: &[u8]) -> String {
    use std::fmt::Write;
    digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .fold(String::with_capacity(64), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

fn supported_document(name: &str) -> bool {
    name == "SKILL.md"
        || name
            .strip_prefix("references/")
            .and_then(|file| file.strip_suffix(".md"))
            .is_some_and(|stem| {
                !stem.is_empty()
                    && stem.bytes().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-')
                    })
            })
}

/// Validate exact membership against actual directory entries. Never join a path
/// supplied by an untrusted manifest or silently skip local files.
/// # Errors
/// Reports missing, extra, modified, unsupported or linked files.
pub fn inspect(root: &Path) -> io::Result<Manifest> {
    if !metadata(root)?.is_dir() {
        return Err(invalid("Expected a Skill directory"));
    }
    let mut remaining = MAX_BYTES;
    let mut files = BTreeMap::new();
    let mut inventory = None;
    for dir in [root.to_owned(), root.join("references")] {
        if !metadata(&dir)?.is_dir() {
            return Err(invalid("Expected a references directory"));
        }
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            let meta = metadata(&path)?;
            if path == root.join("references") && meta.is_dir() {
                continue;
            }
            let name = path
                .strip_prefix(root)
                .map_err(|_| invalid("Invalid Skill path"))?
                .to_str()
                .ok_or_else(|| invalid("Invalid Unicode in Skill path"))?
                .replace(std::path::MAIN_SEPARATOR, "/");
            if !meta.is_file() || !supported_document(&name) {
                return Err(invalid(format!("Unexpected Skill entry: {name}")));
            }
            let bytes = read(&path, &mut remaining)?;
            if name == MANIFEST {
                inventory = Some(serde_json::from_slice::<Manifest>(&bytes)?);
            } else {
                files.insert(name, hash(&bytes));
            }
        }
    }
    let manifest =
        inventory.ok_or_else(|| invalid("Missing Skill manifest; preserve unversioned copies"))?;
    if manifest.manifest_version != 1
        || manifest.protocol_version != 1
        || manifest.name != NAME
        || !files.contains_key("SKILL.md")
        || !files.contains_key("references/installation.md")
    {
        return Err(invalid("Invalid or incompatible Skill manifest"));
    }
    if files != manifest.files {
        let changed = manifest
            .files
            .keys()
            .chain(files.keys())
            .find(|key| files.get(*key) != manifest.files.get(*key));
        return Err(invalid(format!(
            "Missing, modified or extra Skill file: {}",
            changed.map_or("?", String::as_str)
        )));
    }
    Ok(manifest)
}

/// # Errors
/// Reject a mismatched release even if it is internally consistent.
pub fn verify_bundled(root: &Path) -> io::Result<()> {
    if &inspect(root)? != bundled() || fs::read(root.join(MANIFEST))? != BUNDLED {
        return Err(invalid("Skill does not match this release"));
    }
    Ok(())
}
