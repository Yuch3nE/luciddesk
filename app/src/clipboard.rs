//! Copies Unicode text to the Windows clipboard.
pub fn copy(owner: isize, text: &str) -> windows::core::Result<()> {
    windows::checked::copy_text(windows::Win32::Foundation::HWND(owner as _), text)
}
