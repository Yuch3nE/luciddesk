//! Versioned local control protocol. No storage dependency.
use serde::{Deserialize, Serialize};
use serde_json::Value;
mod plan;
mod validation;
mod recovery;
mod result;
pub use result::{ApplyReceipt, PreviewResult, ReceiptOutcome};
pub use recovery::{ErrorOutcome, Recovery, ResultStatus, ResultView};
mod strict_json;
pub use strict_json::{parse_json, decode_json};
pub mod transport;
pub use plan::{IconSize, SnapSide, SnapAlign, Context, Operation, Plan, SettingValue, FolderColumn};
pub const VERSION: u32 = 1;
pub const PROTOCOL_SCHEMA: &str = include_str!("../protocol.schema.json");

/// Only discovery clients pay the cost of parsing the embedded schema.
/// # Panics
/// Panics if the schema bundled at build time is not JSON.
#[must_use]
pub fn operation_schema(name: &str) -> Option<&'static Value> {
    static SCHEMA: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    SCHEMA.get_or_init(|| serde_json::from_str(PROTOCOL_SCHEMA).expect("embedded v1 schema"))
        .pointer("/$defs/plan/properties/operations/items/oneOf")?
        .as_array()?.iter()
        .find(|schema| schema.pointer("/properties/op/const").and_then(Value::as_str) == Some(name))
}
pub const MAX_FRAME: usize = 4 * 1024 * 1024;
pub const MAX_PAGE_LIMIT: u16 = 500;
pub const MAX_CURSOR_LENGTH: usize = 128;
pub const MAX_FOLDER_PAGE_LIMIT: u16 = MAX_PAGE_LIMIT;
pub const MAX_FOLDER_CURSOR_LENGTH: usize = MAX_CURSOR_LENGTH;
mod command;
pub mod discovery;
pub use command::{Arguments, COMMANDS, Command, ItemFilter, PlanCommand, arguments};

pub use discovery::OPERATIONS;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}
pub type FolderPage = PageRequest;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub protocol_version: u32,
    pub request_id: String,
    pub command: String,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub pane: Option<String>,
    #[serde(default)]
    pub unassigned: bool,
    #[serde(default)]
    pub data_dir: Option<String>,
    #[serde(default)]
    pub plan: Option<Plan>,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_page: Option<FolderPage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_page: Option<PageRequest>,
}
/// Canonical decimal wire representation. Receipt and item IDs are opaque.
#[must_use]
pub fn panel_id(raw: &str) -> Option<u64> {
    if !matches!(raw.as_bytes().first(), Some(b'1'..=b'9')) {
        return None;
    }
    raw.parse::<u64>().ok().filter(|n| i64::try_from(*n).is_ok())
}

/// JSON Schema maxLength counts Unicode scalar values, not UTF-8 bytes.
fn exceeds_limit(value: &str, limit: usize) -> bool {
    value.len() > limit && value.chars().nth(limit).is_some()
}

impl Request {
    #[must_use]
    pub fn new(command: &str) -> Self {
        Self {
            protocol_version: VERSION,
            request_id: request_id(),
            command: command.into(),
            id: None,
            pane: None,
            unassigned: false,
            data_dir: None,
            plan: None,
            token: None,
            folder_page: None,
            search_page: None,
        }
    }

