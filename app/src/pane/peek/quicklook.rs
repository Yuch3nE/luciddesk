use super::{Settings, app_discovery};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY},
    System::Pipes::GetNamedPipeServerProcessId,
};

const EXECUTABLE: &str = "QuickLook.exe";
const WRITE_TIMEOUT: Duration = Duration::from_secs(1);

pub(super) enum Launch {
    Executable(PathBuf),
    Store(String),
}

fn windows_apps(path: &Path) -> bool {
    path.components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case("WindowsApps"))
}

fn usable_desktop(path: &Path) -> bool {
    !windows_apps(path) && app_discovery::executable(path, &[EXECUTABLE])
}

fn registered_store_app() -> Option<String> {
    use std::ptr::null_mut;
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{
            IShellFolder, IShellItem, SHCONTF_NONFOLDERS, SHCreateItemWithParent,
            SHGetDesktopFolder, SHParseDisplayName, SIGDN_PARENTRELATIVEPARSING,
        },
    };
    use windows::core::w;

    let _apartment = luciddesk_shell::ShellApartment::initialize_sta().ok()?;
    unsafe {
        let desktop = SHGetDesktopFolder().ok()?;
        let mut apps_id = null_mut();
        SHParseDisplayName(w!("shell:AppsFolder"), None, &mut apps_id, 0, None)
            .ok()
            .ok()?;
        let result = desktop.BindToObject::<_, IShellFolder>(apps_id, None);
        CoTaskMemFree(Some(apps_id.cast()));
        let folder = result.ok()?;
        let entries = folder
            .EnumObjects(Default::default(), SHCONTF_NONFOLDERS as u32)
            .ok()?;
        loop {
            let mut child = null_mut();
            if entries.Next(1, &mut child, None).0 != 0 || child.is_null() {
                return None;
            }
            let item = SHCreateItemWithParent::<_, IShellItem>(None, &folder, child);
            CoTaskMemFree(Some(child.cast()));
            let Ok(item) = item else {
                continue;
            };
            let Ok(name) = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) else {
                continue;
            };
            let id = name.to_string();
            CoTaskMemFree(Some(name.0.cast()));
            if let Ok(id) = id
                && let Some((family, entry)) = id.split_once('!')
                && family
                    .split_once('_')
                    .is_some_and(|(name, _)| name.eq_ignore_ascii_case("21090PaddyXu.QuickLook"))
                && !entry.is_empty()
            {
                return Some(id);
            }
        }
    }
}

pub(super) fn discover(value: &Settings) -> Option<Launch> {
    if !value.active_path().is_empty() {
        let path = PathBuf::from(value.active_path());
        if usable_desktop(&path) {
            return Some(Launch::Executable(path));
        }
        if !windows_apps(&path) {
            return None;
        }
    } else {
        for (var, directory) in [
            ("LOCALAPPDATA", r"Programs\QuickLook"),
            ("LOCALAPPDATA", "QuickLook"),
            ("ProgramFiles", "QuickLook"),
            ("ProgramFiles(x86)", "QuickLook"),
        ] {
            if let Some(root) = std::env::var_os(var)
                && let Some(path) = app_discovery::in_directories(
                    [PathBuf::from(root).join(directory)],
                    &[EXECUTABLE],
                )
            {
                return Some(Launch::Executable(path));
            }
        }
    }
    if let Some(id) = registered_store_app() {
        return Some(Launch::Store(id));
    }
    if let Some(root) = std::env::var_os("LOCALAPPDATA") {
        let alias = PathBuf::from(root)
            .join("Microsoft")
            .join("WindowsApps")
            .join(EXECUTABLE);
        if app_discovery::executable(&alias, &[EXECUTABLE]) {
            return Some(Launch::Executable(alias));
        }
    }
    if !value.active_path().is_empty() {
        return None;
    }
    app_discovery::registered(&[EXECUTABLE], &[EXECUTABLE], |name| name == "quicklook")
        .filter(|path| usable_desktop(path))
        .or_else(|| app_discovery::running_executable(&[EXECUTABLE], usable_desktop))
        .map(Launch::Executable)
}

