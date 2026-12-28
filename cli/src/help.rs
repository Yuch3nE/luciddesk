//! Offline command discovery backed by the same protocol as execution.
use serde_json::{Value, json};
use std::ffi::OsString;
mod topics;

// Offline tools are local to this executable. Never advertise them over IPC.
const OFFLINE: [(&str, &str); 3] = [
    ("schema", "read"),
    ("skill.show", "read"),
    ("skill.install", "skill_install"),
];

fn category(topic: &str) -> Option<&'static str> {
    if OFFLINE.iter().any(|(name, _)| *name == topic || name.split('.').next() == Some(topic)) {
        Some("offline")
    } else {
        luciddesk_api::discovery::category(topic)
    }
}

pub(super) fn catalog() -> std::collections::BTreeMap<&'static str, luciddesk_api::discovery::CommandInfo> {
    let mut catalog = luciddesk_api::discovery::online_catalog();
    for (name, effect_scope) in OFFLINE {
        catalog.insert(name, luciddesk_api::discovery::CommandInfo { category: "offline", effect_scope });
    }
    catalog
}

fn commands() -> Vec<&'static str> {
    luciddesk_api::discovery::online_commands()
        .chain(OFFLINE.iter().map(|&(name, _)| name))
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
            flag if flag.starts_with('-') => match crate::takes_value(flag) {
                Some(true) => { args.next(); }
                Some(false) => {}
                None => break,
            },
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
    let mutation = crate::shortcuts::supported(topic);
    let metadata = catalog();
    let offline = category(topic) == Some("offline");
    let group = !children.is_empty();
    let command = topic.replace('.', " ");
    use luciddesk_api::Arguments;
    let (arguments, required, optional): (&str, &[&str], &[&str]) = match luciddesk_api::arguments(topic) {
        Some(Arguments::Preview) => (" --input FILE|- [--apply-request-id ID]", &["input"], &["apply-request-id"]),
        Some(Arguments::Apply) => (" --token TOKEN [--request-id ID]", &["token"], &[]),
        Some(Arguments::Folder | Arguments::Search) =>
            (" --id ID [--limit N] [--cursor CURSOR]", &["id"], &["limit", "cursor"]),
        Some(Arguments::Pane | Arguments::Receipt) => (" --id ID", &["id"], &[]),
        Some(Arguments::Items) => (" [--pane ID | --unassigned]", &[], &["pane", "unassigned"]),
        Some(Arguments::Empty) => ("", &[], &[]),
        None if topic == "skill.install" => (" --dest PARENT [--source DIRECTORY] [--dry-run]", &["dest"], &["source", "dry-run"]),
        None if topic == "skill.show" => (" [--file BUNDLED_PATH]", &[], &["file"]),
        None if mutation => (" [--input FILE|-] [FIELD_FLAGS] [--dry-run]", &[], &[]),
        None if group => (" <command>", &[], &[]),
        None => ("", &[], &[]),
    };
    let mut doc = json!({
        "topic": if topic.is_empty() {"overview"} else {topic},
        "usage": if topic.is_empty() { "luciddesk-cli <command> [options]".into() } else { format!("luciddesk-cli {command}{arguments} [--json]") },
        "cli_version": env!("CARGO_PKG_VERSION"),
        "protocol_version": luciddesk_api::VERSION,
        "help_version": 1,
        "schema_args": ["schema", "--json"],
        "command_args": if group { Vec::new() } else { topic.split('.').collect::<Vec<_>>() },
        "requires_app": if group { Value::Null } else { json!(!offline) },
        "mutates_workspace": if group { Value::Null } else { json!(mutation || topic == "plan.apply") },
        "supports_dry_run": mutation || topic == "skill.install",
        "default_effect": if group { "group" } else if topic == "skill.install" { "install_skill" } else if mutation { "preview_then_apply" } else if topic == "plan.apply" { "apply" } else if topic == "plan.preview" { "preview" } else { "read" },
        "summary": topics::summary(topic),
        "availability": if topic.is_empty() { "mixed; see command help" } else if offline { "offline" } else { "online" },
        "behavior": if topic == "skill.install" { "Install or upgrade only luciddesk-control in the existing --dest skills parent. --dry-run checks without writing." } else if mutation { "Preview then apply; pass --dry-run to preview only." } else if topic == "plan.apply" { "Apply a reviewed preview token." } else if topic == "plan.preview" { "Validate and preview only; never saves." } else if group { "Run help RESOURCE COMMAND --json for fields and examples." } else { "Read-only; never mutates the workspace." },
        "commands": children,
        "options": ["--json: single-line JSON response envelope", "--data-dir PATH: assert the connected workspace directory", "--timeout-ms 1..60000: per-IPC-phase timeout (default 10000)", "--protocol-version N: require protocol version", "--request-id ID: set direct request ID or shortcut apply ID (also reserved by --dry-run)", "help [RESOURCE [COMMAND]], -h, --help: offline help", "--version: CLI and protocol version", "LUCIDDESK_CLI_TRACE=1: emit payload-free IPC JSONL diagnostics on stderr"],
        "notes": []
    });
    if topic.is_empty() {
        doc["command_metadata"] = json!(metadata);
    } else {
        doc["category"] = json!(category(topic));
        if let Some(info) = metadata.get(topic) {
            doc["effect_scope"] = json!(info.effect_scope);
        }
    }
    if group && !topic.is_empty() {
        doc["command_details"] = Value::Array(children.iter().map(|name| json!({
            "command": name, "summary": topics::summary(&name.replace(' ', ".")),
            "category": category(topic),
            "effect_scope": metadata.get(name.replace(' ', ".").as_str()).map(|info| info.effect_scope),
            "help_args": (["help"].into_iter().chain(name.split(' ')).chain(["--json"]).collect::<Vec<_>>()),
        })).collect());
    }
    let examples = if group && !topic.is_empty() {
        vec![topics::Example::new("Read the first command's help",
            ["help"].into_iter().chain(children[0].split(' ')).chain(["--json"]))]
    } else { topics::examples(topic, mutation) };
    doc["examples"] = Value::Array(examples.iter().map(|example| example.command_line().into()).collect());
    doc["example_args"] = json!(examples.iter().map(|example| &example.args).collect::<Vec<_>>());
    doc["example_details"] = Value::Array(examples.iter().map(|example| {
        let mut detail = json!({"purpose":example.purpose,"args":example.args});
        if let Some(input) = &example.stdin_json { detail["stdin_json"] = input.clone(); }
        detail
    }).collect());
    if topic.is_empty() {
        doc["output_contract"] = json!({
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
                "preview_ready": "Review data.diff, then run review_then_apply next_step.args",
                "pending": "Follow next_step within a bounded deadline",
                "applied": "Effect handled; run verify_state or query the target resource",
                "unchanged": "No-op confirmed; verify the intended state",
                "partial": "Saved, but a later effect failed; inspect issue.path and target state first",
                "failed": "Read data.cli.issue and data.next_step",
                "unavailable": "Target resource has no active source",
                "superseded": "Later state replaced this effect; preserve current state",
                "rolled_back": "Operation failed and rolled back; inspect before retrying",
                "unknown": "Do not repeat with a new ID; query original receipt or inspect state first"
            },
            "pointer_format": "JSON Pointer from response root; empty string points to response root",
            "phases": {
                "input": "CLI rejected local input",
                "read": "Read-only app request",
                "preflight": "Shortcut failed while reading context",
                "preview": "Validation or preview result",
                "apply": "Reply or transport outcome for an apply submission",
                "receipt": "Lookup of an earlier apply request"
            },
            "next_step_path": "data.next_step",
            "next_step_args": "argument_array_without_executable; absent_when_manual_action_is_required",
            "stdin_json": "Write UTF-8 JSON without BOM to stdin and close stdin",
            "retry_rule": "Never repeat an uncertain mutation with a new request ID; query the original receipt and inspect state first.",
            "unknown_fields": "ignore_for_forward_compatibility"
        });
        let groups: std::collections::BTreeSet<_> = commands.iter().map(|name| name.split('.').next().unwrap()).collect();
        doc["groups"] = Value::Array(groups.into_iter().map(|name| json!({
            "command": name, "category": category(name), "summary": topics::summary(name), "help_args":["help",name,"--json"]
        })).collect());
        doc["agent_workflow"] = json!({
            "discover_args": [["status","--json"],["capabilities","--json"]],
            "find_panes_args": ["pane","list","--json"],
            "skill_entrypoint_args": ["skill","show","--file","SKILL.md","--json"],
            "mutation_preview_flags": ["--dry-run","--json"],
            "submit_when": "Review relevant data.diff sections (using diff_summary as an index), then run review_then_apply next_step.args",
            "verify_when": "Check data.cli.outcome and original receipt status fields, then follow verify_state args or its manual note"
        });
    } else {
        doc["overview_help_args"] = json!(["help", "--json"]);
    }
    doc["notes"] = json!(if topic.is_empty() {
        vec!["Use desktop commands for panes and items. Check the scope of extensions before applying changes.",
            "Online commands require the matching GUI. Offline tools work with CLI control disabled.",
            "Categories and effect scopes describe commands. They do not grant permission."]
    } else if offline {
        vec!["Offline command: works without the GUI and when CLI control is disabled."]
    } else {
        vec!["Requires same-version GUI with Allow CLI and Agent control on in Settings > General > Automation.",
            "Substitute live IDs from queries; example IDs and paths are placeholders. CLI never opens the database.",
            if mutation { "With --dry-run, no change is submitted: review data.diff and run review_then_apply next_step.args. Without --dry-run, query request get with the original request ID on uncertainty; never repeat with a new ID." }
            else if topic == "plan.apply" { "On timeout or transport error, query request get with the original request ID before retrying; never repeat with a new ID. PLAN_EXPIRED cannot rule out an earlier commit. Inspect the target before replanning." }
            else if topic == "plan.preview" { "Preview creates no apply receipt. On timeout, retry the same plan and preview request ID via next_step within a deadline; preserve --apply-request-id for the eventual submission. Refresh context on CONFLICT." }
            else if group { "Recovery depends on command: retry reads within a deadline; previews create no receipt; query the original receipt on uncertain apply. Run leaf command help." }
            else if topic == "request.get" { "Read-only timeouts can be retried within a deadline (no apply receipt created). A failed lookup leaves the original outcome unknown. Query the original operation ID or verify in the app if access is disabled." }
            else { "Read-only timeouts can be retried within a deadline; reads create no apply receipt." }]
    });
    if offline {
        doc["options"] = json!(["--json: single-line JSON response envelope", "help, -h, --help: offline help"]);
    }
    let detail = match topic {
        "skill.install" => Some("Uses the embedded Skill. Optional --source checks the packaged directory against this CLI. Local changes, unversioned copies, interrupted installs and downgrades require manual review. If cleanup_pending is true, the verified destination is live. Inspect work_directory before another install. Reload the Agent to discover a new skill if needed."),
        "backup.create" | "backup.export" | "backup.restore" => Some("Single-operation plan. Preview BUSY with operation_submitted:false returns wait_for_idle. Poll until idle within a deadline, then preview operations with fresh context and preserve apply_request_id via --apply-request-id. Apply is async. Poll request get until operation_status is terminal. Export never overwrites. Backup size depends on available disk space. Restore freezes the source at preview, saves rollback_path, and rejects concurrent edits. A rolled_back result means restore failed. Never rerun an uncertain restore with a new request ID."),
        "pane.sort" => Some("One-time sort (default: name ascending; pass --descending true for newest-first modified). Keeps arrangement mode and repacks using visible columns. Metadata loads off the UI thread during preview; apply uses the measured order without rescanning."),
        "pane.update" => Some("list_view and icon_only pin the view of the named desktop or folder pane, including inactive tabs. icon_size (small|medium|large) pins only the size. Explicit choices stay pinned even when they match global defaults. On desktop panes, auto_compact and align_icons_to_grid pin the arrangement together. auto_compact=true enables aligned packing. align_icons_to_grid=false enables free layout. The combination true+false is rejected."),
        "item.position" => Some("Requires an existing member of a desktop pane with auto_compact=false (assign cross-pane items first). Pass column/row (0..10000; occupied cells rejected) in grid mode or content-relative DIP x/y (0..1000000; overlap allowed) in free layout."),
        "item.assign" => Some("Use live item_ids from item list or workspace get, plus exactly one of pane_id or pane_ref (referencing a pane created earlier in the same batch plan)."),
        "settings.update" => Some("For desktop.classification: get desktop pane IDs via pane list and current values[\"desktop.classification\"] via settings get (a JSON string with enabled and ordered rules). Preserve unrelated rules/order, use numeric target_panel IDs, serialize to string inside the outer UTF-8 map, and preview with --dry-run --json."),
        "organize.preview" => Some("Requires organize.preview in capabilities and desktop_connected:true. Returns move_count, groups, skipped_count, and machine-readable skip reasons from the live snapshot; read-only with no apply token."),
        "folder.get" => Some("When capabilities.folder_pagination is present, start with --limit 1..500. Check available, loading, and error before reading items; follow continue_folder_listing or pass data.page.next_cursor unchanged until null. Discard partial pages and restart on CONFLICT. Paged responses return cached file types and null required_height_dip."),
        "search.get" => Some("With capabilities.search_pagination, use --limit 0 for status or --limit 1..500 to page loaded entries. Pass data.page.next_cursor unchanged until null. Restart on CONFLICT. Use search.more to fetch more from Everything. Match data.generation to the apply receipt's runtime_result.generation. Wait until busy:false and replacing:false, check failed:false, then read entries (stale entries can stay visible while loading)."),
        "font.list" => Some("Follow poll_resource within a deadline while busy:true. Read families once busy:false and error:null; compare generation across polls."),
        "startup.set" => Some("Run startup get first and wait for busy:false. Require editable:true, pass its exact status as expected_status, then verify effective_enabled after completion."),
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
        doc["fields"] = json!(required.iter().chain(optional).map(|name| json!({
            "name": name, "flags": [format!("--{name}")],
            "schema": match *name {
                "pane" | "id" if topic != "request.get" => json!({"type":"string","pattern":"^[1-9][0-9]*$","maxLength":19}),
                "unassigned" | "dry-run" => json!({"type":"boolean"}),
                "limit" => json!({"type":"integer","minimum":if topic == "search.get" {0} else {1},"maximum":luciddesk_api::MAX_PAGE_LIMIT}),
                "cursor" => json!({"type":"string","minLength":1,"maxLength":luciddesk_api::MAX_CURSOR_LENGTH}),
                "file" => json!({"type":"string","enum":crate::skill::FILES.iter().map(|(path, _)| path).collect::<Vec<_>>()}),
                _ => json!({"type":"string"}),
            },
            "required": required.contains(name), "input_only": false,
            "flag_takes_value": !matches!(*name, "unassigned" | "dry-run"),
        })).collect::<Vec<_>>());
        doc["required_fields"] = json!(required);
        if topic == "item.list" { doc["exclusive_fields"] = json!([["pane", "unassigned"]]); }
    }
    if mutation {
        doc["operation_schema"] = luciddesk_api::operation_schema(topic)
            .ok_or_else(|| format!("Missing schema for {topic}"))?
            .clone();
        doc["input"] = json!(match topic {
            "settings.update" => "--input contains the plain settings map (not a values wrapper).",
            "item.reorder" =>
                "--input accepts a complete item-ID array or an operation-fields object without op.",
            _ =>
                "--input contains an operation-fields object without op; use UTF-8 without BOM. FILE=- reads stdin. Do not duplicate fields in input and flags. Creation ref defaults to created.",
        });
        let flags = crate::shortcuts::FLAGS;
        let properties = doc["operation_schema"]["properties"].as_object().unwrap();
        let mut supported = Vec::new();
        for &(flag, field, kind) in flags {
            let Some(property) = properties.get(field) else { continue };
            if kind == crate::shortcuts::Kind::Switch {
                supported.push(format!("{flag} -> {field}:true"));
                continue;
            }
            let mut aliases = flags.iter().filter_map(|&(name, key, _)| (key == field).then_some(name));
            if aliases.next() != Some(flag) { continue; }
            let mut label = flag.to_owned();
            for alias in aliases {
                label.push_str(" (or ");
                label.push_str(alias);
                label.push(')');
            }
            let required = doc["operation_schema"]["required"].as_array().unwrap().contains(&json!(field));
            supported.push(format!("{label} {} -> {field}{}", constraint(property),
                if required { " (required via flag or input)" } else { "" }));
        }
        let fields: Vec<_> = properties.iter().filter(|(name, _)| name.as_str() != "op").map(|(name, schema)| {
            let aliases: Vec<_> = flags.iter()
                .filter_map(|&(flag, field, _)| (field == name.as_str()).then_some(flag))
                .collect();
            let switch = flags.iter().any(|&(_, field, kind)|
                field == name.as_str() && kind == crate::shortcuts::Kind::Switch);
            json!({"name": name, "flags": aliases, "schema": schema,
                "required": name != "ref" && doc["operation_schema"]["required"].as_array().unwrap().contains(&json!(name)),
                "default": if name == "ref" { json!("created") } else { schema.get("default").cloned().unwrap_or(Value::Null) },
                "input_only": aliases.is_empty(), "flag_takes_value": !switch})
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
        if let Some(category) = doc["category"].as_str() {
            text.push_str(&format!("Category: {category}"));
            if let Some(scope) = doc["effect_scope"].as_str() {
                text.push_str(&format!("  Effect scope: {scope}"));
            }
            text.push('\n');
        }
        if let Some(entries) = doc
            .get(if doc["groups"].is_array() { "groups" } else { "command_details" })
            .and_then(Value::as_array)
            .filter(|entries| !entries.is_empty())
        {
            text.push_str("\nCommands (use help RESOURCE COMMAND for details):\n");
            if doc["groups"].is_array() {
                for (category, title) in [
                    ("desktop", "Desktop and panes"), ("extension", "LucidDesk extensions"),
                    ("protocol", "Discovery, plans and receipts"), ("offline", "Offline tools"),
                ] {
                    text.push_str(&format!("\n{title}\n"));
                    for entry in entries.iter().filter(|entry| entry["category"] == category) {
                        text.push_str(&format!("  {:<22} {}\n", entry["command"].as_str().unwrap(), entry["summary"].as_str().unwrap()));
                    }
                }
            } else {
                for entry in entries {
                    text.push_str(&format!("  {:<22} {:<14} {}\n", entry["command"].as_str().unwrap(),
                        entry["effect_scope"].as_str().unwrap_or(""), entry["summary"].as_str().unwrap()));
                }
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
        text.push_str("\nExamples:\n");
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
    fn panel_identifiers_have_a_pattern_but_receipt_ids_are_opaque() {
        for topic in ["pane.get", "folder.get", "search.get", "item.list"] {
            let doc = document(topic).unwrap();
            assert_eq!(doc["fields"][0]["schema"]["pattern"], "^[1-9][0-9]*$");
        }
        let receipt = document("request.get").unwrap();
        assert!(receipt["fields"][0]["schema"].get("pattern").is_none());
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
                if name == "skill.install" {
                    assert!(example_args.iter().any(|arg| arg == "--dry-run"));
                    let parent = tempfile::tempdir().unwrap();
                    let index = example_args.iter().position(|arg| arg == "--dest").unwrap();
                    example_args[index + 1] = parent.path().into();
                    assert!(crate::skill::install::dispatch(&crate::offline_args(&example_args)).unwrap().ok);
                    assert_eq!(parent.path().read_dir().unwrap().count(), 0);
                    continue;
                }
                if doc["availability"] == "offline" {
                    assert!(crate::offline_output(&crate::offline_args(&example_args)).unwrap().is_ok(), "{example}");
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
        assert!(overview["output_contract"].is_object());
        assert!(overview.get("overview_help_args").is_none());
        assert!(overview.get("command_details").is_none());
        assert!(!overview["commands"].as_array().unwrap().is_empty());
        for entry in overview["groups"].as_array().unwrap() {
            assert!(!entry["summary"].as_str().unwrap().is_empty());
        }
        for topic in ["schema", "skill", "skill.show"] {
            let doc = document(topic).unwrap();
            assert_eq!(doc["availability"], "offline");
            assert!(!doc["options"].to_string().contains("--data-dir"));
        }
        let snap = document("pane.snap").unwrap();
        assert!(snap.get("output_contract").is_none());
        assert_eq!(snap["overview_help_args"], json!(["help", "--json"]));
        assert!(snap.get("command_details").is_none());
        assert!(snap["required_fields"].as_array().unwrap().contains(&json!("side")));
        assert!(snap["field_flags"].to_string().contains("left|right|top|bottom"));
        assert!(document("pane.snpa").unwrap_err().contains("help pane"));
        let group = document("folder").unwrap();
        assert!(group.get("output_contract").is_none());
        assert_eq!(group["overview_help_args"], json!(["help", "--json"]));
        assert!(!group["command_details"].as_array().unwrap().is_empty());
        let example = group["examples"][0].as_str().unwrap().strip_prefix("luciddesk-cli ").unwrap();
        assert!(output(&args(example)).unwrap().is_ok());
    }
    #[test]
    fn recovery_notes_distinguish_reads_previews_and_submissions() {
        let notes = |topic| document(topic).unwrap()["notes"].to_string();
        assert!(notes("status").contains("Read-only timeouts"));
        assert!(!notes("status").contains("original operation ID"));
        assert!(notes("request.get").contains("original operation ID"));
        assert!(notes("font.list").contains("busy:false"));
        let snap = document("pane.snap").unwrap();
        assert!(snap["field_flags"].to_string().contains("--id (or --pane) string; pattern=^[1-9][0-9]*$ -> pane_id"));
        let plain = output(&args("help pane snap")).unwrap().unwrap();
        assert!(plain.contains("\nExamples:\n"));
        assert!(!plain.contains("Examples (PowerShell):"));
        let font = document("font.list").unwrap();
        let fields: Vec<_> = font["output_fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| field["path"].as_str().unwrap())
            .collect();
        assert_eq!(fields, ["/data/busy", "/data/error", "/data/families", "/data/generation"]);
        assert!(notes("plan.preview").contains("Preview creates no apply receipt"));
        assert!(!notes("plan.preview").contains("query request get"));
        assert!(notes("plan.apply").contains("query request get"));
        assert!(notes("pane.create").contains("With --dry-run, no change is submitted"));
    }
    #[test]
    fn categories_match_the_app_and_preserve_command_discovery() {
        let root = document("").unwrap();
        let metadata = root["command_metadata"].as_object().unwrap();
        let online = luciddesk_api::discovery::online_catalog();
        let names = commands();
        assert_eq!(root["commands"], json!(names.iter().map(|name| name.replace('.', " ")).collect::<Vec<_>>()));
        assert_eq!(metadata.len(), names.len());
        for name in names {
            let leaf = document(name).unwrap();
            let info = &metadata[name];
            assert_eq!(info["category"], leaf["category"], "{name}");
            assert_eq!(info["effect_scope"], leaf["effect_scope"], "{name}");
            assert!(info["effect_scope"].is_string());
            if let Some(server) = online.get(name) {
                assert_eq!(info, &json!(server));
                assert_eq!(leaf["requires_app"], true);
            } else {
                assert_eq!(info["category"], "offline");
                assert_eq!(leaf["requires_app"], false);
            }
        }
        assert_eq!(metadata["skill.install"]["effect_scope"], "skill_install");
        assert_eq!(metadata["skill.show"]["effect_scope"], "read");
        assert_eq!(metadata["plan.apply"]["effect_scope"], "plan");
        let text = output(&args("help")).unwrap().unwrap();
        for group in root["groups"].as_array().unwrap() {
            let name = group["command"].as_str().unwrap();
            let topic = document(name).unwrap();
            assert_eq!(group["category"], topic["category"]);
            assert!(text.contains(group["summary"].as_str().unwrap()), "{name}");
            if let Some(entries) = topic["command_details"].as_array() {
                for detail in entries {
                    let key = detail["command"].as_str().unwrap().replace(' ', ".");
                    assert_eq!(detail["category"], metadata[&key]["category"]);
                    assert_eq!(detail["effect_scope"], metadata[&key]["effect_scope"]);
                }
            }
        }
    }

    #[test]
    fn agent_metadata_distinguishes_discovery_preview_and_apply() {
        for name in commands() {
            let doc = document(name).unwrap();
            assert_eq!(doc["help_version"], 1);
            assert_eq!(doc["command_args"], json!(name.split('.').collect::<Vec<_>>()));
            assert_eq!(doc["requires_app"], !matches!(name, "schema" | "skill.show" | "skill.install"));
            let shortcut = luciddesk_api::OPERATIONS.contains(&name);
            assert_eq!(doc["supports_dry_run"], shortcut || name == "skill.install");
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
    fn flag_table_matches_schema_and_help_for_every_operation() {
        use crate::shortcuts::{FLAGS, Kind};
        let mut names = std::collections::HashSet::new();
        for &(name, key, kind) in FLAGS {
            assert!(names.insert(name), "duplicate flag {name}");
            assert_eq!(crate::takes_value(name), Some(kind != Kind::Switch));
            let mut found = false;
            for &op in luciddesk_api::OPERATIONS {
                let schema = luciddesk_api::operation_schema(op).unwrap();
                let Some(property) = schema["properties"].get(key) else { continue };
                let doc = document(op).unwrap();
                let field = doc["fields"].as_array().unwrap().iter().find(|v| v["name"] == key).unwrap();
                assert!(field["flags"].as_array().unwrap().contains(&json!(name)));
                assert_eq!(field["flag_takes_value"], kind != Kind::Switch);
                let expected = match kind {
                    Kind::Boolean | Kind::Switch => "boolean",
                    Kind::Integer => "integer",
                    Kind::Number => "number",
                    Kind::ItemIds => "array",
                    Kind::Text => "string",
                };
                let ty = &property["type"];
                assert!(ty == expected || ty.as_array().is_some_and(|types| types.contains(&json!(expected)))
                    || (kind == Kind::Text && property["enum"].is_array()), "{op} {name}");
                found = true;
            }
            assert!(found, "unused flag {name}");
        }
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
