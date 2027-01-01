//! One controller per native pane. Shared checks run before the first matching message handler.
use super::{
    ANIMATE_FOLD, ColumnDrag, Event, GroupModel, HTCAPTION, HTCLIENT, HWND, ItemTooltip, MA_ACTIVATE, PaneGpu,
    PostMessageW, RESTORE_MERGE, Rc, Redraw, RefCell, Renderer, SC_CLOSE, SC_MOVE, SC_SIZE, SIZE_MINIMIZED,
    SYNC_POINTER, Surface, TAB_CHANGED, VK_APPS, WM_ACTIVATE, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENTERSIZEMOVE, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_GETMINMAXINFO,
    WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEHWHEEL, WM_MOUSELEAVE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVING, WM_NCCALCSIZE, WM_NCHITTEST,
    WM_NCLBUTTONDBLCLK, WM_NCMOUSEMOVE, WM_NCRBUTTONDOWN, WM_NCRBUTTONUP, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_SETCURSOR, WM_SETFOCUS, WM_SIZE, WM_SIZING, WM_SYSCOMMAND, WM_SYSKEYDOWN, WM_TIMER, animations_enabled,
    ink_timer, interaction, shape, visibility,
};
#[cfg(test)]
use super::{WM_CANCELMODE, WM_CAPTURECHANGED, Window};
use std::cell::Cell;

mod drawing;
mod geometry;
mod keyboard;
mod lifecycle;
mod pointer;

#[derive(Clone, Copy)]
struct WindowMessage {
    hwnd: HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
}

impl WindowMessage {
    fn minimizing(self) -> bool {
        self.message == WM_SIZE && self.wparam == SIZE_MINIMIZED as usize
    }

    fn hover_tick(self) -> bool {
        self.message == WM_TIMER && self.wparam == crate::pane::auto_hide::TIMER
    }
}

struct Graphics {
    renderer: Renderer,
    surface: Option<Surface>,
    visibility: visibility::Transition,
    control_redraw: crate::pane::canvas::ControlRedraw,
    ink_timer: ink_timer::InkTimer,
    next_frame: Redraw,
    paint_recovery: crate::pane::composition::PaintRecovery,
    gpu: PaneGpu,
    monitor: Option<crate::pane::monitor::Client>,
}

#[derive(Default)]
struct Geometry {
    pane_moved: bool,
    drag_clipped: shape::WindowShape,
    move_origin: Option<crate::pane::snap::DragOrigin>,
    auto_hide: crate::pane::auto_hide::AutoHide,
    moving_or_sizing: bool,
    fold: Option<crate::pane::animation::Fold>,
    fold_timer: crate::pane::frame_clock::FrameTimer<2>,
}

#[derive(Default)]
struct Pointer {
    item_drag: interaction::ItemDrag,
    last_item_click: Option<luciddesk_core::ShellIdentity>,
    item_tooltip: ItemTooltip,
    marquee: Option<crate::pane::marquee::Marquee>,
    column_drag: Option<ColumnDrag>,
    scrollbar_drag: Option<(bool, f32)>,
    wheel_accum: f32,
    tab_press: Option<interaction::TabPress>,
}

struct Scrollbar {
    motion: crate::pane::animation::Motion,
    timer: crate::pane::frame_clock::FrameTimer<4>,
    animated: bool,
}

pub(super) struct PaneWindow<F> {
    model: Rc<RefCell<GroupModel>>,
    events: Rc<RefCell<F>>,
    graphics: Graphics,
    geometry: Geometry,
    pointer: Pointer,
    scrollbar: Scrollbar,
    menu_requests: Rc<Cell<usize>>,
    folder_viewport_pending: Rc<Cell<bool>>,
    folder_viewport: Rc<Cell<Option<crate::pane::folder::ViewportKey>>>,
    focus_generation: Rc<Cell<u64>>,
    show_prepared: Rc<Cell<bool>>,
}

