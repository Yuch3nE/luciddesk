//! Presentation happens after recovery and receipt classification. Only
//! successful inventory reads have a smaller Agent view.
use crate::{diagnostics::single_line, next_step};
use luciddesk_api::{Request, Response};
use serde_json::Value;
use std::{fmt::Write, time::Duration};

#[cfg(test)]
mod tests;

pub(super) fn compact(request: &Request, timeout: Duration, response: &mut Response) {
    let Some(data) = response.data.as_mut() else {
        return;
    };
    if !response.ok || data["cli"]["outcome"] != "read" {
        return;
    }
    match request.command.as_str() {
        "capabilities" => {
            // The live command and operation lists remain authoritative.
            data.as_object_mut().unwrap().remove("command_metadata");
        }
        "pane.list" | "item.list" | "workspace.get" => {
            for pane in data
                .get_mut("panes")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                if let Some(fields) = pane.as_object_mut() {
                    fields.retain(|key, _| {
                        matches!(
                            key.as_str(),
                            "id" | "title" | "kind" | "locked" | "effective_collapsed"
                        )
                    });
                }
            }
            for item in data
                .get_mut("items")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                if let Some(fields) = item.as_object_mut() {
                    fields.remove("path");
                    if let Some(placement) =
                        fields.get_mut("placement").and_then(Value::as_object_mut)
                    {
                        placement.retain(|key, _| matches!(key.as_str(), "kind" | "pane_id"));
                    }
                }
            }
        }
        _ => return,
    }
    data["cli"]["view"] = "summary".into();
    data["cli"]["full_args"] = next_step::read_args(request, timeout);
}

fn cell(value: &Value) -> String {
    match value {
        Value::String(s) => single_line(s),
        Value::Null => "-".into(),
        other => other.to_string(),
    }
}

