#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
use super::{
    Event, GroupModel,
    composition::Surface,
    layout::{Grid, HEADER},
    render::{Paint, Redraw, Renderer},
};
use luciddesk_core::RectDip;
use luciddesk_window::controls::motion::animations_enabled;
use std::{cell::RefCell, rc::Rc};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, EndPaint, InvalidateRect, PAINTSTRUCT,
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
#[cfg(test)]
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, VK_APPS,
};
#[allow(clippy::wildcard_imports)]
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_window::Window;
pub(super) mod common;
use common::{client, invalidate, point, scale};
use super::gpu_lifecycle::PaneGpu;
use super::visibility::{self, drawable};
mod shape;
mod context_menu;
mod input;
mod interaction;
mod scheduling;
mod ink_timer;
mod desktop_owner;
mod desktop_diagnostics;
#[cfg(test)]
mod error_tests;
pub(super) use desktop_diagnostics::start as start_desktop_diagnostics;
pub(super) use desktop_owner::{
    attach as attach_desktop, defer_search_layout, following_desktop, start as start_desktop, window_order,
};
pub(super) use scheduling::{defer_action, post_action, try_defer_action};
pub(super) use shape::WindowShape;
pub(super) use input::{Viewport, drop_destination};
use input::*;

// Deferred callbacks and nested message loops can outlive the original HWND.
pub(super) struct WindowToken(HWND, isize);
pub(super) type MenuOwner = WindowToken;

impl WindowToken {
    pub(super) fn capture(hwnd: HWND) -> Self {
        Self(hwnd, unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) })
    }

    pub(super) fn hwnd(&self) -> HWND {
        self.0
    }

    pub(super) fn is_current(&self) -> bool {
        unsafe { IsWindow(self.0) != 0 && GetWindowLongPtrW(self.0, GWLP_USERDATA) == self.1 }
    }
}

pub(super) const PREVIEW_MATERIAL: u32 = WM_APP + 207;

// Apply all pending brushes in one dispatch before a pane's WM_PAINT can
// delay its siblings. Post first to release the app borrow before DWM reenters.
pub(super) fn post_material_preview(panes: Vec<WindowToken>) {
    let Some(host) = panes.first() else { return; };
    post_action(host.hwnd(), move || {
        for pane in panes {
            if pane.is_current() {
                unsafe { SendMessageW(pane.hwnd(), PREVIEW_MATERIAL, 0, 0); }
            }
        }
    });
}

pub const ANIMATE_FOLD: u32 = WM_APP + 10;

/// Native EDIT popups have their own surface above the composition canvas.
/// Return whether the text area needs reformatting after a resize.
pub(super) fn position_editor(
    owner: HWND,
    edit: HWND,
    mut origin: POINT,
    width: i32,
    height: i32,
    flags: SET_WINDOW_POS_FLAGS,
) -> bool {
    unsafe {
        if ClientToScreen(owner, &raw mut origin) == 0 {
            return false;
        }
        let mut before = RECT::default();
        GetWindowRect(edit, &raw mut before);
        let resized = before.right - before.left != width || before.bottom - before.top != height;
        if !resized && before.left == origin.x && before.top == origin.y {
            return false;
        }
        SetWindowPos(edit, HWND_TOP, origin.x, origin.y, width, height, SWP_NOACTIVATE | flags) != 0
            && resized
    }
}

const RESET_HOVER: usize = 1;
const MANUAL_COLLAPSE: usize = 2;
pub(super) fn update_auto_hide(hwnd: HWND, manual_collapse: bool) {
    let mode = if manual_collapse { MANUAL_COLLAPSE } else { RESET_HOVER };
    unsafe { PostMessageW(hwnd, SYNC_POINTER, mode, 0); }
}
pub(super) const SYNC_POINTER: u32 = WM_APP + 11;
pub(super) const RUN_POSTED_ACTION: u32 = WM_APP + 12;
pub(super) const TAB_CHANGED: u32 = WM_APP + 13;
pub(super) const RESTORE_MERGE: u32 = WM_APP + 14;
const DESKTOP_LAYER: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.DesktopLayer");
const PINNED_LAYER: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.PinnedLayer");
const CLOSING_PANE: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.ClosingPane");
const REORDER_WITHOUT_ACTIVATION: u32 =
    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;

#[cfg(test)]
pub(super) const TEST_HOST_BACKDROP: u32 = WM_APP + 0x1af0;
#[cfg(test)]
pub(super) const TEST_SURFACE_OPACITY: u32 = WM_APP + 199;

pub(super) fn is_desktop_layer(hwnd: HWND) -> bool {
    unsafe { !GetPropW(hwnd, DESKTOP_LAYER).is_null() }
}

// The preference belongs to the pane HWND (shared by all its tabs). Windows
// can change WS_EX_TOPMOST during an owner reorder or a one-shot reveal.
pub(super) fn is_pinned(hwnd: HWND) -> bool {
    unsafe { !GetPropW(hwnd, PINNED_LAYER).is_null() }
}

pub(super) fn native_topmost(hwnd: HWND) -> bool {
    unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 }
}

pub(super) fn layer_matches(hwnd: HWND, pinned: bool) -> bool {
    is_pinned(hwnd) == pinned && is_desktop_layer(hwnd) == !pinned && native_topmost(hwnd) == pinned
}

pub(super) fn prepare_close(hwnd: HWND) {
    unsafe {
        SetPropW(hwnd, CLOSING_PANE, 1usize as _);
    }
}

// Inserting behind a topmost HWND can promote an ordinary pane. HWND_TOP
// keeps it on the normal side of the boundary.
fn desktop_anchor(previous: HWND) -> HWND {
    if previous.is_null() || native_topmost(previous) { HWND_TOP } else { previous }
}

/// Raise within the desktop-pane band, without jumping above ordinary application windows.
fn desktop_insert_after(hwnd: HWND) -> Option<HWND> {
    unsafe {
        // A property name is desktop-wide: another instance (or another UI
        // thread) may use it too. Only our window's UI thread owns its peers.
        let thread = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
        // A newly created or unpinned window has no desktop marker yet.
        // Its initial position must not follow a temporarily revealed peer.
        let placing = !is_desktop_layer(hwnd);
        let mut peer = GetTopWindow(std::ptr::null_mut());
        while !peer.is_null() {
            // A click can only raise a pane. Searching below the first pane
            // would instead pull it behind any apps separating it from a peer.
            if peer == hwnd && !placing { return None; }
            if peer != hwnd && GetWindowThreadProcessId(peer, std::ptr::null_mut()) == thread
                && is_desktop_layer(peer) && !native_topmost(peer)
                && !(placing && desktop_owner::is_revealed(peer))
                && GetPropW(peer, CLOSING_PANE).is_null() && IsWindowVisible(peer) != 0 {
                // Peers can straddle an application after a one-shot reveal or
                // external activation. Never cross that application on a click.
                // Owned editors/menus belong to the pane band, not an app boundary.
                let mut above = GetWindow(hwnd, GW_HWNDPREV);
                let mut boundary = None;
                while !above.is_null() && above != peer {
                    if boundary.is_none() && IsWindowVisible(above) != 0 {
                        let mut owner = above;
                        while !owner.is_null() && !(is_desktop_layer(owner)
                            && GetWindowThreadProcessId(owner, std::ptr::null_mut()) == thread) {
                            owner = GetWindow(owner, GW_OWNER);
                        }
                        if owner.is_null() { boundary = Some(above); }
                    }
                    above = GetWindow(above, GW_HWNDPREV);
                }
                if above == peer && let Some(app) = boundary {
                    return Some(desktop_anchor(app));
                }
                let mut previous = GetWindow(peer, GW_HWNDPREV);
                if previous == hwnd { previous = GetWindow(hwnd, GW_HWNDPREV); }
                return Some(desktop_anchor(previous));
            }
            peer = GetWindow(peer, GW_HWNDNEXT);
        }
        None
    }
}

/// Raise only within the desktop-pane band, including clicks on owned controls.
pub(super) fn raise_among_peers(hwnd: HWND) {
    unsafe {
        if !GetPropW(hwnd, DESKTOP_LAYER).is_null()
            && let Some(after) = desktop_insert_after(hwnd)
        {
            let previous = GetWindow(hwnd, GW_HWNDPREV);
            let in_place = if after == HWND_TOP {
                previous.is_null() || GetWindowLongW(previous, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
            } else {
                previous == after
            };
            if !in_place {
                crate::pane::render_trace(format_args!("hwnd={hwnd:?} raise among peers after={after:?} previous={previous:?}"));
                SetWindowPos(hwnd, after, 0, 0, 0, 0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            }
        }
    }
}

/// Raise once while preserving the topmost bit and subsequent desktop behavior.
pub(super) fn raise_once(hwnd: HWND) {
    desktop_diagnostics::sample(hwnd, "reveal-before", true);
    desktop_owner::refresh(hwnd);
    unsafe {
        let desktop = RemovePropW(hwnd, DESKTOP_LAYER);
        let was_visible = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let positioned = if is_pinned(hwnd) {
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, REORDER_WITHOUT_ACTIVATION)
        } else if !desktop.is_null() && (desktop_owner::shell_owned(hwnd)
            || luciddesk_window::composition::windows_before_11()) {
            desktop_owner::raise_above_apps(hwnd)
        } else if !desktop.is_null() && native_topmost(hwnd) {
            SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, REORDER_WITHOUT_ACTIVATION)
        } else {
            SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, REORDER_WITHOUT_ACTIVATION)
        };
        let error = if positioned == 0 { windows_sys::Win32::Foundation::GetLastError() } else { 0 };
        luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Info, "pane.desktop_state",
            "reveal native calls; hwnd={hwnd:?} show_previously_visible={was_visible} set_window_pos={positioned} error={error}");
        if !desktop.is_null() {
            if positioned != 0 { desktop_owner::mark_revealed(hwnd); }
            SetPropW(hwnd, DESKTOP_LAYER, desktop);
        }
        // An already-visible composition window may have no invalid region
        // after a Shell transition. Explicit reveal also requests fresh content.
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
    desktop_diagnostics::sample(hwnd, "reveal-after", true);
    desktop_owner::check_order();
}

