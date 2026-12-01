//! Classify outcomes without changing the wire response or its exit code.
use serde_json::{Value, json};

pub(super) fn summarize(
    phase: &str,
    command: &str,
    data: Option<&Value>,
    error: Option<(&str, &str)>,
    result_path: &str,
) -> Value {
    let field = |name: &str| data.and_then(|value| value.get(name));
    let flag = |name| field(name).and_then(Value::as_bool);
    let text = |name| field(name).and_then(Value::as_str);
    let (outcome, issue) = if let Some((code, path)) = error {
        let outcome = match (phase, code) {
            ("preview", "SORT_METADATA_PENDING") => "pending",
            (
                "apply",
                "TIMEOUT"
                | "TRANSPORT_ERROR"
                | "BUSY"
                | "RESULT_TOO_LARGE"
                | "PLAN_ALREADY_APPLIED",
            )
            | (
                "receipt",
                "RESULT_UNKNOWN" | "RESULT_TOO_LARGE" | "TIMEOUT" | "TRANSPORT_ERROR" | "BUSY",
            ) => "unknown",
            _ => "failed",
        };
        (outcome, Some((code, path)))
    } else if matches!(phase, "apply" | "receipt") {
        let commit = text("commit_status");
        let presentation = text("presentation_status");
        let operation = text("operation_status");
        let effect_detail = if text("presentation_error").is_some() {
            "/data/presentation_error"
        } else if text("error").is_some() {
            "/data/error"
        } else if operation == Some("failed") {
            "/data/operation_status"
        } else {
            "/data/presentation_status"
        };
        match (commit, presentation, operation) {
            (Some("unknown"), _, _) => (
                "unknown",
                Some((
                    "COMMIT_UNKNOWN",
                    if text("error").is_some() {
                        "/data/error"
                    } else {
                        "/data/commit_status"
                    },
                )),
            ),
            (Some("rolled_back"), _, _) => (
                "rolled_back",
                Some(("OPERATION_ROLLED_BACK", effect_detail)),
            ),
            (_, Some("superseded"), _) => {
                ("superseded", Some(("EFFECT_SUPERSEDED", effect_detail)))
            }
            (Some("committed"), Some("failed"), _) | (Some("committed"), _, Some("failed")) => {
                ("partial", Some(("EFFECT_FAILED", effect_detail)))
            }
            (_, Some("failed"), _) | (_, _, Some("failed")) => {
                ("failed", Some(("EFFECT_FAILED", effect_detail)))
            }
            (Some("pending"), _, _) | (_, Some("pending"), _) | (_, _, Some("pending")) => {
                ("pending", None)
            }
            (Some("unchanged"), Some("applied"), None | Some("completed")) => ("unchanged", None),
            (Some("committed" | "not_persisted"), Some("applied"), None | Some("completed")) => {
                ("applied", None)
            }
            _ => ("unknown", Some(("RECEIPT_STATUS_UNKNOWN", "/data"))),
        }
    } else {
        match command {
            "plan.preview" if text("plan_token").is_some_and(|token| !token.is_empty()) => {
                ("preview_ready", None)
            }
            "plan.preview" => ("unknown", Some(("PREVIEW_TOKEN_MISSING", "/data"))),
            "folder.get" if text("error").is_some() => {
                ("failed", Some(("FOLDER_LOAD_FAILED", "/data/error")))
            }
            "folder.get" if flag("available") == Some(false) => (
                "unavailable",
                Some(("FOLDER_UNAVAILABLE", "/data/available")),
            ),
            "folder.get" if flag("loading") == Some(true) => ("pending", None),
            "search.get" if flag("failed") == Some(true) => {
                ("failed", Some(("SEARCH_FAILED", "/data/status")))
            }
            "search.get" if flag("busy") == Some(true) || flag("replacing") == Some(true) => {
                ("pending", None)
            }
            "startup.get" if text("error").is_some() => {
                ("failed", Some(("STARTUP_QUERY_FAILED", "/data/error")))
            }
            "font.list" if text("error").is_some() => {
                ("failed", Some(("FONT_DISCOVERY_FAILED", "/data/error")))
            }
            "startup.get" | "font.list" if flag("busy") == Some(true) => ("pending", None),
            _ => ("read", None),
        }
    };

    let mut summary = json!({"phase":phase,"outcome":outcome,"result_path":result_path});
    if let Some((code, path)) = issue {
        summary["issue"] = json!({"code":code,"path":format!("{result_path}{path}")});
    }
    summary
}
