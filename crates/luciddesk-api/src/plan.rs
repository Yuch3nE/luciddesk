//! Typed plans reject unknown operations and fields before domain execution.
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Context {
    pub instance_id: String,
    pub state_version: String,
    pub inventory_version: String,
    pub topology_token: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub protocol_version: u32,
    pub base: Context,
    pub operations: Vec<Operation>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapSide { Left, Right, Top, Bottom }
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IconSize { Small, Medium, Large }
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapAlign { #[default] Start, Center, End }
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum Operation {
    #[serde(rename = "backup.create")]
    BackupCreate {},
    #[serde(rename = "backup.export")]
    BackupExport { path: String, #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")] source: Option<String> },
    #[serde(rename = "backup.restore")]
    BackupRestore { path: String },
    #[serde(rename = "pane.sort")]
    Sort {
        pane_id: String,
        #[serde(default)]
        sort_column: FolderColumn,
        #[serde(default)]
        descending: bool,
    },
    #[serde(rename = "startup.set")]
    StartupSet { enabled: bool, expected_status: String },
    #[serde(rename = "folder.fit")]
    FolderFit {
        pane_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
        icon_columns: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
        max_rows: Option<u32>,
    },
    #[serde(rename = "folder.refresh")]
    FolderRefresh { pane_id: String },
    #[serde(rename = "folder.navigate")]
    FolderNavigate { pane_id: String, path: String },
    #[serde(rename = "folder.back")]
    FolderBack { pane_id: String },
    #[serde(rename = "folder.home")]
    FolderHome { pane_id: String },
    #[serde(rename = "search.query")]
    SearchQuery { pane_id: String, query: String },
    #[serde(rename = "search.refresh")]
    SearchRefresh { pane_id: String },
    #[serde(rename = "search.more")]
    SearchMore { pane_id: String },
    #[serde(rename = "folder.create")]
    FolderCreate {
        #[serde(rename = "ref")]
        reference: String,
        title: String,
        path: String,
    },
    #[serde(rename = "folder.update")]
    FolderUpdate {
        pane_id: String,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "optional"
        )]
        path: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "optional"
        )]
        list_view: Option<bool>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "optional"
        )]
        sort_column: Option<FolderColumn>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "optional"
        )]
        descending: Option<bool>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "optional_column_widths"
        )]
        column_widths: Option<[f32; 4]>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "optional"
        )]
        visible_columns: Option<Vec<FolderColumn>>,
    },
    #[serde(rename = "tab.merge")]
    TabMerge {
        pane_id: String,
        into_pane_id: String,
    },
    #[serde(rename = "tab.select")]
    TabSelect { pane_id: String },
    #[serde(rename = "tab.reorder")]
    TabReorder {
        pane_id: String,
        pane_ids: Vec<String>,
    },
    #[serde(rename = "tab.detach")]
    TabDetach { pane_id: String },
    #[serde(rename = "pane.snap")]
    Snap {
        pane_id: String,
        target_pane_id: String,
        side: SnapSide,
        #[serde(default)]
        align: SnapAlign,
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
        icon_columns: Option<u32>,
    },
    #[serde(rename = "pane.fit")]
    Fit { pane_id: String, icon_columns: u32 },
    #[serde(rename = "pane.arrange")]
    Arrange { monitor_id: String, columns: Vec<Vec<String>>, icon_columns: u32 },
    #[serde(rename = "pane.geometry")]
    Geometry {
        pane_id: String,
        monitor_id: String,
        #[serde(deserialize_with = "finite_coordinate")]
        x: f32,
        #[serde(deserialize_with = "finite_coordinate")]
        y: f32,
        #[serde(deserialize_with = "finite_coordinate")]
        width: f32,
        #[serde(deserialize_with = "finite_coordinate")]
        height: f32,
    },
    #[serde(rename = "settings.update")]
    SettingsUpdate {
        values: std::collections::BTreeMap<String, SettingValue>,
    },
    #[serde(rename = "pane.create")]
    Create {
        #[serde(rename = "ref")]
        reference: String,
        title: String,
    },
    #[serde(rename = "pane.update")]
    Update {
        pane_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
        list_view: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
        icon_only: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
        icon_size: Option<IconSize>,
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
        auto_compact: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
        align_icons_to_grid: Option<bool>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "optional"
        )]
        title: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "optional"
        )]
        locked: Option<bool>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "optional"
        )]
        auto_hide: Option<bool>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "optional"
        )]
        collapsed: Option<bool>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "optional"
        )]
        always_on_top: Option<bool>,
    },
    #[serde(rename = "pane.remove")]
    Remove {
        pane_id: String,
        #[serde(default)]
        release_items: bool,
    },
    #[serde(rename = "item.release")]
    Release { item_ids: Vec<String> },
    #[serde(rename = "item.assign")]
    Assign {
        item_ids: Vec<String>,
        #[serde(default)]
        pane_id: Option<String>,
        #[serde(default)]
        pane_ref: Option<String>,
    },
    #[serde(rename = "item.reorder")]
    Reorder {
        pane_id: String,
        item_ids: Vec<String>,
    },
    #[serde(rename = "item.position")]
    Position {
        pane_id: String,
        item_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
        column: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
        row: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional_coordinate")]
        x: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional_coordinate")]
        y: Option<f32>,
    },
}

