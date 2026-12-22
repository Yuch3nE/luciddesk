use luciddesk_api::{
    Command, ItemFilter, Operation, PlanCommand, ReceiptOutcome, Recovery, Request, Response,
    transport::DispatchStage,
};
use serde_json::{Value, json};

fn preview(operations: &Value) -> Request {
    let mut request = Request::new("plan.preview");
    request.plan = Some(serde_json::from_value(json!({
        "protocol_version":1,
        "base":{"instance_id":"app","state_version":"1","inventory_version":"1","topology_token":"t"},
        "operations":operations,
    })).unwrap());
    request
}

#[test]
fn shared_schema_cases_match_admission() {
    let cases: Vec<(bool, Value)> =
        serde_json::from_str(include_str!("fixtures/plan-cases.json")).unwrap();
    for (valid, ops) in cases {
        let request = preview(&ops);
        assert_eq!(request.validate().is_ok(), valid, "{request:?}");
        assert_eq!(
            matches!(
                Command::try_from(&request),
                Ok(Command::Plan(PlanCommand::Preview(_)))
            ),
            valid
        );
    }
    let fixtures: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/operations.json")).unwrap();
    let schema: Value = serde_json::from_str(luciddesk_api::PROTOCOL_SCHEMA).unwrap();
    let exclusive = schema
        .pointer("/$defs/plan/properties/operations/then/items/properties/op/not/enum")
        .unwrap()
        .as_array()
        .unwrap();
    for fixture in fixtures {
        let request = preview(&json!([fixture]));
        assert!(request.validate().is_ok(), "{fixture}");
        let op = &request.plan.as_ref().unwrap().operations[0];
        let scope = luciddesk_api::discovery::command_info(fixture["op"].as_str().unwrap())
            .unwrap()
            .effect_scope;
        assert_eq!(
            op.is_runtime(),
            matches!(scope, "runtime" | "startup" | "backup" | "restore"),
            "{fixture}"
        );
        let singleton = op.is_runtime() || matches!(op, Operation::SettingsUpdate { .. });
        assert_eq!(exclusive.contains(&fixture["op"]), singleton, "{fixture}");
    }
}

#[test]
fn folder_widths_follow_storage_tolerance_beyond_schema_bounds() {
    let rounded = preview(&json!([{"op":"folder.update","pane_id":"1",
        "column_widths":[0.30,0.11,0.16,0.429]}]));
    assert!(rounded.validate().is_err());
    for (last, valid) in [(0.25, true), (0.2505, true), (0.252, false), (0.248, false)] {
        let request = preview(&json!([{"op":"folder.update","pane_id":"1",
            "column_widths":[0.25,0.25,0.25,last]}]));
        assert_eq!(request.validate().is_ok(), valid, "{last}");
    }
}

#[test]
fn operation_limit_is_inclusive() {
    let request = preview(&json!([{"op":"pane.remove","pane_id":"1"}]));
    let mut plan = request.plan.unwrap();
    plan.operations.resize(256, plan.operations[0].clone());
    assert!(plan.validate().is_ok());
    plan.operations.push(plan.operations[0].clone());
    assert!(plan.validate().is_err());
}

#[test]
fn unicode_ids_are_addressable_by_receipt_and_cursor() {
    for (size, valid) in [(0, false), (43, true), (128, true), (129, false)] {
        let opaque = "🗂".repeat(size);
        let mut request = Request::new("status");
        request.request_id.clone_from(&opaque);
        assert_eq!(request.validate().is_ok(), valid);
        let mut receipt = Request::new("request.get");
        receipt.id = Some(opaque.clone());
        assert_eq!(receipt.validate().is_ok(), valid);
        let mut apply = Request::new("plan.apply");
        apply.token = Some(opaque.clone());
        assert_eq!(apply.validate().is_ok(), valid);
        let mut folder = Request::new("folder.get");
        folder.id = Some("1".into());
        folder.folder_page = Some(luciddesk_api::PageRequest {
            limit: None,
            cursor: Some(opaque),
        });
        assert_eq!(folder.validate().is_ok(), valid);
    }
}

#[test]
fn typed_commands_borrow_payloads_and_reject_conflicting_filters() {
    let mut r = Request::new("item.list");
    assert!(matches!(
        Command::try_from(&r),
        Ok(Command::ItemList(ItemFilter::All))
    ));
    r.pane = Some("9007199254740993".into());
    assert!(matches!(
        Command::try_from(&r),
        Ok(Command::ItemList(ItemFilter::Pane(9_007_199_254_740_993)))
    ));
    r.unassigned = true;
    assert!(Command::try_from(&r).is_err());
    let r = preview(&json!([{"op":"backup.create"}]));
    let Command::Plan(PlanCommand::Preview(plan)) = Command::try_from(&r).unwrap() else {
        panic!()
    };
    assert!(std::ptr::eq(plan, r.plan.as_ref().unwrap()));
}

#[test]
fn contradictory_envelopes_are_protocol_errors() {
    for mut response in [
        Response::failure("x", "BUSY", "busy"),
        Response::success("x", json!({}), json!({})),
    ] {
        assert!(response.validate().is_ok());
        response.ok = !response.ok;
        assert!(response.validate().is_err());
        assert_eq!(response.exit_code(), 10);
    }
}

