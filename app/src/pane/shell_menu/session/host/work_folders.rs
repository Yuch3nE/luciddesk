//! `WorkFoldersShell` can leave one suspended thread per non-default menu query
//! even when sync is unused. Limit the workaround to the disposable host's
//! menu and prewarm STAs. Never change the system handler registration.
use std::{ffi::c_void, marker::PhantomData};
use windows::{
    Win32::{
        Foundation::CLASS_E_CLASSNOTAVAILABLE,
        System::Com::{
            CLSCTX_INPROC_SERVER, CoRegisterClassObject, CoRevokeClassObject, IClassFactory,
            IClassFactory_Impl, REGCLS_MULTIPLEUSE,
        },
    },
    core::{BOOL, GUID, IUnknown, Ref, Result, WIN32_ERROR, implement},
};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};

// The WorkFolders ContextMenuHandlers entry shared by * and Directory.
const HANDLER: GUID = GUID::from_u128(0xe61bf828_5e63_4287_bef1_60b1a4fde0e3);
const SETTINGS: &str = r"Software\Microsoft\Windows\CurrentVersion\WorkFolders";
const POLICY: &str = r"Software\Policies\Microsoft\Windows\WorkFolders";

fn unused() -> bool {
    [
        (CURRENT_USER, SETTINGS),
        (CURRENT_USER, POLICY),
        (LOCAL_MACHINE, POLICY),
    ]
    .into_iter()
    .all(|(root, path)| {
        root.open(path).is_err_and(|e| {
            e.code() == WIN32_ERROR(ERROR_FILE_NOT_FOUND).to_hresult()
                || e.code() == WIN32_ERROR(ERROR_PATH_NOT_FOUND).to_hresult()
        })
    })
}

pub(super) fn skip_if_unused() -> Option<Registration> {
    // Keep the original handler on any uncertainty, including access denied.
    if !unused() {
        return None;
    }
    Registration::install(&HANDLER).ok()
}

pub(super) struct Registration {
    cookie: u32,
    // Revoke on the registering apartment before its COM teardown.
    _sta: PhantomData<*mut ()>,
}

impl Registration {
    fn install(clsid: &GUID) -> Result<Self> {
        let factory: IClassFactory = Unavailable.into();
        // COM retains the factory until revocation. INPROC limits it to this host.
        let cookie = unsafe {
            CoRegisterClassObject(clsid, &factory, CLSCTX_INPROC_SERVER, REGCLS_MULTIPLEUSE)?
        };
        Ok(Self {
            cookie,
            _sta: PhantomData,
        })
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        let _ = unsafe { CoRevokeClassObject(self.cookie) };
    }
}

#[implement(IClassFactory, Agile = false)]
struct Unavailable;

impl IClassFactory_Impl for Unavailable_Impl {
    fn CreateInstance(
        &self,
        _: Ref<IUnknown>,
        _: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        if !out.is_null() {
            // COM supplies an interface out-parameter, which must be null on failure.
            unsafe { out.write(std::ptr::null_mut()) };
        }
        Err(CLASS_E_CLASSNOTAVAILABLE.into())
    }

    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}
