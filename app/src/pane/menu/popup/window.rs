//! State owned only by the native window procedure. The outer loop can
//! observe a result or a pending child without borrowing this state.
use super::{
    Content, HOVER_TIMER, Level, POPUP_CHECK_ACTIVATION, POPUP_FINISH_REVEAL, POPUP_OPACITY,
    POPUP_SHOW_FILE_MENU, REVEAL_TIMER, SUBMENU_AIM_TIMER, SUBMENU_SLIDE_TIMER,
};
use crate::{
    pane::{
        composition::Surface,
        dropdown,
        menu::{MenuTarget, RowMetrics, SubmenuHover, initial_menu_selection},
        render::FlyoutShadow,
        theme,
        tooltip::Tooltip,
        window::{WindowShape, common},
    },
    window_visibility::HiddenWindow,
};
use luciddesk_window::controls::motion::ScalarMotion;
use std::rc::Rc;
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::{
        Input::KeyboardAndMouse::{GetActiveWindow, GetCapture, ReleaseCapture},
        WindowsAndMessaging::{
            GetCursorPos, HTCLIENT, HTTRANSPARENT, IDC_ARROW, KillTimer, LoadCursorW,
            MA_NOACTIVATE, PostMessageW, SW_HIDE, SetCursor, ShowWindow, WA_INACTIVE, WM_ACTIVATE,
            WM_CANCELMODE, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_KILLFOCUS,
            WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WM_NCCALCSIZE, WM_NCHITTEST, WM_NULL, WM_PAINT,
            WM_SETCURSOR, WM_SYSKEYDOWN, WM_TIMER, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        },
    },
};

mod input;
mod paint;

struct Window {
    level: Rc<Level>,
    content: Content,
    input: Input,
    visual: Visuals,
    checking_activation: bool,
}

impl Content {
    fn picker(&self) -> Option<&dropdown::Popup> {
        match self {
            Self::Picker(popup) => Some(popup),
            Self::Menu { .. } => None,
        }
    }

    fn picker_mut(&mut self) -> Option<&mut dropdown::Popup> {
        match self {
            Self::Picker(popup) => Some(popup),
            Self::Menu { .. } => None,
        }
    }
}

struct Input {
    metrics: RowMetrics,
    menu_height: f32,
    focus: Option<MenuTarget>,
    down: Option<MenuTarget>,
    pointer: POINT,
    pointer_selected: bool,
    tracking_pointer: bool,
    wheel_remainder: i32,
    submenu_hover: Option<SubmenuHover>,
    next_submenu_timer: usize,
    action_tip: Option<Tooltip>,
}

impl Input {
    fn row(&self) -> Option<usize> {
        match self.focus {
            Some(MenuTarget::Row(index)) => Some(index),
            _ => None,
        }
    }

    fn action(&self) -> Option<usize> {
        match self.focus {
            Some(MenuTarget::Action(index)) => Some(index),
            _ => None,
        }
    }
}

enum Slide {
    Idle,
    Pending(i32),
    Playing,
}

struct Visuals {
    surface: Option<Surface>,
    shape: WindowShape,
    shadow: FlyoutShadow,
    dark: bool,
    prepare_first_frame: bool,
    opacity: f32,
    fade: ScalarMotion,
    slide: Slide,
    reveal: f32,
    painted_band: std::ops::Range<i32>,
    dismissing: bool,
    highlights: paint::Highlights,
}

pub(super) fn create(
    level: Rc<Level>,
    content: Content,
    mut metrics: RowMetrics,
    downlevel: bool,
    initial_focus: bool,
) -> std::io::Result<HiddenWindow> {
    let bounds = level.bounds;
    let size = (bounds.right - bounds.left, bounds.bottom - bounds.top);
    let owner = level.owner;
    let rows = level.entries.rows();
    let selected = content
        .picker()
        .and_then(|popup| popup.model.focus)
        .or_else(|| initial_menu_selection(rows, initial_focus));
    if let Some(index) = selected {
        metrics.reveal(rows, index);
    }
    let mut pointer = POINT::default();
    unsafe {
        GetCursorPos(&raw mut pointer);
    }
    let input = Input {
        metrics,
        menu_height: metrics.menu_height(rows, level.action_bar.as_ref()),
        focus: selected.map(MenuTarget::Row),
        down: None,
        pointer,
        pointer_selected: false,
        tracking_pointer: false,
        wheel_remainder: 0,
        submenu_hover: None,
        next_submenu_timer: SUBMENU_AIM_TIMER + 1,
        action_tip: None,
    };
    let visual = Visuals::new(&level, &content, selected, downlevel);
    let mut state = Window {
        level,
        input,
        visual,
        content,
        checking_activation: false,
    };
    HiddenWindow::create(
        crate::i18n::text("ui-group-menu"),
        size,
        WS_POPUP,
        WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        owner,
        move |hwnd, message, wparam, lparam| state.message(hwnd, message, wparam, lparam),
    )
}

