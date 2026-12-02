//! Display enumeration and application error reporting.
pub mod composition;
pub mod control_style;
pub mod controls;
mod monitors;
mod message;
pub use monitors::{MonitorDescriptor, PixelRect, enumerate_monitors};
pub use message::{
    ConfirmDetail, MessageKind, ProgressDialogEvent, ProgressDialogNote, ProgressDialogState, ProgressStatusTone,
    confirm_action, confirm_details, confirm_message, message_backdrop, message_is_dark, set_message_backdrop,
    set_message_font, set_message_labels, set_message_theme, show_message, show_message_with_details,
    show_progress_dialog,
};

pub fn show_error(error: &str) {
    show_message(0, "LucidDesk", error, MessageKind::Error);
}
