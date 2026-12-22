use serde_json::Value;
use std::{fs, process::Command};

#[test]
fn offline_install_matches_export_and_preserves_local_changes() {
    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path().join("技能 with spaces");
    fs::create_dir(&parent).unwrap();
    let source =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills/luciddesk-control");
    let cli = env!("CARGO_BIN_EXE_luciddesk-cli");
    let show = Command::new(cli)
        .args(["skill", "show", "--json"])
        .output()
        .unwrap();
    assert!(show.status.success());
    let export: Value = serde_json::from_slice(&show.stdout).unwrap();
    let run = |extra: &[&str], expected: i32| {
        let output = Command::new(cli)
            .args(["--json", "skill", "install", "--dest"])
            .arg(&parent)
            .arg("--source")
            .arg(&source)
            .args(extra)
            .output()
            .unwrap();
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(expected), "{result}");
        result
    };
    let target = parent.join("luciddesk-control");
    assert_eq!(run(&["--dry-run"], 0)["data"]["action"], "install");
    assert_eq!(run(&["--force"], 2)["ok"], false);
    assert!(!target.exists());
    let installed = run(&[], 0);
    assert_eq!(
        installed["data"]["skill_version"],
        export["data"]["skill_version"]
    );
    for (name, content) in export["data"]["files"].as_object().unwrap() {
        assert_eq!(
            fs::read(target.join(name)).unwrap(),
            content.as_str().unwrap().as_bytes()
        );
    }
    assert_eq!(run(&[], 0)["data"]["action"], "unchanged");
    let entry = target.join("SKILL.md");
    fs::write(&entry, b"custom").unwrap();
    assert_eq!(run(&[], 1)["error"]["code"], "SKILL_INSTALL_FAILED");
    assert_eq!(fs::read(&entry).unwrap(), b"custom");
}
#[test]
fn global_json_cannot_supply_or_skip_a_missing_path() {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        "skill --json install --dest . --json",
        "skill install --dest --json .",
        "skill install --source --json . --dest .",
        "skill show --file --json SKILL.md",
        "skill show --file --json",
        "skill --json show --json",
        "schema --json --json",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_luciddesk-cli"))
            .current_dir(dir.path())
            .args(args.split_whitespace())
            .output()
            .unwrap();
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(2), "{args}: {result}");
        assert_eq!(result["error"]["code"], "INVALID_REQUEST");
        assert_eq!(result["data"]["next_step"]["action"], "read_help");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

#[test]
fn error_help_skips_values_and_keeps_the_command_for_online_and_offline_errors() {
    for (args, topic) in [
        (
            "--json --request-id skill pane remove --release-items --id bad",
            "pane remove",
        ),
        (
            "--json --apply-request-id secret plan preview --input --dry-run",
            "plan preview",
        ),
        ("skill --json install --source --dry-run", "skill install"),
        ("skill show --file missing.md --json", "skill show"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_luciddesk-cli"))
            .args(args.split_whitespace())
            .output()
            .unwrap();
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(2), "{result}");
        let expected: Vec<_> = format!("help {topic} --json")
            .split_whitespace()
            .map(String::from)
            .collect();
        assert_eq!(
            result["data"]["next_step"]["args"],
            serde_json::json!(expected),
            "{args}"
        );
    }
}