impl Window {
    fn cancel(&mut self, hwnd: HWND, message: u32, wparam: usize) -> bool {
        let level = &self.level;
        let win11_style = level.appearance.style.win11();
        let parent_row = level.parent_row;
        if win11_style && parent_row.is_none() && !self.visual.dismissing && !level.done.get() {
            let losing_focus = message == WM_KILLFOCUS
                || (message == WM_ACTIVATE && wparam & 0xffff == WA_INACTIVE as usize);
            // The owner can be activated and give focus back in the same dispatch.
            // Recheck this thread's active window after the current dispatch.
            if losing_focus
                && (self.checking_activation
                    || unsafe { PostMessageW(hwnd, POPUP_CHECK_ACTIVATION, 0, 0) != 0 })
            {
                self.checking_activation = true;
                return true;
            }
            if message == POPUP_CHECK_ACTIVATION {
                self.checking_activation = false;
                if unsafe { GetActiveWindow() } == hwnd {
                    return true;
                }
            }
            if losing_focus || matches!(message, WM_CANCELMODE | POPUP_CHECK_ACTIVATION) {
                level.external_cancel.set(true);
                level.done.set(true);
                // An explicit cancellation can arrive inside a blocking GetMessage.
                if message != POPUP_CHECK_ACTIVATION {
                    unsafe {
                        PostMessageW(hwnd, WM_NULL, 0, 0);
                    }
                }
                return true;
            }
        }
        // EnableWindow(false) sends WM_CANCELMODE during the normal fade.
        if !self.visual.dismissing
            && matches!(message, dropdown::CANCEL_DROPDOWN | WM_CANCELMODE)
            && let Some(popup) = self.content.picker_mut()
        {
            if message == WM_CANCELMODE {
                unsafe {
                    ShowWindow(hwnd, SW_HIDE);
                    // Wake GetMessage even for a synchronous cancellation from another thread.
                    PostMessageW(hwnd, WM_NULL, 0, 0);
                }
            }
            popup.hide_tip();
            if popup.model.scroll.grab.take().is_some() && unsafe { GetCapture() } == hwnd {
                unsafe {
                    ReleaseCapture();
                }
            }
            level.done.set(true);
            return true;
        }

        false
    }

    fn message(&mut self, hwnd: HWND, message: u32, wparam: usize, lparam: isize) -> Option<isize> {
        if self.cancel(hwnd, message, wparam) {
            return Some(0);
        }
        if message == POPUP_OPACITY {
            return Some(self.opacity(hwnd, wparam));
        }
        let theme = self.level.appearance.theme;
        if self.visual.dismissing && !(message == WM_PAINT && self.content.picker().is_some()) {
            return match message {
                WM_NCHITTEST => Some(HTTRANSPARENT as isize),
                WM_ERASEBKGND | WM_NCCALCSIZE | WM_CLOSE | WM_DESTROY => Some(0),
                _ => None,
            };
        }
        if let Some(result) =
            theme::handle_system_message(hwnd, message, self.visual.surface.as_ref(), || {
                self.visual.dark = theme::is_dark(theme);
            })
        {
            return Some(result);
        }

        if message == POPUP_SHOW_FILE_MENU {
            self.show_file_menu(hwnd);
            return Some(0);
        }
        let slide_timer = message == WM_TIMER && wparam == SUBMENU_SLIDE_TIMER;
        if matches!(self.visual.slide, Slide::Playing)
            && (slide_timer || matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN | WM_LBUTTONDOWN))
        {
            self.finish_slide(hwnd);
            if slide_timer {
                return Some(0);
            }
        }
        let level = &self.level;
        let win11_style = level.appearance.style.win11();
        let parent_row = level.parent_row;
        match message {
            WM_ERASEBKGND | WM_NCCALCSIZE => return Some(0),
            WM_SETCURSOR
                if win11_style && wparam == hwnd as usize && lparam as u16 == HTCLIENT as u16 =>
            {
                return set_file_menu_arrow().then_some(1);
            }
            WM_MOUSEACTIVATE if parent_row.is_some() => {
                return Some(MA_NOACTIVATE.cast_signed() as isize);
            }
            WM_DESTROY | WM_CLOSE => {
                if let Some(tip) = &mut self.input.action_tip {
                    tip.hide();
                }
                level.done.set(true);
                return Some(0);
            }
            WM_ACTIVATE if wparam & 0xffff == WA_INACTIVE as usize => {
                if parent_row.is_none() {
                    level.done.set(true);
                }
                return Some(0);
            }
            POPUP_FINISH_REVEAL if self.content.picker().is_some() => {
                unsafe {
                    KillTimer(hwnd, REVEAL_TIMER);
                }
                self.visual.reveal = 1.0;
                common::invalidate(hwnd);
                return Some(0);
            }

            WM_PAINT => {
                if let Err(error) = self.paint(hwnd) {
                    if win11_style {
                        luciddesk_diagnostics::emit!(
                            luciddesk_diagnostics::Level::Error,
                            "shell.menu",
                            "Win11 menu paint failed: {:?}",
                            error.code()
                        );
                    }
                    self.level.done.set(true);
                }
            }
            WM_TIMER if wparam == HOVER_TIMER => common::invalidate(hwnd),
            WM_TIMER if wparam == REVEAL_TIMER => self.reveal(hwnd),
            _ => return self.handle_input(hwnd, message, wparam, lparam),
        }
        Some(0)
    }
}

fn set_file_menu_arrow() -> bool {
    unsafe {
        let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
        if arrow.is_null() {
            return false;
        }
        SetCursor(arrow);
        true
    }
}
