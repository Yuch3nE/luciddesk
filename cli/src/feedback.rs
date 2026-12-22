//! Classify outcomes without changing the wire response or its exit code.
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Outcome {
    Pending,
    Unknown,
    Failed,
    RolledBack,
    Superseded,
    Partial,
    Unchanged,
    Applied,
    PreviewReady,
    Unavailable,
    Read,
}

pub(super) fn summarize(
    phase: &str,
    command: &str,
    result: &luciddesk_api::ResultView<'_>,
) -> (Outcome, Value) {
    let data = result.data;
    let result_path = if result.nested { "/data/result" } else { "" };
    let field = |name: &str| data.and_then(|value| value.get(name));
    let flag = |name| field(name).and_then(Value::as_bool);
    let text = |name| field(name).and_then(Value::as_str);
    use luciddesk_api::ResultStatus;
    let (outcome, issue) = match result.status {
        ResultStatus::Error(code, status) => {
            use luciddesk_api::ErrorOutcome;
            let outcome = match status {
                ErrorOutcome::Pending => Outcome::Pending,
                ErrorOutcome::Unknown => Outcome::Unknown,
                ErrorOutcome::Failed => Outcome::Failed,
            };
            (outcome, Some((code, "/error")))
        }
        ResultStatus::Receipt(status) => {
            use luciddesk_api::ReceiptOutcome;
            let effect_detail = if text("presentation_error").is_some() {
                "/data/presentation_error"
            } else if text("error").is_some() {
                "/data/error"
            } else if text("operation_status") == Some("failed") {
                "/data/operation_status"
            } else {
                "/data/presentation_status"
            };
            match status {
                ReceiptOutcome::CommitUnknown => (
                    Outcome::Unknown,
                    Some((
                        "COMMIT_UNKNOWN",
                        if text("error").is_some() {
                            "/data/error"
                        } else {
                            "/data/commit_status"
                        },
                    )),
                ),
                ReceiptOutcome::RolledBack => (
                    Outcome::RolledBack,
                    Some(("OPERATION_ROLLED_BACK", effect_detail)),
                ),
                ReceiptOutcome::Superseded => (
                    Outcome::Superseded,
                    Some(("EFFECT_SUPERSEDED", effect_detail)),
                ),
                ReceiptOutcome::Partial => {
                    (Outcome::Partial, Some(("EFFECT_FAILED", effect_detail)))
                }
                ReceiptOutcome::Failed => (Outcome::Failed, Some(("EFFECT_FAILED", effect_detail))),
                ReceiptOutcome::Pending => (Outcome::Pending, None),
                ReceiptOutcome::Unchanged => (Outcome::Unchanged, None),
                ReceiptOutcome::Applied => (Outcome::Applied, None),
                ReceiptOutcome::Unknown => {
                    (Outcome::Unknown, Some(("RECEIPT_STATUS_UNKNOWN", "/data")))
                }
            }
        }
        ResultStatus::Success => match command {
            "plan.preview"
                if data
                    .and_then(luciddesk_api::PreviewResult::from_data)
                    .is_some() =>
            {
                (Outcome::PreviewReady, None)
            }
            "plan.preview" => (Outcome::Unknown, Some(("PREVIEW_TOKEN_MISSING", "/data"))),
            "folder.get" if text("error").is_some() => {
                (Outcome::Failed, Some(("FOLDER_LOAD_FAILED", "/data/error")))
            }
            "folder.get" if flag("available") == Some(false) => (
                Outcome::Unavailable,
                Some(("FOLDER_UNAVAILABLE", "/data/available")),
            ),
            "folder.get" if flag("loading") == Some(true) => (Outcome::Pending, None),
            "search.get" if flag("failed") == Some(true) => {
                (Outcome::Failed, Some(("SEARCH_FAILED", "/data/status")))
            }
            "search.get" if flag("busy") == Some(true) || flag("replacing") == Some(true) => {
                (Outcome::Pending, None)
            }
            "startup.get" if text("error").is_some() => (
                Outcome::Failed,
                Some(("STARTUP_QUERY_FAILED", "/data/error")),
            ),
            "font.list" if text("error").is_some() => (
                Outcome::Failed,
                Some(("FONT_DISCOVERY_FAILED", "/data/error")),
            ),
            "startup.get" | "font.list" if flag("busy") == Some(true) => (Outcome::Pending, None),
            _ => (Outcome::Read, None),
        },
    };

    let mut summary = json!({"phase":phase,"outcome":outcome,"result_path":result_path});
    if let Some((code, path)) = issue {
        summary["issue"] = json!({"code":code,"path":format!("{result_path}{path}")});
    }
    (outcome, summary)
}