pub fn set_layer(hwnd: HWND, always_on_top: bool) -> bool {
    // Settings refreshes (including the monitor renderer) can repeat the
    // current preference. Leave a one-shot reveal and peer order intact.
    if layer_matches(hwnd, always_on_top) { return true; }
    if always_on_top { desktop_owner::release_shortcut_owner(hwnd); }
    unsafe {
        // Suspend both policies while SetWindowPos dispatches synchronous messages.
        RemovePropW(hwnd, DESKTOP_LAYER);
        desktop_owner::clear_reveal(hwnd);
        let was_pinned = !RemovePropW(hwnd, PINNED_LAYER).is_null();
        let after = if always_on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let moved = SetWindowPos(hwnd, after, 0, 0, 0, 0, REORDER_WITHOUT_ACTIVATION);
        if !always_on_top {
            SetWindowPos(hwnd, desktop_insert_after(hwnd).unwrap_or(HWND_BOTTOM), 0, 0, 0, 0,
                REORDER_WITHOUT_ACTIVATION);
        }
        let layer = if always_on_top { PINNED_LAYER } else { DESKTOP_LAYER };
        let marked = SetPropW(hwnd, layer, 1usize as _) != 0;
        if was_pinned && !always_on_top {
            desktop_owner::unpinned();
        } else if always_on_top && !was_pinned {
            desktop_owner::check_order();
        }
        let applied = marked && layer_matches(hwnd, always_on_top);
        if !applied {
            luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Warn, "pane.layer",
                "pane={hwnd:?} pinned={always_on_top} moved={moved} marked={marked} native_topmost={}", native_topmost(hwnd));
        }
        applied
    }
}

fn layer_mismatch(hwnd: HWND) -> Option<bool> {
    if is_pinned(hwnd) {
        (!native_topmost(hwnd)).then_some(true)
    } else if is_desktop_layer(hwnd) && native_topmost(hwnd) {
        Some(false)
    } else {
        None
    }
}

// A pane can have an open menu and a queued replacement. Keep auto-hide and
// tab shortcuts suspended until every request completes or is dropped.
struct MenuActivity(Rc<std::cell::Cell<usize>>, HWND);
impl MenuActivity {
    fn begin(active: Rc<std::cell::Cell<usize>>, hwnd: HWND) -> Self {
        active.set(active.get() + 1);
        Self(active, hwnd)
    }
}
impl Drop for MenuActivity {
    fn drop(&mut self) {
        let remaining = self.0.get() - 1;
        self.0.set(remaining);
        if remaining == 0 {
            unsafe { PostMessageW(self.1, SYNC_POINTER, 0, 0); }
        }
    }
}

#[cfg(test)]
mod hit_tests;

