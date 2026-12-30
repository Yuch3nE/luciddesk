//! Exercise the executable's real stdout, stderr and exit status without a GUI.
use serde_json::{Value, json};
use std::process::{Command, Output};

fn invoke(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_luciddesk-cli"))
        .args(args)
        .env("LUCIDDESK_CLI_TRACE", "1")
        .output()
        .unwrap()
}

fn offline(args: &[&str], code: i32) -> Value {
    let result = invoke(args);
    assert!(
        result.stderr.is_empty(),
        "unexpected IPC or diagnostics: {args:?}"
    );
    assert_eq!(result.status.code(), Some(code), "{args:?}");
    let line = String::from_utf8(result.stdout).unwrap();
    assert_eq!(line.lines().count(), 1, "{args:?}");
    let response: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(response["ok"], code == 0);
    response["data"].clone()
}

#[test]
fn discover_modes_groups_and_version_offline() {
    let version = offline(&["--json", "--version"], 0);
    assert_eq!(version["cli_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(version["protocol_version"], luciddesk_api::VERSION);
    assert_eq!(
        version["skill_version"],
        offline(&["skill", "show", "--json"], 0)["skill_version"]
    );
    assert_eq!(version, offline(&["--version", "--agent"], 0));
    assert!(
        version["output_options"]
            .as_array()
            .unwrap()
            .contains(&json!("--agent"))
    );
    let overview = offline(&["--agent"], 0);
    let full = offline(&["help", "--json"], 0);
    assert_eq!(overview["commands"], full["commands"]);
    assert!(overview.to_string().len() < full.to_string().len() / 2);
    assert_eq!(
        offline(&["pane", "--json"], 0),
        offline(&["help", "pane", "--json"], 0)
    );
    assert_eq!(invoke(&["pane"]).stdout, invoke(&["pane", "-h"]).stdout);
    let group = offline(&["--agent", "pane"], 0);
    assert!(
        group["command_details"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["command"] == "pane update" && entry["effect"] == "preview")
    );
}

#[test]
fn invalid_input_stays_local_even_when_output_flags_follow_the_error() {
    for args in [
        "pane create --title --agent",
        "pane create --title test --agent --json",
        "pane create --title test --text --agent",
        "pane create --agent --agent",
        "pane get 1 --id 2 --agent",
        "pane get --id --agent",
        "pane list --agent --help --input -",
        "--agent plan.apply --token dummy",
        "plan apply --token dummy --agent",
        "skill install --dest --agent",
        "--version pane list --json",
        "--agent help pane remove --id 123",
    ] {
        let data = offline(&args.split_whitespace().collect::<Vec<_>>(), 2);
        assert_eq!(data["cli"]["phase"], "input", "{args}");
        assert_eq!(data["next_step"]["action"], "read_help");
        assert_eq!(data["next_step"]["automatic_retry"], false);
    }
    let typo = offline(&["pane", "udpate", "--title", "private", "--agent"], 2);
    assert_eq!(
        typo["next_step"]["args"],
        json!(["help", "pane", "update", "--agent"])
    );
    assert!(!typo.to_string().contains("private"));
    let text = invoke(&["pane", "udpate"]);
    assert_eq!(text.status.code(), Some(2));
    assert!(text.stdout.is_empty(), "text errors belong on stderr");
    assert!(
        String::from_utf8(text.stderr)
            .unwrap()
            .contains("Help: luciddesk-cli help pane update")
    );
}

#[test]
fn agent_install_is_a_check_and_show_defaults_to_one_file() {
    let parent = tempfile::tempdir().unwrap();
    let dest = parent.path().to_str().unwrap();
    let check = offline(&["skill", "install", "--dest", dest, "--agent"], 0);
    assert_eq!(
        check,
        offline(
            &["skill", "install", "--dest", dest, "--dry-run", "--json"],
            0
        )
    );
    assert_eq!(check["dry_run"], true);
    assert_eq!(check["action"], "install");
    assert_eq!(parent.path().read_dir().unwrap().count(), 0);
    let entry = offline(&["skill", "show", "--agent"], 0);
    assert_eq!(
        entry,
        offline(&["skill", "show", "--file", "SKILL.md", "--json"], 0)
    );
    assert!(entry.get("files").is_none());
}