impl Operation {
    /// # Errors
    /// Rejects malformed panel IDs, including IDs nested in tab and layout lists.
    pub fn validate_panel_ids(&self) -> Result<(), &'static str> {
        let check = |id: &String| crate::panel_id(id).map(|_| ()).ok_or("invalid panel ID");
        match self {
            Self::Sort { pane_id, .. } | Self::FolderFit { pane_id, .. } | Self::FolderRefresh { pane_id }
            | Self::FolderNavigate { pane_id, .. } | Self::FolderBack { pane_id } | Self::FolderHome { pane_id }
            | Self::SearchQuery { pane_id, .. } | Self::SearchRefresh { pane_id } | Self::SearchMore { pane_id }
            | Self::FolderUpdate { pane_id, .. } | Self::TabSelect { pane_id } | Self::TabDetach { pane_id }
            | Self::Fit { pane_id, .. } | Self::Geometry { pane_id, .. } | Self::Update { pane_id, .. }
            | Self::Remove { pane_id, .. } | Self::Assign { pane_id: Some(pane_id), .. }
            | Self::Reorder { pane_id, .. } | Self::Position { pane_id, .. } => check(pane_id),
            Self::Snap { pane_id, target_pane_id: other, .. }
            | Self::TabMerge { pane_id, into_pane_id: other } => {
                check(pane_id)?;
                check(other)
            }
            Self::TabReorder { pane_id, pane_ids } => {
                check(pane_id)?;
                pane_ids.iter().try_for_each(check)
            }
            Self::Arrange { columns, .. } => columns.iter().flatten().try_for_each(check),
            Self::BackupCreate {} | Self::BackupExport { .. } | Self::BackupRestore { .. }
            | Self::StartupSet { .. } | Self::SettingsUpdate { .. } | Self::Create { .. } | Self::FolderCreate { .. }
            | Self::Release { .. } | Self::Assign { pane_id: None, .. } => Ok(()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderColumn {
    Name,
    Modified,
    Type,
    Size,
}
impl Default for FolderColumn { fn default() -> Self { Self::Name } }

/// JSON scalar settings preserve types and reject null, arrays and objects.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SettingValue {
    Boolean(bool),
    Number(f64),
    Text(String),
}

fn finite_coordinate<'de, D>(deserializer: D) -> Result<f32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let coordinate = f64::deserialize(deserializer)? as f32;
    if coordinate.is_finite() {
        Ok(coordinate)
    } else {
        Err(serde::de::Error::custom("coordinate is outside the finite f32 range"))
    }
}

fn optional_coordinate<'de, D>(deserializer: D) -> Result<Option<f32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    finite_coordinate(deserializer).map(Some)
}

fn optional_column_widths<'de, D>(deserializer: D) -> Result<Option<[f32; 4]>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let widths = <[f32; 4]>::deserialize(deserializer)?;
    if widths.into_iter().all(f32::is_finite) {
        Ok(Some(widths))
    } else {
        Err(serde::de::Error::custom("column widths must be within the finite f32 range"))
    }
}