impl<F: FnMut(Event) -> bool + 'static> PaneWindow<F> {
    pub(super) fn new(
        model: Rc<RefCell<GroupModel>>,
        event: F,
        show_prepared: Rc<Cell<bool>>,
    ) -> Result<Self, String> {
        let renderer = Renderer::new().map_err(|e| e.to_string())?;
        let monitor = model.borrow().monitor.as_ref().map(|_| crate::pane::monitor::Client::new()).transpose()?;
        Ok(Self {
            model,
            events: Rc::new(RefCell::new(event)),
            graphics: Graphics {
                renderer,
                surface: None,
                visibility: visibility::Transition::default(),
                control_redraw: crate::pane::canvas::ControlRedraw::default(),
                ink_timer: ink_timer::InkTimer::default(),
                next_frame: Redraw::Full,
                paint_recovery: crate::pane::composition::PaintRecovery::default(),
                gpu: PaneGpu::default(),
                monitor,
            },
            pointer: Pointer::default(),
            geometry: Geometry::default(),
            scrollbar: Scrollbar {
                motion: crate::pane::animation::Motion::settled(0.0, std::time::Instant::now()),
                timer: crate::pane::frame_clock::FrameTimer::default(),
                animated: animations_enabled(),
            },
            menu_requests: Rc::default(),
            folder_viewport_pending: Rc::default(),
            folder_viewport: Rc::default(),
            focus_generation: Rc::default(),
            show_prepared,
        })
    }

    fn emit(&self, event: Event) -> bool {
        (self.events.borrow_mut())(event)
    }

    pub(super) fn dispatch(&mut self, hwnd: HWND, message: u32, wparam: usize, lparam: isize) -> Option<isize> {
        let msg = WindowMessage { hwnd, message, wparam, lparam };
        if let Some(result) = self.prepare_graphics(msg).or_else(|| self.cancel_tab_press(msg)) {
            return Some(result);
        }
        self.queue_viewport(msg);
        self.sync_tooltip(msg);
        if let Some(result) = self.sync_visibility(msg).or_else(|| self.cancel_gestures(msg)) {
            return Some(result);
        }
        self.sync_auto_hide(msg);
        self.route(msg)
    }

    fn route(&mut self, msg: WindowMessage) -> Option<isize> {
        let WindowMessage { hwnd, message, wparam, lparam } = msg;
        match message {
            TAB_CHANGED => Some(self.change_tab(msg)),
            WM_KEYDOWN
                if self.menu_requests.get() == 0
                    && unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11) < 0 }
                    && matches!(wparam, 0x09 | 0x54 | 0x57) =>
            {
                Some(self.tab_shortcut(msg))
            }
            WM_DISPLAYCHANGE => Some(Self::display_changed(msg)),
            WM_SETFOCUS | WM_KILLFOCUS => Some(self.focus_changed(msg)),
            SYNC_POINTER => Some(self.sync_pointer(msg)),
            WM_NCMOUSEMOVE => {
                self.non_client_move(msg);
                None
            }
            WM_MOUSEACTIVATE => Some(MA_ACTIVATE as isize),
            WM_ACTIVATE => {
                Self::activate(msg);
                None
            }
            WM_KEYDOWN if wparam == 0x1b && self.pointer.scrollbar_drag.is_some() => {
                Some(self.cancel_scrollbar(msg))
            }
            WM_KEYDOWN if wparam == 0x1b && self.pointer.column_drag.is_some() => Some(self.cancel_column(msg)),
            WM_SETCURSOR if lparam as u16 == HTCLIENT as u16 => self.set_cursor(msg),
            WM_KEYDOWN if wparam == 0x74 => {
                self.emit(Event::Refresh);
                Some(0)
            }
            WM_NCRBUTTONDOWN if wparam == HTCAPTION as usize => Some(0),
            WM_NCRBUTTONUP if wparam == HTCAPTION as usize => Some(Self::caption_menu(msg)),
            WM_RBUTTONDOWN => {
                self.right_down(msg);
                None
            }
            WM_RBUTTONUP => Some(Self::right_up(msg)),
            WM_MOVING => Some(self.moving(msg)),
            RESTORE_MERGE => Some(self.restore_merge(msg)),
            WM_TIMER if wparam == interaction::TAB_HOLD => Some(self.tab_hold(msg)),
            WM_TIMER if wparam == ink_timer::TIMER => {
                self.graphics.ink_timer.fire(hwnd, self.graphics.renderer.ink_redraw());
                Some(0)
            }
            WM_TIMER if wparam == crate::pane::monitor::TIMER => Some(self.monitor_tick(msg)),
            WM_TIMER if wparam == 5 => Some(self.preview_move(msg)),
            _ if self.graphics.control_redraw.tick_region(
                hwnd,
                message,
                wparam,
                lparam,
                self.graphics.next_frame.region(),
            ) =>
            {
                Some(0)
            }
            _ if self.scrollbar.timer.tick(hwnd, message, wparam, lparam) => Some(self.scrollbar_tick(msg)),
            WM_TIMER if msg.hover_tick() => Some(0),
            ANIMATE_FOLD => Some(self.animate_fold(msg)),
            _ if self.geometry.fold_timer.tick(hwnd, message, wparam, lparam) => Some(self.fold_tick(msg)),
            WM_DESTROY => Some(self.destroy(msg)),
            WM_NCCALCSIZE | WM_ERASEBKGND => Some(0),
            WM_NCHITTEST => Some(self.hit_test(msg)),
            WM_SYSCOMMAND if self.model.borrow().locked && matches!(wparam as u32 & 0xfff0, SC_MOVE | SC_SIZE) => {
                Some(0)
            }
            WM_GETMINMAXINFO => Some(self.min_max_info(msg)),
            WM_SIZING => Some(self.sizing(msg)),
            WM_PAINT => Some(self.paint(msg)),
            WM_SIZE => Some(self.size(msg)),
            WM_DPICHANGED => Some(Self::dpi_changed(msg)),
            WM_EXITSIZEMOVE => Some(self.exit_size_move(msg)),
            WM_ENTERSIZEMOVE => Some(self.enter_size_move(msg)),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => Some(self.left_down(msg)),
            WM_MOUSEMOVE => Some(self.mouse_move(msg)),
            WM_MOUSELEAVE => Some(self.mouse_leave(msg)),
            WM_LBUTTONUP => Some(self.left_up(msg)),
            WM_NCLBUTTONDBLCLK => Some(self.caption_double_click(msg)),
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => Some(self.wheel(msg)),
            WM_KEYUP if wparam == usize::from(VK_APPS) => Some(0),
            WM_KEYDOWN | WM_SYSKEYDOWN => self.key_down(msg),
            WM_CONTEXTMENU => Some(self.context_menu(msg)),
            WM_CLOSE => Some(self.close()),
            WM_SYSCOMMAND if wparam & 0xfff0 == SC_CLOSE as usize => {
                unsafe {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
                Some(0)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_move_never_commits_a_late_merge() {
        let _apartment = crate::pane::test_support::apartment();
        for (message, wparam) in [(WM_CANCELMODE, 0), (WM_SIZE, SIZE_MINIMIZED as usize)] {
            let window = Window::new("Pane cancellation").quit_on_close(false).create().unwrap();
            let hwnd = window.hwnd().cast();
            let finishes = Rc::new(RefCell::new(Vec::new()));
            let observed = Rc::clone(&finishes);
            let mut pane = PaneWindow::new(
                Rc::new(RefCell::new(crate::pane::tests::test_model("Move"))),
                move |event| {
                    if let Event::FinishPaneMove(commit) = event {
                        observed.borrow_mut().push(commit);
                    }
                    true
                },
                Rc::new(Cell::new(true)),
            )
            .unwrap();

            // WM_MOVING normally samples the physical button. Seed its result
            // so this test never depends on the user's mouse or foreground window.
            pane.geometry.moving_or_sizing = true;
            pane.geometry.pane_moved = true;
            assert_eq!(pane.dispatch(hwnd, message, wparam, 0), Some(0));
            assert!(!pane.geometry.moving_or_sizing);
            assert!(!pane.geometry.pane_moved);
            pane.dispatch(hwnd, WM_CAPTURECHANGED, 0, 0);
            pane.dispatch(hwnd, WM_EXITSIZEMOVE, 0, 0);
            pane.dispatch(hwnd, WM_DESTROY, 0, 0);
            assert_eq!(&*finishes.borrow(), &[false]);
        }
    }
}
