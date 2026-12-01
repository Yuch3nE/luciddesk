//! Host lifetime adapter; worker and sampling state live entirely inside the DLL.
use super::{PLUGIN_ID, Preferences};
use serde_json::json;
pub(in crate::pane) struct Client {
    id: u64,
    published_devices: bool,
}
impl Client {
    pub(in crate::pane) fn new() -> Result<Self, String> {
        crate::plugins::request(PLUGIN_ID, json!({"op":"client_new"}))?
            .as_u64()
            .map(|id| Self {
                id,
                published_devices: false,
            })
            .ok_or("Invalid plugin client ID".into())
    }
    pub(in crate::pane) fn tick(&mut self, visible: bool, options: &Preferences) -> bool {
        let changed = crate::plugins::request(
            PLUGIN_ID,
            json!({"op":"tick","id":self.id,"visible":visible,"options":options}),
        )
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
        if changed || !self.published_devices {
            super::process::publish_devices();
            self.published_devices = true;
        }
        changed
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = crate::plugins::request(PLUGIN_ID, json!({"op":"client_drop","id":self.id}));
    }
}
