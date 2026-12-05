//! Everything 1.4 QUERY2 and the compatible window transport in Everything 1.5.
use super::{Cancellation, Entry, Page, timeout_message};
use std::{
    cell::Cell,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::DataExchange::COPYDATASTRUCT,
    UI::{
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const QUERY2W: usize = 18;
const FULL_PATH_AND_NAME: u32 = 0x4;
const NAME_ASCENDING: u32 = 1;
const MAX_REPLY: u32 = 32 * 1024 * 1024;
const SEND_TIMEOUT_MS: u32 = 1_500;
const REPLY_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Default)]
struct Reply {
    token: Cell<Option<u32>>,
    data: Cell<Option<Result<Vec<u8>, ()>>>,
}

pub(super) struct Client {
    window: HWND,
    reply: Box<Reply>,
    last_token: u32,
}

impl Client {
    pub(super) fn new() -> Result<Self, String> {
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows_sys::w!("STATIC"),
                ptr::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if window.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let client = Self {
            window,
            reply: Box::default(),
            last_token: 0x4c50_4556,
        };
        unsafe {
            if SetWindowSubclass(
                window,
                Some(receive),
                1,
                (&raw const *client.reply) as usize,
            ) == 0
            {
                return Err(std::io::Error::last_os_error().to_string());
            }
            ChangeWindowMessageFilterEx(window, WM_COPYDATA, MSGFLT_ALLOW, ptr::null_mut());
        }
        Ok(client)
    }

    fn next_token(&mut self) -> u32 {
        self.last_token = self.last_token.wrapping_add(1).max(1);
        self.last_token
    }

    fn send(
        &self,
        target: HWND,
        search: &str,
        token: u32,
        offset: u32,
        limit: u32,
        timeout: u32,
    ) -> Result<bool, String> {
        let header = [
            self.window as usize as u32,
            token,
            0,
            offset,
            limit,
            FULL_PATH_AND_NAME,
            NAME_ASCENDING,
        ];
        let mut payload = Vec::with_capacity(size_of_val(&header) + (search.len() + 1) * 2);
        for value in header {
            payload.extend_from_slice(&value.to_le_bytes());
        }
        for value in search.encode_utf16().chain(Some(0)) {
            payload.extend_from_slice(&value.to_le_bytes());
        }
        let mut accepted = 0;
        let data = COPYDATASTRUCT {
            dwData: QUERY2W,
            cbData: payload.len() as u32,
            lpData: payload.as_ptr().cast_mut().cast(),
        };
        let sent = unsafe {
            SendMessageTimeoutW(
                target,
                WM_COPYDATA,
                self.window as usize,
                (&raw const data) as isize,
                SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                timeout,
                &raw mut accepted,
            )
        };
        if sent == 0 {
            Err(crate::i18n::text(
                "ui-everything-did-not-respond-enable-ipc-in-everything-1-4-or-newer",
            )
            .into())
        } else {
            Ok(accepted != 0)
        }
    }

    fn abandon(&mut self, target: HWND) {
        self.reply.token.set(None);
        self.reply.data.set(None);
        // The service replaces requests addressed to this same reply window.
        // "nothing:" also matches nothing on 1.4, where it is not a search function.
        let token = self.next_token();
        let _ = self.send(target, "nothing:", token, 0, 0, 250);
    }

    pub(super) fn query(
        &mut self,
        target: HWND,
        search: &str,
        offset: u32,
        limit: u32,
        cancel: &Cancellation,
    ) -> Result<Page, String> {
        if cancel.is_cancelled() {
            return Err(std::io::Error::from(std::io::ErrorKind::Interrupted).to_string());
        }
        let token = self.next_token();
        self.reply.data.set(None);
        self.reply.token.set(Some(token));
        match self.send(target, search, token, offset, limit, SEND_TIMEOUT_MS) {
            Ok(true) => {}
            Ok(false) => {
                self.reply.token.set(None);
                return Err(crate::i18n::text("ui-unsupported-everything-result-format").into());
            }
            Err(error) => {
                self.abandon(target);
                return Err(error);
            }
        }
        let result = self.wait_for_reply(cancel);
        match result {
            Ok(data) => {
                let data = data
                    .map_err(|()| crate::i18n::text("ui-unsupported-everything-result-format"))?;
                parse(&data, offset, limit)
            }
            Err(error) => {
                self.abandon(target);
                Err(error)
            }
        }
    }

