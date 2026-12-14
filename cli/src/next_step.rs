//! CLI-only continuation hints. Original server results and exit codes remain authoritative.
use luciddesk_api::{Operation, Request, Response};
use serde_json::{Value, json};
use std::time::Duration;

pub(super) fn invalid_input(message: impl Into<String>) -> Response {
    let mut response = Response::failure("", "INVALID_REQUEST", message);
    let summary = crate::feedback::summarize("input", "", None, Some(("INVALID_REQUEST", "/error")), "");
    response.data = Some(json!({"cli":summary,"next_step":{
        "action":"read_help", "args":["help","--json"], "automatic_retry":false
    }}));
    response
}

fn args(request: &Request, timeout: Duration, words: &[&str]) -> Value {
    let mut args: Vec<String> = words.iter().map(|word| (*word).into()).collect();
    args.extend([
        "--json".into(),
        "--protocol-version".into(),
        request.protocol_version.to_string(),
        "--timeout-ms".into(),
        timeout.as_millis().to_string(),
    ]);
    if let Some(directory) = &request.data_dir {
        args.extend(["--data-dir".into(), directory.clone()]);
    }
    json!(args)
}

fn read_args(request: &Request, timeout: Duration) -> Value {
    let mut words: Vec<_> = request.command.split('.').collect();
    if let Some(id) = request.id.as_deref() { words.extend(["--id", id]); }
    if let Some(pane) = request.pane.as_deref() { words.extend(["--pane", pane]); }
    if request.unassigned { words.push("--unassigned"); }
    let page = request.folder_page.as_ref().or(request.search_page.as_ref());
    let limit = page.and_then(|page| page.limit).map(|limit| limit.to_string());
    if let Some(limit) = limit.as_deref() { words.extend(["--limit", limit]); }
    if let Some(cursor) = page.and_then(|page| page.cursor.as_deref()) {
        words.extend(["--cursor", cursor]);
    }
    args(request, timeout, &words)
}

fn resource_query(operation: &Operation) -> Option<Vec<&str>> {
    use Operation::*;
    Some(match operation {
        SettingsUpdate { .. } => vec!["settings", "get"],
        StartupSet { .. } => vec!["startup", "get"],
        BackupCreate { .. } | BackupExport { .. } | BackupRestore { .. } => vec!["backup", "list"],
        FolderNavigate { pane_id, .. } | FolderRefresh { pane_id } | FolderBack { pane_id } | FolderHome { pane_id } => {
            vec!["folder", "get", "--id", pane_id, "--limit", "1"]
        }
        SearchQuery { pane_id, .. } | SearchRefresh { pane_id } | SearchMore { pane_id } => {
            vec!["search", "get", "--id", pane_id]
        }
        Sort { pane_id, .. } | Position { pane_id, .. } | Reorder { pane_id, .. }
        | Assign { pane_id: Some(pane_id), .. } => vec!["item", "list", "--pane", pane_id],
        Update { pane_id, .. } | Geometry { pane_id, .. } | Fit { pane_id, .. }
        | FolderFit { pane_id, .. } | Snap { pane_id, .. } => vec!["pane", "get", "--id", pane_id],
        Release { .. } => vec!["item", "list", "--unassigned"],
        Arrange { .. } | TabMerge { .. } | TabSelect { .. } | TabReorder { .. } | TabDetach { .. } => {
            vec!["workspace", "get"]
        }
        FolderUpdate { pane_id, .. } => vec!["folder", "get", "--id", pane_id, "--limit", "1"],
        Remove { .. } => vec!["pane", "list"],
        _ => return None,
    })
}

fn verification_query<'a>(data: Option<&'a Value>, operation: Option<&'a Operation>) -> Option<Vec<&'a str>> {
    if let Some(words) = operation.and_then(resource_query) {
        return Some(words);
    }
    let data = data?;
    match data["scope"].as_str() {
        Some("settings") => Some(vec!["settings", "get"]),
        Some("system") => Some(vec!["startup", "get"]),
        Some("backup") => Some(vec!["backup", "list"]),
        Some("runtime") => {
            let result = data.get("runtime_result")?;
            let id = result["pane_id"].as_str()?;
            if result["generation"].is_string() {
                Some(vec!["search", "get", "--id", id])
            } else {
                Some(vec!["folder", "get", "--id", id, "--limit", "1"])
            }
        }
        Some("workspace") => {
            let created_pane = data["refs"].as_object()
                .filter(|refs| refs.len() == 1)
                .and_then(|refs| refs.values().next())
                .and_then(Value::as_str);
            Some(match created_pane {
                Some(id) => vec!["pane", "get", "--id", id],
                None => vec!["workspace", "get"],
            })
        }
        _ => None,
    }
}

