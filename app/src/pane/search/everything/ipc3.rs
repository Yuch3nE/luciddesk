//! Search subset of the Everything 1.5 SDK3 pipe protocol.
//! Wire layout follows voidtools/everything_sdk3, src/Everything3.c (MIT).
use super::{Cancellation, Entry, Instance, Page};
use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io::{self, ErrorKind, Read},
    os::windows::{
        ffi::OsStringExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::PathBuf,
    ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Storage::FileSystem::{
        FILE_FLAG_OVERLAPPED, ReadFile, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, WriteFile,
    },
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Pipes::{GetNamedPipeServerProcessId, WaitNamedPipeW},
        RemoteDesktop::ProcessIdToSessionId,
        Threading::{CreateEventW, ResetEvent, WaitForMultipleObjects},
    },
};

const SEARCH: u32 = 7;
const WAIT_FOR_RESULT_CHANGE: u32 = 24;
const MORE_DATA: u32 = 100;
const OK: u32 = 200;
const CANCELLED: u32 = 401;
const INVALID_COMMAND: u32 = 501;
const WIDE_COUNTS: u32 = 0x4000;
const TOTAL_SIZE: u32 = 0x0800;
const NAME: u32 = 0;
const FULL_PATH: u32 = 240;
const STRING: u8 = 8;
const FILE_OR_FOLDER_REFERENCE: u8 = 15;
const MAX_RESPONSE: usize = 40 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_millis(300);
const SEARCH_TIMEOUT: Duration = Duration::from_secs(4);

pub(super) struct Client {
    pipe: File,
    event: OwnedHandle,
}

