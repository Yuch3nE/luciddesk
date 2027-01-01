//! Window creation and ordered dispatch for one search pane.
use super::*;

mod graphics;
mod input;
mod layout;
mod pointer;

struct SearchWindow<F> {
    model: Rc<RefCell<GroupModel>>,
    callback: Rc<RefCell<F>>,
    input: Rc<RefCell<Option<Editor>>>,
    drawing: Option<Drawing>,
    gpu: crate::pane::gpu_lifecycle::PaneGpu,
    control_redraw: crate::pane::canvas::ControlRedraw,
    paint_recovery: crate::pane::composition::PaintRecovery,
    visibility: crate::pane::visibility::Transition,
    state: Search,
    control_mailbox: Rc<RefCell<control::Mailbox>>,
    last_click: Option<(std::path::PathBuf, Instant)>,
    move_origin: Option<crate::pane::snap::DragOrigin>,
    minimized: bool,
    tooltip: Option<Tooltip>,
    error_tip: bool,
    show_prepared: Rc<std::cell::Cell<bool>>,
    saved_height: f32,
}

pub(in crate::pane) fn create(
    rect: RectDip,
    model: Rc<RefCell<GroupModel>>,
    event: impl FnMut(Event) -> bool + 'static,
) -> Result<windows_window::Window, String> {
    let initial_dark = editor_light_text(&model.borrow());
    let editor = Rc::new(RefCell::new(None));
    let mailbox = Rc::new(RefCell::new(control::Mailbox::default()));
    let prepared = Rc::new(std::cell::Cell::new(false));
    let state = Search::new();
    let wake = state.wake.clone();
    let mut search = SearchWindow {
        model,
        callback: Rc::new(RefCell::new(event)),
        input: Rc::clone(&editor),
        drawing: None,
        gpu: crate::pane::gpu_lifecycle::PaneGpu::default(),
        control_redraw: crate::pane::canvas::ControlRedraw::default(),
        paint_recovery: crate::pane::composition::PaintRecovery::default(),
        visibility: crate::pane::visibility::Transition::default(),
        state,
        control_mailbox: Rc::clone(&mailbox),
        last_click: None,
        move_origin: None,
        minimized: false,
        tooltip: None,
        error_tip: false,
        show_prepared: Rc::clone(&prepared),
        saved_height: rect.height,
    };
    let window = windows_window::Window::new(crate::i18n::text("ui-everything-search"))
        .style(WS_POPUP | WS_THICKFRAME)
        .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE)
        .size(rect.width.max(1.0) as i32, TOP as i32)
        .on_message(move |raw, msg, wp, lp| search.dispatch(raw.cast(), msg, wp, lp))
        .create()
        .map_err(|e| e.to_string())?;
    let hwnd = window.hwnd().cast();
    crate::pane::wake::protect_dispatch(hwnd as isize)?;
    unsafe {
        luciddesk_window::visibility::prepare_canvas(hwnd);
        crate::pane::window::attach_desktop(hwnd);
        SetWindowSubclass(hwnd, Some(crate::pane::window::borderless_proc), 1, 0);
    }
    let mut native = Editor::new(hwnd)?;
    native.appearance(hwnd, initial_dark);
    *editor.borrow_mut() = Some(native);
    let s = scale(hwnd);
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            (rect.x * s) as i32,
            (rect.y * s) as i32,
            (rect.width.max(1.0) * s) as i32,
            (TOP * s) as i32,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    if let Some(input) = editor.borrow().as_ref() {
        input.position(hwnd);
    }
    invalidate(hwnd);
    unsafe {
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        crate::pane::window::start_desktop(hwnd);
        crate::pane::window::start_desktop_diagnostics(hwnd);
        prepared.set(true);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        if IsWindowVisible(hwnd) != 0 {
            ShowWindow(edit(hwnd), SW_SHOWNOACTIVATE);
        }
    }
    control::register(window.hwnd().cast(), &mailbox);
    wake.bind(hwnd as isize);
    Ok(window)
}

