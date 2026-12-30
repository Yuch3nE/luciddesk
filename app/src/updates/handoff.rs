//! On-disk status for the temporary updater, which can outlive the main process.
use luciddesk_core::BackdropKind;
use serde::{Deserialize, Serialize};
use std::{fs::OpenOptions, io, path::Path};

pub(super) const READY_PARENT: &str = "LUCIDDESK_UPDATE_PARENT_PID";

pub(super) fn ready_event(pid: u32) -> Vec<u16> {
    windows_sys::wide(format!(r"Local\LucidDesk.UpdateReady.{pid}"))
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
    #[serde(default)]
    pub retry_copy: Option<String>,
    pub dark: bool,
    pub failed: String,
    #[serde(default, serialize_with = "write_backdrop", deserialize_with = "read_backdrop")]
    pub backdrop: Option<BackdropKind>,
    #[serde(default)]
    pub font: Option<String>,
}

fn write_backdrop<S: serde::Serializer>(
    kind: &Option<BackdropKind>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    kind.map(|kind| match kind {
        BackdropKind::Mica => "mica",
        BackdropKind::MicaAlt => "mica_alt",
        BackdropKind::Acrylic | BackdropKind::LiquidGlass => "acrylic",
        BackdropKind::Translucent => "translucent",
        BackdropKind::Solid => "solid",
    }).serialize(serializer)
}

fn read_backdrop<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<BackdropKind>, D::Error> {
    let name = Option::<String>::deserialize(deserializer)?;
    Ok(match name.as_deref() {
        Some("mica") => Some(BackdropKind::Mica),
        Some("mica_alt") => Some(BackdropKind::MicaAlt),
        Some("acrylic") => Some(BackdropKind::Acrylic),
        Some("translucent") => Some(BackdropKind::Translucent),
        Some("solid") => Some(BackdropKind::Solid),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_round_trips_backdrop_and_keeps_legacy_json_compatible() {
        let mut appearance: Appearance = serde_json::from_str(
            r#"{"confirm":"OK","cancel":"Cancel","copy":"Copy","dark":true,"failed":"Failed"}"#,
        )
        .unwrap();
        assert_eq!(appearance.backdrop, None);
        assert_eq!(appearance.font, None);
        assert_eq!(appearance.retry_copy, None);
        appearance.retry_copy = Some("重试复制".into());

        for (kind, name) in [
            (BackdropKind::Mica, "mica"),
            (BackdropKind::MicaAlt, "mica_alt"),
            (BackdropKind::Acrylic, "acrylic"),
            (BackdropKind::Translucent, "translucent"),
            (BackdropKind::Solid, "solid"),
        ] {
            appearance.backdrop = Some(kind);
            let json = serde_json::to_value(&appearance).unwrap();
            assert_eq!(json["backdrop"], name);
            assert_eq!(json["retry_copy"], "重试复制");
            assert_eq!(serde_json::from_value::<Appearance>(json).unwrap().backdrop, Some(kind));
        }

        appearance.backdrop = Some(BackdropKind::LiquidGlass);
        let mut json = serde_json::to_value(&appearance).unwrap();
        assert_eq!(json["backdrop"], "acrylic");
        json["backdrop"] = "unknown".into();
        assert_eq!(serde_json::from_value::<Appearance>(json).unwrap().backdrop, None);
    }
}