impl Launch {
    fn start(self) -> Result<(), String> {
        match self {
            Self::Executable(path) => std::process::Command::new(path)
                .arg("/autorun")
                .spawn()
                .map(|_| ())
                .map_err(|error| error.to_string()),
            Self::Store(id) => {
                let _apartment =
                    luciddesk_shell::ShellApartment::initialize_sta().map_err(|e| e.to_string())?;
                let identity = luciddesk_core::ShellIdentity::Namespace {
                    parsing_name: format!(r"shell:AppsFolder\{id}").into(),
                };
                luciddesk_shell::open_shell_identity(0, &identity)
                    .map_err(|error| error.to_string())
            }
        }
    }
}

fn pipe_name() -> Result<&'static str, String> {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{Authorization::ConvertSidToStringSidW, *},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    static PIPE: OnceLock<String> = OnceLock::new();
    if let Some(pipe) = PIPE.get() {
        return Ok(pipe);
    }
    let name = unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        let token = OwnedHandle::from_raw_handle(token.cast());
        let handle = token.as_raw_handle().cast();
        let mut length = 0;
        GetTokenInformation(handle, TokenUser, std::ptr::null_mut(), 0, &mut length);
        let mut buffer = vec![0usize; (length as usize).div_ceil(size_of::<usize>())];
        if GetTokenInformation(
            handle,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            length,
            &mut length,
        ) == 0
        {
            return Err(io::Error::last_os_error().to_string());
        }
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut sid = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut sid) == 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        let name = windows::core::PCWSTR(sid).to_string();
        LocalFree(sid.cast());
        name.map_err(|error| error.to_string())?
    };
    Ok(PIPE.get_or_init(|| format!(r"\\.\pipe\QuickLook.App.Pipe.{name}")))
}

fn open_pipe(name: &str) -> io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    // QuickLook only needs to read this request. Prevent impersonation by the
    // server when it belongs to a different session or is unrelated.
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_OVERLAPPED, SECURITY_ANONYMOUS, SECURITY_SQOS_PRESENT,
    };
    let pipe = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_OVERLAPPED)
        .security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS)
        .open(name)?;
    let mut pid = 0;
    if unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle().cast(), &mut pid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if !app_discovery::same_session(pid) {
        return Err(io::Error::other(
            "QuickLook is listening in a different Windows session",
        ));
    }
    Ok(pipe)
}

pub(super) fn listening() -> bool {
    pipe_name().is_ok_and(pipe_present)
}

fn pipe_present(name: &str) -> bool {
    use windows_sys::Win32::System::Pipes::WaitNamedPipeW;

    const ERROR_SEM_TIMEOUT: i32 = 121;
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    // An existing busy pipe times out. This check never connects to the server.
    // The actual send still verifies that the server is in our session.
    (unsafe { WaitNamedPipeW(name.as_ptr(), 1) != 0 })
        || io::Error::last_os_error().raw_os_error() == Some(ERROR_SEM_TIMEOUT)
}

enum Delivery {
    Sent,
    Missing,
    Busy,
}

fn write_message(pipe: &std::fs::File, message: &[u8], deadline: Instant) -> io::Result<()> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::{ERROR_IO_PENDING, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Storage::FileSystem::WriteFile,
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Threading::{CreateEventW, WaitForSingleObject},
        },
    };

    let length = u32::try_from(message.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    if Instant::now() >= deadline {
        return Err(io::ErrorKind::TimedOut.into());
    }
    let event = unsafe { CreateEventW(null(), 1, 0, null()) };
    if event.is_null() {
        return Err(io::Error::last_os_error());
    }
    let event = unsafe { OwnedHandle::from_raw_handle(event.cast()) };
    let handle = pipe.as_raw_handle().cast();
    let event_handle = event.as_raw_handle().cast();
    let mut operation = OVERLAPPED {
        hEvent: event_handle,
        ..Default::default()
    };
    let mut wait_error = None;
    if unsafe {
        WriteFile(
            handle,
            message.as_ptr(),
            length,
            null_mut(),
            &raw mut operation,
        )
    } == 0
    {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
            return Err(error);
        }
        let wait_ms = deadline
            .saturating_duration_since(Instant::now())
            .as_nanos()
            .div_ceil(1_000_000)
            .min(u128::from(u32::MAX - 1)) as u32;
        wait_error = match unsafe { WaitForSingleObject(event_handle, wait_ms) } {
            WAIT_OBJECT_0 => None,
            WAIT_TIMEOUT => Some(io::ErrorKind::TimedOut.into()),
            _ => Some(io::Error::last_os_error()),
        };
        if wait_error.is_some() {
            // The write may complete while cancellation is being requested.
            unsafe {
                CancelIoEx(handle, &raw const operation);
            }
        }
    }

    let mut written = 0;
    // Drain cancellation before releasing the event, OVERLAPPED and message.
    // A full write that won the cancellation race counts as delivered.
    let completed = unsafe {
        GetOverlappedResult(
            handle,
            &raw const operation,
            &mut written,
            i32::from(wait_error.is_some()),
        )
    };
    if completed == 0 {
        return Err(wait_error.unwrap_or_else(io::Error::last_os_error));
    }
    if written != length {
        return Err(wait_error.unwrap_or_else(|| io::Error::from(io::ErrorKind::WriteZero)));
    }
    Ok(())
}