impl Client {
    fn new(pipe: File) -> io::Result<Self> {
        let event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            pipe,
            event: unsafe { OwnedHandle::from_raw_handle(event) },
        })
    }

    pub(super) fn connect(instance: &Instance, cancel: &Cancellation) -> io::Result<Option<Self>> {
        let mut session = 0;
        let session = (unsafe { ProcessIdToSessionId(std::process::id(), &raw mut session) } != 0)
            .then_some(session);
        for name in pipe_names(&instance.name, session) {
            if let Some(pipe) = open(&name, cancel)? {
                let mut pid = 0;
                if unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &raw mut pid) } == 0 {
                    return Err(io::Error::last_os_error());
                }
                // The old pipe name has no session suffix. Match the selected
                // tray window's process rather than attaching to another instance.
                if pid != instance.pid {
                    continue;
                }
                return Self::new(pipe).map(Some);
            }
        }
        Ok(None)
    }

    pub(super) fn query(
        &self,
        search: &str,
        offset: u32,
        limit: u32,
        cancel: &Cancellation,
    ) -> io::Result<Option<Page>> {
        let request = encode_search(search, offset, limit);
        self.exchange(
            &request,
            MAX_RESPONSE,
            Some(Instant::now() + SEARCH_TIMEOUT),
            cancel,
        )?
        .map(|body| parse(&body, offset, limit))
        .transpose()
    }

    // SDK3 waits on the connection that issued SEARCH. The pending read is
    // cancelled by the next input, page request or window teardown.
    pub(super) fn wait_for_change(&self, cancel: &Cancellation) -> io::Result<bool> {
        let mut request = [0; 8];
        request[..4].copy_from_slice(&WAIT_FOR_RESULT_CHANGE.to_le_bytes());
        let Some(body) = self.exchange(&request, 4, None, cancel)? else {
            return Ok(false); // older server, manual refresh remains available
        };
        let bytes = body.try_into().map_err(|_| invalid_data())?;
        Ok(u32::from_le_bytes(bytes) != 0)
    }

    fn exchange(
        &self,
        request: &[u8],
        max: usize,
        deadline: Option<Instant>,
        cancel: &Cancellation,
    ) -> io::Result<Option<Vec<u8>>> {
        let mut pending = request;
        let write_deadline = deadline.or_else(|| Some(Instant::now() + SEARCH_TIMEOUT));
        while !pending.is_empty() {
            let count = self.transfer(write_deadline, cancel, |pipe, ov| unsafe {
                WriteFile(
                    pipe,
                    pending.as_ptr(),
                    pending.len() as u32,
                    ptr::null_mut(),
                    ov,
                )
            })?;
            if count == 0 {
                return Err(ErrorKind::WriteZero.into());
            }
            pending = &pending[count..];
        }

        let mut body = Vec::new();
        loop {
            let mut header = [0; 8];
            self.read_exact(&mut header, deadline, cancel)?;
            let code = u32::from_le_bytes(header[..4].try_into().unwrap());
            let size = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
            match code {
                OK | MORE_DATA => {}
                CANCELLED => return Err(ErrorKind::Interrupted.into()),
                INVALID_COMMAND if body.is_empty() => return Ok(None),
                _ => return Err(io::Error::other(format!("Everything IPC3 response {code}"))),
            }
            if size > max - body.len() || (code == MORE_DATA && size == 0) {
                return Err(invalid_data());
            }
            let start = body.len();
            body.resize(start + size, 0);
            let body_deadline = deadline.or_else(|| Some(Instant::now() + SEARCH_TIMEOUT));
            self.read_exact(&mut body[start..], body_deadline, cancel)?;
            if code == OK {
                return Ok(Some(body));
            }
        }
    }

    fn read_exact(
        &self,
        mut bytes: &mut [u8],
        deadline: Option<Instant>,
        cancel: &Cancellation,
    ) -> io::Result<()> {
        while !bytes.is_empty() {
            let length = bytes.len().min(64 * 1024) as u32;
            let count = self.transfer(deadline, cancel, |pipe, ov| unsafe {
                ReadFile(pipe, bytes.as_mut_ptr(), length, ptr::null_mut(), ov)
            })?;
            if count == 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            bytes = &mut bytes[count..];
        }
        Ok(())
    }

    fn transfer(
        &self,
        deadline: Option<Instant>,
        cancel: &Cancellation,
        start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32,
    ) -> io::Result<usize> {
        if cancel.is_cancelled() {
            return Err(ErrorKind::Interrupted.into());
        }
        let timeout = match deadline {
            None => u32::MAX,
            Some(deadline) => {
                let wait = deadline.saturating_duration_since(Instant::now());
                if wait.is_zero() {
                    return Err(ErrorKind::TimedOut.into());
                }
                wait.as_millis().max(1) as u32
            }
        };
        let pipe = self.pipe.as_raw_handle();
        let event = self.event.as_raw_handle();
        if unsafe { ResetEvent(event) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut overlapped = OVERLAPPED {
            hEvent: event,
            ..Default::default()
        };
        let started = start(pipe, &raw mut overlapped);
        let mut transferred = 0;
        if started == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                return Err(error);
            }
            let handles = [event, cancel.handle()];
            let waited = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, timeout) };
            if waited != WAIT_OBJECT_0 {
                let error = match waited {
                    WAIT_TIMEOUT => ErrorKind::TimedOut.into(),
                    WAIT_FAILED => io::Error::last_os_error(),
                    _ => ErrorKind::Interrupted.into(),
                };
                // Keep OVERLAPPED and the caller's buffer alive through cancellation.
                unsafe {
                    CancelIoEx(pipe, &raw const overlapped);
                    GetOverlappedResult(pipe, &raw const overlapped, &raw mut transferred, 1);
                }
                return Err(error);
            }
        }
        if unsafe { GetOverlappedResult(pipe, &raw const overlapped, &raw mut transferred, 0) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(transferred as usize)
    }
}

fn pipe_names(name: &str, session: Option<u32>) -> Vec<String> {
    let escaped = name
        .replace('%', "%25")
        .replace(':', "%3A")
        .replace('\\', "%5C");
    let suffix = if escaped.is_empty() {
        String::new()
    } else {
        format!(" ({escaped})")
    };
    let base = r"\\.\PIPE\Everything IPC";
    let old = format!("{base}{suffix}");
    match session {
        Some(id) => vec![format!("{base} Session {id}{suffix}"), old],
        None => vec![old],
    }
}

