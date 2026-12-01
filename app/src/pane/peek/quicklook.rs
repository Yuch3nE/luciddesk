use super::{Availability, Provider, app_discovery};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY},
    System::Pipes::{GetNamedPipeServerProcessId, WaitNamedPipeW},
};

const WRITE_TIMEOUT: Duration = Duration::from_secs(1);
const TOGGLE_COMMAND: &[u8] = b"QuickLook.App.PipeMessages.Toggle";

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
    std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_OVERLAPPED)
        .security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS)
        .open(name)
}

fn verify_pipe_session(pipe: &std::fs::File) -> io::Result<()> {
    let mut pid = 0;
    if unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle().cast(), &mut pid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if !app_discovery::same_session(pid) {
        return Err(io::Error::other(
            "QuickLook is listening in a different Windows session",
        ));
    }
    Ok(())
}

fn running() -> bool {
    // QuickLook holds this session-local mutex for the lifetime of its primary instance.
    instance_exists(windows_sys::w!("Local\\QuickLook.App.Mutex"))
}

pub(super) fn availability() -> Availability {
    if !running() {
        return Availability::NotRunning;
    }
    if pipe_name().is_ok_and(pipe_available) {
        return Availability::Ready;
    }
    Availability::ServiceUnavailable
}

fn pipe_available(name: &str) -> bool {
    const ERROR_SEM_TIMEOUT: i32 = 121;
    let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
    // A busy pipe still counts as available. Poll without opening a connection:
    // some QuickLook versions stop their listener after reading an empty request.
    (unsafe { WaitNamedPipeW(wide.as_ptr(), 1) != 0 })
        || io::Error::last_os_error().raw_os_error() == Some(ERROR_SEM_TIMEOUT)
}

fn instance_exists(name: windows_sys::core::PCWSTR) -> bool {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE},
    };

    let mutex = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name) };
    if mutex.is_null() {
        return false;
    }
    unsafe { CloseHandle(mutex); }
    true
}

enum Delivery {
    Sent,
    Missing,
    Busy,
}

