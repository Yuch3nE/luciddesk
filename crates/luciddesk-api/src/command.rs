//! Decode the v1 envelope once at admission. Borrow plans and IDs without copying payloads.
use crate::{PageRequest, Plan, Request};

/// Shared by wire validation and CLI discovery. Receipt IDs are opaque.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arguments {
    Empty,
    Pane,
    Folder,
    Search,
    Items,
    Preview,
    Apply,
    Receipt,
}

#[derive(Clone, Copy, Debug)]
pub enum ItemFilter {
    All,
    Pane(u64),
    Unassigned,
}

#[derive(Clone, Copy, Debug)]
pub enum PlanCommand<'a> {
    Preview(&'a Plan),
    Apply(&'a str),
    Receipt(&'a str),
}

#[derive(Clone, Copy, Debug)]
pub enum Command<'a> {
    Status,
    Capabilities,
    WorkspaceGet,
    SettingsGet,
    FontList,
    StartupGet,
    BackupList,
    MonitorList,
    FolderGet(u64, Option<&'a PageRequest>),
    OrganizePreview,
    SearchGet(u64, Option<&'a PageRequest>),
    PaneList,
    PaneGet(u64),
    ItemList(ItemFilter),
    Plan(PlanCommand<'a>),
}

macro_rules! commands {
    ($req:ident; $($name:literal => $args:ident, $command:expr;)+) => {
        pub const COMMANDS: &[&str] = &[$($name),+];

        pub fn arguments(command: &str) -> Option<Arguments> {
            match command {
                $($name => Some(Arguments::$args),)+
                _ => None,
            }
        }

        impl<'a> TryFrom<&'a Request> for Command<'a> {
            type Error = &'static str;

            fn try_from($req: &'a Request) -> Result<Self, Self::Error> {
                match $req.command.as_str() {
                    $($name => {
                        $req.validate_fields(Arguments::$args)?;
                        Ok($command)
                    },)+
                    _ => Err("unsupported command"),
                }
            }
        }
    };
}

fn pane(id: Option<&str>) -> Result<u64, &'static str> {
    id.and_then(crate::panel_id).ok_or("invalid panel ID")
}

commands! {
    req;
    "status" => Empty, Command::Status;
    "capabilities" => Empty, Command::Capabilities;
    "workspace.get" => Empty, Command::WorkspaceGet;
    "settings.get" => Empty, Command::SettingsGet;
    "font.list" => Empty, Command::FontList;
    "startup.get" => Empty, Command::StartupGet;
    "backup.list" => Empty, Command::BackupList;
    "monitor.list" => Empty, Command::MonitorList;
    "folder.get" => Folder, Command::FolderGet(pane(req.id.as_deref())?, req.folder_page.as_ref());
    "organize.preview" => Empty, Command::OrganizePreview;
    "search.get" => Search, Command::SearchGet(pane(req.id.as_deref())?, req.search_page.as_ref());
    "pane.list" => Empty, Command::PaneList;
    "pane.get" => Pane, Command::PaneGet(pane(req.id.as_deref())?);
    "item.list" => Items, Command::ItemList(match req.pane.as_deref() {
        Some(id) => ItemFilter::Pane(pane(Some(id))?),
        None if req.unassigned => ItemFilter::Unassigned,
        None => ItemFilter::All,
    });
    "plan.preview" => Preview, Command::Plan(PlanCommand::Preview(req.plan.as_ref().ok_or("missing plan")?));
    "plan.apply" => Apply, Command::Plan(PlanCommand::Apply(req.token.as_deref().ok_or("missing token")?));
    "request.get" => Receipt, Command::Plan(PlanCommand::Receipt(req.id.as_deref().ok_or("missing ID")?));
}
