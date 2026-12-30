use super::*;
use crate::{Invocation, call, executor, parse, skill};
use luciddesk_api::{Request, Response};
use std::collections::BTreeMap;
fn args(s: &str) -> Vec<OsString> {
    s.split_whitespace().map(Into::into).collect()
}
fn offline(command: &str) -> Option<Result<String, String>> {
    let raw = args(command);
    let parsed = match Args::parse(&raw) {
        Ok(parsed) => parsed,
        Err(error) => return Some(Err(error)),
    };
    crate::offline(&parsed)
}
#[test]
fn offline_commands_accept_global_json_without_ignoring_other_options() {
    let schema = offline("schema --json").unwrap();
    assert_eq!(offline("--json schema").unwrap(), schema);
    let skill = offline("skill show --json").unwrap();
    for command in ["--json skill show", "skill --json show"] {
        assert_eq!(offline(command).unwrap(), skill);
    }
    let response: Response = serde_json::from_str(&skill.unwrap()).unwrap();
    assert!(response.ok);
    assert_eq!(
        response.data.unwrap()["content"],
        offline("skill show").unwrap().unwrap()
    );
    for command in [
        "schema --json --json",
        "skill --json show --json",
        "schema --id 1",
        "skill show --timeout-ms 5",
    ] {
        assert!(offline(command).unwrap().is_err());
        assert!(parse(args(command)).is_err());
    }
}

