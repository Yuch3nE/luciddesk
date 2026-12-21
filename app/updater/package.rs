//! Validate ZIP contents, installation targets and free space before shutdown.
mod transaction;

pub use transaction::replace;
use crate::{Result, distribution::no_links};
use serde::Deserialize;
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
use windows_sys::Win32::{
    Foundation::{GENERIC_READ, GENERIC_WRITE},
    Storage::FileSystem::{
        DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
    },
};

#[derive(Deserialize, PartialEq, Eq)]
pub struct Build {
    pub version: String,
    pub architecture: String,
    pub portable: bool,
    pub files: Vec<OwnedFile>,
    #[serde(default, rename = "skillVersion")]
    skill_version: Option<String>,
    #[serde(default, rename = "completeFileList")]
    complete_file_list: bool,
    #[serde(default, rename = "signalsReady")]
    pub signals_ready: bool,
}
#[derive(Deserialize, PartialEq, Eq)]
pub struct OwnedFile {
    pub file: String,
    sha256: Option<String>,
}
pub fn build(root: &Path) -> Result<Build> {
    let bytes = fs::read(root.join("build.json"))?;
    parse_build(&bytes)
}

fn parse_build(bytes: &[u8]) -> Result<Build> {
    let mut build: Build = serde_json::from_slice(bytes.trim_prefix(&[0xef, 0xbb, 0xbf]))?;
    for owned in &mut build.files {
        if owned.file.contains('\\') {
            owned.file = owned.file.replace('\\', "/");
        }
    }
    Ok(build)
}

pub struct StagedFile {
    relative: String,
    size: u64,
    handle: File,
    // A path missing at preflight may only be created, never backed up and replaced.
    existed: bool,
}

impl StagedFile {
    fn is_binary(&self) -> bool {
        self.relative.rsplit_once('.').is_some_and(|(_, ext)| {
            ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("dll")
        })
    }
}

fn update_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options
        .write(true)
        .access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    options
}

fn protected_file(path: &Path, create: bool) -> io::Result<File> {
    let file = update_options()
        .share_mode(FILE_SHARE_READ)
        .create_new(create)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other(format!(
            "Invalid update file: {}",
            path.display()
        )));
    }
    Ok(file)
}

fn named_file(name: &str, suffix: &str) -> bool {
    let Some(stem) = name.strip_suffix(suffix) else { return false };
    if stem.is_empty() || !stem.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)) {
        return false;
    }
    match stem.len() {
        3 => !["AUX", "CON", "PRN", "NUL"].iter().any(|s| stem.eq_ignore_ascii_case(s)),
        4 if stem.as_bytes()[3].is_ascii_digit() => {
            !["COM", "LPT"].iter().any(|s| stem[..3].eq_ignore_ascii_case(s))
        }
        _ => true,
    }
}

pub(crate) const REQUIRED_BINARIES: [&str; 4] = [
    "luciddesk.exe",
    "luciddesk-cli.exe",
    "updater.exe",
    "luciddesk_explorer.dll",
];

fn allowed(name: &str) -> bool {
    if REQUIRED_BINARIES.contains(&name) {
        return true;
    }
    matches!(
        name,
        "build.json"
            | "portable"
            | "LICENSE"
            | "protocol.schema.json"
            | "Refresh-App-Icon.ps1"
            | "README.md"
            | "cli.md"
            | "usage.md"
            | "usage.en.md"
            | "brand.md"
            | "installer.md"
            | "portable.md"
            | "CHANGELOG.md"
            | "CHANGELOG.en.md"
            | "PRIVACY.md"
            | "PRIVACY.en.md"
            | "skills/luciddesk-control/SKILL.md"
    ) || name
        .strip_prefix("plugins/")
        .is_some_and(|s| named_file(s, ".dll"))
        || name
            .strip_prefix("skills/luciddesk-control/references/")
            .is_some_and(|s| named_file(s, ".md"))
}

