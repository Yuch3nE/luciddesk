use luciddesk_shell::ShellAttributes;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_registry::{CURRENT_USER, Key};
use windows_sys::Win32::{
    Foundation::HANDLE,
    System::{
        Registry::{REG_NOTIFY_CHANGE_LAST_SET, RegNotifyChangeKeyValue},
        Threading::CreateEventW,
    },
};

const EXPLORER_ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Visibility {
    pub(super) hidden: bool,
    pub(super) protected: bool,
    pub(super) hide_extensions: bool,
}

impl Visibility {
    fn read(key: &Key) -> Self {
        Self {
            hidden: key.get_u32("Hidden").ok() == Some(1),
            protected: key.get_u32("ShowSuperHidden").ok() == Some(1),
            // The Shell formats names. Track this value to invalidate open panels.
            hide_extensions: key.get_u32("HideFileExt").ok() == Some(1),
        }
    }

    pub(super) fn current() -> Self {
        CURRENT_USER
            .open(EXPLORER_ADVANCED)
            .as_ref()
            .map_or_else(|_| Self::default(), Self::read)
    }

    pub(super) fn includes(self, attributes: ShellAttributes) -> bool {
        if !attributes.hidden {
            return true;
        }
        if attributes.system {
            self.protected
        } else {
            self.hidden
        }
    }
}

/// One registry event joins the folder worker's existing wait set.
pub(super) struct Watch {
    key: Key,
    event: OwnedHandle,
}

impl Watch {
    pub(super) fn new() -> Option<Self> {
        let key = CURRENT_USER.open(EXPLORER_ADVANCED).ok()?;
        let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        if event.is_null() {
            return None;
        }
        let watch = Self {
            key,
            event: unsafe { OwnedHandle::from_raw_handle(event) },
        };
        watch.arm().then_some(watch)
    }

    pub(super) fn event(&self) -> HANDLE {
        self.event.as_raw_handle()
    }

    pub(super) fn read(&self) -> Visibility {
        Visibility::read(&self.key)
    }

    pub(super) fn arm(&self) -> bool {
        unsafe {
            RegNotifyChangeKeyValue(
                self.key.as_raw(),
                0,
                REG_NOTIFY_CHANGE_LAST_SET,
                self.event(),
                1,
            ) == 0
        }
    }
}
