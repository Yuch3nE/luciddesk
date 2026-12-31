//! Display enumeration and application error reporting.
pub mod composition;
pub mod control_style;
pub mod controls;
pub mod icon_font;
pub mod interop;
mod monitors;
mod message;
pub use monitors::{MonitorDescriptor, PixelRect, PlacementScreen, enumerate_monitors};
pub use message::{
    ConfirmDetail, MessageKind, ProgressDialogEvent, ProgressDialogNote, ProgressDialogState, ProgressNoteTone,
    ProgressStatusTone, confirm_action, confirm_details, confirm_message, message_backdrop, message_is_dark,
    set_message_backdrop, set_message_font, set_message_labels, set_message_theme, show_message,
    show_message_with_details, show_progress_dialog, show_release_notes,
};