fn deliver(pipe: &str, message: &[u8], deadline: Instant) -> io::Result<Delivery> {
    let stream = match open_pipe(pipe) {
        Ok(stream) => stream,
        Err(error) => match error.raw_os_error().map(|code| code as u32) {
            Some(ERROR_FILE_NOT_FOUND) => return Ok(Delivery::Missing),
            Some(ERROR_PIPE_BUSY) => return Ok(Delivery::Busy),
            _ => return Err(error),
        },
    };
    write_message(&stream, message, deadline)?;
    Ok(Delivery::Sent)
}

fn toggle_message(path: &Path) -> Result<String, String> {
    let path = path.to_str().ok_or("QuickLook requires a Unicode path")?;
    if path.contains(['\r', '\n', '|']) {
        return Err("Invalid QuickLook path".into());
    }
    Ok(format!("QuickLook.App.PipeMessages.Toggle|{path}|\n"))
}

pub(super) fn preview(value: &Settings, path: &Path) -> Result<(), String> {
    let pipe = pipe_name()?;
    let message = toggle_message(path)?;
    deliver_or_start(
        |ready_deadline| {
            let write_deadline = ready_deadline.min(Instant::now() + WRITE_TIMEOUT);
            deliver(pipe, message.as_bytes(), write_deadline).map_err(|error| {
                if error.kind() == io::ErrorKind::TimedOut {
                    crate::i18n::text("ui-quicklook-preview-write-timed-out").into()
                } else {
                    error.to_string()
                }
            })
        },
        || {
            discover(value)
                .ok_or_else(|| {
                    crate::i18n::format(
                        "ui-not-found-select-its-path-in-settings",
                        &[("arg0", "QuickLook".into())],
                    )
                })?
                .start()
        },
    )
}

