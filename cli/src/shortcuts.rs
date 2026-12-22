//! Single operations reuse the server's preview, concurrency and receipt protocol.
#[cfg(test)]
use super::*;
use luciddesk_api::Operation;
use serde_json::{Value, json};
use std::collections::BTreeMap;
pub(super) fn supported(command: &str) -> bool {
    luciddesk_api::OPERATIONS.contains(&command)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Text,
    Boolean,
    Switch,
    Integer,
    Number,
    ItemIds,
}

// Both option consumption and help use this table. Bounds and combinations
// belong to Operation::validate so --input and flag forms have the same rules.
pub(super) const FLAGS: &[(&str, &str, Kind)] = &[
    ("--target", "target_pane_id", Kind::Text),
    ("--descending", "descending", Kind::Boolean),
    ("--sort-column", "sort_column", Kind::Text),
    ("--auto-compact", "auto_compact", Kind::Boolean),
    ("--align-icons-to-grid", "align_icons_to_grid", Kind::Boolean),
    ("--item-id", "item_id", Kind::Text),
    ("--column", "column", Kind::Integer),
    ("--row", "row", Kind::Integer),
    ("--side", "side", Kind::Text),
    ("--align", "align", Kind::Text),
    ("--max-rows", "max_rows", Kind::Integer),
    ("--icon-columns", "icon_columns", Kind::Integer),
    ("--title", "title", Kind::Text),
    ("--path", "path", Kind::Text),
    ("--source", "source", Kind::Text),
    ("--query", "query", Kind::Text),
    ("--into", "into_pane_id", Kind::Text),
    ("--monitor", "monitor_id", Kind::Text),
    ("--x", "x", Kind::Number),
    ("--y", "y", Kind::Number),
    ("--width", "width", Kind::Number),
    ("--height", "height", Kind::Number),
    ("--locked", "locked", Kind::Boolean),
    ("--auto-hide", "auto_hide", Kind::Boolean),
    ("--collapsed", "collapsed", Kind::Boolean),
    ("--always-on-top", "always_on_top", Kind::Boolean),
    ("--list-view", "list_view", Kind::Boolean),
    ("--icon-only", "icon_only", Kind::Boolean),
    ("--icon-size", "icon_size", Kind::Text),
    ("--enabled", "enabled", Kind::Boolean),
    ("--expected-status", "expected_status", Kind::Text),
    ("--ids", "item_ids", Kind::ItemIds),
    ("--id", "pane_id", Kind::Text),
    ("--pane", "pane_id", Kind::Text),
    ("--release-items", "release_items", Kind::Switch),
];

pub(super) fn flag(flag: &str) -> Option<(&'static str, Kind)> {
    FLAGS.iter().find_map(|&(name, field, kind)| (name == flag).then_some((field, kind)))
}