impl<F: FnMut(Event) -> bool + 'static> SearchWindow<F> {
    fn dispatch(&mut self, hwnd: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        if let Some(result) = self.prepare_frame(hwnd, msg, wp, lp) {
            return Some(result);
        }
        match msg {
            control::MESSAGE => {
                control::receive(hwnd, &mut self.state, &self.control_mailbox);
                Some(0)
            }
            WM_NCCALCSIZE | WM_ERASEBKGND => Some(0),
            WM_DESTROY => Some(self.destroy(hwnd)),
            COPIED => Some(self.copied(hwnd)),
            _ if self.control_redraw.tick(hwnd, msg, wp, lp) => Some(0),
            WM_TIMER if wp == FEEDBACK => Some(self.clear_feedback(hwnd)),
            WM_CLOSE | crate::pane::visibility::CLOSED => Some(self.close()),
            WM_NCHITTEST => Some(self.hit_test(hwnd, lp)),
            WM_SETCURSOR if lp as u16 as u32 == HTCLIENT => Some(self.set_cursor(hwnd)),
            WM_GETMINMAXINFO if lp != 0 => Some(Self::track_limits(hwnd, lp)),
            WM_ENTERSIZEMOVE => Some(self.enter_size_move(hwnd)),
            WM_MOVING if lp != 0 => Some(self.moving(lp)),
            WM_SIZING if lp != 0 => Some(self.sizing(wp, lp)),
            WM_WINDOWPOSCHANGED | WM_SIZE => {
                self.size_changed(hwnd, msg, wp);
                None
            }
            WM_SHOWWINDOW => {
                Self::show_editor(hwnd, wp);
                None
            }
            FOCUS_INPUT => Some(Self::focus_input(hwnd)),
            RESTORE_LAYOUT => Some(self.restore_layout(hwnd)),
            WM_EXITSIZEMOVE => self.exit_size_move(hwnd),
            WM_DPICHANGED => {
                self.dpi_changed(hwnd, lp);
                None
            }
            INPUT => Some(self.input_changed(hwnd)),
            WM_COMMAND if (wp >> 16) as u32 == EN_CHANGE => Some(Self::queue_input(hwnd)),
            crate::pane::wake::READY => Some(self.poll_results(hwnd)),
            WM_TIMER if wp == POLL => Some(self.poll_results(hwnd)),
            CLEAR_SELECTION => Some(self.clear_selection(hwnd)),
            WM_MOUSEWHEEL => Some(self.wheel(hwnd, wp)),
            WM_RBUTTONDOWN => Some(self.right_down(hwnd, lp)),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => Some(self.left_down(hwnd, msg, wp, lp)),
            WM_SYSKEYDOWN
                if crate::pane::peek::matches(
                    wp as u16,
                    &crate::pane::keyboard::Modifiers::current(),
                    lp & (1 << 30) != 0,
                ) =>
            {
                Some(self.peek_selection(hwnd))
            }
            NAVIGATE | WM_KEYDOWN => self.key_down(hwnd, wp, lp),
            WM_COMMAND => Some(self.command(hwnd, wp)),
            WM_SETFOCUS | WM_KILLFOCUS | WM_LBUTTONUP => {
                invalidate(hwnd);
                None
            }
            WM_MOUSELEAVE => {
                self.mouse_leave(hwnd);
                None
            }
            WM_MOUSEMOVE => {
                self.mouse_move(hwnd, wp, lp);
                None
            }
            WM_CONTEXTMENU => Some(self.context_menu(hwnd, lp)),
            WM_PAINT => Some(self.paint(hwnd)),
            _ => None,
        }
    }

    fn destroy(&mut self, hwnd: HWND) -> isize {
        crate::pane::peek::worker::owner_closed(hwnd as isize);
        control::remove(hwnd);
        self.tooltip = None;
        self.state.cancel_query();
        self.state.wake.unbind();
        unsafe {
            KillTimer(hwnd, POLL);
            KillTimer(hwnd, FEEDBACK);
        }
        0
    }

    fn copied(&mut self, hwnd: HWND) -> isize {
        self.state.copied = true;
        unsafe {
            SetTimer(hwnd, FEEDBACK, 1800, None);
        }
        invalidate(hwnd);
        0
    }

    fn clear_feedback(&mut self, hwnd: HWND) -> isize {
        self.state.copied = false;
        unsafe {
            KillTimer(hwnd, FEEDBACK);
        }
        invalidate(hwnd);
        0
    }

    fn close(&mut self) -> isize {
        let event = Rc::clone(&self.callback);
        crate::pane::window::defer_action(move || {
            (event.borrow_mut())(Event::ClosePane);
        });
        0
    }
}