fn deliver_or_start(
    mut send: impl FnMut(Instant) -> Result<Delivery, String>,
    mut start: impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
    let mut deadline = Instant::now() + Duration::from_secs(5);
    let mut started = false;
    loop {
        match send(deadline)? {
            Delivery::Sent => return Ok(()),
            Delivery::Missing if !started => {
                start()?;
                started = true;
                deadline = Instant::now() + Duration::from_secs(5);
            }
            Delivery::Missing | Delivery::Busy => {}
        }
        if Instant::now() >= deadline {
            return Err(crate::i18n::text(
                "ui-quicklook-started-but-its-preview-service-is-unavailable",
            )
            .into());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn pipe_is_preferred_and_launch_is_attempted_once() {
        let starts = Cell::new(0);
        let start = || {
            starts.set(starts.get() + 1);
            Ok(())
        };
        deliver_or_start(|_| Ok(Delivery::Sent), start).unwrap();
        assert_eq!(starts.get(), 0);
        let mut sequence = [
            Delivery::Busy,
            Delivery::Missing,
            Delivery::Missing,
            Delivery::Sent,
        ]
        .into_iter();
        deliver_or_start(|_| Ok(sequence.next().unwrap()), start).unwrap();
        assert_eq!(starts.get(), 1);
        assert!(deliver_or_start(|_| Err("pipe error".into()), start).is_err());
        assert_eq!(starts.get(), 1);
    }

    fn create_server(name: &str) -> std::fs::File {
        use windows_sys::Win32::{
            Foundation::INVALID_HANDLE_VALUE,
            Storage::FileSystem::PIPE_ACCESS_INBOUND,
            System::Pipes::{CreateNamedPipeW, PIPE_TYPE_BYTE},
        };

        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        let server = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_INBOUND,
                PIPE_TYPE_BYTE,
                1,
                1024,
                1024,
                0,
                std::ptr::null(),
            )
        };
        assert_ne!(server, INVALID_HANDLE_VALUE);
        std::fs::File::from(unsafe { OwnedHandle::from_raw_handle(server.cast()) })
    }

    #[test]
    fn pipe_delivers_utf8_to_a_server_in_this_session() {
        use std::io::Read;

        let name = format!(r"\\.\pipe\LucidDesk.QuickLook.Utf8.{}", std::process::id());
        let mut server = create_server(&name);
        assert!(pipe_present(&name));
        let message = toggle_message(Path::new(r"C:\工具\预览.txt")).unwrap();
        assert!(matches!(
            deliver(&name, message.as_bytes(), Instant::now() + WRITE_TIMEOUT),
            Ok(Delivery::Sent)
        ));
        let mut received = vec![0; message.len()];
        server.read_exact(&mut received).unwrap();
        assert_eq!(received, message.as_bytes());
    }

    #[test]
    fn stalled_pipe_times_out_and_the_next_preview_can_send() {
        use std::{io::Read, ptr::null_mut, sync::mpsc};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, WM_TIMER,
        };

        fn await_preview_completion() {
            let deadline = Instant::now() + Duration::from_secs(4);
            let mut message = MSG::default();
            while super::super::PREVIEW.with_borrow(Option::is_some) {
                assert!(Instant::now() < deadline, "preview slot was not released");
                unsafe {
                    if PeekMessageW(&mut message, null_mut(), WM_TIMER, WM_TIMER, PM_REMOVE) != 0 {
                        DispatchMessageW(&message);
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        let name = format!(
            r"\\.\pipe\LucidDesk.QuickLook.Stalled.{}",
            std::process::id()
        );
        // Keep the server connected but never read. The write must exceed its buffer.
        let stalled_server = create_server(&name);
        let (sender, receiver) = mpsc::channel();
        let target = name.clone();
        super::super::start_path_preview(0, move || {
            let deadline = Instant::now() + Duration::from_millis(100);
            let outcome = deliver(&target, &vec![b'x'; 1024 * 1024], deadline);
            let failure = outcome.err();
            sender.send(failure.as_ref().map(io::Error::kind)).unwrap();
            failure.map_or(Ok(()), |error| Err(error.to_string()))
        })
        .unwrap();
        assert!(super::super::PREVIEW.with_borrow(Option::is_some));
        await_preview_completion();
        assert_eq!(receiver.try_recv().unwrap(), Some(io::ErrorKind::TimedOut));
        drop(stalled_server);

        let mut recovered_server = create_server(&name);
        let message = toggle_message(Path::new(r"C:\工具\恢复预览.txt")).unwrap();
        let payload = message.clone();
        let (sender, receiver) = mpsc::channel();
        super::super::start_path_preview(0, move || {
            let sent = matches!(
                deliver(&name, payload.as_bytes(), Instant::now() + WRITE_TIMEOUT),
                Ok(Delivery::Sent)
            );
            sender.send(sent).unwrap();
            Ok(())
        })
        .unwrap();
        await_preview_completion();
        assert!(receiver.try_recv().unwrap());
        let mut received = vec![0; message.len()];
        recovered_server.read_exact(&mut received).unwrap();
        assert_eq!(received, message.as_bytes());
    }

    #[test]
    fn toggle_can_target_virtual_items_and_rejects_protocol_separators() {
        let item = Path::new("::{645FF040-5081-101B-9F08-00AA002F954E}");
        assert!(
            toggle_message(item)
                .unwrap()
                .contains("::{645FF040-5081-101B-9F08-00AA002F954E}")
        );
        assert!(toggle_message(Path::new("item|other")).is_err());
    }
}
