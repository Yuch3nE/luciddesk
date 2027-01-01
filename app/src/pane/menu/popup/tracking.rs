//! A nested popup tracks its own pointer. Keyboard focus and the root
//! cancellation signal stay on the original popup through every cascade.
use super::{
    Entries, FILE_MENU_ROOT, FIRST_FRAME_TIMER, HOVER_TIMER, Level, POPUP_FINISH_REVEAL,
    POPUP_OPACITY, POPUP_SHOW_FILE_MENU, PendingChild, REVEAL_TIMER, SUBMENU_AIM_MS,
    SUBMENU_AIM_TIMER, SUBMENU_SLIDE_TIMER, dismiss_popup, show_level,
};
use luciddesk_window::visibility::HiddenWindow;
use crate::{
    pane::{
        menu::{Placement, Submenu, approaching_child, is_toggle_press},
        window::common,
    },
};
use std::{cell::Cell, ptr::null_mut, rc::Rc, time::Instant};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{ClientToScreen, ScreenToClient},
    UI::{
        Input::{
            Ime::{IACE_DEFAULT, ImmAssociateContextEx},
            KeyboardAndMouse::SetFocus,
        },
        WindowsAndMessaging::{
            DispatchMessageW, GetCursorPos, GetForegroundWindow, GetMessageTime, GetMessageW,
            HWND_TOPMOST, IsWindow, IsWindowVisible, KillTimer, MSG, PostMessageW, PostQuitMessage,
            SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_SHOWWINDOW, SendMessageW, SetForegroundWindow,
            SetTimer, SetWindowPos, TranslateMessage, USER_TIMER_MINIMUM, WM_KEYDOWN,
            WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN,
            WM_SYSKEYDOWN, WM_TIMER, WindowFromPoint,
        },
    },
};

pub(super) fn track(level: &Rc<Level>, window: HiddenWindow, submenu: Option<Submenu<'_>>) -> i32 {
    let hwnd = window.hwnd().cast();
    let keyboard_window = submenu.map_or(hwnd, |child| child.keyboard_window);
    let root_done = submenu.map_or(&level.done, |child| child.root_done);
    let mut aim = submenu.map(|_| SubmenuAim::new());
    prepare(hwnd, level);
    if level.done.get() {
        return 0;
    }

    let started = Instant::now();
    if !level.first_frame.borrow().ready()
        && unsafe { SetTimer(hwnd, FIRST_FRAME_TIMER, USER_TIMER_MINIMUM, None) } == 0
    {
        return 0;
    }
    let previous = (level.appearance.style.win11() && submenu.is_none())
        .then(|| FILE_MENU_ROOT.replace(Some((hwnd, unsafe { GetMessageTime() } as u32))));
    let active = || !level.done.get() && !root_done.get();
    let mut shown = false;
    let mut running = true;
    let mut message = MSG::default();
    while active() {
        if !shown && level.first_frame.borrow().ready() {
            *level.first_frame.borrow_mut() = super::PopupFrame::Ready;
            reveal(hwnd, level);
            shown = true;
        }
        let status = unsafe { GetMessageW(&raw mut message, null_mut(), 0, 0) };
        if status <= 0 {
            running = false;
            if status == 0 {
                unsafe { PostQuitMessage((message.wParam as u32).cast_signed()) };
            }
            break;
        }
        if !shown && message.hwnd == hwnd && message.message == WM_TIMER
            && message.wParam == FIRST_FRAME_TIMER
        {
            // Hidden HWNDs may not receive an invalidated paint until shown.
            // A stalled device must not trap the nested popup loop.
            if matches!(*level.first_frame.borrow(), super::PopupFrame::AwaitingPaint) {
                if started.elapsed().as_secs() >= 1 {
                    break;
                }
                unsafe { SendMessageW(hwnd, WM_PAINT, 0, 0) };
            }
            continue;
        }
        if let Some((owner, button)) = level.root_button
            && is_toggle_press(&message, owner, button)
        {
            // Consume the original press before the owner's button can reopen the menu.
            root_done.set(true);
            break;
        }
        if let Some(aim) = &mut aim {
            match aim.route(hwnd, level, &mut message) {
                Route::Close => break,
                Route::Consume => continue,
                Route::Dispatch => {}
            }
            if message.hwnd == keyboard_window
                && matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN)
            {
                message.hwnd = hwnd;
            }
        }
        if let Some(anchor) = level.picker_anchor
            && dismiss_picker(hwnd, level.owner, anchor, &message)
        {
            break;
        }
        unsafe {
            TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
        if active()
            && let Some(child) = level.pending.take()
        {
            open_child(level, hwnd, keyboard_window, root_done, child);
        }
    }
    if let Some(previous) = previous {
        FILE_MENU_ROOT.set(previous);
    }
    finish(level, window, running)
}

