//! Human descriptions complement the protocol-derived command and field lists.
use serde_json::{Value, json};

pub(super) fn summary(topic: &str) -> &'static str {
    match topic {
        "" => "Inspect your desktop, preview a plan, then apply and verify it.",
        "pane" => "Create, configure, resize, arrange and sort panes",
        "item" => "Assign, release and reorder desktop items",
        "organize" => "Preview the app's one-click desktop organization",
        "folder" => "Manage mapped folders, navigation and content sizing",
        "search" => "Query Everything and browse asynchronous results",
        "tab" => "Merge, select, reorder and detach pane tabs",
        "plan" => "Preview changes and apply a validated plan",
        "request" => "Inspect receipts before retrying an uncertain change",
        "workspace" => "Read a complete workspace snapshot",
        "settings" => "Read and update supported app settings",
        "font" => "Discover available fonts",
        "backup" => "Create, export and restore validated configuration backups",
        "backup.list" => "List backup history and busy state",
        "backup.create" => "Create a manual backup in the app backup directory",
        "backup.export" => {
            "Export current configuration or a selected backup without overwriting files"
        }
        "backup.restore" => {
            "Restore the reviewed backup with a before-restore snapshot and conflict checks"
        }
        "startup" => "Inspect and configure Windows startup",
        "monitor" => "Discover monitor IDs and work areas",
        "skill" => "Inspect or install the bundled Agent skill offline",
        "status" => "Inspect the running app and desktop connection",
        "capabilities" => "Discover operations supported by the running app",
        "workspace.get" => "Read panes, items and the current concurrency context",
        "settings.get" => "Read supported application settings",
        "font.list" => "List available font candidates",
        "startup.get" => "Read the current Windows startup status",
        "monitor.list" => "List monitor IDs, work areas and DPI",
        "pane.list" => "List panes and their current state",
        "pane.get" => "Read one pane by ID",
        "folder.get" => "Read a folder pane's loaded snapshot and status",
        "search.get" => "Read a search pane's query, results and loading state",
        "item.list" => "List desktop items, optionally filtered by pane or unassigned status",
        "organize.preview" => {
            "Read one-click organization matches, grouped by target pane, and skipped icons"
        }
        "plan.preview" => "Validate a plan without saving; return its diff and apply token",
        "plan.apply" => "Apply a preview token; retain the request ID for recovery",
        "request.get" => "Read the receipt for an earlier request in this app instance",
        "pane.create" => "Create a desktop pane",
        "pane.update" => "Update pane title, locking, folding and display options",
        "pane.remove" => "Remove a pane; release its items only when explicitly requested",
        "pane.geometry" => "Set pane position and size in monitor-relative DIPs",
        "pane.fit" => "Fit pane content to an icon column count",
        "pane.snap" => "Snap beside another pane using the configured physical-pixel gap",
        "pane.arrange" => "Arrange panes into columns on a monitor",
        "pane.sort" => {
            "Sort once by name, modified date, type or size; ascending unless descending=true"
        }
        "item.assign" => "Assign desktop items to a pane",
        "item.release" => "Return assigned items to the desktop without moving files",
        "item.reorder" => "Set the complete item order in a desktop pane",
        "item.position" => {
            "Position one existing pane member in a free grid cell or at content-relative DIP coordinates"
        }
        "settings.update" => "Update settings from a plain JSON settings map",
        "tab.merge" => "Merge a pane into another pane's tab group",
        "tab.select" => "Select a tab by pane ID",
        "tab.reorder" => "Set a tab group's complete pane order",
        "tab.detach" => "Detach a tab into its own window",
        "folder.create" => "Create a pane mapped to a folder",
        "folder.update" => "Update folder mapping, view and sorting preferences",
        "folder.navigate" => "Navigate a folder pane to another directory",
        "folder.fit" => "Fit a loaded folder snapshot; list views preserve width",
        "folder.refresh" => "Request an asynchronous folder refresh without saving layout",
        "folder.back" => "Navigate to the previous folder",
        "folder.home" => "Return to the mapped home folder",
        "search.query" => "Submit a query to a search pane",
        "search.refresh" => "Refresh the current search query",
        "search.more" => "Load the next page of search results",
        "startup.set" => "Change startup only if its status matches the expected value",
        "schema" => "Print the bundled JSON Schema offline (raw schema, no response envelope)",
        "skill.install" => "Install or upgrade the bundled skill in an Agent skills directory",
        "skill.show" => "Print the Skill entrypoint; --json exports all files for installation",
        _ => "",
    }
}