fn open(name: &str, cancel: &Cancellation) -> io::Result<Option<File>> {
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION);
    loop {
        if cancel.is_cancelled() {
            return Err(ErrorKind::Interrupted.into());
        }
        match options.open(name) {
            Ok(file) => return Ok(Some(file)),
            // An early 1.5 build may expose only IPC2 to this client.
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::NotFound | ErrorKind::PermissionDenied
                ) =>
            {
                return Ok(None);
            }
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                let wait = deadline.saturating_duration_since(Instant::now());
                if wait.is_zero() {
                    return Err(ErrorKind::TimedOut.into());
                }
                let wide: Vec<_> = name.encode_utf16().chain(Some(0)).collect();
                unsafe {
                    WaitNamedPipeW(wide.as_ptr(), wait.as_millis().clamp(1, 25) as u32);
                }
            }
            Err(error) => return Err(error),
        }
    }
}

fn write_length(bytes: &mut Vec<u8>, length: u32) {
    if length < 255 {
        bytes.push(length as u8);
    } else {
        bytes.push(255);
        let length = length - 255;
        if length < 65_535 {
            bytes.extend_from_slice(&(length as u16).to_le_bytes());
        } else {
            bytes.extend_from_slice(&u16::MAX.to_le_bytes());
            bytes.extend_from_slice(&(length - 65_535).to_le_bytes());
        }
    }
}

fn encode_search(search: &str, offset: u32, limit: u32) -> Vec<u8> {
    let mut request = Vec::with_capacity(48 + search.len());
    request.extend_from_slice(&SEARCH.to_le_bytes());
    request.extend_from_slice(&[0; 4]);
    request.extend_from_slice(&WIDE_COUNTS.to_le_bytes());
    write_length(&mut request, search.len() as u32);
    request.extend_from_slice(search.as_bytes());
    request.extend_from_slice(&u64::from(offset).to_le_bytes());
    request.extend_from_slice(&u64::from(limit).to_le_bytes());
    request.push(1);
    request.extend_from_slice(&NAME.to_le_bytes());
    request.extend_from_slice(&0u32.to_le_bytes()); // ascending
    request.push(1);
    request.extend_from_slice(&FULL_PATH.to_le_bytes());
    request.extend_from_slice(&0u32.to_le_bytes()); // unformatted path
    let size = (request.len() - 8) as u32;
    request[4..8].copy_from_slice(&size.to_le_bytes());
    request
}

fn invalid_data() -> io::Error {
    io::Error::new(
        ErrorKind::InvalidData,
        "invalid Everything IPC3 search result",
    )
}

fn read<const N: usize>(data: &mut &[u8]) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    data.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn read_length(data: &mut &[u8]) -> io::Result<usize> {
    let byte = read::<1>(data)?[0];
    if byte != u8::MAX {
        return Ok(usize::from(byte));
    }
    let word = u16::from_le_bytes(read(data)?);
    if word != u16::MAX {
        return Ok(255 + usize::from(word));
    }
    // The reply is bounded far below the protocol's following 64-bit tier.
    (u32::from_le_bytes(read(data)?) as usize)
        .checked_add(255 + 65_535)
        .ok_or_else(invalid_data)
}

