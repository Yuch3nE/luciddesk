//! Shared native popup support for application and Explorer menu hosts.
mod edge;
mod frame;
pub mod session;
mod shell;
mod theme;

pub use frame::MenuFrame;
pub use shell::dispatch_shell_menu_message;
pub use theme::{ScopedTheme, apply as apply_theme, apply_scoped as apply_scoped_theme};
