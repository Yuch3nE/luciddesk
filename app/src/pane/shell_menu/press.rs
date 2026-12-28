//! At most one button-down prediction on the pane UI thread. The actual
//! context-menu message still decides the selection and whether to show a menu.
use super::{COMPACT_MENU, MENUS, ShellIdentity, item_kind, session};
use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        KillTimer, SetTimer, WM_CANCELMODE, WM_CAPTURECHANGED, WM_CONTEXTMENU, WM_DESTROY,
        WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEWHEEL,
        WM_NCLBUTTONDOWN, WM_NCRBUTTONDOWN, WM_RBUTTONDOWN, WM_SHOWWINDOW, WM_SYSKEYDOWN, WM_TIMER,
        WM_XBUTTONDOWN,
    },
};

pub(in crate::pane) use session::Prepared;
const EXPIRE: usize = 0x4c50_4d50;
const HOVER: usize = 0x4c50_4d48;
const HOVER_DELAY: Duration = Duration::from_millis(60);
const HINT_INTERVAL: Duration = Duration::from_secs(45);

#[derive(Clone, Copy)]
struct Hint {
    owner: HWND,
    started: Instant,
}

thread_local! {
    static PRESS: RefCell<Option<Prepared>> = const { RefCell::new(None) };
    static HINT: Cell<Option<Hint>> = const { Cell::new(None) };
    static LAST_HINT: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn cancel_hint() {
    if let Some(hint) = HINT.take() {
        unsafe { KillTimer(hint.owner, HOVER) };
    }
}

fn can_hint() -> bool {
    (!COMPACT_MENU.get() || super::extended_requested())
        && !MENUS.with_borrow(|menus| menus.running)
        && PRESS.with_borrow(Option::is_none)
        && !session::has_worker()
        && LAST_HINT
            .get()
            .is_none_or(|last| last.elapsed() >= HINT_INTERVAL)
}

// Only a real pointer transition can schedule this one-shot timer. No Shell
// identity crosses the boundary until the user actually presses the button.
pub(in crate::pane) fn hover(owner: HWND, on_item: bool, keys: usize) {
    use windows_sys::Win32::System::SystemServices::{MK_LBUTTON, MK_MBUTTON, MK_RBUTTON};
    cancel_hint();
    if on_item
        && keys as u32 & (MK_LBUTTON | MK_MBUTTON | MK_RBUTTON) == 0
        && can_hint()
        && unsafe { SetTimer(owner, HOVER, HOVER_DELAY.as_millis() as u32, None) } != 0
    {
        HINT.set(Some(Hint {
            owner,
            started: Instant::now(),
        }));
    }
}

fn take() -> Option<Prepared> {
    let prepared = PRESS.take()?;
    unsafe { KillTimer(prepared.owner.hwnd(), EXPIRE) };
    Some(prepared)
}

pub(in crate::pane) fn begin(
    owner: HWND,
    items: Vec<ShellIdentity>,
    allow_rename: bool,
    theme: luciddesk_core::PanelTheme,
) {
    if MENUS.with_borrow(|menus| menus.running) {
        return;
    }
    // A release outside the pane may never reach it. Don't capture the mouse
    // or leave the host waiting indefinitely in that case.
    let kind = item_kind(&items, allow_rename, super::extended_requested(), theme);
    let Some(prepared) = session::prepare(owner, items.into(), kind) else {
        return;
    };
    if unsafe { SetTimer(owner, EXPIRE, session::PRESS_LIMIT.as_millis() as u32, None) } != 0 {
        PRESS.replace(Some(prepared));
    }
}

pub(in crate::pane) fn claim(owner: HWND, position: isize) -> Option<Prepared> {
    take().filter(|p| position != -1 && p.owner.hwnd() == owner)
}

pub(super) fn button_down(message: u32) -> bool {
    matches!(
        message,
        WM_LBUTTONDOWN
            | WM_MBUTTONDOWN
            | WM_RBUTTONDOWN
            | WM_XBUTTONDOWN
            | WM_NCLBUTTONDOWN
            | WM_NCRBUTTONDOWN
    )
}

pub(in crate::pane) fn observe(hwnd: HWND, message: u32, wparam: usize) {
    use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
    let pressed = button_down(message);
    let cancelled = matches!(
        message,
        WM_CANCELMODE
            | WM_CAPTURECHANGED
            | WM_KILLFOCUS
            | WM_DESTROY
            | WM_KEYDOWN
            | WM_SYSKEYDOWN
            | WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL
    ) || (message == WM_SHOWWINDOW && wparam == 0);
    if let Some(hint) = HINT.get().filter(|hint| hint.owner == hwnd) {
        if message == WM_TIMER && wparam == HOVER {
            // KillTimer does not remove an old WM_TIMER from the queue.
            if hint.started.elapsed() >= HOVER_DELAY {
                cancel_hint();
                if can_hint() {
                    LAST_HINT.set(Some(Instant::now()));
                    session::prewarm_catalog();
                }
            }
            return;
        }
        if cancelled || pressed || matches!(message, WM_MOUSELEAVE | WM_SHOWWINDOW | WM_CONTEXTMENU)
        {
            cancel_hint();
        }
    }
    if pressed
        || (message == WM_KEYDOWN
            && wparam == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE as usize)
    {
        session::dismiss_native();
    }
    if pressed {
        // A new press supersedes any unclaimed prediction, even across panes.
        drop(take());
        return;
    }
    let timeout = message == WM_TIMER && wparam == EXPIRE;
    if (cancelled || timeout)
        && let Some(prepared) = PRESS.take()
    {
        // A timer already queued for a previous press can arrive after KillTimer.
        if prepared.owner.hwnd() == hwnd && (cancelled || prepared.expired()) {
            unsafe { KillTimer(hwnd, EXPIRE) };
        } else {
            PRESS.replace(Some(prepared));
        }
    }
}
