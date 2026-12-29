//! Coalesce file flyout cleanup on the UI thread that owns the shared GPU device.
use std::{
    cell::Cell,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{
        Memory::{HeapOptimizeResources, HeapSetInformation},
        SystemServices::{
            HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION,
        },
    },
    UI::{
        Input::KeyboardAndMouse::GetCapture,
        WindowsAndMessaging::{KillTimer, SetTimer},
    },
};

// Let the Shell worker retire first. A new menu or a burst of paints postpones the work.
const QUIET: Duration = Duration::from_secs(8);
// Small evictions should not pay for a process-wide heap and GPU trim.
pub(super) const TRIM_BYTES: usize = 2 * 1024 * 1024;

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static REQUESTED: Cell<bool> = const { Cell::new(false) };
    static TIMER: Cell<Option<(usize, Instant)>> = const { Cell::new(None) };
}

/// Both Shell waits and flyouts pump messages, including during nested menus.
pub(super) struct MenuScope {
    nested: bool,
}

impl MenuScope {
    pub(super) fn enter(file_flyout: bool) -> Self {
        let nested = ACTIVE.replace(true);
        if !nested {
            stop_timer();
        }
        if file_flyout {
            REQUESTED.set(true);
        }
        Self { nested }
    }
}

impl Drop for MenuScope {
    fn drop(&mut self) {
        ACTIVE.set(self.nested);
        if !self.nested && REQUESTED.get() {
            arm(QUIET);
        }
    }
}

pub(super) fn note_activity() {
    if let Some((timer, _)) = TIMER.get() {
        TIMER.set(Some((timer, Instant::now() + QUIET)));
    }
}

/// Schedule a debounced DXGI + process-heap trim after transient resource bursts
/// (closing Settings, retiring hidden surfaces, finishing wallpaper decode).
pub(super) fn request_trim() {
    REQUESTED.set(true);
    if !ACTIVE.get() && TIMER.get().is_none() {
        arm(QUIET);
    }
}

fn arm(delay: Duration) {
    let timer = unsafe { SetTimer(null_mut(), 0, delay.as_millis() as u32, Some(tick)) };
    if timer != 0 {
        TIMER.set(Some((timer, Instant::now() + delay)));
    } else {
        REQUESTED.set(false);
    }
}

fn stop_timer() {
    if let Some((timer, _)) = TIMER.take() {
        unsafe { KillTimer(null_mut(), timer) };
    }
}

pub(super) fn cancel() {
    stop_timer();
    REQUESTED.set(false);
}

unsafe extern "system" fn tick(_: HWND, _: u32, timer: usize, _: u32) {
    let Some((current, deadline)) = TIMER.get() else {
        return;
    };
    if current != timer {
        return;
    }
    stop_timer();
    if !unsafe { GetCapture() }.is_null() {
        arm(QUIET);
    } else if let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        arm(remaining);
    } else {
        REQUESTED.set(false);
        trim();
    }
}

fn trim() {
    luciddesk_window::composition::trim_cached_gpu_device();
    let info = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
        Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION,
        Flags: 0,
    };
    // A null handle asks Windows to release unused blocks across the process heaps.
    unsafe {
        HeapSetInformation(
            null_mut(),
            HeapOptimizeResources,
            (&raw const info).cast(),
            size_of_val(&info),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_file_flyouts_request_a_trim_after_the_outermost_menu() {
        drop(MenuScope::enter(false));
        assert!(TIMER.get().is_none());
        {
            let _shell = MenuScope::enter(false);
            let _root = MenuScope::enter(true);
            drop(MenuScope::enter(true));
            assert!(TIMER.get().is_none());
        }
        let (first, _) = TIMER.get().unwrap();
        {
            let _classic = MenuScope::enter(false);
            assert!(TIMER.get().is_none());
            unsafe { tick(null_mut(), 0, first, 0) };
            assert!(REQUESTED.get());
        }
        assert!(TIMER.get().is_some());
        cancel();
        assert!(!REQUESTED.get());
        assert!(TIMER.get().is_none());
    }

    #[test]
    fn a_new_frame_defers_cleanup_and_only_one_timer_can_consume_it() {
        drop(MenuScope::enter(true));
        let (id, _) = TIMER.get().unwrap();
        TIMER.set(Some((id, Instant::now())));
        note_activity();
        unsafe { tick(null_mut(), 0, id, 0) };
        let (next, deadline) = TIMER.get().unwrap();
        assert!(deadline > Instant::now());
        unsafe { tick(null_mut(), 0, next.wrapping_add(1), 0) };
        assert_eq!(TIMER.get(), Some((next, deadline)));
        TIMER.set(Some((next, Instant::now() - Duration::from_secs(1))));
        unsafe { tick(null_mut(), 0, next, 0) };
        assert!(!REQUESTED.get());
        assert!(TIMER.get().is_none());
        note_activity();
        assert!(TIMER.get().is_none());
    }
}
