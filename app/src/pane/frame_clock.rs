//! Keep the application message IDs local to the host.
use windows_sys::Win32::UI::WindowsAndMessaging::WM_APP;

const FRAME: u32 = WM_APP + 215;
const CLOCK_FAILED: u32 = WM_APP + 216;
pub(super) type FrameTimer<const ID: usize> =
    luciddesk_window::frame_clock::FrameTimer<ID, FRAME, CLOCK_FAILED>;
