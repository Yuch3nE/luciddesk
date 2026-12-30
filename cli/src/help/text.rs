use super::constraint;
use serde_json::Value;
use std::fmt::Write;

pub(super) fn render(doc: &Value) -> String {
    let topic = doc["topic"].as_str().unwrap();
    let formats = if topic == "plan.apply" {
        "[--text | --json]"
    } else {
        "[--text | --json | --agent]"
    };
    let usage = doc["usage"].as_str().unwrap().replace("[--json]", formats);
    let mut text = format!(
        "LucidDesk CLI {} (protocol {})\n{}\n\nUsage: {usage}\n",
        env!("CARGO_PKG_VERSION"),
        luciddesk_api::VERSION,
        doc["summary"].as_str().unwrap()
    );
    if let Some(groups) = doc["groups"].as_array() {
        overview(&mut text, groups);
    } else if let Some(commands) = doc["command_details"].as_array() {
        group(&mut text, topic, commands);
    } else {
        command(&mut text, topic, doc);
    }
    text
}

fn overview(text: &mut String, groups: &[Value]) {
    text.push_str("\nStart here\n  luciddesk-cli status\n  luciddesk-cli pane list\n  luciddesk-cli help pane update\n");
    for (category, title) in [
        ("desktop", "Desktop and panes"),
        ("extension", "LucidDesk extensions"),
        ("protocol", "Discovery, plans and receipts"),
        ("offline", "Offline tools"),
    ] {
        writeln!(text, "\n{title}").unwrap();
        for entry in groups.iter().filter(|entry| entry["category"] == category) {
            writeln!(
                text,
                "  {:<14} {}",
                entry["command"].as_str().unwrap(),
                entry["summary"].as_str().unwrap()
            )
            .unwrap();
        }
    }
    text.push_str("\nOutput and safety\n  --text         Terminal view even in a pipe\n  --json         Full response for scripts\n  --agent        Compact JSON and previews only. Blocks plan apply.\n  --dry-run      Preview a change. Without it, shortcuts apply immediately.\n\nUse help RESOURCE COMMAND for examples, help --json for the full contract, or --version for versions.");
}

fn group(text: &mut String, topic: &str, commands: &[Value]) {
    text.push_str("\nCommands               Default         Purpose\n");
    for entry in commands {
        let effect = match entry["effect_scope"].as_str().unwrap() {
            "read" => "read",
            "preview" => "preview",
            "skill_install" => "install",
            _ => "apply",
        };
        writeln!(
            text,
            "  {:<21}{:<16}{}",
            entry["command"].as_str().unwrap(),
            effect,
            entry["summary"].as_str().unwrap()
        )
        .unwrap();
    }
    write!(text, "\nUse {topic} COMMAND --help for examples. Use --agent for compact reads and previews only.").unwrap();
}

fn command(text: &mut String, topic: &str, doc: &Value) {
    writeln!(
        text,
        "{}  |  {}",
        doc["availability"].as_str().unwrap(),
        doc["behavior"].as_str().unwrap()
    )
    .unwrap();
    if doc["positional_args"].is_array() {
        writeln!(
            text,
            "ID may also follow get directly, e.g. luciddesk-cli {} ID",
            topic.replace('.', " ")
        )
        .unwrap();
    }
    if let Some(flags) = doc["field_flags"].as_array().filter(|v| !v.is_empty()) {
        text.push_str("\nField flags:\n");
        for flag in flags {
            writeln!(text, "  {}", flag.as_str().unwrap()).unwrap();
        }
    }
    examples(text, doc);
    input_fields(text, doc);
    if let Some(note) = super::detail(topic) {
        writeln!(text, "\n{note}").unwrap();
    }
    if matches!(topic, "plan.preview" | "plan.apply" | "request.get") {
        text.push_str(
            "\nOn uncertain submission, check the original request ID before retrying.\n",
        );
    }
    if topic == "plan.apply" {
        text.push_str(
            "\nUse the reviewed preview's exact next_step.args. --agent blocks direct submission.",
        );
    } else if topic == "schema" {
        text.push_str("\nSchema is always raw JSON.");
    } else {
        text.push_str(
            "\nUse --json for the full response or --agent for compact reads and previews only.",
        );
    }
    if doc["requires_app"] == true {
        text.push_str("\nConnection options: --data-dir PATH  --timeout-ms MS  --protocol-version N  --request-id ID");
    }
}

fn examples(text: &mut String, doc: &Value) {
    text.push_str("\nExamples:\n");
    for (command, detail) in doc["examples"]
        .as_array()
        .unwrap()
        .iter()
        .zip(doc["example_details"].as_array().unwrap())
    {
        writeln!(
            text,
            "  {}\n    {}",
            detail["purpose"].as_str().unwrap(),
            command.as_str().unwrap()
        )
        .unwrap();
        if let Some(input) = detail.get("stdin_json") {
            writeln!(text, "    Send UTF-8 JSON to stdin: {input}").unwrap();
        }
    }
}

fn input_fields(text: &mut String, doc: &Value) {
    if let Some(input) = doc["input"].as_str() {
        writeln!(text, "\nInput: {input}").unwrap();
    }
    if let Some(example) = doc.get("classification_input_example") {
        writeln!(
            text,
            "\nExample classification.json\n{}",
            serde_json::to_string_pretty(example).unwrap()
        )
        .unwrap();
    }
    if let Some(fields) = doc["fields"].as_array() {
        let input_only: Vec<_> = fields
            .iter()
            .filter(|field| field["input_only"] == true)
            .collect();
        if !input_only.is_empty() {
            text.push_str("\nJSON input fields (no direct flag):\n");
            for field in input_only {
                let name = field["name"].as_str().unwrap();
                writeln!(
                    text,
                    "  {name}{}: {}",
                    if name == "ref" {
                        " (default: created)"
                    } else if field["required"] == true {
                        " (required)"
                    } else {
                        " (optional)"
                    },
                    constraint(&field["schema"])
                )
                .unwrap();
            }
        }
    }
    if doc["operation_schema"].is_object() {
        text.push_str("\nFull JSON constraints: add --json to this help command.\n");
    }
}