pub fn extract(
    file: &mut File,
    stage: &Path,
    version: &str,
    portable: bool,
    canceled: &impl Fn() -> bool,
) -> Result<Vec<StagedFile>> {
    let mut zip = zip::ZipArchive::new(file)?;
    if zip.len() > 4096 {
        return Err("Oversized ZIP directory".into());
    }
    no_links(stage)?;
    fs::create_dir_all(stage)?;
    let mut files = Vec::with_capacity(zip.len());
    let mut remaining = 1024u64 * 1024 * 1024;
    let mut prefix = None;
    let mut staged_build = None;
    let mut buffer = vec![0; 64 * 1024];
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        let name = entry.name()?.replace('\\', "/");
        if name.ends_with('/') {
            continue;
        }
        let (folder, rel) = name.split_once('/').ok_or("Invalid ZIP layout")?;
        if !folder.starts_with("LucidDesk-")
            || prefix.get_or_insert_with(|| folder.to_owned()) != folder
            || !allowed(rel)
            || entry.is_symlink()
            || entry.size() > remaining
        {
            return Err(format!("Invalid ZIP entry: {name}").into());
        }
        let size = entry.size();
        if rel == "build.json" && size > 2 * 1024 * 1024 {
            return Err("Oversized build manifest".into());
        }
        let path = stage.join(rel);
        no_links(&path)?;
        if rel.contains('/') {
            fs::create_dir_all(path.parent().unwrap())?;
        }
        let mut out = protected_file(&path, true)?;
        let mut entry = entry.take(size + 1);
        let mut written = 0;
        loop {
            if canceled() { return Err("Update canceled".into()); }
            let count = entry.read(&mut buffer)?;
            if count == 0 { break; }
            out.write_all(&buffer[..count])?;
            written += count as u64;
        }
        if written != size {
            return Err("Incorrect ZIP entry size".into());
        }
        out.sync_all()?;
        if rel == "build.json" {
            let mut bytes = vec![0; usize::try_from(size)?];
            out.rewind()?;
            out.read_exact(&mut bytes)?;
            staged_build = Some(parse_build(&bytes)?);
        }
        remaining -= size;
        files.push(StagedFile {
            relative: rel.to_owned(),
            size,
            handle: out,
            existed: false,
        });
    }
    for required in REQUIRED_BINARIES {
        if !files.iter().any(|file| file.relative == required) {
            return Err(format!("Missing {required}").into());
        }
    }
    let b = staged_build.ok_or("Missing build.json")?;
    if b.version != version
        || b.architecture != "windows-x64"
        || b.portable != portable
        || files.iter().any(|file| file.relative == "portable") != portable
    {
        return Err("ZIP does not match this installation".into());
    }
    check_skill(stage, &b, &files)?;
    Ok(files)
}

fn check_skill(stage: &Path, build: &Build, files: &[StagedFile]) -> Result<()> {
    const PREFIX: &str = "skills/luciddesk-control/";
    let mut advertised = HashSet::new();
    for name in build.files.iter().filter_map(|file| file.file.strip_prefix(PREFIX)) {
        if !advertised.insert(name) {
            return Err("Duplicate Skill entry in build.json".into());
        }
    }
    let actual: HashSet<_> = files.iter()
        .filter_map(|file| file.relative.strip_prefix(PREFIX)).collect();
    if actual != advertised {
        return Err("ZIP Skill files do not match build.json".into());
    }
    // Older releases shipped Markdown only. A newer app may carry a newer
    // skill version, so validate against the incoming inventory.
    if actual.contains(luciddesk_skill::MANIFEST) || build.skill_version.is_some() {
        let inventory = luciddesk_skill::inspect(&stage.join(PREFIX))?;
        let version = inventory.skill_version.to_string();
        if build.skill_version.as_ref() != Some(&version) {
            return Err("ZIP Skill version does not match build.json".into());
        }
    }
    Ok(())
}

pub fn check_targets(root: &Path, files: &mut [StagedFile], build: &Build) -> Result<()> {
    if build.skill_version.is_some()
        && !files.iter().any(|file| file.relative == "skills/luciddesk-control/references/manifest.md")
    {
        return Err("Update would remove the versioned Skill".into());
    }
    let owned: HashSet<_> = build.files.iter()
        .map(|file| file.file.to_ascii_lowercase())
        .collect();
    for file in files.iter_mut() {
        let rel = &file.relative;
        let target = root.join(rel);
        no_links(&target)?;
        let exists = target.try_exists()?;
        // Releases before completeFileList omitted the top-level manuals.
        let legacy = !build.complete_file_list && !rel.contains('/');
        if exists && !legacy && rel != "build.json" && !owned.contains(&rel.to_ascii_lowercase()) {
            return Err(format!("Existing user file: {}", target.display()).into());
        }
        file.existed = exists;
    }
    check_space(root, files)
}

pub fn check_space(root: &Path, files: &[StagedFile]) -> Result<()> {
    // The archive and staged files already occupy disk space. Only EXE/DLL
    // copies require another full allocation on the installation volume.
    let required = files.iter().filter(|f| f.is_binary()).map(|f| f.size).sum();
    ensure_space(required, crate::platform::available_space(root)?)
}

