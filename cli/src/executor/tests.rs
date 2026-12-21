use super::*;
use crate::{call, parse};
use luciddesk_api::{Command, Operation, PlanCommand, transport};
use serde_json::json;
use std::ffi::OsString;

fn parse_step(response: &Response) -> Options {
    let step = &response.data.as_ref().unwrap()["next_step"];
    assert_eq!(step["automatic_retry"], false);
    parse(
        step["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|arg| OsString::from(arg.as_str().unwrap()))
            .collect(),
    )
    .unwrap()
}

#[test]
fn dry_run_continuation_applies_once_then_queries_the_original_receipt_over_ipc() {
    let name = format!(
        "{}-contract-{}",
        transport::endpoint().unwrap(),
        luciddesk_api::request_id()
    );
    let (sent, observed) = std::sync::mpsc::channel();
    let _server = transport::Server::start_at(&name, move |request| {
        sent.send((request.command.clone(), request.request_id.clone())).unwrap();
        let context = json!({"instance_id":"app","state_version":"1","inventory_version":"1","topology_token":"t"});
        let data = match Command::try_from(&request).unwrap() {
            Command::Status => json!({}),
            Command::Plan(PlanCommand::Preview(plan)) => {
                assert_eq!(json!(plan.base), context);
                assert!(matches!(plan.operations.as_slice(), [Operation::Update {
                    pane_id, locked: Some(false), ..
                }] if pane_id == "1"));
                json!({"plan_token":"reviewed","changed":true,"extension":42})
            }
            Command::Plan(PlanCommand::Apply("reviewed")) => {
                assert_eq!(request.request_id, "任务-1");
                json!({"commit_status":"committed","presentation_status":"pending"})
            }
            Command::Plan(PlanCommand::Receipt("任务-1")) => json!({
                "result":Response::success("任务-1",context.clone(),
                    json!({"commit_status":"committed","presentation_status":"applied","scope":"workspace"}))
            }),
            _ => panic!("unexpected request {request:?}"),
        };
        Response::success(&request.request_id, context, data)
    }).unwrap();
    let options = parse(
        "pane update --id 1 --locked false --dry-run --request-id 任务-1 --json"
            .split_whitespace()
            .map(OsString::from)
            .collect(),
    )
    .unwrap();
    let mut client = Some(transport::Client::at(&name));
    let mut invoke = |request: &Request, timeout| call(&mut client, request, timeout);
    let preview = run(&options, &mut invoke);
    assert_eq!(preview.data.as_ref().unwrap()["extension"], 42);
    let applied = run(&parse_step(&preview), &mut invoke);
    assert_eq!(applied.data.as_ref().unwrap()["cli"]["outcome"], "pending");
    let receipt = run(&parse_step(&applied), &mut invoke);
    assert_eq!(receipt.data.as_ref().unwrap()["cli"]["outcome"], "applied");
    let calls: Vec<_> = observed.try_iter().collect();
    assert_eq!(
        calls
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["status", "plan.preview", "plan.apply", "request.get"]
    );
    assert_ne!(calls[0].1, calls[1].1);
    assert_ne!(calls[1].1, "任务-1");
    assert_ne!(calls[3].1, "任务-1");
}

#[test]
fn malformed_preview_cannot_trigger_a_write_or_offer_an_invalid_token() {
    for token in [json!(null), json!(""), json!("x".repeat(129)), json!(1)] {
        let options = parse(
            "pane remove --id 1"
                .split_whitespace()
                .map(OsString::from)
                .collect(),
        )
        .unwrap();
        let result = run(&options, |request, _| {
            assert_ne!(request.command, "plan.apply");
            Response::success(
                &request.request_id,
                json!({"instance_id":"app","state_version":"1","inventory_version":"1","topology_token":"t"}),
                json!({"plan_token":token}),
            )
        });
        assert_eq!(result.exit_code(), 10);
        assert_eq!(
            result.data.unwrap()["next_step"]["action"],
            "check_cli_and_app_versions"
        );
    }
}

#[test]
fn disabled_control_does_not_recommend_an_inaccessible_verification_query() {
    let options = parse(
        "plan apply --token settings"
            .split_whitespace()
            .map(OsString::from)
            .collect(),
    )
    .unwrap();
    for enabled in [false, true] {
        let result = run(&options, |r, _| {
            let mut data = json!({"scope":"settings","commit_status":"committed","presentation_status":"applied"});
            if !enabled {
                data["cli_enabled"] = json!(false);
            }
            Response::success(&r.request_id, json!({}), data)
        });
        let step = &result.data.unwrap()["next_step"];
        assert_eq!(step["action"], "verify_state");
        assert_eq!(step["args"].is_array(), enabled);
        if !enabled {
            assert!(step["note"].as_str().unwrap().contains("Automation"));
        }
    }
}

#[test]
fn invalid_shortcuts_fail_before_ipc() {
    for command in [
        "pane update --id 1",
        "folder update --id 1",
        "pane update --id 1 --auto-compact true --align-icons-to-grid false",
        "item assign --ids i",
        "item release --ids i,i",
        "item position --item-id i --pane 1 --x 12",
        "item position --item-id i --pane 1 --x 12 --y 2 --row 0 --column 1",
        "pane fit --id 1 --icon-columns 65",
        "startup set --enabled true --expected-status unknown",
        "pane geometry --id 1 --monitor m --x 0 --y 0 --width 0 --height 10",
        "status --apply-request-id unexpected",
        "plan preview --request-id same --apply-request-id same --input -",
    ] {
        assert!(
            parse(command.split_whitespace().map(OsString::from).collect()).is_err(),
            "{command}"
        );
    }
    assert!(
        parse(
            [
                "pane",
                "remove",
                "--id",
                "1",
                "--request-id",
                &"测".repeat(129),
                "--dry-run"
            ]
            .into_iter()
            .map(OsString::from)
            .collect()
        )
        .is_err()
    );
}

#[test]
fn slow_pending_preview_does_not_dispatch_after_deadline() {
    let request = Request::new("plan.preview");
    let mut calls = 0;
    let response = preview_call(&request, Duration::from_millis(60), &mut |request, _| {
        calls += 1;
        std::thread::sleep(Duration::from_millis(70));
        let mut pending =
            Response::failure(&request.request_id, "SORT_METADATA_PENDING", "pending");
        pending.data = Some(json!({"pending_preview":{"plan":{"retained":true}}}));
        pending
    });
    assert_eq!(calls, 1);
    assert_eq!(response.error.unwrap().code, "SORT_METADATA_PENDING");
    assert_eq!(
        response.data.unwrap()["pending_preview"]["plan"]["retained"],
        true
    );
}

#[test]
fn pending_metadata_retries_only_the_same_pure_preview() {
    let req = Request::new("plan.preview");
    let mut calls = 0;
    let result = preview_call(&req, Duration::from_secs(1), &mut |request, _| {
        assert_eq!(request.request_id, req.request_id);
        assert_eq!(request.command, "plan.preview");
        calls += 1;
        if calls == 1 {
            Response::failure(&request.request_id, "SORT_METADATA_PENDING", "pending")
        } else {
            Response::success(
                &request.request_id,
                json!({}),
                json!({"plan_token":"ready"}),
            )
        }
    });
    assert!(result.ok);
    assert_eq!(calls, 2);
    let mut calls = 0;
    let result = preview_call(&req, Duration::ZERO, &mut |request, _| {
        calls += 1;
        Response::failure(&request.request_id, "SORT_METADATA_PENDING", "pending")
    });
    assert!(!result.ok);
    assert_eq!(calls, 1);
}
#[test]
fn continued_shortcut_preserves_both_ids_across_pending_and_timeout() {
    let mut options = parse(
        "pane sort --id 1 --sort-column size --dry-run --timeout-ms 1 --request-id job-42"
            .split_whitespace()
            .map(OsString::from)
            .collect(),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("plan.json");
    let mut preview_id = None;
    for failure in [Some("SORT_METADATA_PENDING"), Some("TIMEOUT"), None] {
        let response = run(&options, |request, _| {
            let context = json!({"instance_id":"app","state_version":"1","inventory_version":"1","topology_token":"t"});
            if request.command == "status" {
                return Response::success(&request.request_id, context, json!({}));
            }
            assert_eq!(request.command, "plan.preview");
            let id = &request.request_id;
            assert_ne!(id, "job-42");
            assert_eq!(preview_id.get_or_insert_with(|| id.clone()), id);
            if let Some(code) = failure {
                let mut response = Response::failure(id, code, "delayed");
                if code == "SORT_METADATA_PENDING" {
                    response.data = Some(json!({"pending_preview":{"plan":request.plan}}));
                }
                return response;
            }
            Response::success(id, context, json!({"plan_token":"reviewed"}))
        });
        if failure.is_none() {
            let apply = parse_step(&response);
            assert_eq!(apply.direct().request_id, "job-42");
            assert_eq!(apply.direct().token.as_deref(), Some("reviewed"));
            return;
        }
        let step = &response.data.unwrap()["next_step"];
        std::fs::write(&input, step["stdin_json"].to_string()).unwrap();
        options = parse(
            step["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| match v.as_str().unwrap() {
                    "-" => input.clone().into_os_string(),
                    word => word.into(),
                })
                .collect(),
        )
        .unwrap();
    }
}

#[test]
fn expired_apply_requires_inspection_while_conflicts_allow_replanning() {
    let options = parse(
        "plan apply --token old --request-id original"
            .split_whitespace()
            .map(OsString::from)
            .collect(),
    )
    .unwrap();
    for (code, outcome, action) in [
        ("PLAN_EXPIRED", "unknown", "inspect_state"),
        ("CONFLICT", "failed", "refresh_and_preview"),
    ] {
        let response = run(&options, |r, _| {
            Response::failure(&r.request_id, code, "failure")
        });
        let data = response.data.unwrap();
        assert_eq!(data["cli"]["outcome"], outcome);
        assert_eq!(data["next_step"]["action"], action);
        assert_eq!(data["next_step"]["automatic_retry"], false);
        assert_eq!(data["recovery"]["request_id"], "original");
        assert_eq!(
            data["recovery"]["retry_args"],
            json!([
                "plan",
                "apply",
                "--token",
                "old",
                "--request-id",
                "original",
                "--protocol-version",
                "1",
                "--timeout-ms",
                "10000",
                "--json"
            ])
        );
    }
}
#[test]
fn idle_gate_keeps_intent_but_requires_a_new_preview() {
    let opts = parse(
        "backup create --dry-run --request-id job-42"
            .split_whitespace()
            .map(OsString::from)
            .collect(),
    )
    .unwrap();
    let busy = run(&opts, |request, _| {
        if request.command == "status" {
            return Response::success(
                &request.request_id,
                json!({
                    "instance_id":"app","state_version":"1","inventory_version":"1","topology_token":"t"
                }),
                json!({}),
            );
        }
        assert_eq!(request.command, "plan.preview");
        let mut response = Response::failure(&request.request_id, "BUSY", "busy");
        response.data = Some(json!({"operation_submitted":false,
            "busy":{"phase":"preview","reason":"backup_task_running"}}));
        response
    });
    assert_eq!(parse_step(&busy).direct().command, "backup.list");
    let step = &busy.data.unwrap()["next_step"];
    assert_eq!(step["apply_request_id"], "job-42");
    assert_eq!(step["operations"], json!([{"op":"backup.create"}]));
    assert!(step.get("stdin_json").is_none());
    let dir = tempfile::tempdir().unwrap();
    let plan = dir.path().join("fresh.json");
    std::fs::write(
        &plan,
        json!({"protocol_version":1,"base":{
        "instance_id":"app","state_version":"2","inventory_version":"1","topology_token":"t"
    },"operations":step["operations"]})
        .to_string(),
    )
    .unwrap();
    let retry = parse(vec![
        "plan".into(),
        "preview".into(),
        "--input".into(),
        plan.into_os_string(),
        "--apply-request-id".into(),
        step["apply_request_id"].as_str().unwrap().into(),
    ])
    .unwrap();
    let ready = run(&retry, |req, _| {
        assert_eq!(req.plan.as_ref().unwrap().base.state_version, "2");
        Response::success(&req.request_id, json!({}), json!({"plan_token":"fresh"}))
    });
    assert_eq!(parse_step(&ready).direct().request_id, "job-42");
}

#[test]
fn control_switch_follows_commit_evidence_and_legacy_responses() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, br#"{"cli.enabled":false}"#).unwrap();
    let opts = parse(vec![
        "settings".into(),
        "update".into(),
        "--input".into(),
        path.into_os_string(),
    ])
    .unwrap();
    for (error, enabled, expect_query) in [
        (true, None, true),
        (false, None, false),
        (false, Some(true), true),
        (false, Some(false), false),
    ] {
        let response = run(&opts, |req, _| {
            let ctx = json!({"instance_id":"i","state_version":"1","inventory_version":"1","topology_token":"t"});
            if req.command != "plan.apply" {
                return Response::success(&req.request_id, ctx, json!({"plan_token":"preview"}));
            }
            if error {
                return Response::failure(&req.request_id, "PERSISTENCE_ERROR", "not saved");
            }
            let mut data = json!({"scope":"settings","commit_status":"committed","presentation_status":"applied"});
            if let Some(flag) = enabled {
                data["cli_enabled"] = json!(flag);
            }
            Response::success(&req.request_id, ctx, data)
        });
        let step = &response.data.unwrap()["next_step"];
        assert_eq!(step["args"].is_array(), expect_query);
        if expect_query {
            assert_eq!(step["args"][0], "settings");
        }
    }
}