pub(super) fn attach(response: &mut Response, request: &Request, timeout: Duration, shortcut: Option<&Operation>) {
    let phase = match request.command.as_str() {
        "status" if shortcut.is_some() => "preflight",
        "plan.preview" => "preview",
        "plan.apply" => "apply",
        "request.get" => "receipt",
        _ => "read",
    };
    // request.get wraps the original response; outer ok only means the lookup succeeded.
    let result = response.data.as_ref().and_then(|data| {
        if request.command == "request.get" { data.get("result").filter(|value| value.is_object()) } else { None }
    });
    let data = result
        .and_then(|result| result.get("data"))
        .or(response.data.as_ref());
    let error = response
        .error
        .as_ref()
        .map(|error| error.code.as_str())
        .or_else(|| {
            result
                .and_then(|result| result.pointer("/error/code"))
                .and_then(Value::as_str)
        });
    let result_path = if result.is_some() { "/data/result" } else { "" };
    let selected_path = if response.error.is_some() {
        // Standard lookup errors have no result envelope. Use the outer error if both exist.
        ""
    } else {
        result_path
    };
    let summary = crate::feedback::summarize(phase, &request.command, data,
        error.map(|code| (code, "/error")), selected_path);
    let outcome = summary["outcome"].as_str().unwrap();
    let operation = shortcut.or_else(|| match request.plan.as_ref()?.operations.as_slice() {
        [operation] => Some(operation),
        _ => None,
    });
    let receipt_id = result
        .and_then(|result| result["request_id"].as_str())
        .or(request.id.as_deref().filter(|_| request.command == "request.get"))
        .unwrap_or(&response.request_id);
    let query = || args(request, timeout, &["request", "get", "--id", receipt_id]);
    let verify = |action, note| {
        let mut step = json!({"action":action,"automatic_retry":false,"note":note});
        if let Some(words) = verification_query(data, operation) {
            step["args"] = args(request, timeout, &words);
        }
        step
    };
    let preview_args = |id: &str| args(request, timeout, &[
        "plan", "preview", "--input", "-", "--request-id", id,
    ]);
    let step = if let Some(error) = error {
        match error {
            "BUSY" if data.is_some_and(|d| d.pointer("/busy/phase").and_then(Value::as_str) == Some("preview") && d["operation_submitted"] == false) => {
                let reason = data.and_then(|d| d.pointer("/busy/reason")).and_then(Value::as_str);
                let target = match reason {
                    Some("workspace_save_pending") => Some((&["status"][..], "workspace_save_pending")),
                    Some("backup_task_running") => Some((&["backup", "list"][..], "busy")),
                    _ => None,
                };
                match target {
                    Some((words, field)) => {
                        let retry_after_ms = data
                            .and_then(|d| d.pointer("/busy/retry_after_ms"))
                            .and_then(Value::as_u64)
                            .filter(|ms| *ms > 0)
                            .unwrap_or(250);
                        json!({"action":"wait_for_idle","automatic_retry":false,
                            "args":args(request, timeout, words),"retry_after_ms":retry_after_ms,
                            "until":{"path":format!("data.{field}"),"equals":false},
                            "note":"No operation submitted. Poll args until data field is false within a deadline, then fetch fresh context and preview again; never apply an old token."})
                    }
                    None => json!({"action":"inspect_error","automatic_retry":false}),
                }
            }
            "SORT_METADATA_PENDING" => json!({"action":"wait_and_preview", "automatic_retry":false,
                "args":preview_args(&response.request_id), "retry_after_ms":250,
                "stdin_json":data.and_then(|d|d.pointer("/pending_preview/plan")),
                "note":"Preview only (nothing saved). Re-send stdin_json to args with the same preview request ID within a deadline."}),
            "TIMEOUT" | "TRANSPORT_ERROR" | "BUSY" | "RESULT_TOO_LARGE"
                if request.command == "plan.apply"
                    || (request.command == "request.get" && response.error.is_some() && error != "RESULT_TOO_LARGE") =>
            {
                json!({"action":"query_receipt", "args":query(), "automatic_retry":false,"retry_after_ms":250})
            }
            "REQUEST_ID_REUSED" if request.command == "plan.apply" => json!({
                "action":"query_receipt", "args":query(), "automatic_retry":false,
                "note":"Request ID belongs to a different apply request. Inspect the original receipt and target state before planning again."
            }),
            "TIMEOUT" | "TRANSPORT_ERROR" | "BUSY" if request.command == "plan.preview" && request.plan.is_some() => {
                json!({"action":"retry_preview", "args":preview_args(&request.request_id), "stdin_json":request.plan,
                    "automatic_retry":false,"retry_after_ms":250})
            }
            "TIMEOUT" | "TRANSPORT_ERROR" | "BUSY" if matches!(phase, "read" | "preflight") => json!({
                "action":"retry_read", "args":read_args(request, timeout), "automatic_retry":false,"retry_after_ms":250
            }),
            "CONFLICT" if request.folder_page.is_some() || request.search_page.is_some() => {
                let id = request.id.as_deref().unwrap();
                let kind = if request.search_page.is_some() { "search" } else { "folder" };
                let page = request.folder_page.as_ref().or(request.search_page.as_ref());
                let limit = page.and_then(|page| page.limit).unwrap_or(100).to_string();
                json!({"action":format!("restart_{kind}_listing"), "automatic_retry":false,
                    "args":args(request, timeout, &[kind, "get", "--id", id, "--limit", &limit])})
            }
            "RESULT_TOO_LARGE" if matches!(request.command.as_str(), "folder.get" | "search.get")
                && request.folder_page.is_none() && request.search_page.is_none() => {
                let id = request.id.as_deref().unwrap();
                let kind = if request.command == "search.get" { "search" } else { "folder" };
                json!({"action":format!("start_{kind}_listing"), "automatic_retry":false,
                    "args":args(request, timeout, &[kind, "get", "--id", id, "--limit", "100"])})
            }
            "CONFLICT" | "PLAN_EXPIRED" => {
                json!({"action":"refresh_and_preview", "args":args(request, timeout, &["status"]), "automatic_retry":false,
                    "note":"Fetch fresh context and target state, then build and preview a new plan."})
            }
            "RESULT_UNKNOWN" | "PLAN_ALREADY_APPLIED" | "PERSISTENCE_ERROR" => {
                verify("inspect_state", "Check target state against the reviewed plan before submitting another change.")
            }
            "NOT_FOUND" => {
                let words: &[&str] = match operation {
                    Some(Operation::Assign { .. } | Operation::Release { .. } | Operation::Position { .. } | Operation::Reorder { .. }) => &["workspace", "get"],
                    None if phase == "preview" => &["workspace", "get"],
                    _ => &["pane", "list"],
                };
                json!({"action":"resolve_target", "args":args(request, timeout, words), "automatic_retry":false,
                    "note":"Query live IDs and confirm the target resource before retrying."})
            }
            "PANE_LOCKED" => json!({"action":"inspect_lock", "args":args(request, timeout, &["pane","list"]),
                "automatic_retry":false,"note":"Check lock state on the target and its tab group; unlock only if authorized by the task."}),
            "CAPABILITY_UNAVAILABLE" => json!({"action":"inspect_capabilities", "args":args(request, timeout, &["capabilities"]),
                "automatic_retry":false,"note":"Check capabilities and required backend or desktop connection."}),
            "RESULT_TOO_LARGE" if phase == "receipt" => json!({"action":"inspect_state", "automatic_retry":false,
                "note":"Receipt exceeded the 4 MiB limit; inspect target resources from the reviewed plan."}),
            "APP_NOT_RUNNING" => json!({"action":"start_matching_app", "automatic_retry":false}),
            "PROTOCOL_MISMATCH" => json!({"action":"check_cli_and_app_versions", "automatic_retry":false}),
            "DATA_DIR_MISMATCH" => json!({"action":"check_workspace", "automatic_retry":false}),
            "ACCESS_DENIED" => {
                json!({"action":"check_access_and_cli_setting", "automatic_retry":false})
            }
            "INVALID_REQUEST" => {
                json!({"action":"read_help", "args":["help","--json"], "automatic_retry":false})
            }
            _ => json!({"action":"inspect_error", "automatic_retry":false}),
        }
    } else if outcome == "pending" && phase == "read" {
        json!({"action":"poll_resource","args":read_args(request, timeout),"automatic_retry":false,"retry_after_ms":250})
    } else if matches!(outcome, "failed" | "unavailable") && phase == "read" {
        match request.command.as_str() {
            "folder.get" => json!({"action":"inspect_state","automatic_retry":false,
                "args":args(request, timeout, &["pane", "get", "--id", request.id.as_deref().unwrap()]),
                "note":"Check the pane's mapped directory and the load error before continuing the listing."}),
            "search.get" => json!({"action":"inspect_state","automatic_retry":false,
                "args":args(request, timeout, &["settings", "get"]),
                "note":"Check Everything availability and the search failure status."}),
            "startup.get" => json!({"action":"inspect_state","automatic_retry":false,
                "note":"Inspect the Windows startup query error and current OS policy."}),
            "font.list" => json!({"action":"inspect_state","automatic_retry":false,
                "note":"Inspect the font discovery error before requesting the font catalog again."}),
            _ => json!({"action":"inspect_state","automatic_retry":false}),
        }
    } else if let Some((id, cursor)) = request.id.as_deref()
        .filter(|_| request.folder_page.is_some() || request.search_page.is_some())
        .zip(data.and_then(|data| data.pointer("/page/next_cursor")).and_then(Value::as_str))
    {
        let kind = if request.search_page.is_some() { "search" } else { "folder" };
        json!({"action":format!("continue_{kind}_listing"), "automatic_retry":false,
            "args":args(request, timeout, &[kind, "get", "--id", id, "--cursor", cursor])})
    } else if let Some(token) = data.and_then(|data| data["plan_token"].as_str())
        .filter(|token| phase == "preview" && !token.is_empty())
    {
        let id = luciddesk_api::request_id();
        json!({"action":"review_then_apply", "automatic_retry":false,
            "args":args(request, timeout, &["plan","apply","--token",token,"--request-id",&id])})
    } else {
        match outcome {
            "pending" if matches!(phase, "apply" | "receipt") => {
                json!({"action":"query_receipt", "args":query(), "automatic_retry":false, "retry_after_ms":250})
            }
            "unknown" if phase == "preview" => json!({"action":"check_cli_and_app_versions","automatic_retry":false}),
            "partial" | "failed" | "superseded" | "rolled_back" | "unknown" => verify("inspect_state",
                "Inspect the original result and affected resource before making another change."),
            "applied" | "unchanged" if data.is_some_and(|value| value["scope"] == "backup" && value["path"].is_string()) => {
                let note = if data.is_some_and(|value| value["rollback_path"].is_string()) {
                    "Verify the restored workspace and settings. Retain the rollback path from the original result."
                } else {
                    "Verify the output file at the path in the original result."
                };
                json!({"action":"verify_state","automatic_retry":false,"note":note})
            }
            "applied" | "unchanged" => verify("verify_state", "Verify the intended state on the affected resource."),
            _ => Value::Null,
        }
    };
    if let Some(output) = response.data.get_or_insert_with(|| json!({})).as_object_mut() {
        output.insert("cli".into(), summary);
        if !step.is_null() {
            output.insert("next_step".into(), step);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn options(command: &str) -> crate::Options {
        crate::parse(command.split_whitespace().map(OsString::from).collect()).unwrap()
    }

    #[test]
    fn search_paging_hints_keep_the_search_command_and_restart_on_conflict() {
        let opts = options("search get --id 7 --limit 25");
        let mut response = Response::success("search", json!({}), json!({"page":{"next_cursor":"next"}}));
        attach(&mut response, &opts.request, opts.timeout, None);
        let step = &response.data.unwrap()["next_step"];
        assert_eq!(step["action"], "continue_search_listing");
        assert_eq!(step["args"][0], "search");
        assert_eq!(step["args"][5], "next");
        let mut stale = Response::failure("search", "CONFLICT", "stale cursor");
        attach(&mut stale, &opts.request, opts.timeout, None);
        assert_eq!(stale.data.unwrap()["next_step"]["action"], "restart_search_listing");
    }

    #[test]
    fn stale_folder_cursor_restarts_at_the_first_page() {
        let opts = options("folder get --id 7 --cursor old --limit 25 --timeout-ms 4000");
        let mut response = Response::failure("folder", "CONFLICT", "folder snapshot changed");
        attach(&mut response, &opts.request, opts.timeout, None);
        let step = &response.data.unwrap()["next_step"];
        assert_eq!(step["action"], "restart_folder_listing");
        assert_eq!(step["args"], json!(["folder", "get", "--id", "7", "--limit", "25",
            "--json", "--protocol-version", "1", "--timeout-ms", "4000"]));
        assert_eq!(step["automatic_retry"], false);
    }

    #[test]
    fn folder_continuation_preserves_the_pane_and_uses_the_returned_cursor() {
        let opts = options("folder get --id 7 --limit 25 --timeout-ms 4000");
        for cursor in [json!("app:7:2:25:25"), Value::Null] {
            let mut response = Response::success("folder", json!({}), json!({"page":{"next_cursor":cursor}}));
            attach(&mut response, &opts.request, opts.timeout, None);
            let data = response.data.unwrap();
            if cursor.is_null() {
                assert!(data.get("next_step").is_none());
            } else {
                assert_eq!(data["next_step"]["action"], "continue_folder_listing");
                assert_eq!(data["next_step"]["args"], json!([
                    "folder", "get", "--id", "7", "--cursor", cursor,
                    "--json", "--protocol-version", "1", "--timeout-ms", "4000"
                ]));
            }
        }
        let opts = options("folder get --id 7");
        let mut response = Response::failure("folder", "RESULT_TOO_LARGE", "listing exceeds response limit");
        attach(&mut response, &opts.request, opts.timeout, None);
        let data = response.data.unwrap();
        let step = &data["next_step"];
        assert_eq!(step["action"], "start_folder_listing");
        assert_eq!(step["args"][3], "7");
        assert_eq!(step["args"][4], "--limit");
    }

    #[test]
    fn receipt_lookup_timeout_keeps_the_apply_id() {
        let opts = options("request get --id original --request-id lookup");
        let mut response = Response::failure("lookup", "TIMEOUT", "pending lookup");
        attach(&mut response, &opts.request, opts.timeout, None);
        let step = &response.data.unwrap()["next_step"];
        assert_eq!(step["action"], "query_receipt");
        assert_eq!(step["args"][3], "original");
    }

    #[test]
    fn apply_and_receipt_distinguish_saved_state_from_failed_effects() {
        let cases = [
            ("committed", "applied", "completed", "applied", "verify_state"),
            ("unchanged", "applied", "completed", "unchanged", "verify_state"),
            ("pending", "pending", "pending", "pending", "query_receipt"),
            ("committed", "failed", "failed", "partial", "inspect_state"),
            ("committed", "superseded", "completed", "superseded", "inspect_state"),
            ("rolled_back", "failed", "failed", "rolled_back", "inspect_state"),
            ("unknown", "failed", "failed", "unknown", "inspect_state"),
            ("not_committed", "failed", "failed", "failed", "inspect_state"),
        ];
        for (commit, presentation, operation, expected, action) in cases {
            for lookup in [false, true] {
                let opts = options(if lookup { "request get --id original" } else { "plan apply --token ready" });
                let original = Response::success("original", json!({}), json!({
                    "scope":"backup", "commit_status":commit, "presentation_status":presentation,
                    "operation_status":operation, "error":(operation == "failed").then_some("fixture failure")
                }));
                let mut response = if lookup {
                    Response::success("lookup", json!({}), json!({"result":original}))
                } else {
                    original
                };
                attach(&mut response, &opts.request, opts.timeout, None);
                assert_eq!(response.exit_code(), 0);
                let envelope = json!(response);
                let data = &envelope["data"];
                let cli = &data["cli"];
                assert_eq!(cli["outcome"], expected);
                assert_eq!(cli["result_path"], if lookup { "/data/result" } else { "" });
                assert_eq!(data["next_step"]["action"], action);
                if let Some(path) = cli.pointer("/issue/path").and_then(Value::as_str) {
                    assert!(envelope.pointer(path).is_some_and(|detail| !detail.is_null()));
                }
            }
        }
        let opts = options("request get --id original");
        let original = Response::failure("original", "PERSISTENCE_ERROR", "fixture error");
        let mut lookup = Response::success("lookup", json!({}), json!({"result":original}));
        attach(&mut lookup, &opts.request, opts.timeout, None);
        let envelope = json!(lookup);
        let issue = &envelope["data"]["cli"]["issue"];
        assert_eq!(issue["code"], "PERSISTENCE_ERROR");
        assert_eq!(envelope.pointer(issue["path"].as_str().unwrap()).unwrap()["message"], "fixture error");
    }

    #[test]
    fn read_retries_preserve_filters_and_loading_never_exposes_a_pagination_hint() {
        let opts = options("folder get --id 7 --limit 25 --cursor next --timeout-ms 4000");
        for mut response in [
            Response::failure("folder", "TIMEOUT", "timed out"),
            Response::success("folder", json!({}), json!({
                "available":true, "loading":true, "page":{"next_cursor":"later"}
            })),
        ] {
            let action = if response.ok { "poll_resource" } else { "retry_read" };
            attach(&mut response, &opts.request, opts.timeout, None);
            let data = response.data.unwrap();
            assert_eq!(data["next_step"]["action"], action);
            assert_eq!(data["next_step"]["args"], json!([
                "folder", "get", "--id", "7", "--limit", "25", "--cursor", "next",
                "--json", "--protocol-version", "1", "--timeout-ms", "4000"
            ]));
        }
    }

    #[test]
    fn workspace_verification_targets_shortcuts_and_falls_back_for_receipt_lookup() {
        let apply = options("plan apply --token ready --timeout-ms 4000");
        let lookup = options("request get --id original --timeout-ms 4000");
        let cases: [(Value, &[&str]); 7] = [
            (json!({"op":"pane.snap","pane_id":"1","target_pane_id":"2","side":"right"}), &["pane", "get", "--id", "1"]),
            (json!({"op":"item.release","item_ids":["item"]}), &["item", "list", "--unassigned"]),
            (json!({"op":"tab.merge","pane_id":"1","into_pane_id":"2"}), &["workspace", "get"]),
            (json!({"op":"tab.select","pane_id":"1"}), &["workspace", "get"]),
            (json!({"op":"tab.reorder","pane_id":"1","pane_ids":["1","2"]}), &["workspace", "get"]),
            (json!({"op":"tab.detach","pane_id":"1"}), &["workspace", "get"]),
            (json!({"op":"pane.arrange","monitor_id":"monitor","columns":[["1","2"]],"icon_columns":4}), &["workspace", "get"]),
        ];
        for (operation, words) in cases {
            let operation = serde_json::from_value(operation).unwrap();
            let original = Response::success("original", json!({}), json!({
                "scope":"workspace","commit_status":"committed","presentation_status":"applied",
                "refs":{}
            }));
            let mut direct = original.clone();
            attach(&mut direct, &apply.request, apply.timeout, Some(&operation));
            let step = &direct.data.as_ref().unwrap()["next_step"];
            assert_eq!(step["action"], "verify_state");
            assert_eq!(step["args"], args(&apply.request, apply.timeout, words));

            let mut retained = Response::success("lookup", json!({}), json!({"result":original}));
            attach(&mut retained, &lookup.request, lookup.timeout, None);
            let step = &retained.data.as_ref().unwrap()["next_step"];
            assert_eq!(step["action"], "verify_state");
            assert_eq!(step["args"], args(&lookup.request, lookup.timeout, &["workspace", "get"]));
        }
    }

    #[test]
    fn font_catalog_feedback_distinguishes_pending_failure_and_ready_results() {
        let mut opts = options("font list --timeout-ms 4000");
        let directory = r"C:\Fixture Space\LucidDesk";
        opts.request.data_dir = Some(directory.into());
        let cases = [
            (json!({"busy":true,"error":null,"families":[]}), "pending"),
            (
                json!({"busy":false,"error":"Font discovery worker disconnected","families":[]}),
                "failed",
            ),
            (json!({"busy":false,"error":null,"families":["Segoe UI"]}), "read"),
        ];
        for (payload, outcome) in cases {
            let mut response = Response::success("fonts", json!({}), payload.clone());
            attach(&mut response, &opts.request, opts.timeout, None);

            assert!(response.ok);
            assert_eq!(response.exit_code(), 0);
            let envelope = json!(response);
            let data = &envelope["data"];
            for field in ["busy", "error", "families"] {
                assert_eq!(data[field], payload[field]);
            }
            assert_eq!(data["cli"]["phase"], "read");
            assert_eq!(data["cli"]["outcome"], outcome);
            let step = &data["next_step"];
            match outcome {
                "pending" => {
                    assert_eq!(step["action"], "poll_resource");
                    assert_eq!(step["automatic_retry"], false);
                    assert_eq!(step["retry_after_ms"], 250);
                    assert_eq!(
                        step["args"],
                        json!([
                            "font", "list", "--json", "--protocol-version", "1",
                            "--timeout-ms", "4000", "--data-dir", directory
                        ])
                    );
                }
                "failed" => {
                    let issue = &data["cli"]["issue"];
                    assert_eq!(issue["code"], "FONT_DISCOVERY_FAILED");
                    assert_eq!(issue["path"], "/data/error");
                    assert_eq!(
                        envelope.pointer(issue["path"].as_str().unwrap()),
                        Some(&payload["error"])
                    );
                    assert_eq!(step["action"], "inspect_state");
                    assert_eq!(step["automatic_retry"], false);
                    assert!(step["note"].as_str().unwrap().contains("font discovery"));
                }
                _ => {
                    assert!(data.get("next_step").is_none());
                    assert!(data["cli"].get("issue").is_none());
                }
            }
        }
    }

    #[test]
    fn search_receipts_verify_the_search_pane_and_failed_searches_expose_the_detail() {
        let opts = options("request get --id original");
        let original = Response::success("original", json!({}), json!({
            "scope":"runtime", "commit_status":"not_persisted", "presentation_status":"applied",
            "runtime_result":{"pane_id":"7", "generation":"4", "busy":true}
        }));
        let mut receipt = Response::success("lookup", json!({}), json!({"result":original}));
        attach(&mut receipt, &opts.request, opts.timeout, None);
        let data = receipt.data.unwrap();
        assert_eq!(data["cli"]["outcome"], "applied");
        assert_eq!(data["next_step"]["action"], "verify_state");
        let args = data["next_step"]["args"].as_array().unwrap();
        assert_eq!(&args[..4], &[json!("search"), json!("get"), json!("--id"), json!("7")]);

        let opts = options("search get --id 7");
        let mut failed = Response::success("query", json!({}), json!({"generation":"4", "failed":true, "status":"backend failure"}));
        attach(&mut failed, &opts.request, opts.timeout, None);
        let data = failed.data.unwrap();
        assert_eq!(data["cli"]["outcome"], "failed");
        assert_eq!(data["cli"]["issue"], json!({"code":"SEARCH_FAILED","path":"/data/status"}));
        assert_eq!(data["next_step"]["args"][0], "settings");
    }

    #[test]
    fn pending_sort_continuation_preserves_preview_id_and_plan() {
        let options = options("pane sort --id 1 --sort-column size --dry-run");
        let plan = json!({"protocol_version":1,"base":{"instance_id":"app","state_version":"1","inventory_version":"1","topology_token":"1"},
            "operations":[{"op":"pane.sort","pane_id":"1","sort_column":"size"}]});
        let mut response = Response::failure("metadata-preview", "SORT_METADATA_PENDING", "pending");
        response.data = Some(json!({"pending_preview":{"request_id":"metadata-preview","plan":plan}}));
        attach(&mut response, &options.request, options.timeout, None);
        let step = &response.data.as_ref().unwrap()["next_step"];
        assert_eq!(step["action"], "wait_and_preview");
        assert_eq!(step["retry_after_ms"], 250);
        assert_eq!(step["stdin_json"], plan);
        let args: Vec<_> = step["args"].as_array().unwrap().iter().map(|v|v.as_str().unwrap()).collect();
        assert!(args.windows(2).any(|p|p == ["--request-id", "metadata-preview"]));
        assert_eq!(&args[..2], ["plan", "preview"]);
        assert_eq!(step["automatic_retry"], false);
    }

    #[test]
    fn preview_continuation_is_executable_without_shell_parsing() {
        let mut options = options("pane create --title test --dry-run");
        options.request.command = "plan.preview".into();
        options.request.data_dir = Some(std::env::current_dir().unwrap().to_string_lossy().into());
        let mut response = Response::success(
            "preview",
            json!({}),
            json!({"plan_token":"token with spaces"}),
        );
        attach(&mut response, &options.request, options.timeout, None);
        let step = &response.data.as_ref().unwrap()["next_step"];
        assert_eq!(step["action"], "review_then_apply");
        let parsed = crate::parse(
            step["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| OsString::from(value.as_str().unwrap()))
                .collect(),
        )
        .unwrap();
        assert_eq!(parsed.request.command, "plan.apply");
        assert_eq!(parsed.request.token.as_deref(), Some("token with spaces"));
        assert!(parsed.json);
        assert_ne!(parsed.request.request_id, "preview");
        assert_eq!(parsed.timeout, options.timeout);
        assert!(parsed.request.data_dir.is_some());
    }

    #[test]
    fn receipt_lookup_uses_original_id_and_preserves_status() {
        let options = options("request get --id original");
        for (status, action) in [
            ("pending", Some("query_receipt")),
            ("failed", Some("inspect_state")),
            ("superseded", Some("inspect_state")),
            ("applied", Some("verify_state")),
        ] {
            let original = json!({"request_id":"original","ok":true,"data":{
                "commit_status":"committed","presentation_status":status}});
            let mut response = Response::success("lookup", json!({}), json!({"result":original}));
            attach(&mut response, &options.request, options.timeout, None);
            let data = response.data.unwrap();
            assert_eq!(data["result"], original);
            assert_eq!(data["next_step"]["action"].as_str(), action);
            if status == "pending" {
                assert_eq!(data["next_step"]["args"][3], "original");
            }
        }
    }

    #[test]
    fn failed_effects_inspect_their_resource_for_direct_and_retained_receipts() {
        for (scope, command) in [
            ("settings", Some(["settings", "get"])),
            ("system", Some(["startup", "get"])),
            ("backup", Some(["backup", "list"])),
            ("workspace", Some(["workspace", "get"])),
            ("runtime", None),
        ] {
            for wrapped in [false, true] {
                let options = options(if wrapped {
                    "request get --id original"
                } else {
                    "plan apply --token preview --request-id original"
                });
                let original = Response::success("original", json!({}), json!({"scope":scope,"commit_status":"committed","presentation_status":"failed"}));
                let mut response = if wrapped { Response::success("lookup", json!({}), json!({"result":original})) } else { original };
                attach(&mut response, &options.request, options.timeout, None);
                let data = response.data.unwrap();
                let step = &data["next_step"];
                assert_eq!(step["action"], "inspect_state");
                if let Some(command) = command {
                    assert_eq!(step["args"][0], command[0]);
                    assert_eq!(step["args"][1], command[1]);
                } else {
                    assert!(step.get("args").is_none());
                }
            }
        }
    }
    #[test]
    fn busy_preview_provides_read_only_wait_instructions_without_submission() {
        let opts = options("backup create --dry-run");
        for (reason, command, path, retry_after_ms) in [
            ("workspace_save_pending", "status", "data.workspace_save_pending", 400),
            ("backup_task_running", "backup", "data.busy", 250),
        ] {
            let mut response = Response::failure("preview", "BUSY", "localized message");
            response.data = Some(json!({"busy":{"reason":reason,"phase":"preview","retry_after_ms":retry_after_ms},"operation_submitted":false}));
            attach(&mut response, &opts.request, opts.timeout, opts.operation.as_ref());
            assert_eq!(response.exit_code(), 6);
            assert!(response.error.as_ref().unwrap().retryable);
            let data = response.data.unwrap();
            let step = &data["next_step"];
            assert_eq!(step["action"], "wait_for_idle");
            assert_eq!(step["args"][0], command);
            assert_eq!(step["retry_after_ms"], retry_after_ms);
            assert_eq!(step["until"]["path"], path);
            assert_eq!(step["automatic_retry"], false);
            assert_eq!(data["operation_submitted"], false);
        }
        let mut response = Response::failure("apply", "BUSY", "queue full");
        let opts = options("plan apply --token token --request-id apply");
        attach(&mut response, &opts.request, opts.timeout, None);
        let data = response.data.unwrap();
        assert_eq!(data["cli"]["outcome"], "unknown");
        assert_eq!(data["next_step"]["action"], "query_receipt");
    }
    #[test]
    fn uncertain_apply_is_queried_not_repeated() {
        let options = options("plan apply --token token --request-id fixed");
        for code in [
            "TIMEOUT",
            "TRANSPORT_ERROR",
            "RESULT_TOO_LARGE",
            "REQUEST_ID_REUSED",
            "RESULT_UNKNOWN",
            "CONFLICT",
            "ACCESS_DENIED",
        ] {
            let mut response = Response::failure("fixed", code, "test");
            let exit = response.exit_code();
            attach(&mut response, &options.request, options.timeout, None);
            assert_eq!(response.exit_code(), exit);
            assert_eq!(response.error.as_ref().unwrap().code, code);
            let step = &response.data.unwrap()["next_step"];
            assert_eq!(step["automatic_retry"], false);
            if matches!(code, "TIMEOUT" | "TRANSPORT_ERROR" | "RESULT_TOO_LARGE" | "REQUEST_ID_REUSED") {
                assert_eq!(step["action"], "query_receipt");
                assert_eq!(step["args"][3], "fixed");
            }
        }
    }
}
