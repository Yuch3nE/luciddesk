//! Offline command discovery backed by the same protocol as execution.
use serde_json::{Value, json};
use std::ffi::OsString;
mod topics;

fn commands() -> Vec<&'static str> {
    luciddesk_api::COMMANDS
        .iter()
        .chain(luciddesk_api::OPERATIONS)
        .copied()
        .chain(["schema", "skill.show"])
        .collect()
}

// Infer only command words, never option values or input contents.
pub(super) fn error_args(args: &[OsString]) -> Value {
    let mut words = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let Some(arg) = arg.to_str() else { break };
        match arg {
            "help" if words.is_empty() => {},
            "--json" | "--dry-run" | "--unassigned" | "--release-items" | "--help" | "-h" => {},
            flag if crate::shortcuts::flag(flag).is_some() || matches!(flag,
                "--id" | "--pane" | "--data-dir" | "--timeout-ms" | "--protocol-version" |
                "--input" | "--token" | "--request-id" | "--limit" | "--cursor" | "--file") => { args.next(); },
            flag if flag.starts_with('-') => break,
            word => words.push(word),
        }
    }
    let commands = commands();
    while !words.is_empty() {
        let topic = words.join(".");
        if commands.contains(&topic.as_str()) || commands.iter().any(|c| c.starts_with(&format!("{topic}."))) { break; }
        words.pop();
    }
    let mut result = vec!["help"];
    result.extend(words);
    result.push("--json");
    json!(result)
}

fn constraint(schema: &Value) -> String {
    if let Some(values) = schema["enum"].as_array() {
        return values.iter().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).collect::<Vec<_>>().join("|");
    }
    if let Some(types) = schema["type"].as_array() {
        return types.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("|");
    }
    let kind = schema["type"].as_str().unwrap_or(if schema["$ref"].is_string() { "JSON (see --json schema)" } else { "JSON" });
    let mut result = if kind == "boolean" { "true|false".into() } else { kind.to_owned() };
    for (key, label) in [("minimum", "min"), ("maximum", "max"), ("minLength", "min length"), ("maxLength", "max length"), ("minItems", "min items"), ("maxItems", "max items"), ("default", "default")] {
        if let Some(value) = schema.get(key) { result.push_str(&format!("; {label}={value}")); }
    }
    if let Some(pattern) = schema["pattern"].as_str() { result.push_str(&format!("; pattern={pattern}")); }
    result
}