fn write_message(
    pipe: &std::fs::File,
    event: &OwnedHandle,
    message: &[u8],
    deadline: Instant,
) -> io::Result<()> {
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        Foundation::{ERROR_IO_PENDING, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Storage::FileSystem::WriteFile,
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Threading::WaitForSingleObject,
        },
    };

    let length = u32::try_from(message.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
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

fn deliver(pipe: &str, arguments: &[u8], deadline: Instant) -> io::Result<Delivery> {
    deliver_checked(pipe, arguments, deadline, verify_pipe_session)
}

fn deliver_checked(
    pipe: &str,
    arguments: &[u8],
    deadline: Instant,
    verify: impl FnOnce(&std::fs::File) -> io::Result<()>,
) -> io::Result<Delivery> {
    use std::ptr::null;
    use windows_sys::Win32::System::Threading::CreateEventW;

    if Instant::now() >= deadline {
        return Err(io::ErrorKind::TimedOut.into());
    }
    let raw = unsafe { CreateEventW(null(), 1, 0, null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    let event = unsafe { OwnedHandle::from_raw_handle(raw.cast()) };
    let stream = match open_pipe(pipe) {
        Ok(stream) => stream,
        Err(error) => match error.raw_os_error().map(|code| code as u32) {
            Some(ERROR_FILE_NOT_FOUND) => return Ok(Delivery::Missing),
            Some(ERROR_PIPE_BUSY) => return Ok(Delivery::Busy),
            _ => return Err(error),
        },
    };
    // QuickLook's reader faults on an empty EOF. If verification fails, the
    // command alone contains no separator and is ignored. Only a verified
    // server receives the separator, path and line terminator.
    write_message(&stream, &event, TOGGLE_COMMAND, deadline)?;
    verify(&stream)?;
    if Instant::now() >= deadline {
        return Err(io::ErrorKind::TimedOut.into());
    }
    write_message(&stream, &event, arguments, deadline)?;
    Ok(Delivery::Sent)
}

fn toggle_arguments(path: &Path) -> Result<String, String> {
    let path = path.to_str().ok_or("QuickLook requires a Unicode path")?;
    if path.contains(['\r', '\n', '|']) {
        return Err("Invalid QuickLook path".into());
    }
    Ok(format!("|{path}|\n"))
}

pub(super) fn preview(path: &Path) -> Result<(), String> {
    let pipe = pipe_name()?;
    let arguments = toggle_arguments(path)?;
    send_preview(running, |deadline| {
        let write_deadline = deadline.min(Instant::now() + WRITE_TIMEOUT);
        deliver(pipe, arguments.as_bytes(), write_deadline).map_err(|error| {
            if error.kind() == io::ErrorKind::TimedOut {
                crate::i18n::text("ui-quicklook-preview-write-timed-out").into()
            } else {
                error.to_string()
            }
        })
    })
}

fn send_preview(
    is_running: impl FnOnce() -> bool,
    mut send: impl FnMut(Instant) -> Result<Delivery, String>,
) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match send(deadline)? {
            Delivery::Sent => return Ok(()),
            Delivery::Missing => {
                let availability = if is_running() {
                    Availability::ServiceUnavailable
                } else {
                    Availability::NotRunning
                };
                return Err(availability.message(Provider::QuickLook).into());
            }
            Delivery::Busy => {
                let retry_interval = Duration::from_millis(25);
                if deadline.saturating_duration_since(Instant::now()) <= retry_interval {
                    return Err(crate::i18n::text("ui-quicklook-preview-service-busy").into());
                }
                std::thread::sleep(retry_interval);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_status_follows_the_session_mutex() {
        use windows_sys::Win32::System::Threading::CreateMutexW;

        let name = format!(r"Local\LucidDesk.QuickLook.Mutex.{}", std::process::id());
        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
        assert!(!instance_exists(wide.as_ptr()));
        let raw = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
        assert!(!raw.is_null());
        let mutex = unsafe { OwnedHandle::from_raw_handle(raw.cast()) };
        assert!(instance_exists(wide.as_ptr()));
        drop(mutex);
        assert!(!instance_exists(wide.as_ptr()));
    }

    #[test]
    fn preview_retries_a_busy_service_and_reports_a_missing_service() {
        let mut sequence = [Delivery::Busy, Delivery::Sent].into_iter();
        send_preview(|| unreachable!(), |_| Ok(sequence.next().unwrap())).unwrap();

        for (running, expected) in [
            (false, Availability::NotRunning),
            (true, Availability::ServiceUnavailable),
        ] {
            let mut sequence = [Delivery::Missing].into_iter();
            let error = send_preview(|| running, |_| Ok(sequence.next().unwrap())).unwrap_err();
            assert_eq!(error, expected.message(Provider::QuickLook));
        }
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
        // A status check must not consume the only connection. Some test
        // environments cannot report readiness for redirected named pipes.
        let _ = pipe_available(&name);
        let arguments = toggle_arguments(Path::new(r"C:\工具\预览.txt")).unwrap();
        assert_eq!(
            deliver(&name, arguments.as_bytes(), Instant::now()).err().unwrap().kind(),
            io::ErrorKind::TimedOut,
        );
        assert!(matches!(
            deliver(&name, arguments.as_bytes(), Instant::now() + WRITE_TIMEOUT),
            Ok(Delivery::Sent)
        ));
        let message = [TOGGLE_COMMAND, arguments.as_bytes()].concat();
        let mut received = vec![0; message.len()];
        server.read_exact(&mut received).unwrap();
        assert_eq!(received, message);
    }

    #[test]
    fn rejected_pipe_receives_an_ignored_prefix_and_no_file_path() {
        use std::io::Read;

        let name = format!(r"\\.\pipe\LucidDesk.QuickLook.Rejected.{}", std::process::id());
        let mut server = create_server(&name);
        let arguments = toggle_arguments(Path::new(r"C:\Private\preview.txt")).unwrap();
        let result = deliver_checked(&name, arguments.as_bytes(), Instant::now() + WRITE_TIMEOUT, |_| {
            Err(io::ErrorKind::PermissionDenied.into())
        });
        assert_eq!(result.err().unwrap().kind(), io::ErrorKind::PermissionDenied);

        let mut ignored = Vec::new();
        // File's pipe reader may report a closing-pipe error instead of EOF.
        if let Err(error) = server.read_to_end(&mut ignored) {
            assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
        }
        assert_eq!(ignored, TOGGLE_COMMAND);
        assert!(!ignored.contains(&b'|'));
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
        let arguments = toggle_arguments(Path::new(r"C:\工具\恢复预览.txt")).unwrap();
        let payload = arguments.clone();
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
        let message = [TOGGLE_COMMAND, arguments.as_bytes()].concat();
        let mut received = vec![0; message.len()];
        recovered_server.read_exact(&mut received).unwrap();
        assert_eq!(received, message);
    }

    #[test]
    fn toggle_can_target_virtual_items_and_rejects_protocol_separators() {
        let item = Path::new("::{645FF040-5081-101B-9F08-00AA002F954E}");
        assert!(
            toggle_arguments(item)
                .unwrap()
                .contains("::{645FF040-5081-101B-9F08-00AA002F954E}")
        );
        assert!(toggle_arguments(Path::new("item|other")).is_err());
    }
}
