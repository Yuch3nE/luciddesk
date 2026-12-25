//! Native popup theming and Shell message forwarding for classic menus.
mod edge;
mod frame;
mod shell;
mod theme;

pub use frame::MenuFrame;
pub use shell::dispatch_shell_menu_message;
pub use theme::{ScopedTheme, apply as apply_theme, apply_scoped as apply_scoped_theme};
