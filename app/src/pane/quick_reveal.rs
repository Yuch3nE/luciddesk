//! Reveal panes once without changing the saved topmost preference.
use super::window::raise_once;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Shared by the tray and the optional global shortcut. Release the app borrow
/// before changing window order, because native calls can dispatch messages.
pub(super) fn show_all(state: &std::rc::Rc<std::cell::RefCell<super::PaneApp>>) {
    luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Info, "pane.desktop_state",
        "show_all requested; app_desktop_hidden={}", super::desktop_toggle::hidden());
    match super::desktop_toggle::restore(state) {
        Err(error) => luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Error, "desktop.visibility", "Reveal restore: {}", crate::error_report::diagnostic(&error)),
        Ok(_) => {}
    }
    let mut windows = {
        let app = state.borrow();
        let mut windows = app.monitors.windows();
        windows.extend(app.views.iter().map(|v| v.window.hwnd().cast()));
        windows
    };
    // Each raise moves a pane to the front of its band. Raise back to front
    // so overlapping panes keep their current order instead of creation order.
    if windows.len() > 1 && let Some(order) = super::window::window_order() {
        windows.sort_by_cached_key(|&hwnd| std::cmp::Reverse(order.rank(hwnd).unwrap_or(usize::MAX)));
    }
    // Explicit reveal changes stacking, not the active window. In particular,
    // do not activate a Shell-owned pane before the user's next Show Desktop.
    let foreground = unsafe { GetForegroundWindow() };
    for hwnd in windows { raise_once(hwnd); }
    luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Info, "pane.desktop_state",
        "show_all no-activate; foreground_before={foreground:?} foreground_after={:?}",
        unsafe { GetForegroundWindow() });
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::window::native_topmost;
    #[test]
    fn reveal_preserves_topmost_and_allows_other_windows_to_cover_it() {
        let make = || windows_window::Window::new("LucidDesk reveal test")
            .size(100, 100).style(WS_POPUP).ex_style(WS_EX_TOOLWINDOW)
            .create().unwrap();
        let pane = make();
        let other = make();
        let hwnd = pane.hwnd().cast();
        let other_hwnd = other.hwnd().cast();
        super::super::window::set_layer(hwnd, false);
        raise_once(hwnd);
        assert!(!native_topmost(hwnd));
        unsafe {
            // A temporary promotion must not survive a reveal on an unowned pane.
            assert_ne!(SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE), 0);
            assert!(native_topmost(hwnd) && !super::super::window::is_pinned(hwnd));
            raise_once(hwnd);
            assert!(!native_topmost(hwnd));
            ShowWindow(other_hwnd, SW_SHOWNOACTIVATE);
            SetWindowPos(other_hwnd, HWND_TOP, 0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let mut next = GetWindow(other_hwnd, GW_HWNDNEXT);
            while !next.is_null() && next != hwnd { next = GetWindow(next, GW_HWNDNEXT); }
            assert_eq!(next, hwnd, "another ordinary window can cover the revealed pane");
        }
        raise_once(hwnd);
        assert!(!native_topmost(hwnd));
        unsafe {
            let mut next = GetWindow(hwnd, GW_HWNDNEXT);
            while !next.is_null() && next != other_hwnd { next = GetWindow(next, GW_HWNDNEXT); }
            assert_eq!(next, other_hwnd, "explicit reveal must actually rise above an ordinary window");
        }
        super::super::window::set_layer(hwnd, true);
        raise_once(hwnd);
        assert!(native_topmost(hwnd));
        super::super::window::set_layer(hwnd, false);
    }
}