// Omission means unchanged; explicit null is invalid, never an implicit reset.
fn optional<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn setting_values_reject_null_and_structures() {
        for raw in ["null", "[]", "{}"] {
            let input =
                format!(r#"{{"op":"settings.update","values":{{"search.enabled":{raw}}}}}"#);
            assert!(serde_json::from_str::<Operation>(&input).is_err());
        }
        let input = r#"{"op":"settings.update","values":{"search.enabled":true,"panel_defaults.grid_scale":125,"language":"system"}}"#;
        assert!(serde_json::from_str::<Operation>(input).is_ok());
    }

    #[test]
    fn plan_coordinates_reject_overflow_and_preserve_finite_values() {
        use serde_json::json;

        let geometry = json!({
            "op":"pane.geometry", "pane_id":"1", "monitor_id":"monitor",
            "x":1.5, "y":2.5, "width":320, "height":240
        });
        let position = json!({
            "op":"item.position", "pane_id":"1", "item_id":"item", "x":12, "y":18
        });
        let plan = |operation| json!({
            "protocol_version":1,
            "base":{"instance_id":"instance","state_version":"1","inventory_version":"2","topology_token":"3"},
            "operations":[operation]
        });
        for (operation, fields) in [
            (&geometry, &["x", "y", "width", "height"][..]),
            (&position, &["x", "y"][..]),
        ] {
            for &field in fields {
                for invalid in [json!(1e40), json!(-1e40), serde_json::Value::Null] {
                    let mut input = operation.clone();
                    input[field] = invalid;
                    let bytes = serde_json::to_vec(&plan(input)).unwrap();
                    assert!(crate::decode_json::<Plan>(&bytes).is_err(), "{field}");
                }
            }
        }

        let mut boundary = geometry;
        boundary["x"] = json!(f32::MAX);
        let operation: Operation = serde_json::from_value(boundary).unwrap();
        let bytes = serde_json::to_vec(&operation).unwrap();
        let decoded: Operation = crate::decode_json(&bytes).unwrap();
        assert!(matches!(decoded, Operation::Geometry { x, .. } if x == f32::MAX));

        let grid = br#"{"op":"item.position","pane_id":"1","item_id":"item","column":0,"row":0}"#;
        let decoded: Operation = crate::decode_json(grid).unwrap();
        assert!(matches!(decoded, Operation::Position { x: None, y: None, .. }));
    }

    #[test]
    fn folder_column_widths_reject_overflow_and_invalid_array_shapes() {
        let decode = |widths: &str| {
            let input = format!(
                r#"{{"op":"folder.update","pane_id":"1","column_widths":{widths}}}"#
            );
            crate::decode_json::<Operation>(input.as_bytes())
        };
        for widths in [
            "[1e40,0.2,0.2,0.2]",
            "[0.4,0.2,-1e40,0.2]",
        ] {
            let error = decode(widths).unwrap_err();
            assert!(error.to_string().contains("column widths"));
        }
        for widths in [
            "null",
            "[null,0.2,0.2,0.2]",
            "[0.4,0.3,0.3]",
            "[0.2,0.2,0.2,0.2,0.2]",
        ] {
            assert!(decode(widths).is_err(), "{widths}");
        }

        let valid = decode("[0.4,0.2,0.2,0.2]").unwrap();
        assert!(matches!(
            valid,
            Operation::FolderUpdate { column_widths: Some(widths), .. }
                if widths == [0.4_f32, 0.2, 0.2, 0.2]
        ));
        let omitted: Operation =
            crate::decode_json(br#"{"op":"folder.update","pane_id":"1","list_view":true}"#).unwrap();
        assert!(matches!(omitted, Operation::FolderUpdate { column_widths: None, .. }));
    }

    #[test]
    fn operations_reject_unknown_fields_and_preserve_string_ids() {
        let raw = r#"{"op":"pane.update","pane_id":"9007199254740993","title":"整理"}"#;
        let op: Operation = serde_json::from_str(raw).unwrap();
        assert_eq!(
            serde_json::to_value(op).unwrap()["pane_id"],
            "9007199254740993"
        );
        assert!(serde_json::from_str::<Operation>(&raw.replace("title", "unknown")).is_err());
        assert!(
            serde_json::from_str::<Operation>(r#"{"op":"item.remove","item_ids":[]}"#).is_err()
        );
        assert!(
            serde_json::from_str::<Operation>(
                r#"{"op":"pane.update","pane_id":"1","title":"a","title":"b"}"#
            )
            .is_err()
        );
    }
}