fn ensure_space(required: u64, available: u64) -> Result<()> {
    if available < required {
        return Err(format!(
            "Insufficient disk space for the update: {required} bytes required, {available} available"
        ).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Seek, Write};
    #[test]
    fn zip_upgrades_protect_the_staged_payload_and_preserve_data() {
        for portable in [true, false] {
            let root = tempfile::tempdir().unwrap();
            let work = tempfile::Builder::new()
                .prefix(crate::distribution::UPDATE_WORK_PREFIX)
                .tempdir_in(root.path())
                .unwrap();
            let stage = work.path().join("new");
            let mut file = tempfile::tempfile().unwrap();
            let mut zip = zip::ZipWriter::new(&mut file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for name in [
                "luciddesk.exe",
                "updater.exe",
                "luciddesk_explorer.dll",
                "luciddesk-cli.exe",
                "build.json",
                "portable",
            ] {
                if name == "portable" && !portable {
                    continue;
                }
                zip.start_file(format!("LucidDesk-99.0.1/{name}"), options)
                    .unwrap();
                if name == "build.json" {
                    serde_json::to_writer(&mut zip,&serde_json::json!({"version":"99.0.1","architecture":"windows-x64","portable":portable,"files":[]})).unwrap();
                } else {
                    zip.write_all(b"new").unwrap();
                }
            }
            zip.finish().unwrap();
            file.rewind().unwrap();
            let mut paths = extract(&mut file, &stage, "99.0.1", portable, &|| false).unwrap();
            fs::create_dir(root.path().join("data")).unwrap();
            fs::write(root.path().join("data/workspace.db"), b"layout").unwrap();
            let updater = root.path().join("updater.exe");
            fs::write(&updater, b"old").unwrap();
            let mut build = build(&stage).unwrap();
            // A legacy pair is supported, but an upgrade must not remove an
            // installed versioned Skill even if both incoming declarations are absent.
            build.skill_version = Some("1.0.0".into());
            assert!(check_targets(root.path(), &mut paths, &build).is_err());
            build.skill_version = None;
            assert!(fs::write(stage.join("updater.exe"), b"changed").is_err());
            assert!(fs::rename(stage.join("updater.exe"), stage.join("renamed.exe")).is_err());
            check_targets(root.path(), &mut paths, &build).unwrap();
            replace(root.path(), work.path(), &paths, &build).unwrap();
            drop(paths);
            assert!(
                crate::distribution::interrupted_update(root.path())
                    .unwrap()
                    .is_none()
            );
            for name in REQUIRED_BINARIES {
                assert_eq!(fs::read(root.path().join(name)).unwrap(), b"new");
                assert_eq!(fs::read(stage.join(name)).unwrap(), b"new");
            }
            assert!(!stage.join("build.json").exists());
            assert_eq!(root.path().join("portable").exists(), portable);
            assert_eq!(
                fs::read(root.path().join("data/workspace.db")).unwrap(),
                b"layout"
            );
        }
    }
    #[test]
    fn zip_requires_a_complete_consistent_skill_before_replacement() {
        const PREFIX: &str = "skills/luciddesk-control/";
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(PREFIX);
        let inventory = luciddesk_skill::bundled();
        for case in ["valid", "wrong version", "modified", "omitted", "duplicate", "no manifest"] {
            let stage = tempfile::tempdir().unwrap();
            let mut file = tempfile::tempfile().unwrap();
            let mut zip = zip::ZipWriter::new(&mut file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for name in REQUIRED_BINARIES {
                zip.start_file(format!("LucidDesk-99/{name}"), options).unwrap();
                zip.write_all(b"new").unwrap();
            }
            let mut files = Vec::new();
            for name in inventory.files.keys().map(String::as_str)
                .chain([luciddesk_skill::MANIFEST])
            {
                if case == "no manifest" && name == luciddesk_skill::MANIFEST {
                    continue;
                }
                let relative = format!("{PREFIX}{name}");
                files.push(serde_json::json!({"file":relative}));
                if case == "omitted" && name == "SKILL.md" {
                    continue;
                }
                zip.start_file(format!("LucidDesk-99/{relative}"), options).unwrap();
                zip.write_all(&fs::read(source.join(name)).unwrap()).unwrap();
                if case == "modified" && name == "SKILL.md" {
                    zip.write_all(b"changed").unwrap();
                }
            }
            if case == "duplicate" {
                files.push(files[0].clone());
            }
            let version = if case == "wrong version" {
                "invalid".to_owned()
            } else {
                inventory.skill_version.to_string()
            };
            zip.start_file("LucidDesk-99/build.json", options).unwrap();
            serde_json::to_writer(&mut zip, &serde_json::json!({
                "version":"99", "architecture":"windows-x64", "portable":false,
                "files":files, "skillVersion":version
            })).unwrap();
            zip.finish().unwrap();
            file.rewind().unwrap();
            let result = extract(&mut file, stage.path(), "99", false, &|| false);
            if case == "valid" {
                result.unwrap();
            } else {
                assert!(result.is_err(), "{case}");
            }
        }
    }

    #[test]
    fn disk_check_rejects_insufficient_space_before_shutdown() {
        assert!(ensure_space(1024, 1023).is_err());
        assert!(ensure_space(1024, 1024).is_ok());
        assert!(ensure_space(0, 0).is_ok());
    }

    #[test]
    fn refuses_non_distribution_paths() {
        for name in [
            "../luciddesk.exe",
            "data/workspace.db",
            "plugins/../../outside.dll",
            "plugins/con.dll",
            "plugins/AuX.dll",
            "plugins/lPt9.dll",
            "plugins/非英文.dll",
            "plugins/COM1.dll",
            "plugins/foo.dll:stream",
        ] {
            assert!(!allowed(name));
        }
    }
}
