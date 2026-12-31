//! Keep top-level panes above the icon desktop and below ordinary applications.
use super::*;
use luciddesk_window::composition::windows_before_11;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use windows_sys::Win32::Graphics::Gdi::{MonitorFromRect, MONITOR_DEFAULTTONULL};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT};

const MANAGED: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.DesktopOwner");
const HOST: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.DesktopHost");
const RETURN_TO_HOST: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.ReturnToDesktopHost");
const REVEALED: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.Revealed");
// No original foreground window, or focus has since moved away from it.
const REVEAL_ACTIVE: HWND = 1usize as HWND;
const SHELL_OWNED: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.ShellOwnedPane");
const SHORTCUT_OWNER: windows_sys::core::PCWSTR = windows_sys::w!("LucidDesk.ShortcutOwner");

const SHORTCUT_WINDOW: Duration = Duration::from_millis(1_250);

// Shared by both Shell paths. Keep events from this press separate from
// candidates for return, even when two presses precede the first posted sync.
struct ShortcutCapture {
    until: Instant,
    previous: HashSet<usize>,
    // None until the first Z-order sample. A visible app can minimize
    // without either WinEvent, so keep checking it until it does.
    unresolved: Option<HashSet<usize>>,
}

// Only Windows 10 needs temporary owners and deferred EDIT layout.
#[derive(Clone, Copy)]
struct DesktopHandoff {
    foreground: usize,
    deadline: Instant,
    settling: bool,
}

impl DesktopHandoff {
    fn waiting(self, foreground: HWND, now: Instant) -> bool {
        now < self.deadline && (foreground.is_null() || foreground as usize == self.foreground)
    }

    fn delay(self, now: Instant) -> u32 {
        if self.settling {
            (self.deadline.saturating_duration_since(now).as_millis() as u32 + 1).max(USER_TIMER_MINIMUM)
        } else {
            USER_TIMER_MINIMUM
        }
    }
}

#[derive(Default)]
struct Watch {
    panes: Vec<usize>,
    timer: usize,
    pending: Option<(usize, usize)>,
    hooks: Vec<HWINEVENTHOOK>,
    retries: u8,
    capture: Option<ShortcutCapture>,
    handoff: Option<DesktopHandoff>,
    deferred_search: Option<usize>,
    desktop: [usize; 4],
    restored: HashSet<usize>,
    minimized: HashSet<usize>,
}

impl Watch {
    fn capturing(&self, now: Instant) -> bool {
        self.capture.as_ref().is_some_and(|capture| now < capture.until)
    }

    fn has_pending_return(&self) -> bool {
        self.panes.iter().any(|&pane| awaiting_desktop_return(pane as HWND))
    }

    fn start_timer(&mut self, delay: u32) -> bool {
        debug_assert_eq!(self.timer, 0);
        self.timer = unsafe { SetTimer(std::ptr::null_mut(), 0, delay, Some(dispatch)) };
        self.timer != 0
    }
}

fn mark_desktop_return(hwnd: HWND) {
    unsafe { SetPropW(hwnd, RETURN_TO_HOST, 1usize as _); }
}

fn clear_desktop_return(hwnd: HWND) {
    unsafe { RemovePropW(hwnd, RETURN_TO_HOST); }
}

fn awaiting_desktop_return(hwnd: HWND) -> bool {
    unsafe { !GetPropW(hwnd, RETURN_TO_HOST).is_null() }
}

thread_local! {
    static WATCH: RefCell<Watch> = RefCell::new(Watch::default());
    static UPDATING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static NEXT_REQUEST: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static SHORTCUT: std::cell::Cell<HHOOK> = const { std::cell::Cell::new(std::ptr::null_mut()) };
}

fn watch(hwnd: HWND) {
    WATCH.with_borrow_mut(|watch| {
        if !watch.panes.contains(&(hwnd as usize)) { watch.panes.push(hwnd as usize); }
    });
    ensure_hooks();
    request_sync();
}

fn ensure_hooks() {
    if WATCH.with_borrow(|watch| !watch.hooks.is_empty() || watch.panes.is_empty()) { return; }
    let hooks = register_hooks(WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    if hooks.is_empty() {
        luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Warn, "pane.desktop_owner",
            "WinEvent registration failed; retry with 5-second fallback");
    }
    WATCH.with_borrow_mut(|watch| watch.hooks = hooks);
}

fn register_hooks(flags: u32) -> Vec<HWINEVENTHOOK> {
    let mut hooks = Vec::new();
    // Process-independent subscriptions survive Explorer replacement. Leave
    // out focus, selection and location events between reorder and parent change.
    for (first, last) in [(EVENT_OBJECT_CREATE, EVENT_OBJECT_REORDER),
        (EVENT_OBJECT_PARENTCHANGE, EVENT_OBJECT_PARENTCHANGE),
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND)] {
        // Ordinary windows in our own process can also end Show Desktop.
        let hook_flags = if first < EVENT_OBJECT_CREATE {
            flags & !WINEVENT_SKIPOWNPROCESS
        } else {
            flags
        };
        let hook = unsafe { SetWinEventHook(first, last, std::ptr::null_mut(), Some(changed), 0, 0, hook_flags) };
        if hook.is_null() {
            for hook in hooks { unsafe { UnhookWinEvent(hook); } }
            return Vec::new();
        }
        hooks.push(hook);
    }
    hooks
}

fn relevant(event: u32, hwnd: HWND, object: i32, child: i32) -> bool {
    if hwnd.is_null() || child != 0 || (object != OBJID_WINDOW && object != OBJID_CLIENT)
        || !matches!(event, EVENT_OBJECT_CREATE..=EVENT_OBJECT_REORDER
            | EVENT_OBJECT_PARENTCHANGE | EVENT_SYSTEM_FOREGROUND) {
        return false;
    }
    if WATCH.with_borrow(|watch| watch.desktop.contains(&(hwnd as usize))) { return true; }
    if event == EVENT_SYSTEM_FOREGROUND && WATCH.with_borrow(Watch::has_pending_return) {
        return true;
    }
    has_class(hwnd, &["Progman", "WorkerW", "SHELLDLL_DefView"])
}

fn has_class(hwnd: HWND, names: &[&str]) -> bool {
    let mut class = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) }.max(0) as usize;
    names.iter().any(|name| {
        class[..len].iter().copied().eq(name.encode_utf16())
    })
}

unsafe extern "system" fn changed(hook: HWINEVENTHOOK, event: u32, hwnd: HWND,
    object: i32, child: i32, _: u32, _: u32) {
    if !WATCH.with_borrow(|watch| watch.hooks.contains(&hook)) { return; }
    // A previously hidden window can join the transition. Only enqueue
    // the handle here; the posted Z order filters out child windows.
    if event == EVENT_OBJECT_SHOW && object == OBJID_WINDOW && child == 0 && !hwnd.is_null() {
        WATCH.with_borrow_mut(|watch| {
            if let Some(pending) = watch.capture.as_mut().and_then(|c| c.unresolved.as_mut()) {
                pending.insert(hwnd as usize);
            }
        });
    }
    if event == EVENT_SYSTEM_MINIMIZESTART && object == OBJID_WINDOW && child == 0 {
        // The app can minimize between the last posted sync and a second
        // Win+D. Record only a candidate, never reorder from this callback.
        WATCH.with_borrow_mut(|watch| {
            if !hwnd.is_null() && watch.capturing(Instant::now()) {
                watch.minimized.insert(hwnd as usize);
            }
        });
    } else if event == EVENT_SYSTEM_MINIMIZEEND && object == OBJID_WINDOW && child == 0 {
        let pending = WATCH.with_borrow_mut(|watch| {
            // From a regular app, the restore can precede both the desktop
            // foreground event and the first per-pane return marker.
            if hwnd.is_null() || (!watch.capturing(Instant::now()) && !watch.has_pending_return()) {
                return false;
            }
            watch.restored.insert(hwnd as usize);
            true
        });
        if pending { request_sync(); }
    } else if relevant(event, hwnd, object, child) {
        // Never discover the desktop or reorder windows from the WinEvent
        // callback: Explorer may still be in the middle of a transition.
        request_sync();
    } else if event == EVENT_SYSTEM_FOREGROUND && !hwnd.is_null() {
        check_order();
    }
}

// An ordinary Z-order change needs one deferred check, not a new series
// of Explorer settle timers. Keep any existing host recovery in progress.
pub(super) fn check_order() {
    if !UPDATING.with(|busy| busy.get()) {
        queue_sync(false);
    }
}

fn layers_differ(panes: &[usize]) -> bool {
    panes.iter().any(|&pane| layer_mismatch(pane as HWND).is_some())
}

// Destroying an owned topmost popup can finish without a pane receiving
// WM_WINDOWPOSCHANGED. Avoid a full desktop scan when all flags still match.
pub(super) fn check_after_menu() {
    if WATCH.with_borrow(|watch| watch.pending.is_none() && layers_differ(&watch.panes)) {
        check_order();
    }
}

pub(super) fn request_sync() {
    queue_sync(true);
}

fn queue_sync(retry: bool) {
    let request = WATCH.with_borrow_mut(|watch| {
        let &pane = watch.panes.first()?;
        if retry {
            watch.retries = 2;
            if watch.timer != 0 {
                unsafe { KillTimer(std::ptr::null_mut(), std::mem::take(&mut watch.timer)); }
            }
        }
        if watch.pending.is_some() { return None; }
        let token = NEXT_REQUEST.with(|next| {
            let token = next.get().wrapping_add(1);
            next.set(token);
            token
        });
        watch.pending = Some((pane, token));
        watch.pending
    });
    let Some((pane, token)) = request else { return; };
    // Fresh Shell events must not wait behind 250/1000 ms settle timers.
    // Posted work runs outside the hook callback and is coalesced without
    // delaying it until the event stream becomes quiet.
    if !post_action(pane as HWND, move || {
        let active = WATCH.with_borrow_mut(|watch| {
            watch.pending.take_if(|request| *request == (pane, token)).is_some()
        });
        if active { run_sync(); }
    }) {
        WATCH.with_borrow_mut(|watch| watch.pending = None);
        schedule(USER_TIMER_MINIMUM);
        luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Warn, "pane.desktop_owner",
            "could not post immediate host synchronization; using timer fallback");
    }
}

fn schedule(delay: u32) {
    let failed = WATCH.with_borrow_mut(|watch| {
        if watch.panes.is_empty() || watch.pending.is_some() || watch.timer != 0 { return false; }
        !watch.start_timer(delay)
    });
    if failed {
        WATCH.with_borrow_mut(|watch| {
            watch.handoff = None;
            watch.capture = None;
        });
        update_shortcut_owners(std::ptr::null_mut(), false);
        resume_search_layout();
        luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Error,
            "pane.desktop_owner", "could not schedule desktop host synchronization");
    }
}

// The search EDIT is a separate foreground popup, owned directly by its
// pane. Keep the original HWND for focus transitions and layout deferral.
fn focused_pane(foreground: HWND) -> Option<HWND> {
    if foreground.is_null() { return None; }
    let owner = unsafe { GetWindow(foreground, GW_OWNER) };
    WATCH.with_borrow(|watch| {
        if watch.panes.contains(&(foreground as usize)) { return Some(foreground); }
        watch.panes.contains(&(owner as usize)).then_some(owner)
    })
}

fn begin_shortcut(handoff: Option<DesktopHandoff>) -> bool {
    let now = Instant::now();
    WATCH.with_borrow_mut(|watch| {
        let rapid = watch.capturing(now);
        // Rotate at keydown, not in the posted task. MINIMIZESTART can
        // arrive before that task runs. Leave the set merge to the task.
        watch.capture = Some(ShortcutCapture {
            until: now + SHORTCUT_WINDOW,
            previous: std::mem::take(&mut watch.minimized),
            unresolved: None,
        });
        watch.handoff = handoff;
        rapid
    })
}

// Windows 10 can raise WorkerW without delivering a foreground event.
// Only this path polls focus on the coalesced timer.
fn follow_shortcut(foreground: HWND) {
    begin_shortcut(Some(DesktopHandoff {
        foreground: foreground as usize,
        deadline: Instant::now() + SHORTCUT_WINDOW,
        settling: false,
    }));
    request_sync();
}

fn sync_shortcut(owner: HWND, foreground: HWND, now: Instant) {
    let handoff = WATCH.with_borrow_mut(|watch| {
        if let Some(capture) = &mut watch.capture {
            watch.restored.extend(std::mem::take(&mut capture.previous));
        }
        watch.handoff
    });
    let Some(mut handoff) = handoff else { return; };
    let previous = handoff.foreground as HWND;
    let pane = focused_pane(previous);
    // WorkerW can take focus between two passive moves of the search EDIT
    // and its pane. Keep the group intact through the first Shell settle
    // interval so the second move isn't rejected by either window.
    if !handoff.settling && now < handoff.deadline && !owner.is_null()
        && foreground == owner && previous != owner && pane.is_some_and(|hwnd| hwnd != previous)
    {
        handoff.foreground = owner as usize;
        handoff.deadline = now + Duration::from_millis(250);
        handoff.settling = true;
    }
    let waiting = handoff.waiting(foreground, now)
        && (!handoff.settling || handoff.foreground == owner as usize);
    WATCH.with_borrow_mut(|watch| watch.handoff = waiting.then_some(handoff));
    let entering = waiting && (handoff.settling || previous != owner);
    update_shortcut_owners(if entering { owner } else { std::ptr::null_mut() }, pane.is_some());
    if !entering { resume_search_layout(); }
}

// Resizing the search surface while Explorer is moving the focused EDIT
// group can expose the wallpaper for a frame. Keep processing results and
// apply the latest layout once, after the temporary owner is released.
pub(in crate::pane) fn defer_search_layout(hwnd: HWND, editor: HWND) -> bool {
    WATCH.with_borrow_mut(|watch| {
        let Some(handoff) = watch.handoff else { return false; };
        if editor.is_null() || (!handoff.settling && handoff.foreground != editor as usize)
            || !watch.panes.contains(&(hwnd as usize)) || is_pinned(hwnd) { return false; }
        watch.deferred_search = Some(hwnd as usize);
        true
    })
}

fn resume_search_layout() {
    if let Some(hwnd) = WATCH.with_borrow_mut(|watch| watch.deferred_search.take()) {
        unsafe { PostMessageW(hwnd as HWND, crate::pane::search::RESTORE_LAYOUT, 0, 0); }
    }
}

fn snapshot_iconic(hwnd: HWND) -> bool {
    #[cfg(test)]
    tests::SNAPSHOT_CALLS.with(|count| count.set(count.get() + 1));
    unsafe { IsIconic(hwnd) != 0 }
}

fn snapshot_visible(hwnd: HWND) -> bool {
    #[cfg(test)]
    tests::SNAPSHOT_CALLS.with(|count| count.set(count.get() + 1));
    unsafe { IsWindowVisible(hwnd) != 0 }
}

fn remember_minimized_apps(order: &WindowOrder) {
    WATCH.with_borrow_mut(|watch| {
        let Some(capture) = &mut watch.capture else { return; };
        if Instant::now() >= capture.until {
            // Include late windows even if their SHOW event was also lost.
            watch.capture = None;
            for &hwnd in &order.windows {
                if snapshot_iconic(hwnd) && snapshot_visible(hwnd) {
                    watch.minimized.insert(hwnd as usize);
                }
            }
            return;
        }
        let pending = capture.unresolved.get_or_insert_with(|| {
            order.windows.iter().copied().filter(|&hwnd| snapshot_visible(hwnd))
                .map(|hwnd| hwnd as usize).collect()
        });
        pending.retain(|&key| {
            let hwnd = key as HWND;
            if watch.minimized.contains(&key) || order.rank(hwnd).is_none() { return false; }
            if !snapshot_iconic(hwnd) { return true; }
            if snapshot_visible(hwnd) { watch.minimized.insert(key); }
            false
        });
    });
}

// On Windows 10 WorkerW can move in front of all unowned windows a frame
// before the foreground event arrives. Join only the move into Show Desktop.
// Never replace an existing owner, including the search pane's own EDIT.
fn update_shortcut_owners(owner: HWND, pane_focused: bool) {
    let panes = WATCH.with_borrow(|watch| watch.panes.clone());
    for pane in panes {
        let hwnd = pane as HWND;
        if !managed_pane(hwnd) { continue; }
        unsafe {
            if owner.is_null() || owner == hwnd || !validate_desktop_pane(hwnd) {
                release_shortcut_owner(hwnd);
                continue;
            }
            let previous = GetPropW(hwnd, SHORTCUT_OWNER);
            if !previous.is_null() && previous != owner { release_shortcut_owner(hwnd); }
            if GetWindow(hwnd, GW_OWNER).is_null() && SetPropW(hwnd, SHORTCUT_OWNER, owner) != 0 {
                SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner as isize);
                if GetWindow(hwnd, GW_OWNER) != owner {
                    RemovePropW(hwnd, SHORTCUT_OWNER);
                } else if pane_focused {
                    // A second Win+D can restore apps before WorkerW ever
                    // takes focus. Accept MINIMIZEEND from this point on.
                    mark_desktop_return(hwnd);
                }
            }
        }
    }
}

