//! Blocking `WinHTTP` transport, used only by the update worker.
use std::{
    ffi::c_void,
    ptr::null,
};
use windows_sys::wide;
use windows_sys::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_NAMED_PROXY,
    WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_AUTOLOGON_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
};

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Result<Self, String> {
        if raw.is_null() {
            Err(std::io::Error::last_os_error().to_string())
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn check(result: i32) -> Result<(), String> {
    if result == 0 {
        Err(std::io::Error::last_os_error().to_string())
    } else {
        Ok(())
    }
}
fn explicit_proxy() -> Option<Vec<u16>> {
    std::env::var("HTTPS_PROXY")
        .or_else(|_| std::env::var("https_proxy"))
        .ok()
        .and_then(|s| proxy_address(&s).map(wide))
}

fn proxy_address(value: &str) -> Option<String> {
    let value = value.trim();
    let (prefix, address) = match value.split_once("://") {
        Some((scheme, address)) if scheme.eq_ignore_ascii_case("https") => ("https://", address),
        Some((scheme, address)) if scheme.eq_ignore_ascii_case("http") => ("", address),
        Some(_) => return None,
        None => ("", value),
    };
    let address = address.trim_end_matches('/');
    (!address.is_empty() && address.bytes().all(|b| b.is_ascii_alphanumeric() || b".:-_[]".contains(&b)))
        .then(|| format!("{prefix}{address}"))
}

pub(super) fn get(host: &str, path: &str, cancel: &impl Fn() -> bool) -> Result<Option<Vec<u8>>, String> {
    let mut bytes = Vec::new();
    Ok(download(host, path, cancel, 2 * 1024 * 1024, &mut bytes, |_| {})?.then_some(bytes))
}

pub(super) fn head_size(host: &str, path: &str, cancel: &impl Fn() -> bool) -> Result<Option<u64>, String> {
    let Some(response) = open(host, path, cancel, true)? else { return Ok(None) };
    header(&response.request, WINHTTP_QUERY_CONTENT_LENGTH).map(|size| Some(u64::from(size)))
}

pub(super) fn download(
    host: &str,
    path: &str,
    cancel: &impl Fn() -> bool,
    limit: u64,
    output: &mut impl std::io::Write,
    mut progress: impl FnMut(u64),
) -> Result<bool, String> {
    let started = std::time::Instant::now();
    let Some(response) = open(host, path, cancel, false)? else { return Ok(false) };
    let request = &response.request;
    let mut total = 0u64;
    let timeout = std::time::Duration::from_secs(600);
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        if cancel() {
            return Err("Update canceled".into());
        }
        let mut read = 0u32;
        check(unsafe {
            WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), 65_536, &raw mut read)
        })?;
        if started.elapsed() >= timeout {
            return Err("Update download timed out".into());
        }
        if read == 0 {
            break;
        }
        total += u64::from(read);
        if total > limit {
            return Err("Update response exceeds size limit".into());
        }
        output
            .write_all(&buffer[..read as usize])
            .map_err(|e| e.to_string())?;
        progress(total);
    }
    Ok(true)
}

// Close the request before its parent handles.
struct Response {
    request: Handle,
    _connection: Handle,
    _session: Handle,
}

fn open(host: &str, path: &str, cancel: &impl Fn() -> bool, head: bool) -> Result<Option<Response>, String> {
    if cancel() {
        return Err("Update canceled".into());
    }
    // Honor an explicitly configured command-line proxy; otherwise use Windows proxy settings.
    let proxy = explicit_proxy();
    let session = Handle::new(unsafe {
        WinHttpOpen(
            wide(concat!("LucidDesk/", env!("CARGO_PKG_VERSION"))).as_ptr(),
            if proxy.is_some() {
                WINHTTP_ACCESS_TYPE_NAMED_PROXY
            } else {
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
            },
            proxy.as_ref().map_or(null(), Vec::as_ptr),
            null(),
            0,
        )
    })?;
    check(unsafe { WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 15_000) })?;
    let connection =
        Handle::new(unsafe { WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0) })?;
    let request = Handle::new(unsafe {
        WinHttpOpenRequest(
            connection.0,
            if head { windows_sys::w!("HEAD") } else { windows_sys::w!("GET") },
            wide(path).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        )
    })?;
    let redirects = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
    check(unsafe {
        WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&raw const redirects).cast(),
            4,
        )
    })?;
    // Never use ambient Windows credentials for a public release check.
    let logon = WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH;
    check(unsafe {
        WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_AUTOLOGON_POLICY,
            (&raw const logon).cast(),
            4,
        )
    })?;
    check(unsafe { WinHttpSendRequest(request.0, windows_sys::w!("Accept: */*\r\n"), u32::MAX, null(), 0, 0, 0) })?;
    check(unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) })?;
    match header(&request, WINHTTP_QUERY_STATUS_CODE)? {
        200 => Ok(Some(Response { request, _connection: connection, _session: session })),
        404 => Ok(None),
        status => Err(format!("{host} HTTP {status}")),
    }
}

fn header(request: &Handle, name: u32) -> Result<u32, String> {
    let mut value = 0u32;
    let mut size = 4u32;
    check(unsafe {
        WinHttpQueryHeaders(
            request.0,
            name | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut value).cast(),
            &raw mut size,
            std::ptr::null_mut(),
        )
    })?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::proxy_address;

    #[test]
    fn explicit_proxy_normalizes_http_and_preserves_tls() {
        for (input, expected) in [
            (" 127.0.0.1:7890 ", Some("127.0.0.1:7890")),
            ("HTTP://[::1]:7890/", Some("[::1]:7890")),
            ("HTTPS://proxy.example:443", Some("https://proxy.example:443")),
            ("http://", None),
            ("socks5://localhost:7890", None),
            ("http://user@localhost:7890", None),
            ("http://proxy.example/path", None),
        ] {
            assert_eq!(proxy_address(input).as_deref(), expected);
        }
    }
}