fn parse(mut data: &[u8], offset: u32, limit: u32) -> io::Result<Page> {
    let flags = u32::from_le_bytes(read(&mut data)?);
    let count = |data: &mut &[u8]| -> io::Result<u64> {
        if flags & WIDE_COUNTS == 0 {
            Ok(u64::from(u32::from_le_bytes(read(data)?)))
        } else {
            Ok(u64::from_le_bytes(read(data)?))
        }
    };
    let total = count(&mut data)?
        .checked_add(count(&mut data)?)
        .ok_or_else(invalid_data)?;
    if flags & TOTAL_SIZE != 0 {
        read::<8>(&mut data)?;
    }
    let actual_offset = count(&mut data)?;
    let returned = count(&mut data)?;
    if returned > u64::from(limit)
        || (returned != 0
            && (actual_offset != u64::from(offset)
                || returned > total.saturating_sub(actual_offset)))
    {
        return Err(invalid_data());
    }
    let sort_count = read_length(&mut data)?;
    let (_, rest) = data
        .split_at_checked(sort_count.checked_mul(8).ok_or_else(invalid_data)?)
        .ok_or_else(invalid_data)?;
    data = rest;
    let properties = read_length(&mut data)?;
    if !(properties == 0 && returned == 0) {
        if properties != 1
            || u32::from_le_bytes(read(&mut data)?) != FULL_PATH
            || u32::from_le_bytes(read(&mut data)?) != 0
            || !matches!(read::<1>(&mut data)?[0], STRING | FILE_OR_FOLDER_REFERENCE)
        {
            return Err(invalid_data());
        }
    }

    let mut entries = Vec::with_capacity(returned as usize);
    for _ in 0..returned {
        let folder = read::<1>(&mut data)?[0] & 3 != 0;
        let length = read_length(&mut data)?;
        let (path, rest) = data.split_at_checked(length).ok_or_else(invalid_data)?;
        data = rest;
        let path = decode_path(path)?;
        entries.push(Entry { path, folder });
    }
    if !data.is_empty() {
        return Err(invalid_data());
    }
    Ok(Page {
        total: u32::try_from(total).unwrap_or(u32::MAX),
        offset,
        entries,
    })
}