pub(super) fn release_shortcut_owner(hwnd: HWND) {
    unsafe {
        let owner = RemovePropW(hwnd, SHORTCUT_OWNER);
        if !owner.is_null() && GetWindow(hwnd, GW_OWNER) == owner {
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, 0);
        }
    }
}

// Let the system move the entire owner group atomically. Rewriting the
// passive move of even one popup can hold the rest of the group back.
pub(in crate::pane) fn following_desktop(hwnd: HWND, flags: u32) -> bool {
    if flags & (SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER) != SWP_NOACTIVATE { return false; }
    unsafe {
        let owner = GetPropW(hwnd, SHORTCUT_OWNER);
        !owner.is_null() && GetWindow(hwnd, GW_OWNER) == owner
    }
}

unsafe extern "system" fn dispatch(_: HWND, _: u32, timer: usize, _: u32) {
    let active = WATCH.with_borrow_mut(|watch| {
        if watch.timer != timer || timer == 0 { return false; }
        watch.timer = 0;
        true
    });
    if !active { return; }
    unsafe { KillTimer(std::ptr::null_mut(), timer); }
    let now = Instant::now();
    if let Some(handoff) = WATCH.with_borrow(|watch| watch.handoff)
        && handoff.waiting(unsafe { GetForegroundWindow() }, now)
    {
        schedule(handoff.delay(now));
        return;
    }
    run_sync();
}

#[derive(PartialEq, Eq)]
enum DesktopState {
    Exposed,
    Returning,
    Undetermined,
}

impl DesktopState {
    fn from_foreground(owner: HWND, foreground: HWND) -> Self {
        if foreground.is_null() { return Self::Undetermined; }
        if unsafe { GetAncestor(foreground, GA_ROOT) == owner } { return Self::Exposed; }
        if application_boundary(foreground) { Self::Returning } else { Self::Undetermined }
    }

    // Focus can stay on the Shell or search EDIT even after applications
    // return. Recheck the HWNDs at each sync and again when retries end.
    fn with_restored(self, restored: &HashSet<usize>) -> Self {
        if self == Self::Returning || restored.iter().any(|&hwnd| application_boundary(hwnd as HWND)) {
            Self::Returning
        } else { self }
    }
}

fn run_sync() {
    let view = luciddesk_explorer::desktop_view().unwrap_or_default() as HWND;
    let owner = host(view, std::ptr::null_mut());
    if !view.is_null() {
        let desktop = unsafe { [view, GetParent(view), owner, GetShellWindow()] };
        WATCH.with_borrow_mut(|watch| watch.desktop = desktop.map(|hwnd| hwnd as usize));
    }
    sync_shortcut(owner, unsafe { GetForegroundWindow() }, Instant::now());
    synchronize(view);
    ensure_hooks();
    let next = WATCH.with_borrow_mut(|watch| {
        if watch.panes.is_empty() || watch.pending.is_some() || watch.timer != 0 { return None; }
        if let Some(handoff) = watch.handoff { return Some(handoff.delay(Instant::now())); }
        if watch.hooks.is_empty() { return Some(5_000); }
        if watch.retries == 0 { return None; }
        watch.retries -= 1;
        Some(if watch.retries == 1 { 250 } else { 1_000 })
    });
    if let Some(delay) = next {
        schedule(delay);
    } else {
        // Foreground can change before Explorer finishes lowering the desktop.
        // Retain the return marker through the finite settle retries, otherwise
        // an early successful placement follows a still-raised host only once.
        let foreground = unsafe { GetForegroundWindow() };
        let owner = host(view, std::ptr::null_mut());
        let Some(restored) = WATCH.with_borrow_mut(|watch| {
            (watch.pending.is_none() && watch.timer == 0 && watch.retries == 0)
                .then(|| {
                    watch.capture = None;
                    std::mem::take(&mut watch.restored)
                })
        }) else { return; };
        if !owner.is_null() && DesktopState::from_foreground(owner, foreground)
            .with_restored(&restored) == DesktopState::Returning {
            let panes = WATCH.with_borrow_mut(|watch| {
                watch.minimized.clear();
                watch.panes.clone()
            });
            for pane in panes { clear_desktop_return(pane as HWND); }
        }
    }
}

pub(super) fn detach(hwnd: HWND) {
    release_shortcut_owner(hwnd);
    let (stopped, repost) = WATCH.with_borrow_mut(|watch| {
        watch.panes.retain(|&pane| pane != hwnd as usize);
        if watch.deferred_search == Some(hwnd as usize) { watch.deferred_search = None; }
        let repost = watch.pending.take_if(|(pane, _)| *pane == hwnd as usize).is_some();
        (watch.panes.is_empty().then(|| std::mem::take(watch)), repost)
    });
    if let Some(watch) = stopped {
        if watch.timer != 0 { unsafe { KillTimer(std::ptr::null_mut(), watch.timer); } }
        for hook in watch.hooks { unsafe { UnhookWinEvent(hook); } }
        let shortcut = SHORTCUT.with(|hook| hook.replace(std::ptr::null_mut()));
        if !shortcut.is_null() { unsafe { UnhookWindowsHookEx(shortcut); } }
    } else if repost {
        // The queued action belongs to the destroyed pane and will be cancelled.
        // Move the work to a surviving pane rather than leaving it stuck pending.
        request_sync();
    }
    clear_desktop_return(hwnd);
    unsafe {
        RemovePropW(hwnd, MANAGED);
        RemovePropW(hwnd, HOST);
        RemovePropW(hwnd, REVEALED);
        RemovePropW(hwnd, SHELL_OWNED);
    }
}

pub(super) fn is_revealed(hwnd: HWND) -> bool {
    unsafe { !GetPropW(hwnd, REVEALED).is_null() }
}

pub(super) fn mark_revealed(hwnd: HWND) {
    // An explicit reveal supersedes any previous Show Desktop recovery.
    clear_desktop_return(hwnd);
    unsafe {
        let foreground = GetForegroundWindow();
        SetPropW(hwnd, REVEALED, if foreground.is_null() { REVEAL_ACTIVE } else { foreground });
    }
}

pub(super) fn clear_reveal(hwnd: HWND) {
    unsafe { RemovePropW(hwnd, REVEALED); }
}

// Treat "Show all" as one interaction. Switching apps can split the group.
// Check before repair, since HWND_NOTOPMOST moves a pane above normal apps.
fn reveal_interrupted(panes: &[usize], order: &WindowOrder, foreground: HWND) -> bool {
    let Some(app) = order.rank(foreground) else { return false; };
    panes.iter().any(|&pane| {
        let hwnd = pane as HWND;
        is_revealed(hwnd) && drawable(hwnd)
            && (native_topmost(hwnd) || order.rank(hwnd).is_some_and(|rank| app < rank))
    })
}

fn keep_reveal(hwnd: HWND, foreground: HWND, interrupted: bool, reset: bool) -> bool {
    let original = unsafe { GetPropW(hwnd, REVEALED) };
    if original.is_null() { return false; }
    if reset || (interrupted && original != foreground) {
        clear_reveal(hwnd);
        return false;
    }
    // A reveal leaves the original application active. Once focus moves
    // to a pane, switching back to that same application ends the reveal.
    if !foreground.is_null() && original != foreground && original != REVEAL_ACTIVE {
        unsafe { SetPropW(hwnd, REVEALED, REVEAL_ACTIVE); }
    }
    true
}

fn synchronize(view: HWND) {
    synchronize_with_foreground(view, unsafe { GetForegroundWindow() });
}

fn synchronize_with_foreground(view: HWND, foreground: HWND) {
    if UPDATING.with(|busy| busy.replace(true)) { return; }
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) { UPDATING.with(|busy| busy.set(false)); }
    }
    let _reset = Reset;
    // Do not fall back to Progman during a temporary discovery failure.
    let owner = host(view, std::ptr::null_mut());
    let mut panes = WATCH.with_borrow(|watch| watch.panes.clone());
    let Some(mut order) = window_order() else { return; };
    let focus = DesktopState::from_foreground(owner, foreground);
    let interrupted = focus == DesktopState::Returning && reveal_interrupted(&panes, &order, foreground);
    if repair_native_layers(&mut panes, owner, &order) {
        // Moving one owned popup can change the ranks of its siblings too.
        let Some(updated) = window_order() else { return; };
        order = updated;
    }
    if owner.is_null() { return; }
    remember_minimized_apps(&order);
    let state = WATCH.with_borrow(|watch| focus.with_restored(&watch.restored));
    let desktop_is_exposed = state == DesktopState::Exposed;
    // A normal (non-topmost) window can still be above applications. Check
    // the band once per snapshot, including when Explorer's host didn't move.
    let Some(host_rank) = order.rank(owner) else { return; };
    let mut boundary = None;
    // Start closest to the host. Lowering after a fixed app reverses
    // insertion order, while raising just above the host preserves it.
    let mut return_before = owner;
    panes.sort_by_cached_key(|&pane| order.rank(pane as HWND).map(|r| r.abs_diff(host_rank)));
    for &pane in &panes {
        let hwnd = pane as HWND;
        if unsafe { IsWindow(hwnd) == 0 || GetPropW(hwnd, MANAGED).is_null() } {
            detach(hwnd);
            continue;
        }
        let changed = update_host(hwnd, view, owner);
        let owned_by_shell = shell_owned(hwnd);
        let Some(rank) = order.rank(hwnd) else { continue; };
        // DWM is only needed to validate a move or a return marker. Keep
        // updating reveal state even when the pane is already in its band.
        let below_app = if rank < host_rank && (!desktop_is_exposed || (changed && owned_by_shell)) {
            boundary.get_or_insert_with(|| desktop_boundary(&order, host_rank, &panes))
                .filter(|&app| rank < app)
        } else { None };
        let needs_check = desktop_is_exposed || changed || rank > host_rank
            || below_app.is_some() || awaiting_desktop_return(hwnd);
        let eligible = needs_check && validate_desktop_pane(hwnd);
        // Validation can discard a provisional marker on another desktop.
        let restore_band = needs_check && state == DesktopState::Returning && awaiting_desktop_return(hwnd);
        let revealed = keep_reveal(hwnd, foreground, interrupted, restore_band || changed);
        if !eligible { continue; }
        if rank > host_rank {
            repair_in_order(hwnd, owner, &order, desktop_is_exposed);
        } else if !owned_by_shell && (restore_band || (changed && !desktop_is_exposed)) {
            // Restore back to front. Re-inserting every pane immediately
            // above the host reverses the group on each settle retry.
            let previous = unsafe { GetWindow(return_before, GW_HWNDPREV) };
            if previous == hwnd || (!previous.is_null() && place_after(hwnd, owner, desktop_anchor(previous))) {
                return_before = hwnd;
                // Keep an owned search editor immediately above its pane.
                let popup = unsafe { GetWindow(hwnd, GW_HWNDPREV) };
                if !popup.is_null() && unsafe { GetWindow(popup, GW_OWNER) == hwnd } {
                    return_before = popup;
                }
            }
        } else if let Some(app) = below_app && !revealed && is_desktop_layer(hwnd)
        {
            // Shell-owned windows must stay above the desktop's popup group.
            place_after(hwnd, owner, order.windows[app]);
        }
        // An explicitly revealed pane may already be above the desktop and
        // need no upward repair, but must still return when Win+D restores apps.
        if desktop_is_exposed { mark_desktop_return(hwnd); }
    }
}

fn host(view: HWND, fallback: HWND) -> HWND {
    let root = unsafe { GetAncestor(view, GA_ROOT) };
    if root.is_null() { fallback } else { root }
}

pub(super) fn shell_owned(hwnd: HWND) -> bool {
    unsafe { !GetPropW(hwnd, SHELL_OWNED).is_null() }
}

pub(in crate::pane) fn attach(hwnd: HWND) {
    // Win10 panes have no permanent native owner. The search editor stays
    // owned by its pane, including during an Explorer desktop transition.
    let shell = unsafe { GetShellWindow() };
    if !windows_before_11() && !shell.is_null() {
        // A Win32 owner gives Explorer its original Show Desktop behavior
        // while leaving the pane top-level for DWM host backdrops.
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, shell as isize);
            if GetWindow(hwnd, GW_OWNER) == shell {
                SetPropW(hwnd, SHELL_OWNED, 1usize as _);
            }
        }
    }
    unsafe { SetPropW(hwnd, MANAGED, 1usize as _); }
    let view = luciddesk_explorer::desktop_view().unwrap_or_default() as HWND;
    let host = host(view, shell);
    update_host(hwnd, view, host);
}

pub(in crate::pane) fn start(hwnd: HWND) {
    if !managed_pane(hwnd) { return; }
    if shell_owned(hwnd) || windows_before_11() {
        SHORTCUT.with(|slot| {
            if slot.get().is_null() {
                let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(shortcut),
                    windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()), 0) };
                slot.set(hook);
                if hook.is_null() {
                    luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Warn, "pane.desktop_owner",
                        "could not register Win+D notification");
                }
            }
        });
    }
    watch(hwnd);
}

fn prepare_shell_shortcut(foreground: HWND, shell: HWND) -> bool {
    // Track Win+D even from an ordinary app. Only hand off focus when
    // the foreground actually belongs to our Shell-owned group.
    let rapid = begin_shortcut(None);
    let handoff = !shell.is_null() && focused_pane(foreground).is_some_and(|pane| {
        shell_owned(pane) && unsafe { GetWindow(pane, GW_OWNER) == shell }
    });
    // From an ordinary app, let Explorer move first. An arriving Shell
    // event cancels this one-shot fallback and posts the sync immediately.
    if !rapid && !handoff && !foreground.is_null() && foreground != shell
        && WATCH.with_borrow_mut(|watch| {
            if watch.timer != 0 || watch.pending.is_some() || watch.panes.is_empty()
                || watch.desktop.contains(&(foreground as usize)) || watch.has_pending_return()
            { return false; }
            watch.retries = 2;
            watch.start_timer(USER_TIMER_MINIMUM)
        })
    {
        return false;
    }
    request_sync();
    // A rapid second press can precede the first desktop sync. Mark even
    // previously revealed peers, but never take focus from an application.
    if shell.is_null() || (!handoff && !rapid) { return false; }
    // MINIMIZEEND can precede the first desktop foreground sync. Arm the
    // Shell-owned group before handing focus to Explorer, without changing
    // owners or starting the Win10 timer and search layout deferral.
    WATCH.with_borrow(|watch| {
        for &pane in &watch.panes {
            let hwnd = pane as HWND;
            if shell_owned(hwnd) && is_visible_unpinned(hwnd) && unsafe { GetWindow(hwnd, GW_OWNER) == shell } {
                mark_desktop_return(hwnd);
            }
        }
    });
    handoff
}

unsafe extern "system" fn shortcut(code: i32, wp: usize, lp: isize) -> isize {
    unsafe {
        if code == HC_ACTION as i32 && matches!(wp as u32, WM_KEYDOWN | WM_SYSKEYDOWN)
            && (*(lp as *const KBDLLHOOKSTRUCT)).vkCode == 0x44
            && (GetAsyncKeyState(VK_LWIN as i32) < 0 || GetAsyncKeyState(VK_RWIN as i32) < 0)
            && [VK_CONTROL, VK_SHIFT, VK_MENU].iter().all(|&key| GetAsyncKeyState(key as i32) >= 0) {
            let foreground = GetForegroundWindow();
            if windows_before_11() {
                // All desktop discovery and ownership changes run later,
                // outside the low-level input callback.
                follow_shortcut(foreground);
                return CallNextHookEx(std::ptr::null_mut(), code, wp, lp);
            }
            let shell = GetShellWindow();
            if prepare_shell_shortcut(foreground, shell) {
                // Explorer must get focus before it saves which apps to
                // restore. Continue passing the shortcut to the Shell.
                SetForegroundWindow(shell);
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wp, lp)
    }
}

pub(super) unsafe fn raise_above_apps(hwnd: HWND) -> i32 {
    unsafe {
        // HWND_TOP can succeed but leave a Shell-owned popup, or an unowned
        // Win10 pane on another input queue, behind the foreground app.
        // Only an explicit reveal resets the normal stacking position this way.
        if SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, REORDER_WITHOUT_ACTIVATION) == 0 {
            return 0;
        }
        if SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, REORDER_WITHOUT_ACTIVATION) != 0 {
            return 1;
        }
        SetWindowPos(
            hwnd, HWND_NOTOPMOST, 0, 0, 0, 0,
            REORDER_WITHOUT_ACTIVATION & !SWP_NOOWNERZORDER,
        )
    }
}

