//! Complete Shell enumeration may load in-process handlers that retain bitmaps
//! and unattached HMENUs even after their final Release. Reuse a small number of
//! menus on the same host STA, then release the entire process with the worker.
mod pipe;
mod work_folders;

use super::{Contents, MenuKind, Outcome, Request, present};
use luciddesk_shell::{ClassicMenuAction, FolderMenuResult, ModernMenuSession, ShellIdentity};
use pipe::{Inbox, send};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    io::{self, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
        process::CommandExt,
    },
    process::{Child, Command, Stdio},
    time::Duration,
};
use windows::Win32::Foundation::{E_ABORT, HWND, POINT};
use windows_sys::Win32::{
    System::{
        Pipes::GetNamedPipeServerProcessId,
        Threading::{CREATE_NO_WINDOW, OpenProcess, PROCESS_SYNCHRONIZE},
    },
    UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible},
};

// The worker's five-second idle expiry handles occasional use. Also bound a
// continuous right-click session where the idle timeout may never fire.
const MAX_MENUS: u32 = 16;
const BUILD_LIMIT: Duration = Duration::from_secs(15);

#[derive(Serialize, Deserialize)]
enum Target {
    File(Vec<u16>),
    Namespace(String),
}

impl From<&ShellIdentity> for Target {
    fn from(value: &ShellIdentity) -> Self {
        match value {
            ShellIdentity::FileSystem { path, .. } => {
                Self::File(path.as_os_str().encode_wide().collect())
            }
            ShellIdentity::Namespace { parsing_name } => Self::Namespace(parsing_name.clone()),
        }
    }
}

