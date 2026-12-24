//! On-disk status for the temporary updater, which can outlive the main process.
use serde::{Deserialize, Serialize};
use std::{fs::OpenOptions, io, path::Path};

pub(super) const READY_PARENT: &str = "LUCIDDESK_UPDATE_PARENT_PID";

pub(super) fn ready_event(pid: u32) -> Vec<u16> {
    format!(r"Local\LucidDesk.UpdateReady.{pid}").encode_utf16().chain(Some(0)).collect()
}

pub(super) const STATUS: &str = "status.json";
pub(super) const NEXT_STATUS: &str = "status.next";
pub(super) const STATUS_WARNING: &str = "status.warning";
pub(super) const FAILURE: &str = "failure.txt";
pub(super) const APPROVAL: &str = "install";
pub(super) const CONFIRM_IN_APP: &str = "--confirm-in-app";
pub(super) const DIAGNOSTIC_LOG: &str = "LUCIDDESK_UPDATER_DIAGNOSTIC_LOG";
// Settings and the updater compete for this file at the end of preparation.
// Once the updater claims it, the confirmation dialog owns cancellation.
pub(super) const DECISION: &str = "decision";

pub(super) fn claim_decision(directory: &Path) -> io::Result<bool> {
    match OpenOptions::new().write(true).create_new(true).open(directory.join(DECISION)) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Stage {
    #[default]
    Preparing,
    Downloading(u8),
    Verifying,
    Extracting,
    Confirming,
    Ready,
    Applying,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Appearance {
    pub confirm: String,
    pub cancel: String,
    pub copy: String,
    pub dark: bool,
    pub failed: String,
    #[serde(default)]
    pub backdrop: Option<String>,
    #[serde(default)]
    pub font: Option<String>,
}

#[allow(dead_code)]
pub(super) fn backdrop_name(kind: luciddesk_core::BackdropKind) -> &'static str {
    match kind {
        luciddesk_core::BackdropKind::Mica => "mica",
        luciddesk_core::BackdropKind::MicaAlt => "mica_alt",
        luciddesk_core::BackdropKind::Acrylic | luciddesk_core::BackdropKind::LiquidGlass => "acrylic",
        luciddesk_core::BackdropKind::Translucent => "translucent",
        luciddesk_core::BackdropKind::Solid => "solid",
    }
}

#[allow(dead_code)]
pub(super) fn parse_backdrop(name: &str) -> Option<luciddesk_core::BackdropKind> {
    match name {
        "mica" => Some(luciddesk_core::BackdropKind::Mica),
        "mica_alt" => Some(luciddesk_core::BackdropKind::MicaAlt),
        "acrylic" => Some(luciddesk_core::BackdropKind::Acrylic),
        "translucent" => Some(luciddesk_core::BackdropKind::Translucent),
        "solid" => Some(luciddesk_core::BackdropKind::Solid),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use luciddesk_core::BackdropKind;

    #[test]
    fn appearance_round_trips_backdrop_and_keeps_legacy_json_compatible() {
        for kind in [
            BackdropKind::Mica,
            BackdropKind::MicaAlt,
            BackdropKind::Acrylic,
            BackdropKind::Translucent,
            BackdropKind::Solid,
        ] {
            assert_eq!(parse_backdrop(backdrop_name(kind)), Some(kind));
        }
        let legacy: Appearance = serde_json::from_str(
            r#"{"confirm":"OK","cancel":"Cancel","copy":"Copy","dark":true,"failed":"Failed"}"#,
        )
        .unwrap();
        assert_eq!(legacy.backdrop, None);
        assert_eq!(legacy.font, None);
    }
}