pub(super) struct Example {
    pub(super) purpose: &'static str,
    pub(super) args: Vec<String>,
    pub(super) stdin_json: Option<Value>,
}

impl Example {
    pub(super) fn new(
        purpose: &'static str,
        args: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            purpose,
            args: args.into_iter().map(Into::into).collect(),
            stdin_json: None,
        }
    }

    fn with_input(mut self, stdin_json: Value) -> Self {
        self.stdin_json = Some(stdin_json);
        self
    }

    pub(super) fn command_line(&self) -> String {
        let mut command = String::from("luciddesk-cli");
        for arg in &self.args {
            command.push(' ');
            if !arg.is_empty()
                && arg
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || r"-_:.,\/".contains(c))
            {
                command.push_str(arg);
            } else {
                command.push('\'');
                command.push_str(&arg.replace('\'', "''"));
                command.push('\'');
            }
        }
        command
    }
}

pub(super) fn classification_example() -> Value {
    json!({"desktop.classification": json!({
        "enabled": false,
        "rules": [{"target_panel": 1, "item_type": "file", "extensions": ["pdf"]}]
    }).to_string()})
}

pub(super) fn examples(topic: &str, mutation: bool) -> Vec<Example> {
    let example = |purpose, fields: &[&str]| {
        let mut args: Vec<_> = topic.split('.').chain(fields.iter().copied()).collect();
        if mutation {
            args.push("--dry-run");
        }
        args.push("--json");
        Example::new(purpose, args)
    };
    let default = |fields| example(summary(topic), fields);
    match topic {
        "" => vec![
            Example::new("Check the running app", ["status", "--json"]),
            Example::new("Discover live capabilities", ["capabilities", "--json"]),
            Example::new(
                "Find layout command help",
                ["help", "pane", "snap", "--json"],
            ),
        ],
        "backup.export" => vec![default(&["--path", r"C:\Backups\LucidDesk Export.db"])],
        "backup.restore" => vec![default(&["--path", r"C:\Backups\saved.db"])],
        "pane.get" | "search.get" | "pane.remove" | "folder.back" | "folder.home" | "folder.refresh" | "search.refresh"
        | "search.more" | "tab.select" | "tab.detach" => vec![default(&["--id", "1"])],
        "folder.create" => vec![default(&[
            "--title",
            "Work Projects",
            "--path",
            r"C:\Work Projects",
        ])],
        "folder.update" => vec![default(&["--id", "1", "--list-view", "true"])],
        "folder.navigate" => vec![default(&["--id", "1", "--path", r"C:\Work Projects"])],
        "search.query" => vec![example(
            "Pass the whole Everything expression as one argument",
            &["--id", "1", "--query", r#"ext:pdf "quarterly report""#],
        )],
        "tab.merge" => vec![default(&["--id", "1", "--into", "2"])],
        "tab.reorder" => vec![
            example(
                "Set the complete member order for the group containing pane 1",
                &["--id", "1", "--input", "-"],
            )
            .with_input(json!({"pane_ids":["2","1"]})),
        ],
        "item.assign" | "item.reorder" => vec![default(&["--id", "1", "--ids", "ITEM_A,ITEM_B"])],
        "item.release" => vec![default(&["--ids", "ITEM_A,ITEM_B"])],
        "folder.get" => vec![
            example(
                "Read the first page on a pagination-capable app",
                &["--id", "1", "--limit", "100"],
            ),
            example(
                "Continue with the cursor returned by the previous page",
                &["--id", "1", "--cursor", "NEXT_CURSOR"],
            ),
            example("Read a small folder in one legacy query", &["--id", "1"]),
        ],
        "item.list" => vec![
            example("Find unassigned desktop icons", &["--unassigned"]),
            example("Find icons assigned to one pane", &["--pane", "1"]),
        ],
        "request.get" => vec![default(&["--id", "APPLY_REQUEST_ID"])],
        _ => action_examples(topic, example),
    }
}

fn action_examples(topic: &str, example: impl Fn(&'static str, &[&str]) -> Example) -> Vec<Example> {
    let default = |fields: &[&str]| example(summary(topic), fields);
    match topic {
        "pane.create" => vec![default(&["--title", "Work Projects"])],
        "pane.update" => vec![
            example(
                "Rename one pane",
                &["--id", "1", "--title", "Work Projects"],
            ),
            example(
                "Set the icon size and hide labels",
                &["--id", "1", "--icon-only", "true", "--icon-size", "large"],
            ),
        ],
        "pane.sort" => vec![example(
            "Review newest-first ordering",
            &[
                "--id",
                "1",
                "--sort-column",
                "modified",
                "--descending",
                "true",
            ],
        )],
        "pane.fit" => vec![default(&["--id", "1", "--icon-columns", "6"])],
        "pane.snap" => vec![default(&[
            "--id", "1", "--target", "2", "--side", "left", "--align", "start",
        ])],
        "plan.preview" => vec![
            example(
                "Preview a batch after substituting the complete live context and pane ID",
                &["--input", "-"],
            )
            .with_input(json!({
                "protocol_version":luciddesk_api::VERSION,
                "base":{"instance_id":"APP_INSTANCE_ID","state_version":"STATE_VERSION",
                    "inventory_version":"INVENTORY_VERSION","topology_token":"TOPOLOGY_TOKEN"},
                "operations":[{"op":"pane.update","pane_id":"1","title":"Work Projects"}]
            })),
        ],
        "plan.apply" => vec![example(
            "Use the reviewed preview's next_step.args and retain its request ID",
            &[
                "--token",
                "PREVIEW_TOKEN",
                "--request-id",
                "APPLY_REQUEST_ID",
            ],
        )],
        "settings.update" => vec![
            example("Preview a settings map", &["--input", "-"])
                .with_input(json!({"panel_defaults.icon_size":"medium"})),
            example(
                "Preview a complete classification string after merging live rules",
                &["--input", "-"],
            )
            .with_input(classification_example()),
        ],
        "startup.set" => vec![example(
            "Preview enabling startup when startup get reports off and editable",
            &["--enabled", "true", "--expected-status", "off"],
        )],
        "skill.install" => vec![example("Check a skills parent before installation", &["--dest", "AGENT_SKILLS_DIRECTORY", "--dry-run"])],
        "skill.show" => vec![
            example("Read the entrypoint alone", &["--file", "SKILL.md"]),
            example(
                "Read only the recovery reference",
                &["--file", "references/plans-and-recovery.md"],
            ),
            example("Export all files for installation", &[]),
        ],
        _ => layout_examples(topic, example),
    }
}

fn layout_examples(topic: &str, example: impl Fn(&'static str, &[&str]) -> Example) -> Vec<Example> {
    match topic {
        "pane.geometry" => vec![example(
            "Place a pane relative to the monitor work area in DIPs",
            &[
                "--id",
                "1",
                "--monitor",
                "MONITOR_ID",
                "--x",
                "40",
                "--y",
                "50",
                "--width",
                "480",
                "--height",
                "320",
            ],
        )],
        "pane.arrange" => vec![
            example(
                "Arrange two panes in the first column and one in the next",
                &["--input", "-"],
            )
            .with_input(
                json!({"monitor_id":"MONITOR_ID","columns":[["1","2"],["3"]],"icon_columns":4}),
            ),
        ],
        "item.position" => vec![
            example(
                "Place an icon in a manual grid cell",
                &[
                    "--pane",
                    "1",
                    "--item-id",
                    "ITEM_A",
                    "--column",
                    "2",
                    "--row",
                    "3",
                ],
            ),
            example(
                "Place an icon in free layout",
                &[
                    "--pane",
                    "1",
                    "--item-id",
                    "ITEM_A",
                    "--x",
                    "80",
                    "--y",
                    "120",
                ],
            ),
        ],
        "folder.fit" => vec![
            example(
                "Fit an icon view with a five-row viewport",
                &["--id", "1", "--icon-columns", "4", "--max-rows", "5"],
            ),
            example(
                "Fit a list view while retaining its width",
                &["--id", "1", "--max-rows", "5"],
            ),
        ],
        _ => vec![example(summary(topic), &[])],
    }
}

pub(super) fn output_fields(
    topic: &str,
    mutation: bool,
) -> &'static [(&'static str, &'static str)] {
    match topic {
        "status" => &[
            (
                "/context/instance_id",
                "Identify the app instance for cached capabilities and receipts",
            ),
            (
                "/data/desktop_connected",
                "Check desktop integration before operating on icons",
            ),
            ("/data/data_dir", "Identify the connected workspace"),
        ],
        "capabilities" => &[
            ("/data/commands", "Read commands exposed by the running app"),
            (
                "/data/plan_operations",
                "Plan operations available in the running app",
            ),
        ],
        "workspace.get" => &[
            (
                "/context",
                "Copy the complete object into a batch plan's base",
            ),
            ("/data/panes", "Resolve pane IDs and kinds"),
            ("/data/items", "Resolve opaque desktop icon IDs"),
            ("/data/tabs", "Inspect tab membership and selection"),
        ],
        "pane.list" => &[(
            "/data/panes",
            "Resolve pane IDs and kinds before using a shortcut",
        )],
        "item.list" => &[(
            "/data/items",
            "Resolve desktop icon IDs for this app instance",
        )],
        "monitor.list" => &[(
            "/data/monitors",
            "Resolve monitor IDs and work areas for geometry",
        )],
        "folder.get" => &[
            (
                "/data/available",
                "Check the source exists before using the listing",
            ),
            (
                "/data/loading",
                "Wait for false and check data.error before reading items",
            ),
            (
                "/data/items",
                "Items on this page, or the legacy full listing",
            ),
            (
                "/data/page/next_cursor",
                "Opaque continuation cursor, null at the last page",
            ),
        ],
        "search.get" => &[
            (
                "/data/generation",
                "Compare to the search action's runtime_result.generation",
            ),
            ("/data/entries", "Loaded results, or null for status only. Non-Unicode paths use path_utf16 with path:null."),
            ("/data/page/next_cursor", "Continue through already loaded entries until null"),
            ("/data/has_more", "Check before previewing search more"),
        ],
        _ => extension_fields(topic, mutation),
    }
}

fn extension_fields(topic: &str, mutation: bool) -> &'static [(&'static str, &'static str)] {
    match topic {
        "settings.get" => &[
            ("/data/values", "Application settings"),
            (
                "/data/workspace_values",
                "Workspace settings in a separate update domain",
            ),
        ],
        "font.list" => &[
            ("/data/busy", "Wait for discovery to finish before reading families"),
            ("/data/error", "Inspect the discovery failure when present"),
            ("/data/families", "Read the discovered font families when ready"),
            ("/data/generation", "Identify the current font catalog generation"),
        ],
        "startup.get" => &[
            (
                "/data/status",
                "Send as expected_status when the result is editable",
            ),
            (
                "/data/effective_enabled",
                "Verify the effective startup behavior",
            ),
        ],
        "backup.list" => &[
            ("/data/backups", "Browse backup paths"),
            ("/data/busy", "Check for an active backup job"),
        ],
        "request.get" => &[
            (
                "/data/result",
                "Original response envelope, including its ok, error, and effect statuses",
            ),
            (
                "/data/next_step",
                "Continuation for the original result, when available",
            ),
        ],
        "plan.apply" => &[
            ("/data/commit_status", "Durable outcome"),
            (
                "/data/presentation_status",
                "Pending or terminal effect state",
            ),
            ("/data/operation_status", "Async job outcome when provided"),
            (
                "/data/recovery",
                "Exact receipt lookup and replay arguments",
            ),
        ],
        "skill.install" => &[
            ("/data/action", "install, upgrade or unchanged"),
            ("/data/destination", "Exact installed skill directory"),
            ("/data/skill_version", "Bundled Skill content version"),
            ("/data/verified", "Destination verified against this bundle"),
            ("/data/cleanup_pending", "If true, inspect work_directory and cleanup_error before further installs"),
        ],
        "skill.show" => &[
            (
                "/data/content",
                "Entry point or the selected file's Markdown",
            ),
            ("/data/files", "Complete bundle when --file is omitted"),
        ],
        "plan.preview" => &[
            (
                "/data/diff",
                "Review the full relevant sections before applying",
            ),
            (
                "/data/diff_summary",
                "Locate changed fields and additional diff sections",
            ),
            (
                "/data/next_step/args",
                "Apply the exact reviewed token when action is review_then_apply",
            ),
        ],
        _ if mutation => &[
            ("/data/diff", "Inspect with --dry-run before applying"),
            (
                "/data/next_step",
                "Review and apply a preview or handle a submission outcome",
            ),
            (
                "/data/recovery",
                "Exact receipt lookup and replay arguments after an apply attempt",
            ),
        ],
        _ => &[],
    }
}
