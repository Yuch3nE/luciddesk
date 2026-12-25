pub(super) fn pump_messages() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, PostQuitMessage, TranslateMessage, WM_QUIT,
    };
    unsafe {
        let mut message = MSG::default();
        // Paint/animation producers may keep the queue nonempty. Yield to popup
        // lifetime checks even under continuous input or render activity.
        for _ in 0..32 {
            if PeekMessageW(&raw mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) == 0 {
                break;
            }
            if message.message == WM_QUIT {
                PostQuitMessage(message.wParam as i32);
                return false;
            }
            TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
    true
}
