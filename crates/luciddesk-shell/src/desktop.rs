//! Resolve the desktop Shell view for native layout and menu operations.
use crate::error::com_context;
use windows::{
    Win32::{
        System::{Com::IServiceProvider, Variant::VARIANT},
        UI::Shell::{
            CSIDL_DESKTOP, IShellBrowser, IShellView, IShellWindows, SID_STopLevelBrowser,
            SWC_DESKTOP, SWFO_NEEDDISPATCH,
        },
    },
    core::{Interface, Result},
};

/// Resolve the current desktop view on the caller's COM apartment. The caller
/// owns the ShellWindows connection, including any reconnect/cache policy.
pub(crate) fn shell_view(shell: &IShellWindows) -> Result<IShellView> {
    unsafe {
        let mut desktop_hwnd = 0;
        let dispatch = shell
            .FindWindowSW(
                &VARIANT::from(CSIDL_DESKTOP.cast_signed()),
                &VARIANT::default(),
                SWC_DESKTOP,
                &raw mut desktop_hwnd,
                SWFO_NEEDDISPATCH,
            )
            .map_err(|e| com_context(e, "IShellWindows::FindWindowSW"))?;
        let provider: IServiceProvider = dispatch
            .cast()
            .map_err(|e| com_context(e, "QueryInterface(IServiceProvider)"))?;
        let browser: IShellBrowser = provider
            .QueryService(&SID_STopLevelBrowser)
            .map_err(|e| com_context(e, "IServiceProvider::QueryService(IShellBrowser)"))?;
        browser
            .QueryActiveShellView()
            .map_err(|e| com_context(e, "IShellBrowser::QueryActiveShellView"))
    }
}