fn prepare(hwnd: HWND, level: &Level) {
    unsafe {
        if level.parent_row.is_none() {
            luciddesk_window::visibility::prepare_canvas(hwnd);
        } else {
            ImmAssociateContextEx(hwnd, null_mut(), 0);
        }
        // Pickers accept type-ahead, including composed characters.
        if level.picker_anchor.is_some() {
            ImmAssociateContextEx(hwnd, null_mut(), IACE_DEFAULT);
        }
        position(hwnd, level.bounds, false);
        SendMessageW(hwnd, WM_PAINT, 0, 0);
    }
}

fn position(hwnd: HWND, bounds: RECT, show: bool) {
    let mut flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    if show {
        flags |= SWP_SHOWWINDOW;
    }
    unsafe {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            bounds.left,
            bounds.top,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            flags,
        );
    }
}

fn reveal(hwnd: HWND, level: &Level) {
    unsafe {
        KillTimer(hwnd, FIRST_FRAME_TIMER);
        level.reveal_start.set(Instant::now());
        if level.file_menu {
            SendMessageW(hwnd, POPUP_SHOW_FILE_MENU, 0, 0);
        }
        position(hwnd, level.bounds, true);
        common::invalidate(hwnd);
        if level.parent_row.is_none() {
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
        }
        if level.appearance.style.win11() {
            luciddesk_shell::clear_file_menu_busy_cursor();
        }
        if level.animate
            && !level.file_menu
            && SetTimer(hwnd, REVEAL_TIMER, USER_TIMER_MINIMUM, None) == 0
        {
            if level.picker_anchor.is_some() {
                SendMessageW(hwnd, POPUP_FINISH_REVEAL, 0, 0);
            } else {
                SendMessageW(hwnd, POPUP_OPACITY, 1.0f32.to_bits() as usize, 0);
            }
        }
    }
}

fn finish(level: &Level, window: HiddenWindow, running: bool) -> i32 {
    let hwnd = window.hwnd().cast();
    let owner = level.owner;
    let command = level.command.get();
    let restore = !level.external_cancel.get() && level.parent_row.is_none() && running;
    unsafe {
        for timer in [
            REVEAL_TIMER,
            HOVER_TIMER,
            SUBMENU_SLIDE_TIMER,
            FIRST_FRAME_TIMER,
            SUBMENU_AIM_TIMER,
        ] {
            KillTimer(hwnd, timer);
        }
        // Returning focus after a desktop click clears Explorer's new selection.
        if restore && GetForegroundWindow() == hwnd && IsWindow(owner) != 0 {
            SetForegroundWindow(owner);
            SetFocus(owner);
        }
    }
    // A synchronous Shell handoff must destroy the flyout before returning.
    let expanding = level.appearance.style.more() == Some(command);
    if restore
        && !expanding
        && level.animate
        && unsafe { IsWindow(owner) != 0 && IsWindowVisible(hwnd) != 0 }
    {
        dismiss_popup(window);
    }
    command
}

fn open_child(
    level: &Rc<Level>,
    hwnd: HWND,
    keyboard_window: HWND,
    root_done: &Cell<bool>,
    child: PendingChild,
) {
    let PendingChild {
        renderer,
        index,
        initial_focus,
        row_y,
    } = child;
    let scale = level.screen.scale();
    let bounds = level.bounds;
    let parent_row = RECT {
        left: bounds.left,
        right: bounds.right,
        top: bounds.top + (row_y * scale).round() as i32,
        bottom: bounds.top + ((row_y + level.row_height) * scale).round() as i32,
    };
    let submenu = Submenu {
        parent_row,
        screen: level.screen,
        keyboard_window,
        root_done,
        root_button: level.root_button,
        initial_focus,
    };
    level.child_active.set(true);
    let result = show_level(
        hwnd,
        Placement::Submenu(submenu),
        level.appearance,
        Entries::Children {
            parent: Rc::clone(level),
            index,
        },
        None,
        Some(renderer),
    );
    level.child_active.set(false);
    if result != 0 {
        level.select(result);
    }
}