// windows-window temporarily detaches its callback during reentrant dispatch. Non-client
// sizing must still be handled while DWM or collapse/resize calls synchronously reenter.
pub(super) unsafe extern "system" fn borderless_proc(
    hwnd: HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
    id: usize,
    _data: usize,
) -> isize {
    if matches!(message, WM_ACTIVATE | WM_NCACTIVATE | WM_LBUTTONDOWN | WM_NCLBUTTONDOWN | WM_ENTERSIZEMOVE | WM_EXITSIZEMOVE) {
        crate::pane::render_trace(format_args!("hwnd={hwnd:?} message={message:#x} wparam={wparam:#x}"));
    }
    if message == WM_WINDOWPOSCHANGING && lparam != 0 {
        let flags = unsafe { (*(lparam as *const WINDOWPOS)).flags };
        if flags & (SWP_SHOWWINDOW | SWP_HIDEWINDOW) != 0 {
            crate::pane::render_trace(format_args!("hwnd={hwnd:?} windowpos flags={flags:#x} visible={}", unsafe { IsWindowVisible(hwnd) }));
        }
    }
    if message == RUN_POSTED_ACTION {
        scheduling::run(hwnd, wparam);
        return 0;
    }
    if message == WM_WINDOWPOSCHANGED {
        let reordered = lparam != 0 && unsafe { (*(lparam as *const WINDOWPOS)).flags & SWP_NOZORDER == 0 };
        if desktop_owner::managed_pane(hwnd) {
            // A pinned window can be the only sibling notified during an
            // owner reorder, even when its own flag is still correct.
            if reordered || layer_mismatch(hwnd).is_some() {
                desktop_owner::check_order();
            }
        } else if layer_mismatch(hwnd).is_some() {
            post_action(hwnd, move || {
                if let Some(pinned) = layer_mismatch(hwnd) {
                    set_layer(hwnd, pinned);
                }
            });
        }
    }
    if message == WM_NCDESTROY {
        desktop_owner::detach(hwnd);
        desktop_diagnostics::stop(hwnd);
        super::peek::worker::owner_closed(hwnd as isize);
        scheduling::cancel(hwnd);
    }
    if message == WM_DESTROY && unsafe { !GetPropW(hwnd, CLOSING_PANE).is_null() } {
        return 0;
    }
    if message == WM_NCCALCSIZE {
        return 0;
    }
    // The composition surface owns the entire frame. DefWindowProc's classic
    // activation painting can flash over it on Windows 10.
    if message == WM_NCACTIVATE {
        return unsafe { windows_sys::Win32::UI::Shell::DefSubclassProc(hwnd, message, wparam, -1) };
    }
    if message == WM_NCPAINT { return 0; }
    if message == WM_ERASEBKGND { return 1; }
    unsafe {
        // An already-active pane can be covered by another pane without losing
        // activation. Its next click/drag need not send WM_MOUSEACTIVATE.
        // Handle interaction here, outside the model callback's borrow guards.
        if matches!(message, WM_MOUSEACTIVATE | WM_LBUTTONDOWN | WM_NCLBUTTONDOWN | WM_ENTERSIZEMOVE)
        {
            raise_among_peers(hwnd);
        }
        if message == WM_WINDOWPOSCHANGING && !GetPropW(hwnd, DESKTOP_LAYER).is_null()
            && !following_desktop(hwnd, (*(lparam as *const WINDOWPOS)).flags) {
            let position = &mut *(lparam as *mut WINDOWPOS);
            // Activating/destroying an owned popup can reposition every sibling
            // pane in the shared owner group. Those passive moves must not be
            // treated as requests to raise each sibling above the active pane.
            // Our explicit peer raises already specify SWP_NOOWNERZORDER.
            if position.flags & (SWP_NOACTIVATE | SWP_NOOWNERZORDER) == SWP_NOACTIVATE {
                position.flags |= SWP_NOZORDER;
            }
            if position.flags & SWP_NOZORDER == 0 {
                // Raising a pane must not reorder an owner and indirectly raise
                // other panes (including owned-window regression fixtures).
                position.flags |= SWP_NOOWNERZORDER;
                if let Some(after) = desktop_insert_after(hwnd) {
                    let previous = GetWindow(hwnd, GW_HWNDPREV);
                    if previous == after || (after == HWND_TOP && !previous.is_null()
                        && GetWindowLongW(previous, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0) {
                        position.flags |= SWP_NOZORDER;
                    } else {
                        position.hwndInsertAfter = after;
                    }
                } else if position.hwndInsertAfter != HWND_BOTTOM {
                    // The initial set_layer placement may use HWND_BOTTOM once.
                    // A lone pane has no peer to raise above on activation; keep
                    // its existing position instead of repeatedly sinking it.
                    position.flags |= SWP_NOZORDER;
                }
                crate::pane::render_trace(format_args!("hwnd={hwnd:?} desktop windowpos after={:?} flags={:#x}", position.hwndInsertAfter, position.flags));
            }
        }
        if message == WM_NCDESTROY {
            RemovePropW(hwnd, DESKTOP_LAYER);
            RemovePropW(hwnd, PINNED_LAYER);
            windows_sys::Win32::UI::Shell::RemoveWindowSubclass(hwnd, Some(borderless_proc), id);
        }
        windows_sys::Win32::UI::Shell::DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

#[allow(clippy::too_many_lines)]
pub fn create<F>(
    bounds: RectDip,
    model: Rc<RefCell<GroupModel>>,
    event: F,
) -> Result<Window, String>
where
    F: FnMut(Event) -> bool + 'static,
{
    let events = Rc::new(RefCell::new(event));
    let focus_generation = Rc::new(std::cell::Cell::new(0u64));
    let mut renderer = Renderer::new().map_err(|e| e.to_string())?;
    let mut surface: Option<Surface> = None;
    let mut visibility = super::visibility::Transition::default();
    let mut item_drag = interaction::ItemDrag::default();
    let mut last_item_click = None;
    let mut item_tooltip = ItemTooltip::default();
    let mut marquee: Option<super::marquee::Marquee> = None;
    let mut column_drag: Option<ColumnDrag> = None;
    let mut scrollbar_drag: Option<(bool, f32)> = None;
    let mut scrollbar_motion = super::animation::Motion::settled(0.0, std::time::Instant::now());
    let mut scrollbar_timer = super::frame_clock::FrameTimer::<4>::default();
    let mut fold_timer = super::frame_clock::FrameTimer::<2>::default();
    let mut scrollbar_animated = animations_enabled();
    let mut wheel_accum = 0.0_f32;
    let mut control_redraw = super::canvas::ControlRedraw::default();
    let mut ink_timer = ink_timer::InkTimer::default();
    let mut next_frame = Redraw::Full;
    let mut fold: Option<super::animation::Fold> = None;
    let mut pane_moved = false;
    let mut drag_clipped = shape::WindowShape::default();
    let mut move_origin: Option<super::snap::DragOrigin> = None;
    let mut auto_hide = super::auto_hide::AutoHide::default();
    let mut moving_or_sizing = false;
    let mut tab_press: Option<interaction::TabPress> = None;
    let menu_requests = Rc::new(std::cell::Cell::new(0));
    let mut paint_recovery = super::composition::PaintRecovery::default();
    let folder_viewport_pending = Rc::new(std::cell::Cell::new(false));
    let folder_viewport = Rc::new(std::cell::Cell::new(None));
    let mut gpu = PaneGpu::default();
    let model_init = Rc::clone(&model);
    let mut monitor = model.borrow().monitor.as_ref().map(|_| super::monitor::Client::new()).transpose()?;
    let inspect = std::env::var_os("LUCIDDESK_INSPECT").is_some();
    let window_title = format!("LucidDesk — {}", model.borrow().title);
    let prepared = Rc::new(std::cell::Cell::new(false));
    let show_prepared = Rc::clone(&prepared);
    let window = Window::new(&window_title)
        .quit_on_close(false)
        .size(bounds.width as i32, bounds.height as i32)
        .style(WS_POPUP | WS_THICKFRAME | WS_SYSMENU)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
        .on_message(move |raw, message, wparam, lparam| {
            let hwnd: HWND = raw.cast();
            super::shell_menu::press::observe(hwnd, message, wparam);
            if unsafe { common::defer_pane_show(hwnd, message, lparam, show_prepared.get()) } {
                return Some(0);
            }
            if let Some(visible) = visibility::from_message(hwnd, message, wparam) {
                if let Some(client) = &mut monitor
                    && let Ok(m) = model.try_borrow()
                    && client.sync(hwnd, visible, &m, false)
                {
                    invalidate(hwnd);
                }
                gpu.visibility_changed(hwnd, visible, show_prepared.get());
            }
            if message == PREVIEW_MATERIAL {
                if let Some(surface) = &mut surface {
                    surface.preview_pane(&model);
                }
                return Some(0);
            }
            if gpu.message(hwnd, message, wparam, || {
                control_redraw.sync(hwnd, false);
                ink_timer.cancel(hwnd);
                paint_recovery.cancel(hwnd);
                renderer.release_device_resources();
                if let Some(surface) = surface.take() { surface.retire(); }
            }) { return Some(0); }
            let minimizing = message == WM_SIZE && wparam == SIZE_MINIMIZED as usize;
            if minimizing || message == WM_DESTROY || (message == WM_SHOWWINDOW && wparam == 0) {
                ink_timer.cancel(hwnd);
                control_redraw.sync(hwnd, false);
            }
            if tab_press.is_some() && (matches!(message, WM_KILLFOCUS | WM_DESTROY | WM_RBUTTONDOWN)
                || (message == WM_SHOWWINDOW && wparam == 0)
                || (message == WM_KEYDOWN && wparam == 0x1b))
            {
                tab_press = None;
                unsafe {
                    if windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture() == hwnd { ReleaseCapture(); }
                }
                if message == WM_KEYDOWN { return Some(0); }
            }
            if message == TAB_CHANGED { folder_viewport.set(None); }
            if matches!(message, WM_PAINT | WM_WINDOWPOSCHANGED | WM_SHOWWINDOW | WM_SIZE | WM_DPICHANGED | TAB_CHANGED)
                && !minimizing && !folder_viewport_pending.get()
            {
                let read_key = move |model: &RefCell<GroupModel>| {
                    let model = model.borrow();
                    model.folder.is_some().then(|| super::folder::ViewportKey::read(hwnd, &model))
                };
                let key = read_key(&model);
                if key.is_some() && key != folder_viewport.get() {
                    let pending = Rc::clone(&folder_viewport_pending);
                    let viewport = Rc::clone(&folder_viewport);
                    let model = Rc::clone(&model);
                    let events = Rc::clone(&events);
                    if post_action(hwnd, move || {
                        // The callback consumes the live viewport, including changes while queued.
                        viewport.set(read_key(&model));
                        pending.set(false);
                        (events.borrow_mut())(Event::FolderViewport);
                    }) {
                        folder_viewport_pending.set(true);
                    }
                } else if key.is_none() {
                    folder_viewport.set(None);
                }
            }
            if minimizing || matches!(message, WM_MOUSEWHEEL | WM_MOUSEHWHEEL | TAB_CHANGED | WM_CANCELMODE
                | WM_KILLFOCUS | WM_RBUTTONDOWN | WM_KEYDOWN | WM_SYSKEYDOWN | WM_SHOWWINDOW)
            {
                last_item_click = None;
            }
            if matches!(message, WM_MOUSELEAVE | WM_NCMOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK
                | WM_RBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL | WM_KEYDOWN
                | WM_KILLFOCUS | WM_SHOWWINDOW | WM_SIZE | WM_ENTERSIZEMOVE
                | SYNC_POINTER | TAB_CHANGED | WM_DESTROY)
                || !model.borrow().icon_display.icon_only
            {
                item_tooltip.hide();
            }
            if message == WM_DESTROY { item_tooltip = ItemTooltip::default(); }
            if message == WM_PAINT && item_drag.press.is_none() {
                item_tooltip.refresh(hwnd, &model.borrow());
            }
            #[cfg(test)]
            if message == TEST_SURFACE_OPACITY {
                return Some(surface.as_ref().map_or(-1, |s| (s.current_opacity() * 1000.0) as isize));
            }
            #[cfg(test)]
            if message == TEST_HOST_BACKDROP {
                return Some(surface.as_ref().is_some_and(Surface::has_host_backdrop) as isize);
            }
            // A cold restore owns its entrance fade once a frame has been submitted.
            let visible_surface = surface.as_ref().filter(|_| gpu.active());
            let visibility_handled = visibility.message(hwnd, message, wparam, lparam, visible_surface, |_| {});
            if message != WM_DESTROY && message != WM_NCDESTROY {
                desktop_diagnostics::content(hwnd, message,
                    surface.as_ref().map(|s| s.current_opacity()), visibility.opacity());
            }
            if visibility_handled {
                return Some(0);
            }
            let refract = super::interface_flags::refract_wallpaper();
            if refract || visible_surface.is_some_and(|s| s.auto_ink || s.protect_text) {
                use super::acrylic::refraction::{FRAME, WATCH};
                let live_update = super::interface_flags::LIVE_REFRACTION.get()
                    && (message == FRAME || (message == WM_TIMER && wparam == WATCH));
                // The runtime refreshes the shared wallpaper once for all panes.
                if live_update && !gpu.active() && surface.as_ref().is_some_and(Surface::awaiting_first_glass) {
                    invalidate(hwnd);
                } else if (message == WM_MOVE || live_update)
                    && let Some(surface) = visible_surface
                {
                    let was_switching = surface.awaiting_glass_switch();
                    if let Ok(refracted) = surface.refresh_refraction(refract) {
                        if was_switching && !surface.awaiting_glass_switch() {
                            invalidate(hwnd);
                        }
                        if refracted && live_update {
                            ink_timer.after_refraction(hwnd, renderer.ink_redraw());
                        }
                        if renderer.sync_ink(surface) {
                            let redraw = renderer.ink_redraw();
                            let delay = if message == WM_MOVE {
                                std::time::Duration::ZERO
                            } else {
                                let delay = renderer.ink_delay(std::time::Instant::now());
                                ink_timer::wallpaper_delay(redraw, refracted, delay)
                            };
                            ink_timer.request(hwnd, redraw, delay);
                        } else if surface.protect_text && renderer.protection_scrim_changed() {
                            invalidate(hwnd);
                        }
                    } else {
                        invalidate(hwnd);
                    }
                }
            }
            if let Some(result) = super::theme::handle_pane_message(hwnd, message, surface.as_ref(), &model) {
                scrollbar_animated = animations_enabled();
                return Some(result);
            }
            if message == super::visibility::CLOSED {
                let events = Rc::clone(&events);
                defer_action(move || { (events.borrow_mut())(Event::ClosePane); });
                return Some(0);
            }
            let event = |value| (events.borrow_mut())(value);
            // Minimize can precede capture loss. Cancel against the old viewport
            // before a late button-up can persist a preview or commit a merge.
            if minimizing || matches!(message, WM_CAPTURECHANGED | WM_CANCELMODE) {
                if let Some(selection) = marquee.take() {
                    selection.restore(&mut model.borrow_mut());
                }
                renderer.marquee = None;
                tab_press = None;
                scrollbar_drag = None;
                model.borrow_mut().scrollbar.dragging = false;
                if let Some(drag) = column_drag.take() {
                    model.borrow_mut().folder_columns = drag.original;
                }
                model.borrow_mut().pressed_button = None;
                item_drag.finish_preview();
                if minimizing || message == WM_CANCELMODE {
                    moving_or_sizing = false;
                    move_origin = None;
                    unsafe { KillTimer(hwnd, 5); }
                    drag_clipped.hide(hwnd, false);
                    if pane_moved {
                        pane_moved = false;
                        event(Event::FinishPaneMove(false));
                    }
                    unsafe {
                        if windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture() == hwnd {
                            ReleaseCapture();
                        }
                    }
                }
                invalidate(hwnd);
                if !minimizing {
                    unsafe { PostMessageW(hwnd, SYNC_POINTER, 0, 0); }
                }
                return Some(0);
            }
            if message == SYNC_POINTER && wparam != 0 {
                auto_hide.reset(hwnd, wparam == MANUAL_COLLAPSE);
            }
            if message == WM_ENTERSIZEMOVE {
                moving_or_sizing = true;
                auto_hide.cancel(hwnd);
            } else if message == WM_EXITSIZEMOVE {
                moving_or_sizing = false;
            }
            let hover_tick = message == WM_TIMER && wparam == super::auto_hide::TIMER;
            if matches!(message, WM_MOUSEMOVE | WM_MOUSELEAVE | WM_NCMOUSEMOVE
                | WM_NCMOUSELEAVE
                | WM_ACTIVATE | WM_WINDOWPOSCHANGED | WM_EXITSIZEMOVE | SYNC_POINTER)
                || hover_tick
            {
                let (auto_hide_enabled, hover, collapsed) = {
                    let m = model.borrow();
                    (m.auto_hide, m.auto_hide_hover, m.collapsed)
                };
                let restore = if auto_hide_enabled {
                    super::auto_hide::Restore::AutoHide
                } else if hover {
                    super::auto_hide::Restore::Manual
                } else {
                    super::auto_hide::Restore::Off
                };
                if restore == super::auto_hide::Restore::Off || moving_or_sizing || menu_requests.get() != 0 || super::rename::active(hwnd)
                    || item_drag.press.is_some()
                    || unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture() } == hwnd
                {
                    auto_hide.cancel(hwnd);
                } else if let Some(collapse) = auto_hide.sync(hwnd, collapsed, restore, hover_tick) {
                    event(Event::AutoHideCollapsed(collapse));
                }
                if restore != super::auto_hide::Restore::Off && message == WM_NCMOUSEMOVE {
                    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE | TME_NONCLIENT,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe { TrackMouseEvent(&raw mut track); }
                }
            }
            match message {
                TAB_CHANGED => {
                    tab_press = None;
                    marquee = None;
                    renderer.marquee = None;
                    item_drag.finish_preview();
                    column_drag = None;
                    scrollbar_drag = None;
                    // The native window and its transient fold are shared by all tabs.
                    unsafe {
                        if windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture() == hwnd { ReleaseCapture(); }
                        PostMessageW(hwnd, SYNC_POINTER, 0, 0);
                    }
                    invalidate(hwnd);
                    Some(0)
                }
                WM_KEYDOWN if menu_requests.get() == 0 && unsafe {
                    windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11) < 0
                } && matches!(wparam, 0x09 | 0x54 | 0x57) => {
                    match wparam {
                        0x09 => {
                            let step = if unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) } < 0 { -1 } else { 1 };
                            let next = {
                                let model = model.borrow();
                                super::tabs::adjacent_from(&model, model.active_tab, step)
                            };
                            if let Some(next) = next { event(Event::SelectTab(next)); }
                        }
                        0x54 => { if model.borrow().folder.is_none() { event(Event::NewTab); } }
                        _ => { event(Event::CloseTab); }
                    }
                    Some(0)
                }
                WM_DISPLAYCHANGE => {
                    // The runtime supervisor restores the layout after displays settle.
                    invalidate(hwnd);
                    Some(0)
                }
                WM_SETFOCUS | WM_KILLFOCUS => {
                    let generation = focus_generation.get().wrapping_add(1);
                    focus_generation.set(generation);
                    model.borrow_mut().focused = message == WM_SETFOCUS;
                    if message == WM_SETFOCUS && model.borrow().selected.is_some() {
                        // Explorer may be synchronously sending this focus
                        // notification. Waiting for its posted filter work here
                        // would wait on the very thread awaiting our return.
                        let model = Rc::clone(&model);
                        let events = Rc::clone(&events);
                        let focus_generation = Rc::clone(&focus_generation);
                        post_action(hwnd, move || {
                            if focus_generation.get() != generation { return; }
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
                    Some(0)
                }
                SYNC_POINTER => {
                    sync_pointer(hwnd, &model);
                    // The nested menu loop may have validated WM_PAINT while
                    // this window's callback was suspended.
                    invalidate(hwnd);
                    Some(0)
                }
                WM_NCMOUSEMOVE => {
                    // Registering client leave tracking from the non-client
                    // border immediately posts WM_MOUSELEAVE. Never re-arm it
                    // here or in WM_MOUSELEAVE, which would flood the queue.
                    update_pointer(hwnd, &model, None);
                    None
                }
                WM_MOUSEACTIVATE => {
                    Some(MA_ACTIVATE as isize)
                }
                WM_ACTIVATE => {
                    unsafe {
                        PostMessageW(hwnd, SYNC_POINTER, 0, 0);
                    }
                    None
                }
                WM_KEYDOWN if wparam == 0x1b && scrollbar_drag.is_some() => {
                    scrollbar_drag = None;
                    model.borrow_mut().scrollbar.dragging = false;
                    unsafe {
                        ReleaseCapture();
                    }
                    sync_pointer(hwnd, &model);
                    invalidate(hwnd);
                    Some(0)
                }
                WM_KEYDOWN if wparam == 0x1b && column_drag.is_some() => {
                    model.borrow_mut().folder_columns = column_drag.take().unwrap().original;
                    unsafe {
                        ReleaseCapture();
                    }
                    invalidate(hwnd);
                    Some(0)
                }
                WM_SETCURSOR if lparam as u16 == HTCLIENT as u16 => {
                    let mut pointer = POINT::default();
                    unsafe {
                        GetCursorPos(&raw mut pointer);
                        windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &raw mut pointer);
                    }
                    let cursor = if scrollbar_drag.is_some() {
                        IDC_ARROW
                    } else {
                        let viewport = Viewport::read(hwnd);
                        let (x, y) = viewport.point(pointer);
                        let m = model.borrow();
                        let grid = viewport.grid(&m);
                        if viewport.scrollbar_hit(&m, grid, x, y).is_some() {
                            IDC_ARROW
                        } else if column_drag.is_some()
                            || matches!(column_hit(&m, grid, x, y), Some(ColumnHit::Divider(_)))
                        {
                            IDC_SIZEWE
                        } else {
                            return None;
                        }
                    };
                    unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), cursor)); }
                    Some(1)
                }
                WM_KEYDOWN if wparam == 0x74 => {
                    event(Event::Refresh);
                    Some(0)
                }
                WM_NCRBUTTONDOWN if wparam == HTCAPTION as usize => Some(0),
                WM_NCRBUTTONUP if wparam == HTCAPTION as usize => {
                    // Caption messages already carry screen coordinates. Use the
                    // same deferred menu as client right-clicks, not a system menu.
                    unsafe { PostMessageW(hwnd, WM_CONTEXTMENU, hwnd as usize, lparam); }
                    Some(0)
                }
                WM_RBUTTONDOWN => {
                    if !super::rename::active(hwnd) {
                        context_menu::prepare(hwnd, point(lparam), &model.borrow());
                    }
                    None
                }
                WM_RBUTTONUP => {
                    let mut p = point(lparam);
                    unsafe {
                        ClientToScreen(hwnd, &raw mut p);
                        let packed = (usize::from(p.x as u16) | (usize::from(p.y as u16) << 16))
                            .cast_signed();
                        PostMessageW(hwnd, WM_CONTEXTMENU, hwnd as usize, packed);
                    }
                    Some(0)
                }
                WM_MOVING => {
                    pane_moved |= unsafe {
                        windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x01)
                    } < 0;
                    if let Some(origin) = &move_origin {
                        let mut pointer = POINT::default();
                        if unsafe { GetCursorPos(&raw mut pointer) } != 0 {
                            unsafe {
                                *(lparam as *mut RECT) = origin.proposal(pointer);
                            }
                        }
                    }
                    event(Event::Moving(lparam as *mut RECT));
                    if pane_moved {
                        unsafe { SetTimer(hwnd, 5, 40, None); }
                        let hidden = model.borrow().merge_occluded;
                        drag_clipped.hide(hwnd, hidden);
                    }
                    Some(1)
                }
                RESTORE_MERGE => {
                    model.borrow_mut().merge_occluded = false;
                    drag_clipped.hide(hwnd, false);
                    Some(0)
                }
                WM_TIMER if wparam == interaction::TAB_HOLD => {
                    if let Some(press) = &mut tab_press
                        && press.preview.is_none()
                        && press.held(std::time::Instant::now())
                        && unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture() } == hwnd
                    {
                        let mut screen = press.origin;
                        if unsafe { ClientToScreen(hwnd, &raw mut screen) } != 0 {
                            event(press.track(screen));
                        }
                    }
                    Some(0)
                }
                WM_TIMER if wparam == ink_timer::TIMER => {
                    ink_timer.fire(hwnd, renderer.ink_redraw());
                    Some(0)
                }
                WM_TIMER if wparam == super::monitor::TIMER => {
                    if let Some(client) = &mut monitor
                        && client.sync(hwnd, drawable(hwnd), &model.borrow(), true)
                    {
                        invalidate(hwnd);
                    }
                    Some(0)
                }
                WM_TIMER if wparam == 5 => {
                    if pane_moved {
                        event(Event::PreviewPaneMove);
                        let hidden = model.borrow().merge_occluded;
                        drag_clipped.hide(hwnd, hidden);
                    }
                    Some(0)
                }
                _ if control_redraw.tick_region(hwnd, message, wparam, lparam, next_frame.region()) => {
                    Some(0)
                }
                _ if scrollbar_timer.tick(hwnd, message, wparam, lparam) => {
                    let prev = model.borrow().scrollbar.expansion;
                    update_scrollbar_animation(
                        hwnd,
                        &model,
                        &mut scrollbar_motion,
                        scrollbar_animated,
                        &mut scrollbar_timer,
                    );
                    if (model.borrow().scrollbar.expansion - prev).abs() > 0.0005 {
                        invalidate(hwnd);
                    }
                    Some(0)
                }
                WM_TIMER if hover_tick => Some(0),
                ANIMATE_FOLD => {
                    // A newer request may already have reversed this transition.
                    let collapsed = wparam != 0;
                    if collapsed != model.borrow().collapsed { return Some(0); }
                    let enabled = animations_enabled();
                    let target_height = f32::from_bits(lparam as u32);
                    let target_reveal = if collapsed { 0.0 } else { 1.0 };
                    if !enabled || !fold_timer.start(hwnd) {
                        fold_timer.stop(hwnd);
                        fold = None;
                        model.borrow_mut().reveal = target_reveal;
                        let bounds = client(hwnd);
                        let height = (target_height * scale(hwnd)).round() as i32;
                        unsafe {
                            if height != bounds.bottom {
                                SetWindowPos(
                                    hwnd,
                                    std::ptr::null_mut(),
                                    0,
                                    0,
                                    bounds.right,
                                    height,
                                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                                );
                            }
                        }
                        invalidate(hwnd);
                        return Some(0);
                    }
                    let current_reveal = model.borrow().reveal;
                    fold = Some(super::animation::Fold::new(
                        client(hwnd).bottom as f32 / scale(hwnd),
                        target_height,
                        current_reveal,
                        target_reveal,
                        std::time::Instant::now(),
                        super::animation::FOLD_DURATION,
                    ));
                    Some(0)
                }
                _ if fold_timer.tick(hwnd, message, wparam, lparam) => {
                    if let Some(animation) = &fold {
                        let (height, reveal, done) = animation.sample(std::time::Instant::now());
                        let prev_reveal = {
                            let mut m = model.borrow_mut();
                            let prev = m.reveal;
                            m.reveal = reveal;
                            prev
                        };
                        let bounds = client(hwnd);
                        let height = (height * scale(hwnd)).round() as i32;
                        let resized = height != bounds.bottom;
                        if resized {
                            unsafe {
                                SetWindowPos(
                                    hwnd,
                                    std::ptr::null_mut(),
                                    0,
                                    0,
                                    bounds.right,
                                    height,
                                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                                );
                            }
                        }
                        if resized || (prev_reveal - reveal).abs() > 0.0005 || done {
                            invalidate(hwnd);
                        }
                        if done {
                            fold = None;
                            fold_timer.stop(hwnd);
                        }
                    } else {
                        fold_timer.stop(hwnd);
                    }
                    Some(0)
                }
                WM_DESTROY => {
                    control_redraw.sync(hwnd, false);
                    scrollbar_timer.stop(hwnd);
                    fold_timer.stop(hwnd);
                    fold = None;
                    unsafe {
                        auto_hide.cancel(hwnd);
                        KillTimer(hwnd, 5);
                    }
                    if pane_moved { event(Event::FinishPaneMove(false)); }
                    // The supervisor can recreate a surface destroyed with Explorer.
                    Some(0)
                }
                WM_NCCALCSIZE | WM_ERASEBKGND => Some(0),
                WM_NCHITTEST => {
                    let mut p = point(lparam);
                    unsafe {
                        windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &raw mut p);
                    }
                    let r = client(hwnd);
                    let m = model.borrow();
                    let hit = pane_hit(r, p, scale(hwnd), &m);
                    Some(isize::try_from(hit).unwrap_or_default())
                }
                WM_SYSCOMMAND if model.borrow().locked && matches!(wparam as u32 & 0xfff0, SC_MOVE | SC_SIZE) => {
                    Some(0)
                }
                WM_GETMINMAXINFO => {
                    let info = unsafe { &mut *(lparam as *mut MINMAXINFO) };
                    let m = model.borrow();
                    let cell = m.resize_cell();
                    let viewport = Viewport::read(hwnd);
                    let s = viewport.scale;
                    if let Some(options) = &m.monitor {
                        let (width, height) = options.minimum(m.collapsed);
                        info.ptMinTrackSize.x = (width * s).ceil() as i32;
                        info.ptMinTrackSize.y = (height * s).ceil() as i32;
                        return Some(0);
                    }
                    let first_row = m.minimum_row_content(viewport.grid(&m));
                    let (width, height) = super::layout::pane_minimum(
                        cell, m.collapsed, m.tabs.len() > 1, first_row);
                    info.ptMinTrackSize.x = (width * s).ceil() as i32;
                    info.ptMinTrackSize.y = (height * s).ceil() as i32;
                    Some(0)
                }
                WM_SIZING => {
                    let rect = unsafe { &mut *(lparam as *mut RECT) };
                    let proposal = *rect;
                    let m = model.borrow();
                    if m.is_list() || m.items.is_empty() || m.free_layout {
                        drop(m);
                        event(Event::Sizing(rect, proposal, wparam as u32));
                        return Some(1);
                    }
                    let s = scale(hwnd);
                    // Resolve columns first on corner drags, then measure the final row.
                    let horizontal = match wparam as u32 {
                        WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT => Some(WMSZ_LEFT),
                        WMSZ_RIGHT | WMSZ_TOPRIGHT | WMSZ_BOTTOMRIGHT => Some(WMSZ_RIGHT),
                        _ => None,
                    };
                    if let Some(edge) = horizontal {
                        super::layout::resize_pane(
                            rect,
                            edge,
                            m.resize_cell(),
                            s,
                            m.collapsed,
                            &[],
                        );
                    }
                    let proposed_grid = m.grid(
                        (rect.right - rect.left) as f32 / s,
                        (rect.bottom - rect.top) as f32 / s,
                    );
                    let rows = m.resize_rows(proposed_grid, (rect.bottom - rect.top) as f32 / s);
                    super::layout::resize_pane(
                        rect,
                        wparam as u32,
                        m.resize_cell(),
                        s,
                        m.collapsed,
                        &rows,
                    );
                    drop(m);
                    // Peer alignment wins over content-grid snapping, using the
                    // unsnapped Windows proposal to preserve the release distance.
                    event(Event::Sizing(rect, proposal, wparam as u32));
                    Some(1)
                }
                WM_PAINT => {
                    if let Some(client) = &mut monitor {
                        client.sync(hwnd, drawable(hwnd), &model.borrow(), false);
                    }
                    update_scrollbar_animation(
                        hwnd,
                        &model,
                        &mut scrollbar_motion,
                        scrollbar_animated,
                        &mut scrollbar_timer,
                    );
                    let mut ps = PAINTSTRUCT::default();
                    unsafe {
                        BeginPaint(hwnd, &raw mut ps);
                        EndPaint(hwnd, &raw const ps);
                    }
                    let r = client(hwnd);
                    ink_timer.cancel(hwnd);
                    let previous = next_frame;
                    let update = previous.update(ps.rcPaint, r.right, r.bottom);
                    // A skipped or failed presentation must retry with a complete frame.
                    next_frame = Redraw::Full;
                    let mut controls_playing = false;
                    let mut scroll_changed = false;
                    if r.right > 0 && r.bottom > 0 && gpu.can_paint(hwnd) {
                        let s = scale(hwnd);
                        // Keep the real view and its event target intact while painting
                        // the siblings left behind by a temporarily detached tab.
                        let (lift, projected) = tab_press.as_ref()
                            .and_then(|p| p.preview.as_ref())
                            .map(|p| { let p = p.borrow(); (p.lift, p.source()) })
                            .unwrap_or_default();
                        renderer.lift_tab(lift);
                        let drawing = projected.as_ref().unwrap_or(&model);
                        let radius = super::interface_flags::pane_corner_radius(drawing.borrow().options.corner_radius);
                        paint_recovery.paint(hwnd, &mut surface, "pane.window", |surface| {
                            if let Some(old) = surface.take_if(|s| !s.is_current()) {
                                renderer.release_device_resources();
                                old.retire();
                            }
                            if surface.is_none() {
                                *surface = Some(gpu.new_surface(hwnd)?);
                            }
                            let surface = surface.as_mut().unwrap();
                            surface.apply_pane(windows::Win32::Foundation::HWND(hwnd), drawing)?;
                            let Some(target) =
                                surface.try_begin_frame(r.right as u32, r.bottom as u32)?
                            else {
                                gpu.defer_glass(surface)?;
                                return Ok::<_, windows::core::Error>(false);
                            };
                            drag_clipped.update(hwnd, r.right, r.bottom,
                                surface.fallback_corner_radius(radius), s);
                            renderer.sync_ink(surface);
                            renderer.item_menu_active = super::shell_menu::owns_item_menu(hwnd);
                            let composition_clip = surface.has_composition_clip();
                            let (next, presented) = renderer.paint_surface(
                                surface,
                                Paint {
                                    target: &target,
                                    width: r.right as u32,
                                    height: r.bottom as u32,
                                    scale: s,
                                    model: &drawing.borrow(),
                                    animate: scrollbar_animated && projected.is_none(),
                                    composition_clip,
                                },
                                moving_or_sizing || projected.is_some(),
                                previous,
                                update.filter(|_| gpu.active() && surface.partial_present()),
                            )?;
                            next_frame = next;
                            if presented {
                                if projected.is_none() {
                                    let mut model = model.borrow_mut();
                                    model.presented_light = renderer.frame_light;
                                    if let Some(position) = renderer.frame_scroll() {
                                        let old = model.scrollbar.presented.replace(position);
                                        scroll_changed = old.is_some_and(|previous| previous != position);
                                    }
                                }
                                controls_playing = matches!(next, Redraw::Full | Redraw::Items(_));
                                gpu.presented(hwnd, surface, &mut visibility, scrollbar_animated)?;
                            } else {
                                renderer.ink_queue_busy();
                            }
                            Ok(presented)
                        });
                        // Recovery drops the surface on errors. Its renderer can
                        // otherwise keep the failed context and textures alive.
                        if surface.is_none() {
                            renderer.release_device_resources();
                        }
                    }
                    control_redraw.sync(hwnd, controls_playing);
                    if matches!(next_frame, Redraw::Ink(_)) && drawable(hwnd) {
                        ink_timer.request(hwnd, next_frame, renderer.ink_delay(std::time::Instant::now()));
                    }
                    if scroll_changed && item_drag.press.is_none() && scrollbar_drag.is_none() {
                        if let Some(selection) = &mut marquee {
                            let mut current = POINT::default();
                            if selection.rect.is_some() && unsafe {
                                GetCursorPos(&raw mut current) != 0
                                    && windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &raw mut current) != 0
                            } {
                                update_marquee(hwnd, &mut model.borrow_mut(), selection, current);
                                renderer.marquee = selection.rect;
                                invalidate(hwnd);
                            }
                        } else {
                            sync_pointer(hwnd, &model);
                        }
                    }
                    Some(0)
                }
                WM_SIZE => {
                    let mut m = model.borrow_mut();
                    if fold.is_none() && !m.collapsed {
                        let viewport = Viewport::read(hwnd);
                        m.scroll = m.scroll.min(viewport.grid(&m).max_scroll(m.items.len()));
                        m.scroll_x = m.horizontal_offset(viewport.width);
                    }
                    drop(m);
                    invalidate(hwnd);
                    Some(0)
                }
                WM_DPICHANGED => {
                    let _ = crate::app_icon::apply(hwnd);
                    if lparam != 0 {
                        common::position(hwnd, unsafe { &*(lparam as *const RECT) }, 0);
                    }
                    invalidate(hwnd);
                    Some(0)
                }
                WM_EXITSIZEMOVE => {
                    unsafe { KillTimer(hwnd, 5); }
                    if pane_moved {
                        let commit = unsafe {
                            windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x1b)
                        } >= 0;
                        event(Event::FinishPaneMove(commit));
                    }
                    let hidden = model.borrow().merge_occluded;
                    drag_clipped.hide(hwnd, hidden);
                    pane_moved = false;
                    move_origin = None;
                    let Some(r) = common::layout_bounds(hwnd) else { return Some(0); };
                    let s = scale(hwnd);
                    event(Event::Geometry(RectDip::from_bounds(
                        r.left as f32 / s,
                        r.top as f32 / s,
                        (r.right - r.left) as f32 / s,
                        (r.bottom - r.top) as f32 / s,
                    )));
                    Some(0)
                }
                WM_ENTERSIZEMOVE => {
                    pane_moved = false;
                    // Finish the fold before manual geometry changes so an intermediate height
                    // cannot replace the persisted expanded size.
                    if let Some(animation) = fold.take() {
                        model.borrow_mut().reveal = animation.to_reveal;
                        fold_timer.stop(hwnd);
                        unsafe {
                            SetWindowPos(
                                hwnd,
                                std::ptr::null_mut(),
                                0,
                                0,
                                client(hwnd).right,
                                (animation.to * scale(hwnd)).round() as i32,
                                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                        }
                        invalidate(hwnd);
                    }
                    let mut bounds = RECT::default();
                    let mut pointer = POINT::default();
                    if unsafe { GetWindowRect(hwnd, &raw mut bounds) } != 0
                        && unsafe { GetCursorPos(&raw mut pointer) } != 0
                    {
                        move_origin = Some(super::snap::DragOrigin::new(bounds, pointer));
                    }
                    Some(0)
                }
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                    let previous = last_item_click.take();
                    let p = point(lparam);
                    let viewport = Viewport::read(hwnd);
                    let (x, y) = viewport.point(p);
                    let grid = viewport.grid(&model.borrow());
                    let double = message == WM_LBUTTONDBLCLK;
                    if double && y < grid.content_top {
                        return Some(0);
                    }
                    if model.borrow().monitor.is_some() && y >= HEADER {
                        unsafe { SetFocus(hwnd); }
                        return Some(0);
                    }
                    let hit = super::tabs::hit(&model.borrow(), viewport.width, x, y);
                    if let Some(hit) = hit {
                        tab_press = Some(interaction::TabPress::new(hwnd, hit, p, viewport.scale));
                        unsafe { SetFocus(hwnd); SetCapture(hwnd); }
                        return Some(0);
                    }
                    let bar = viewport.scrollbar_hit(&model.borrow(), grid, x, y);
                    if let Some(bar) = bar {
                        if double { return Some(0); }
                        let y = bar.axis(x, y);
                        let dragging = bar.on_thumb(y);
                        {
                            let mut m = model.borrow_mut();
                            m.hovered_item = None;
                            m.scrollbar.hovered = true;
                            m.scrollbar.dragging = dragging;
                            if !bar.horizontal {
                                m.scroll = m.visual_scroll().round().min(bar.max as f32) as usize;
                            }
                            if dragging {
                                scrollbar_drag = Some((bar.horizontal, y - bar.thumb_top));
                            } else {
                                if bar.horizontal { m.scroll_x = bar.page_to(m.scroll_x as usize, y) as f32; }
                                else { m.scroll = bar.page_to(m.scroll, y); }
                            }
                        }
                        unsafe {
                            SetFocus(hwnd);
                            if dragging {
                                SetCapture(hwnd);
                            }
                        }
                        track_client_leave(hwnd);
                        invalidate(hwnd);
                        return Some(0);
                    }
                    let column = column_hit(&model.borrow(), grid, x, y);
                    if let Some(hit) = column {
                        match hit {
                            ColumnHit::Divider(divider) => {
                                let m = model.borrow();
                                // Hidden or tiny columns can have equal pixel edges.
                                // Keep their stored fractions intact during the drag.
                                let proportions = m.folder_columns.unwrap_or_else(|| {
                                    let full = super::layout::list_columns(grid.cell_width);
                                    std::array::from_fn(|i| (full[i + 1] - full[i]) / (full[4] - full[0]))
                                });
                                column_drag = Some(ColumnDrag {
                                    divider,
                                    bounds: m.list_columns(grid.cell_width),
                                    original: m.folder_columns,
                                    proportions,
                                    visible: m.folder_visible_columns,
                                });
                                drop(m);
                                unsafe {
                                    SetFocus(hwnd);
                                    SetCapture(hwnd);
                                }
                            }
                            ColumnHit::Header(index) => {
                                event(Event::SortFolder(index as u8));
                            }
                            ColumnHit::Padding => {}
                        }
                        return Some(0);
                    }
                    if y < HEADER {
                        let button = model.borrow().header_button(viewport.width, x, y);
                        model.borrow_mut().pressed_button = button;
                        update_pointer(hwnd, &model, Some(p));
                        if button.is_some() {
                            unsafe {
                                SetCapture(hwnd);
                            }
                        }
                        invalidate(hwnd);
                    } else {
                        let selected = model.borrow().hit(grid, x, y, viewport.scale);
                        // Windows pairs clicks by time and position, not by the item
                        // under the pointer. A mismatched second down is a new click.
                        if double {
                            let Some(index) = selected else { return Some(0); };
                            if previous.as_ref() == Some(&model.borrow().items[index].identity) {
                                event(Event::Activate(index));
                                return Some(0);
                            }
                        }
                        let modifiers = super::keyboard::Modifiers::current();
                        let box_select = selected.is_none()
                            && model.borrow().folder.is_none()
                            && !model.borrow().collapsed;
                        if box_select {
                            marquee = Some(super::marquee::Marquee::new(p, &model.borrow(), modifiers.ctrl, modifiers.shift));
                        }
                        {
                            let mut m = model.borrow_mut();
                            if let Some(index) = selected {
                                if modifiers.ctrl
                                    || modifiers.shift
                                    || !m.selection.contains(&index)
                                {
                                    m.select_item(index, modifiers.ctrl, modifiers.shift);
                                }
                            } else if !modifiers.ctrl && !modifiers.shift {
                                m.clear_selection();
                            }
                        }
                        if selected.is_some() || box_select {
                            event(Event::PaneItemFocus);
                        }
                        item_drag.press = selected
                            .filter(|_| !modifiers.ctrl && !modifiers.shift)
                            .map(|index| (index, p, false));
                        if let Some(index) = selected {
                            let (cell_x, cell_y) = model.borrow().visual_cell(grid, index);
                            item_drag.offset = luciddesk_core::PointDip::new(x - cell_x, y - cell_y);
                        }
                        item_drag.identity =
                            selected.map(|index| model.borrow().items[index].identity.clone());
                        unsafe {
                            SetFocus(hwnd);
                            if item_drag.press.is_some() || box_select {
                                SetCapture(hwnd);
                            }
                        }
                        invalidate(hwnd);
                    }
                    Some(0)
                }
                WM_MOUSEMOVE => {
                    if let Some(selection) = &mut marquee {
                        let current = point(lparam);
                        let dpi = common::dpi(hwnd);
                        if selection.rect.is_some() || tab_drag_threshold(selection.start, current, dpi) {
                            update_marquee(hwnd, &mut model.borrow_mut(), selection, current);
                            renderer.marquee = selection.rect;
                            invalidate(hwnd);
                        }
                        return Some(0);
                    }
                    if let Some(press) = &mut tab_press {
                        let current = point(lparam);
                        if wparam as u32 & 1 == 0 || (!press.moved
                            && !tab_drag_threshold(press.origin, current, common::dpi(hwnd)))
                        {
                            return Some(0);
                        }
                        let mut screen = current;
                        if unsafe { ClientToScreen(hwnd, &raw mut screen) } == 0 { return Some(0); }
                        if press.held(std::time::Instant::now()) {
                            press.moved = true;
                            event(press.track(screen));
                        } else {
                            // Once movement wins the hold race, never change gesture mid-drag.
                            tab_press = None;
                            unsafe { ReleaseCapture(); }
                            if !model.borrow().locked {
                                let position = (screen.x as u16 as usize | ((screen.y as u16 as usize) << 16)) as isize;
                                unsafe { PostMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, position); }
                            }
                        }
                        return Some(0);
                    }
                    if let Some((horizontal, offset)) = scrollbar_drag {
                        let mut m = model.borrow_mut();
                        let viewport = Viewport::read(hwnd);
                        if let Some(bar) = viewport.scrollbar(&m, horizontal) {
                            let (x, y) = viewport.point(point(lparam));
                            let value = bar.drag_to(bar.axis(x, y), offset);
                            if horizontal { m.scroll_x = value as f32; } else { m.scroll = value; }
                        }
                        drop(m);
                        invalidate(hwnd);
                        return Some(0);
                    }
                    if let Some(drag) = &column_drag {
                        let x = point(lparam).x as f32 / scale(hwnd) - super::layout::PADDING;
                        model.borrow_mut().folder_columns = Some(super::columns::resize_visible(
                            drag.bounds,
                            drag.divider,
                            x,
                            drag.proportions,
                            drag.visible,
                        ));
                        unsafe {
                            SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_SIZEWE));
                        }
                        invalidate(hwnd);
                        return Some(0);
                    }
                    let item_changed = update_pointer(hwnd, &model, Some(point(lparam)));
                    track_client_leave(hwnd);
                    if item_drag.press.is_none() {
                        let m = model.borrow();
                        if item_changed && menu_requests.get() == 0 {
                            super::shell_menu::press::hover(hwnd, m.hovered_item.is_some(), wparam);
                        }
                        item_tooltip.update(hwnd, &m);
                    }
                    if let Some((index, start, moved)) = item_drag.press.as_mut() {
                        let current = item_drag.identity.as_ref().and_then(|identity| {
                            model
                                .borrow()
                                .items
                                .iter()
                                .position(|item| &item.identity == identity)
                        });
                        let Some(current) = current else {
                            return Some(0);
                        };
                        *index = current;
                        let p = point(lparam);
                        let starting = !*moved;
                        *moved |= (p.x - start.x).abs() > unsafe { GetSystemMetrics(SM_CXDRAG) }
                            || (p.y - start.y).abs() > unsafe { GetSystemMetrics(SM_CYDRAG) };
                        if *moved {
                            let mut screen = p;
                            unsafe {
                                ClientToScreen(hwnd, &raw mut screen);
                            }
                            if model.borrow().folder.is_some()
                                || super::drag_drop::over_external_window(screen)
                            {
                                let preview = drag_preview(hwnd, &model.borrow(), *index)
                                    .map(|(pixels, origin)| luciddesk_shell::FileDragImage {
                                        width: pixels.width,
                                        height: pixels.height,
                                        pixels: pixels.data,
                                        hotspot: windows::Win32::Foundation::POINT {
                                            x: start.x - origin.x,
                                            y: start.y - origin.y,
                                        },
                                    });
                                // Hand off once. PaneDropSource keeps a desktop release
                                // inside LucidDesk after Explorer shows drag feedback.
                                let grabbed = item_drag.identity.take().unwrap();
                                let offset = item_drag.offset;
                                item_drag.cancel();
                                unsafe {
                                    ReleaseCapture();
                                }
                                event(Event::FileDrag { grabbed, offset, image: preview });
                                return Some(0);
                            }
                            // A failed native preview must not retry on every pointer move.
                            if starting && let Some((pixels, origin)) = drag_preview(hwnd, &model.borrow(), *index) {
                                let hotspot = POINT {
                                    x: start.x - origin.x,
                                    y: start.y - origin.y,
                                };
                                item_drag.image = super::drag_drop::image::DragImage::new(
                                    hwnd, &pixels, screen, hotspot,
                                );
                            }
                            if let Some(image) = &item_drag.image {
                                image.move_to(screen);
                            }
                        }
                    }
                    Some(0)
                }
                WM_MOUSELEAVE => {
                    update_pointer(hwnd, &model, None);
                    Some(0)
                }
                WM_LBUTTONUP => {
                    if let Some(mut selection) = marquee.take() {
                        if selection.rect.is_some() {
                            update_marquee(hwnd, &mut model.borrow_mut(), &mut selection, point(lparam));
                        }
                        renderer.marquee = None;
                        unsafe { ReleaseCapture(); }
                        invalidate(hwnd);
                        return Some(0);
                    }
                    if let Some(press) = tab_press.take() {
                        let (dragging, tab, grab) = (press.moved, press.tab, press.grab);
                        drop(press);
                        unsafe { ReleaseCapture(); }
                        let mut p = point(lparam);
                        if dragging {
                            if unsafe { ClientToScreen(hwnd, &raw mut p) } != 0 {
                                event(Event::DropTab(tab, p, grab));
                            }
                            unsafe { PostMessageW(hwnd, SYNC_POINTER, 0, 0); }
                            return Some(0);
                        }
                        let scale = scale(hwnd);
                        let hit = super::tabs::hit(&model.borrow(), client(hwnd).right as f32 / scale, p.x as f32 / scale, p.y as f32 / scale);
                        if hit == Some(tab) { event(Event::SelectTab(tab)); }
                        return Some(0);
                    }
                    if scrollbar_drag.take().is_some() {
                        model.borrow_mut().scrollbar.dragging = false;
                        unsafe {
                            ReleaseCapture();
                        }
                        update_pointer(hwnd, &model, Some(point(lparam)));
                        invalidate(hwnd);
                        return Some(0);
                    }
                    if let Some(drag) = column_drag.take() {
                        let widths = model.borrow().folder_columns;
                        unsafe {
                            ReleaseCapture();
                        }
                        invalidate(hwnd);
                        if widths != drag.original {
                            if let Some(widths) = widths {
                                event(Event::SetFolderColumns(widths));
                            }
                        }
                        return Some(0);
                    }
                    let pressed = model.borrow_mut().pressed_button.take();
                    if let Some(button) = pressed {
                        let p = point(lparam);
                        let s = scale(hwnd);
                        let released = model.borrow().header_button(
                            client(hwnd).right as f32 / s,
                            p.x as f32 / s,
                            p.y as f32 / s,
                        );
                        unsafe {
                            ReleaseCapture();
                        }
                        update_pointer(hwnd, &model, Some(p));
                        invalidate(hwnd);
                        if released == Some(button) && model.borrow().header_button_enabled(button)
                        {
                            match button {
                                0 => {
                                    let collapsed = !model.borrow().collapsed;
                                    event(Event::SetCollapsed(collapsed));
                                }
                                1 => unsafe {
                                    PostMessageW(hwnd, WM_CONTEXTMENU, 0, -1);
                                },
                                2 => {
                                    event(Event::FolderBack);
                                }
                                3 => {
                                    event(Event::FolderHome);
                                }
                                _ => {}
                            }
                        }
                        return Some(0);
                    }
                    let old = item_drag.finish_preview();
                    unsafe {
                        ReleaseCapture();
                    }
                    if let Some((_, _, false)) = old {
                        let index = item_drag.take_target(&model);
                        if let Some(index) = index {
                            let mut m = model.borrow_mut();
                            last_item_click = Some(m.items[index].identity.clone());
                            m.select_item(index, false, false);
                        }
                        invalidate(hwnd);
                    }
                    if let Some((_, _, true)) = old {
                        let index = item_drag.take_target(&model);
                        let Some(index) = index else {
                            return Some(0);
                        };
                        let mut p = point(lparam);
                        unsafe {
                            ClientToScreen(hwnd, &raw mut p);
                        }
                        event(Event::Drop { index, point: p, offset: item_drag.offset });
                    }
                    Some(0)
                }
                WM_NCLBUTTONDBLCLK => {
                    if wparam == HTCAPTION as usize {
                        event(Event::RenameTitle);
                    }
                    Some(0)
                }
                WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                    let delta = point(wparam.cast_signed()).y;
                    let mut m = model.borrow_mut();
                    let horizontal = message == WM_MOUSEHWHEEL || wparam & 4 != 0;
                    if horizontal {
                        let direction = if message == WM_MOUSEHWHEEL { delta } else { -delta };
                        let width = Viewport::read(hwnd).width;
                        let max = m.horizontal_max(width);
                        m.scroll_x = (m.horizontal_offset(width) + direction as f32 / 120.0 * 48.0).clamp(0.0, max);
                    } else {
                        wheel_accum += -delta as f32;
                        let step = if m.free_layout && !m.is_list() { 32.0 } else { 1.0 };
                        let ticks = (wheel_accum / 120.0).trunc();
                        if ticks != 0.0 {
                            wheel_accum -= ticks * 120.0;
                            let max = Viewport::read(hwnd).grid(&m).max_scroll(m.items.len());
                            m.scroll = (m.scroll as f32 + ticks * step)
                                .clamp(0.0, max as f32)
                                .round() as usize;
                        }
                    }
                    drop(m);
                    if let Some(selection) = &mut marquee {
                        if selection.rect.is_some() {
                            let mut current = point(lparam);
                            unsafe { windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &raw mut current); }
                            update_marquee(hwnd, &mut model.borrow_mut(), selection, current);
                            renderer.marquee = selection.rect;
                        }
                    }
                    invalidate(hwnd);
                    Some(0)
                }
                WM_KEYUP if wparam == usize::from(VK_APPS) => Some(0),
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    use super::keyboard::{self, Command, Modifiers};
                    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_LEFT;
                    let modifiers = Modifiers::current();
                    if model.borrow().folder.is_some()
                        && model.borrow().renaming.is_none()
                        && modifiers.alt
                        && !modifiers.ctrl
                        && !modifiers.shift
                        && wparam as u16 == VK_LEFT
                    {
                        event(Event::FolderBack);
                        return Some(0);
                    }
                    if model.borrow().renaming.is_some() {
                        return None;
                    }
                    let repeated = lparam & (1 << 30) != 0;
                    let Some(command) = u16::try_from(wparam).ok().and_then(|key| {
                        if super::peek::matches(key, &modifiers, repeated) {
                            Some(Command::Peek)
                        } else {
                            keyboard::command(key, &modifiers, repeated)
                        }
                    }) else {
                        return None;
                    };
                    match command {
                        Command::Cancel => {
                            if let Some(selection) = marquee.take() {
                                selection.restore(&mut model.borrow_mut());
                                renderer.marquee = None;
                                unsafe { ReleaseCapture(); }
                            } else if item_drag.press.take().is_some() {
                                item_drag.cancel();
                                unsafe {
                                    ReleaseCapture();
                                }
                            } else {
                                model.borrow_mut().clear_selection();
                            }
                            invalidate(hwnd);
                        }
                        Command::Open => {
                            event(Event::ActivateSelection);
                        }
                        Command::Peek => {
                            event(Event::Peek);
                        }
                        Command::Rename => {
                            let identity = {
                                let m = model.borrow();
                                if m.selection.len() == 1 {
                                    m.selection
                                        .first()
                                        .and_then(|i| m.items.get(*i))
                                        .map(|i| i.identity.clone())
                                } else {
                                    None
                                }
                            };
                            if let Some(identity) = identity {
                                event(Event::RenameItem(identity));
                            }
                        }
                        Command::SelectAll => {
                            model.borrow_mut().select_all();
                            if !model.borrow().selection.is_empty() {
                                event(Event::PaneItemFocus);
                            }
                            invalidate(hwnd);
                        }
                        Command::ToggleSelection => {
                            let mut m = model.borrow_mut();
                            let index = m.selected.or_else(|| (!m.items.is_empty()).then_some(0));
                            if let Some(index) = index {
                                m.select_item(index, true, false);
                            }
                            drop(m);
                            if index.is_some() {
                                event(Event::PaneItemFocus);
                            }
                            invalidate(hwnd);
                        }
                        Command::Refresh => {
                            event(Event::Refresh);
                        }
                        Command::File(command) => {
                            event(Event::FileCommand(command));
                        }
                        Command::Menu => unsafe {
                            PostMessageW(hwnd, WM_CONTEXTMENU, hwnd as usize, -1);
                        },
                        Command::Navigate(key) => {
                            let mut m = model.borrow_mut();
                            if m.collapsed {
                                return Some(0);
                            }
                            let viewport = Viewport::read(hwnd);
                            let grid = viewport.grid(&m);
                            let next = m.next_selection(key, grid);
                            if let Some(next) = next {
                                if modifiers.ctrl && !modifiers.shift {
                                    if m.selection_anchor.is_none() {
                                        m.selection_anchor = m.selected;
                                    }
                                    m.selected = Some(next);
                                } else {
                                    m.select_item(next, modifiers.ctrl, modifiers.shift);
                                }
                                m.ensure_visible(grid, next, viewport.scale);
                            }
                            drop(m);
                            if next.is_some() {
                                event(Event::PaneItemFocus);
                            }
                            invalidate(hwnd);
                        }
                    }
                    Some(0)
                }
                WM_CONTEXTMENU => {
                    if lparam == -1 && menu_requests.get() != 0 {
                        return Some(0);
                    }
                    let activity = MenuActivity::begin(Rc::clone(&menu_requests), hwnd);
                    auto_hide.cancel(hwnd);
                    let model = Rc::clone(&model);
                    let events = Rc::clone(&events);
                    let request =
                        context_menu::Request::capture(hwnd, wparam, lparam, &model.borrow(), &renderer);
                    super::shell_menu::defer(move || {
                        let _activity = activity;
                        request.show(&model, &events);
                        desktop_owner::check_after_menu();
                    });
                    Some(0)
                }
                WM_CLOSE => {
                    let events = Rc::clone(&events);
                    defer_action(move || { (events.borrow_mut())(Event::ClosePane); });
                    Some(0)
                }
                WM_SYSCOMMAND if wparam & 0xfff0 == SC_CLOSE as usize => {
                    unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0); }
                    Some(0)
                }
                _ => None,
            }
        })
        .create()
        .map_err(|e| e.to_string())?;
    let hwnd = window.hwnd().cast();
    unsafe { crate::window_visibility::prepare_canvas(hwnd); }
    crate::app_icon::apply(hwnd)?;
    let s = scale(hwnd);
    unsafe {
        if !inspect {
            attach_desktop(hwnd);
            SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        if windows_sys::Win32::UI::Shell::SetWindowSubclass(hwnd, Some(borderless_proc), 1, 0) == 0
        {
            return Err(crate::i18n::text("ui-could-not-initialize-borderless-group-window").into());
        }
        let class_style = GetClassLongPtrW(hwnd, GCL_STYLE);
        SetClassLongPtrW(
            hwnd,
            GCL_STYLE,
            (class_style | CS_DBLCLKS as usize).cast_signed(),
        );
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            (bounds.x * s) as i32,
            (bounds.y * s) as i32,
            (bounds.width * s) as i32,
            ((if model_init.borrow().collapsed {
                HEADER
            } else {
                bounds.height
            }) * s) as i32,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        if model_init.borrow().auto_hide || model_init.borrow().collapsed {
            PostMessageW(hwnd, SYNC_POINTER, 0, 0);
        }
    }
    invalidate(hwnd);
    // Bootstrap the transparent composition content before the first visible frame.
    unsafe {
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        start_desktop(hwnd);
        prepared.set(true);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    start_desktop_diagnostics(hwnd);
    Ok(window)
}


#[track_caller]
pub(super) fn defer_error(owner: isize, component: &str, message: String) {
    // Do not fall back to an inline dialog on scheduling failure: the caller
    // may still own an event callback. Its diagnostic log retains the error.
    let (reason, detail) = crate::error_report::user_reason_and_detail(&message);
    let details = crate::error_report::record(component, &detail);
    defer_action(move || {
        crate::error_report::show_recorded(owner, crate::i18n::text("error-operation-title"), &reason, &details);
    });
}