type Column = (&'static str, fn(&Value) -> String);

// Share one renderer across resources. Each heading stays next to its cell reader.
fn table(title: &str, values: &[Value], columns: &[Column]) -> String {
    let mut text = format!("{title} ({})", values.len());
    if values.is_empty() {
        return text;
    }
    let mut widths: Vec<_> = columns.iter().map(|(label, _)| label.len()).collect();
    let mut cells = Vec::with_capacity((values.len() + 1) * columns.len());
    cells.extend(columns.iter().map(|(label, _)| (*label).to_owned()));
    for row in values {
        for ((_, render), width) in columns.iter().zip(&mut widths) {
            let value = render(row);
            *width = (*width).max(value.chars().count());
            cells.push(value);
        }
    }
    // Free-form labels and paths come last. Never pad, clip or split them.
    for row in cells.chunks_exact(columns.len()) {
        text.push('\n');
        for (i, value) in row.iter().enumerate() {
            if i + 1 == columns.len() {
                text.push_str(value);
            } else {
                write!(text, "{value:<width$}  ", width = widths[i]).unwrap();
            }
        }
    }
    text
}

fn panes(data: &Value) -> Option<String> {
    Some(table(
        "Panes",
        data["panes"].as_array()?,
        &[
            ("ID", |p| cell(&p["id"])),
            ("Kind", |p| cell(&p["kind"])),
            ("Locked", |p| cell(&p["locked"])),
            ("Collapsed", |p| cell(&p["effective_collapsed"])),
            ("Title", |p| cell(&p["title"])),
        ],
    ))
}

fn items(data: &Value) -> Option<String> {
    Some(table(
        "Items",
        data["items"].as_array()?,
        &[
            ("ID", |i| cell(&i["id"])),
            ("Pane", |i| {
                let placement = &i["placement"];
                if placement["kind"] == "desktop" {
                    "desktop".into()
                } else {
                    cell(&placement["pane_id"])
                }
            }),
            ("Name", |i| cell(&i["display_name"])),
        ],
    ))
}

// A complete before/after summary is enough to print the changed fields. All
// other diff sections (geometry, runtime actions, etc.) must be shown in full.
fn preview(data: &Value) -> Option<String> {
    let summary = &data["diff_summary"];
    let changes = summary["changes"].as_array()?;
    let step = &data["next_step"];
    if summary["truncated"] != false
        || summary["change_count"] != changes.len()
        || step["action"] != "review_then_apply"
        || !step["args"].is_array()
    {
        return None;
    }
    let mut text = String::from("Preview only. No changes submitted.");
    for change in changes {
        let path = single_line(change["path"].as_str()?);
        let value = |key| {
            change
                .get(key)
                .map_or_else(|| "(absent)".to_owned(), Value::to_string)
        };
        write!(
            text,
            "\n  {path}  {} -> {}",
            value("before"),
            value("after")
        )
        .unwrap();
    }
    for (name, section) in data["diff"].as_object()? {
        if !matches!(name.as_str(), "before" | "after") {
            write!(text, "\n  {}  {section}", single_line(name)).unwrap();
        }
    }
    for (name, field) in data.as_object()? {
        if !matches!(
            name.as_str(),
            "cli" | "diff" | "diff_summary" | "plan_token" | "next_step"
        ) {
            write!(text, "\n  {}  {field}", single_line(name)).unwrap();
        }
    }
    write!(
        text,
        "\n\nAfter review, pass these arguments to luciddesk-cli\n{}",
        step["args"]
    )
    .unwrap();
    Some(text)
}

fn listing(command: &str, data: &Value) -> Option<String> {
    let mut view = if command == "folder.get" {
        let path = cell(&data["current_path"]);
        table(
            &path,
            data["items"].as_array()?,
            &[
                ("Folder", |i| cell(&i["is_folder"])),
                ("Bytes", |i| cell(&i["size"])),
                ("Name", |i| cell(&i["display_name"])),
            ],
        )
    } else {
        let mut text = format!(
            "Search  {}  ({} loaded / {} total, generation {})",
            cell(&data["query"]),
            cell(&data["loaded_count"]),
            cell(&data["total"]),
            cell(&data["generation"])
        );
        if let Some(entries) = data["entries"].as_array() {
            let rows = table(
                "Results",
                entries,
                &[
                    ("Folder", |i| cell(&i["is_folder"])),
                    ("Path", |i| {
                        if i["path"].is_null() {
                            format!("UTF-16 {}", i["path_utf16"])
                        } else {
                            cell(&i["path"])
                        }
                    }),
                ],
            );
            write!(text, "\n{rows}").unwrap();
        }
        if data["has_more"] == true {
            text.push_str("\nMore results are available from Everything.");
        }
        text
    };
    if let Some(page) = data.get("page") {
        write!(view, "\nPage  {page}").unwrap();
    }
    if let Some(step) = data.get("next_step") {
        write!(view, "\nNext step  {step}").unwrap();
    }
    Some(view)
}

pub(super) fn text(command: &str, response: &Response) -> Option<String> {
    let data = response.data.as_ref()?;
    if data["cli"]["outcome"] == "preview_ready" {
        return preview(data);
    }
    // Keep receipt status fields and recovery instructions together.
    if data["cli"]["outcome"] != "read" {
        return None;
    }
    if matches!(command, "folder.get" | "search.get") {
        return listing(command, data);
    }
    if data.get("next_step").is_some() {
        return None;
    }
    Some(match command {
        "status" => format!(
            "LucidDesk {}  (protocol {})\nWorkspace  {}\nDesktop    connected={}  sync={}\nStorage    read_only={}  save_pending={}",
            cell(&data["application_version"]),
            response.protocol_version,
            cell(&data["data_dir"]),
            cell(&data["desktop_connected"]),
            cell(&data["desktop_sync_status"]),
            cell(&data["read_only"]),
            cell(&data["workspace_save_pending"])
        ),
        "pane.list" => panes(data)?,
        "item.list" => items(data)?,
        "workspace.get" => {
            let mut view = format!("{}\n\n{}", panes(data)?, items(data)?);
            let tabs = data["tabs"].as_array()?;
            write!(view, "\n\nTab groups ({})", tabs.len()).unwrap();
            for tab in tabs {
                write!(view, "\n{tab}").unwrap();
            }
            view
        }
        "monitor.list" => table(
            "Monitors",
            data["monitors"].as_array()?,
            &[
                ("Primary", |m| cell(&m["primary"])),
                ("DPI", |m| cell(&m["dpi"])),
                ("Work area (DIP)", |m| {
                    let area = &m["work_area_dip"];
                    format!("{} x {}", cell(&area["width"]), cell(&area["height"]))
                }),
                ("ID", |m| cell(&m["id"])),
            ],
        ),
        "backup.list" => table(
            "Backups",
            data["backups"].as_array()?,
            &[
                ("Date", |b| cell(&b["date"])),
                ("Kind", |b| cell(&b["kind"])),
                ("Bytes", |b| cell(&b["bytes"])),
                ("Path", |b| cell(&b["path"])),
            ],
        ),
        "font.list" => table("Fonts", data["families"].as_array()?, &[("Family", cell)]),
        "capabilities" => {
            let names = |key: &str| {
                data[key]
                    .as_array()
                    .map(|values| values.iter().map(cell).collect::<Vec<_>>().join("  "))
            };
            format!(
                "Commands\n{}\n\nPlan operations (writes={})\n{}",
                names("commands")?,
                cell(&data["writes"]),
                names("plan_operations")?
            )
        }
        "pane.get" | "startup.get" => data
            .as_object()?
            .iter()
            .filter(|(k, _)| k.as_str() != "cli")
            .map(|(k, v)| format!("{:<23} {}", single_line(k), cell(v)))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    })
}
