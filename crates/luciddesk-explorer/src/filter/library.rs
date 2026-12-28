//! Keep the DLL loaded until the Explorer STA has left every callback.
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use windows::{Win32::Foundation::HMODULE as Module, core::Owned};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HMODULE, HWND},
    System::{LibraryLoader::*, Threading::*},
    UI::WindowsAndMessaging::*,
};

static CALLBACKS: AtomicUsize = AtomicUsize::new(0);
pub(super) struct Callback;
impl Callback {
    pub fn enter() -> Self {
        CALLBACKS.fetch_add(1, Ordering::AcqRel);
        Self
    }
}
impl Drop for Callback {
    fn drop(&mut self) {
        CALLBACKS.fetch_sub(1, Ordering::AcqRel);
    }
}

fn module() -> windows::core::Result<Owned<Module>> {
    let mut module = null_mut();
    if unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
            (super::LucidDeskFilterHook as *const ()).cast(),
            &raw mut module,
        )
    } == 0
    {
        return Err(windows::core::Error::from_thread());
    }
    Ok(unsafe { Owned::new(Module(module)) })
}

struct Release {
    module: HMODULE,
    wait: Arc<OwnedHandle>,
    barrier: HWND,
}
unsafe extern "system" fn release(raw: *mut core::ffi::c_void) -> u32 {
    let Release {
        module,
        wait,
        barrier,
    } = *unsafe { Box::from_raw(raw.cast::<Release>()) };
    unsafe {
        WaitForSingleObject(wait.as_raw_handle(), INFINITE);
    }
    drop(wait);
    if !barrier.is_null() {
        // A zero callback count alone leaves an epilogue race. A sent message to
        // this system-owned STATIC window also waits for the STA to leave that stack.
        // Every DLL callback frame, including reentrant frames, contributes to the count.
        loop {
            while CALLBACKS.load(Ordering::Acquire) != 0 {
                unsafe {
                    Sleep(1);
                }
            }
            let mut result = 0;
            if unsafe {
                SendMessageTimeoutW(
                    barrier,
                    WM_NULL,
                    0,
                    0,
                    SMTO_BLOCK | SMTO_ABORTIFHUNG,
                    1000,
                    &raw mut result,
                )
            } != 0
                && CALLBACKS.load(Ordering::Acquire) == 0
            {
                break;
            }
            // An unresponsive Explorer retains this ordinary reference rather than
            // unloading code that may still be executing. No thread is terminated.
            unsafe {
                Sleep(10);
            }
        }
        let mut result = 0;
        unsafe {
            SendMessageTimeoutW(
                barrier,
                WM_CLOSE,
                0,
                0,
                SMTO_BLOCK | SMTO_ABORTIFHUNG,
                1000,
                &raw mut result,
            );
        }
    }
    // There must be no Rust thread trampoline or DLL return address after unload.
    unsafe {
        FreeLibraryAndExitThread(module, 0);
    }
}

fn reaper(state: Release) -> windows::core::Result<()> {
    let state = Box::into_raw(Box::new(state));
    let thread = unsafe { CreateThread(null_mut(), 0, Some(release), state.cast(), 0, null_mut()) };
    if thread.is_null() {
        let error = windows::core::Error::from_thread();
        drop(unsafe { Box::from_raw(state) });
        // The caller still owns live callbacks or a running thread. Keeping this
        // reference on this exceptional path is safer than unloading beneath it.
        return Err(error);
    }
    unsafe {
        CloseHandle(thread);
    }
    Ok(())
}

pub(super) struct StaLease(Arc<OwnedHandle>);
impl StaLease {
    pub fn new() -> windows::core::Result<Self> {
        let module = module()?;
        let event = unsafe { CreateEventW(null_mut(), 1, 0, null_mut()) };
        if event.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        let event = Arc::new(unsafe { OwnedHandle::from_raw_handle(event) });
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows_sys::w!("STATIC"),
                windows_sys::w!("LucidDesk DLL lifecycle"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        if window.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        if let Err(error) = reaper(Release {
            // Only FreeLibraryAndExitThread may release this reference once callbacks are live.
            module: Owned::into_raw(module).0,
            wait: Arc::clone(&event),
            barrier: window,
        }) {
            unsafe {
                DestroyWindow(window);
            }
            return Err(error);
        }
        Ok(Self(event))
    }
}
impl Drop for StaLease {
    fn drop(&mut self) {
        unsafe {
            SetEvent(self.0.as_raw_handle());
        }
    }
}
