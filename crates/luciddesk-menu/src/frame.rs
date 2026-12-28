//! Native popup adjustments scoped to the thread and the menu's lifetime.
use super::theme::{self, Mode, ScopedTheme};
use std::{
    cell::{Cell, RefCell},
    ptr::null_mut,
    rc::{Rc, Weak},
};
use windows::Win32::Foundation as Win;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    System::Threading::GetCurrentThreadId,
    UI::{
        HiDpi::GetDpiForWindow,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            CallNextHookEx, GCW_ATOM, GetClassLongPtrW, HCBT_CREATEWND, HHOOK, SWP_NOMOVE,
            SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowsHookExW, UnhookWindowsHookEx, WH_CBT, WINDOWPOS,
            WM_ERASEBKGND, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCPAINT, WM_PAINT,
            WM_PRINT, WM_PRINTCLIENT, WM_WINDOWPOSCHANGED, WM_WINDOWPOSCHANGING,
        },
    },
};

thread_local! {
    // The guard owns the hook and frame. A CBT callback may reenter the menu
    // loop, so it upgrades the reference before calling into User32.
    static ACTIVE: RefCell<Weak<FrameState>> = const { RefCell::new(Weak::new()) };
}

struct Popup {
    hwnd: HWND,
    frame: Weak<FrameState>,
    work: Option<RECT>,
    padding: Cell<i32>,
    adjusted_height: Cell<i32>,
}

struct FrameState {
    padding: i32,
    work: RECT,
    mode: Option<Mode>,
    // Track the root and any cascades until each subclass is detached.
    popups: RefCell<Vec<Rc<Popup>>>,
}

pub struct MenuFrame {
    hook: HHOOK,
    state: Rc<FrameState>,
}

impl MenuFrame {
    /// Reuse the preference read before Shell enumerated commands. Reapply it
    /// at popup creation without activating `WinRT` inside the CBT callback.
    pub fn install(
        owner: Win::HWND,
        point: Win::POINT,
        theme: Option<&ScopedTheme>,
    ) -> Option<Self> {
        if ACTIVE.with_borrow(|active| active.strong_count() != 0) {
            return None;
        }
        let owner = owner.0;
        let point = POINT {
            x: point.x,
            y: point.y,
        };
        let mut monitor = MONITORINFO {
            cbSize: u32::try_from(size_of::<MONITORINFO>()).ok()?,
            ..Default::default()
        };
        unsafe {
            if GetMonitorInfoW(
                MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST),
                &raw mut monitor,
            ) == 0
            {
                return None;
            }
        }
        let state = Rc::new(FrameState {
            work: monitor.rcWork,
            padding: unsafe { ((3 * GetDpiForWindow(owner).max(96) + 48) / 96).cast_signed() },
            mode: theme.map(|scope| scope.mode),
            popups: RefCell::new(Vec::new()),
        });
        let hook =
            unsafe { SetWindowsHookExW(WH_CBT, Some(created), null_mut(), GetCurrentThreadId()) };
        if hook.is_null() {
            return None;
        }
        ACTIVE.set(Rc::downgrade(&state));
        Some(Self { hook, state })
    }
}