fn dismiss_picker(hwnd: HWND, owner: HWND, anchor: RECT, message: &MSG) -> bool {
    if message.hwnd == owner && message.message == WM_MOUSEWHEEL {
        unsafe {
            PostMessageW(owner, message.message, message.wParam, message.lParam);
        }
        return true;
    }
    if message.hwnd == hwnd
        || !matches!(
            message.message,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN
        )
    {
        return false;
    }
    let mut point = common::point(message.lParam);
    unsafe {
        ClientToScreen(message.hwnd, &raw mut point);
    }
    contains(anchor, point)
}

fn contains(rect: RECT, point: POINT) -> bool {
    (rect.left..rect.right).contains(&point.x) && (rect.top..rect.bottom).contains(&point.y)
}

enum Route {
    Dispatch,
    Consume,
    Close,
}

struct SubmenuAim {
    origin: POINT,
    waiting: bool,
}

impl SubmenuAim {
    fn new() -> Self {
        let mut origin = POINT::default();
        unsafe { GetCursorPos(&raw mut origin) };
        Self {
            origin,
            waiting: false,
        }
    }

    fn stop(&mut self, hwnd: HWND) {
        if self.waiting {
            unsafe { KillTimer(hwnd, SUBMENU_AIM_TIMER) };
            self.waiting = false;
        }
    }

    fn route(&mut self, hwnd: HWND, level: &Level, message: &mut MSG) -> Route {
        let owner = level.owner;
        unsafe {
            if message.message == WM_MOUSEWHEEL {
                let target = WindowFromPoint(message.pt);
                if target == hwnd {
                    message.hwnd = hwnd;
                } else if target == owner || message.hwnd == owner {
                    PostMessageW(owner, WM_MOUSEWHEEL, message.wParam, message.lParam);
                    return Route::Close;
                }
            }
            if message.hwnd == owner && message.message == WM_LBUTTONDOWN {
                DispatchMessageW(message);
                return Route::Close;
            }
            if message.hwnd == hwnd
                && message.message == WM_TIMER
                && message.wParam == SUBMENU_AIM_TIMER
            {
                let waiting = self.waiting;
                self.stop(hwnd);
                let mut point = POINT::default();
                if waiting
                    && GetCursorPos(&raw mut point) != 0
                    && WindowFromPoint(point) == owner
                    && ScreenToClient(owner, &raw mut point) != 0
                {
                    let packed = (point.y << 16) | (point.x & 0xffff);
                    PostMessageW(owner, WM_MOUSEMOVE, 0, packed as isize);
                    return Route::Close;
                }
                return Route::Consume;
            }
            if message.message != WM_MOUSEMOVE {
                return Route::Dispatch;
            }
            if message.hwnd == hwnd {
                self.stop(hwnd);
            }
            if message.hwnd != owner {
                return Route::Dispatch;
            }

            let Some(row) = level.parent_row else {
                return Route::Dispatch;
            };
            let mut point = common::point(message.lParam);
            ClientToScreen(owner, &raw mut point);
            if contains(row, point) {
                self.origin = point;
                self.stop(hwnd);
                return Route::Consume;
            }
            let tolerance = (6.0 * level.screen.scale()).round() as i32;
            if level.appearance.style.win11()
                && contains(row, self.origin)
                && approaching_child(self.origin, point, level.bounds, tolerance)
            {
                // One grace period per approach, independent of the mouse polling rate.
                if !self.waiting {
                    self.waiting = SetTimer(hwnd, SUBMENU_AIM_TIMER, SUBMENU_AIM_MS, None) != 0;
                }
                if self.waiting {
                    return Route::Consume;
                }
            }
            DispatchMessageW(message);
            Route::Close
        }
    }
}
