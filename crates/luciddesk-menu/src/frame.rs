//! Native popup adjustments scoped to the thread and the menu's lifetime.
use super::theme::{self, Mode, ScopedTheme};
use std::{
    cell::{Cell, RefCell},
    ptr::null_mut,
    rc::{Rc, Weak},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, HDC, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    },
    System::Threading::GetCurrentThreadId,
    UI::{
        HiDpi::GetDpiForWindow,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

thread_local! { static ACTIVE: Cell<*const FrameState> = const { Cell::new(std::ptr::null()) }; }

struct Popup {
    hwnd: HWND,
    frame: Weak<FrameState>,
    work: Option<RECT>,
    padding: Cell<i32>,
    adjusted_height: Cell<i32>,
    first_paint: super::edge::FirstPaint,
}

struct FrameState {
    padding: i32,
    work: Option<RECT>,
    theme_owner: HWND,
    mode: Option<Mode>,
    repair_edge: bool,
    saw_popup: Cell<bool>,
    // Explorer can replace a popup or show several during one invocation.
    popups: RefCell<Vec<Rc<Popup>>>,
    theme: RefCell<Option<ScopedTheme>>,
}

impl FrameState {
    fn dark(&self) -> Option<bool> {
        self.theme
            .borrow()
            .as_ref()
            .map(|scope| scope.mode == Mode::Dark)
    }

    fn release_theme_if_idle(&self) {
        if self.popups.borrow().is_empty() {
            let theme = self.theme.borrow_mut().take();
            drop(theme);
        }
    }
}

pub struct MenuFrame {
    hook: HHOOK,
    state: *const FrameState,
}

impl MenuFrame {
    pub fn install(owner: HWND, point: POINT) -> Option<Self> {
        Self::install_for_mode(owner, point, theme::system_mode())
    }

    /// Reuse the preference read before Shell enumerated commands. Reapply it
    /// at popup creation without activating `WinRT` inside the CBT callback.
    pub fn install_with_theme(
        owner: HWND,
        point: POINT,
        theme: Option<&ScopedTheme>,
    ) -> Option<Self> {
        Self::install_for_mode(owner, point, theme.map(|scope| scope.mode))
    }

    fn install_for_mode(owner: HWND, point: POINT, mode: Option<Mode>) -> Option<Self> {
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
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
        Self::install_hook(FrameState {
            work: Some(monitor.rcWork),
            padding: unsafe { ((3 * GetDpiForWindow(owner).max(96) + 48) / 96) as i32 },
            theme_owner: owner,
            mode,
            repair_edge: false,
            saw_popup: Cell::new(false),
            popups: RefCell::new(Vec::new()),
            theme: RefCell::new(None),
        })
    }

    /// Observe a classic popup created internally by a native Shell view.
    pub fn follow_system_theme(owner: HWND) -> Option<Self> {
        Self::install_hook(FrameState {
            work: None,
            padding: 0,
            theme_owner: owner,
            mode: theme::system_mode(),
            repair_edge: true,
            saw_popup: Cell::new(false),
            popups: RefCell::new(Vec::new()),
            theme: RefCell::new(None),
        })
    }

    /// Whether a native classic popup was created during this hook's lifetime.
    pub fn saw_popup(&self) -> bool {
        unsafe { (*self.state).saw_popup.get() }
    }

    fn install_hook(state: FrameState) -> Option<Self> {
        if ACTIVE.get().is_null() {
            let hook = unsafe {
                SetWindowsHookExW(WH_CBT, Some(created), null_mut(), GetCurrentThreadId())
            };
            if !hook.is_null() {
                let state = Rc::into_raw(Rc::new(state));
                ACTIVE.set(state);
                return Some(Self { hook, state });
            }
        }
        None
    }
}

unsafe extern "system" fn created(code: i32, wp: usize, lp: isize) -> isize {
    unsafe {
        let pointer = ACTIVE.get();
        if code == HCBT_CREATEWND as i32 && !pointer.is_null() {
            let hwnd = wp as HWND;
            // The system popup class atom, scoped to this thread and popup loop.
            if GetClassLongPtrW(hwnd, GCW_ATOM) == 32768 {
                Rc::increment_strong_count(pointer);
                let state = Rc::from_raw(pointer);
                state.saw_popup.set(true);
                // Theme every popup, while only the root receives extra spacing.
                let root = state.popups.borrow().is_empty();
                let popup = Rc::new(Popup {
                    hwnd,
                    frame: Rc::downgrade(&state),
                    work: if root { state.work } else { None },
                    padding: Cell::new(if root { state.padding } else { 0 }),
                    adjusted_height: Cell::new(0),
                    first_paint: super::edge::FirstPaint::default(),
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
                    if root && state.theme.borrow().is_none() {
                        let theme = state
                            .mode
                            .and_then(|mode| mode.apply_scoped(state.theme_owner));
                        if !state.popups.borrow().is_empty() {
                            *state.theme.borrow_mut() = theme;
                        }
                    }
                    if let Some(dark) = state.dark() {
                        theme::set_popup_theme(hwnd, dark);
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
            let state = popup.frame.upgrade();
            if let Some(state) = &state {
                state
                    .popups
                    .borrow_mut()
                    .retain(|entry| !Rc::ptr_eq(entry, &popup));
            }
            let result = DefSubclassProc(hwnd, msg, wp, lp);
            if let Some(state) = state {
                state.release_theme_if_idle();
            }
            return result;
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
                    if pos.flags & SWP_NOMOVE == 0 {
                        pos.y = pos.y.clamp(work.top, work.bottom - height);
                    }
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
        let state = popup.frame.upgrade();
        let dark = state
            .as_ref()
            .is_some_and(|state| state.dark() == Some(true));
        let repair_edge = dark && state.is_some_and(|state| state.repair_edge);
        let showing = matches!(msg, WM_WINDOWPOSCHANGING | WM_WINDOWPOSCHANGED)
            && lp != 0
            && (*(lp as *const WINDOWPOS)).flags & SWP_SHOWWINDOW != 0;
        let shown = showing && msg == WM_WINDOWPOSCHANGED;
        if dark && shown {
            theme::dark_frame_fallback(hwnd);
        }
        if repair_edge {
            if msg == WM_TIMER && wp == super::edge::REVEAL_TIMER {
                popup.first_paint.check(hwnd);
                return 0;
            }
            if (msg == WM_SHOWWINDOW && wp != 0) || (showing && msg == WM_WINDOWPOSCHANGING) {
                popup.first_paint.begin(hwnd);
            }
        }
        let dark_paint = dark
            && matches!(
                msg,
                WM_NCPAINT | WM_NCACTIVATE | WM_ERASEBKGND | WM_PAINT | WM_PRINT | WM_PRINTCLIENT
            );
        let _paint_theme = dark_paint.then(|| theme::dark_popup_paint(hwnd)).flatten();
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
        if repair_edge {
            const WHOLE_WINDOW: isize = (PRF_CLIENT | PRF_NONCLIENT) as isize;
            // The opening animation can consume the WM_PRINT buffer before
            // any queued work runs. Finish the edge in the surface just drawn.
            if msg == WM_PRINT && lp & WHOLE_WINDOW == WHOLE_WINDOW {
                if lp & PRF_CHECKVISIBLE as isize == 0 || IsWindowVisible(hwnd) != 0 {
                    super::edge::repaint_buffer(hwnd, wp as HDC);
                }
            } else if matches!(msg, WM_NCPAINT | WM_NCACTIVATE | WM_PAINT) || shown {
                let ready = super::edge::repaint_window(hwnd);
                if msg == WM_PAINT {
                    popup.first_paint.after_paint(hwnd, ready);
                }
            }
        }
        result
    }
}

unsafe fn detach_popup(hwnd: HWND, registered: *const Popup) {
    unsafe {
        if RemoveWindowSubclass(hwnd, Some(frame), registered as usize) != 0 {
            (*registered).first_paint.release(hwnd);
            drop(Rc::from_raw(registered));
        }
    }
}

impl Drop for MenuFrame {
    fn drop(&mut self) {
        unsafe {
            ACTIVE.set(std::ptr::null());
            UnhookWindowsHookEx(self.hook);
            let state = Rc::from_raw(self.state);
            let popups = std::mem::take(&mut *state.popups.borrow_mut());
            for popup in popups {
                detach_popup(popup.hwnd, Rc::as_ptr(&popup));
            }
            state.release_theme_if_idle();
        }
    }
}