impl From<Target> for ShellIdentity {
    fn from(value: Target) -> Self {
        match value {
            Target::File(wide) => Self::FileSystem {
                path: OsString::from_wide(&wide).into(),
                volume_id: None,
                file_id: None,
            },
            Target::Namespace(parsing_name) => Self::Namespace { parsing_name },
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Open {
    owner: isize,
    x: i32,
    y: i32,
    selected: Vec<Target>,
    // Own the localized strings while MenuKind borrows them on the host STA.
    menu: serde_json::Value,
}

#[derive(Serialize, Deserialize)]
enum ToHost {
    Warm,
    Open(Open),
    Select(super::Choice),
    Stop,
}

#[derive(Serialize, Deserialize)]
enum ToPane {
    Connected,
    Tracking,
    View(Contents),
    Finished(Completion),
}

#[derive(Serialize, Deserialize)]
struct Completion {
    result: Result<Outcome, String>,
    dialog_open: bool,
}

#[derive(Default)]
pub(super) struct Cache(Option<Client>);

impl Cache {
    pub(super) fn prewarm(&mut self) {
        let Ok(mut client) = Client::start() else {
            return;
        };
        if client.send(&ToHost::Warm).is_ok() {
            self.0 = Some(client);
        }
    }

    pub(super) fn retire(&mut self) {
        if let Some(mut client) = self.0.take() {
            // No outstanding selection or invocation. The host drops its STA
            // before exit. Never put the pane on the critical path of DLL unload.
            let _ = client.send(&ToHost::Stop);
        }
    }

    pub(super) fn execute(&mut self, request: &Request) -> Result<Outcome, String> {
        if let Some(client) = &mut self.0
            && !matches!(client.child.try_wait(), Ok(None))
        {
            self.0 = None;
        }
        let mut client = match self.0.take() {
            Some(client) => client,
            None => Client::start()?,
        };
        // No retry on a broken connection. The extension may already have
        // executed a non-idempotent command before its response was lost.
        let completion = match client.execute(request) {
            Ok(completion) => completion,
            Err(error) => {
                let _ = client.child.kill();
                return Err(error);
            }
        };
        // A reported Shell error is still a clean exchange. Give COM time to
        // unwind. A modeless dialog also needs its own STA until it closes.
        client.served += 1;
        let retire =
            client.served >= MAX_MENUS || completion.dialog_open || completion.result.is_err();
        self.0 = Some(client);
        if retire {
            self.retire();
        }
        completion.result
    }
}

impl Drop for Cache {
    fn drop(&mut self) {
        self.retire();
    }
}

struct Client {
    child: Child,
    replies: Inbox<ToPane>,
    served: u32,
}

impl Client {
    fn start() -> Result<Self, String> {
        let mut command = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
        #[cfg(not(test))]
        command
            .arg("--shell-menu-host")
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // Run this build's actual child code under libtest. Its test progress
        // goes to stdout, so keep the binary frames on the other pipe.
        #[cfg(test)]
        command
            .args([
                "--exact",
                "pane::shell_menu::session::host::tests::menu_host_process",
                "--ignored",
            ])
            .env("LUCIDDESK_TEST_MENU_PIPE", "1")
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        let mut child = command
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Start Shell menu host: {e}"))?;
        #[cfg(not(test))]
        let output = child.stdout.take().unwrap();
        #[cfg(test)]
        let output = child.stderr.take().unwrap();
        let replies = Inbox::new(output)?;
        let mut client = Self {
            child,
            replies,
            served: 0,
        };
        match client.receive(Some(BUILD_LIMIT)) {
            Ok(ToPane::Connected) => Ok(client),
            other => {
                let _ = client.child.kill();
                Err(other
                    .err()
                    .unwrap_or_else(|| "Invalid Shell menu host handshake".into()))
            }
        }
    }

    fn receive(&self, limit: Option<Duration>) -> Result<ToPane, String> {
        self.replies.receive(self.child.as_raw_handle(), limit)
    }

    fn send(&mut self, message: &ToHost) -> Result<(), String> {
        send(self.child.stdin.as_mut().unwrap(), message)
    }

    fn execute(&mut self, request: &Request) -> Result<Completion, String> {
        self.send(&ToHost::Open(Open {
            owner: request.owner,
            x: request.point.x,
            y: request.point.y,
            selected: request.selected.iter().map(Target::from).collect(),
            menu: serde_json::to_value(request.kind).map_err(|e| e.to_string())?,
        }))?;
        match self.receive(Some(BUILD_LIMIT))? {
            ToPane::View(contents) if matches!(request.kind, MenuKind::Compact(_)) => {
                self.send(&ToHost::Select(request.choose(contents)?))?;
            }
            ToPane::Tracking if !matches!(request.kind, MenuKind::Compact(_)) => {}
            ToPane::Finished(completion) => return Ok(completion),
            _ => return Err("Unexpected Shell menu host response".into()),
        }
        // Never apply a build timeout to the user or a command dialog.
        match self.receive(None)? {
            ToPane::Finished(completion) => Ok(completion),
            _ => Err("Expected a Shell menu result".into()),
        }
    }
}

fn owner_matches(owner: HWND, pid: u32) -> bool {
    let mut actual = 0;
    unsafe { GetWindowThreadProcessId(owner.0, &raw mut actual) };
    actual != 0 && actual == pid
}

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

impl Open {
    fn execute(
        self,
        pid: u32,
        session: &mut ModernMenuSession,
        input: &Inbox<ToHost>,
        parent: RawHandle,
        output: &mut impl Write,
    ) -> Result<Outcome, String> {
        let owner = HWND(self.owner as _);
        let point = POINT {
            x: self.x,
            y: self.y,
        };
        if !owner_matches(owner, pid) {
            return Err("Shell menu owner is no longer available".into());
        }
        let selected: Vec<_> = self.selected.into_iter().map(ShellIdentity::from).collect();
        let kind = MenuKind::deserialize(&self.menu).map_err(|e| e.to_string())?;
        let _filter = work_folders::skip_if_unused();
        let ready = || {
            if !owner_matches(owner, pid) {
                return Err(E_ABORT.into());
            }
            send(output, &ToPane::Tracking).map_err(|_| windows::core::Error::from_hresult(E_ABORT))
        };
        match kind {
            MenuKind::Compact(options) => {
                let menu = session
                    .build(&selected, options)
                    .map_err(|e| e.to_string())?;
                present(menu, owner, |contents| {
                    send(output, &ToPane::View(contents))?;
                    match input.receive(parent, None)? {
                        ToHost::Select(choice) if owner_matches(owner, pid) => Ok(choice),
                        ToHost::Select(_) => Ok(super::Choice::default()),
                        _ => Err("Expected a Shell menu selection".into()),
                    }
                })
            }
            MenuKind::Classic(label) => {
                let action =
                    luciddesk_shell::show_local_classic_menu(owner, &selected, point, label, ready)
                        .map_err(|e| e.to_string())?;
                Ok(match action {
                    ClassicMenuAction::Clipboard(command) => Outcome::Clipboard(command),
                    ClassicMenuAction::Rename => Outcome::Done(super::ModernMenuAction::Rename),
                    ClassicMenuAction::Done => Outcome::Done(super::ModernMenuAction::None),
                })
            }
            MenuKind::Folder => {
                let [ShellIdentity::FileSystem { path, .. }] = selected.as_slice() else {
                    return Err("Expected one directory for the folder menu".into());
                };
                let result = luciddesk_shell::show_folder_menu_on_sta(owner, path, point, ready)
                    .map_err(|e| e.to_string())?;
                Ok(match result {
                    FolderMenuResult::Cancelled => Outcome::Done(super::ModernMenuAction::None),
                    FolderMenuResult::Invoked { created: None } => {
                        Outcome::Done(super::ModernMenuAction::Invoked)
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
    let _sta = luciddesk_shell::ShellApartment::initialize_sta().map_err(|e| e.to_string())?;
    let input = Inbox::new(input)?;
    #[cfg(not(test))]
    let mut output = io::stdout().lock();
    #[cfg(test)]
    let mut output = io::stderr().lock();
    let mut session = None;
    send(&mut output, &ToPane::Connected)?;
    loop {
        match input.receive(parent.as_raw_handle(), None)? {
            ToHost::Warm => {
                // A click can arrive while third-party handlers are still starting.
                // Keep the host's request STA free to service it immediately.
                let _ = std::thread::Builder::new()
                    .name("menu-verb-prewarm".into())
                    .spawn(|| {
                        let Ok(_sta) = luciddesk_shell::ShellApartment::initialize_sta() else {
                            return;
                        };
                        let _filter = work_folders::skip_if_unused();
                        let _ = luciddesk_shell::ModernContextMenu::prewarm_host();
                    });
            }
            ToHost::Open(open) => {
                let result = open.execute(
                    pid,
                    session.get_or_insert_with(ModernMenuSession::default),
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
            ToHost::Select(_) => return Err("Unexpected Shell menu selection".into()),
        }
    }
    drop(session);
    while has_visible_window() {
        if super::wait(
            &[parent.as_raw_handle()],
            true,
            Some(Duration::from_millis(250)),
        )? == 0
        {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "internal pipe endpoint launched by menu integration tests"]
    fn menu_host_process() {
        if std::env::var_os("LUCIDDESK_TEST_MENU_PIPE").is_some() {
            run_menu_host().unwrap();
        }
    }

    #[test]
    fn inherited_pipes_accept_only_the_parent_window_and_exit_on_stop() {
        let _sta = crate::pane::test_support::apartment();
        let mut client = Client::start().unwrap();
        let pid = client.child.id();
        assert_ne!(pid, std::process::id());
        client
            .send(&ToHost::Open(Open {
                owner: 0,
                x: 0,
                y: 0,
                selected: Vec::new(),
                menu: serde_json::to_value(MenuKind::Folder).unwrap(),
            }))
            .unwrap();
        assert!(matches!(
            client.receive(Some(BUILD_LIMIT)).unwrap(),
            ToPane::Finished(Completion {
                result: Err(_),
                dialog_open: false
            })
        ));
        client.send(&ToHost::Stop).unwrap();
        assert_eq!(
            super::super::wait(
                &[client.child.as_raw_handle()],
                true,
                Some(Duration::from_secs(5))
            )
            .unwrap(),
            0
        );
        assert!(client.child.wait().unwrap().success());
    }

    #[test]
    fn a_dead_host_wakes_the_sta_even_without_a_reply() {
        let _sta = crate::pane::test_support::apartment();
        let mut client = Client::start().unwrap();
        client.child.kill().unwrap();
        let error = client.receive(Some(Duration::from_secs(5))).err().unwrap();
        assert!(!error.contains("timed out"), "{error}");
        assert!(!client.child.wait().unwrap().success());
    }

    #[test]
    fn targets_keep_windows_paths_and_namespace_names_distinct() {
        let wide = [0x43, 0x3a, 0x5c, 0xd800, 0x6c49];
        let file = ShellIdentity::FileSystem {
            path: OsString::from_wide(&wide).into(),
            volume_id: None,
            file_id: None,
        };
        let ns = ShellIdentity::Namespace {
            parsing_name: "shell:Desktop".into(),
        };
        for item in [file, ns] {
            let bytes = serde_json::to_vec(&Target::from(&item)).unwrap();
            let decoded: Target = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(ShellIdentity::from(decoded), item);
        }
    }
}
