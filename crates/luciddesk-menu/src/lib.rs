//! Native popup theming and Shell message forwarding for classic menus.
mod frame;
mod shell;
mod theme;

pub use frame::MenuFrame;
pub use shell::{MenuMessages, initialize_submenu};
pub use theme::{ScopedTheme, apply_scoped as apply_scoped_theme};