fn decode_path(bytes: &[u8]) -> io::Result<PathBuf> {
    if bytes.contains(&0) {
        return Err(invalid_data());
    }
    let path = if let Ok(text) = std::str::from_utf8(bytes) {
        PathBuf::from(text)
    } else {
        // The SDK's UTF-8 wire conversion also preserves lone UTF-16 surrogates.
        let mut wide = Vec::new();
        let mut remaining = bytes;
        loop {
            match std::str::from_utf8(remaining) {
                Ok(text) => {
                    wide.extend(text.encode_utf16());
                    break;
                }
                Err(error) => {
                    let (prefix, tail) = remaining.split_at(error.valid_up_to());
                    wide.extend(std::str::from_utf8(prefix).unwrap().encode_utf16());
                    if let [0xed, middle @ 0xa0..=0xbf, low @ 0x80..=0xbf, rest @ ..] = tail {
                        wide.push(0xd000 | (u16::from(middle & 63) << 6) | u16::from(low & 63));
                        remaining = rest;
                    } else {
                        return Err(invalid_data());
                    }
                }
            }
        }
        PathBuf::from(OsString::from_wide(&wide))
    };
    path.is_absolute().then_some(path).ok_or_else(invalid_data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStrExt;

    #[test]
    fn chooses_session_pipe_first_and_escapes_named_instances() {
        assert_eq!(
            pipe_names("", Some(2)),
            [
                r"\\.\PIPE\Everything IPC Session 2",
                r"\\.\PIPE\Everything IPC",
            ]
        );
        assert_eq!(
            pipe_names(r"1.5a:%\", None),
            [r"\\.\PIPE\Everything IPC (1.5a%3A%25%5C)"]
        );
    }

    #[test]
    fn encodes_query_and_viewport_in_the_sdk3_wire_format() {
        let search = "文".repeat(100);
        let request = encode_search(&search, 200, 400);
        let mut wire = request.as_slice();
        assert_eq!(u32::from_le_bytes(read(&mut wire).unwrap()), SEARCH);
        assert_eq!(
            u32::from_le_bytes(read(&mut wire).unwrap()) as usize,
            request.len() - 8
        );
        assert_eq!(u32::from_le_bytes(read(&mut wire).unwrap()), WIDE_COUNTS);
        assert_eq!(read_length(&mut wire).unwrap(), search.len());
        assert_eq!(&wire[..search.len()], search.as_bytes());
        wire = &wire[search.len()..];
        assert_eq!(u64::from_le_bytes(read(&mut wire).unwrap()), 200);
        assert_eq!(u64::from_le_bytes(read(&mut wire).unwrap()), 400);
    }

    #[test]
    fn decodes_both_count_widths_and_preserves_windows_paths() {
        let path = "C:\\测试\\🙂.txt";
        for wide in [false, true] {
            let width = if wide { WIDE_COUNTS } else { 0 };
            let mut bytes = width.to_le_bytes().to_vec();
            for count in [1u64, 2, 2, 1] {
                if wide {
                    bytes.extend_from_slice(&count.to_le_bytes());
                } else {
                    bytes.extend_from_slice(&(count as u32).to_le_bytes());
                }
            }
            bytes.extend([0, 1]); // zero sorts, one property
            bytes.extend_from_slice(&FULL_PATH.to_le_bytes());
            bytes.extend_from_slice(&0u32.to_le_bytes());
            bytes.extend([FILE_OR_FOLDER_REFERENCE, 0]); // path property and file item flags
            write_length(&mut bytes, path.len() as u32);
            bytes.extend_from_slice(path.as_bytes());
            let result = parse(&bytes, 2, 1).unwrap();
            assert_eq!(result.total, 3);
            assert_eq!(result.offset, 2);
            assert_eq!(result.entries[0].path, PathBuf::from(path));
            assert!(!result.entries[0].folder);
            assert!(parse(&bytes, 1, 1).is_err());
            assert!(parse(&bytes, 2, 0).is_err());
            assert!(parse(&bytes[..bytes.len() - 1], 2, 1).is_err());
        }
        let path = decode_path(b"C:\\\xed\xa0\x80").unwrap();
        assert_eq!(path.as_os_str().encode_wide().last(), Some(0xd800));
    }

    #[test]
    fn cancelling_a_pending_pipe_read_disconnects_the_query() {
        use std::sync::mpsc;
        use windows_sys::Win32::{
            Storage::FileSystem::PIPE_ACCESS_DUPLEX,
            System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS},
        };

        let name = format!(
            r"\\.\pipe\LucidDesk.Everything.CancelTest.{}",
            std::process::id()
        );
        let wide: Vec<_> = name.encode_utf16().chain(Some(0)).collect();
        let server = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_REJECT_REMOTE_CLIENTS,
                1,
                4096,
                4096,
                0,
                ptr::null(),
            )
        };
        assert_ne!(server, INVALID_HANDLE_VALUE);
        let mut server = unsafe { File::from_raw_handle(server) };
        let (sent, received) = mpsc::sync_channel(1);
        let receiver = std::thread::spawn(move || {
            let connected = unsafe { ConnectNamedPipe(server.as_raw_handle(), ptr::null_mut()) };
            assert!(
                connected != 0
                    || io::Error::last_os_error().raw_os_error()
                        == Some(ERROR_PIPE_CONNECTED as i32)
            );
            let mut header = [0; 8];
            server.read_exact(&mut header).unwrap();
            let size = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
            let mut request = [0; 128];
            server.read_exact(&mut request[..size]).unwrap();
            sent.send(()).unwrap();
            match server.read(&mut [0]) {
                Ok(0) => {}
                Err(error) if error.kind() == ErrorKind::BrokenPipe => {}
                result => panic!("expected pipe disconnection, got {result:?}"),
            }
        });
        let cancel = Cancellation::new().unwrap();
        let client = Client::new(open(&name, &cancel).unwrap().unwrap()).unwrap();
        let signal = cancel.clone();
        let canceller = std::thread::spawn(move || {
            received.recv_timeout(Duration::from_secs(2)).unwrap();
            signal.cancel();
        });
        assert_eq!(
            client.query("test", 0, 1, &cancel).unwrap_err().kind(),
            ErrorKind::Interrupted
        );
        drop(client);
        canceller.join().unwrap();
        receiver.join().unwrap();
    }
}