    /// # Errors
    /// Used for direct request IDs as well as reserved shortcut apply IDs.
    pub fn validate_request_id(id: &str) -> Result<(), &'static str> {
        if id.is_empty() || exceeds_limit(id, 128) {
            return Err("invalid request_id");
        }
        Ok(())
    }

    /// # Errors
    /// Rejects invalid arguments before dispatch.
    pub fn validate(&self) -> Result<(), &'static str> {
        Command::try_from(self).map(|_| ())
    }

    fn validate_fields(&self, args: Arguments) -> Result<(), &'static str> {
        Self::validate_request_id(&self.request_id)?;
        if let Some(page) = &self.search_page {
            if args != Arguments::Search || (page.limit.is_none() && page.cursor.is_none()) {
                return Err("search pagination requires search get and --limit or --cursor");
            }
            if page.limit.is_some_and(|limit| limit > MAX_PAGE_LIMIT) {
                return Err("search page limit must be 0..500");
            }
            if page.cursor.as_ref().is_some_and(|cursor| cursor.is_empty()
                || exceeds_limit(cursor, MAX_CURSOR_LENGTH) || page.limit == Some(0)) {
                return Err("invalid search page cursor");
            }
        }
        if let Some(page) = &self.folder_page {
            if args != Arguments::Folder || (page.limit.is_none() && page.cursor.is_none()) {
                return Err("folder pagination requires folder get and --limit or --cursor");
            }
            if page.limit.is_some_and(|limit| !(1..=MAX_FOLDER_PAGE_LIMIT).contains(&limit)) {
                return Err("folder page limit must be 1..500");
            }
            if page.cursor.as_ref().is_some_and(|cursor| cursor.is_empty() || exceeds_limit(cursor, MAX_FOLDER_CURSOR_LENGTH)) {
                return Err("invalid folder page cursor");
            }
        }
        if matches!(args, Arguments::Pane | Arguments::Folder | Arguments::Search | Arguments::Receipt) != self.id.is_some() {
            return Err("--id is required for pane get, folder get, search get or request get");
        }
        if args != Arguments::Items && (self.pane.is_some() || self.unassigned) {
            return Err("item filters require item list");
        }
        if self.pane.is_some() && self.unassigned {
            return Err("conflicting item filters");
        }
        if (args == Arguments::Preview) != self.plan.is_some() {
            return Err("plan.preview requires a plan, other commands reject it");
        }
        if (args == Arguments::Apply) != self.token.is_some() {
            return Err("plan.apply requires --token, other commands reject it");
        }
        if self
            .token
            .as_ref()
            .is_some_and(|v| v.is_empty() || exceeds_limit(v, 128))
        {
            return Err("invalid plan token");
        }
        if self
            .id
            .as_ref()
            .is_some_and(|v| v.is_empty() || exceeds_limit(v, 128))
        {
            return Err("invalid query ID");
        }
        if let Some(plan) = &self.plan {
            plan.validate()?;
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ApiError {
    pub code: String,
    pub message: String,
    /// Legacy transient error hint. Use `Response::result_for` for safe continuation.
    pub retryable: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Response {
    pub protocol_version: u32,
    pub request_id: String,
    pub ok: bool,
    pub context: Option<Value>,
    pub data: Option<Value>,
    pub error: Option<ApiError>,
}
impl Response {
    pub fn success(id: &str, context: Value, data: Value) -> Self {
        Self {
            protocol_version: VERSION,
            request_id: id.into(),
            ok: true,
            context: Some(context),
            data: Some(data),
            error: None,
        }
    }
    pub fn failure(id: &str, code: &str, message: impl Into<String>) -> Self {
        Self {
            protocol_version: VERSION,
            request_id: id.into(),
            ok: false,
            context: None,
            data: None,
            error: Some(ApiError {
                code: code.into(),
                message: message.into(),
                retryable: matches!(code, "BUSY" | "TIMEOUT"),
            }),
        }
    }
    /// # Errors
    /// A successful response must have no error, a failure must have one.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.ok == self.error.is_some() {
            return Err("inconsistent response ok/error");
        }
        Ok(())
    }

    /// # Errors
    /// Reject mismatched replies before reusing the channel or trusting a stored receipt.
    pub fn validate_for(&self, request: &Request) -> Result<(), &'static str> {
        self.validate()?;
        if self.request_id != request.request_id || self.protocol_version != VERSION {
            return Err("invalid response identity/version");
        }
        if request.command == "plan.apply" && self.data.as_ref().is_some_and(|data| !data.is_object()) {
            return Err("invalid apply data");
        }
        if request.command == "request.get" && self.ok {
            let receipt = self.data.as_ref().and_then(|data| data.get("result"))
                .ok_or("missing original receipt")?;
            if receipt["request_id"].as_str() != request.id.as_deref()
                || receipt["protocol_version"] != VERSION
                || receipt["ok"].as_bool() != Some(receipt["error"].is_null())
                || (!receipt["error"].is_null() && !receipt["error"]["code"].is_string())
            {
                return Err("invalid original receipt");
            }
        }
        Ok(())
    }

    /// Stable v1 CLI exit codes retained for callers of the original API.
    #[must_use]
    pub fn exit_code(&self) -> i32 {
        if self.validate().is_err() {
            return 10;
        }
        match self.error.as_ref().map(|e| e.code.as_str()) {
            None => 0,
            Some("INVALID_REQUEST") => 2,
            Some("APP_NOT_RUNNING") => 3,
            Some("NOT_FOUND") => 4,
            Some(
                "DATA_DIR_MISMATCH"
                | "CONFLICT"
                | "PLAN_EXPIRED"
                | "PLAN_ALREADY_APPLIED"
                | "REQUEST_ID_REUSED"
                | "PANE_LOCKED",
            ) => 5,
            Some("BUSY" | "RESULT_TOO_LARGE" | "CAPABILITY_UNAVAILABLE") => 6,
            Some("PERSISTENCE_ERROR") => 7,
            Some("TIMEOUT" | "RESULT_UNKNOWN") => 8,
            Some("ACCESS_DENIED") => 9,
            Some("PROTOCOL_MISMATCH") => 10,
            _ => 1,
        }
    }
}
pub fn request_id() -> String {
    use std::{
        sync::atomic::{AtomicU64, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn advertised_schema_and_operation_fixtures_match_protocol() {
        use std::collections::BTreeSet;
        let schema:Value=serde_json::from_str(PROTOCOL_SCHEMA).unwrap();
        let commands:BTreeSet<_>=schema["$defs"]["request"]["properties"]["command"]["enum"].as_array().unwrap().iter().map(|v|v.as_str().unwrap()).collect();
        assert_eq!(commands,COMMANDS.iter().copied().collect());
        let variants:BTreeSet<_>=schema["$defs"]["plan"]["properties"]["operations"]["items"]["oneOf"].as_array().unwrap().iter().map(|v|v["properties"]["op"]["const"].as_str().unwrap()).collect();
        assert_eq!(variants,OPERATIONS.iter().copied().collect());
        let fixtures:Vec<Value>=serde_json::from_str(include_str!("../tests/fixtures/operations.json")).unwrap();
        let covered:BTreeSet<_>=fixtures.iter().map(|v|v["op"].as_str().unwrap()).collect();
        assert_eq!(covered,variants);
        for fixture in fixtures {
            let operation:Operation=serde_json::from_value(fixture.clone()).unwrap();
            let normalized=serde_json::to_value(operation).unwrap();
            fn equivalent(left:&Value,right:&Value)->bool {
                match (left,right) {
                    (Value::Number(a),Value::Number(b))=> (a.as_f64().unwrap()-b.as_f64().unwrap()).abs()<0.000001,
                    (Value::Array(a),Value::Array(b))=> a.len()==b.len() && a.iter().zip(b).all(|(a,b)|equivalent(a,b)),
                    (Value::Object(a),Value::Object(b))=> a.len()==b.len() && a.iter().all(|(k,v)|b.get(k).is_some_and(|b|equivalent(v,b))),
                    _=>left==right,
                }
            }
            for (key,value) in fixture.as_object().unwrap() {assert!(equivalent(&normalized[key],value),"field {key}: {normalized}");}
        }
    }
    #[test]
    fn nested_plan_ids_follow_the_same_rules_as_queries() {
        for op in [
            json!({"op":"pane.remove","pane_id":"01"}),
            json!({"op":"folder.navigate","pane_id":"+1","path":"D:/folder"}),
            json!({"op":"tab.reorder","pane_id":"1","pane_ids":["1","02"]}),
            json!({"op":"pane.arrange","monitor_id":"m","columns":[["1","+2"]],"icon_columns":2}),
        ] {
            let request: Request = serde_json::from_value(json!({
                "protocol_version":1,"command":"plan.preview","request_id":"review",
                "plan":{"protocol_version":1,"operations":[op],
                    "base":{"instance_id":"a","state_version":"1","inventory_version":"1","topology_token":"t"}}
            })).unwrap();
            assert_eq!(request.validate(), Err("invalid panel ID"));
        }
    }

    #[test]
    fn strict_request_and_unicode() {
        let raw = r#"{"protocol_version":1,"request_id":"中文","command":"status"}"#;
        let request: Request = serde_json::from_str(raw).unwrap();
        assert!(request.validate().is_ok());
        assert!(serde_json::from_str::<Request>(&raw.replace("command", "unknown")).is_err());
        assert!(
            serde_json::from_str::<Request>(
                &raw.replace(r#""command":"#, r#""command":"status","command":"#)
            )
            .is_err()
        );
    }

    #[test]
    fn folder_paging_is_an_optional_v1_extension() {
        let legacy = json!({"protocol_version":1,"request_id":"pager","command":"folder.get",
            "id":"1","pane":null,"unassigned":false,"data_dir":null,"plan":null,"token":null});
        let original: Request = serde_json::from_value(legacy.clone()).unwrap();
        assert!(original.validate().is_ok());
        assert_eq!(serde_json::to_value(original).unwrap(), legacy);
        for (payload, valid) in [(json!({"limit":25}), true), (json!({"cursor":"saved"}), true),
            (json!({"limit":25,"cursor":"saved"}), true), (json!({}), false),
            (json!({"limit":0}), false), (json!({"limit":501}), false), (json!({"cursor":""}), false),
            (json!({"cursor":"x".repeat(129)}), false)] {
            let mut request = legacy.clone();
            request["folder_page"] = payload;
            let request: Request = serde_json::from_value(request).unwrap();
            assert_eq!(request.validate().is_ok(), valid, "{request:?}");
        }
        let request: Request = serde_json::from_value(json!({"protocol_version":1,"request_id":"pager",
            "command":"organize.preview","folder_page":{"limit":100}})).unwrap();
        assert!(request.validate().is_err());
    }
}
