//! Deferred viewport, focus, menu and lifetime notifications.
use super::{PaneWindow, WindowMessage};
use crate::pane::window::{
    Event, GroupModel, KillTimer, MenuActivity, PostMessageW, Rc, RefCell, SYNC_POINTER, TAB_CHANGED,
    WM_DPICHANGED, WM_PAINT, WM_SETFOCUS, WM_SHOWWINDOW, WM_SIZE, WM_WINDOWPOSCHANGED, context_menu, defer_action,
    desktop_owner, invalidate, post_action,
};

impl<F: FnMut(Event) -> bool + 'static> PaneWindow<F> {
    pub(super) fn queue_viewport(&mut self, msg: WindowMessage) {
        let WindowMessage { hwnd, message, .. } = msg;
        let model = &self.model;
        let minimizing = msg.minimizing();
        if message == TAB_CHANGED {
            self.folder_viewport.set(None);
        }
        if matches!(
            message,
            WM_PAINT | WM_WINDOWPOSCHANGED | WM_SHOWWINDOW | WM_SIZE | WM_DPICHANGED | TAB_CHANGED
        ) && !minimizing
            && !self.folder_viewport_pending.get()
        {
            let read_key = move |model: &RefCell<GroupModel>| {
                let model = model.borrow();
                model.folder.is_some().then(|| crate::pane::folder::ViewportKey::read(hwnd, &model))
            };
            let key = read_key(model);
            if key.is_some() && key != self.folder_viewport.get() {
                let pending = Rc::clone(&self.folder_viewport_pending);
                let viewport = Rc::clone(&self.folder_viewport);
                let model = Rc::clone(model);
                let events = Rc::clone(&self.events);
                if post_action(hwnd, move || {
                    // The callback consumes the live viewport, including changes while queued.
                    viewport.set(read_key(&model));
                    pending.set(false);
                    (events.borrow_mut())(Event::FolderViewport);
                }) {
                    self.folder_viewport_pending.set(true);
                }
            } else if key.is_none() {
                self.folder_viewport.set(None);
            }
        }
    }

    pub(super) fn change_tab(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        self.pointer.tab_press = None;
        self.pointer.marquee = None;
        self.graphics.renderer.marquee = None;
        self.pointer.item_drag.finish_preview();
        self.pointer.column_drag = None;
        self.pointer.scrollbar_drag = None;
        // The native window and its transient fold are shared by all tabs.
        unsafe {
            luciddesk_ui::input::release_capture(hwnd);
            PostMessageW(hwnd, SYNC_POINTER, 0, 0);
        }
        invalidate(hwnd);
        0
    }

    pub(super) fn focus_changed(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, message, .. } = msg;
        let model = &self.model;
        let generation = self.focus_generation.get().wrapping_add(1);
        self.focus_generation.set(generation);
        model.borrow_mut().focused = message == WM_SETFOCUS;
        if message == WM_SETFOCUS && model.borrow().selected.is_some() {
            // Explorer may be synchronously sending this focus
            // notification. Waiting for its posted filter work here
            // would wait on the very thread awaiting our return.
            let model = Rc::clone(model);
            let events = Rc::clone(&self.events);
            let posted_generation = Rc::clone(&self.focus_generation);
            post_action(hwnd, move || {
                if posted_generation.get() != generation {
                    return;
                }
                let sync = {
                    let model = model.borrow();
                    model.focused && model.selected.is_some()
                };
                // Shell actions can pump posted messages while the
                // event callback still owns selection/menu handling.
                // This focus notification must not reenter it.
                if sync && let Ok(mut events) = events.try_borrow_mut() {
                    (events)(Event::PaneItemFocus);
                }
            });
        }
        invalidate(hwnd);
        0
    }

    pub(super) fn destroy(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, .. } = msg;
        self.graphics.control_redraw.sync(hwnd, false);
        self.scrollbar.timer.stop(hwnd);
        self.geometry.fold_timer.stop(hwnd);
        self.geometry.fold = None;
        unsafe {
            self.geometry.auto_hide.cancel(hwnd);
            KillTimer(hwnd, 5);
        }
        if self.geometry.pane_moved {
            self.emit(Event::FinishPaneMove(false));
        }
        // The supervisor can recreate a surface destroyed with Explorer.
        0
    }

    pub(super) fn context_menu(&mut self, msg: WindowMessage) -> isize {
        let WindowMessage { hwnd, wparam, lparam, .. } = msg;
        let model = &self.model;
        if lparam == -1 && self.menu_requests.get() != 0 {
            return 0;
        }
        let activity = MenuActivity::begin(Rc::clone(&self.menu_requests), hwnd);
        self.geometry.auto_hide.cancel(hwnd);
        let model = Rc::clone(model);
        let events = Rc::clone(&self.events);
        let request =
            context_menu::Request::capture(hwnd, wparam, lparam, &model.borrow(), &self.graphics.renderer);
        crate::pane::shell_menu::defer(move || {
            let _activity = activity;
            request.show(&model, &events);
            desktop_owner::check_after_menu();
        });
        0
    }

    pub(super) fn close(&mut self) -> isize {
        let events = Rc::clone(&self.events);
        defer_action(move || {
            (events.borrow_mut())(Event::ClosePane);
        });
        0
    }
}
