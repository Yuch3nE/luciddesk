//! Shared pipe messages. Sending a menu serializes its borrowed labels directly.
//! The receiver owns those labels across the pipe thread to STA handoff.
use super::super::{Choice, Contents, MenuKind, Outcome, Request};
use luciddesk_shell::ShellIdentity;
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
};

pub(super) type Outgoing = ToHost<MenuKind<'static>>;
pub(super) type Incoming = ToHost<serde_json::Value>;

#[derive(Serialize, Deserialize)]
pub(super) enum Target {
    File(Vec<u16>),
    Namespace(String),
}

impl From<&ShellIdentity> for Target {
    fn from(value: &ShellIdentity) -> Self {
        match value {
            ShellIdentity::FileSystem { path, .. } => {
                Self::File(path.as_os_str().encode_wide().collect())
            }
            ShellIdentity::Namespace { parsing_name } => Self::Namespace(parsing_name.clone()),
        }
    }
}

impl From<Target> for ShellIdentity {
    fn from(value: Target) -> Self {
        match value {
            Target::File(wide) => Self::FileSystem {
                path: OsString::from_wide(&wide).into(),
                volume_id: None,
                file_id: None,
            },
            Target::Namespace(parsing_name) => Self::Namespace { parsing_name },
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Open<M> {
    pub(super) owner: isize,
    pub(super) selected: Vec<Target>,
    pub(super) menu: M,
}

impl From<&Request> for Outgoing {
    fn from(request: &Request) -> Self {
        Self::Open(Open {
            owner: request.owner,
            selected: request.selected.iter().map(Target::from).collect(),
            menu: request.exchange.kind,
        })
    }
}

#[derive(Serialize, Deserialize)]
pub(super) enum ToHost<M> {
    Warm,
    WarmCatalog,
    WarmClassic,
    Open(Open<M>),
    Select(Choice),
    Track(Option<(i32, i32)>),
    Stop,
}

#[derive(Serialize, Deserialize)]
pub(super) enum ToPane {
    Connected,
    Warmed,
    Prepared { popup: isize },
    View(Contents),
    Finished(Completion),
}

#[derive(Serialize, Deserialize)]
pub(super) struct Completion {
    pub(super) result: Result<Outcome, String>,
    pub(super) dialog_open: bool,
}
