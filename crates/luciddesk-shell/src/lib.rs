//! Windows Shell enumeration, file operations, and UI integration.
mod activation;
mod apartment;
mod desktop;
mod drag_image;
mod error;
mod file_command;
mod folder_menu;
mod modern_menu;
mod namespace;
mod native_layout;
mod native_menu;
mod notification;
mod rename;

pub use activation::{drag_shell_identities, open_shell_identity};
pub use apartment::ShellApartment;
pub use desktop::desktop_icons_hidden;
pub use drag_image::FileDragImage;
pub use luciddesk_core::ShellIdentity;
pub use error::ShellError;
pub use file_command::{
    ClassicMenuAction, FileCommand, FileDrag, copy_to_folder, drag_file_items, flush_file_clipboard,
    clear_file_menu_busy_cursor, invoke_file_commands, invoke_menu_clipboard, paste_into_folder, show_classic_on_sta,
    show_file_items_menu, show_local_classic_menu, show_more_options, try_show_explorer_menu,
};
pub use folder_menu::{FolderMenuResult, show_folder_menu, show_folder_menu_on_sta};
pub use modern_menu::{
    MenuBitmap, ModernContextMenu, ModernMenuAction, ModernMenuItem, ModernMenuOptions, ModernMenuSession,
    QuickAction, QuickActionKind,
};
pub use namespace::{
    ShellAttributes, ShellEntry, enumerate_desktop_source, enumerate_folder,
    enumerate_managed_desktop_source, local_app_data_path,
};
pub use native_layout::{
    NativeDesktopError, NativeDesktopReader, NativeDesktopRevision, NativeDesktopSnapshot,
    native_desktop_snapshot,
};
#[cfg(feature = "desktop-menu-diagnostics")]
#[doc(hidden)]
pub use native_menu::selection as desktop_menu_diagnostics;
pub use native_menu::{PeekError, peek_desktop_item_with_check};
pub use notification::DesktopChangeSubscription;
pub use rename::{CommittedRename, RenameError, commit_shell_rename, rename_shell_identity};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod menu_theme_tests;
