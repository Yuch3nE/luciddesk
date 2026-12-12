//! Host lifetime adapter; worker and sampling state live entirely inside the DLL.
use super::{PLUGIN_ID, Preferences};
use serde_json::json;
pub(in crate::pane) struct Client {
    id: u64,
    published_devices: bool,
    polling: bool,
}
impl Client {
    pub(in crate::pane) fn new() -> Result<Self, String> {
        crate::plugins::request(PLUGIN_ID, json!({"op":"client_new"}))?
            .as_u64()
            .map(|id| Self {
                id,
                published_devices: false,
                polling: false,
            })
            .ok_or("Invalid plugin client ID".into())
    }
    // Visibility and paint notifications restart polling after show, expand or resume.
    // Notify the worker once on suspension so it can drop the sampling subscription.
    pub(in crate::pane) fn sync(
        &mut self,
        hwnd: windows_sys::Win32::Foundation::HWND,
        visible: bool,
        model: &super::GroupModel,
        poll: bool,
    ) -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};
        let Some(options) = &model.monitor else { return false };
        let active = visible && !model.collapsed && options.enabled
            && !options.paused && !options.metrics.is_empty();
        if self.polling == active {
            return active && poll && self.tick(true, options);
        }
        if active {
            self.polling = unsafe { SetTimer(hwnd, super::TIMER, 250, None) } != 0;
            return self.polling && self.tick(true, options);
        }
        unsafe { KillTimer(hwnd, super::TIMER); }
        self.polling = false;
        self.tick(false, options)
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
