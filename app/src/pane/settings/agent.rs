//! Offline instructions only. The button never runs the CLI or installs a Skill.
use std::path::Path;

pub(super) fn installation_prompt() -> Result<String, String> {
    let skill = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("skills")
        .join(luciddesk_skill::NAME);
    prompt_for(&skill)
}

fn prompt_for(skill: &Path) -> Result<String, String> {
    luciddesk_skill::verify_bundled(skill).map_err(|error| {
        crate::i18n::format(
            "agent-install-invalid",
            &[
                ("path", skill.display().to_string()),
                ("reason", error.to_string()),
            ],
        )
    })?;
    let path = serde_json::to_string(skill).map_err(|e| e.to_string())?;
    Ok(crate::i18n::format(
        "agent-install-prompt",
        &[
            ("path", path),
            (
                "preview",
                "skill install --source SOURCE_DIRECTORY --dest PARENT --agent".into(),
            ),
        ],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_points_to_the_verified_skill_directory() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills/luciddesk-control");
        for locale in 0..7 {
            crate::i18n::with_locale(locale, || {
                let prompt = prompt_for(&path).unwrap();
                assert!(prompt.contains(&serde_json::to_string(&path).unwrap()));
                assert!(prompt.contains("SKILL.md"));
                assert!(prompt.contains("references/installation.md"));
                assert!(prompt.contains("skill install --source SOURCE_DIRECTORY --dest PARENT --agent"));
                assert!(prompt.contains("--json"));
                assert!(prompt.contains("cleanup_pending"), "missing cleanup guidance for locale {locale}");
                assert!(!prompt.contains("skill show"));
            });
        }
    }

    #[test]
    fn missing_or_incomplete_skill_never_produces_a_prompt() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("测试 skill");
        assert!(prompt_for(&root).unwrap_err().contains("测试 skill"));
        std::fs::create_dir_all(root.join("references")).unwrap();
        std::fs::write(root.join("SKILL.md"), "partial").unwrap();
        assert!(prompt_for(&root).is_err());
    }
}
