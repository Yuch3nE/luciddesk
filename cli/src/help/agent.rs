//! Focused discovery. Keep executable argument arrays, constraints and stdin
//! templates. Omit duplicated shell examples and generic full-mode boilerplate.
use serde_json::{Value, json};

pub(super) const GUIDE: &str = "Use --agent instead of --json for compact reads and preview-only changes. Inspect data.diff, then submit only the exact review_then_apply args after approval. --agent blocks plan apply.";

pub(super) fn document(topic: &str) -> Result<Value, String> {
    let mut result = json!({
        "topic": if topic.is_empty() { "overview" } else { topic },
        "help_version": 1, "cli_version": env!("CARGO_PKG_VERSION"),
        "protocol_version": luciddesk_api::VERSION, "mode": "agent",
        "full_help_args": (["help"].into_iter().chain(topic.split('.').filter(|s| !s.is_empty())).chain(["--json"]).collect::<Vec<_>>()),
    });
    if topic.is_empty() {
        result["commands"] = json!(
            super::names()
                .map(|name| name.replace('.', " "))
                .collect::<Vec<_>>()
        );
        result["workflow"] = json!({
            "discover_args":[["status","--agent"],["capabilities","--agent"]],
            "help_args":["help","RESOURCE","COMMAND","--agent"],
            "find_panes_args":["pane","list","--agent"],
            "changes":GUIDE,
            "outcome":"Inspect data.cli.outcome, data.cli.issue and data.next_step. Follow receipt or verification args. Never resubmit an uncertain change with a new ID.",
            "input":"Pass args as an array. Write stdin_json as UTF-8 JSON without BOM, then close stdin.",
            "details":"Use --json on reads for all fields. schema emits raw JSON Schema."
        });
    } else if super::is_group(topic) {
        result["command_details"] = Value::Array(
            super::names()
                .filter(|name| {
                    name.split_once('.')
                        .is_some_and(|(group, _)| group == topic)
                })
                .map(|name| {
                    json!({
                        "command": name.replace('.', " "), "summary": super::topics::summary(name),
                        "effect": effect(name),
                        "help_args": ["help",topic,name.split_once('.').unwrap().1,"--agent"]
                    })
                })
                .collect(),
        );
    } else {
        let mut full = super::document(topic)?;
        let effect = effect(topic);
        result["effect"] = json!(effect);
        for field in [
            "summary",
            "command_args",
            "requires_app",
            "effect_scope",
            "fields",
            "required_fields",
            "positional_args",
            "exclusive_fields",
            "input",
            "output_fields",
        ] {
            if let Some(value) = full.get_mut(field) {
                result[field] = value.take();
            }
        }
        if effect != "read" {
            result["changes"] = json!(GUIDE);
        }
        if effect == "blocked" {
            return Ok(result);
        }
        // Keep command-specific cautions (including paging, backup and restore).
        if let Some(note) = super::detail(topic) {
            result["notes"] = json!([note]);
        }
        let mut examples = full["example_details"].take();
        if topic == "skill.show" {
            // With --agent only the entrypoint is returned by default.
            examples
                .as_array_mut()
                .unwrap()
                .retain(|e| e["args"].as_array().unwrap().contains(&json!("--file")));
            result["notes"] = json!(["Use skill show --json to export the complete bundle."]);
            result.as_object_mut().unwrap().remove("output_fields");
        }
        for example in examples.as_array_mut().unwrap() {
            for arg in example["args"].as_array_mut().unwrap() {
                if arg == "--json" {
                    *arg = json!("--agent");
                }
            }
        }
        result["example_details"] = examples;
    }
    Ok(result)
}

fn effect(topic: &str) -> &'static str {
    match topic {
        "plan.apply" => "blocked",
        "skill.install" | "plan.preview" => "preview",
        _ if crate::shortcuts::supported(topic) => "preview",
        _ => "read",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Format, Invocation, executor, parse};
    use luciddesk_api::Response;
    use std::ffi::OsString;

    fn argv(args: &Value) -> Vec<OsString> {
        args.as_array()
            .unwrap()
            .iter()
            .map(|v| OsString::from(v.as_str().unwrap()))
            .collect()
    }

    #[test]
    fn all_shortcuts_stop_at_preview_and_keep_the_reviewed_submission() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("输入 参数.json");
        let context = json!({"instance_id":"test","state_version":"8","inventory_version":"9","topology_token":"10"});
        let diff = json!({"before":{"title":"before"},"after":{"title":"after"},"extra":[42]});
        for &name in luciddesk_api::OPERATIONS {
            let doc = document(name).unwrap();
            assert_eq!(doc["effect"], "preview");
            let examples = doc["example_details"].as_array().unwrap();
            assert!(!examples.is_empty(), "{name}");
            for example in examples {
                let mut args = argv(&example["args"]);
                // Prove --agent alone enforces preview, even for install/restore-like effects.
                args.retain(|arg| arg != "--dry-run");
                args.extend([
                    "--request-id".into(),
                    "reviewed-id".into(),
                    "--data-dir".into(),
                    dir.path().into(),
                ]);
                if let Some(input) = example.get("stdin_json") {
                    std::fs::write(&path, serde_json::to_vec(input).unwrap()).unwrap();
                    let index = args.iter().position(|arg| arg == "--input").unwrap();
                    args[index + 1] = path.clone().into_os_string();
                }
                let options = parse(args).unwrap_or_else(|error| panic!("{name}: {error}"));
                assert_eq!(options.format, Format::Agent);
                let mut calls = Vec::new();
                let reply = executor::run(&options, |request, _| {
                    calls.push(request.command.clone());
                    let data = match request.command.as_str() {
                        "status" => json!({}),
                        "plan.preview" => json!({"plan_token":"reviewed token", "diff":diff}),
                        other => panic!("{name} unexpectedly dispatched {other}"),
                    };
                    Response::success(&request.request_id, context.clone(), data)
                });
                assert_eq!(calls, ["status", "plan.preview"]);
                let data = reply.data.unwrap();
                assert_eq!(data["diff"], diff);
                assert_eq!(data["cli"]["outcome"], "preview_ready");
                assert_eq!(data["next_step"]["action"], "review_then_apply");
                assert_eq!(data["next_step"]["automatic_retry"], false);
                let approved = parse(argv(&data["next_step"]["args"])).unwrap();
                assert_eq!(approved.format, Format::Json);
                let Invocation::Apply(request) = approved.invocation else {
                    panic!("missing apply")
                };
                assert_eq!(request.request_id, "reviewed-id");
                assert_eq!(request.token.as_deref(), Some("reviewed token"));
                assert_eq!(
                    request.data_dir.unwrap(),
                    dir.path().canonicalize().unwrap().to_string_lossy()
                );
            }
        }
        let blocked = document("plan.apply").unwrap();
        assert_eq!(blocked["effect"], "blocked");
        assert!(blocked.get("example_details").is_none());
    }
}
