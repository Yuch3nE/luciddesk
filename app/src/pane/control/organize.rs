use super::*;
use hybrid::{PreviewEntry, SkipReason};
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) fn preview(state: &PaneApp) -> Result<Value, String> {
    Ok(summary(hybrid::preview_organize(state)?.entries))
}

fn summary(entries: Vec<PreviewEntry>) -> Value {
    let mut groups = BTreeMap::new();
    let mut skipped = Vec::new();
    let mut move_count = 0;
    for entry in entries {
        match entry {
            PreviewEntry::Move(entry) => {
                let (_, items) = groups
                    .entry(entry.target.get())
                    .or_insert_with(|| (entry.target_name, Vec::new()));
                items.push(json!({
                    "display_name": entry.item_name,
                    "path": entry.identity.file_system_path(),
                    "rule_number": entry.rule,
                }));
                move_count += 1;
            }
            PreviewEntry::Skip { identity, item_name, reason } => {
                let reason = match reason {
                    SkipReason::DownloadOrLock => "download_or_lock",
                    SkipReason::TemporaryFile => "temporary_file",
                    SkipReason::UnknownTime => "unknown_time",
                    SkipReason::VirtualIcon => "virtual_icon",
                    SkipReason::MissingTarget => "missing_target",
                    SkipReason::NoMatch => "no_match",
                };
                skipped.push(json!({
                    "display_name": item_name,
                    "path": identity.file_system_path(),
                    "reason": reason,
                }));
            }
        }
    }
    let groups: Vec<_> = groups.into_iter().map(|(target, (title, items))| json!({
        "target_panel_id": target.to_string(),
        "target_panel_title": title,
        "items": items,
    })).collect();
    json!({
        "inventory_source": "current_app_snapshot",
        "move_count": move_count,
        "skipped_count": skipped.len(),
        "groups": groups,
        "skipped": skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_groups_by_target_and_reports_stable_skip_reasons() {
        let move_to = |panel, rule, name: &str| PreviewEntry::Move(hybrid::OrganizeMove {
            identity: ShellIdentity::FileSystem {
                path: Path::new(r"C:\Desktop").join(name),
                volume_id: None,
                file_id: None,
            },
            item_name: name.into(),
            target: PanelId::new(panel),
            target_name: format!("Pane {panel}"),
            rule,
        });
        let result = summary(vec![
            move_to(2, 1, "readme.txt"),
            move_to(1, 3, "one.pdf"),
            move_to(2, 4, "report.txt"),
            PreviewEntry::Skip {
                identity: ShellIdentity::Namespace { parsing_name: "virtual".into() },
                item_name: "Virtual".into(),
                reason: SkipReason::VirtualIcon,
            },
        ]);
        assert_eq!(result["move_count"], 3);
        assert_eq!(result["skipped_count"], 1);
        assert_eq!(result["groups"][0]["target_panel_id"], "1");
        assert_eq!(result["groups"][1]["target_panel_title"], "Pane 2");
        assert_eq!(result["groups"][1]["items"][1]["rule_number"], 4);
        assert_eq!(result["groups"][0]["items"][0]["path"], r"C:\Desktop\one.pdf");
        assert_eq!(result["skipped"][0]["reason"], "virtual_icon");
        assert!(result["skipped"][0]["path"].is_null());
        assert!(result.get("plan_token").is_none());
    }
}