pub(super) fn refresh(hwnd: HWND) {
    let view = luciddesk_explorer::desktop_view().unwrap_or_default() as HWND;
    update_host(hwnd, view, host(view, std::ptr::null_mut()));
}

fn update_host(hwnd: HWND, view: HWND, owner: HWND) -> bool {
    unsafe {
        if GetPropW(hwnd, MANAGED).is_null() { return false; }
        let previous = GetPropW(hwnd, HOST);
        if owner.is_null() || owner == hwnd || previous == owner { return false; }
        // The icon host can move between Explorer windows. Track it
        // independently of any native ownership used by the pane.
        let tracked = SetPropW(hwnd, HOST, owner) != 0;
        if tracked { InvalidateRect(hwnd, std::ptr::null(), 0); }
        luciddesk_diagnostics::emit!(
            luciddesk_diagnostics::Level::Info,
            "pane.desktop_owner",
            "pane={hwnd:?} view={view:?} host={owner:?} tracked={tracked} native_owner={:?}",
            GetWindow(hwnd, GW_OWNER)
        );
        tracked && !previous.is_null()
    }
}

fn is_visible_unpinned(hwnd: HWND) -> bool {
    drawable(hwnd) && !is_pinned(hwnd) && !native_topmost(hwnd)
}

// Keep the marker through temporary hide/minimize transitions. WS_VISIBLE
// also includes other virtual desktops, so discard their provisional marks
// here in posted work, never querying DWM from the keyboard hook.
fn validate_desktop_pane(hwnd: HWND) -> bool {
    if !is_visible_unpinned(hwnd) { return false; }
    if !cloaked(hwnd) { return true; }
    clear_desktop_return(hwnd);
    false
}

pub(super) fn managed_pane(hwnd: HWND) -> bool {
    unsafe { !GetPropW(hwnd, MANAGED).is_null() }
}

// Owner reorders need not notify every sibling. Correct native flags before
// filtering out topmost windows, without clearing a legitimate one-shot reveal.
fn repair_native_layers(panes: &mut [usize], owner: HWND, order: &WindowOrder) -> bool {
    if !layers_differ(panes) { return false; }
    panes.sort_by_cached_key(|&pane| std::cmp::Reverse(order.rank(pane as HWND)));
    for &pane in panes.iter() {
        let hwnd = pane as HWND;
        if managed_pane(hwnd) && layer_mismatch(hwnd) == Some(false) {
            place_after(hwnd, owner, HWND_NOTOPMOST);
        }
    }
    // Demotion can also drop a sibling's real pin. Check these last.
    repair_pinned_peers(panes);
    true
}

fn repair_pinned_peers(panes: &[usize]) {
    for &pane in panes {
        let hwnd = pane as HWND;
        if managed_pane(hwnd) && is_pinned(hwnd) && !native_topmost(hwnd) {
            set_layer(hwnd, true);
        }
    }
}

pub(super) fn unpinned() {
    let panes = WATCH.with_borrow(|watch| watch.panes.clone());
    repair_pinned_peers(&panes);
    check_order();
}

fn desktop_boundary(order: &WindowOrder, end: usize, panes: &[usize]) -> Option<usize> {
    let first = panes.iter().map(|&pane| pane as HWND)
        .filter(|&hwnd| is_desktop_layer(hwnd))
        .filter_map(|hwnd| order.rank(hwnd))
        .min()?;
    // Don't let independent monitor processes push each other down.
    (first + 1..end).rev().find(|&i| {
        let hwnd = order.windows[i];
        // Closing a capture overlay can briefly put the taskbar immediately
        // above the desktop before Explorer restores it to the topmost band.
        !managed_pane(hwnd) && !native_topmost(hwnd) && application_boundary(hwnd)
            && !has_class(hwnd, &["Shell_TrayWnd", "Shell_SecondaryTrayWnd"])
    })
}

// Temporarily suspend the pane's activation constraints for a deliberate move.
fn place_after(hwnd: HWND, host: HWND, after: HWND) -> bool {
    unsafe {
        // A stale application boundary must never turn a demotion into HWND_TOP.
        if after != HWND_NOTOPMOST && !after.is_null() && native_topmost(after) {
            return false;
        }
        let desktop = RemovePropW(hwnd, DESKTOP_LAYER);
        let moved = SetWindowPos(hwnd, after, 0, 0, 0, 0, REORDER_WITHOUT_ACTIVATION);
        let error = if moved == 0 { windows_sys::Win32::Foundation::GetLastError() } else { 0 };
        if !desktop.is_null() { SetPropW(hwnd, DESKTOP_LAYER, desktop); }
        luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Info, "pane.desktop_owner",
            "repair order; pane={hwnd:?} host={host:?} after={after:?} moved={moved} error={error}");
        moved != 0
    }
}

pub(in crate::pane) struct WindowOrder {
    pub(super) windows: Vec<HWND>,
    ranks: std::collections::HashMap<HWND, usize>,
}

impl WindowOrder {
    pub(in crate::pane) fn rank(&self, hwnd: HWND) -> Option<usize> {
        self.ranks.get(&hwnd).copied()
    }
}

// Follow actual Z order, not EnumWindows callback order. Hidden helpers may
// put the desktop more than 512 entries away. Detect cycles if windows change
// during traversal rather than silently truncating a valid crowded desktop.
pub(in crate::pane) fn window_order() -> Option<WindowOrder> {
    let mut windows = Vec::new();
    let mut ranks = std::collections::HashMap::new();
    let mut current = unsafe { GetTopWindow(std::ptr::null_mut()) };
    while !current.is_null() {
        if ranks.insert(current, windows.len()).is_some() { return None; }
        windows.push(current);
        current = unsafe { GetWindow(current, GW_HWNDNEXT) };
    }
    Some(WindowOrder { windows, ranks })
}

pub(super) fn application_boundary(hwnd: HWND) -> bool {
    unsafe {
        if !drawable(hwnd) || hwnd == GetShellWindow() {
            return false;
        }
        // WS_VISIBLE also describes zero-area and entirely offscreen helpers
        // (for example NarratorHelperWindow at -48000, -48000 on Win10).
        // Check actual monitors, not coordinate signs or the virtual bounding
        // box: negative-coordinate monitors and partly visible apps still count.
        // Keep failed geometry queries conservative, just like failed cloak queries.
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &raw mut rect) != 0
            && (rect.right <= rect.left || rect.bottom <= rect.top
                || MonitorFromRect(&raw const rect, MONITOR_DEFAULTTONULL).is_null()) {
            return false;
        }
        let thread = GetCurrentThreadId();
        let mut owner = hwnd;
        for _ in 0..64 {
            if owner.is_null() { break; }
            if GetWindowThreadProcessId(owner, std::ptr::null_mut()) == thread
                && (!GetPropW(owner, MANAGED).is_null() || is_desktop_layer(owner)) {
                return false;
            }
            owner = GetWindow(owner, GW_OWNER);
        }
        // A failed query must not allow crossing a potentially visible app.
        !cloaked(hwnd)
    }
}

fn cloaked(hwnd: HWND) -> bool {
    #[cfg(test)]
    tests::CLOAK_CALLS.with(|count| {
        let (target, calls) = count.get();
        if target == hwnd { count.set((target, calls + 1)); }
    });
    let mut cloak = 0u32;
    unsafe {
        windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(
            windows::Win32::Foundation::HWND(hwnd), windows::Win32::Graphics::Dwm::DWMWA_CLOAKED,
            (&raw mut cloak).cast(), size_of::<u32>() as u32,
        ).is_ok() && cloak != 0
    }
}

#[cfg(test)]
fn repair_order(hwnd: HWND, owner: HWND) {
    if !validate_desktop_pane(hwnd) { return; }
    let Some(order) = window_order() else { return; };
    let showing_desktop = DesktopState::from_foreground(owner, unsafe { GetForegroundWindow() }) == DesktopState::Exposed;
    repair_in_order(hwnd, owner, &order, showing_desktop);
}