fn document(topic: &str) -> Result<Value, String> {
    let commands = commands();
    let children: Vec<_> = commands
        .iter()
        .filter(|name| topic.is_empty() || name.starts_with(&format!("{topic}.")))
        .map(|name| name.replace('.', " "))
        .collect();
    if !topic.is_empty() && !commands.contains(&topic) && children.is_empty() {
        let parent = topic.split('.').next().unwrap_or("");
        let hint = if commands.iter().any(|name| name.starts_with(&format!("{parent}."))) {
            format!("help {parent}")
        } else { "help".into() };
        return Err(format!("Unknown help topic '{topic}'. Run 'luciddesk-cli {hint}' to list valid commands."));
    }
    let mutation = luciddesk_api::OPERATIONS.contains(&topic);
    let offline = matches!(topic, "schema" | "skill" | "skill.show");
    let group = !children.is_empty();
    let command = topic.replace('.', " ");
    let arguments = match topic {
        "plan.preview" => " --input FILE|-",
        "plan.apply" => " --token TOKEN [--request-id ID]",
        "folder.get" => " --id ID [--limit N] [--cursor CURSOR]",
        "pane.get" | "search.get" | "request.get" => " --id ID",
        "item.list" => " [--pane ID | --unassigned]",
        "skill.show" => " [--file BUNDLED_PATH]",
        _ if mutation => " [--input FILE|-] [FIELD_FLAGS] [--dry-run]",
        _ if !children.is_empty() => " <command>",
        _ => "",
    };
    let mut doc = json!({
        "topic": if topic.is_empty() {"overview"} else {topic},
        "usage": if topic.is_empty() { "luciddesk-cli <command> [options]".into() } else { format!("luciddesk-cli {command}{arguments} [--json]") },
        "cli_version": env!("CARGO_PKG_VERSION"),
        "protocol_version": luciddesk_api::VERSION,
        "help_version": 1,
        "output_contract": {
            "recommended_args": ["--json"],
            "format": "single_json_value",
            "stdout": "response", "stderr": "not_for_parsing",
            "schema_command_returns": "raw_json_schema",
            "ok_means": "request_succeeded_not_necessarily_effect_applied",
            "receipt_status_fields": ["commit_status", "presentation_status", "operation_status"],
            "receipt_lookup_result_path": "data.result",
            "phase_path": "data.cli.phase",
            "outcome_path": "data.cli.outcome",
            "result_pointer_path": "data.cli.result_path",
            "issue_path": "data.cli.issue",
            "outcomes": {
                "read": "Read completed",
                "preview_ready": "Review the diff and the proposed apply arguments",
                "pending": "Wait using the next step and a deadline",
                "applied": "Receipt confirms the effect was handled. Verify the target resource",
                "unchanged": "Receipt confirms a no-op. Verify the intended state",
                "partial": "Commit succeeded and an effect failed. Inspect before making further changes",
                "failed": "Read the issue and next step",
                "unavailable": "The requested resource has no active source",
                "superseded": "Later state replaced the requested effect",
                "rolled_back": "An attempted operation failed and rollback completed",
                "unknown": "Inspect the original result, receipt or affected resource before retrying"
            },
            "pointer_format": "JSON Pointer from the response root. The empty string points to the response itself",
            "phases": {
                "input": "CLI rejected local input",
                "read": "Read-only app request",
                "preflight": "Shortcut stopped while reading context",
                "preview": "Validation or preview result",
                "apply": "Reply or transport outcome for a submission attempt",
                "receipt": "Lookup of an earlier apply request"
            },
            "next_step_path": "data.next_step",
            "next_step_args": "argument_array_without_executable; absent_when_manual_action_is_required",
            "stdin_json": "Serialize once as UTF-8 JSON without BOM, send as stdin, and close stdin",
            "retry_rule": "Never repeat an uncertain mutation with a new request ID; inspect the receipt and current state first.",
            "unknown_fields": "ignore_for_forward_compatibility"
        },
        "schema_args": ["schema", "--json"],
        "command_args": if group { Vec::new() } else { topic.split('.').collect::<Vec<_>>() },
        "requires_app": if group { Value::Null } else { json!(!offline) },
        "mutates_workspace": if group { Value::Null } else { json!(mutation || topic == "plan.apply") },
        "supports_dry_run": mutation,
        "default_effect": if group { "group" } else if mutation { "preview_then_apply" } else if topic == "plan.apply" { "apply" } else if topic == "plan.preview" { "preview" } else { "read" },
        "summary": topics::summary(topic),
        "availability": if topic.is_empty() { "mixed; see command help" } else if offline { "offline" } else { "online" },
        "behavior": if mutation { "Preview then apply; add --dry-run to preview only." } else if topic == "plan.apply" { "Applies changes using a previously previewed token." } else if topic == "plan.preview" { "Preview only; does not save changes." } else if group { "Use help RESOURCE COMMAND for parameters and behavior." } else { "Read-only; does not change the workspace." },
        "commands": children,
        "options": ["--json: machine-readable output", "--data-dir PATH: assert the running app's directory", "--timeout-ms 1..60000: budget per IPC phase, default 10000", "--protocol-version N: protocol compatibility", "--request-id ID: set the direct request ID or the shortcut's apply ID", "help [RESOURCE [COMMAND]], -h, --help: offline help", "--version: CLI and protocol version", "LUCIDDESK_CLI_TRACE=1: opt-in IPC timing/error JSONL on stderr; use --json for separate machine-readable stdout"],
        "notes": []
    });
    doc["command_details"] = json!(children.iter().map(|name| json!({
        "command": name, "summary": topics::summary(&name.replace(' ', ".")),
        "help_args": (["help"].into_iter().chain(name.split(' ')).chain(["--json"]).collect::<Vec<_>>()),
    })).collect::<Vec<_>>());
    let examples = if group && !topic.is_empty() {
        vec![topics::Example::new("Read the first command's help",
            ["help"].into_iter().chain(children[0].split(' ')).chain(["--json"]))]
    } else { topics::examples(topic, mutation) };
    doc["examples"] = json!(examples.iter().map(topics::Example::command_line).collect::<Vec<_>>());
    doc["example_args"] = json!(examples.iter().map(|example| &example.args).collect::<Vec<_>>());
    doc["example_details"] = json!(examples.iter().map(|example| {
        let mut detail = json!({"purpose":example.purpose,"args":example.args});
        if let Some(input) = &example.stdin_json { detail["stdin_json"] = input.clone(); }
        detail
    }).collect::<Vec<_>>());
    if topic.is_empty() {
        let groups: std::collections::BTreeSet<_> = commands.iter().map(|name| name.split('.').next().unwrap()).collect();
        doc["groups"] = json!(groups.into_iter().map(|name| json!({
            "command": name, "summary": topics::summary(name), "help_args":["help",name,"--json"]
        })).collect::<Vec<_>>());
        doc["agent_workflow"] = json!({
            "discover_args": [["status","--json"],["capabilities","--json"]],
            "find_panes_args": ["pane","list","--json"],
            "skill_entrypoint_args": ["skill","show","--file","SKILL.md","--json"],
            "mutation_preview_flags": ["--dry-run","--json"],
            "submit_when": "Review the full relevant diff before following review_then_apply args",
            "verify_when": "Check original receipt status fields and query the affected resource"
        });
    }
    doc["notes"] = json!(if offline {
        vec!["This command does not connect to the app and works when CLI control is disabled."]
    } else {
        vec!["Online commands require the same-version GUI with CLI control enabled in Settings > General > Agent & CLI.",
            "Get IDs from live queries; example IDs and paths are placeholders. The CLI never opens the database.",
            if mutation { "With --dry-run, no change is submitted: retain the preview plan and follow next_step within a deadline. Without --dry-run, an uncertain submission requires querying request get with its original request ID before retrying; never use a new ID to repeat it." }
            else if topic == "plan.apply" { "After a timeout, query request get with the original request ID before retrying; do not repeat an uncertain change with a new ID." }
            else if topic == "plan.preview" { "Preview creates no apply receipt. On timeout, retain the plan and preview request ID; follow next_step or retry the pure preview within a deadline. Refresh context on conflict." }
            else if group { "Recovery depends on the command: reads can be retried within a deadline; previews create no apply receipt; uncertain submissions require querying the original receipt. Read the command help." }
            else { "Read-only timeouts can be retried within a deadline. A read request creates no apply receipt. For request get, keep querying the original operation ID, not the lookup request ID." }]
    });
    if offline {
        doc["options"] = json!(["--json: machine-readable output", "help, -h, --help: offline help"]);
    }
    let detail = match topic {
        "backup.create" | "backup.export" | "backup.restore" => Some("Single-operation plan. BUSY during preview includes operation_submitted:false and wait_for_idle instructions for pending workspace saves or an active backup; query the suggested status within a deadline, then refresh context and preview again. Apply returns an asynchronous receipt: poll request get until operation_status is terminal. Export never overwrites files. Restore preview validates and freezes the source (maximum 64 MiB); apply saves a rollback backup and rejects concurrent configuration changes. Retain rollback_path; rolled_back means restore failed. Never rerun an uncertain restore with a new request ID."),
        "pane.sort" => Some("One-time sort; defaults to name ascending. Specify --descending true for newest-first modified dates. Keeps arrangement mode; repacks using visible columns. Metadata reads run off the UI thread; previews wait up to --timeout-ms and apply the measured order without rereading files."),
        "pane.update" => Some("list_view, icon_only and icon_size (small/medium/large) affect only the named desktop or folder pane, including inactive tabs; list views retain these preferences without changing their appearance. They do not modify defaults for new panes. Desktop panes: auto_compact=true enables aligned compact packing; align_icons_to_grid=false disables compact packing and preserves free positions. Conflicting true/false is rejected. These two fields affect only the named pane, including in a tab group."),
        "item.position" => Some("Requires an existing member of a desktop pane with auto_compact=false. Use column/row (0..10000) in aligned mode or content-relative x/y DIPs (0..1000000) in free layout. Occupied cells are rejected in aligned mode. Free layout allows overlap. For another pane, use item.assign first."),
        "item.assign" => Some("Supply item_ids from item list or workspace get. Use exactly one of pane_id and pane_ref. A pane_ref names a pane created earlier in the same batch plan."),
        "settings.update" => Some("For automatic classification, get desktop pane IDs from pane list. Read values[\"desktop.classification\"] with settings get. It is a JSON string containing the global enabled flag and the complete ordered rules array. Preserve unrelated rules and their priority, use numeric target_panel IDs, and pass the serialized object as the value of desktop.classification in a UTF-8 JSON map. Preview with --dry-run --json before applying."),
        "organize.preview" => Some("Check that capabilities lists organize.preview and the desktop is connected. The response includes move_count, groups, skipped_count and stable skip reasons. It uses the app's current desktop snapshot and returns no apply token."),
        "folder.get" => Some("If capabilities.folder_pagination is present, use --limit 1..500 to start paging. Check available, loading and error before reading items. Follow continue_folder_listing args or pass data.page.next_cursor unchanged until it is null. On CONFLICT, discard earlier pages and start again. Paged queries return cached file types."),
        "search.get" => Some("When verifying a search action, match data.generation to the receipt's runtime_result.generation. Wait for busy and replacing to be false, check failed, then read entries. Old entries may remain visible while the result is loading."),
        "startup.set" => Some("Read startup get first and wait for busy:false. Supply its exact status string as expected_status when editable:true. Verify effective_enabled after the operation completes."),
        _ => None,
    };
    if let Some(detail) = detail { doc["notes"].as_array_mut().unwrap().push(json!(detail)); }
    if topic == "settings.update" {
        doc["classification_input_example"] = topics::classification_example();
    }
    if topic == "plan.preview" {
        doc["input"] = json!("--input FILE|- contains a complete plan with protocol_version, base and operations; UTF-8 without BOM. FILE=- reads stdin.");
    }
    let output_fields = topics::output_fields(topic, mutation);
    if !output_fields.is_empty() {
        doc["output_fields"] = json!(output_fields.iter().map(|(path, meaning)|
            json!({"path":path,"meaning":meaning})).collect::<Vec<_>>());
    }
    if !mutation {
        let required = match topic {
            "pane.get" | "folder.get" | "search.get" | "request.get" => vec!["id"],
            "plan.preview" => vec!["input"],
            "plan.apply" => vec!["token"],
            _ => Vec::new(),
        };
        let names = match topic {
            "item.list" => vec!["pane", "unassigned"],
            "folder.get" => vec!["id", "limit", "cursor"],
            "skill.show" => vec!["file"],
            _ => required.clone(),
        };
        doc["fields"] = json!(names.iter().map(|name| json!({
            "name": name, "flags": [format!("--{name}")],
            "schema": match *name {
                "unassigned" => json!({"type":"boolean"}),
                "limit" => json!({"type":"integer","minimum":1,"maximum":luciddesk_api::MAX_FOLDER_PAGE_LIMIT}),
                "cursor" => json!({"type":"string","minLength":1,"maxLength":luciddesk_api::MAX_FOLDER_CURSOR_LENGTH}),
                "file" => json!({"type":"string","enum":crate::skill::FILES.iter().map(|(path, _)| path).collect::<Vec<_>>()}),
                _ => json!({"type":"string"}),
            },
            "required": required.contains(name), "input_only": false,
            "flag_takes_value": *name != "unassigned",
        })).collect::<Vec<_>>());
        doc["required_fields"] = json!(required);
        if topic == "item.list" { doc["exclusive_fields"] = json!([["pane", "unassigned"]]); }
    }
    if mutation {
        let schema: Value = serde_json::from_str(include_str!(
            "../../crates/luciddesk-api/protocol.schema.json"
        ))
        .unwrap();
        fn find<'a>(v: &'a Value, topic: &str) -> Option<&'a Value> {
            if v.pointer("/properties/op/const").and_then(Value::as_str) == Some(topic) {
                return Some(v);
            }
            match v {
                Value::Object(map) => map.values().find_map(|v| find(v, topic)),
                Value::Array(values) => values.iter().find_map(|v| find(v, topic)),
                _ => None,
            }
        }
        doc["operation_schema"] = find(&schema, topic)
            .ok_or_else(|| format!("Missing schema for {topic}"))?
            .clone();
        doc["input"] = json!(match topic {
            "settings.update" => "--input contains the plain settings map (not a values wrapper).",
            "item.reorder" =>
                "--input accepts a complete item-ID array or an operation-fields object without op.",
            _ =>
                "--input contains an operation-fields object without op; use UTF-8 without BOM. FILE=- reads stdin. Do not duplicate fields in input and flags. Creation ref defaults to created.",
        });
        let flags = [
            "--target",
            "--descending",
            "--sort-column",
            "--auto-compact",
            "--align-icons-to-grid",
            "--item-id",
            "--column",
            "--row",
            "--side",
            "--align",
            "--max-rows",
            "--icon-columns",
            "--title",
            "--path", "--source",
            "--query",
            "--into",
            "--monitor",
            "--x",
            "--y",
            "--width",
            "--height",
            "--locked",
            "--auto-hide",
            "--collapsed",
            "--always-on-top",
            "--list-view",
            "--icon-only",
            "--icon-size",
            "--enabled",
            "--expected-status",
            "--ids",
        ];
        let properties = doc["operation_schema"]["properties"].as_object().unwrap();
        let mut supported: Vec<_> = flags
            .iter()
            .filter_map(|flag| {
                let field = crate::shortcuts::flag(flag)?;
                properties
                    .contains_key(field)
                    .then(|| format!("{flag} {} -> {field}{}", constraint(&properties[field]),
                        if doc["operation_schema"]["required"].as_array().is_some_and(|v| v.contains(&json!(field))) { " (required via flag or input)" } else { "" }))
            })
            .collect();
        if properties.contains_key("pane_id") {
            let required = doc["operation_schema"]["required"].as_array().unwrap().contains(&json!("pane_id"));
            supported.push(format!("--id ID (or --pane ID) -> pane_id{}",
                if required { " (required via flag or input)" } else { "" }));
        }
        if properties.contains_key("release_items") {
            supported.push("--release-items -> release_items:true".into());
        }
        let fields: Vec<_> = properties.iter().filter(|(name, _)| name.as_str() != "op").map(|(name, schema)| {
            let mut aliases: Vec<_> = flags.iter().filter(|flag| crate::shortcuts::flag(flag) == Some(name.as_str())).copied().collect();
            if name == "pane_id" { aliases.extend(["--id", "--pane"]); }
            if name == "release_items" { aliases.push("--release-items"); }
            json!({"name": name, "flags": aliases, "schema": schema,
                "required": name != "ref" && doc["operation_schema"]["required"].as_array().unwrap().contains(&json!(name)),
                "default": if name == "ref" { json!("created") } else { schema.get("default").cloned().unwrap_or(Value::Null) },
                "input_only": aliases.is_empty(), "flag_takes_value": name != "release_items"})
        }).collect();
        doc["fields"] = json!(fields);
        doc["field_flags"] = json!(supported);
        doc["required_fields"] = json!(doc["operation_schema"]["required"].as_array().unwrap().iter()
            .filter(|field| field.as_str() != Some("op") && field.as_str() != Some("ref")).cloned().collect::<Vec<_>>());
        doc["options"].as_array_mut().unwrap().push(json!("--dry-run: preview only; without it the shortcut applies immediately after preview"));
        doc["notes"].as_array_mut().unwrap().push(json!("Fields can be provided using flags, --input, or both without duplicates. Schema required fields apply to the combined payload. Settings, startup and transient actions require separate plans."));
    }
    Ok(doc)
}