#[test]
fn recovery_uses_the_original_submission_even_if_a_later_attempt_never_started() {
    let timeout = std::io::Error::from(std::io::ErrorKind::TimedOut);
    for (command, expected) in [
        ("status", Recovery::RetryRead),
        ("plan.preview", Recovery::RetryPreview),
        ("plan.apply", Recovery::QueryReceipt),
        ("request.get", Recovery::QueryReceipt),
    ] {
        let mut request = Request::new(command);
        request.request_id = "attempt".into();
        if command == "request.get" {
            request.id = Some("original".into());
        }
        for stage in [DispatchStage::Connecting, DispatchStage::Dispatching] {
            let response = stage.failure(&request, &timeout);
            let result = response.result_for(&request);
            assert_eq!(result.recovery, Some(expected));
            assert_eq!(
                result.receipt_id,
                if command == "request.get" {
                    "original"
                } else {
                    "attempt"
                }
            );
        }
    }
}

#[test]
fn restore_receipts_keep_rollback_evidence_and_never_suggest_replay() {
    for (commit, expected) in [
        ("committed", ReceiptOutcome::Partial),
        ("rolled_back", ReceiptOutcome::RolledBack),
        ("unknown", ReceiptOutcome::CommitUnknown),
        ("not_committed", ReceiptOutcome::Failed),
    ] {
        let receipt = json!({
            "scope":"backup", "operation_status":"failed", "commit_status":commit,
            "presentation_status":"failed", "rollback_path":"previous.db"
        });
        let mut apply = Request::new("plan.apply");
        apply.request_id = "original".into();
        let mut lookup = Request::new("request.get");
        lookup.id = Some(apply.request_id.clone());
        let direct = Response::success("original", json!({}), receipt.clone());
        let retained = Response::success("lookup", json!({}), json!({"result":direct}));
        for (request, response) in [(&apply, &direct), (&lookup, &retained)] {
            let view = response.result_for(request);
            assert_eq!(view.status, luciddesk_api::ResultStatus::Receipt(expected));
            assert_eq!(view.data, Some(&receipt));
            assert_eq!(view.receipt_id, "original");
            assert_eq!(view.recovery, Some(Recovery::InspectState));
        }
    }
}

#[test]
fn pending_partial_and_unknown_receipts_never_report_applied() {
    let mut request = Request::new("request.get");
    request.id = Some("apply".into());
    for (status, expected, recovery) in [
        ("pending", ReceiptOutcome::Pending, Recovery::QueryReceipt),
        ("failed", ReceiptOutcome::Partial, Recovery::InspectState),
        ("future", ReceiptOutcome::Unknown, Recovery::InspectState),
    ] {
        let inner = Response::success(
            "apply",
            json!({}),
            json!({
                "commit_status":"committed","presentation_status":status,"new_field":42
            }),
        );
        let response = Response::success("lookup", json!({}), json!({"result":inner}));
        let result = response.result_for(&request);
        assert!(result.nested);
        assert_eq!(
            result.status,
            luciddesk_api::ResultStatus::Receipt(expected)
        );
        assert_eq!(result.recovery, Some(recovery));
        assert_eq!(result.data.unwrap()["new_field"], 42);
    }
}

#[test]
fn a_lookup_cannot_return_another_writes_receipt() {
    let mut request = Request::new("request.get");
    request.id = Some("expected".into());
    let original = Response::success("expected", json!({}), json!({"commit_status":"pending"}));
    let mut lookup = Response::success(&request.request_id, json!({}), json!({"result":original}));
    assert!(lookup.validate_for(&request).is_ok());
    lookup.data.as_mut().unwrap()["result"]["request_id"] = json!("other");
    assert!(lookup.validate_for(&request).is_err());
    lookup.data.as_mut().unwrap()["result"]["request_id"] = json!("expected");
    lookup.data.as_mut().unwrap()["result"]["ok"] = json!(false);
    assert!(lookup.validate_for(&request).is_err());
}
#[test]
fn lookup_errors_do_not_decide_the_original_write() {
    use luciddesk_api::ErrorOutcome;
    let mut request = Request::new("request.get");
    request.id = Some("submit".into());
    for (code, remedy) in [
        ("ACCESS_DENIED", Recovery::CheckAccess),
        ("APP_NOT_RUNNING", Recovery::StartMatchingApp),
        ("TIMEOUT", Recovery::QueryReceipt),
        ("DATA_DIR_MISMATCH", Recovery::CheckWorkspace),
        ("PROTOCOL_MISMATCH", Recovery::CheckVersions),
        ("RESULT_UNKNOWN", Recovery::InspectState),
    ] {
        let reply = Response::failure(&request.request_id, code, "lookup failed");
        let view = reply.result_for(&request);
        assert_eq!(
            view.status,
            luciddesk_api::ResultStatus::Error(code, ErrorOutcome::Unknown),
            "{code}"
        );
        assert_eq!(view.recovery, Some(remedy));
        assert_eq!(view.receipt_id, "submit");
    }
    // Admission failure on a lookup leaves the original request unresolved.
    // The same code inside the original receipt is a definite rejection.
    for (code, outcome, remedy) in [
        ("ACCESS_DENIED", ErrorOutcome::Failed, Recovery::CheckAccess),
        ("PLAN_EXPIRED", ErrorOutcome::Unknown, Recovery::InspectState),
        ("PERSISTENCE_ERROR", ErrorOutcome::Failed, Recovery::InspectState),
    ] {
        let reply = Response::success(
            &request.request_id,
            json!({}),
            json!({
                "result": Response::failure("submit", code, "original")
            }),
        );
        let view = reply.result_for(&request);
        assert!(view.nested);
        assert_eq!(
            view.status,
            luciddesk_api::ResultStatus::Error(code, outcome)
        );
        assert_eq!(view.recovery, Some(remedy));
    }
}
