//! Keep windows hidden until their native frame and content are ready.
#![expect(
    clippy::not_unsafe_ptr_arg_deref,
    reason = "HWND is an opaque Win32 handle passed by value, never a Rust pointer to dereference"
)]
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    rc::Rc,
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND, SetLastError},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GWL_EXSTYLE, GWLP_USERDATA,
        GetWindowLongPtrW, IDC_ARROW, IsIconic, IsWindowVisible, LoadCursorW, RegisterClassW,
        SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowLongPtrW, WINDOWPOS, WM_NCDESTROY,
        WM_WINDOWPOSCHANGING, WNDCLASSW, WS_EX_NOACTIVATE, WS_VISIBLE,
    },
};

type Handler = RefCell<Box<dyn FnMut(HWND, u32, usize, isize) -> Option<isize>>>;

/// A window whose first show and activation are explicitly controlled by the caller.
pub struct HiddenWindow {
    hwnd: HWND,
    handler: Rc<Handler>,
}

impl HiddenWindow {
    /// Create a window without a builder's implicit first show. The creator
    /// owns its lifetime and chooses when to show or activate it. Any
    /// `WS_VISIBLE` bit in the requested style is cleared before creation.
    ///
    /// # Errors
    /// Returns the operating system error if registration or creation fails.
    pub fn create(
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
        let title = windows_sys::wide(title);
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                name,
                title.as_ptr(),
                style & !WS_VISIBLE,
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
            // A zero return is normal when replacing the empty slot. Only
            // transfer this extra reference when the window accepts it.
            let pointer = Rc::into_raw(Rc::clone(&handler));
            SetLastError(0);
            if SetWindowLongPtrW(hwnd, GWLP_USERDATA, pointer as isize) == 0 {
                let error = GetLastError();
                if error != 0 {
                    drop(Rc::from_raw(pointer));
                    DestroyWindow(hwnd);
                    return Err(std::io::Error::from_raw_os_error(error.cast_signed()));
                }
            }
        }
        Ok(Self { hwnd, handler })
    }

    #[must_use]
    pub fn hwnd(&self) -> HWND {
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

/// Finish creating a non-text canvas built with temporary `WS_EX_NOACTIVATE`.
/// The builder shows windows before returning, so input services must not attach
/// until we can remove the unused IME context. Native text editors keep theirs.
///
/// # Safety
/// `hwnd` must be a live, non-text window owned by this thread.
pub unsafe fn prepare_canvas(hwnd: HWND) {
    unsafe {
        windows_sys::Win32::UI::Input::Ime::ImmAssociateContextEx(hwnd, std::ptr::null_mut(), 0);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & !(WS_EX_NOACTIVATE.cast_signed() as isize),
        );
    }
}

/// Cancel an implicit show in the window procedure until the host is ready.
/// Background notification windows pass false throughout their lifetime.
///
/// # Safety
/// For `WM_WINDOWPOSCHANGING` the caller must pass the message's live, writable
/// `WINDOWPOS` pointer in `lparam`, with no other references to that structure.
#[must_use]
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

/// Return whether a visible window can currently advance its animations.
#[must_use]
pub fn drawable(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_MESSAGE, IsWindow, SWP_FRAMECHANGED, SWP_NOZORDER, SendMessageW, WM_APP, WM_DESTROY,
        WM_NULL, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    #[test]
    fn explicit_visible_style_cannot_show_a_window_before_the_handler_is_ready() {
        let window = HiddenWindow::create(
            "Hidden popup",
            (24, 24),
            WS_POPUP | WS_VISIBLE,
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            null_mut(),
            |_, _, _, _| None,
        )
        .unwrap();
        assert_eq!(unsafe { IsWindowVisible(window.hwnd()) }, 0);
    }

    #[test]
    fn hidden_owner_dispatches_until_native_destruction() {
        let window = HiddenWindow::create(
            "Hidden owner test",
            (0, 0),
            0,
            0,
            HWND_MESSAGE,
            |_, msg, _, _| (msg == WM_APP).then_some(27),
        )
        .unwrap();
        let hwnd = window.hwnd();
        assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
        assert_eq!(unsafe { SendMessageW(hwnd, WM_APP, 0, 0) }, 27);
        assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
        drop(window);
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    }

    #[test]
    fn destroying_during_dispatch_releases_the_handler_once() {
        let owner = Rc::new(std::cell::Cell::new(false));
        let weak = Rc::downgrade(&owner);
        let window = HiddenWindow::create(
            "Destroy during dispatch",
            (0, 0),
            0,
            0,
            HWND_MESSAGE,
            move |hwnd, msg, _, _| {
                if msg != WM_APP {
                    return None;
                }
                owner.set(true);
                Some(unsafe { DestroyWindow(hwnd) } as isize)
            },
        )
        .unwrap();
        let hwnd = window.hwnd();
        assert_ne!(unsafe { SendMessageW(hwnd, WM_APP, 0, 0) }, 0);
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        assert!(weak.upgrade().unwrap().get());
        drop(window);
        assert!(weak.upgrade().is_none());
    }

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
