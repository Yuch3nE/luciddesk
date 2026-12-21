//! Typed views over stable v1 fields. Extra data stays in the original envelope.
use crate::{Context, Response};
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Copy)]
pub struct PreviewResult<'a> {
    pub plan_token: &'a str,
    pub changed: Option<bool>,
    pub expires_in_seconds: Option<u64>,
    pub diff: Option<&'a Value>,
}

impl<'a> PreviewResult<'a> {
    pub fn from_data(data: &'a Value) -> Option<Self> {
        let token = data.get("plan_token")?.as_str()?;
        if token.is_empty() || crate::exceeds_limit(token, 128) {
            return None;
        }
        Some(Self {
            plan_token: token,
            changed: data.get("changed").and_then(Value::as_bool),
            expires_in_seconds: data.get("expires_in_seconds").and_then(Value::as_u64),
            diff: data.get("diff"),
        })
    }
}

impl Response {
    #[must_use]
    pub fn context(&self) -> Option<Context> {
        Context::deserialize(self.context.as_ref()?).ok()
    }

    #[must_use]
    pub fn preview(&self) -> Option<PreviewResult<'_>> {
        PreviewResult::from_data(self.data.as_ref().filter(|_| self.ok)?)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiptOutcome {
    Applied,
    Unchanged,
    Pending,
    Partial,
    Failed,
    RolledBack,
    Superseded,
    CommitUnknown,
    Unknown,
}

/// Both direct apply and request.get use the same status precedence. Unrecognized
/// or incomplete combinations never imply that a change was applied.
#[derive(Debug, Clone, Copy)]
pub struct ApplyReceipt<'a> {
    pub commit_status: Option<&'a str>,
    pub presentation_status: Option<&'a str>,
    pub operation_status: Option<&'a str>,
}

impl<'a> ApplyReceipt<'a> {
    #[must_use]
    pub fn from_data(data: Option<&'a Value>) -> Self {
        let field = |key: &str| data?.get(key)?.as_str();
        Self {
            commit_status: field("commit_status"),
            presentation_status: field("presentation_status"),
            operation_status: field("operation_status"),
        }
    }

    #[must_use]
    pub fn outcome(&self) -> ReceiptOutcome {
        match (
            self.commit_status,
            self.presentation_status,
            self.operation_status,
        ) {
            (Some("unknown"), _, _) => ReceiptOutcome::CommitUnknown,
            (Some("rolled_back"), _, _) => ReceiptOutcome::RolledBack,
            (_, Some("superseded"), _) => ReceiptOutcome::Superseded,
            (Some("committed"), Some("failed"), _) | (Some("committed"), _, Some("failed")) => {
                ReceiptOutcome::Partial
            }
            (_, Some("failed"), _) | (_, _, Some("failed")) => ReceiptOutcome::Failed,
            (Some("pending"), _, _) | (_, Some("pending"), _) | (_, _, Some("pending")) => {
                ReceiptOutcome::Pending
            }
            (Some("unchanged"), Some("applied"), None | Some("completed")) => {
                ReceiptOutcome::Unchanged
            }
            (Some("committed" | "not_persisted"), Some("applied"), None | Some("completed")) => {
                ReceiptOutcome::Applied
            }
            _ => ReceiptOutcome::Unknown,
        }
    }
}