unsafe extern "system" fn created(code: i32, wp: usize, lp: isize) -> isize {
    unsafe {
        if code == HCBT_CREATEWND.cast_signed()
            && let Some(state) = ACTIVE
                .try_with(|slot| slot.borrow().upgrade())
                .ok()
                .flatten()
        {
            let hwnd = wp as HWND;
            if GetClassLongPtrW(hwnd, GCW_ATOM) == 32768 {
                // Theme every popup, while only the root receives extra spacing.
                let root = state.popups.borrow().is_empty();
                let popup = Rc::new(Popup {
                    hwnd,
                    frame: Rc::downgrade(&state),
                    work: root.then_some(state.work),
                    padding: Cell::new(if root { state.padding } else { 0 }),
                    adjusted_height: Cell::new(0),
                });
                // The registration owns a reference. Its address also identifies
                // exactly this registration, even when a window handle is reused.
                let registered = Rc::into_raw(Rc::clone(&popup));
                if SetWindowSubclass(hwnd, Some(frame), registered as usize, registered as usize)
                    == 0
                {
                    drop(Rc::from_raw(registered));
                } else {
                    state.popups.borrow_mut().push(popup);
                    if let Some(mode) = state.mode {
                        mode.popup_created(hwnd, root);
                    }
                }
            }
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }
}

unsafe extern "system" fn frame(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    data: usize,
) -> isize {
    unsafe {
        let registered = data as *const Popup;
        Rc::increment_strong_count(registered);
        let popup = Rc::from_raw(registered);
        if msg == WM_NCDESTROY {
            detach_popup(hwnd, registered);
            if let Some(state) = popup.frame.upgrade() {
                state
                    .popups
                    .borrow_mut()
                    .retain(|entry| !Rc::ptr_eq(entry, &popup));
            }
            return DefSubclassProc(hwnd, msg, wp, lp);
        }
        if msg == WM_WINDOWPOSCHANGING
            && lp != 0
            && let Some(work) = popup.work
        {
            let pos = &mut *(lp as *mut WINDOWPOS);
            let pad = popup.padding.get();
            if pos.flags & SWP_NOSIZE == 0 && pos.cy > 0 && pos.cy != popup.adjusted_height.get() {
                let height = pos.cy.saturating_add(pad * 2);
                // Full-height/scrolling menus keep the system frame. Do not
                // shrink their client area or hide their scrolling arrows.
                if height <= work.bottom - work.top {
                    pos.cy = height;
                } else {
                    popup.padding.set(0);
                }
                popup.adjusted_height.set(pos.cy);
            }
            // User32 sizes the popup first, then positions it in a separate
            // SWP_NOSIZE call. Clamp that move using the enlarged window height.
            if pos.flags & SWP_NOMOVE == 0 && popup.adjusted_height.get() > 0 {
                let height = popup.adjusted_height.get();
                if height <= work.bottom - work.top {
                    pos.y = pos.y.clamp(work.top, work.bottom - height);
                }
            }
        }
        let painted = matches!(
            msg,
            WM_NCPAINT | WM_NCACTIVATE | WM_ERASEBKGND | WM_PAINT | WM_PRINT | WM_PRINTCLIENT
        );
        let shown = msg == WM_WINDOWPOSCHANGED
            && lp != 0
            && (*(lp as *const WINDOWPOS)).flags & SWP_SHOWWINDOW != 0;
        let mode = if painted || shown {
            popup.frame.upgrade().and_then(|state| state.mode)
        } else {
            None
        };
        if shown && mode == Some(Mode::Dark) {
            theme::dark_frame_fallback(hwnd);
        }
        let _paint_theme = mode
            .filter(|_| painted)
            .and_then(|mode| mode.popup_paint(hwnd));
        let result = DefSubclassProc(hwnd, msg, wp, lp);
        if msg == WM_NCCALCSIZE && lp != 0 {
            // RECT is also the first field of NCCALCSIZE_PARAMS (wParam != 0).
            let rect = &mut *(lp as *mut RECT);
            let pad = popup.padding.get();
            if rect.bottom - rect.top > pad * 2 {
                rect.top += pad;
                rect.bottom -= pad;
            }
        }
        result
    }
}

unsafe fn detach_popup(hwnd: HWND, registered: *const Popup) {
    unsafe {
        if RemoveWindowSubclass(hwnd, Some(frame), registered as usize) != 0 {
            drop(Rc::from_raw(registered));
        }
    }
}

impl Drop for MenuFrame {
    fn drop(&mut self) {
        unsafe {
            let _ = ACTIVE.try_with(RefCell::take);
            UnhookWindowsHookEx(self.hook);
            let popups = std::mem::take(&mut *self.state.popups.borrow_mut());
            for popup in popups {
                detach_popup(popup.hwnd, Rc::as_ptr(&popup));
            }
        }
    }
}
