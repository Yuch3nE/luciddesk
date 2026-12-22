//! Update the original receipt as asynchronous presentation and system jobs finish.
use super::*;

fn result_is_failed(response: &Response) -> bool {
    response
        .data
        .as_ref()
        .is_some_and(|data| data["presentation_status"] == "failed")
}

impl Plans {
    pub(in crate::pane::control) fn system_result(
        &mut self,
        id: &str,
        data: serde_json::Value,
    ) -> Option<Response> {
        let receipt = self.receipts.iter_mut().find(|r| r.id == id)?;
        if data["presentation_status"] == "failed"
            && let Some(error) = data["error"].as_str()
        {
            crate::error_report::log("cli.operation", &format!("request={id} cause={error}"));
        }
        let was_pending = receipt_pending(receipt);
        receipt.response.data = Some(data);
        if was_pending && !receipt_pending(receipt) {
            receipt.expires = Instant::now() + Duration::from_secs(600);
        }
        Some(receipt.response.clone())
    }

    pub(in crate::pane::control) fn refresh_desktop(&mut self, state: &PaneApp) {
        if !self
            .receipts
            .iter()
            .any(|receipt| receipt.desktop_membership.is_some())
        {
            return;
        }
        let desired = hybrid::desired_membership(state);
        let status = hybrid::membership_status(state);
        for receipt in &mut self.receipts {
            let Some(expected) = &receipt.desktop_membership else {
                continue;
            };
            let (result, error) = if *expected != desired {
                (
                    "superseded",
                    Some(
                        "Desktop membership changed after this commit; inspect the current workspace",
                    ),
                )
            } else if status == "disconnected" {
                (
                    "failed",
                    Some(
                        "Desktop component disconnected after commit; inspect state after reconnection",
                    ),
                )
            } else if status == "applied" {
                ("applied", None)
            } else {
                continue;
            };
            if let Some(data) = receipt.response.data.as_mut() {
                data["presentation_status"] = json!(result);
                if let Some(error) = error {
                    data["presentation_error"] = json!(error);
                }
            }
            if result == "failed"
                && let Some(error) = error
            {
                crate::error_report::log(
                    "cli.presentation",
                    &format!("request={} cause={error}", receipt.id),
                );
            }
            receipt.desktop_membership = None;
            receipt.expires = Instant::now() + Duration::from_secs(600);
        }
    }
    pub(in crate::pane::control) fn awaits_desktop(&self, request_id: &str) -> bool {
        self.receipts
            .iter()
            .any(|receipt| receipt.id == request_id && receipt.desktop_membership.is_some())
    }

    pub(in crate::pane::control) fn presentation_result(
        &mut self,
        response: &mut Response,
        result: Result<(), String>,
    ) {
        let Some(data) = response.data.as_mut() else {
            return;
        };
        match result {
            Ok(()) => {
                data["presentation_status"] = json!(if self.awaits_desktop(&response.request_id) {
                    "pending"
                } else {
                    "applied"
                })
            }
            Err(error) => {
                crate::error_report::log(
                    "cli.presentation",
                    &format!("request={} cause={error}", response.request_id),
                );
                data["presentation_status"] = json!("failed");
                data["presentation_error"] = json!(error);
            }
        }
        if let Some(receipt) = self
            .receipts
            .iter_mut()
            .find(|r| r.id == response.request_id)
        {
            if result_is_failed(response) {
                receipt.desktop_membership = None;
            }
            receipt.response = response.clone();
        }
    }
}
