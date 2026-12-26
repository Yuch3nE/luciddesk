//! Minimal site for classic context menus. Extensions can ask for the window
//! that receives their menu messages without borrowing the pane's input queue.
use std::{
    ffi::c_void,
    os::windows::io::AsRawHandle,
    ptr,
    sync::{Arc, Mutex},
};
use windows::{
    Win32::{
        Foundation::{E_NOINTERFACE, E_NOTIMPL, E_POINTER, HWND},
        System::{
            Com::{IServiceProvider, IServiceProvider_Impl},
            Ole::{IObjectWithSite, IOleWindow, IOleWindow_Impl},
        },
        UI::Shell::{IContextMenu, SID_STopLevelBrowser},
    },
    core::{BOOL, GUID, IUnknown, Interface, Result, implement},
};
use windows_core::IUnknownImpl;
use windows_sys::Win32::System::Com::{COWAIT_DEFAULT, CoWaitForMultipleHandles};

/// One pending discovery for a cold menu. Clones share one bounded
/// wait and contain no Shell interfaces or user paths.
#[derive(Clone)]
pub(crate) struct PendingShareTargets(Arc<Mutex<Option<std::thread::JoinHandle<()>>>>);

impl PendingShareTargets {
    pub(crate) fn new(worker: std::thread::JoinHandle<()>) -> Self {
        Self(Arc::new(Mutex::new(Some(worker))))
    }

    pub(crate) fn disarm(&self) {
        self.0.lock().unwrap().take();
    }

    pub(crate) fn finish(&self) {
        const MAX_WAIT_MS: u32 = 550;
        // Take the handle before COM can reenter QueryService. The
        // optional wait must not change the result of a service request.
        let Some(worker) = self.0.lock().unwrap().take() else {
            return;
        };
        if worker.is_finished() {
            return;
        }
        let handle = worker.as_raw_handle();
        let mut index = 0;
        // SAFETY: worker owns this one handle throughout the call. The
        // default COM modal loop services incoming STA calls while waiting.
        unsafe {
            let _ = CoWaitForMultipleHandles(
                COWAIT_DEFAULT.cast_unsigned(),
                MAX_WAIT_MS,
                1,
                &raw const handle,
                &raw mut index,
            );
        }
    }
}

#[implement(IOleWindow, IServiceProvider, Agile = false)]
struct WindowSite(isize, Option<PendingShareTargets>);

impl IOleWindow_Impl for WindowSite_Impl {
    fn GetWindow(&self) -> Result<HWND> {
        Ok(HWND(self.0 as _))
    }

    fn ContextSensitiveHelp(&self, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

impl IServiceProvider_Impl for WindowSite_Impl {
    fn QueryService(
        &self,
        service: *const GUID,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        unsafe {
            if out.is_null() {
                return Err(E_POINTER.into());
            }
            *out = ptr::null_mut();
            if service.is_null() || iid.is_null() {
                return Err(E_POINTER.into());
            }
            // Windows checks the top-level browser when it merges
            // registry and packaged verbs. Let earlier handlers run
            // without waiting. Never claim to provide a browser.
            if *service == SID_STopLevelBrowser
                && let Some(catalog) = &self.1
            {
                catalog.finish();
            }
            if *service != IOleWindow::IID {
                return Err(E_NOINTERFACE.into());
            }
            let window = self.to_interface::<IOleWindow>();
            (window.vtable().base__.QueryInterface)(window.as_raw(), iid, out).ok()
        }
    }
}

pub(crate) struct SiteBinding(IObjectWithSite);

impl SiteBinding {
    pub(crate) fn for_popup(context: &IContextMenu, popup: HWND) -> Option<Self> {
        Self::for_item(context, popup, None)
    }

    pub(crate) fn for_item(
        context: &impl Interface,
        popup: HWND,
        catalog: Option<PendingShareTargets>,
    ) -> Option<Self> {
        let site: IOleWindow = WindowSite(popup.0 as isize, catalog.clone()).into();
        let binding = Self::attach(context, &site);
        if binding.is_none()
            && let Some(wait) = catalog
        {
            wait.finish();
        }
        binding
    }

    pub(crate) fn attach(context: &impl Interface, site: &impl Interface) -> Option<Self> {
        let target = context.cast::<IObjectWithSite>().ok()?;
        let unknown = site.cast::<IUnknown>().ok()?;
        unsafe { target.SetSite(&unknown) }.ok()?;
        Some(Self(target))
    }
}

impl Drop for SiteBinding {
    fn drop(&mut self) {
        // A handler can keep the menu alive past InvokeCommand. Disconnect its
        // reference to the temporary owner before destroying the window.
        let _ = unsafe { self.0.SetSite(None::<&IUnknown>) };
    }
}