#[test]
fn restore_that_can_disable_control_keeps_lookup_denial_uncertain() {
    let options = parse(
        "plan apply --token restore --request-id original"
            .split_whitespace()
            .map(OsString::from)
            .collect(),
    )
    .unwrap();
    let pending = run(&options, |req, _| {
        Response::success(
            &req.request_id,
            json!({}),
            json!({
                "scope":"backup","commit_status":"pending","operation_status":"pending",
                "presentation_status":"pending","restored_cli_enabled":false
            }),
        )
    });
    assert!(pending.data.as_ref().unwrap()["next_step"]["note"].is_string());
    let lookup = parse_step(&pending);
    assert_eq!(lookup.direct().id.as_deref(), Some("original"));
    let denied = run(&lookup, |req, _| {
        Response::failure(&req.request_id, "ACCESS_DENIED", "disabled")
    });
    assert_eq!(denied.exit_code(), 9);
    let data = denied.data.unwrap();
    assert_eq!(data["cli"]["outcome"], "unknown");
    assert_eq!(data["cli"]["issue"]["code"], "ACCESS_DENIED");
    assert_eq!(data["next_step"]["action"], "check_access_and_cli_setting");
    assert!(data["next_step"].get("args").is_none());
}

#[test]
fn invalid_folder_columns_fail_before_preflight() {
    for input in [
        json!({"visible_columns":["size"]}),
        json!({"column_widths":[0.3,0.3,0.3,0.3]}),
    ] {
        let result = crate::shortcuts::operation(
            "folder.update",
            Some("1".into()),
            None,
            Default::default(),
            Some(input.to_string().into_bytes()),
        );
        assert!(result.is_err(), "{input}");
    }
}

#[test]
fn rejected_apply_replay_keeps_the_original_outcome_unknown() {
    let options = parse(
        "plan apply --token original --request-id reserved"
            .split_whitespace()
            .map(OsString::from)
            .collect(),
    )
    .unwrap();
    for (code, action) in [
        ("APP_NOT_RUNNING", "start_matching_app"),
        ("ACCESS_DENIED", "check_access_and_cli_setting"),
        ("PROTOCOL_MISMATCH", "check_cli_and_app_versions"),
        ("DATA_DIR_MISMATCH", "check_workspace"),
    ] {
        let response = run(&options, |req, _| {
            Response::failure(&req.request_id, code, "replay blocked")
        });
        let data = response.data.unwrap();
        assert_eq!(data["cli"]["outcome"], "unknown");
        assert_eq!(data["cli"]["issue"]["code"], code);
        assert_eq!(data["next_step"]["action"], action);
        assert_eq!(data["recovery"]["request_id"], "reserved");
        assert_eq!(data["recovery"]["plan_token"], "original");
    }
}