pub(super) fn output(args: &[OsString]) -> Option<Result<String, String>> {
    let command_index = args.iter().position(|arg| arg != "--json");
    let requested = args.is_empty()
        || command_index.is_some_and(|index| args[index] == "help")
        || args.iter().any(|a| a == "--help" || a == "-h");
    if !requested {
        return None;
    }
    Some((|| {
        let mut words = Vec::new();
        let mut json = false;
        let mut help = false;
        for (index, arg) in args.iter().enumerate() {
            let arg = arg.to_str().ok_or("Help arguments must be valid Unicode")?;
            match arg {
                "--json" if !json => json = true,
                "help" if Some(index) == command_index && !help => help = true,
                "--help" | "-h" if !help => help = true,
                option if option.starts_with('-') => {
                    return Err(format!(
                        "Unexpected help option '{option}'. Use 'luciddesk-cli help RESOURCE COMMAND [--json]'."
                    ));
                }
                word => words.push(word),
            }
        }
        let doc = document(&words.join("."))?;
        if json {
            return Ok(serde_json::to_string(&luciddesk_api::Response::success(
                "offline",
                Value::Null,
                doc,
            ))
            .unwrap());
        }
        let mut text = format!(
            "LucidDesk CLI {} (protocol {})\n{}\n\nUsage: {}\nMode: {}\n{}\n",
            env!("CARGO_PKG_VERSION"), luciddesk_api::VERSION,
            doc["summary"].as_str().unwrap(), doc["usage"].as_str().unwrap(),
            doc["availability"].as_str().unwrap(), doc["behavior"].as_str().unwrap()
        );
        let entries = doc[if doc["groups"].is_array() { "groups" } else { "command_details" }].as_array().unwrap();
        if !entries.is_empty() {
            text.push_str("\nCommands (use help RESOURCE COMMAND for details):\n");
            for entry in entries {
                text.push_str(&format!("  {:<22} {}\n", entry["command"].as_str().unwrap(), entry["summary"].as_str().unwrap()));
            }
        }
        for (key, label) in [
            ("field_flags", "Field flags"),
            ("options", "Options"),
            ("notes", "Notes"),
        ] {
            if let Some(values) = doc[key].as_array().filter(|v| !v.is_empty()) {
                text.push_str(&format!("\n{label}:\n"));
                for value in values {
                    text.push_str(&format!("  {}\n", value.as_str().unwrap()));
                }
            }
        }
        text.push_str("\nExamples (PowerShell):\n");
        for (command, detail) in doc["examples"].as_array().unwrap().iter()
            .zip(doc["example_details"].as_array().unwrap())
        {
            text.push_str(&format!("  {}\n    {}\n", detail["purpose"].as_str().unwrap(), command.as_str().unwrap()));
            if let Some(input) = detail.get("stdin_json") {
                text.push_str(&format!("    Send UTF-8 JSON to stdin: {input}\n"));
            }
        }
        if let Some(input) = doc["input"].as_str() {
            text.push_str(&format!("\nInput: {input}\n"));
        }
        if let Some(example) = doc.get("classification_input_example") {
            text.push_str(&format!("\nExample classification.json\n{}\n", serde_json::to_string_pretty(example).unwrap()));
        }
        if let Some(fields) = doc["fields"].as_array() {
            let input_only: Vec<_> = fields.iter().filter(|field| field["input_only"] == true).collect();
            if !input_only.is_empty() {
                text.push_str("\nJSON input fields (no direct flag):\n");
                for field in input_only {
                    let name = field["name"].as_str().unwrap();
                    text.push_str(&format!("  {name}{}: {}\n",
                        if name == "ref" { " (default: created)" } else if field["required"] == true { " (required)" } else { " (optional)" },
                        constraint(&field["schema"])));
                }
            }
        }
        if doc["operation_schema"].is_object() {
            text.push_str("\nFull JSON constraints: add --json to this help command.\n");
        }
        Ok(text)
    })())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(s: &str) -> Vec<OsString> {
        s.split_whitespace().map(Into::into).collect()
    }
    #[test]
    fn classification_help_example_parses_as_a_settings_update() {
        let help = document("settings.update").unwrap();
        let setting = serde_json::to_vec(&help["classification_input_example"]).unwrap();
        let operation = crate::shortcuts::operation("settings.update", None, None, Default::default(), Some(setting)).unwrap();
        let wire = serde_json::to_value(operation).unwrap();
        let rules: Value = serde_json::from_str(wire["values"]["desktop.classification"].as_str().unwrap()).unwrap();
        assert_eq!(rules["enabled"], false);
        assert!(rules["rules"][0]["target_panel"].is_u64());
    }
    #[test]
    fn every_protocol_command_has_help_and_every_mutation_has_schema() {
        for name in commands() {
            let doc = document(name).unwrap();
            assert!(!doc["summary"].as_str().unwrap().is_empty(), "{name}");
            assert_eq!(doc["cli_version"], env!("CARGO_PKG_VERSION"));
            assert_eq!(doc["protocol_version"], luciddesk_api::VERSION);
            if luciddesk_api::OPERATIONS.contains(&name) {
                assert_eq!(doc["operation_schema"]["properties"]["op"]["const"], name);
            }
        }
    }
    #[test]
    fn examples_use_their_own_command_and_mutations_preview_by_default() {
        for name in commands() {
            let doc = document(name).unwrap();
            for example in doc["example_details"].as_array().unwrap() {
                let mut example_args: Vec<OsString> = example["args"].as_array().unwrap().iter()
                    .map(|arg| OsString::from(arg.as_str().unwrap())).collect();
                assert!(example_args.starts_with(&name.split('.').map(OsString::from).collect::<Vec<_>>()));
                if luciddesk_api::OPERATIONS.contains(&name) {
                    assert!(example_args.iter().any(|arg| arg == "--dry-run"), "{example}");
                }
                if doc["availability"] == "offline" {
                    assert!(crate::offline_output(&example_args).unwrap().is_ok(), "{example}");
                    continue;
                }
                let parsed = if let Some(input) = example.get("stdin_json") {
                    let index = example_args.iter().position(|arg| arg == "--input").unwrap() + 1;
                    assert_eq!(example_args[index], "-");
                    let path = std::env::temp_dir().join(format!("luciddesk-help-{}.json", luciddesk_api::request_id()));
                    std::fs::write(&path, serde_json::to_vec(input).unwrap()).unwrap();
                    example_args[index] = path.clone().into_os_string();
                    let parsed = crate::parse(example_args);
                    std::fs::remove_file(path).unwrap();
                    parsed
                } else {
                    crate::parse(example_args)
                };
                assert!(parsed.is_ok(), "{example}: {}", parsed.err().unwrap_or_default());
            }
        }
    }
    #[test]
    fn help_scopes_options_examples_and_reports_required_fields() {
        let overview = document("").unwrap();
        assert_eq!(overview["usage"], "luciddesk-cli <command> [options]");
        for entry in overview["groups"].as_array().unwrap() {
            assert!(!entry["summary"].as_str().unwrap().is_empty());
        }
        for topic in ["schema", "skill", "skill.show"] {
            let doc = document(topic).unwrap();
            assert_eq!(doc["availability"], "offline");
            assert!(!doc["options"].to_string().contains("--data-dir"));
        }
        let snap = document("pane.snap").unwrap();
        assert!(snap["required_fields"].as_array().unwrap().contains(&json!("side")));
        assert!(snap["field_flags"].to_string().contains("left|right|top|bottom"));
        assert!(document("pane.snpa").unwrap_err().contains("help pane"));
        let group = document("folder").unwrap();
        let example = group["examples"][0].as_str().unwrap().strip_prefix("luciddesk-cli ").unwrap();
        assert!(output(&args(example)).unwrap().is_ok());
    }
    #[test]
    fn recovery_notes_distinguish_reads_previews_and_submissions() {
        let notes = |topic| document(topic).unwrap()["notes"].to_string();
        assert!(notes("status").contains("Read-only timeouts"));
        assert!(notes("plan.preview").contains("Preview creates no apply receipt"));
        assert!(!notes("plan.preview").contains("query request get"));
        assert!(notes("plan.apply").contains("query request get"));
        assert!(notes("pane.create").contains("With --dry-run, no change is submitted"));
    }
    #[test]
    fn agent_metadata_distinguishes_discovery_preview_and_apply() {
        for name in commands() {
            let doc = document(name).unwrap();
            assert_eq!(doc["help_version"], 1);
            assert_eq!(doc["command_args"], json!(name.split('.').collect::<Vec<_>>()));
            assert_eq!(doc["requires_app"], !matches!(name, "schema" | "skill.show"));
            let shortcut = luciddesk_api::OPERATIONS.contains(&name);
            assert_eq!(doc["supports_dry_run"], shortcut);
            assert_eq!(doc["mutates_workspace"], shortcut || name == "plan.apply");
            for (example, args) in doc["example_details"].as_array().unwrap().iter().zip(doc["example_args"].as_array().unwrap()) {
                assert_eq!(&example["args"], args);
            }
        }
        let snap = document("pane.snap").unwrap();
        let id = snap["fields"].as_array().unwrap().iter().find(|field| field["name"] == "pane_id").unwrap();
        assert_eq!(id["flags"], json!(["--id", "--pane"]));
        assert_eq!(id["required"], true);
        assert_eq!(document("pane.create").unwrap()["required_fields"], json!(["title"]));
        assert_eq!(document("request.get").unwrap()["required_fields"], json!(["id"]));
        assert_eq!(document("plan.preview").unwrap()["default_effect"], "preview");
        let query = document("search.query").unwrap();
        assert_eq!(query["example_args"][0][5], r#"ext:pdf "quarterly report""#);
        assert!(query["examples"][0].as_str().unwrap().contains(r#"'ext:pdf "quarterly report"'"#));
    }
    #[test]
    fn help_aliases_are_offline_and_json_is_an_envelope() {
        let expected = output(&args("help pane snap")).unwrap().unwrap();
        for command in ["pane snap --help", "pane snap -h", "--help pane snap"] {
            assert_eq!(output(&args(command)).unwrap().unwrap(), expected);
        }
        let json_help = output(&args("help pane snap --json")).unwrap().unwrap();
        assert_eq!(output(&args("--json help pane snap")).unwrap().unwrap(), json_help);
        let json: Value = serde_json::from_str(&json_help).unwrap();
        assert_eq!(json["ok"], true);
        assert_eq!(json["data"]["topic"], "pane.snap");
        assert!(output(&args("pane snap --id 1")).is_none());
    }
    #[test]
    fn invalid_help_never_falls_through_to_execution() {
        for command in [
            "help nonsense",
            "help pane nonsense",
            "help --json --json",
            "--json help --json",
            "pane snap --help --input -",
            "help --help",
        ] {
            assert!(output(&args(command)).unwrap().is_err(), "{command}");
        }
        assert!(output(&[]).unwrap().is_ok());
        assert!(
            !document("pane").unwrap()["commands"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}

#[cfg(test)]
mod error_topic_tests {
    use super::*;
    #[test]
    fn errors_target_known_topics_without_treating_values_as_commands() {
        for (input, expected) in [
            ("search get --id bad --json", json!(["help","search","get","--json"])),
            ("--timeout-ms bad pane create --title search --json", json!(["help","pane","create","--json"])),
            ("pane unknown --json", json!(["help","pane","--json"])),
            ("help search unknown --json", json!(["help","search","--json"])),
            ("unknown --title search get", json!(["help","--json"])),
            ("pane create --unknown search get", json!(["help","pane","create","--json"])),
        ] {
            let args: Vec<_> = input.split_whitespace().map(OsString::from).collect();
            assert_eq!(error_args(&args), expected, "{input}");
            let strings: Vec<_> = expected.as_array().unwrap().iter().map(|v| OsString::from(v.as_str().unwrap())).collect();
            assert!(output(&strings).unwrap().is_ok());
        }
    }
}