    fn wait_for_reply(&self, cancel: &Cancellation) -> Result<Result<Vec<u8>, ()>, String> {
        let deadline = Instant::now() + REPLY_TIMEOUT;
        let event = cancel.handle();
        loop {
            if cancel.is_cancelled() {
                return Err(std::io::Error::from(std::io::ErrorKind::Interrupted).to_string());
            }
            if let Some(result) = self.reply.data.take() {
                return Ok(result);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(timeout_message());
            }
            let mut message = MSG::default();
            unsafe {
                // PeekMessage dispatches synchronous messages, even when no posted message is returned.
                if PeekMessageW(&raw mut message, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if message.message == WM_QUIT {
                        return Err(
                            std::io::Error::from(std::io::ErrorKind::Interrupted).to_string()
                        );
                    }
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                    continue;
                }
                if let Some(result) = self.reply.data.take() {
                    return Ok(result);
                }
                if MsgWaitForMultipleObjects(
                    1,
                    &raw const event,
                    0,
                    remaining.as_millis().max(1) as u32,
                    QS_ALLINPUT,
                ) == WAIT_FAILED
                {
                    return Err(std::io::Error::last_os_error().to_string());
                }
            }
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.window);
        }
    }
}

unsafe extern "system" fn receive(
    hwnd: HWND,
    message: u32,
    wp: usize,
    lp: isize,
    _: usize,
    reference: usize,
) -> LRESULT {
    if message == WM_COPYDATA && lp != 0 {
        let data = unsafe { &*(lp as *const COPYDATASTRUCT) };
        let reply = unsafe { &*(reference as *const Reply) };
        if reply.token.get().map(|token| token as usize) == Some(data.dwData) {
            reply.token.set(None);
            let bytes = if data.lpData.is_null() || data.cbData > MAX_REPLY {
                Err(())
            } else {
                // The sender is waiting for this callback. Keep only a bounded
                // copy and do UTF-16 decoding after its WM_COPYDATA returns.
                Ok(unsafe {
                    std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize)
                }
                .to_vec())
            };
            reply.data.set(Some(bytes));
            return 1;
        }
    }
    unsafe { DefSubclassProc(hwnd, message, wp, lp) }
}

fn word(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| crate::i18n::text("ui-data-overflow"))?;
    let data = bytes
        .get(offset..end)
        .ok_or_else(|| crate::i18n::text("ui-incomplete-data-from-everything"))?;
    Ok(u32::from_le_bytes(data.try_into().unwrap()))
}

