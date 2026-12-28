//! Shell apartment and message loop in the isolated menu process.
use super::super::{Choice, ItemMenuAction, present, wait};
use super::{
    BUILD_LIMIT, Inbox, MenuKind, Outcome, owner_matches,
    protocol::{Completion, Incoming as ToHost, Open, ToPane},
    send, work_folders,
};
use luciddesk_shell::{FolderMenuResult, MenuHost, ShellIdentity};
use serde::Deserialize;
use std::{
    io::{self, Write},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    },
    time::Duration,
};
use windows::Win32::Foundation::{E_ABORT, HWND, POINT};
use windows_sys::Win32::{
    System::{
        Pipes::GetNamedPipeServerProcessId,
        Threading::{OpenProcess, PROCESS_SYNCHRONIZE},
    },
    UI::WindowsAndMessaging::{EnumWindows, IsWindowVisible},
};

// Some handlers return from InvokeCommand before their modeless UI closes.
// Keep pumping that UI, but do not let hidden Shell helper windows hold a
// retired host open or delay the next right click in the pane.
fn has_visible_window() -> bool {
    unsafe extern "system" fn check(
        hwnd: windows_sys::Win32::Foundation::HWND,
        found: isize,
    ) -> i32 {
        if owner_matches(HWND(hwnd), std::process::id()) && unsafe { IsWindowVisible(hwnd) } != 0 {
            unsafe { *(found as *mut bool) = true };
            return 0;
        }
        1
    }
    let mut found = false;
    unsafe { EnumWindows(Some(check), (&raw mut found) as isize) };
    found
}

impl Open<serde_json::Value> {
    fn execute(
        self,
        pid: u32,
        session: &mut MenuHost,
        input: &Inbox<ToHost>,
        parent: RawHandle,
        output: &mut impl Write,
    ) -> Result<Outcome, String> {
        let owner = HWND(self.owner as _);
        if !owner_matches(owner, pid) {
            return Err("Shell menu owner is no longer available".into());
        }
        let selected: Vec<_> = self.selected.into_iter().map(ShellIdentity::from).collect();
        let kind = MenuKind::deserialize(&self.menu).map_err(|e| e.to_string())?;
        luciddesk_shell::refresh_process_dark_mode();
        let _filter = work_folders::skip_if_unused();
        let ready = |popup: HWND| {
            let abort = || windows::core::Error::from_hresult(E_ABORT);
            send(
                output,
                &ToPane::Prepared {
                    popup: popup.0 as isize,
                },
            )
            .map_err(|_| abort())?;
            match input
                .receive(parent, Some(BUILD_LIMIT))
                .map_err(|_| abort())?
            {
                ToHost::Track(Some((x, y))) if owner_matches(owner, pid) => {
                    Ok(Some(POINT { x, y }))
                }
                ToHost::Track(_) => Ok(None),
                _ => Err(abort()),
            }
        };
        match kind {
            MenuKind::Compact(options) => {
                let menu = session
                    .build_compact(&selected, options)
                    .map_err(|e| e.to_string())?;
                present(menu, owner, |contents| {
                    send(output, &ToPane::View(contents))?;
                    match input.receive(parent, None)? {
                        ToHost::Select(choice) if owner_matches(owner, pid) => Ok(choice),
                        ToHost::Select(_) => Ok(Choice::default()),
                        _ => Err("Expected a Shell menu selection".into()),
                    }
                })
            }
            MenuKind::Classic(options) => session
                .show_classic(owner, &selected, options, ready)
                .map(Outcome::Done)
                .map_err(|e| e.to_string()),
            MenuKind::Folder { extended, theme } => {
                let [ShellIdentity::FileSystem { path, .. }] = selected.as_slice() else {
                    return Err("Expected one directory for the folder menu".into());
                };
                let result = luciddesk_shell::show_folder_menu(owner, path, extended, theme, ready)
                    .map_err(|e| e.to_string())?;
                Ok(match result {
                    FolderMenuResult::Cancelled => Outcome::Done(ItemMenuAction::None),
                    FolderMenuResult::Invoked { created: None } => {
                        Outcome::Done(ItemMenuAction::Invoked)
                    }
                    FolderMenuResult::Invoked {
                        created: Some(path),
                    } => Outcome::Created(path.as_os_str().encode_wide().collect()),
                })
            }
        }
    }
}

pub(crate) fn run_menu_host() -> Result<(), String> {
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    let input = io::stdin();
    let mut pid = 0;
    if unsafe { GetNamedPipeServerProcessId(input.as_raw_handle(), &raw mut pid) } == 0 || pid == 0
    {
        return Err("Missing Shell menu parent pipe".into());
    }
    let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if raw.is_null() {
        return Err(io::Error::last_os_error().to_string());
    }
    let parent = unsafe { OwnedHandle::from_raw_handle(raw) };
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _ = luciddesk_shell::allow_process_dark_mode();
    let _sta = luciddesk_shell::ShellApartment::initialize_sta().map_err(|e| e.to_string())?;
    let input = Inbox::new(input)?;
    let mut output = io::stdout().lock();
    let mut session = MenuHost::new(!luciddesk_window::composition::windows_before_11());
    send(&mut output, &ToPane::Connected)?;
    loop {
        match input.receive(parent.as_raw_handle(), None)? {
            ToHost::Warm => {
                // Same STA as Open, with no concurrent extension scan.
                session.warm_compact();
                send(&mut output, &ToPane::Warmed)?;
            }
            ToHost::WarmCatalog => {
                session.warm_catalog();
                send(&mut output, &ToPane::Warmed)?;
            }
            ToHost::WarmClassic => {
                // A slow or broken extension is bounded by WARM_LIMIT in the
                // parent. All per-item COM state is dropped before replying.
                let _filter = work_folders::skip_if_unused();
                session.warm_classic().map_err(|e| e.to_string())?;
                send(&mut output, &ToPane::Warmed)?;
            }
            ToHost::Open(open) => {
                let result = open.execute(
                    pid,
                    &mut session,
                    &input,
                    parent.as_raw_handle(),
                    &mut output,
                );
                let completion = Completion {
                    result,
                    dialog_open: has_visible_window(),
                };
                send(&mut output, &ToPane::Finished(completion))?;
            }
            ToHost::Stop => break,
            ToHost::Select(_) | ToHost::Track(_) => {
                return Err("Unexpected Shell menu response".into());
            }
        }
    }
    drop(session);
    while has_visible_window() {
        if wait(&[parent.as_raw_handle()], Some(Duration::from_millis(250)))? == 0 {
            break;
        }
    }
    Ok(())
}
