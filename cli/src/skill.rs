//! Complete offline skill bundle; plain output remains the entrypoint Markdown.
use serde_json::{Value, json};

pub(super) const ENTRYPOINT: &str = include_str!("../../skills/luciddesk-control/SKILL.md");
pub(super) const FILES: &[(&str, &str)] = &[
    ("SKILL.md", ENTRYPOINT),
    (
        "references/plans-and-recovery.md",
        include_str!("../../skills/luciddesk-control/references/plans-and-recovery.md"),
    ),
    (
        "references/desktop-layout.md",
        include_str!("../../skills/luciddesk-control/references/desktop-layout.md"),
    ),
    (
        "references/folder-search.md",
        include_str!("../../skills/luciddesk-control/references/folder-search.md"),
    ),
    (
        "references/settings-startup.md",
        include_str!("../../skills/luciddesk-control/references/settings-startup.md"),
    ),
    (
        "references/cli-launch.md",
        include_str!("../../skills/luciddesk-control/references/cli-launch.md"),
    ),
    (
        "references/installation.md",
        include_str!("../../skills/luciddesk-control/references/installation.md"),
    ),
];

pub(super) fn bundle() -> Value {
    json!({
        "name":"luciddesk-control", "format":"markdown", "content":ENTRYPOINT,
        "bundle_version":1, "entrypoint":"SKILL.md",
        "files":FILES.iter().map(|&(path, content)| (path.into(), json!(content))).collect::<serde_json::Map<_, _>>()
    })
}

#[cfg(test)]
mod tests {
    use super::FILES;
    use std::{collections::BTreeSet, fs, path::Path};

    #[test]
    fn embedded_skill_contains_every_source_file() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills/luciddesk-control");
        let mut directories = vec![root.clone()];
        let mut source_files = BTreeSet::new();
        while let Some(directory) = directories.pop() {
            for entry in fs::read_dir(directory).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                if entry.file_type().unwrap().is_dir() {
                    directories.push(path);
                } else {
                    let relative = path.strip_prefix(&root).unwrap().to_str().unwrap();
                    source_files.insert(relative.replace(std::path::MAIN_SEPARATOR, "/"));
                }
            }
        }

        let embedded_files: BTreeSet<_> = FILES.iter().map(|(path, _)| (*path).to_owned()).collect();
        assert_eq!(embedded_files.len(), FILES.len(), "duplicate embedded skill paths");
        assert_eq!(source_files, embedded_files, "source and embedded skill paths differ");
    }
}