#[test]
fn offline_skill_reads_return_only_the_selected_bundled_file() {
    let bundle = skill::bundle();
    for (path, expected) in skill::FILES {
        let command = format!("skill show --file {path}");
        let text = offline(&command).unwrap().unwrap();
        assert_eq!(text, *expected);
        let json = offline(&format!("--json {command}")).unwrap().unwrap();
        let data = serde_json::from_str::<Response>(&json)
            .unwrap()
            .data
            .unwrap();
        assert_eq!(data["path"], *path);
        assert_eq!(data["content"], bundle["files"][path]);
        assert!(data.get("files").is_none());
    }
    for command in [
        "skill show --file --json",
        "skill show --file ../Cargo.toml",
    ] {
        assert!(offline(command).unwrap().is_err());
    }
}
#[test]
fn missing_values_cannot_consume_safety_or_output_options() {
    for command in [
        "pane create --title --dry-run --json",
        "pane create --title test --request-id --dry-run",
        "pane update --id --dry-run --title test",
        "search query --id 1 --query --json",
        "plan apply --token --request-id fixed",
        "pane fit --id 1 --icon-columns --dry-run",
    ] {
        assert!(parse(args(command)).is_err(), "{command}");
    }
}
#[test]
fn value_guard_preserves_negative_numbers_stdin_and_json_literals() {
    // The lexical parser accepts a sign. Geometry validation separately
    // rejects negative positions relative to the selected work area.
    let x = option_value(&mut args("-10").iter(), "--x")
        .unwrap()
        .to_owned();
    assert_eq!(
        shortcuts::Kind::Number.parse("--x", &x).unwrap().as_f64(),
        Some(-10.0)
    );
    assert!(
        parse(args(
            "pane geometry --id 1 --monitor m --x -10 --y 0 --width 300 --height 200 --dry-run"
        ))
        .err()
        .unwrap()
        .contains("geometry")
    );
    assert_eq!(option_value(&mut args("-").iter(), "--input").unwrap(), "-");
    let operation = shortcuts::operation(
        "pane.create",
        None,
        None,
        BTreeMap::new(),
        Some(br#"{"title":"--dry-run"}"#.to_vec()),
    )
    .unwrap();
    assert!(
        matches!(operation, luciddesk_api::Operation::Create {title,..} if title == "--dry-run")
    );
}
#[test]
fn options_validate_commands_and_filters() {
    assert!(parse(args("--json pane get --id 9007199254740993")).is_ok());
    assert!(parse(args("plan apply --token token --request-id retry-1 --json")).is_ok());
    assert!(parse(args("request get --id retry-1 --json")).is_ok());
    assert!(parse(args("settings get --json")).is_ok());
    assert!(parse(args("font list --json")).is_ok());
    assert!(parse(args("folder get --id 1 --json")).is_ok());
    assert!(parse(args("search get --id 1 --json")).is_ok());
    for limit in [0, 25, 500] {
        let options = parse(args(&format!("search get --id 1 --limit {limit}"))).unwrap();
        assert_eq!(
            options.direct().search_page.as_ref().unwrap().limit,
            Some(limit)
        );
    }
    for s in [
        "pane get",
        "status --id 1",
        "item list --pane 1 --unassigned",
        "pane remove",
        "plan preview",
        "plan apply",
        "status --token token",
        "request get",
        "status --timeout-ms 0",
        "status --json --json",
    ] {
        assert!(parse(args(s)).is_err(), "{s}");
    }
}

#[test]
fn positional_read_ids_use_identical_validation_without_extending_writes() {
    for (command, id, flags) in [
        ("pane get", "9007199254740993", ""),
        ("search get", "1", "--limit 0"),
        ("folder get", "2", "--limit 12 --cursor c:1:2"),
        ("request get", "001.part.2", ""),
    ] {
        let short = parse(args(&format!("--agent {command} {id} {flags}"))).unwrap();
        let long = parse(args(&format!("{command} --id {id} {flags} --agent"))).unwrap();
        let mut a = serde_json::to_value(short.direct()).unwrap();
        let b = serde_json::to_value(long.direct()).unwrap();
        a["request_id"] = b["request_id"].clone();
        assert_eq!(a, b);
    }
    for invalid in [
        "pane get 01",
        "pane get 1 2",
        "pane get 1 --id 2",
        "folder get 0",
        "search get 3 --limit 501",
        "settings get 3",
        "pane remove 1",
        "pane update 2 --title work",
        "plan apply token",
    ] {
        assert!(parse(args(invalid)).is_err(), "{invalid}");
    }
}

#[test]
fn noncanonical_pane_ids_are_rejected_for_reads_and_writes_only() {
    for id in ["01", "+1", "0", "9223372036854775808"] {
        for cmd in [
            "pane get --id",
            "item list --pane",
            "pane remove --id",
            "tab merge --id 1 --into",
            "pane snap --id 1 --side top --target",
        ] {
            assert!(parse(args(&format!("{cmd} {id}"))).is_err(), "{cmd} {id}");
        }
        assert!(parse(args(&format!("request get --id {id}"))).is_ok());
    }
    assert!(parse(args("pane get --id 9223372036854775807")).is_ok());
}

#[test]
fn encoded_request_limit_is_checked_before_connecting_and_is_not_retryable() {
    let mut plan = serde_json::json!({
        "protocol_version":1,
        "base":{"instance_id":"a","state_version":"1","inventory_version":"1","topology_token":"1"},
        "operations":[{"op":"settings.update","values":{"desktop.classification":""}}]
    });
    let room = luciddesk_api::MAX_FRAME - serde_json::to_vec(&plan).unwrap().len();
    plan["operations"][0]["values"]["desktop.classification"] = "x".repeat(room).into();
    let bytes = serde_json::to_vec(&plan).unwrap();
    assert_eq!(bytes.len(), luciddesk_api::MAX_FRAME);
    let mut options = parse(args("status")).unwrap();
    let mut preview = Request::new("plan.preview");
    preview.plan = Some(luciddesk_api::decode_json(&bytes).unwrap());
    options.invocation = Invocation::Preview(preview, None);
    let mut client = Some(luciddesk_api::transport::Client::at("unused"));
    let result = executor::run(&options, |request, timeout| {
        call(&mut client, request, timeout)
    });
    assert_eq!(result.exit_code(), 2);
    let data = result.data.unwrap();
    assert_eq!(data["dispatch_started"], false);
    assert_eq!(data["next_step"]["action"], "read_help");
    assert!(data["next_step"].get("stdin_json").is_none());
}

#[test]
fn geometry_shortcut_rejects_overflow_before_connecting() {
    let cases = [
        "pane geometry --id 1 --monitor monitor --x 1e40 --y 0 --width 320 --height 240",
        "item position --id 1 --item-id item --x 1 --y -1e40",
    ];
    for command in cases {
        let error = parse(args(command)).err().unwrap();
        assert!(error.contains("outside the finite f32 range"), "{error}");
    }
    let input = br#"{"pane_id":"1","monitor_id":"monitor","x":0,"y":0,"width":1e40,"height":240}"#;
    let error = shortcuts::operation(
        "pane.geometry",
        None,
        None,
        BTreeMap::new(),
        Some(input.to_vec()),
    )
    .expect_err("shortcut JSON must also reject overflow");
    assert!(error.contains("outside the finite f32 range"), "{error}");
}

#[test]
fn folder_paging_flags_only_extend_the_requested_read() {
    let original = parse(args("folder get --id 1 --json")).unwrap();
    assert!(
        serde_json::to_value(original.direct())
            .unwrap()
            .get("folder_page")
            .is_none()
    );
    let first = parse(args("folder get --limit 25 --id 1 --json")).unwrap();
    let first = first.direct().folder_page.as_ref().unwrap();
    assert_eq!(first.limit, Some(25));
    assert!(first.cursor.is_none());
    let next = parse(args("folder get --id 1 --cursor app:1:2:25:25 --json")).unwrap();
    assert_eq!(
        next.direct()
            .folder_page
            .as_ref()
            .unwrap()
            .cursor
            .as_deref(),
        Some("app:1:2:25:25")
    );
    assert!(
        parse(args("organize preview --json"))
            .unwrap()
            .operation()
            .is_none()
    );
    for command in [
        "folder get --id 1 --limit 0",
        "folder get --id 1 --limit 501",
        "folder get --id 1 --cursor --json",
        "search get --id 1 --limit 501",
        "search get --id 1 --limit 0 --cursor next",
        "organize preview --cursor token",
        "organize preview --dry-run",
    ] {
        assert!(parse(args(command)).is_err(), "{command}");
    }
}
