//! Protocol decisions only. Clients choose how to present or schedule the next step.
use crate::{ApplyReceipt, ReceiptOutcome, Request, Response};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    RetryRead,
    RetryPreview,
    WaitForIdle,
    WaitAndPreview,
    QueryReceipt,
    RestartListing,
    StartListing,
    RefreshAndPreview,
    InspectState,
    ResolveTarget,
    InspectLock,
    InspectCapabilities,
    StartMatchingApp,
    CheckVersions,
    CheckWorkspace,
    CheckAccess,
    CheckInput,
    InspectError,
}

/// An error can leave the result of an earlier submission unresolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorOutcome {
    Pending,
    Unknown,
    Failed,
}

/// The wire error and a successful receipt are mutually exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultStatus<'a> {
    Success,
    Error(&'a str, ErrorOutcome),
    Receipt(ReceiptOutcome),
}

/// A lookup can succeed while the stored operation failed. Outer errors take precedence.
#[derive(Debug)]
pub struct ResultView<'a> {
    pub data: Option<&'a Value>,
    pub status: ResultStatus<'a>,
    pub nested: bool,
    pub receipt_id: &'a str,
    pub recovery: Option<Recovery>,
}

impl Response {
    /// Use the original request, including its ID, even after a transport timeout.
    #[must_use]
    pub fn result_for<'a>(&'a self, request: &'a Request) -> ResultView<'a> {
        let lookup = request.command == "request.get";
        let result = self
            .data
            .as_ref()
            .filter(|_| lookup && self.error.is_none())
            .and_then(|data| data.get("result"))
            .filter(|v| v.is_object());
        let data = result.map_or(self.data.as_ref(), |r| r.get("data"));
        let error_code = self
            .error
            .as_ref()
            .map(|e| e.code.as_str())
            .or_else(|| result?.pointer("/error/code")?.as_str());
        let receipt_id = if lookup {
            request.id.as_deref().unwrap_or(&request.request_id)
        } else {
            &request.request_id
        };
        let (status, recovery) = if let Some(code) = error_code {
            let (outcome, step) = Recovery::for_error(request, code, data, result.is_some());
            (ResultStatus::Error(code, outcome), Some(step))
        } else if lookup || request.command == "plan.apply" {
            let outcome = ApplyReceipt::from_data(data).outcome();
            let step = match outcome {
                ReceiptOutcome::Pending => Some(Recovery::QueryReceipt),
                ReceiptOutcome::Applied | ReceiptOutcome::Unchanged => None,
                _ => Some(Recovery::InspectState),
            };
            (ResultStatus::Receipt(outcome), step)
        } else {
            (ResultStatus::Success, None)
        };
        ResultView {
            status,
            data,
            nested: result.is_some(),
            receipt_id,
            recovery,
        }
    }
}

impl Recovery {
    fn for_error(
        request: &Request,
        code: &str,
        data: Option<&Value>,
        nested: bool,
    ) -> (ErrorOutcome, Self) {
        use ErrorOutcome::{Failed, Pending, Unknown};
        let command = request.command.as_str();
        let paged = request.folder_page.is_some() || request.search_page.is_some();
        // A failed lookup says nothing about the original write. Admission can
        // also reject a replay before the server checks its receipt.
        let failure = if command == "request.get" && !nested { Unknown } else { Failed };
        let admission = if command == "plan.apply" { Unknown } else { failure };

        match code {
            "BUSY" if command == "plan.preview" && data.is_some_and(|d| {
                d.pointer("/busy/phase").and_then(Value::as_str) == Some("preview")
                    && d["operation_submitted"] == false
            }) => (Failed, Self::WaitForIdle),
            "TIMEOUT" | "TRANSPORT_ERROR" | "BUSY" => match command {
                "request.get" if nested => (Unknown, Self::InspectState),
                "plan.apply" | "request.get" => (Unknown, Self::QueryReceipt),
                "plan.preview" => (Failed, Self::RetryPreview),
                _ => (Failed, Self::RetryRead),
            },
            "RESULT_TOO_LARGE" if command == "plan.apply" => (Unknown, Self::QueryReceipt),
            "REQUEST_ID_REUSED" if command == "plan.apply" => (Failed, Self::QueryReceipt),
            "PLAN_EXPIRED" | "PLAN_ALREADY_APPLIED" if command == "plan.apply" || nested => {
                (Unknown, Self::InspectState)
            }
            "RESULT_UNKNOWN" | "RESULT_TOO_LARGE" if command == "request.get" => {
                (Unknown, Self::InspectState)
            }
            "SORT_METADATA_PENDING" if command == "plan.preview" => (Pending, Self::WaitAndPreview),
            "CONFLICT" if paged => (failure, Self::RestartListing),
            "RESULT_TOO_LARGE" if !paged && matches!(command, "folder.get" | "search.get") => {
                (Failed, Self::StartListing)
            }
            "CONFLICT" => (failure, Self::RefreshAndPreview),
            "RESULT_UNKNOWN" | "PLAN_ALREADY_APPLIED" | "PLAN_EXPIRED" | "PERSISTENCE_ERROR" => {
                (failure, Self::InspectState)
            }
            "NOT_FOUND" => (failure, Self::ResolveTarget),
            "PANE_LOCKED" => (failure, Self::InspectLock),
            "CAPABILITY_UNAVAILABLE" => (failure, Self::InspectCapabilities),
            "APP_NOT_RUNNING" => (admission, Self::StartMatchingApp),
            "PROTOCOL_MISMATCH" => (admission, Self::CheckVersions),
            "DATA_DIR_MISMATCH" => (admission, Self::CheckWorkspace),
            "ACCESS_DENIED" => (admission, Self::CheckAccess),
            "INVALID_REQUEST" => (failure, Self::CheckInput),
            _ => (failure, Self::InspectError),
        }
    }
}
