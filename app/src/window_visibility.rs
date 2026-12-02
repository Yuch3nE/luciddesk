//! Keep windows hidden until their native frame and content are ready.
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    rc::Rc,
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::HWND, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*,
};

type Handler = RefCell<Box<dyn FnMut(HWND, u32, usize, isize) -> Option<isize>>>;

/// A window whose first show and activation are explicitly controlled by the caller.
pub(crate) struct HiddenWindow {
    hwnd: HWND,
    handler: Rc<Handler>,
}

impl HiddenWindow {
    pub(crate) fn create(
        title: &str,
        size: (i32, i32),
        style: u32,
        ex_style: u32,
        owner: HWND,
        handler: impl FnMut(HWND, u32, usize, isize) -> Option<isize> + 'static,
    ) -> std::io::Result<Self> {
        static CLASS: OnceLock<u16> = OnceLock::new();
        let name = windows_sys::w!("LucidDesk.HiddenWindow");
        let instance = unsafe { GetModuleHandleW(null()) };
        let atom = *CLASS.get_or_init(|| unsafe {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(hidden_window_proc),
                hInstance: instance,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                lpszClassName: name,
                ..Default::default()
            })
        });
        if atom == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                name,
                title.as_ptr(),
                style,
                0,
                0,
                size.0,
                size.1,
                owner,
                null_mut(),
                instance,
                null(),
            )
        };
        if hwnd.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let handler: Rc<Handler> = Rc::new(RefCell::new(Box::new(handler)));
        unsafe {
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                Rc::into_raw(Rc::clone(&handler)) as isize,
            );
        }
        Ok(Self { hwnd, handler })
    }

    pub(crate) fn hwnd(&self) -> HWND {
        self.hwnd
    }
}

impl Drop for HiddenWindow {
    fn drop(&mut self) {
        unsafe {
            if GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) == Rc::as_ptr(&self.handler) as isize {
                DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn hidden_window_proc(
    hwnd: HWND,
    message: u32,
    wp: usize,
    lp: isize,
) -> isize {
    unsafe {
        let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Handler;
        if !pointer.is_null() {
            // WM_CLOSE can destroy the HWND and release its owner during dispatch.
            Rc::increment_strong_count(pointer);
            let state = Rc::from_raw(pointer);
            let result = state
                .try_borrow_mut()
                .ok()
                .and_then(|mut handler| handler(hwnd, message, wp, lp));
            if message == WM_NCDESTROY {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Rc::from_raw(pointer));
            }
            if let Some(value) = result {
                return value;
            }
        }
        DefWindowProcW(hwnd, message, wp, lp)
    }
}

/// Finish creating a non-text canvas built with temporary WS_EX_NOACTIVATE.
/// The builder shows windows before returning, so input services must not attach
/// until we can remove the unused IME context. Native text editors keep theirs.
pub unsafe fn prepare_canvas(hwnd: windows_sys::Win32::Foundation::HWND) {
    unsafe {
        windows_sys::Win32::UI::Input::Ime::ImmAssociateContextEx(hwnd, std::ptr::null_mut(), 0);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & !(WS_EX_NOACTIVATE as isize),
        );
    }
}

// windows-window::create unconditionally calls ShowWindow before returning.
// Handle this in the window procedure, before Windows commits visibility.
// Background notification windows pass false throughout their lifetime.
pub unsafe fn defer_show(message: u32, lparam: isize, prepared: bool) -> bool {
    if message != WM_WINDOWPOSCHANGING || prepared {
        return false;
    }
    unsafe {
        let position = &mut *(lparam as *mut WINDOWPOS);
        position.flags = (position.flags & !SWP_SHOWWINDOW) | SWP_NOACTIVATE;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_gate_preserves_placement_and_allows_prepared_show() {
        let mut position = WINDOWPOS {
            x: 120,
            y: 80,
            flags: SWP_SHOWWINDOW | SWP_FRAMECHANGED | SWP_NOZORDER,
            ..Default::default()
        };
        let pointer = &raw mut position as isize;
        assert!(!unsafe { defer_show(WM_NULL, 0, false) });
        assert!(!unsafe { defer_show(WM_WINDOWPOSCHANGING, pointer, true) });
        assert_ne!(position.flags & SWP_SHOWWINDOW, 0);
        assert!(unsafe { defer_show(WM_WINDOWPOSCHANGING, pointer, false) });
        assert_eq!(
            position.flags,
            SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE
        );
        assert_eq!((position.x, position.y), (120, 80));
    }

    #[test]
    fn builder_auto_show_never_makes_background_window_visible() {
        let attempted = std::rc::Rc::new(std::cell::Cell::new(false));
        let observed = attempted.clone();
        let window = windows_window::Window::new("LucidDesk visibility test")
            .size(1, 1)
            .style(WS_POPUP)
            .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
            .on_message(move |_, message, _, lp| {
                if unsafe { defer_show(message, lp, false) } {
                    observed.set(true);
                    return Some(0);
                }
                // Do not leave WM_QUIT in this test thread's queue.
                (message == WM_DESTROY).then_some(0)
            })
            .create()
            .unwrap();
        assert!(attempted.get());
        assert_eq!(unsafe { IsWindowVisible(window.hwnd().cast()) }, 0);
    }
}