impl Kind {
    pub(super) fn parse(self, flag_name: &str, raw: &str) -> Result<Value, String> {
        Ok(match self {
            Self::Text => json!(raw),
            Self::Switch => json!(true),
            Self::Integer => json!(raw.parse::<u32>()
                .map_err(|_| format!("{flag_name} expects a nonnegative integer"))?),
            Self::Boolean => json!(raw.parse::<bool>()
                .map_err(|_| format!("{flag_name} expects true or false"))?),
            Self::Number => {
                let n = raw.parse::<f64>().map_err(|_| format!("{flag_name} expects a number"))?;
                if !n.is_finite() {
                    return Err("non-finite geometry".into());
                }
                json!(n)
            }
            Self::ItemIds => json!(raw.split(',').collect::<Vec<_>>()),
        })
    }
}
pub(super) fn operation(
    command: &str,
    id: Option<String>,
    pane: Option<String>,
    fields: BTreeMap<String, Value>,
    input: Option<Vec<u8>>,
) -> Result<Operation, String> {
    let mut object = serde_json::Map::new();
    if let Some(input) = input {
        let value: Value = luciddesk_api::parse_json(&input).map_err(|e| e.to_string())?;
        if command == "settings.update" {
            object.insert("values".into(), value);
        } else if command == "item.reorder" && value.is_array() {
            object.insert("item_ids".into(), value);
        } else {
            let Value::Object(input_fields) = value else {
                return Err("shortcut input must be a JSON object".into());
            };
            object = input_fields;
        }
    }
    let mut insert = |key: String, value: Value| -> Result<(), String> {
        if object.insert(key.clone(), value).is_some() {
            return Err(format!("duplicate operation field: {key}"));
        }
        Ok(())
    };
    for (key, value) in fields {
        insert(key, value)?;
    }
    if let Some(id) = id {
        insert("pane_id".into(), json!(id))?;
    }
    if let Some(pane) = pane {
        insert("pane_id".into(), json!(pane))?;
    }
    insert("op".into(), json!(command))?;
    if matches!(command, "pane.create" | "folder.create") && !object.contains_key("ref") {
        object.insert("ref".into(), json!("created"));
    }
    let operation: Operation = serde_json::from_value(Value::Object(object)).map_err(|e| e.to_string())?;
    operation.validate()?;
    Ok(operation)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::executor::run;

    #[test]
    fn sort_poll_timeout_keeps_the_original_preview_continuation() {
        let options = parse_words(&["pane", "sort", "--id", "1", "--sort-column", "size"]);
        let context = json!({"instance_id":"app","state_version":"1","inventory_version":"1","topology_token":"1"});
        let mut pending = None;
        let mut polls = 0;
        let response = run(&options, |request, _| match request.command.as_str() {
            "status" => Response::success(&request.request_id, context.clone(), json!({})),
            "plan.preview" => {
                polls += 1;
                let continuation = json!({"plan": request.plan, "request_id": request.request_id});
                if let Some(original) = &pending {
                    assert_eq!(original, &continuation);
                    Response::failure(&request.request_id, "TIMEOUT", "injected timeout")
                } else {
                    pending = Some(continuation.clone());
                    let mut response = Response::failure(&request.request_id, "SORT_METADATA_PENDING", "pending");
                    response.data = Some(json!({"pending_preview": continuation}));
                    response
                }
            }
            command => panic!("unexpected command {command}"),
        });
        assert_eq!(polls, 2);
        assert_eq!(response.error.unwrap().code, "SORT_METADATA_PENDING");
        let data = response.data.unwrap();
        assert_eq!(data["pending_preview"], pending.unwrap());
        assert_eq!(data["next_step"]["action"], "wait_and_preview");
        assert_eq!(data["next_step"]["stdin_json"], data["pending_preview"]["plan"]);
        assert_eq!(data["next_step"]["args"][5], data["pending_preview"]["request_id"]);
    }

    #[test]
    fn shortcut_timeouts_identify_the_stage_and_retry_the_exact_preview() {
        let options = parse_words(&["pane", "create", "--title", "Work Projects"]);
        for timed_out_command in ["status", "plan.preview", "plan.apply"] {
            let context = json!({"instance_id":"app","state_version":"1","inventory_version":"1","topology_token":"1"});
            let mut failed_request = None;
            let response = run(&options, |request, _| {
                assert!(failed_request.is_none(), "no calls should follow a timeout");
                if request.command == timed_out_command {
                    failed_request = Some(request.clone());
                    Response::failure(&request.request_id, "TIMEOUT", "injected timeout")
                } else {
                    Response::success(&request.request_id, context.clone(), json!({"plan_token":"reviewed"}))
                }
            });
            assert_eq!(response.exit_code(), 8);
            let request = failed_request.unwrap();
            assert_eq!(response.request_id, request.request_id);
            let data = response.data.unwrap();
            let step = &data["next_step"];
            match timed_out_command {
                "status" => {
                    assert_eq!(data["cli"]["phase"], "preflight");
                    assert_eq!(step["action"], "retry_read");
                }
                "plan.preview" => {
                    assert_eq!(data["cli"]["phase"], "preview");
                    assert_eq!(step["action"], "retry_preview");
                    assert_eq!(step["args"][5], request.request_id);
                    assert_eq!(step["stdin_json"], json!(request.plan));
                }
                _ => {
                    assert_eq!(data["cli"]["phase"], "apply");
                    assert_eq!(step["action"], "query_receipt");
                    assert_eq!(step["args"][3], request.request_id);
                }
            }
        }
    }
    #[test]
    fn icon_display_flags_validate_types_and_enum() {
        assert!(matches!(parse_words(&["pane","update","--id","1","--icon-only","true","--icon-size","medium"]).operation(),
            Some(Operation::Update { icon_only: Some(true), icon_size: Some(luciddesk_api::IconSize::Medium), .. })));
        for fields in [json!({"icon_size":"huge"}), json!({"icon_only":"true"}), json!({"icon_size":null})] {
            assert!(operation("pane.update", Some("1".into()), None, BTreeMap::new(), Some(serde_json::to_vec(&fields).unwrap())).is_err());
        }
    }
    #[test]
    fn arrangement_sort_and_position_flags_are_typed() {
        assert!(matches!(parse_words(&["pane","update","--id","1","--auto-compact","false","--align-icons-to-grid","false"]).operation(),
            Some(Operation::Update { auto_compact: Some(false), align_icons_to_grid: Some(false), .. })));
        assert!(matches!(parse_words(&["pane","sort","--id","1","--sort-column","size"]).operation(),
            Some(Operation::Sort { sort_column: luciddesk_api::FolderColumn::Size, descending: false, .. })));
        assert!(matches!(parse_words(&["item","position","--pane","1","--item-id","abc","--column","2","--row","3"]).operation(),
            Some(Operation::Position { column: Some(2), row: Some(3), .. })));
        for words in ["pane sort --id 1 --sort-column unknown", "pane update --id 1 --auto-compact yes", "item position --pane 1 --item-id abc --column -1 --row 0"] {
            assert!(parse(words.split_whitespace().map(OsString::from).collect()).is_err());
        }
    }

    fn parse_words(words: &[&str]) -> Options {
        parse(words.iter().map(OsString::from).collect()).unwrap()
    }
    #[test]
    fn folder_fit_and_refresh_preserve_typed_optional_fields() {
        assert!(matches!(parse_words(&["folder","fit","--id","1","--max-rows","5"]).operation(),Some(Operation::FolderFit{icon_columns:None,max_rows:Some(5),..})));
        assert!(matches!(parse_words(&["folder","refresh","--id","1"]).operation(),Some(Operation::FolderRefresh{..})));
        assert!(parse("folder fit --id 1 --max-rows 0".split_whitespace().map(OsString::from).collect()).is_err());
    }
    #[test]
    fn snap_flags_are_typed_and_do_not_accept_per_operation_gap() {
        let parsed = parse_words(&[
            "pane", "snap", "--id", "1", "--target", "2", "--side", "bottom", "--align", "end",
        ]);
        assert!(matches!(
            parsed.operation(),
            Some(Operation::Snap {
                side: luciddesk_api::SnapSide::Bottom,
                align: luciddesk_api::SnapAlign::End,
                ..
            })
        ));
        for command in [
            "pane snap --id 1 --target 2 --side sideways",
            "pane snap --id 1 --target 2 --side left --gap-px 8",
        ] {
            assert!(parse(command.split_whitespace().map(OsString::from).collect()).is_err());
        }
    }
    #[test]
    fn shortcuts_preserve_typed_values_and_reject_ambiguous_flags() {
        let options = parse_words(&[
            "pane",
            "create",
            "--title",
            "中文 --title content",
            "--dry-run",
        ]);
        assert!(matches!(&options.invocation, Invocation::Shortcut(Shortcut { dry_run: true, .. })));
        assert!(
            matches!(options.operation(),Some(Operation::Create{title,..}) if title=="中文 --title content")
        );
        let options = parse_words(&["pane", "update", "--id", "1", "--locked", "false"]);
        assert!(matches!(
            options.operation(),
            Some(Operation::Update {
                locked: Some(false),
                ..
            })
        ));
        for words in [
            vec!["status", "--title", "bad"],
            vec!["pane", "create", "--id", "1", "--title", "bad"],
            vec!["pane", "update", "--id", "1", "--locked", "yes"],
            vec!["pane", "remove", "--id", "1", "--pane", "2"],
            vec!["status", "--dry-run"],
            vec!["pane", "geometry", "--x", "NaN"],
        ] {
            assert!(
                parse(words.iter().map(OsString::from).collect()).is_err(),
                "{words:?}"
            );
        }
    }
    #[test]
    fn sort_shortcut_has_typed_direction_and_default() {
        let ascending = parse_words(&["pane", "sort", "--id", "1"]);
        assert!(matches!(ascending.operation(), Some(Operation::Sort { descending: false, .. })));
        let descending = parse_words(&["pane", "sort", "--id", "1", "--descending", "true"]);
        assert!(matches!(descending.operation(), Some(Operation::Sort { descending: true, .. })));
        assert!(flag("--descending").unwrap().1.parse("--descending", "yes").is_err());
    }
    #[test]
    fn shortcut_input_rejects_nested_and_escaped_duplicate_keys() {
        for input in [br#"{"values":{"search.enabled":true,"search.enabled":false}}"#.as_slice(), br#"{"title":"a","ti\u0074le":"b"}"#] {
            assert!(operation("pane.create", None, None, BTreeMap::new(), Some(input.to_vec())).is_err());
        }
    }
    #[test]
    fn direct_and_shortcut_recovery_reconstruct_exact_request_with_directory() {
        let directory = std::fs::canonicalize(std::env::current_dir().unwrap()).unwrap();
        for shortcut in [false, true] {
            for timed_out in [false, true] {
                let mut args = if shortcut {
                    vec!["pane", "create", "--title", "test"]
                } else {
                    vec!["plan", "apply", "--token", "token"]
                };
                args.extend(["--request-id", "chosen", "--timeout-ms", "1234", "--data-dir", directory.to_str().unwrap()]);
                let options = parse_words(&args);
                let context = json!({"instance_id":"i","state_version":"1","inventory_version":"1","topology_token":"1"});
                let mut submitted = None;
                let response = run(&options, |request, _| {
                    if request.command == "plan.apply" {
                        submitted = Some(request.clone());
                        if timed_out { return Response::failure(&request.request_id, "TIMEOUT", "injected"); }
                        return Response::success(&request.request_id, context.clone(), json!({"commit_status":"committed"}));
                    }
                    Response::success(&request.request_id, context.clone(), json!({"plan_token":"token"}))
                });
                assert_eq!(response.exit_code(), if timed_out {8} else {0});
                let data = response.data.unwrap();
                if !timed_out { assert_eq!(data["commit_status"], "committed"); }
                let recovery = &data["recovery"];
                let parse_recovery = |field: &str| parse(recovery[field].as_array().unwrap().iter().map(|v| OsString::from(v.as_str().unwrap())).collect()).unwrap();
                let replay = parse_recovery("retry_args");
                assert_eq!(serde_json::to_value(replay.direct()).unwrap(), serde_json::to_value(submitted.unwrap()).unwrap());
                assert_eq!(replay.timeout, options.timeout);
                assert!(replay.json);
                let query = parse_recovery("query_args");
                assert_eq!(query.direct().command, "request.get");
                assert_eq!(query.direct().id.as_deref(), Some("chosen"));
                assert_eq!(query.direct().data_dir, Some(directory.to_string_lossy().into_owned()));
                assert_eq!(recovery["request_id"], "chosen");
            }
        }
    }
    #[test]
    fn shortcut_preview_and_apply_use_same_context_and_preserve_recovery_after_timeout() {
        for dry_run in [false, true] {
            let mut args = vec!["pane", "remove", "--id", "1", "--request-id", "fixed-id"];
            if dry_run { args.push("--dry-run"); }
            let options = parse_words(&args);
            let context = json!({"instance_id":"instance","state_version":"1","inventory_version":"2","topology_token":"3"});
            let mut commands = Vec::new();
            let response = run(&options, |request, _| {
                commands.push(request.command.clone());
                match request.command.as_str() {
                    "status" => {
                        Response::success(&request.request_id, context.clone(), json!({}))
                    }
                    "plan.preview" => {
                        assert_eq!(json!(request.plan.as_ref().unwrap().base), context);
                        Response::success(
                            &request.request_id,
                            context.clone(),
                            json!({"plan_token":"token"}),
                        )
                    }
                    "plan.apply" => {
                        assert_eq!(request.token.as_deref(), Some("token"));
                        assert_eq!(request.request_id, "fixed-id");
                        Response::failure(&request.request_id, "TIMEOUT", "injected timeout")
                    }
                    _ => panic!("unexpected command"),
                }
            });
            if dry_run {
                assert_eq!(commands, vec!["status", "plan.preview"]);
                assert!(response.ok);
                assert_eq!(response.data.as_ref().unwrap()["next_step"]["action"], "review_then_apply");
                assert_ne!(response.request_id, "fixed-id");
                assert_eq!(response.data.unwrap()["next_step"]["args"][5], "fixed-id");
            } else {
                assert_eq!(
                    commands,
                    vec!["status", "plan.preview", "plan.apply"]
                );
                assert_eq!(response.exit_code(), 8);
                assert_eq!(response.data.as_ref().unwrap()["next_step"]["action"], "query_receipt");
                assert_eq!(response.data.unwrap()["recovery"]["plan_token"], "token");
            }
        }
    }
}

#[cfg(test)]
mod backup_tests {
    use super::*;
    #[test]
    fn backup_shortcuts_parse_source_and_reject_overwrite_or_missing_path() {
        assert!(matches!(operation("backup.create",None,None,BTreeMap::new(),None).unwrap(),Operation::BackupCreate {}));
        let fields = BTreeMap::from([
            ("path".into(), json!("C:/Backups/out.db")),
            ("source".into(), json!("C:/Backups/in.db")),
        ]);
        assert!(matches!(operation("backup.export",None,None,fields,None).unwrap(),Operation::BackupExport{source:Some(_),..}));
        assert!(operation("backup.restore",None,None,BTreeMap::new(),None).is_err());
        assert!(flag("--overwrite").is_none());
    }
}
