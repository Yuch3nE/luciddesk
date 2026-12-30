//! Exercise the shipped examples through the real CLI parser without IPC.
use super::FILES;
use crate::Invocation;
use serde_json::Value;
use std::{ffi::OsString, fs, path::Path};

fn inline_code(body: &str) -> impl Iterator<Item = &str> {
    body.lines()
        .flat_map(|line| line.split('`').skip(1).step_by(2))
}

fn examples() -> impl Iterator<Item = &'static str> {
    FILES.iter().flat_map(|(_, body)| inline_code(body))
}

#[test]
fn standalone_cli_commands_exist_in_the_catalog() {
    // Check "resource verb" here. Dotted names can also be files or settings.
    // Actual plans and commands with arguments go through the parsers below.
    let catalog = crate::help::catalog();
    let word = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_lowercase());
    for example in examples() {
        if let Some((group, verb)) = example.split_once(' ')
            && word(group)
            && word(verb)
        {
            assert!(
                catalog.contains_key(format!("{group}.{verb}").as_str()),
                "{example}"
            );
        }
    }
}

#[test]
fn trigger_evaluation_cases_only_allow_read_only_first_steps() {
    // The evaluator sees only the prompts. Here we check that each expected
    // first step is executable and read-only, independently of Markdown layout.
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tools/validation/skill-trigger-cases.json"
    ))
    .unwrap();
    let mut prompts = std::collections::HashSet::new();
    let mut decisions = std::collections::HashSet::new();
    for case in &cases {
        let prompt = case["prompt"].as_str().unwrap();
        assert!(!prompt.trim().is_empty() && prompts.insert(prompt));
        let decision = case["decision"].as_str().unwrap();
        decisions.insert(decision);
        match decision {
            "use" => {
                let read = case["read"].as_str().unwrap();
                let args: Vec<_> = read.split_whitespace().map(OsString::from).collect();
                let parsed = crate::Args::parse(&args).unwrap();
                if parsed.help {
                    assert!(crate::offline(&parsed).unwrap().is_ok(), "{read}");
                } else {
                    let options =
                        crate::online::build(&parsed).unwrap_or_else(|err| panic!("{read}: {err}"));
                    assert!(
                        options.format.json() && matches!(options.invocation, Invocation::Query(_)),
                        "{read}"
                    );
                }
            }
            "skip" | "clarify" => assert!(case.get("read").is_none(), "{prompt}"),
            _ => panic!("Unknown decision for {prompt}"),
        }
    }
    assert_eq!(decisions, ["use", "skip", "clarify"].into_iter().collect());
}

#[test]
fn documented_json_and_commands_pass_cli_validation() {
    let dir = tempfile::tempdir().unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills/luciddesk-control");
    // Feed the examples themselves back into --input. No user paths are read.
    for &(name, text) in FILES {
        for block in text.split("```json\n").skip(1) {
            let (body, _) = block.split_once("\n```").expect("closed JSON fence");
            let input: Value = serde_json::from_str(body).unwrap_or_else(|e| panic!("{name}: {e}"));
            if input.get("operations").is_some() {
                let plan: luciddesk_api::Plan = serde_json::from_value(input).unwrap();
                assert_eq!(plan.protocol_version, luciddesk_api::VERSION);
                plan.validate().unwrap();
                fs::write(dir.path().join("plan.json"), body).unwrap();
            } else if input.get("columns").is_some() {
                fs::write(dir.path().join("layout.json"), body).unwrap();
            } else if let Some(rules) = input.get("desktop.classification") {
                let settings: Value = serde_json::from_str(rules.as_str().unwrap()).unwrap();
                for rule in settings["rules"].as_array().unwrap() {
                    assert!(rule["target_panel"].is_u64());
                }
                fs::write(dir.path().join("classification.json"), body).unwrap();
            } else if input.is_object() {
                fs::write(dir.path().join("settings.json"), body).unwrap();
            }
        }
    }

    for example in examples()
        .filter(|s| s.contains(" --") && (!s.starts_with('-') || s.starts_with("--version ")))
    {
        let mut args: Vec<OsString> = example
            .split_whitespace()
            .map(|word| match word {
                "ID" => "1".into(),
                "PARENT" => dir.path().into(),
                "SOURCE_DIRECTORY" => source.clone().into_os_string(),
                "RESOURCE" => "pane".into(),
                "COMMAND" => "get".into(),
                word => word.trim_matches('"').into(),
            })
            .collect();
        if let Some(index) = args.iter().position(|arg| arg == "--input") {
            let file = match args[index + 1].to_str().unwrap() {
                "-" | "FILE_OR_DASH" => "plan.json",
                name @ ("layout.json" | "classification.json" | "settings.json") => name,
                _ => panic!("Unknown fixture: {example}"),
            };
            args[index + 1] = dir.path().join(file).into();
        }
        let parsed = crate::Args::parse(&args).unwrap_or_else(|e| panic!("{example}: {e}"));
        assert!(parsed.format.json(), "{example}");
        if let Some(output) = crate::offline(&parsed) {
            assert!(output.is_ok(), "{example}");
        } else if parsed.command == "skill.install" {
            assert!(parsed.dry_run(), "{example}");
            let response = super::install::dispatch(&parsed).unwrap();
            assert!(response.ok, "{example}");
            assert_eq!(response.data.unwrap()["dry_run"], true, "{example}");
        } else {
            let parsed = crate::online::build(&parsed).unwrap_or_else(|e| panic!("{example}: {e}"));
            match parsed.invocation {
                Invocation::Query(_) | Invocation::Preview(..) => {}
                Invocation::Shortcut(change) => assert!(change.dry_run, "{example}"),
                Invocation::Apply(_) => panic!("Use the reviewed preview's next step: {example}"),
            }
        }
    }
    assert!(!dir.path().join(luciddesk_skill::NAME).exists());
}