fn repair_in_order(hwnd: HWND, owner: HWND, order: &WindowOrder, showing_desktop: bool) {
    unsafe {
        let (Some(pane_rank), Some(host_rank)) = (order.rank(hwnd), order.rank(owner)) else { return; };
        if host_rank >= pane_rank { return; }
        // When the icon desktop itself is foreground, everything below it is
        // already covered by Show Desktop, including non-minimizable helpers.
        // Such windows must not prevent panes joining the visible desktop.
        // Apps above the desktop are never crossed by insertion just above it.
        if !showing_desktop && let Some(blocker) = order.windows[host_rank + 1..pane_rank].iter().rev()
            .copied().find(|&window| application_boundary(window)) {
            luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Info, "pane.desktop_owner",
                "repair blocked; pane={hwnd:?} host={owner:?} blocker=[{}]",
                super::desktop_diagnostics::facts(blocker));
            return;
        }
        let previous = GetWindow(owner, GW_HWNDPREV);
        place_after(hwnd, owner, desktop_anchor(previous));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::{GetUpdateRect, ValidateRect};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, SetActiveWindow};

    thread_local! {
        pub(super) static SNAPSHOT_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        pub(super) static CLOAK_CALLS: std::cell::Cell<(HWND, usize)> =
            const { std::cell::Cell::new((std::ptr::null_mut(), 0)) };
    }

    fn fixture_builder() -> windows_window::WindowBuilder {
        Window::new("Desktop owner regression").size(100, 80).style(WS_POPUP)
            .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
            .on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0))
    }

    fn fixture() -> Window {
        fixture_builder().create().unwrap()
    }

    fn managed(owner: HWND) -> (Window, Rc<std::cell::Cell<u32>>) {
        let positions = Rc::new(std::cell::Cell::new(0));
        let count = positions.clone();
        let pane = Window::new("Managed owner regression").size(100, 80).style(WS_POPUP)
            .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
            .on_message(move |_, msg, _, _| {
                if msg == WM_WINDOWPOSCHANGING { count.set(count.get() + 1); }
                (msg == WM_DESTROY).then_some(0)
            }).create().unwrap();
        unsafe {
            let hwnd = pane.hwnd().cast();
            assert_ne!(SetPropW(hwnd, MANAGED, 1usize as _), 0);
            update_host(hwnd, std::ptr::null_mut(), owner);
            assert_ne!(windows_sys::Win32::UI::Shell::SetWindowSubclass(hwnd, Some(borderless_proc), 1, 0), 0);
        }
        start(pane.hwnd().cast());
        (pane, positions)
    }

    fn above(first: HWND, second: HWND) -> bool {
        let mut current = unsafe { GetWindow(second, GW_HWNDPREV) };
        let mut seen = std::collections::HashSet::new();
        while !current.is_null() && seen.insert(current as usize) {
            if current == first { return true; }
            current = unsafe { GetWindow(current, GW_HWNDPREV) };
        }
        false
    }

    unsafe fn position(hwnd: HWND, after: HWND) {
        unsafe {
            assert_ne!(SetWindowPos(hwnd, after, 0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER), 0);
        }
    }

    #[test]
    fn pinning_and_revealing_siblings_keep_each_pane_in_its_own_layer() {
        let shell = fixture();
        let first = fixture();
        let second = fixture();
        let app = fixture();
        let a = first.hwnd().cast();
        let b = second.hwnd().cast();
        let dispatch_repairs = |hwnd| unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&raw mut message, hwnd, RUN_POSTED_ACTION, RUN_POSTED_ACTION, PM_REMOVE) != 0 {
                DispatchMessageW(&raw const message);
            }
        };
        unsafe {
            for hwnd in [a, b] {
                SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, shell.hwnd() as isize);
                assert_eq!(GetWindow(hwnd, GW_OWNER), shell.hwnd().cast());
                SetPropW(hwnd, SHELL_OWNED, 1usize as _);
                assert_ne!(windows_sys::Win32::UI::Shell::SetWindowSubclass(hwnd, Some(borderless_proc), 1, 0), 0);
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                set_layer(hwnd, false);
            }
            ShowWindow(app.hwnd().cast(), SW_SHOWNOACTIVATE);
            for (target, peer) in [(a, b), (b, a)] {
                set_layer(target, true);
                assert!(native_topmost(target) && !native_topmost(peer), "pin one pane");
                set_layer(peer, true);
                assert!(native_topmost(target) && native_topmost(peer), "pin both panes");
                set_layer(peer, false);
                assert!(native_topmost(target) && !native_topmost(peer), "unpin only the peer");
                position(shell.hwnd().cast(), HWND_BOTTOM);
                assert!(native_topmost(target) && !native_topmost(peer), "lower shared owner");
                let popup = fixture();
                SetWindowLongPtrW(popup.hwnd().cast(), GWLP_HWNDPARENT, peer as isize);
                position(popup.hwnd().cast(), HWND_TOPMOST);
                ShowWindow(popup.hwnd().cast(), SW_SHOWNOACTIVATE);
                drop(popup);
                assert!(native_topmost(target) && !native_topmost(peer), "open and close peer menu");
                // Model a native reorder that drops the topmost bit without
                // changing the panel preference.
                position(target, HWND_NOTOPMOST);
                assert!(is_pinned(target) && !is_pinned(peer));
                assert!(!is_visible_unpinned(target));
                dispatch_repairs(target);
                assert!(native_topmost(target) && !native_topmost(peer), "repair the affected pane");
                position(target, HWND_NOTOPMOST);
                raise_once(target);
                raise_once(peer);
                assert!(native_topmost(target) && !native_topmost(peer), "reveal all");
                position(app.hwnd().cast(), HWND_TOP);
                assert!(above(target, app.hwnd().cast()) && above(app.hwnd().cast(), peer));
                set_layer(target, false);
                dispatch_repairs(target);
                assert!(!native_topmost(target) && !native_topmost(peer), "ignore stale repair");
            }
        }
    }

    #[test]
    fn unpin_does_not_join_a_temporarily_revealed_peer() {
        let app = fixture();
        let peer = fixture();
        let pane = fixture();
        let (app, peer, pane) = (app.hwnd().cast(), peer.hwnd().cast(), pane.hwnd().cast());
        unsafe {
            for window in [peer, pane, app] { ShowWindow(window, SW_SHOWNOACTIVATE); }
            set_layer(peer, false);
            set_layer(pane, true);
            position(app, HWND_TOP);
            raise_once(peer);
            assert!(above(peer, app));
            assert!(set_layer(pane, false));
            assert!(above(peer, app) && above(app, pane));
            raise_among_peers(peer);
            assert!(above(peer, app), "clicking the front pane must not lower it");
        }
    }

    #[test]
    fn fresh_reveal_supersedes_pending_desktop_return() {
        let desktop = fixture();
        let app = fixture();
        let host = desktop.hwnd().cast();
        let (pane, _) = managed(host);
        let hwnd = pane.hwnd().cast();
        let app = app.hwnd().cast();
        unsafe {
            for window in [host, hwnd, app] { ShowWindow(window, SW_SHOWNOACTIVATE); }
            set_layer(hwnd, false);
            mark_desktop_return(hwnd);
            raise_once(hwnd);
            update_host(hwnd, std::ptr::null_mut(), host);
            position(app, hwnd);
            position(host, app);
            synchronize_with_foreground(host, app);
            assert!(above(hwnd, app), "stale Win+D recovery cancelled a newer reveal");
        }
    }

    #[test]
    fn explicit_reveal_lasts_until_return_to_an_application() {
        let desktop = fixture();
        let other = fixture();
        let current = fixture();
        let host = desktop.hwnd().cast();
        let (pane, _) = managed(host);
        let hwnd = pane.hwnd().cast();
        let other = other.hwnd().cast();
        let current = current.hwnd().cast();
        unsafe {
            for window in [host, other, current, hwnd] {
                ShowWindow(window, SW_SHOWNOACTIVATE);
            }
            position(current, HWND_TOP);
            position(hwnd, current);
            position(other, hwnd);
            position(host, other);
            SetPropW(hwnd, DESKTOP_LAYER, 1usize as _);
            SetPropW(hwnd, REVEALED, current);
            synchronize_with_foreground(host, current);
            assert!(above(hwnd, other), "the original foreground must not cancel a reveal");
            synchronize_with_foreground(host, hwnd);
            assert!(above(hwnd, other), "interacting with a pane keeps the reveal");
            synchronize_with_foreground(host, current);
            assert!(above(other, hwnd) && above(hwnd, host));
            assert!(GetPropW(hwnd, REVEALED).is_null());
        }
    }

    #[test]
    fn switching_apps_ends_reveal_for_the_whole_group_even_after_native_promotion() {
        let desktop = fixture();
        let original = fixture();
        let current = fixture();
        let host = desktop.hwnd().cast();
        let original = original.hwnd().cast();
        let current = current.hwnd().cast();
        let (front, _) = managed(host);
        let (back, _) = managed(host);
        let front = front.hwnd().cast();
        let back = back.hwnd().cast();
        unsafe {
            for hwnd in [host, original, current, front, back] { ShowWindow(hwnd, SW_SHOWNOACTIVATE); }
            for promoted in 0..=2 {
                RemovePropW(front, DESKTOP_LAYER);
                RemovePropW(back, DESKTOP_LAYER);
                position(current, HWND_TOP);
                position(back, current);
                position(original, back);
                position(host, original);
                if promoted == 2 { position(back, HWND_TOPMOST); }
                position(front, if promoted > 0 { HWND_TOPMOST } else { HWND_TOP });
                for hwnd in [front, back] {
                    SetPropW(hwnd, DESKTOP_LAYER, 1usize as _);
                    SetPropW(hwnd, REVEALED, original);
                }
                assert!(above(front, current) && above(front, back));
                assert_eq!(above(back, current), promoted == 2);
                synchronize_with_foreground(host, current);
                assert!(layer_matches(front, false) && layer_matches(back, false));
                assert!(!is_revealed(front) && !is_revealed(back));
                assert!(above(current, original) && above(original, front) && above(front, back) && above(back, host));
            }
        }
    }

    #[test]
    fn pinned_reorders_and_menu_close_detect_a_silently_promoted_sibling() {
        let desktop = fixture();
        let host = desktop.hwnd().cast();
        let (pin, _) = managed(host);
        let (pane, _) = managed(host);
        let pin = pin.hwnd().cast();
        let pane = pane.hwnd().cast();
        unsafe {
            assert!(set_layer(pin, true));
            assert!(set_layer(pane, false));
            WATCH.with(|watch| watch.borrow_mut().pending = None);
            check_after_menu();
            assert!(WATCH.with(|watch| watch.borrow().pending.is_none()));
            RemovePropW(pane, DESKTOP_LAYER);
            position(pane, HWND_TOPMOST);
            SetPropW(pane, DESKTOP_LAYER, 1usize as _);
            WATCH.with(|watch| watch.borrow_mut().pending = None);
            check_after_menu();
            assert!(WATCH.with(|watch| watch.borrow_mut().pending.take().is_some()));
            position(pin, HWND_TOPMOST);
            assert!(above(pin, pane) && layer_matches(pin, true));
            assert!(WATCH.with(|watch| watch.borrow().pending.is_some()));
        }
    }

    #[test]
    fn reapplying_unchanged_layer_preserves_the_current_reveal() {
        let desktop = fixture();
        let (pane, positions) = managed(desktop.hwnd().cast());
        let hwnd = pane.hwnd().cast();
        assert!(set_layer(hwnd, false));
        raise_once(hwnd);
        assert!(is_revealed(hwnd));
        positions.set(0);
        assert!(set_layer(hwnd, false));
        assert!(is_revealed(hwnd));
        assert_eq!(positions.get(), 0);
    }

    #[test]
    fn sync_repairs_a_silently_promoted_group_without_changing_preferences() {
        let desktop = fixture();
        let app = fixture();
        let host = desktop.hwnd().cast();
        let app = app.hwnd().cast();
        let (first, _) = managed(host);
        let (second, _) = managed(host);
        let (pinned, _) = managed(host);
        let a = first.hwnd().cast();
        let b = second.hwnd().cast();
        let pin = pinned.hwnd().cast();
        unsafe {
            for hwnd in [a, b, pin] {
                SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, host as isize);
                SetPropW(hwnd, SHELL_OWNED, 1usize as _);
            }
            for window in [host, app, a, b, pin] { ShowWindow(window, SW_SHOWNOACTIVATE); }
            assert!(set_layer(pin, true));
            for (front, back) in [(a, b), (b, a)] {
                // Model a group reorder without individual mismatch notifications.
                for hwnd in [back, front] {
                    RemovePropW(hwnd, DESKTOP_LAYER);
                    position(hwnd, HWND_TOPMOST);
                    SetPropW(hwnd, DESKTOP_LAYER, 1usize as _);
                }
                position(app, HWND_TOP);
                assert!(native_topmost(front) && native_topmost(back) && above(front, back));
                let foreground = GetForegroundWindow();
                synchronize_with_foreground(host, app);
                assert!(layer_matches(front, false) && layer_matches(back, false));
                assert!(layer_matches(pin, true) && above(pin, app));
                assert!(above(app, front) && above(front, back) && above(back, host));
                assert_eq!(GetForegroundWindow(), foreground);
            }
            // A lost pin and a temporary reveal can coexist with a bad group reorder.
            position(pin, HWND_NOTOPMOST);
            assert_eq!(layer_mismatch(pin), Some(true));
            RemovePropW(a, DESKTOP_LAYER);
            position(a, HWND_TOPMOST);
            SetPropW(a, DESKTOP_LAYER, 1usize as _);
            SetPropW(a, REVEALED, app);
            synchronize_with_foreground(host, app);
            assert!(layer_matches(pin, true) && layer_matches(a, false));
            assert!(is_revealed(a) && above(a, app) && above(app, b));
        }
    }

    #[test]
    fn stale_topmost_boundary_cannot_raise_a_pane_above_normal_apps() {
        let desktop = fixture();
        let pane = fixture();
        let anchor = fixture();
        let app = fixture();
        let hwnd = pane.hwnd().cast();
        unsafe {
            position(app.hwnd().cast(), HWND_TOP);
            position(hwnd, app.hwnd().cast());
            position(anchor.hwnd().cast(), hwnd);
            position(desktop.hwnd().cast(), anchor.hwnd().cast());
            position(anchor.hwnd().cast(), HWND_TOPMOST);
            SetPropW(hwnd, DESKTOP_LAYER, 1usize as _);
            assert!(!place_after(hwnd, desktop.hwnd().cast(), anchor.hwnd().cast()));
            assert!(layer_matches(hwnd, false) && above(app.hwnd().cast(), hwnd));
        }
    }

    #[test]
    fn repairing_multiple_panes_preserves_their_relative_order() {
        let host = fixture();
        let app = fixture();
        let host = host.hwnd().cast();
        let app = app.hwnd().cast();
        let (first, _) = managed(host);
        let (second, _) = managed(host);
        let a = first.hwnd().cast();
        let b = second.hwnd().cast();
        unsafe {
            for window in [host, app, a, b] { ShowWindow(window, SW_SHOWNOACTIVATE); }
            for (front, back) in [(a, b), (b, a)] {
                RemovePropW(front, DESKTOP_LAYER);
                RemovePropW(back, DESKTOP_LAYER);
                position(front, HWND_TOP);
                position(back, front);
                position(app, back);
                position(host, app);
                SetPropW(front, DESKTOP_LAYER, 1usize as _);
                SetPropW(back, DESKTOP_LAYER, 1usize as _);
                synchronize_with_foreground(host, app);
                assert!(above(app, front) && above(front, back) && above(back, host));
            }
        }
    }

    #[test]
    fn unpinned_pane_above_an_app_returns_even_when_the_desktop_host_is_unchanged() {
        let host = fixture();
        let app = fixture();
        let (pane, positions) = managed(host.hwnd().cast());
        let hwnd = pane.hwnd().cast();
        let host = host.hwnd().cast();
        let app = app.hwnd().cast();
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, host as isize);
            SetPropW(hwnd, SHELL_OWNED, 1usize as _);
            for window in [host, app, hwnd] {
                ShowWindow(window, SW_SHOWNOACTIVATE);
            }
            position(hwnd, HWND_TOP);
            position(app, hwnd);
            position(host, app);
            SetPropW(hwnd, DESKTOP_LAYER, 1usize as _);
            assert!(above(hwnd, app) && above(app, host));
            assert!(!native_topmost(hwnd) && !is_pinned(hwnd));
            assert!(!awaiting_desktop_return(hwnd));
            let foreground = GetForegroundWindow();
            synchronize(host);
            assert!(above(app, hwnd), "a normal pane was left above an ordinary app");
            assert!(above(hwnd, host));
            assert_eq!(GetForegroundWindow(), foreground);
            positions.set(0);
            synchronize(host);
            assert_eq!(positions.get(), 0, "stable panes must not be reordered");
        }
    }

    #[test]
    fn desktop_return_keeps_peer_order_across_settle_retries() {
        let host = fixture();
        let app = fixture();
        let (host, app) = (host.hwnd().cast(), app.hwnd().cast());
        let (a, first_moves) = managed(host);
        let (b, second_moves) = managed(host);
        let (a, b) = (a.hwnd().cast(), b.hwnd().cast());
        unsafe {
            for hwnd in [host, app, a, b] { ShowWindow(hwnd, SW_SHOWNOACTIVATE); }
            for (front, back) in [(a, b), (b, a)] {
                for pane in [front, back] {
                    RemovePropW(pane, DESKTOP_LAYER);
                    mark_desktop_return(pane);
                }
                position(front, HWND_TOP);
                position(back, front);
                position(app, back);
                position(host, app);
                for pane in [front, back] { SetPropW(pane, DESKTOP_LAYER, 1usize as _); }
                synchronize_with_foreground(host, app);
                assert!(above(app, front) && above(front, back) && above(back, host));
                first_moves.set(0);
                second_moves.set(0);
                synchronize_with_foreground(host, app);
                assert_eq!((first_moves.get(), second_moves.get()), (0, 0));
            }
        }
    }

    struct ReturnWindows {
        pane: Window,
        app: Window,
        host: Window,
        moves: Rc<std::cell::Cell<u32>>,
    }

    impl ReturnWindows {
        fn new() -> Self {
            let host = fixture();
            let app = fixture();
            let (pane, moves) = managed(host.hwnd().cast());
            for w in [&host, &app, &pane] {
                unsafe { ShowWindow(w.hwnd().cast(), SW_SHOWNOACTIVATE); }
            }
            Self { pane, app, host, moves }
        }

        fn handles(&self) -> (HWND, HWND, HWND) {
            (self.host.hwnd().cast(), self.app.hwnd().cast(), self.pane.hwnd().cast())
        }

        fn editor(&self) -> Window {
            let editor = fixture();
            unsafe {
                SetWindowLongPtrW(editor.hwnd().cast(), GWLP_HWNDPARENT, self.pane.hwnd() as isize);
                ShowWindow(editor.hwnd().cast(), SW_SHOWNOACTIVATE);
            }
            editor
        }

        fn reset_order(&self) {
            let (host, _, hwnd) = self.handles();
            clear_desktop_return(hwnd);
            unsafe {
                RemovePropW(hwnd, DESKTOP_LAYER);
                position(hwnd, HWND_TOP);
                position(host, hwnd);
                SetPropW(hwnd, DESKTOP_LAYER, 1usize as _);
            }
        }

        fn notify_restore(&self) {
            let hook = WATCH.with_borrow(|w| *w.hooks.last().unwrap());
            unsafe { changed(hook, EVENT_SYSTEM_MINIMIZEEND, self.app.hwnd().cast(), OBJID_WINDOW, 0, 0, 0); }
        }

        fn notify_minimize(&self) {
            let hook = WATCH.with_borrow(|w| *w.hooks.last().unwrap());
            unsafe { changed(hook, EVENT_SYSTEM_MINIMIZESTART, self.app.hwnd().cast(), OBJID_WINDOW, 0, 0, 0); }
        }

        fn check_return_order(&self) {
            let (host, app, hwnd) = self.handles();
            unsafe {
                position(app, hwnd);
                position(host, app);
            }
            assert!(application_boundary(app) && above(hwnd, app) && above(app, host));
            synchronize_with_foreground(host, host);
            assert!(above(app, hwnd) && above(hwnd, host));
            self.moves.set(0);
            synchronize_with_foreground(host, host);
            assert_eq!(self.moves.get(), 0, "settle retry moved an already restored pane");
        }
    }

    #[test]
    fn repeated_shortcut_snapshots_only_recheck_unresolved_windows() {
        let fixture = ReturnWindows::new();
        let (host, app, _) = fixture.handles();
        let hidden: Vec<_> = (0..128)
            .map(|_| fixture_builder().visible(false).create().unwrap()).collect();
        let mut windows: Vec<HWND> = hidden.iter().map(|w| w.hwnd().cast()).collect();
        windows.extend([host, app]);
        let ranks = windows.iter().enumerate().map(|(i, &hwnd)| (hwnd, i)).collect();
        let order = WindowOrder { windows, ranks };
        unsafe { ShowWindow(app, SW_SHOWMINNOACTIVE); }
        assert!(!prepare_shell_shortcut(host, host));
        SNAPSHOT_CALLS.with(|count| count.set(0));
        for _ in 0..10 { remember_minimized_apps(&order); }
        let calls = SNAPSHOT_CALLS.with(std::cell::Cell::get);
        eprintln!("snapshot API calls over 10 syncs: {calls}");
        assert!(WATCH.with_borrow(|w| w.minimized.contains(&(app as usize))));
        // One visibility pass, then at most two checks per sample on average.
        assert!(calls <= order.windows.len() + 2 * 10, "snapshot calls: {calls}");
    }

    #[test]
    fn shortcut_snapshot_follows_late_windows_and_resamples_at_timeout() {
        let windows = ReturnWindows::new();
        let (host, app, _) = windows.handles();
        let late = fixture();
        let other = late.hwnd().cast();
        let sample = || remember_minimized_apps(&window_order().unwrap());
        unsafe {
            for w in [app, other] { ShowWindow(w, SW_HIDE); }
            prepare_shell_shortcut(host, host);
            sample();
            let hook = WATCH.with_borrow(|w| *w.hooks.last().unwrap());
            ShowWindow(app, SW_SHOWNOACTIVATE);
            changed(hook, EVENT_OBJECT_SHOW, app, OBJID_WINDOW, 0, 0, 0);
            sample();
            // Neither app delivers MINIMIZESTART. The second also missed SHOW.
            for w in [app, other] { ShowWindow(w, SW_SHOWMINNOACTIVE); }
            sample();
            WATCH.with_borrow_mut(|w| {
                assert!(w.minimized.contains(&(app as usize)));
                w.capture.as_mut().unwrap().until = Instant::now();
            });
            sample();
            WATCH.with_borrow(|w| {
                assert!(w.minimized.contains(&(other as usize)));
                assert!(w.capture.is_none());
            });
        }
    }

    #[test]
    fn ordinary_shell_shortcut_coalesces_with_the_first_desktop_event() {
        let windows = ReturnWindows::new();
        let (host, app, _) = windows.handles();
        let hook = WATCH.with_borrow_mut(|w| {
            // Simulate an idle watcher after initial registration.
            w.pending = None;
            w.retries = 0;
            w.desktop[0] = host as usize;
            *w.hooks.last().unwrap()
        });
        assert!(!prepare_shell_shortcut(app, host));
        WATCH.with_borrow(|w| assert!(w.timer != 0 && w.pending.is_none() && w.capturing(Instant::now())));
        unsafe { changed(hook, EVENT_SYSTEM_FOREGROUND, host, OBJID_WINDOW, 0, 0, 0); }
        let pending = WATCH.with_borrow(|w| {
            assert_eq!(w.timer, 0);
            w.pending.unwrap()
        });
        assert!(!prepare_shell_shortcut(host, host));
        WATCH.with_borrow(|w| assert_eq!(w.pending, Some(pending)));
    }

    #[test]
    fn stable_pane_does_not_query_dwm_until_it_needs_repair() {
        let windows = ReturnWindows::new();
        let (host, app, hwnd) = windows.handles();
        windows.reset_order();
        unsafe { position(app, HWND_TOP); }
        assert!(above(app, hwnd) && above(hwnd, host));
        CLOAK_CALLS.with(|count| count.set((hwnd, 0)));
        for _ in 0..10 { synchronize_with_foreground(host, app); }
        let calls = CLOAK_CALLS.with(|count| count.get().1);
        eprintln!("pane DWM calls over 10 syncs: {calls}");
        assert_eq!(calls, 0);
        mark_desktop_return(hwnd);
        windows.notify_restore();
        windows.check_return_order();
        assert!(CLOAK_CALLS.with(|count| count.get().1) > 0);
    }

    #[test]
    fn rapid_return_rechecks_a_minimize_between_syncs_without_a_restore_event() {
        let windows = ReturnWindows::new();
        let (host, app, hwnd) = windows.handles();
        windows.reset_order();
        windows.notify_minimize();
        assert!(WATCH.with_borrow(|w| w.minimized.is_empty()));
        follow_shortcut(hwnd);
        sync_shortcut(host, hwnd, Instant::now());
        synchronize_with_foreground(host, hwnd);
        windows.notify_minimize();
        windows.notify_minimize();
        unsafe { ShowWindow(app, SW_SHOWMINNOACTIVE); }
        assert_ne!(unsafe { IsIconic(app) }, 0);
        // No intervening desktop sync, so only MINIMIZESTART saw the app.
        follow_shortcut(hwnd);
        sync_shortcut(host, host, Instant::now());
        WATCH.with_borrow(|w| {
            assert!(w.restored.contains(&(app as usize)));
            assert!(DesktopState::Exposed.with_restored(&w.restored) == DesktopState::Exposed);
        });
        unsafe { ShowWindow(app, SW_SHOWNOACTIVATE); }
        windows.check_return_order();
    }

    #[test]
    fn editor_return_survives_minimize_after_shell_took_focus() {
        let windows = ReturnWindows::new();
        let (host, app, hwnd) = windows.handles();
        let editor = windows.editor();
        let edit = editor.hwnd().cast();
        windows.reset_order();
        follow_shortcut(edit);
        sync_shortcut(host, edit, Instant::now());
        sync_shortcut(host, host, Instant::now());
        synchronize_with_foreground(host, host);
        assert!(WATCH.with_borrow(|w| w.handoff.unwrap().settling));
        windows.notify_minimize();
        unsafe { ShowWindow(app, SW_SHOWMINNOACTIVE); }
        // Only the event saw the minimize during the EDIT settle interval.
        follow_shortcut(host);
        unsafe { ShowWindow(app, SW_SHOWNOACTIVATE); }
        sync_shortcut(host, host, Instant::now());
        windows.check_return_order();
        unsafe {
            assert!(GetWindow(hwnd, GW_OWNER).is_null());
            assert_eq!(GetWindow(edit, GW_OWNER), hwnd);
        }
    }

    #[test]
    fn shell_return_without_restore_event_uses_editor_and_desktop_snapshots() {
        let windows = ReturnWindows::new();
        let (host, app, hwnd) = windows.handles();
        let editor = windows.editor();
        let edit = editor.hwnd().cast();
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, host as isize);
            SetPropW(hwnd, SHELL_OWNED, 1usize as _);
            for focus in [edit, host] {
                windows.reset_order();
                assert!(prepare_shell_shortcut(edit, host));
                ShowWindow(app, SW_SHOWMINNOACTIVE);
                // Neither minimize nor restore notification is delivered.
                sync_shortcut(host, focus, Instant::now());
                synchronize_with_foreground(host, focus);
                sync_shortcut(host, focus, Instant::now());
                assert!(!WATCH.with_borrow(|w| w.restored.contains(&(app as usize))));
                assert!(!defer_search_layout(hwnd, edit));
                assert_eq!(prepare_shell_shortcut(focus, host), focus == edit);
                ShowWindow(app, SW_SHOWNOACTIVATE);
                sync_shortcut(host, host, Instant::now());
                windows.check_return_order();
                assert_eq!(GetWindow(hwnd, GW_OWNER), host);
                assert_eq!(GetWindow(edit, GW_OWNER), hwnd);
                assert!(GetPropW(hwnd, SHORTCUT_OWNER).is_null());
                WATCH.with_borrow_mut(|w| w.restored.clear());
            }
        }
    }

    #[test]
    fn shell_shortcuts_from_app_capture_restore_before_first_posted_sync() {
        check_coalesced_shell_return(false);
    }

    #[test]
    fn shell_shortcuts_from_app_capture_minimize_before_first_posted_sync() {
        check_coalesced_shell_return(true);
    }

    fn check_coalesced_shell_return(minimize_only: bool) {
        let windows = ReturnWindows::new();
        let (host, app, hwnd) = windows.handles();
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, host as isize);
            SetPropW(hwnd, SHELL_OWNED, 1usize as _);
            windows.reset_order();
            if minimize_only { mark_revealed(hwnd); }
            // No focus handoff from an ordinary application or the desktop.
            assert!(!prepare_shell_shortcut(app, host));
            if minimize_only { windows.notify_minimize(); }
            ShowWindow(app, SW_SHOWMINNOACTIVE);
            assert!(!prepare_shell_shortcut(host, host));
            ShowWindow(app, SW_SHOWNOACTIVATE);
            if !minimize_only { windows.notify_restore(); }
            sync_shortcut(host, host, Instant::now());
            windows.check_return_order();
            assert!(!is_revealed(hwnd));
            assert_eq!(GetWindow(hwnd, GW_OWNER), host);
        }
    }

    #[test]
    fn expired_shortcut_does_not_collect_events_or_cancel_a_new_reveal() {
        let windows = ReturnWindows::new();
        let (host, app, hwnd) = windows.handles();
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, host as isize);
            SetPropW(hwnd, SHELL_OWNED, 1usize as _);
        }
        windows.reset_order();
        assert!(prepare_shell_shortcut(hwnd, host));
        assert!(awaiting_desktop_return(hwnd));
        mark_revealed(hwnd);
        WATCH.with_borrow_mut(|w| w.capture.as_mut().unwrap().until = Instant::now());
        windows.notify_minimize();
        windows.notify_restore();
        WATCH.with_borrow(|w| {
            assert!(!w.minimized.contains(&(app as usize)));
            assert!(w.restored.is_empty() && w.handoff.is_none());
        });
        synchronize_with_foreground(host, hwnd);
        assert!(WATCH.with_borrow(|w| w.capture.is_none()));
        assert!(!awaiting_desktop_return(hwnd) && is_revealed(hwnd));
    }

    #[test]
    fn desktop_return_after_pane_kept_focus_does_not_require_app_activation() {
        check_desktop_return(false);
    }

    #[test]
    fn desktop_return_after_editor_kept_focus_does_not_require_app_activation() {
        check_desktop_return(true);
    }

    fn check_desktop_return(with_editor: bool) {
        let windows = ReturnWindows::new();
        let (host, app, hwnd) = windows.handles();
        let editor = with_editor.then(|| windows.editor());
        let focused = editor.as_ref().map_or(hwnd, |w| w.hwnd().cast());
        unsafe {
            let foreground = GetForegroundWindow();
            for (timeout, notify) in [(false, true), (true, true), (true, false), (false, false)] {
                windows.reset_order();
                // Explorer minimizes the app but leaves the pane in front.
                follow_shortcut(focused);
                sync_shortcut(host, focused, Instant::now());
                ShowWindow(app, SW_SHOWMINNOACTIVE);
                assert_ne!(IsIconic(app), 0);
                synchronize_with_foreground(host, focused);
                // Repeat syncs for this keypress must not consume the snapshot.
                sync_shortcut(host, focused, Instant::now());
                assert!(WATCH.with_borrow(|w| !w.restored.contains(&(app as usize))));
                if timeout {
                    let deadline = WATCH.with_borrow(|w| w.handoff.unwrap().deadline);
                    sync_shortcut(host, focused, deadline);
                    synchronize_with_foreground(host, focused);
                    assert!(GetWindow(hwnd, GW_OWNER).is_null());
                }
                assert!(above(hwnd, host));

                // The app is restored before the Shell foreground event.
                follow_shortcut(focused);
                ShowWindow(app, SW_SHOWNOACTIVATE);
                if notify { windows.notify_restore(); }
                sync_shortcut(host, host, Instant::now());
                if with_editor {
                    let handoff = WATCH.with_borrow(|w| w.handoff.unwrap());
                    assert!(handoff.settling);
                    sync_shortcut(host, host, handoff.deadline);
                    assert_eq!(GetWindow(focused, GW_OWNER), hwnd);
                }
                assert!(WATCH.with_borrow(|w| w.restored.contains(&(app as usize))),
                    "timeout={timeout} notification={notify}");
                windows.check_return_order();
                assert_eq!(GetForegroundWindow(), foreground);
                assert!(layer_matches(hwnd, false) && GetWindow(hwnd, GW_OWNER).is_null());
                WATCH.with_borrow_mut(|w| w.restored.clear());
            }
        }
    }

    #[test]
    fn shell_shortcut_only_marks_visible_unpinned_peers_with_the_same_owner() {
        let shell = fixture();
        let host = shell.hwnd().cast();
        let (pane, _) = managed(host);
        let (peer, _) = managed(host);
        let hwnd = pane.hwnd().cast();
        let other = peer.hwnd().cast();
        unsafe {
            for w in [hwnd, other] {
                SetWindowLongPtrW(w, GWLP_HWNDPARENT, host as isize);
                SetPropW(w, SHELL_OWNED, 1usize as _);
            }
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            ShowWindow(other, SW_HIDE);
            assert!(prepare_shell_shortcut(hwnd, host));
            assert!(!awaiting_desktop_return(other));
            ShowWindow(other, SW_SHOWNOACTIVATE);
            SetPropW(other, PINNED_LAYER, 1usize as _);
            assert!(prepare_shell_shortcut(hwnd, host));
            assert!(!awaiting_desktop_return(other));
            RemovePropW(other, PINNED_LAYER);
            assert!(prepare_shell_shortcut(hwnd, host));
            assert!(awaiting_desktop_return(other));
            mark_revealed(other);
            SetWindowLongPtrW(other, GWLP_HWNDPARENT, 0);
            assert!(prepare_shell_shortcut(hwnd, host));
            assert!(!awaiting_desktop_return(other));
        }
    }

    #[test]
    fn cloaked_pane_skips_temporary_ownership_and_shell_return() {
        let fixture = ReturnWindows::new();
        let (host, _, hwnd) = fixture.handles();
        let cloak = |hidden: bool| unsafe {
            crate::pane::native_graphics::set_attribute(
                windows::Win32::Foundation::HWND(hwnd),
                windows::Win32::Graphics::Dwm::DWMWA_CLOAK.0,
                &i32::from(hidden),
            ).unwrap();
        };
        unsafe {
            fixture.reset_order();
            cloak(true);
            assert!(is_visible_unpinned(hwnd) && cloaked(hwnd));
            update_shortcut_owners(host, true);
            assert!(GetWindow(hwnd, GW_OWNER).is_null());
            assert!(!awaiting_desktop_return(hwnd));

            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, host as isize);
            SetPropW(hwnd, SHELL_OWNED, 1usize as _);
            assert!(prepare_shell_shortcut(hwnd, host));
            assert!(awaiting_desktop_return(hwnd), "keyboard hook only checks native visibility");
            fixture.moves.set(0);
            synchronize_with_foreground(host, host);
            assert_eq!(fixture.moves.get(), 0);
            assert!(!awaiting_desktop_return(hwnd));
            cloak(false);
            synchronize_with_foreground(host, host);
            assert!(awaiting_desktop_return(hwnd));
            assert_eq!(GetWindow(hwnd, GW_OWNER), host);
        }
    }

    #[test]
    fn shell_owned_pane_accepts_app_restore_before_desktop_foreground() {
        let windows = ReturnWindows::new();
        let (host, app, hwnd) = windows.handles();
        let editor = windows.editor();
        let edit = editor.hwnd().cast();
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, host as isize);
            SetPropW(hwnd, SHELL_OWNED, 1usize as _);
            assert!(!prepare_shell_shortcut(app, host));
            assert!(!prepare_shell_shortcut(edit, app));
            assert!(!awaiting_desktop_return(hwnd));
            for focused in [edit, hwnd] {
                windows.reset_order();
                assert!(prepare_shell_shortcut(focused, host));
                assert!(!defer_search_layout(hwnd, edit));
                ShowWindow(app, SW_SHOWMINNOACTIVE);
                assert_ne!(IsIconic(app), 0);
                synchronize_with_foreground(host, focused);
                // No Shell foreground sync between minimizing and restoring the app.
                ShowWindow(app, SW_SHOWNOACTIVATE);
                windows.notify_restore();
                WATCH.with_borrow(|w| assert_eq!(w.restored, HashSet::from([app as usize])));
                windows.check_return_order();
                assert_eq!(GetWindow(hwnd, GW_OWNER), host);
                assert_eq!(GetWindow(edit, GW_OWNER), hwnd);
                assert!(GetPropW(hwnd, SHORTCUT_OWNER).is_null());
                WATCH.with_borrow_mut(|w| w.restored.clear());
            }
        }
    }

    #[test]
    fn restored_app_covers_revealed_pane_even_when_editor_keeps_focus() {
        let windows = ReturnWindows::new();
        let (host, app, hwnd) = windows.handles();
        let editor = windows.editor();
        let edit = editor.hwnd().cast();
        unsafe {
            position(hwnd, HWND_TOP);
            position(app, hwnd);
            position(host, app);
            SetPropW(hwnd, DESKTOP_LAYER, 1usize as _);
            mark_revealed(hwnd);
            assert!(above(hwnd, app) && !application_boundary(edit));
            windows.notify_restore();
            assert!(WATCH.with_borrow(|w| w.restored.is_empty()), "ordinary reveal stays active");
            mark_desktop_return(hwnd);
            windows.notify_restore();
            windows.notify_restore();
            WATCH.with_borrow(|w| assert_eq!(w.restored, HashSet::from([app as usize])));
            synchronize_with_foreground(host, edit);
            assert!(above(app, hwnd) && above(hwnd, host));
            assert_eq!(GetWindow(edit, GW_OWNER), hwnd);
            assert!(!is_revealed(hwnd));
        }
    }

    #[test]
    fn returning_host_lowers_pane_below_restored_apps_without_changing_focus() {
        let shown_desktop = fixture();
        let normal_desktop = fixture();
        let view = fixture();
        let app = fixture();
        let (pane, positions) = managed(shown_desktop.hwnd().cast());
        let hwnd = pane.hwnd().cast();
        unsafe {
            SetWindowLongPtrW(view.hwnd().cast(), GWL_STYLE, WS_CHILD as isize);
            SetParent(view.hwnd().cast(), normal_desktop.hwnd().cast());
            ShowWindow(shown_desktop.hwnd().cast(), SW_HIDE);
            for window in [normal_desktop.hwnd(), app.hwnd(), pane.hwnd()] {
                ShowWindow(window.cast(), SW_SHOWNOACTIVATE);
            }
            RemovePropW(hwnd, DESKTOP_LAYER);
            position(hwnd, HWND_TOP);
            position(app.hwnd().cast(), hwnd);
            position(normal_desktop.hwnd().cast(), app.hwnd().cast());
            SetPropW(hwnd, DESKTOP_LAYER, 1usize as _);
            assert!(above(hwnd, app.hwnd().cast()), "model the stale raised position");
            let foreground = GetForegroundWindow();
            synchronize(view.hwnd().cast());
            assert!(above(app.hwnd().cast(), hwnd), "restored app must cover the pane without a click");
            assert!(above(hwnd, normal_desktop.hwnd().cast()));
            assert_eq!(GetForegroundWindow(), foreground);
            assert!(GetWindow(hwnd, GW_OWNER).is_null());
            // A later explicit raise is retained while the host stays unchanged.
            raise_once(hwnd);
            assert!(!GetPropW(hwnd, REVEALED).is_null());
            assert!(above(hwnd, app.hwnd().cast()));
            update_host(hwnd, view.hwnd().cast(), normal_desktop.hwnd().cast());
            positions.set(0);
            synchronize(view.hwnd().cast());
            assert_eq!(positions.get(), 0);
            assert!(above(hwnd, app.hwnd().cast()));
        }
    }

    #[test]
    fn active_pane_stays_out_of_desktop_popup_chain_across_host_switches() {
        let first = fixture();
        let second = fixture();
        let view = fixture();
        let (pane, _) = managed(first.hwnd().cast());
        let hwnd = pane.hwnd().cast();
        unsafe {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetWindowLongPtrW(view.hwnd().cast(), GWL_STYLE, WS_CHILD as isize);
            SetActiveWindow(hwnd);
            assert_eq!(GetActiveWindow(), hwnd);
            for target in [second.hwnd(), first.hwnd(), second.hwnd(), first.hwnd()] {
                SetParent(view.hwnd().cast(), target.cast());
                synchronize(view.hwnd().cast());
                assert!(GetWindow(hwnd, GW_OWNER).is_null());
                assert_eq!(GetAncestor(hwnd, GA_ROOTOWNER), hwnd);
                assert_ne!(GetLastActivePopup(first.hwnd().cast()), hwnd);
                assert_ne!(GetLastActivePopup(second.hwnd().cast()), hwnd);
                assert_eq!(GetActiveWindow(), hwnd, "host synchronization must not change keyboard activation");
            }
        }
    }

    #[test]
    fn dynamic_host_switch_preserves_apps_geometry_visibility_and_topmost() {
        let first = fixture();
        let second = fixture();
        let view = fixture();
        let app = fixture();
        let (pane, positions) = managed(first.hwnd().cast());
        let (hidden, _) = managed(first.hwnd().cast());
        let (pinned, _) = managed(first.hwnd().cast());
        let hwnd = pane.hwnd().cast();
        unsafe {
            SetWindowLongPtrW(view.hwnd().cast(), GWL_STYLE, WS_CHILD as isize);
            SetParent(view.hwnd().cast(), first.hwnd().cast());
            ShowWindow(hidden.hwnd().cast(), SW_HIDE);
            set_layer(pinned.hwnd().cast(), true);
            let mut before = RECT::default();
            GetWindowRect(hwnd, &raw mut before);
            for (old, new) in [(first.hwnd().cast(), second.hwnd().cast()),
                (second.hwnd().cast(), first.hwnd().cast())] {
                ShowWindow(old, SW_HIDE);
                ShowWindow(new, SW_SHOWNOACTIVATE);
                position(app.hwnd().cast(), HWND_TOP);
                position(new, app.hwnd().cast());
                RemovePropW(hwnd, DESKTOP_LAYER);
                position(hwnd, new);
                SetPropW(hwnd, DESKTOP_LAYER, 1usize as _);
                assert!(above(new, hwnd), "fixture must start with the new desktop covering the pane");
                SetParent(view.hwnd().cast(), new);
                let foreground = GetForegroundWindow();
                synchronize(view.hwnd().cast());
                assert_eq!(GetPropW(hwnd, HOST), new);
                assert!(GetWindow(hwnd, GW_OWNER).is_null(), "pane must not join Explorer's activation chain");
                assert!(above(hwnd, new), "pane must follow the live icon host");
                assert!(above(app.hwnd().cast(), hwnd), "ordinary application must stay above pane");
                assert_eq!(GetForegroundWindow(), foreground, "repair must not activate");
                assert_eq!(IsWindowVisible(hidden.hwnd().cast()), 0);
                assert_eq!(GetPropW(hidden.hwnd().cast(), HOST), new);
                assert_eq!(GetPropW(pinned.hwnd().cast(), HOST), new);
                assert!(GetWindow(hidden.hwnd().cast(), GW_OWNER).is_null());
                assert!(GetWindow(pinned.hwnd().cast(), GW_OWNER).is_null());
                assert_ne!(GetWindowLongW(pinned.hwnd().cast(), GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
                assert_eq!(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
                let mut after = RECT::default();
                GetWindowRect(hwnd, &raw mut after);
                assert_eq!((after.left, after.top, after.right, after.bottom),
                    (before.left, before.top, before.right, before.bottom));
                positions.set(0);
                synchronize(view.hwnd().cast());
                synchronize(std::ptr::null_mut());
                assert_eq!(positions.get(), 0, "unchanged or unavailable host must not reorder panes");
                assert_eq!(GetPropW(hwnd, HOST), new);
            }
        }
        WATCH.with(|watch| {
            assert_eq!(watch.borrow().panes.len(), 3);
            assert!(watch.borrow().pending.is_some());
        });
        drop(pinned);
        drop(hidden);
        drop(pane);
        WATCH.with(|watch| {
            assert!(watch.borrow().panes.is_empty());
            assert_eq!(watch.borrow().timer, 0);
            assert!(watch.borrow().hooks.is_empty());
        });
    }

    #[test]
    fn shortcut_only_groups_visible_unpinned_panes_without_an_owner() {
        let host = fixture();
        let other = fixture();
        let desktop = host.hwnd().cast();
        let (pane, _) = managed(desktop);
        let (hidden, _) = managed(desktop);
        let (pinned, _) = managed(desktop);
        let (owned, _) = managed(desktop);
        let hwnd = pane.hwnd().cast();
        unsafe {
            for w in [&host, &pane, &pinned, &owned] {
                ShowWindow(w.hwnd().cast(), SW_SHOWNOACTIVATE);
            }
            ShowWindow(hidden.hwnd().cast(), SW_HIDE);
            assert!(set_layer(hwnd, false));
            assert!(set_layer(pinned.hwnd().cast(), true));
            SetWindowLongPtrW(owned.hwnd().cast(), GWLP_HWNDPARENT, other.hwnd() as isize);
            let foreground = GetForegroundWindow();
            update_shortcut_owners(desktop, false);
            assert_eq!(GetWindow(hwnd, GW_OWNER), desktop);
            assert!(following_desktop(hwnd, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE));
            assert!(!following_desktop(hwnd, REORDER_WITHOUT_ACTIVATION));
            assert!(!following_desktop(hwnd, SWP_NOMOVE | SWP_NOSIZE));
            assert!(GetWindow(hidden.hwnd().cast(), GW_OWNER).is_null());
            assert!(GetWindow(pinned.hwnd().cast(), GW_OWNER).is_null());
            assert_eq!(GetWindow(owned.hwnd().cast(), GW_OWNER), other.hwnd().cast());
            assert_eq!(GetForegroundWindow(), foreground);
            update_shortcut_owners(std::ptr::null_mut(), false);
            assert!(GetWindow(hwnd, GW_OWNER).is_null());
            assert!(GetPropW(hwnd, SHORTCUT_OWNER).is_null());
            assert!(layer_matches(hwnd, false));
            assert!(layer_matches(pinned.hwnd().cast(), true));
            assert_eq!(IsWindowVisible(hidden.hwnd().cast()), 0);
            assert_eq!(GetWindow(owned.hwnd().cast(), GW_OWNER), other.hwnd().cast());
            update_shortcut_owners(desktop, false);
            assert!(set_layer(hwnd, true));
            assert!(GetWindow(hwnd, GW_OWNER).is_null());
            assert!(layer_matches(hwnd, true));
        }
    }

    #[test]
    fn shortcut_handoff_ends_on_foreground_change_timeout_or_close() {
        let original = fixture();
        let (pane, _) = managed(original.hwnd().cast());
        let previous = original.hwnd().cast();
        let next = pane.hwnd().cast();
        follow_shortcut(previous);
        let now = Instant::now();
        assert!(WATCH.with_borrow(|watch| watch.pending.is_some()));
        for foreground in [previous, std::ptr::null_mut()] {
            sync_shortcut(previous, foreground, now);
            assert!(WATCH.with_borrow(|watch| watch.handoff.is_some()));
        }
        sync_shortcut(previous, next, now);
        assert!(WATCH.with_borrow(|watch| watch.handoff.is_none()));
        follow_shortcut(previous);
        let deadline = WATCH.with_borrow(|watch| watch.handoff.unwrap().deadline);
        sync_shortcut(previous, previous, deadline);
        assert!(WATCH.with_borrow(|watch| watch.handoff.is_none()));
        follow_shortcut(previous);
        drop(pane);
        WATCH.with_borrow(|watch| {
            assert!(watch.handoff.is_none() && watch.pending.is_none());
            assert_eq!(watch.timer, 0);
        });
        assert!(SHORTCUT.with(|hook| hook.get().is_null()));
    }

    #[test]
    fn winevent_delivery_coalesces_work_and_stops_after_settling() {
        let owner = fixture();
        let event_window = fixture();
        let (pane, _) = managed(owner.hwnd().cast());
        // Include this test process to exercise real out-of-context delivery
        // with NotifyWinEvent; production skips its own window mutations.
        let old = WATCH.with(|watch| std::mem::take(&mut watch.borrow_mut().hooks));
        for hook in old { unsafe { UnhookWinEvent(hook); } }
        let hooks = register_hooks(WINEVENT_OUTOFCONTEXT);
        assert_eq!(hooks.len(), 4);
        WATCH.with(|watch| watch.borrow_mut().hooks = hooks);
        fn pump_until(done: impl Fn() -> bool) {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                unsafe {
                    let mut message = MSG::default();
                    while PeekMessageW(&raw mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        DispatchMessageW(&message);
                    }
                }
                if done() { break; }
                assert!(std::time::Instant::now() < until, "WinEvent work did not settle");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        let idle = || WATCH.with(|watch| {
            let watch = watch.borrow();
            watch.timer == 0 && watch.pending.is_none()
        });
        pump_until(idle);
        let target = event_window.hwnd().cast();
        WATCH.with(|watch| watch.borrow_mut().desktop[0] = target as usize);
        assert!(!relevant(EVENT_OBJECT_NAMECHANGE, target, OBJID_WINDOW, 0));
        assert!(!relevant(EVENT_OBJECT_PARENTCHANGE, target, OBJID_CLIENT, 1));
        assert!(!relevant(EVENT_OBJECT_PARENTCHANGE, owner.hwnd().cast(), OBJID_WINDOW, 0));
        for event in [EVENT_OBJECT_REORDER, EVENT_OBJECT_PARENTCHANGE] {
            WATCH.with(|watch| watch.borrow_mut().desktop[0] = target as usize);
            unsafe { NotifyWinEvent(event, target, OBJID_WINDOW, 0); }
            pump_until(|| WATCH.with(|watch| watch.borrow().timer != 0));
            pump_until(idle);
        }
        for delay in [250, 1_000] {
            schedule(delay);
            let slow_timer = WATCH.with(|watch| watch.borrow().timer);
            assert_ne!(slow_timer, 0);
            check_order();
            assert_eq!(WATCH.with(|watch| watch.borrow().timer), slow_timer,
                "ordinary window reorders must not cancel Explorer recovery");
            request_sync();
            let pending = WATCH.with(|watch| watch.borrow().pending);
            assert!(pending.is_some(), "fresh event must post work immediately");
            assert_eq!(WATCH.with(|watch| watch.borrow().timer), 0, "cancel the slow retry");
            for _ in 0..20 { request_sync(); }
            assert_eq!(WATCH.with(|watch| watch.borrow().pending), pending,
                "a continuous burst must not postpone already queued work");
            // KillTimer does not remove already queued timer messages.
            unsafe { dispatch(std::ptr::null_mut(), WM_TIMER, slow_timer, 0); }
            assert_eq!(WATCH.with(|watch| watch.borrow().pending), pending);
            pump_until(idle);
        }
        WATCH.with(|watch| assert_eq!(watch.borrow().retries, 0));
        drop(pane);
        WATCH.with(|watch| {
            assert!(watch.borrow().hooks.is_empty());
            assert_eq!(watch.borrow().timer, 0);
            assert!(watch.borrow().pending.is_none());
        });
    }

    #[test]
    fn destroying_pending_receiver_reposts_to_surviving_pane() {
        let owner = fixture();
        let (first, _) = managed(owner.hwnd().cast());
        let (second, _) = managed(owner.hwnd().cast());
        let old = WATCH.with(|watch| watch.borrow().pending.unwrap());
        assert_eq!(old.0, first.hwnd() as usize);
        drop(first);
        let new = WATCH.with(|watch| watch.borrow().pending.unwrap());
        assert_eq!(new.0, second.hwnd() as usize);
        assert_ne!(new.1, old.1);
        drop(second);
        WATCH.with(|watch| {
            let watch = watch.borrow();
            assert!(watch.pending.is_none() && watch.hooks.is_empty() && watch.panes.is_empty());
            assert_eq!(watch.timer, 0);
        });
    }

    #[test]
    fn host_repair_crosses_zero_area_helpers_but_keeps_apps_above() {
        let owner = fixture();
        let app = fixture();
        let helper = fixture();
        let (pane, _) = managed(owner.hwnd().cast());
        let hwnd = pane.hwnd().cast();
        unsafe {
            for window in [owner.hwnd(), app.hwnd(), helper.hwnd(), pane.hwnd()] {
                ShowWindow(window.cast(), SW_SHOWNOACTIVATE);
            }
            position(app.hwnd().cast(), HWND_TOP);
            position(owner.hwnd().cast(), app.hwnd().cast());
            assert_ne!(SetWindowPos(helper.hwnd().cast(), owner.hwnd().cast(), 0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOOWNERZORDER), 0);
            position(hwnd, helper.hwnd().cast());
            assert_ne!(IsWindowVisible(helper.hwnd().cast()), 0);
            assert!(!application_boundary(helper.hwnd().cast()));
            assert!(above(owner.hwnd().cast(), hwnd));
            repair_order(hwnd, owner.hwnd().cast());
            assert!(above(hwnd, owner.hwnd().cast()));
            assert!(above(app.hwnd().cast(), hwnd));
            assert_eq!(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
        }
    }

    #[test]
    fn search_tracks_the_desktop_host_with_its_owned_editor() {
        let _apartment = crate::pane::test_support::apartment();
        let _graphics = crate::pane::native_graphics::GraphicsLifetime;
        let model = Rc::new(RefCell::new(crate::pane::tests::test_model("Search host regression")));
        let search = crate::pane::search::create(RectDip::new(50.0, 350.0, 240.0, 56.0), model, |_| false).unwrap();
        let hwnd = search.hwnd().cast();
        let watched = || WATCH.with_borrow(|watch| watch.panes.contains(&(hwnd as usize)));
        assert!(managed_pane(hwnd) && watched());
        unsafe {
            let editor = GetPropW(hwnd, windows_sys::w!("LucidDesk.SearchInput"));
            assert_eq!(GetWindow(editor, GW_OWNER), hwnd);
            if windows_before_11() {
                let host = fixture();
                let desktop = host.hwnd().cast();
                set_layer(hwnd, false);
                ShowWindow(desktop, SW_SHOWNOACTIVATE);
                position(desktop, HWND_TOP);
                assert!(place_after(hwnd, desktop, desktop));
                assert!(above(desktop, hwnd));
                synchronize_with_foreground(desktop, desktop);
                assert!(above(hwnd, desktop));
                assert!(GetWindow(hwnd, GW_OWNER).is_null());
                assert!(!native_topmost(hwnd));
                assert!(above(editor, hwnd));
                assert_eq!(GetWindow(editor, GW_OWNER), hwnd);

                // A real owner move must carry the pane and EDIT together,
                // before any WinEvent or timer can repair a missing frame.
                let blocker = fixture();
                let other = blocker.hwnd().cast();
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                ShowWindow(other, SW_SHOWNOACTIVATE);
                position(other, HWND_TOP);
                assert!(above(other, desktop));
                follow_shortcut(editor);
                let now = Instant::now();
                sync_shortcut(desktop, editor, now);
                assert_eq!(GetWindow(hwnd, GW_OWNER), desktop);
                let height = || {
                    let mut rect = RECT::default();
                    assert_ne!(GetWindowRect(hwnd, &raw mut rect), 0);
                    rect.bottom - rect.top
                };
                let compact = height();
                SetWindowTextW(editor, windows_sys::w!("query"));
                SendMessageW(hwnd, crate::pane::search::INPUT, 0, 0);
                assert_eq!(height(), compact, "don't resize during the Shell move");
                // The foreground event can precede the last owner-group move.
                sync_shortcut(desktop, desktop, now);
                SetWindowTextW(editor, windows_sys::w!("latest"));
                SendMessageW(hwnd, crate::pane::search::INPUT, 0, 0);
                assert_eq!(height(), compact);
                let until = WATCH.with_borrow(|watch| watch.handoff.unwrap().deadline);
                sync_shortcut(desktop, desktop, until - Duration::from_millis(1));
                assert!(following_desktop(hwnd, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE));
                assert_ne!(SetWindowPos(desktop, HWND_TOP, 0, 0, 0, 0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE), 0);
                assert!(above(desktop, other) && above(hwnd, desktop) && above(editor, hwnd));
                sync_shortcut(desktop, desktop, until);
                assert!(GetWindow(hwnd, GW_OWNER).is_null());
                let restore = crate::pane::search::RESTORE_LAYOUT;
                let mut msg = MSG::default();
                assert_ne!(PeekMessageW(&raw mut msg, hwnd, restore, restore, PM_REMOVE), 0);
                DispatchMessageW(&msg);
                assert!(height() > compact, "apply the deferred result layout");
                assert_eq!(PeekMessageW(&raw mut msg, hwnd, restore, restore, PM_REMOVE), 0);
                assert_eq!(GetWindow(editor, GW_OWNER), hwnd);
                assert!(layer_matches(hwnd, false));
                follow_shortcut(editor);
                sync_shortcut(desktop, desktop, Instant::now());
                assert_eq!(GetWindow(hwnd, GW_OWNER), desktop);
                sync_shortcut(desktop, other, Instant::now());
                assert!(GetWindow(hwnd, GW_OWNER).is_null());
                assert_eq!(GetWindow(editor, GW_OWNER), hwnd);
            }
            drop(search);
            assert_eq!(IsWindow(editor), 0);
            assert!(!watched());
        }
    }

    #[test]
    #[ignore = "Toggles the real Shell desktop; run alone in an interactive session"]
    fn real_shell_show_desktop_preserves_pane_pixels() {
        check_shell_show_desktop(false);
    }

    #[test]
    #[ignore = "Toggles the real Shell desktop; run alone in an interactive session"]
    fn real_shell_rapid_return_with_pane_and_editor_focus() {
        check_shell_show_desktop(true);
    }

    fn check_shell_show_desktop(rapid: bool) {
        use windows_sys::Win32::Graphics::Gdi::*;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
        fn marker_visible(pixel: u32) -> bool {
            pixel & 0xff >= 200 && (pixel >> 16) & 0xff >= 200 && (pixel >> 8) & 0xff < 16
        }
        fn toggle() {
            let keys = [(VK_LWIN, 0), (0x44, 0), (0x44, KEYEVENTF_KEYUP), (VK_LWIN, KEYEVENTF_KEYUP)];
            let input: Vec<_> = keys.into_iter().map(|(key, flags)| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() } },
            }).collect();
            assert_eq!(unsafe { SendInput(input.len() as u32, input.as_ptr(), size_of::<INPUT>() as i32) }, 4);
        }
        unsafe fn focus(hwnd: HWND) {
            unsafe {
                SetForegroundWindow(hwnd);
                SendMessageW(hwnd, WM_NULL, 0, 0);
                if GetForegroundWindow() != hwnd {
                    let mut bounds = RECT::default();
                    GetWindowRect(hwnd, &raw mut bounds);
                    let desktop = RemovePropW(hwnd, DESKTOP_LAYER);
                    SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
                    let point = POINT { x: bounds.left + 40, y: bounds.top + 60 };
                    SetCursorPos(point.x, point.y);
                    assert_eq!(WindowFromPoint(point), hwnd, "click only the test window");
                    let input: Vec<_> = [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP].into_iter().map(|flags| INPUT {
                        r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } },
                    }).collect();
                    SendInput(2, input.as_ptr(), size_of::<INPUT>() as i32);
                    let until = std::time::Instant::now() + std::time::Duration::from_millis(500);
                    while std::time::Instant::now() < until {
                        let mut msg = MSG::default();
                        while PeekMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 { TranslateMessage(&msg); DispatchMessageW(&msg); }
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
                    if !desktop.is_null() { SetPropW(hwnd, DESKTOP_LAYER, desktop); }
                }
                assert_eq!(GetForegroundWindow(), GetAncestor(hwnd, GA_ROOT), "test must actually obtain foreground");
            }
        }
        fn desktop_id(manager: &windows::Win32::UI::Shell::IVirtualDesktopManager, marker: &Window) -> windows::core::GUID {
            let id = std::cell::Cell::new(windows::core::GUID::zeroed());
            // Explorer on Windows 10 can initially report GUID_NULL for a
            // newly shown window. Never send keys on an unidentified desktop.
            crate::pane::test_support::pump_until(|| {
                let hwnd = windows::Win32::Foundation::HWND(marker.hwnd());
                let Ok(current) = (unsafe { manager.GetWindowDesktopId(hwnd) }) else { return false; };
                id.set(current);
                current != windows::core::GUID::zeroed()
            }, "require a known virtual desktop");
            id.get()
        }
        const TRANSITION: Duration = Duration::from_millis(1600);
        let before_return = if rapid { Duration::from_millis(600) } else { TRANSITION };
        let check_interval = |first: Instant| {
            if rapid {
                let elapsed = first.elapsed();
                eprintln!("Win+D interval: {elapsed:?}");
                assert!(elapsed < Duration::from_millis(1_250), "missed the rapid return window");
            }
        };
        fn pump() {
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 { DispatchMessageW(&raw const msg); }
            }
        }
        fn settle() {
            let until = Instant::now() + TRANSITION;
            while Instant::now() < until {
                pump();
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        // Two GetPixel calls on a remote desktop can block for several
        // frames. The observer must not stall the UI thread that receives
        // Explorer events. Deliver every sample, including the first one.
        fn observe<const N: usize>(points: [POINT; N], duration: Duration, mut check: impl FnMut([u32; N])) {
            use std::sync::mpsc::{channel, TryRecvError};
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                MsgWaitForMultipleObjectsEx, MWMO_INPUTAVAILABLE, QS_ALLINPUT,
            };
            std::thread::scope(|scope| {
                let (send, receive) = channel();
                scope.spawn(move || unsafe {
                    let dc = GetDC(std::ptr::null_mut());
                    assert!(!dc.is_null());
                    let until = Instant::now() + duration;
                    while Instant::now() < until {
                        let pixels = points.map(|point| GetPixel(dc, point.x, point.y));
                        if send.send(pixels).is_err() { break; }
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    ReleaseDC(std::ptr::null_mut(), dc);
                });
                let mut sampled = false;
                loop {
                    pump();
                    match receive.try_recv() {
                        Ok(pixels) => { sampled = true; check(pixels); }
                        Err(TryRecvError::Empty) => unsafe {
                            // Explorer sends synchronous position changes to each
                            // owned popup. A channel timeout stalls every send,
                            // unlike the normal Win32 message loop.
                            let status = MsgWaitForMultipleObjectsEx(
                                0, std::ptr::null(), 5, QS_ALLINPUT, MWMO_INPUTAVAILABLE,
                            );
                            assert_ne!(status, u32::MAX, "waiting for desktop messages failed");
                        },
                        Err(TryRecvError::Disconnected) => break,
                    }
                }
                assert!(sampled, "no desktop pixels sampled");
            });
        }
        let _apartment = crate::pane::test_support::apartment();
        struct TestDesktop { marker: Window, manager: windows::Win32::UI::Shell::IVirtualDesktopManager }
        fn desktop_key(key: u16) {
            let keys = [(VK_LWIN, 0), (VK_CONTROL, 0), (key, 0), (key, KEYEVENTF_KEYUP), (VK_CONTROL, KEYEVENTF_KEYUP), (VK_LWIN, KEYEVENTF_KEYUP)];
            let input: Vec<_> = keys.into_iter().map(|(key, flags)| INPUT {
                r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() } },
            }).collect();
            unsafe { assert_eq!(SendInput(6, input.as_ptr(), size_of::<INPUT>() as i32), 6); }
        }
        impl Drop for TestDesktop {
            fn drop(&mut self) {
                if unsafe { self.manager.IsWindowOnCurrentVirtualDesktop(windows::Win32::Foundation::HWND(self.marker.hwnd())) }.is_ok_and(|v| v.as_bool()) {
                    desktop_key(VK_F4);
                    std::thread::sleep(std::time::Duration::from_millis(700));
                }
            }
        }
        let _desktop = {
            unsafe {
                let manager: windows::Win32::UI::Shell::IVirtualDesktopManager = windows::Win32::System::Com::CoCreateInstance(
                    &windows::Win32::UI::Shell::VirtualDesktopManager, None, windows::Win32::System::Com::CLSCTX_ALL).unwrap();
                let previous_marker = Window::new("Original desktop test marker").size(1, 1).style(WS_OVERLAPPEDWINDOW)
                    .on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0)).create().unwrap();
                ShowWindow(previous_marker.hwnd().cast(), SW_SHOWNOACTIVATE);
                SetWindowPos(previous_marker.hwnd().cast(), HWND_BOTTOM, -32000, -32000, 1, 1, SWP_NOACTIVATE);
                let previous = desktop_id(&manager, &previous_marker);
                desktop_key(0x44);
                std::thread::sleep(std::time::Duration::from_millis(1000));
                let marker = Window::new("Desktop test marker").size(1, 1).style(WS_OVERLAPPEDWINDOW)
                    .on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0)).create().unwrap();
                ShowWindow(marker.hwnd().cast(), SW_SHOWNOACTIVATE);
                SetWindowPos(marker.hwnd().cast(), HWND_BOTTOM, -32000, -32000, 1, 1, SWP_NOACTIVATE);
                let created = desktop_id(&manager, &marker);
                assert_ne!(previous, created, "must create an isolated desktop before testing");
                Some(TestDesktop { marker, manager })
            }
        };
        let diagnostic_dir = tempfile::tempdir().unwrap();
        luciddesk_diagnostics::initialize(&diagnostic_dir.path().join("probe.db"), "test", "test", String::new);
        luciddesk_diagnostics::set_level(luciddesk_diagnostics::Level::Info);
        unsafe {
            let _graphics = crate::pane::native_graphics::GraphicsLifetime;
            let model = Rc::new(RefCell::new(crate::pane::tests::test_model("Shell visibility regression")));
            model.borrow_mut().backdrop = luciddesk_core::Backdrop::Acrylic;
            let pane = super::super::create(RectDip::new(50.0, 50.0, 200.0, 160.0), model, |_| false).unwrap();
            let hwnd = pane.hwnd().cast();
            set_layer(hwnd, false);
            let mut extra_panes = Vec::new();
            for index in 0..7 {
                let model = Rc::new(RefCell::new(crate::pane::tests::test_model("Shell visibility peer")));
                let peer = super::super::create(RectDip::new(400.0 + (index % 3) as f32 * 270.0,
                    50.0 + (index / 3) as f32 * 180.0, 200.0, 160.0), model, |_| false).unwrap();
                set_layer(peer.hwnd().cast(), false);
                extra_panes.push(peer);
            }
            let search_model = Rc::new(RefCell::new(crate::pane::tests::test_model("Shell search visibility regression")));
            search_model.borrow_mut().backdrop = luciddesk_core::Backdrop::Acrylic;
            let search = crate::pane::search::create(RectDip::new(50.0, 350.0, 240.0, 56.0), search_model, |_| false).unwrap();
            let search_hwnd = search.hwnd().cast();
            set_layer(search_hwnd, false);
            let shell = GetShellWindow();
            let shell_owned = !windows_before_11();
            let expected_owner = if shell_owned { shell } else { std::ptr::null_mut() };
            assert_eq!(GetWindow(hwnd, GW_OWNER), expected_owner);
            assert_eq!(GetWindow(search_hwnd, GW_OWNER), expected_owner);
            // An ordinary application has its own input queue. Sharing the pane
            // thread changes Show Desktop activation and invalidates this probe.
            struct Application { handle: usize, stop: std::sync::mpsc::Sender<()>, thread: Option<std::thread::JoinHandle<()>> }
            impl Application { fn hwnd(&self) -> HWND { self.handle as HWND } }
            impl Drop for Application {
                fn drop(&mut self) { let _ = self.stop.send(()); let _ = self.thread.take().unwrap().join(); }
            }
            let (ready, receive) = std::sync::mpsc::channel();
            let (stop, stopped) = std::sync::mpsc::channel();
            let thread = std::thread::spawn(move || {
                let app = Window::new("Show Desktop ordinary application").size(200, 160)
                    .style(WS_OVERLAPPEDWINDOW).on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0))
                    .create().unwrap();
                ready.send(app.hwnd() as usize).unwrap();
                while stopped.recv_timeout(std::time::Duration::from_millis(5)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                    let mut msg = MSG::default();
                    while PeekMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&msg); DispatchMessageW(&msg);
                    }
                }
            });
            let app = Application { handle: receive.recv().unwrap(), stop, thread: Some(thread) };
            SetWindowPos(app.hwnd().cast(), HWND_TOP, 450, 200, 200, 160, SWP_NOACTIVATE);
            ShowWindow(app.hwnd().cast(), SW_SHOW);
            focus(app.hwnd().cast());
            settle();
            let mut bounds = RECT::default();
            GetWindowRect(hwnd, &raw mut bounds);
            let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
            let mut point = POINT { x: bounds.left + (20.0 * scale) as i32, y: bounds.top + (55.0 * scale) as i32 };
            eprintln!("baseline pane={} parent={} hit={}", super::super::desktop_diagnostics::facts(hwnd),
                super::super::desktop_diagnostics::facts(GetParent(hwnd)), super::super::desktop_diagnostics::facts(WindowFromPoint(point)));
            assert_eq!(WindowFromPoint(point), hwnd, "the pixel baseline must belong to the test pane");
            let dc = GetDC(std::ptr::null_mut());
            let expected = GetPixel(dc, point.x, point.y);
            ReleaseDC(std::ptr::null_mut(), dc);
            assert_eq!(expected, 0xff00ff, "sample opaque test content inside the Acrylic surface");
            eprintln!("before pane={} hit={:?} pixel={expected:#x}", super::super::desktop_diagnostics::facts(hwnd), WindowFromPoint(point));
            let mut search_rect = RECT::default();
            GetWindowRect(search_hwnd, &raw mut search_rect);
            let search_point = POINT { x: search_rect.left + (16.0 * scale) as i32, y: search_rect.top + (16.0 * scale) as i32 };
            let dc = GetDC(std::ptr::null_mut());
            let search_pixel = GetPixel(dc, search_point.x, search_point.y);
            ReleaseDC(std::ptr::null_mut(), dc);
            assert!(marker_visible(search_pixel), "missing search marker before Win+D: {search_pixel:#x}");
            let search_editor = GetPropW(search_hwnd, windows_sys::w!("LucidDesk.SearchInput"));
            assert!(!search_editor.is_null());
            assert_eq!(GetWindow(search_editor, GW_OWNER), search_hwnd);
            assert_eq!(GetWindowLongW(search_editor, GWL_STYLE) as u32 & WS_CHILD, 0);
            let assert_backdrops = || {
                for pane in [hwnd, search_hwnd] {
                    assert_eq!(GetWindowLongW(pane, GWL_STYLE) as u32 & WS_CHILD, 0);
                    assert_eq!(SendMessageW(pane, TEST_HOST_BACKDROP, 0, 0), 1,
                        "expected native Acrylic on {pane:?}");
                }
            };
            if shell_owned {
                assert_backdrops();
                // The application does not overlap search at this point.
                let px = search_point.x; let py = search_point.y;
                let (ready, started) = std::sync::mpsc::channel();
                let observer = std::thread::spawn(move || {
                    let dc = GetDC(std::ptr::null_mut());
                    let until = std::time::Instant::now() + std::time::Duration::from_millis(450);
                    ready.send(()).unwrap();
                    let mut missing = Vec::new();
                    while std::time::Instant::now() < until {
                        let pixel = GetPixel(dc, px, py);
                        if !marker_visible(pixel) { missing.push(pixel); }
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    }
                    ReleaseDC(std::ptr::null_mut(), dc);
                    missing
                });
                started.recv().unwrap();
                for _ in 0..3 { super::super::raise_once(search_hwnd); }
                assert_eq!(GetWindow(search_hwnd, GW_OWNER), expected_owner);
                settle();
                assert!(observer.join().unwrap().is_empty(), "already-visible reveal must not flicker");
            }
            for (reveal, focus_pane, drag) in [(false, false, false), (true, false, false), (false, true, false), (true, true, false), (false, true, true), (true, true, true)] {
                if rapid && (!focus_pane || drag) { continue; }
                focus(app.hwnd().cast());
                // Let Explorer consume the preceding foreground change before
                // moving focus back to a pane for the next scenario.
                settle();
                if reveal {
                    let px = point.x; let py = point.y;
                    let (ready, started) = std::sync::mpsc::channel();
                    let observer = std::thread::spawn(move || {
                        let dc = GetDC(std::ptr::null_mut());
                        let until = std::time::Instant::now() + std::time::Duration::from_millis(450);
                        ready.send(()).unwrap();
                        let mut missing = Vec::new();
                        while std::time::Instant::now() < until {
                            let pixel = GetPixel(dc, px, py);
                            if !marker_visible(pixel) { missing.push(pixel); }
                            std::thread::sleep(std::time::Duration::from_millis(2));
                        }
                        ReleaseDC(std::ptr::null_mut(), dc);
                        missing
                    });
                    started.recv().unwrap();
                    super::super::raise_once(hwnd);
                    settle();
                    let missing = observer.join().unwrap();
                    assert!(missing.is_empty(), "explicit reveal flickered: {missing:?}");
                    assert!(above(hwnd, app.hwnd().cast()),
                        "explicit reveal must cover the application: pane={} app={} revealed={}",
                        super::super::desktop_diagnostics::facts(hwnd),
                        super::super::desktop_diagnostics::facts(app.hwnd()), is_revealed(hwnd));
                    assert!(layer_matches(hwnd, false), "explicit reveal must end in the normal band");
                }
                if focus_pane {
                    focus(hwnd);
                    assert_eq!(GetFocus(), hwnd, "pane must actually receive keyboard focus");
                }
                if drag {
                    GetWindowRect(hwnd, &raw mut bounds);
                    let x = bounds.left + (80.0 * scale) as i32;
                    let y = bounds.top + (15.0 * scale) as i32;
                    assert_eq!(WindowFromPoint(POINT { x, y }), hwnd);
                    let before = bounds;
                    // Native caption dragging pumps a modal loop. Supply motion
                    // from another thread, as a real mouse driver would.
                    let mouse = std::thread::spawn(move || {
                        let send = |flags| {
                            let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 {
                                mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } } };
                            assert_eq!(SendInput(1, &input, size_of::<INPUT>() as i32), 1);
                        };
                        SetCursorPos(x, y);
                        send(MOUSEEVENTF_LEFTDOWN);
                        for step in 1..=20 {
                            std::thread::sleep(std::time::Duration::from_millis(260));
                            SetCursorPos(x + step * 3, y + step * 2);
                        }
                        send(MOUSEEVENTF_LEFTUP);
                    });
                    settle();
                    mouse.join().unwrap();
                    GetWindowRect(hwnd, &raw mut bounds);
                    assert_ne!((bounds.left, bounds.top), (before.left, before.top), "long drag must really move the pane");
                    assert_eq!(IsIconic(app.hwnd()), 0, "drag itself must not minimize the ordinary app");
                    point = POINT { x: bounds.left + (20.0 * scale) as i32, y: bounds.top + (55.0 * scale) as i32 };
                }
                let first = Instant::now();
                toggle();
                struct Restore(bool);
                impl Drop for Restore { fn drop(&mut self) { if self.0 { toggle(); } } }
                let mut restore = Restore(true);
                let started = std::time::Instant::now();
                let mut missing = Vec::new();
                let mut search_missing = Vec::new();
                let mut samples = 0;
                observe([point, search_point], before_return, |[pixel, search_pixel]| {
                    if !marker_visible(search_pixel) {
                        if search_missing.is_empty() {
                            eprintln!("missing search pane={} hit={} foreground={} revealed={} returning={}",
                                super::super::desktop_diagnostics::facts(search_hwnd),
                                super::super::desktop_diagnostics::facts(WindowFromPoint(search_point)),
                                super::super::desktop_diagnostics::facts(GetForegroundWindow()),
                                is_revealed(search_hwnd), awaiting_desktop_return(search_hwnd));
                        }
                        search_missing.push((started.elapsed().as_millis(), search_pixel));
                    }
                    assert_eq!(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0, "Win+D must not use temporary topmost protection");
                    samples += 1;
                    if !marker_visible(pixel) { missing.push((started.elapsed().as_millis(), pixel)); }
                });
                eprintln!("transition reveal={reveal} focus_pane={focus_pane} drag={drag} samples={samples} missing={} first={:?} last={:?}", missing.len(), missing.first(), missing.last());
                eprintln!("after toggle parent={:?} facts={} foreground={}", GetParent(hwnd), super::super::desktop_diagnostics::facts(hwnd), super::super::desktop_diagnostics::facts(GetForegroundWindow()));
                assert!(search_missing.is_empty(), "search pane disappeared during Win+D: {search_missing:x?}");
                assert!(missing.is_empty(), "pane disappeared during Win+D: {missing:?}");
                let view = luciddesk_explorer::desktop_view().unwrap_or_default() as HWND;
                let host = host(view, GetShellWindow());
                let dc = GetDC(std::ptr::null_mut());
                let pixel = GetPixel(dc, point.x, point.y);
                ReleaseDC(std::ptr::null_mut(), dc);
                eprintln!("reveal={reveal} pane={} host={} above={} pixel={pixel:#x}",
                    super::super::desktop_diagnostics::facts(hwnd), super::super::desktop_diagnostics::facts(host), above(hwnd, host));
                assert_ne!(IsIconic(app.hwnd().cast()), 0, "Win+D must actually minimize the ordinary application");
                assert!(above(hwnd, host));
                assert!(marker_visible(pixel), "pane content must remain on the desktop: {pixel:#x}");
                check_interval(first);
                toggle();
                restore.0 = false;
                let mut return_missing = Vec::new();
                let started = std::time::Instant::now();
                observe([point, search_point], TRANSITION, |[pixel, search_pixel]| {
                    if !marker_visible(search_pixel) {
                        search_missing.push((started.elapsed().as_millis(), search_pixel));
                    }
                    assert_eq!(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0, "Win+D must not use temporary topmost protection");
                    if !marker_visible(pixel) { return_missing.push(pixel); }
                });
                assert!(search_missing.is_empty(), "search pane disappeared on desktop return: {search_missing:x?}");
                assert!(return_missing.is_empty(), "pane disappeared on desktop return: {return_missing:?}");
                assert_eq!(IsIconic(app.hwnd().cast()), 0, "second Win+D must restore the application");
                let order = window_order().unwrap();
                eprintln!("returned fore={} ranks pane={:?} app={:?} host={:?} pending={} app_boundary={} timer={:?}",
                    super::super::desktop_diagnostics::facts(GetForegroundWindow()),
                    order.rank(hwnd), order.rank(app.hwnd().cast()),
                    order.rank(host), awaiting_desktop_return(hwnd),
                    application_boundary(GetForegroundWindow()), WATCH.with(|w| (w.borrow().timer, w.borrow().pending)));
                assert!(above(app.hwnd().cast(), hwnd), "restored application must cover the pane without a click");
                assert_eq!(GetWindow(hwnd, GW_OWNER), expected_owner);
                assert_eq!(GetWindow(search_hwnd, GW_OWNER), expected_owner);
                assert_eq!(GetWindow(search_editor, GW_OWNER), search_hwnd);
                assert_eq!(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
                if shell_owned { assert_backdrops(); }
            }
            // Exercise the separate EDIT surface in both desktop and revealed modes.
            SetWindowPos(app.hwnd().cast(), HWND_TOP, search_rect.right - 15, search_rect.top, 200, 160, SWP_NOACTIVATE);
            for reveal in [false, true] {
                focus(app.hwnd().cast());
                // Let Explorer consume the preceding foreground change before
                // moving focus back to a pane for the next scenario.
                settle();
                if reveal { super::super::raise_once(search_hwnd); }
                focus(search_hwnd);
                SetFocus(search_editor);
                assert_eq!(GetFocus(), search_editor);
                SetWindowTextW(search_editor, windows_sys::w!("search 输入"));
                assert_eq!(GetWindowTextLengthW(search_editor), 9);
                let mut editor_rect = RECT::default();
                GetWindowRect(search_editor, &raw mut editor_rect);
                assert!(editor_rect.left >= search_rect.left && editor_rect.right <= search_rect.right);
                let first = Instant::now();
                for minimized in [true, false] {
                    if !minimized { check_interval(first); }
                    let before = std::time::Instant::now();
                    toggle();
                    let mut missing = Vec::new();
                    let duration = if minimized { before_return } else { TRANSITION };
                    observe([search_point], duration, |[pixel]| {
                        if !marker_visible(pixel) {
                            if missing.is_empty() {
                                eprintln!("missing search reveal={reveal} minimized={minimized} elapsed={:?} pixel={pixel:#x} pane={} hit={} opacity={} app={} foreground={}",
                                    before.elapsed(), super::super::desktop_diagnostics::facts(search_hwnd),
                                    super::super::desktop_diagnostics::facts(WindowFromPoint(search_point)),
                                    SendMessageW(search_hwnd, super::TEST_SURFACE_OPACITY, 0, 0),
                                    super::super::desktop_diagnostics::facts(app.hwnd().cast()),
                                    super::super::desktop_diagnostics::facts(GetForegroundWindow()));
                            }
                            missing.push(pixel);
                        }
                        assert_ne!(IsWindowVisible(search_editor), 0, "search EDIT must remain visible");
                    });
                    assert!(missing.is_empty(), "focused search vanished during Win+D: {missing:x?}");
                    assert_eq!(IsIconic(app.hwnd()) != 0, minimized, "focused search must preserve Win+D restore");
                    if rapid && minimized && !shell_owned {
                        // Win10 may still be waiting for the editor to lose focus.
                        let owner = GetWindow(search_hwnd, GW_OWNER);
                        assert!(owner.is_null() || owner == GetPropW(search_hwnd, SHORTCUT_OWNER));
                    } else {
                        assert_eq!(GetWindow(search_hwnd, GW_OWNER), expected_owner);
                    }
                    assert_eq!(GetWindow(search_editor, GW_OWNER), search_hwnd);
                    if shell_owned { assert_backdrops(); }
                }
                assert!(above(app.hwnd().cast(), search_hwnd));
            }
            for peer in &extra_panes { super::super::prepare_close(peer.hwnd().cast()); }
            super::super::prepare_close(hwnd);
        }
    }

    #[test]
    fn crowded_desktop_recovers_and_lowers_without_crossing_apps() {
        let host = fixture();
        let app = fixture();
        // Create helpers hidden so Windows cannot insert visible ghost windows
        // into the gap while this thread is busy creating the remaining helpers.
        let helpers: Vec<_> = (0..520)
            .map(|_| fixture_builder().visible(false).create().unwrap())
            .collect();
        let (pane, _) = managed(host.hwnd().cast());
        let hwnd = pane.hwnd().cast();
        unsafe {
            ShowWindow(host.hwnd().cast(), SW_SHOWNOACTIVATE);
            ShowWindow(app.hwnd().cast(), SW_SHOWNOACTIVATE);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            position(app.hwnd().cast(), HWND_TOP);
            position(host.hwnd().cast(), app.hwnd().cast());
            let mut previous = host.hwnd().cast();
            for helper in &helpers {
                position(helper.hwnd().cast(), previous);
                previous = helper.hwnd().cast();
            }
            RemovePropW(hwnd, DESKTOP_LAYER);
            position(hwnd, previous);
            SetPropW(hwnd, DESKTOP_LAYER, 1usize as _);
            let foreground = GetForegroundWindow();
            repair_order(hwnd, host.hwnd().cast());
            assert!(above(hwnd, host.hwnd().cast()), "host beyond 512 hidden windows must still be found");
            assert!(above(app.hwnd().cast(), hwnd));

            // A real app deep in the same gap must still block upward repair.
            RemovePropW(hwnd, DESKTOP_LAYER);
            position(hwnd, previous);
            SetPropW(hwnd, DESKTOP_LAYER, 1usize as _);
            position(app.hwnd().cast(), host.hwnd().cast());
            repair_order(hwnd, host.hwnd().cast());
            assert_eq!(GetWindow(hwnd, GW_HWNDPREV), previous);

            // Follow the host downward through the same large hidden-window gap.
            RemovePropW(hwnd, DESKTOP_LAYER);
            position(hwnd, HWND_TOP);
            SetPropW(hwnd, DESKTOP_LAYER, 1usize as _);
            position(host.hwnd().cast(), previous);
            mark_desktop_return(hwnd);
            synchronize_with_foreground(host.hwnd().cast(), app.hwnd().cast());
            assert_eq!(GetWindow(host.hwnd().cast(), GW_HWNDPREV), hwnd);
            assert_eq!(GetForegroundWindow(), foreground);
            assert_eq!(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
        }
    }

    #[test]
    fn host_round_trip_crosses_offscreen_helper_without_covering_restored_apps() {
        let normal = fixture();
        let desktop = fixture();
        let view = fixture();
        let app = fixture();
        let helper = fixture();
        let (pane, _) = managed(normal.hwnd().cast());
        let hwnd = pane.hwnd().cast();
        unsafe {
            SetWindowLongPtrW(view.hwnd().cast(), GWL_STYLE, WS_CHILD as isize);
            for window in [normal.hwnd(), desktop.hwnd(), app.hwnd(), helper.hwnd(), pane.hwnd()] {
                ShowWindow(window.cast(), SW_SHOWNOACTIVATE);
            }
            // Match the nonempty NarratorHelperWindow rectangle in the Win10 log.
            assert_ne!(SetWindowPos(helper.hwnd().cast(), HWND_TOP, -48000, -48000, 24, 24,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER), 0);
            let foreground = GetForegroundWindow();
            for _ in 0..3 {
                ShowWindow(normal.hwnd().cast(), SW_HIDE);
                ShowWindow(app.hwnd().cast(), SW_HIDE);
                ShowWindow(desktop.hwnd().cast(), SW_SHOWNOACTIVATE);
                position(desktop.hwnd().cast(), HWND_TOP);
                position(helper.hwnd().cast(), desktop.hwnd().cast());
                RemovePropW(hwnd, DESKTOP_LAYER);
                position(hwnd, helper.hwnd().cast());
                SetPropW(hwnd, DESKTOP_LAYER, 1usize as _);
                SetParent(view.hwnd().cast(), desktop.hwnd().cast());
                synchronize(view.hwnd().cast());
                assert!(above(hwnd, desktop.hwnd().cast()), "offscreen helper must not block desktop recovery");

                ShowWindow(desktop.hwnd().cast(), SW_HIDE);
                ShowWindow(normal.hwnd().cast(), SW_SHOWNOACTIVATE);
                ShowWindow(app.hwnd().cast(), SW_SHOWNOACTIVATE);
                position(app.hwnd().cast(), hwnd);
                position(helper.hwnd().cast(), app.hwnd().cast());
                position(normal.hwnd().cast(), helper.hwnd().cast());
                SetParent(view.hwnd().cast(), normal.hwnd().cast());
                synchronize(view.hwnd().cast());
                assert!(above(app.hwnd().cast(), hwnd));
                assert!(above(hwnd, normal.hwnd().cast()));
                assert_eq!(GetForegroundWindow(), foreground);
                assert_eq!(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
            }
            // A partly offscreen ordinary window remains a real boundary.
            assert_ne!(SetWindowPos(helper.hwnd().cast(), HWND_TOP, -12, -12, 24, 24,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER), 0);
            assert!(application_boundary(helper.hwnd().cast()));
        }
    }

    #[test]
    fn foreground_desktop_crosses_covered_windows_but_not_apps_above_host() {
        let host = fixture();
        let covered = fixture();
        let app = fixture();
        let (pane, _) = managed(host.hwnd().cast());
        let hwnd = pane.hwnd().cast();
        unsafe {
            for window in [host.hwnd(), covered.hwnd(), app.hwnd(), pane.hwnd()] {
                ShowWindow(window.cast(), SW_SHOWNOACTIVATE);
            }
            position(app.hwnd().cast(), HWND_TOP);
            position(host.hwnd().cast(), app.hwnd().cast());
            position(covered.hwnd().cast(), host.hwnd().cast());
            position(hwnd, covered.hwnd().cast());
            assert!(application_boundary(covered.hwnd().cast()));
            let foreground = GetForegroundWindow();
            let order = window_order().unwrap();
            repair_in_order(hwnd, host.hwnd().cast(), &order, false);
            assert_eq!(GetWindow(hwnd, GW_HWNDPREV), covered.hwnd().cast());
            synchronize_with_foreground(host.hwnd().cast(), host.hwnd().cast());
            assert!(above(hwnd, host.hwnd().cast()));
            assert!(above(app.hwnd().cast(), hwnd));
            assert!(awaiting_desktop_return(hwnd));
            assert_eq!(GetForegroundWindow(), foreground);
        }
    }

    #[test]
    fn host_repair_does_not_cross_an_intervening_application() {
        let owner = fixture();
        let app = fixture();
        let (pane, _) = managed(owner.hwnd().cast());
        let hwnd = pane.hwnd().cast();
        unsafe {
            position(owner.hwnd().cast(), HWND_TOP);
            position(app.hwnd().cast(), owner.hwnd().cast());
            position(hwnd, app.hwnd().cast());
            assert!(above(owner.hwnd().cast(), app.hwnd().cast()));
            assert!(above(app.hwnd().cast(), hwnd));
            repair_order(hwnd, owner.hwnd().cast());
            assert!(above(app.hwnd().cast(), hwnd), "do not cross a visible app to chase the desktop");
        }
    }

    #[test]
    fn host_change_requests_a_frame_but_unchanged_owner_does_not() {
        let first = fixture();
        let second = fixture();
        let (pane, _) = managed(first.hwnd().cast());
        let hwnd = pane.hwnd().cast();
        unsafe {
            ValidateRect(hwnd, std::ptr::null());
            update_host(hwnd, std::ptr::null_mut(), first.hwnd().cast());
            assert_eq!(GetUpdateRect(hwnd, std::ptr::null_mut(), 0), 0);
            update_host(hwnd, std::ptr::null_mut(), second.hwnd().cast());
            assert_ne!(GetUpdateRect(hwnd, std::ptr::null_mut(), 0), 0);
            ValidateRect(hwnd, std::ptr::null());
            update_host(hwnd, std::ptr::null_mut(), second.hwnd().cast());
            assert_eq!(GetUpdateRect(hwnd, std::ptr::null_mut(), 0), 0);
        }
    }

    #[test]
    fn icon_host_takes_precedence_over_shell_owner() {
        let make = || Window::new("Desktop host fixture").size(80, 60).style(WS_POPUP)
            .on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0))
            .create().unwrap();
        let shell = make();
        let worker = make();
        let view = make();
        unsafe {
            let view_hwnd = view.hwnd().cast();
            SetWindowLongPtrW(view_hwnd, GWL_STYLE, WS_CHILD as isize);
            SetParent(view_hwnd, worker.hwnd().cast());
            assert_eq!(host(view_hwnd, shell.hwnd().cast()), worker.hwnd().cast());
            // Explorer can move the existing view without replacing its handle.
            SetParent(view_hwnd, shell.hwnd().cast());
            assert_eq!(host(view_hwnd, worker.hwnd().cast()), shell.hwnd().cast());
            assert_eq!(host(std::ptr::null_mut(), shell.hwnd().cast()), shell.hwnd().cast());
        }
    }

    #[test]
    fn reveal_does_not_reassign_unmanaged_window_owner() {
        let owner = Window::new("Owner fixture").size(80, 60).style(WS_POPUP).create().unwrap();
        let pane = Window::new("Pane fixture").size(80, 60).style(WS_POPUP).create().unwrap();
        unsafe { SetWindowLongPtrW(pane.hwnd().cast(), GWLP_HWNDPARENT, owner.hwnd() as isize); }
        refresh(pane.hwnd().cast());
        assert_eq!(unsafe { GetWindow(pane.hwnd().cast(), GW_OWNER) }, owner.hwnd().cast());
    }
}
