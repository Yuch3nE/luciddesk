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
use luciddesk_ui::controls::motion::animations_enabled;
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
mod messages;
mod scheduling;
mod ink_timer;
mod desktop_owner;
mod desktop_diagnostics;
#[cfg(test)]
mod error_tests;
pub(super) use desktop_diagnostics::start as start_desktop_diagnostics;
pub(super) use desktop_owner::{
    attach as attach_desktop, defer_search_layout, following_desktop, start as start_desktop,
    wallpaper_sources_changed, window_order,
};
pub(super) use scheduling::{defer_action, post_action, try_defer_action};
pub(super) use shape::WindowShape;
pub(super) use input::{Viewport, drop_destination};
use input::{
    ColumnDrag, ColumnHit, ItemTooltip, column_hit, drag_preview, pane_hit, sync_pointer,
    tab_drag_threshold, track_client_leave, update_marquee, update_pointer, update_scrollbar_animation,
};
#[cfg(test)]
use input::frame_hit;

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

/// Hold the pane hidden until initialization, drop registration and any new
/// workspace entry have succeeded. Dropping an unshown window cancels creation.
pub(super) struct FirstShow(Rc<std::cell::Cell<bool>>);

impl FirstShow {
    pub(super) fn show(self, window: &Window) {
        let hwnd = window.hwnd().cast();
        invalidate(hwnd);
        // Bootstrap the transparent composition content before the first visible frame.
        unsafe {
            SendMessageW(hwnd, WM_PAINT, 0, 0);
            start_desktop(hwnd);
            self.0.set(true);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        start_desktop_diagnostics(hwnd);
    }
}

#[cfg(test)]
pub fn create<F>(
    bounds: RectDip,
    model: Rc<RefCell<GroupModel>>,
    event: F,
) -> Result<Window, String>
where
    F: FnMut(Event) -> bool + 'static,
{
    let (window, first_show) = prepare(bounds, &model, event)?;
    first_show.show(&window);
    Ok(window)
}

pub(super) fn caption(title: &str) -> String {
    format!("LucidDesk — {title}")
}

pub(super) fn prepare<F>(
    bounds: RectDip,
    model: &Rc<RefCell<GroupModel>>,
    event: F,
) -> Result<(Window, FirstShow), String>
where
    F: FnMut(Event) -> bool + 'static,
{
    let inspect = std::env::var_os("LUCIDDESK_INSPECT").is_some();
    let window_title = caption(&model.borrow().title);
    let prepared = Rc::new(std::cell::Cell::new(false));
    let mut pane = messages::PaneWindow::new(Rc::clone(model), event, Rc::clone(&prepared))?;
    let window = Window::new(&window_title)
        .quit_on_close(false)
        .size(bounds.width as i32, bounds.height as i32)
        .style(WS_POPUP | WS_THICKFRAME | WS_SYSMENU)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
        .on_message(move |raw, message, wparam, lparam| pane.dispatch(raw.cast(), message, wparam, lparam))
        .create()
        .map_err(|e| e.to_string())?;
    let hwnd = window.hwnd().cast();
    unsafe { luciddesk_window::visibility::prepare_canvas(hwnd); }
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
            ((if model.borrow().collapsed {
                HEADER
            } else {
                bounds.height
            }) * s) as i32,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        if model.borrow().auto_hide || model.borrow().collapsed {
            PostMessageW(hwnd, SYNC_POINTER, 0, 0);
        }
    }
    Ok((window, FirstShow(prepared)))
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
