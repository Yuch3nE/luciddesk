//! On-disk status for the temporary updater, which can outlive the main process.
use serde::{Deserialize, Serialize};
use std::{fs::OpenOptions, io, path::Path};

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
}