fn parse(bytes: &[u8], expected_offset: u32, limit: u32) -> Result<Page, String> {
    let total = word(bytes, 0)?;
    let count = word(bytes, 4)?;
    let offset = word(bytes, 8)?;
    if word(bytes, 12)? != FULL_PATH_AND_NAME
        || count > limit
        || (count > 0 && (offset != expected_offset || count > total.saturating_sub(offset)))
    {
        return Err(crate::i18n::text("ui-unsupported-everything-result-format").into());
    }
    let data_start = 20 + count as usize * 8;
    if bytes.len() < data_start {
        return Err(crate::i18n::text("ui-incomplete-data-from-everything").into());
    }
    let mut entries = Vec::with_capacity(count as usize);
    let mut wide = Vec::new();
    for i in 0..count as usize {
        let flags = word(bytes, 20 + i * 8)?;
        let start = word(bytes, 24 + i * 8)? as usize;
        if start < data_start {
            return Err(crate::i18n::text("ui-invalid-offset-from-everything").into());
        }
        let length = word(bytes, start)? as usize;
        let end = start
            .checked_add(4)
            .and_then(|v| {
                length
                    .checked_add(1)
                    .and_then(|l| l.checked_mul(2))
                    .and_then(|l| v.checked_add(l))
            })
            .ok_or_else(|| crate::i18n::text("ui-path-from-everything-is-too-long"))?;
        let text = bytes
            .get(start + 4..end)
            .ok_or_else(|| crate::i18n::text("ui-incomplete-path-from-everything"))?;
        let text = text
            .strip_suffix(&[0, 0])
            .ok_or_else(|| crate::i18n::text("ui-invalid-path-from-everything"))?;
        wide.clear();
        let (units, _) = text.as_chunks::<2>();
        wide.extend(units.iter().copied().map(u16::from_le_bytes));
        if wide.contains(&0) {
            return Err(crate::i18n::text("ui-invalid-path-from-everything").into());
        }
        let path = PathBuf::from(OsString::from_wide(&wide));
        if !path.is_absolute() {
            return Err(crate::i18n::text("ui-everything-returned-a-relative-path").into());
        }
        entries.push(Entry {
            path,
            folder: flags & 3 != 0,
        });
    }
    Ok(Page {
        total,
        offset: expected_offset,
        entries,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(path: &str) -> Vec<u8> {
        let header = [
            1,
            1,
            0,
            FULL_PATH_AND_NAME,
            NAME_ASCENDING,
            0,
            28,
            path.encode_utf16().count() as u32,
        ];
        let mut bytes: Vec<_> = header.into_iter().flat_map(u32::to_le_bytes).collect();
        bytes.extend(
            path.encode_utf16()
                .chain(Some(0))
                .flat_map(u16::to_le_bytes),
        );
        bytes
    }

    #[test]
    fn parses_unicode_and_rejects_truncated_or_out_of_range_replies() {
        let path = r"C:\测试\文档.txt";
        let bytes = packet(path);
        let page = parse(&bytes, 0, 1).unwrap();
        assert_eq!(page.entries[0].path, PathBuf::from(path));
        assert!(!page.entries[0].folder);
        assert!(parse(&bytes, 1, 1).is_err());
        assert!(parse(&bytes, 0, 0).is_err());
        for end in 0..bytes.len() {
            assert!(parse(&bytes[..end], 0, 1).is_err(), "end={end}");
        }
        for (offset, value) in [(12, 0), (24, 0), (24, u32::MAX), (28, u32::MAX)] {
            let mut malformed = bytes.clone();
            malformed[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            assert!(parse(&malformed, 0, 1).is_err());
        }
    }

    #[test]
    fn replaces_cancelled_query_on_same_window_and_discards_late_reply() {
        use std::{cell::RefCell, rc::Rc};

        let calls = Rc::new(RefCell::new(Vec::new()));
        let observed = Rc::clone(&calls);
        let cancel = Cancellation::new().unwrap();
        let stop = cancel.clone();
        let mock = windows_window::Window::new("Everything IPC2 test")
            .on_message(move |_, message, _, lp| {
                if message != WM_COPYDATA {
                    return None;
                }
                let message = unsafe { &*(lp as *const COPYDATASTRUCT) };
                assert_eq!(message.dwData, QUERY2W);
                let bytes = unsafe {
                    std::slice::from_raw_parts(message.lpData.cast::<u8>(), message.cbData as usize)
                };
                let reply = word(bytes, 0).unwrap();
                let token = word(bytes, 4).unwrap();
                let search: Vec<_> = bytes[28..bytes.len() - 2]
                    .chunks_exact(2)
                    .map(|pair| u16::from_le_bytes(pair.try_into().unwrap()))
                    .collect();
                let search = String::from_utf16(&search).unwrap();
                observed.borrow_mut().push((reply, token, search.clone()));
                if search == "first" {
                    stop.cancel();
                } else if search == "second" {
                    let old_token = observed.borrow()[0].1;
                    for (id, path) in [(old_token, r"C:\stale.txt"), (token, r"C:\新.txt")] {
                        let mut bytes = packet(path);
                        let message = COPYDATASTRUCT {
                            dwData: id as usize,
                            cbData: bytes.len() as u32,
                            lpData: bytes.as_mut_ptr().cast(),
                        };
                        unsafe {
                            SendMessageW(
                                reply as usize as HWND,
                                WM_COPYDATA,
                                0,
                                (&raw const message) as isize,
                            );
                        }
                        bytes.fill(0);
                    }
                }
                Some(1)
            })
            .create()
            .unwrap();
        let mut client = Client::new().unwrap();
        let target = mock.hwnd().cast();
        assert!(client.query(target, "first", 0, 1, &cancel).is_err());
        let page = client
            .query(target, "second", 0, 1, &Cancellation::new().unwrap())
            .unwrap();
        assert_eq!(page.entries[0].path, PathBuf::from(r"C:\新.txt"));
        let calls = calls.borrow();
        assert_eq!(
            calls
                .iter()
                .map(|(_, _, query)| query.as_str())
                .collect::<Vec<_>>(),
            ["first", "nothing:", "second"]
        );
        assert!(calls.iter().all(|(window, _, _)| *window == calls[0].0));
        assert!(calls.windows(2).all(|pair| pair[0].1 != pair[1].1));
    }
}
