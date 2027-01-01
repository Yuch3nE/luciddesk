//! Shared LucidDesk controls, compound layouts, native editors and dialogs.
//! Hosts bind actions and implement [`controls::Canvas`]. The built-in dialogs
//! provide their own canvas and window procedure.
pub mod components;
pub mod control_style;
pub mod controls;
pub mod dialogs;
pub mod icon_font;
pub mod input;
pub mod native_edit;
pub mod tooltip;

/// Byte count for Win32 structure headers and DWM attributes.
fn native_size<T>() -> u32 {
    u32::try_from(size_of::<T>()).expect("Win32 structure size fits in a DWORD")
}

#[cfg(test)]
mod native_tests;
