//! A Shell UI object requires a flat selection. For files in multiple folders,
//! offer only operations supported by the entire selection.
use super::{commands::shell_menu_command_offset, popup::PopupOwner};
use crate::{
    FileCommand, ItemMenuAction, ShellIdentity,
    file_command::{invoke_file_commands, shell_items},
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, HWND, POINT},
        System::SystemServices::{SFGAO_CANCOPY, SFGAO_CANDELETE, SFGAO_CANMOVE},
        UI::{
            Shell::SIATTRIBFLAGS_AND,
            WindowsAndMessaging::{AppendMenuW, HMENU, MF_STRING},
        },
    },
    core::{HSTRING, Result},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BatchMenuLabels<'a> {
    pub cut: &'a str,
    pub copy: &'a str,
    pub delete: &'a str,
}

/// A shared file menu needs a single filesystem parent. Leave namespace
/// selections to Shell, which also understands virtual folders.
pub fn selection_spans_folders(items: &[ShellIdentity]) -> bool {
    let Some(parent) = items
        .first()
        .and_then(ShellIdentity::file_system_path)
        .and_then(|p| p.parent())
    else {
        return false;
    };
    let mut mixed = false;
    for item in &items[1..] {
        let Some(other) = item.file_system_path().and_then(|p| p.parent()) else {
            return false;
        };
        mixed |= other != parent;
    }
    mixed
}

fn populate(
    menu: HMENU,
    selected: &[ShellIdentity],
    labels: BatchMenuLabels<'_>,
) -> Result<Vec<FileCommand>> {
    let array = shell_items(selected)?;
    let capabilities = unsafe {
        array.GetAttributes(
            SIATTRIBFLAGS_AND,
            SFGAO_CANCOPY | SFGAO_CANMOVE | SFGAO_CANDELETE,
        )?
    };
    let mut commands = Vec::new();
    for (flag, command, label) in [
        (SFGAO_CANMOVE, FileCommand::Cut, labels.cut),
        (SFGAO_CANCOPY, FileCommand::Copy, labels.copy),
        (SFGAO_CANDELETE, FileCommand::Delete, labels.delete),
    ] {
        if capabilities.contains(flag) {
            commands.push(command);
            unsafe { AppendMenuW(menu, MF_STRING, commands.len(), &HSTRING::from(label))? };
        }
    }
    if commands.is_empty() {
        return Err(E_FAIL.into());
    }
    Ok(commands)
}

pub(crate) fn show(
    popup: &mut PopupOwner,
    selected: &[ShellIdentity],
    labels: BatchMenuLabels<'_>,
    ready: impl FnOnce(HWND) -> Result<Option<POINT>>,
) -> Result<ItemMenuAction> {
    let menu = windows::checked::create_popup_menu()?;
    let commands = populate(*menu, selected, labels)?;
    let Some((chosen, _)) = popup.track(*menu, None, ready)? else {
        return Ok(ItemMenuAction::None);
    };
    let Some(command) = shell_menu_command_offset(chosen).and_then(|i| commands.get(i)) else {
        return Ok(ItemMenuAction::None);
    };
    if *command == FileCommand::Delete {
        return Ok(if invoke_file_commands(popup.pane, selected, *command)? {
            ItemMenuAction::Deleted
        } else {
            ItemMenuAction::None
        });
    }
    Ok(ItemMenuAction::Clipboard(*command))
}
