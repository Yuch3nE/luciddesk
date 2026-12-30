use super::*;
use crate::{Format, parse};
use serde_json::json;
use std::ffi::OsString;

fn sample() -> Response {
    Response::success(
        "read",
        json!({"instance_id":"app"}),
        json!({
            "cli":{"phase":"read","outcome":"read"},
            "items":[{"id":"i1","display_name":"tool\n\u{1b}[31m", "path":"full path",
                "placement":{"kind":"pane","pane_id":"9007199254740993","column":3,"row":1}},
                {"id":"i2","display_name":"文档","path":null,"placement":{"kind":"desktop"}}],
            "panes":[{"id":"9007199254740993","title":"一\t二","kind":"desktop","locked":true,
                "effective_collapsed":null,"geometry":{"width":900}}],
            "tabs":[], "inventory_source":"current_app_snapshot"
        }),
    )
}

#[test]
fn summaries_keep_ids_context_and_reproducible_full_reads() {
    for (cmd, flags) in [
        ("workspace.get", ""),
        ("pane.list", ""),
        ("item.list", "--unassigned"),
        ("item.list", "--pane 9007199254740993"),
        ("capabilities", ""),
    ] {
        let args = format!(
            "{} {flags} --agent --protocol-version 1 --timeout-ms 834 --data-dir .",
            cmd.replace('.', " ")
        );
        let options = parse(args.split_whitespace().map(OsString::from)).unwrap();
        let request = options.direct();
        let mut response = sample();
        let context = response.context.clone();
        compact(request, options.timeout, &mut response);
        assert_eq!(response.context, context);
        let data = response.data.unwrap();
        assert_eq!(data["cli"]["view"], "summary");
        let again = parse(
            data["cli"]["full_args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| OsString::from(v.as_str().unwrap())),
        )
        .unwrap();
        assert_eq!(again.format, Format::Json);
        assert_eq!(again.timeout, options.timeout);
        let original = serde_json::to_value(request).unwrap();
        let mut replay = serde_json::to_value(again.direct()).unwrap();
        replay["request_id"] = original["request_id"].clone();
        assert_eq!(original, replay);
        if cmd == "workspace.get" {
            assert_eq!(data["panes"][0]["id"], "9007199254740993");
            assert!(data["panes"][0].get("geometry").is_none());
            assert_eq!(
                data["items"][0]["placement"],
                json!({"kind":"pane","pane_id":"9007199254740993"})
            );
            assert!(data["items"][0].get("path").is_none());
            assert_eq!(data["items"][1]["id"], "i2");
            assert_eq!(data["tabs"], json!([]));
        }
    }
}

#[test]
fn pending_errors_and_receipts_keep_all_fields_and_next_steps() {
    for outcome in [
        "pending",
        "failed",
        "unknown",
        "partial",
        "preview_ready",
        "unchanged",
        "applied",
    ] {
        let mut response = sample();
        let data = response.data.as_mut().unwrap();
        data["cli"]["outcome"] = json!(outcome);
        data["next_step"] = json!({"action":"inspect_state","automatic_retry":false});
        let original = data.clone();
        compact(
            &Request::new("workspace.get"),
            Duration::from_secs(1),
            &mut response,
        );
        assert_eq!(response.data.as_ref(), Some(&original));
        assert!(text("workspace.get", &response).is_none());
    }
}

#[test]
fn lists_escape_untrusted_labels_and_handle_empty_results() {
    let mut response = sample();
    let view = text("workspace.get", &response).unwrap();
    assert!(view.contains("9007199254740993"));
    assert!(view.contains(r"一\t二"));
    assert!(view.contains(r"tool\n"));
    assert!(view.contains("文档"));
    assert!(!view.contains('\u{1b}'));
    let data = response.data.as_mut().unwrap();
    assert_eq!(data["panes"][0]["title"], "一\t二");
    data["items"] = json!([]);
    assert_eq!(text("item.list", &response).unwrap(), "Items (0)");
}

#[test]
fn terminal_preview_includes_every_section_or_falls_back_to_complete_data() {
    let mut response = Response::success(
        "preview",
        Value::Null,
        json!({
            "plan_token":"token", "expires_in_ms":120_000, "cli":{"outcome":"preview_ready"},
            "diff":{"before":{"title":"old","same":"unchanged"}, "after":{"title":"new","same":"unchanged","extra":null},
                "runtime_action":{"op":"search.refresh"}},
            "next_step":{"action":"review_then_apply","args":["plan","apply","--token","token","--json"]}
        }),
    );
    crate::preview_summary::attach(&mut response);
    let view = text("plan.preview", &response).unwrap();
    assert!(view.contains(r#"/title  "old" -> "new""#));
    assert!(view.contains("/extra  (absent) -> null"));
    assert!(!view.contains("unchanged"));
    assert!(view.contains("search.refresh"));
    assert!(view.contains("120000"));
    let data = response.data.as_mut().unwrap();
    assert!(view.contains(&data["next_step"]["args"].to_string()));
    data["diff_summary"]["truncated"] = true.into();
    assert!(text("plan.preview", &response).is_none());
}

#[test]
fn terminal_pages_keep_continuations_and_non_unicode_search_paths() {
    let response = Response::success(
        "read",
        Value::Null,
        json!({
            "cli":{"outcome":"read"}, "page":{"next_cursor":"next-123"},
            "next_step":{"action":"continue_search_listing","args":["search","get","--cursor","next-123"]},
            "entries":[{"is_folder":false,"path":null,"path_utf16":[65,55296]}],
            "items":[{"display_name":"a\nb","size":42,"is_folder":false}]
        }),
    );
    let search = text("search.get", &response).unwrap();
    assert!(search.contains("UTF-16 [65,55296]"));
    assert!(search.contains("continue_search_listing"));
    assert!(search.contains("next-123"));
    assert!(text("folder.get", &response).unwrap().contains(r"a\nb"));
}
