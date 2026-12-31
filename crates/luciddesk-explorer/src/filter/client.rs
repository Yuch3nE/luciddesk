use super::*;
use std::{
    cell::{Cell, OnceCell},
    path::Path,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows::{
    Win32::{Foundation::HMODULE, UI::WindowsAndMessaging::HHOOK},
    core::Owned,
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{DataExchange::COPYDATASTRUCT, LibraryLoader::*},
};

#[cfg(test)]
#[path = "client_focus_tests.rs"]
mod focus_tests;

#[cfg(test)]
#[path = "client_reentrancy_tests.rs"]
mod reentrancy_tests;

const ATTACH_TIMEOUT: Duration = Duration::from_secs(3);
const ACK_TIMEOUT: Duration = Duration::from_secs(3);
const UPDATE_ACK_TIMEOUT: Duration = Duration::from_secs(5);
const SEND_TIMEOUT_MS: u32 = 1500;
const MAX_BATCH_WAIT: Duration = Duration::from_secs(12);

fn recent_slice(view: HWND, sequence: u32, elapsed: Duration) -> bool {
    if elapsed >= MAX_BATCH_WAIT { return false; }
    unsafe {
        if GetPropW(view, BATCH_SEQUENCE) as usize != sequence as usize { return false; }
        let tick = GetPropW(view, BATCH_TICK) as usize as u32;
        let now = windows_sys::Win32::System::SystemInformation::GetTickCount();
        tick != 0 && now.wrapping_sub(tick) < ACK_TIMEOUT.as_millis() as u32
    }
}

#[derive(Clone, Copy)]
struct PendingHidden {
    sequence: u32,
    started: Instant,
}

// Remember the first ambiguous request until the supervisor takes the
// session down. A later cleanup request cannot overwrite its failure.
enum Retirement {
    MembershipTimeout(u32),
    AckTimeout { op: u32, sequence: u32 },
    SendFailed { sequence: u32, os_error: i32 },
    PreviewResume,
}

impl Retirement {
    fn diagnostic(&self) -> String {
        match self {
            Self::MembershipTimeout(sequence) => format!("membership_ack_timeout sequence={sequence}"),
            Self::AckTimeout { op, sequence } => format!("request_ack_timeout op={op} sequence={sequence}"),
            Self::SendFailed { sequence, os_error } => format!("request_send_failed sequence={sequence} os_error={os_error}"),
            Self::PreviewResume => "preview_resume_failed".into(),
        }
    }
}

/// Owns one desktop membership session. Dropping it requests restoration of removed view items.
pub struct FilterSession {
    view: HWND,
    owner: HWND,
    // Fields drop in order. The hook must be removed before unloading its DLL.
    _hook: Owned<HHOOK>,
    _module: Owned<HMODULE>,
    sequence: Cell<u32>,
    retired: OnceCell<Retirement>,
    in_flight: Cell<bool>,
    pending_hidden: Cell<Option<PendingHidden>>,
    update: Cell<Option<u32>>,
    explorer_watch: Option<explorer::ExplorerWatch>,
}

#[derive(Debug)]
pub enum AttachError {
    Occupied(String),
    Failed(String),
}

fn ensure_unowned(view: HWND) -> Result<(), AttachError> {
    if !unsafe { GetPropW(view, OWNER) }.is_null() {
        return Err(AttachError::Occupied(diagnostics::summary(view)));
    }
    Ok(())
}

pub struct AttachTimings {
    pub modules: Duration,
    pub handshake: Duration,
}

impl From<String> for AttachError {
    fn from(error: String) -> Self { Self::Failed(error) }
}

// Both SendMessageTimeout and ACK waits can dispatch callbacks on this STA.
// The protocol has one ACK slot, so a nested request must not replace it.
// This is a protocol precondition, not a connection failure or retry mechanism.
struct RequestGuard<'a>(&'a Cell<bool>);
impl Drop for RequestGuard<'_> {
    fn drop(&mut self) { self.0.set(false); }
}

struct AttachTarget {
    view: HWND,
    parent: HWND,
    process: u32,
    thread: u32,
}
impl AttachTarget {
    // Read-only. Do not touch view properties until compatibility and
    // identity checks have succeeded.
    fn preflight(view: HWND) -> Result<(Self, Duration), AttachError> {
        ensure_unowned(view)?;
        let target = Self::capture(view)?;
        // SetWindowsHookEx translates the entry RVA into Explorer's module.
        // A legacy image with the same name/path can have a different RVA;
        // never inject while that image (or an old session) is still mapped.
        let started = Instant::now();
        if !crate::discovery::component_released_in(target.process)? {
            return Err(AttachError::Failed("Explorer 中的旧桌面组件尚未释放。请稍后重试；若持续出现，请重启资源管理器后再启动 LucidDesk。".into()));
        }
        if !target.alive() { return Err("桌面窗口已变化，正在重试".to_owned().into()); }
        ensure_unowned(view)?;
        let modules = started.elapsed();
        Ok((target, modules))
    }

    fn capture(view: HWND) -> Result<Self, String> {
        let mut process = 0;
        let thread = unsafe { GetWindowThreadProcessId(view, &raw mut process) };
        if thread == 0 || process == 0 { return Err("桌面窗口已失效".into()); }
        Ok(Self { view, parent: unsafe { GetParent(view) }, process, thread })
    }
    fn alive(&self) -> bool {
        let mut process = 0;
        unsafe {
            IsWindow(self.view) != 0
                && GetWindowThreadProcessId(self.view, &raw mut process) == self.thread
                && process == self.process
                && GetParent(self.view) == self.parent
        }
    }
    fn current(&self, discovered: Option<isize>) -> bool {
        self.alive() && discovered == Some(self.view as isize)
    }
}

// Capture the native error before cleanup or diagnostic calls can overwrite it.
fn attach_os_error(view: HWND, stage: diagnostics::Stage) -> String {
    let error = std::io::Error::last_os_error();
    let code = error.raw_os_error().unwrap_or(0) as u32;
    let hr = if code == 0 { windows::Win32::Foundation::E_FAIL } else { windows::core::WIN32_ERROR(code).to_hresult() };
    diagnostics::failure(view, stage, hr);
    format!("{error}; {}", diagnostics::summary(view))
}

fn wait_for_attach(target: &AttachTarget, owner: HWND) -> Result<(), String> {
    wait_for_attach_with(target, owner, ATTACH_TIMEOUT, || crate::desktop_view().ok())
}

fn wait_for_attach_with(
    target: &AttachTarget,
    owner: HWND,
    timeout: Duration,
    mut discover: impl FnMut() -> Option<isize>,
) -> Result<(), String> {
    let started = Instant::now();
    let mut next_discovery = Duration::from_millis(50);
    loop {
        if !target.alive() || unsafe { IsWindow(owner) } == 0 {
            return Err("握手期间桌面或控制窗口已失效，将重新定位".into());
        }
        let attached = unsafe { GetPropW(target.view, OWNER) == owner };
        if attached || started.elapsed() >= next_discovery {
            if !target.current(discover()) {
                return Err("握手期间桌面视图已被替换，将重新定位".into());
            }
            next_discovery = started.elapsed() + Duration::from_millis(50);
        }
        unsafe {
            if attached && GetPropW(target.view, OWNER) == owner { return Ok(()); }
            let error = GetPropW(target.view, ERROR) as usize as u32;
            if error != 0 { return Err(format!("桌面过滤连接失败 (0x{error:08x}); {}", diagnostics::summary(target.view))); }
        }
        // A dispatched callback (including a modal disconnect warning) can run
        // past the deadline while Explorer completes attachment. Check identity
        // and the published result before declaring timeout on return.
        if started.elapsed() >= timeout { break; }
        // Explorer's Shell initialization can synchronously query our windows.
        // Keep this STA responsive rather than making the handshake wait for
        // its own UI thread. The app guards reentrant reconnect attempts.
        unsafe {
            let mut message = MSG::default();
            for _ in 0..32 {
                if PeekMessageW(&raw mut message, null_mut(), 0, 0, PM_REMOVE) == 0 { break; }
                if message.message == WM_QUIT {
                    PostQuitMessage(message.wParam as i32);
                    return Err("桌面握手被退出请求中断".into());
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            MsgWaitForMultipleObjectsEx(0, std::ptr::null(), 10, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
    diagnostics::attach_failure(target.view, windows::core::WIN32_ERROR(
        windows_sys::Win32::Foundation::ERROR_TIMEOUT,
    ).to_hresult());
    Err(format!("Explorer 在 3 秒内未确认桌面过滤连接; {}", diagnostics::summary(target.view)))
}
impl FilterSession {
    /// Connects and reports the native module check and handshake timings.
    /// # Errors
    /// Returns an error if the desktop is unavailable, guarded, or changed during attachment.
    pub fn connect_checked(
        view: isize,
        owner: isize,
        dll: &Path,
    ) -> Result<(Self, AttachTimings), AttachError> {
        unsafe {
            let view = view as HWND;
            let owner = owner as HWND;
            if IsWindow(view) == 0 || IsWindow(owner) == 0 {
                return Err(AttachError::Failed("桌面或控制窗口无效".into()));
            }
            let (target, modules) = AttachTarget::preflight(view)?;
            let path = std::fs::canonicalize(dll).map_err(|e| format!("桌面组件路径解析失败 ({}): {e}", dll.display()))?;
            let path = windows_sys::wide(path);
            diagnostics::reset(view);
            diagnostics::stage(view, diagnostics::Stage::LoadLibrary);
            let module = LoadLibraryExW(
                path.as_ptr(),
                null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if module.is_null() {
                let error = attach_os_error(view, diagnostics::Stage::LoadLibrary);
                return Err(error.into());
            }
            let module = Owned::new(HMODULE(module));
            diagnostics::stage(view, diagnostics::Stage::Export);
            let Some(proc) = GetProcAddress(module.0, windows_sys::s!("LucidDeskFilterHook"))
            else {
                let error = attach_os_error(view, diagnostics::Stage::Export);
                return Err(error.into());
            };
            let callback = std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                unsafe extern "system" fn(i32, usize, isize) -> isize,
            >(proc);
            diagnostics::stage(view, diagnostics::Stage::Hook);
            let hook = SetWindowsHookExW(
                WH_GETMESSAGE,
                Some(callback),
                module.0,
                target.thread,
            );
            if hook.is_null() {
                let error = attach_os_error(view, diagnostics::Stage::Hook);
                return Err(error.into());
            }
            let mut session = Self {
                view,
                owner,
                _hook: Owned::new(HHOOK(hook)),
                _module: module,
                sequence: Cell::new(0),
                retired: OnceCell::new(),
                in_flight: Cell::new(false),
                pending_hidden: Cell::new(None),
                update: Cell::new(None),
                explorer_watch: None,
            };
            RemovePropW(view, ERROR);
            diagnostics::stage(view, diagnostics::Stage::PostAttach);
            let started = Instant::now();
            if PostMessageW(view, message(), owner as usize, MAGIC as isize) == 0 {
                return Err(attach_os_error(view, diagnostics::Stage::PostAttach).into());
            }
            wait_for_attach(&target, owner)?;
            let handshake = started.elapsed();
            session.explorer_watch = Some(explorer::ExplorerWatch::new(target.process, owner)?);
            Ok((session, AttachTimings { modules, handshake }))
        }
    }
    #[must_use]
    pub fn is_alive(&self) -> bool {
        unsafe {
            self.retired.get().is_none()
                && self.explorer_watch.as_ref().is_none_or(|watch| watch.alive())
                && IsWindow(self.view) != 0
                && GetPropW(self.view, OWNER) == self.owner
                && GetPropW(self.view, ERROR).is_null()
        }
    }
    /// Read a terminal failure before detach clears the view properties.
    /// Never attribute another controller's failure to this session.
    #[must_use]
    pub fn terminal_failure(&self) -> Option<String> {
        unsafe {
            let owned = GetPropW(self.view, OWNER) == self.owner;
            if let Some(reason) = self.retired.get() {
                let failure = reason.diagnostic();
                return Some(if owned {
                    format!("{failure}; {}", diagnostics::summary(self.view))
                } else {
                    failure
                });
            }
            if !owned { return None; }
            let code = u32::try_from(GetPropW(self.view, ERROR) as usize).ok()?;
            (code != 0).then(|| format!("filter_error=0x{code:08x}; {}", diagnostics::summary(self.view)))
        }
    }

    /// # Errors
    /// Returns an error if Explorer cannot apply and acknowledge the complete set.
    pub fn set_hidden(&self, names: &[String]) -> Result<(), String> {
        self.request(wire::SET, names)
    }
    /// Submit membership without waiting for Shell enumeration and updates.
    /// Call poll_hidden until complete before submitting another transaction.
    #[cfg(test)]
    pub(crate) fn submit_hidden(&self, names: &[String]) -> Result<(), String> {
        self.submit_hidden_with_drops(names, &[]).map(|_| ())
    }
    /// Submit membership and the screen locations of explicitly dropped items together.
    /// Returns the encoding error when membership was sent without drop positions.
    pub fn submit_hidden_with_drops(
        &self,
        names: &[String],
        drops: &[wire::DesktopDrop],
    ) -> Result<Option<String>, String> {
        self.submit_hidden_with_origins(names, drops, 0, &[]).map(|(fallback, _)| fallback)
    }

    /// Send optional manual desktop slots in the same order as `names`. Even if
    /// the optional exchange is unavailable, submit the regular membership.
    /// # Errors
    /// Returns an error if the session is busy, disconnected or cannot submit the set.
    pub fn submit_hidden_with_origins(
        &self,
        names: &[String],
        drops: &[wire::DesktopDrop],
        icon_size: i32,
        origins: &[Option<[i32; 2]>],
    ) -> Result<(Option<String>, Option<OriginExchange>), String> {
        let _request = self.enter_request()?;
        if self.retired.get().is_some() {
            return Err("桌面过滤连接已超时，等待重新连接".into());
        }
        if self.pending_hidden.get().is_some() {
            return Err("桌面分组同步尚未完成".into());
        }
        let sequence = self.next_sequence();
        let (bytes, fallback) = match wire::encode_membership(sequence, names, drops) {
            Ok(bytes) => (bytes, None),
            Err(error) if !drops.is_empty() => {
                (wire::encode(wire::SET, sequence, names)?, Some(error))
            }
            Err(error) => return Err(error),
        };
        let exchange = if names.len() == origins.len() {
            OriginExchange::publish(self.owner, sequence, icon_size, origins)
        } else {
            None
        };
        self.transmit(&bytes)?;
        self.pending_hidden.set(Some(PendingHidden { sequence, started: Instant::now() }));
        Ok((fallback, exchange))
    }

    /// Returns false while Explorer is still processing the submitted set.
    pub fn poll_hidden(&self) -> Result<bool, String> {
        let Some(PendingHidden { sequence, started }) = self.pending_hidden.get() else { return Ok(true); };
        unsafe {
            if !self.is_alive() {
                self.pending_hidden.set(None);
                return Err(format!("桌面过滤连接已断开; {}", diagnostics::summary(self.view)));
            }
            if GetPropW(self.view, ACK) as usize != sequence as usize {
                let elapsed = started.elapsed();
                if elapsed < ACK_TIMEOUT || recent_slice(self.view, sequence, elapsed) {
                    return Ok(false);
                }
                // Finish publishes ACK before removing the progress marker.
                if GetPropW(self.view, ACK) as usize != sequence as usize {
                    let _ = self.retired.set(Retirement::MembershipTimeout(sequence));
                    self.pending_hidden.set(None);
                    return Err(format!("桌面分组同步确认超时; sequence={sequence}; {}", diagnostics::summary(self.view)));
                }
            }
            self.pending_hidden.set(None);
            let error = GetPropW(self.view, REQUEST_ERROR) as usize as u32;
            if error != 0 {
                return Err(format!("桌面过滤请求未完成 (0x{error:08x}); {}", diagnostics::summary(self.view)));
            }
        }
        Ok(true)
    }
    /// Optional mapping failure for the acknowledged SET. Read before issuing
    /// another request. No reply is normal in automatic layout mode.
    #[must_use]
    pub fn origin_warning(&self) -> Option<String> {
        let sequence = u32::try_from(unsafe { GetPropW(self.view, ACK) } as usize).ok()?;
        let (side, code) = if let Some(code) = diagnostics::origin_error(self.owner, sequence) {
            ("controller", code)
        } else {
            ("Explorer", diagnostics::origin_error(self.view, sequence)?)
        };
        let reason = std::io::Error::from_raw_os_error(code.cast_signed());
        Some(format!("origin mapping unavailable on {side}, sequence={sequence}, Win32={code} ({reason})"))
    }

    /// Request fallback repair after the app's shared desktop audit.
    pub fn repair(&self) -> Result<(), String> {
        if !self.is_alive() { return Err("桌面过滤连接已断开".into()); }
        if unsafe { PostMessageW(self.view, work_message(), 0, 0) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    }
    /// # Errors
    /// Fails when the desktop connection is unavailable.
    pub fn clear_selection(&self) -> Result<(), String> {
        self.request(wire::CLEAR_SELECTION, &[])
    }
    /// Freeze presentation while a managed Shell identity changes. Membership
    /// remains filtered; the caller must finish even if the operation fails.
    pub fn begin_update(&self) -> Result<(), String> {
        self.ensure_idle()?;
        if self.retired.get().is_some() {
            return Err("桌面过滤连接已超时，等待重新连接".into());
        }
        if self.pending_hidden.get().is_some() {
            return Err("桌面分组同步尚未完成，请稍后重试".into());
        }
        if let Some(sequence) = self.update.get() {
            if unsafe { GetPropW(self.view, UPDATE_RELEASE) as usize } != sequence as usize
            {
                return Err("已有活动身份更新".into());
            }
            self.finish_update()?;
        }
        let sequence = self.next_sequence();
        self.update.set(Some(sequence));
        let bytes = wire::encode(wire::UPDATE_BEGIN, sequence, &[])?;
        self.send(wire::UPDATE_BEGIN, sequence, &bytes)
    }
    pub fn finish_update(&self) -> Result<(), String> {
        let Some(sequence) = self.update.get() else {
            return Ok(());
        };
        unsafe {
            if GetPropW(self.view, OWNER) != self.owner {
                return Err("桌面过滤连接已断开".into());
            }
            // This marker survives a rejected/timed-out WM_COPYDATA. Explorer's
            // timer services it even when the client remains alive. A sequence
            // makes a late release harmless to a subsequent transaction.
            if SetPropW(self.view, UPDATE_RELEASE, sequence as usize as _) == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            PostMessageW(self.view, work_message(), 0, 0);
            if GetPropW(self.view, UPDATE_RELEASED) as usize == sequence as usize {
                self.update.set(None);
                return Ok(());
            }
        }
        let result = self.request(wire::UPDATE_END, &[]);
        if result.is_ok() {
            self.update.set(None);
        }
        result
    }
    pub fn replace_identity(&self, old: &str, new: &str) -> Result<(), String> {
        self.request(wire::REPLACE_IDENTITY, &[old.into(), new.into()])
    }
    /// Temporarily restores Shell membership for Explorer preview integrations.
    /// # Errors
    /// Fails when the desktop cannot enter/leave the suspended filtering scope.
    pub fn pause(&self, pause: bool) -> Result<bool, String> {
        self.request(if pause { wire::PAUSE } else { wire::RESUME }, &[])?;
        Ok(!pause && unsafe { !GetPropW(self.view, RENAME).is_null() })
    }

    /// Leave the preview scope, or retire the session so detach restores its view.
    pub fn resume_preview(&self) -> Result<(), String> {
        let result = self.pause(false).map(|_| ());
        if result.is_err() {
            let _ = self.retired.set(Retirement::PreviewResume);
        }
        result
    }
    /// Enable blank-desktop gestures on the existing desktop thread hook.
    /// # Errors
    /// Returns the native request/acknowledgement failure.
    pub fn desktop_gesture(&self, enabled: bool) -> Result<(), String> {
        self.request(if enabled { wire::DESKTOP_GESTURE_ON } else { wire::DESKTOP_GESTURE_OFF }, &[])
    }
    /// Hide native icons temporarily, or restore the state saved by this session.
    /// # Errors
    /// Returns the Shell visibility or acknowledgement failure.
    pub fn desktop_hidden(&self, hidden: bool) -> Result<(), String> {
        self.request(if hidden { wire::DESKTOP_HIDE } else { wire::DESKTOP_RESTORE }, &[])
    }
    fn next_sequence(&self) -> u32 {
        let sequence = self.sequence.get().wrapping_add(1).max(1);
        self.sequence.set(sequence);
        sequence
    }
    fn request(&self, op: u32, names: &[String]) -> Result<(), String> {
        self.ensure_idle()?;
        let sequence = self.next_sequence();
        let bytes = wire::encode(op, sequence, names)?;
        self.send(op, sequence, &bytes)
    }
    fn ensure_idle(&self) -> Result<(), String> {
        if self.in_flight.get() {
            Err("桌面过滤请求正在执行，不能重入提交".into())
        } else { Ok(()) }
    }
    fn enter_request(&self) -> Result<RequestGuard<'_>, String> {
        self.ensure_idle()?;
        self.in_flight.set(true);
        Ok(RequestGuard(&self.in_flight))
    }
    fn transmit(&self, bytes: &[u8]) -> Result<(), String> {
        unsafe {
            if GetPropW(self.view, OWNER) != self.owner {
                return Err("桌面过滤连接已断开".into());
            }
            let data = COPYDATASTRUCT {
                dwData: MAGIC,
                cbData: bytes.len() as u32,
                lpData: bytes.as_ptr().cast_mut().cast(),
            };
            let mut accepted = 0;
            windows_sys::Win32::Foundation::SetLastError(0);
            if SendMessageTimeoutW(
                self.view,
                WM_COPYDATA,
                self.owner as usize,
                (&raw const data) as isize,
                SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                SEND_TIMEOUT_MS,
                &raw mut accepted,
            ) == 0
            {
                // Delivery failure can leave the operation executing in Explorer.
                // Retire the session rather than reuse its single ACK slot.
                let error = std::io::Error::last_os_error();
                let _ = self.retired.set(Retirement::SendFailed {
                    sequence: self.sequence.get(), os_error: error.raw_os_error().unwrap_or_default(),
                });
                return Err(format!("桌面过滤请求发送失败，执行结果不确定: {error}"));
            }
            if accepted != MAGIC {
                return Err("Explorer 拒绝桌面过滤请求".into());
            }
            Ok(())
        }
    }
    fn ack_result(&self, op: u32) -> Result<(), String> {
        unsafe {
            if wire::is_desktop_visibility(op) {
                let error = GetPropW(self.view, REQUEST_ERROR) as usize as u32;
                return if error == 0 { Ok(()) } else {
                    Err(format!("桌面显隐请求失败 (0x{error:08x}); op={op}"))
                };
            }
            if wire::is_update_transaction(op) {
                let error = GetPropW(self.view, UPDATE_ERROR) as usize as u32;
                return if error == 0 {
                    Ok(())
                } else {
                    Err(format!("桌面项目更新失败 (0x{error:08x}); op={op}"))
                };
            }
            let error = GetPropW(self.view, ERROR) as usize as u32;
            if error != 0 {
                return Err(format!("桌面过滤失败，已请求恢复原生项目 (0x{error:08x}); {}", diagnostics::summary(self.view)));
            }
            let retry = GetPropW(self.view, REQUEST_ERROR) as usize as u32;
            if retry != 0 {
                return Err(format!("桌面过滤请求未完成 (0x{retry:08x}); {}", diagnostics::summary(self.view)));
            }
            Ok(())
        }
    }
    fn pump_request_messages(op: u32) -> Result<(), String> {
        unsafe {
            if wire::is_update_transaction(op) {
                // Keep the owner responsive during desktop identity changes.
                let mut message = MSG::default();
                for _ in 0..32 {
                    if PeekMessageW(&raw mut message, null_mut(), 0, 0, PM_REMOVE) == 0 {
                        break;
                    }
                    if message.message == WM_QUIT {
                        PostQuitMessage(message.wParam as i32);
                        return Err("桌面项目更新被退出请求中断".into());
                    }
                    if message.message == WM_NULL {
                        // The desktop publishes the acknowledgement before
                        // posting this wake. Recheck it before sleeping.
                        return Ok(());
                    }
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                MsgWaitForMultipleObjectsEx(
                    0,
                    std::ptr::null(),
                    5,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                );
            } else {
                // Shell view updates may synchronously query an owner HWND.
                // Service sent messages without dispatching queued app actions
                // while the caller still owns its workspace/model borrow.
                let mut message = MSG::default();
                PeekMessageW(&raw mut message, null_mut(), 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
                MsgWaitForMultipleObjectsEx(
                    0, std::ptr::null(), 5, QS_SENDMESSAGE, MWMO_INPUTAVAILABLE,
                );
            }
        }
        Ok(())
    }
    fn send(&self, op: u32, sequence: u32, bytes: &[u8]) -> Result<(), String> {
        let _request = self.enter_request()?;
        // An accepted request without an ACK has an unknown outcome. Retire
        // this session instead of treating a live HWND as a healthy protocol.
        // Cleanup must remain possible before the supervisor reconnects.
        if self.retired.get().is_some() && !matches!(op,
            wire::DETACH | wire::UPDATE_END
            | wire::DESKTOP_RESTORE | wire::DESKTOP_GESTURE_OFF)
        {
            return Err("桌面过滤连接已超时，等待重新连接".to_owned());
        }
        // Do not overwrite the ACK/error of an asynchronous SET before its
        // caller has consumed it. Detach remains available during shutdown.
        if op != wire::DETACH && self.pending_hidden.get().is_some() {
            return Err("桌面分组同步尚未完成，请稍后重试".to_owned());
        }
        self.transmit(bytes)?;
        unsafe {
            let started = Instant::now();
            let timeout = if wire::is_update_transaction(op) { UPDATE_ACK_TIMEOUT } else { ACK_TIMEOUT };
            loop {
                if op == wire::DETACH && GetPropW(self.view, OWNER).is_null() {
                    return Ok(());
                }
                if IsWindow(self.view) == 0 || GetPropW(self.view, OWNER) != self.owner {
                    return Err("等待确认期间桌面过滤连接已断开".to_owned());
                }
                if GetPropW(self.view, ACK) as usize == sequence as usize {
                    return self.ack_result(op);
                }
                // Check ACK before progress: the final slice clears its marker.
                let elapsed = started.elapsed();
                if elapsed >= timeout && !recent_slice(self.view, sequence, elapsed) {
                    if GetPropW(self.view, ACK) as usize == sequence as usize {
                        return self.ack_result(op);
                    }
                    break;
                }
                Self::pump_request_messages(op)?;
            }
            let description = if wire::is_update_transaction(op) {
                "桌面项目更新响应超时"
            } else {
                let _ = self.retired.set(Retirement::AckTimeout { op, sequence });
                "桌面过滤响应超时"
            };
            let message = format!(
                "{description}; op={op}, sequence={sequence}, ack={}, elapsed_ms={}, owner_match={}, request_error=0x{:08x}, update_error=0x{:08x}, in_send=0x{:x}; {}",
                GetPropW(self.view, ACK) as usize, started.elapsed().as_millis(),
                GetPropW(self.view, OWNER) == self.owner,
                GetPropW(self.view, REQUEST_ERROR) as usize,
                GetPropW(self.view, UPDATE_ERROR) as usize,
                InSendMessageEx(std::ptr::null()),
                diagnostics::summary(self.view),
            );
            Err(message)
        }
    }
}
impl Drop for FilterSession {
    fn drop(&mut self) {
        self.explorer_watch.take();
        let _ = self.request(wire::DETACH, &[]);
    }
}

#[cfg(test)]
fn test_session(view: HWND, owner: HWND, sequence: u32) -> FilterSession {
    FilterSession {
        view, owner, _hook: Owned::default(), _module: Owned::default(), sequence: Cell::new(sequence),
        retired: OnceCell::new(), in_flight: Cell::new(false), pending_hidden: Cell::new(None),
        update: Cell::new(None), explorer_watch: None,
    }
}

#[cfg(test)]
pub(super) mod test_windows {
    use super::*;

    // Own the window and its optional class on the creating thread, including
    // assertion-unwind paths. System classes must never be unregistered.
    pub(in crate::filter) struct Window {
        pub hwnd: HWND,
        class: Option<windows_sys::core::PCWSTR>,
        instance: windows_sys::Win32::Foundation::HMODULE,
    }
    impl Window {
        pub fn new() -> Self { Self::create(windows_sys::w!("STATIC"), None) }
        pub fn with_proc(class: windows_sys::core::PCWSTR, proc: WNDPROC) -> Self {
            Self::create(class, proc)
        }
        fn create(class: windows_sys::core::PCWSTR, proc: WNDPROC) -> Self {
            unsafe {
                let instance = if proc.is_some() { GetModuleHandleW(null_mut()) } else { null_mut() };
                if proc.is_some() {
                    assert_ne!(RegisterClassW(&WNDCLASSW { lpfnWndProc: proc, hInstance: instance,
                        lpszClassName: class, ..Default::default() }), 0);
                }
                let mut window = Self { hwnd: null_mut(), class: proc.map(|_| class), instance };
                window.hwnd = CreateWindowExW(0, class, windows_sys::w!("client test"), WS_POPUP,
                    0, 0, 1, 1, null_mut(), null_mut(), instance, null_mut());
                assert!(!window.hwnd.is_null());
                window
            }
        }
        pub fn owner(&self, owner: HWND) {
            unsafe { assert_ne!(SetPropW(self.hwnd, OWNER, owner), 0); }
        }
    }
    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                // A WM_CLOSE callback or parent destruction may already have closed it.
                if IsWindow(self.hwnd) != 0 { DestroyWindow(self.hwnd); }
                if let Some(class) = self.class { UnregisterClassW(class, self.instance); }
            }
        }
    }
}

#[cfg(test)]
mod attach_tests {
    use super::*;
    use super::test_windows::Window;
    #[test]
    #[ignore = "Requires a live Explorer desktop with no active LucidDesk controller"]
    fn live_desktop_preflight_is_read_only() {
        let view = crate::desktop_view().unwrap() as HWND;
        let (target, _) = AttachTarget::preflight(view).unwrap();
        assert!(target.current(crate::desktop_view().ok()));
        eprintln!("Desktop preflight passed. Observed extension: {:?}", crate::desktop_manager_hint());
    }

    #[test]
    fn attach_observes_result_after_a_callback_crosses_the_deadline() {
        unsafe extern "system" fn delayed(hwnd: HWND, _: u32, id: usize, _: u32) {
            unsafe {
                KillTimer(hwnd, id);
                std::thread::sleep(Duration::from_millis(120));
                let view = GetPropW(hwnd, windows_sys::w!("LucidDesk.Test.AttachTarget"));
                if id == 1 { SetPropW(view, OWNER, hwnd); }
                else { SetPropW(view, ERROR, 0x80004005usize as _); }
            }
        }
        for id in [1, 2] {
            let view = Window::new();
            let owner = Window::new();
            let target = AttachTarget::capture(view.hwnd).unwrap();
            unsafe {
                assert_ne!(SetPropW(owner.hwnd, windows_sys::w!("LucidDesk.Test.AttachTarget"), view.hwnd), 0);
                assert_ne!(SetTimer(owner.hwnd, id, 1, Some(delayed)), 0);
            }
            let result = wait_for_attach_with(&target, owner.hwnd, Duration::from_millis(100), || Some(view.hwnd as isize));
            if id == 1 { assert!(result.is_ok(), "{result:?}"); }
            else { assert!(result.unwrap_err().contains("0x80004005")); }
        }
        // A late success on a replaced desktop must still be rejected.
        let view = Window::new();
        let owner = Window::new();
        let target = AttachTarget::capture(view.hwnd).unwrap();
        unsafe {
            assert_ne!(SetPropW(owner.hwnd, windows_sys::w!("LucidDesk.Test.AttachTarget"), view.hwnd), 0);
            assert_ne!(SetTimer(owner.hwnd, 1, 1, Some(delayed)), 0);
        }
        let mut discoveries = 0;
        let error = wait_for_attach_with(&target, owner.hwnd, Duration::from_millis(100), || {
            discoveries += 1;
            None
        }).unwrap_err();
        assert!(error.contains("桌面视图已被替换"), "{error}");
        assert_eq!(discoveries, 1);
        let view = Window::new();
        let owner = Window::new();
        let target = AttachTarget::capture(view.hwnd).unwrap();
        let error = wait_for_attach_with(&target, owner.hwnd, Duration::from_millis(20), || Some(view.hwnd as isize)).unwrap_err();
        assert!(error.contains("未确认桌面过滤连接"), "{error}");
    }
    #[test]
    fn native_attach_errors_keep_stage_and_hresult() {
        let view = Window::new();
        for stage in [diagnostics::Stage::LoadLibrary, diagnostics::Stage::Export,
            diagnostics::Stage::Hook, diagnostics::Stage::PostAttach] {
            unsafe { windows_sys::Win32::Foundation::SetLastError(5); }
            let error = attach_os_error(view.hwnd, stage);
            assert!(error.contains("HRESULT=0x80070005"));
            assert!(error.contains(&format!("({})", stage as usize)));
        }
        unsafe { windows_sys::Win32::Foundation::SetLastError(0); }
        assert!(attach_os_error(view.hwnd, diagnostics::Stage::Hook).contains("HRESULT=0x80004005"));
    }
    #[test]
    fn destroyed_attach_target_aborts_without_waiting_for_timeout() {
        let view = Window::new();
        let owner = Window::new();
        let target = AttachTarget::capture(view.hwnd).unwrap();
        drop(view);
        let started = Instant::now();
        assert!(wait_for_attach(&target, owner.hwnd).unwrap_err().contains("已失效"));
        assert!(started.elapsed() < Duration::from_secs(1));
    }
    #[test]
    fn current_target_rejects_replacement_missing_view_and_changed_parent() {
        let view = Window::new();
        let replacement = Window::new();
        let target = AttachTarget::capture(view.hwnd).unwrap();
        assert!(target.current(Some(view.hwnd as isize)));
        assert!(!target.current(Some(replacement.hwnd as isize)));
        assert!(!target.current(None));
        unsafe {
            SetWindowLongPtrW(view.hwnd, GWL_STYLE, WS_CHILD as isize);
            SetParent(view.hwnd, replacement.hwnd);
            assert_eq!(GetParent(view.hwnd), replacement.hwnd);
        }
        assert!(!target.alive());
    }
}


#[cfg(test)]
mod update_tests {
    use super::*;
    use super::test_windows::Window;

    unsafe fn received_request(lp: isize) -> wire::Request {
        unsafe {
            let data = &*(lp as *const COPYDATASTRUCT);
            let bytes = std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize);
            wire::decode(bytes).unwrap()
        }
    }

    #[test]
    fn update_errors_use_their_own_channel_without_retiring_the_session() {
        let window = Window::new();
        let session = std::mem::ManuallyDrop::new(test_session(window.hwnd, window.hwnd, 0));
        unsafe { SetPropW(window.hwnd, UPDATE_ERROR, 1usize as _); }
        for op in [wire::UPDATE_BEGIN, wire::REPLACE_IDENTITY, wire::UPDATE_END] {
            assert!(session.ack_result(op).unwrap_err().contains("桌面项目更新失败"));
        }
        assert!(session.ack_result(wire::SET).is_ok());
        unsafe { RemovePropW(window.hwnd, UPDATE_ERROR); }
        assert!(session.ack_result(wire::UPDATE_END).is_ok());
    }
    #[test]
    fn transport_timeout_retires_session_but_explicit_rejection_does_not() {
        use std::sync::mpsc;
        unsafe extern "system" fn receiver(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
            unsafe {
                if msg == WM_COPYDATA {
                    let request = received_request(lp);
                    if request.op == wire::DETACH {
                        RemovePropW(hwnd, OWNER);
                        return MAGIC as isize;
                    }
                    if request.sequence == 1 { return 0; }
                    std::thread::sleep(Duration::from_millis(1800));
                    SetPropW(hwnd, ACK, request.sequence as usize as _);
                    return MAGIC as isize;
                }
                if msg == WM_CLOSE { DestroyWindow(hwnd); PostQuitMessage(0); return 0; }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
        let (sender, receiver_channel) = mpsc::channel();
        let worker = std::thread::spawn(move || unsafe {
            let window = Window::with_proc(windows_sys::w!("LucidDeskTransportTimeoutTest"), Some(receiver));
            let hwnd = window.hwnd;
            window.owner(hwnd);
            sender.send(hwnd as usize).unwrap();
            let mut message = MSG::default();
            while GetMessageW(&raw mut message, null_mut(), 0, 0) > 0 { DispatchMessageW(&message); }

        });
        unsafe {
            let hwnd = receiver_channel.recv_timeout(Duration::from_secs(5)).unwrap() as HWND;
            let session = std::mem::ManuallyDrop::new(test_session(hwnd, hwnd, 0));
            let rejected = session.clear_selection();
            let healthy_after_rejection = session.is_alive();
            let timeout = session.clear_selection();
            let healthy_after_timeout = session.is_alive();
            // Cleanup is still allowed and waits for the delayed receiver to return.
            let detached = session.request(wire::DETACH, &[]);
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            worker.join().unwrap();
            assert!(rejected.unwrap_err().contains("拒绝"));
            assert!(healthy_after_rejection);
            assert!(timeout.unwrap_err().contains("执行结果不确定"));
            assert!(!healthy_after_timeout);
            assert!(session.terminal_failure().unwrap().starts_with("request_send_failed sequence=2 os_error="));
            assert!(detached.is_ok(), "{detached:?}");
        }
    }
    #[test]
    fn accepted_timeout_retires_session_even_with_live_owner_and_late_ack() {
        unsafe extern "system" fn accept(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
            unsafe {
                if msg == WM_COPYDATA {
                    if received_request(lp).op == wire::DETACH {
                        RemovePropW(hwnd, OWNER);
                    }
                    MAGIC as isize
                } else { DefWindowProcW(hwnd, msg, wp, lp) }
            }
        }
        unsafe {
            let window = Window::with_proc(windows_sys::w!("LucidDeskAcceptedTimeoutTest"), Some(accept));
            let hwnd = window.hwnd;
            window.owner(hwnd);
            let session = std::mem::ManuallyDrop::new(test_session(hwnd, hwnd, 0));
            assert!(session.is_alive());
            let error = session.clear_selection().unwrap_err();
            assert!(error.contains("桌面过滤响应超时; op=2, sequence=1, ack=0"), "{error}");
            assert!(error.contains("owner_match=true"), "{error}");
            assert_eq!(GetPropW(hwnd, OWNER), hwnd, "native ownership alone is not protocol health");
            assert!(!session.is_alive());
            SetPropW(hwnd, ACK, 1usize as _);
            assert!(!session.is_alive(), "a late ACK must not resurrect an ambiguous session");
            assert!(session.terminal_failure().unwrap().starts_with("request_ack_timeout op=2 sequence=1;"));
            let started = Instant::now();
            assert!(session.clear_selection().unwrap_err().contains("等待重新连接"));
            assert!(session.submit_hidden(&[]).is_err());
            let sequence = session.sequence.get();
            assert!(session.begin_update().is_err());
            assert!(session.update.get().is_none(), "rejected update must not create a freeze token");
            assert_eq!(session.sequence.get(), sequence);
            assert!(started.elapsed() < Duration::from_secs(1));
            assert!(session.request(wire::DETACH, &[]).is_ok(), "cleanup must still reach Explorer");
            assert!(GetPropW(hwnd, OWNER).is_null());
        }
    }

    #[test]
    fn failed_preview_resume_retires_live_session_and_still_allows_detach() {
        unsafe extern "system" fn peer(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
            unsafe {
                if msg != WM_COPYDATA {
                    return DefWindowProcW(hwnd, msg, wp, lp);
                }
                let request = received_request(lp);
                if request.op == wire::DETACH {
                    RemovePropW(hwnd, OWNER);
                } else if request.op == wire::RESUME && request.sequence == 2 {
                    SetPropW(hwnd, REQUEST_ERROR, 123usize as _);
                }
                SetPropW(hwnd, ACK, request.sequence as usize as _);
                MAGIC as isize
            }
        }
        let window = Window::with_proc(windows_sys::w!("LucidDeskPreviewResumeTest"), Some(peer));
        let hwnd = window.hwnd;
        window.owner(hwnd);
        let session = std::mem::ManuallyDrop::new(test_session(hwnd, hwnd, 0));
        assert!(session.resume_preview().is_ok());
        assert!(session.is_alive());
        assert!(session.resume_preview().is_err());
        assert!(!session.is_alive());
        assert!(session.terminal_failure().unwrap().starts_with("preview_resume_failed"));
        assert!(session.request(wire::DETACH, &[]).is_ok());
    }

    #[test]
    fn origin_access_failure_is_a_warning_for_the_matching_ack_only() {
        let desktop = Window::new();
        let controller = Window::new();
        let session = std::mem::ManuallyDrop::new(test_session(desktop.hwnd, controller.hwnd, 0));
        diagnostics::origin_failure(desktop.hwnd, 42, 5);
        assert!(session.origin_warning().is_none());
        unsafe { SetPropW(desktop.hwnd, ACK, 42_usize as _); }
        let message = session.origin_warning().unwrap();
        assert!(message.contains("Explorer") && message.contains("Win32=5"));
        assert!(unsafe { GetPropW(desktop.hwnd, REQUEST_ERROR) }.is_null());
        diagnostics::reset(desktop.hwnd);
        assert!(session.origin_warning().is_none());
    }

    #[test]
    fn asynchronous_membership_waits_without_blocking_or_overwriting_ack() {
        unsafe extern "system" fn accept(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
            if msg != WM_COPYDATA {
                return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
            }
            let request = unsafe { received_request(lp) };
            if request.op == wire::SET_WITH_DROPS {
                let Some(drop) = request.drops.first() else { return 0; };
                if request.names.len() != 100 || (drop.x, drop.y) != (-420, 151)
                    || !matches!(drop.items.as_slice(), [item] if item.name == "test:released" && item.offset == [0.0, 0.0])
                {
                    return 0;
                }
                unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, request.sequence as isize); }
            }
            MAGIC as isize
        }
        unsafe {
            let window = Window::with_proc(windows_sys::w!("LucidDeskAsyncMembershipTest"), Some(accept));
            let hwnd = window.hwnd;
            window.owner(hwnd);
            let session = std::mem::ManuallyDrop::new(test_session(hwnd, hwnd, 0));
            let names: Vec<_> = (0..100).map(|i| format!("test:{i}")).collect();
            let slots: Vec<_> = (0..100).map(|i| Some([i, 320])).collect();
            let (fallback, exchange) = session.submit_hidden_with_origins(&names, &[wire::DesktopDrop {
                x: -420,
                y: 151,
                items: vec![wire::DesktopDropItem { name: "test:released".into(), offset: [0.0, 0.0] }],
            }], 32, &slots).unwrap();
            assert!(fallback.is_none());
            let sequence = session.pending_hidden.get().unwrap().sequence;
            assert_eq!(GetWindowLongPtrW(hwnd, GWLP_USERDATA), sequence as isize);
            for _ in 0..100 { assert!(!session.poll_hidden().unwrap()); }
            assert!(session.submit_hidden(&[]).is_err());
            assert!(session.clear_selection().is_err(), "must preserve outstanding ACK");
            let next_sequence = session.sequence.get();
            assert!(session.begin_update().is_err());
            assert!(session.update.get().is_none(), "busy rejection must not create a freeze token");
            assert_eq!(session.sequence.get(), next_sequence);
            assert!(GetPropW(hwnd, UPDATE_RELEASE).is_null());
            let peer = OriginExchange::open(hwnd, hwnd, sequence, names.len()).unwrap();
            assert_eq!(peer.points().collect::<Vec<_>>(), slots);
            peer.reply(slots.iter().copied().rev());
            SetPropW(hwnd, ACK, sequence as usize as _);
            assert!(session.poll_hidden().unwrap());
            assert_eq!(exchange.unwrap().confirmed().unwrap(), slots.into_iter().rev().collect::<Vec<_>>());
            session.submit_hidden(&[]).unwrap();
            let sequence = session.pending_hidden.get().unwrap().sequence;
            SetPropW(hwnd, REQUEST_ERROR, 123usize as _);
            SetPropW(hwnd, ACK, sequence as usize as _);
            assert!(session.poll_hidden().is_err());
            assert!(session.pending_hidden.get().is_none(), "errors must permit retry");
            RemovePropW(hwnd, REQUEST_ERROR);
            session.submit_hidden(&names).unwrap();
            RemovePropW(hwnd, OWNER);
            assert!(session.poll_hidden().is_err());
            window.owner(hwnd);
            session.submit_hidden(&names).unwrap();
            let sequence = session.pending_hidden.get().unwrap().sequence;
            session.pending_hidden.set(Some(PendingHidden { sequence, started: Instant::now() - Duration::from_secs(4) }));
            SetPropW(hwnd, ACK, sequence as usize as _);
            assert_eq!(session.poll_hidden(), Ok(true), "an available ACK wins over delayed polling");
            session.submit_hidden(&names).unwrap();
            let sequence = session.pending_hidden.get().unwrap().sequence;
            session.pending_hidden.set(Some(PendingHidden { sequence, started: Instant::now() - Duration::from_secs(4) }));
            let now = windows_sys::Win32::System::SystemInformation::GetTickCount();
            SetPropW(hwnd, BATCH_SEQUENCE, sequence as usize as _);
            SetPropW(hwnd, BATCH_TICK, now.max(1) as usize as _);
            assert_eq!(session.poll_hidden(), Ok(false), "a live batch may outlast one ACK interval");
            assert!(!recent_slice(hwnd, sequence.wrapping_add(1), ACK_TIMEOUT));
            assert!(!recent_slice(hwnd, sequence, MAX_BATCH_WAIT));
            SetPropW(hwnd, BATCH_TICK, now.wrapping_sub(4000) as usize as _);
            assert!(session.poll_hidden().unwrap_err().contains("确认超时"));
            assert!(!session.is_alive());
            SetPropW(hwnd, ACK, sequence as usize as _);
            assert!(!session.is_alive(), "late ACK cannot revive a timed-out session");
            let reason = format!("membership_ack_timeout sequence={sequence}");
            assert!(session.terminal_failure().unwrap().starts_with(&reason));
            RemovePropW(hwnd, OWNER);
            assert_eq!(session.terminal_failure().as_deref(), Some(reason.as_str()));
            assert!(session.submit_hidden(&names).is_err());
        }
    }

    #[test]
    fn only_drop_encoding_failure_falls_back_to_plain_membership() {
        const KEPT_COUNT: usize = 2048;
        unsafe extern "system" fn accept_plain(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
            if msg != WM_COPYDATA {
                return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
            }
            let request = unsafe { received_request(lp) };
            if request.op != wire::SET || request.names.len() != KEPT_COUNT {
                return 0;
            }
            unsafe { SetPropW(hwnd, ACK, request.sequence as usize as _); }
            MAGIC as isize
        }

        let window = Window::with_proc(windows_sys::w!("LucidDeskDropEncodingTest"), Some(accept_plain));
        let hwnd = window.hwnd;
        window.owner(hwnd);
        let session = std::mem::ManuallyDrop::new(test_session(hwnd, hwnd, 0));
        let suffix = "x".repeat(240);
        let names: Vec<_> = (0..KEPT_COUNT).map(|i| format!("test:{i:04}-{suffix}")).collect();
        let mut drop = wire::DesktopDrop {
            x: 100,
            y: 200,
            items: vec![wire::DesktopDropItem { name: "test:released".into(), offset: [0.0, 0.0] }],
        };
        let error = session.submit_hidden_with_drops(&names, std::slice::from_ref(&drop)).unwrap_err();
        assert_eq!(error, "Explorer 拒绝桌面过滤请求");
        assert!(session.pending_hidden.get().is_none());
        assert!(session.is_alive());

        drop.items = (KEPT_COUNT..KEPT_COUNT + 64)
            .map(|i| wire::DesktopDropItem { name: format!("test:{i:04}-{suffix}"), offset: [0.0, 0.0] })
            .collect();
        let fallback = session.submit_hidden_with_drops(&names, &[drop]).unwrap();
        assert_eq!(fallback.as_deref(), Some("桌面过滤请求过大"));
        assert!(session.pending_hidden.get().is_some());
        assert_eq!(session.poll_hidden(), Ok(true));
        assert!(session.is_alive());
    }

    #[test]
    fn membership_wait_services_sent_callbacks_without_running_posted_actions() {
        const WORK: u32 = WM_APP + 77;
        const ACTION: u32 = WM_APP + 78;
        unsafe extern "system" fn peer(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
            unsafe {
                match msg {
                    WM_COPYDATA => {
                        let request = received_request(lp);
                        PostMessageW(hwnd, WORK, request.sequence as usize, wp as isize);
                        MAGIC as isize
                    }
                    WORK => {
                        // Ensure the original SendMessageTimeout has returned.
                        std::thread::sleep(Duration::from_millis(30));
                        let mut answer = 0;
                        if SendMessageTimeoutW(lp as HWND, WM_NULL, 0, 0, SMTO_ABORTIFHUNG,
                            1000, &raw mut answer) != 0 {
                            SetPropW(hwnd, ACK, wp as _);
                        }
                        0
                    }
                    WM_CLOSE => { DestroyWindow(hwnd); PostQuitMessage(0); 0 }
                    _ => DefWindowProcW(hwnd, msg, wp, lp),
                }
            }
        }
        unsafe {
            let owner_window = Window::new();
            let owner = owner_window.hwnd;
            let (sender, receiver) = std::sync::mpsc::channel();
            let worker = std::thread::spawn(move || {
                let window = Window::with_proc(windows_sys::w!("LucidDeskMembershipCallbackTest"), Some(peer));
                let hwnd = window.hwnd;
                sender.send(hwnd as usize).unwrap();
                let mut message = MSG::default();
                while GetMessageW(&raw mut message, null_mut(), 0, 0) > 0 {
                    DispatchMessageW(&message);
                }
            });
            let view = receiver.recv_timeout(Duration::from_secs(2)).unwrap() as HWND;
            SetPropW(view, OWNER, owner);
            PostMessageW(owner, ACTION, 0, 0);
            let session = std::mem::ManuallyDrop::new(test_session(view, owner, 0));
            let result = session.set_hidden(&["test:item".into()]);
            let mut message = MSG::default();
            let queued = PeekMessageW(&raw mut message, owner, ACTION, ACTION, PM_REMOVE);
            PostMessageW(view, WM_CLOSE, 0, 0);
            worker.join().unwrap();
            drop(owner_window);
            assert!(result.is_ok(), "sent callback must not deadlock ACK: {result:?}");
            assert_ne!(queued, 0, "posted application actions must remain queued");
        }
    }

    #[test]
    fn accepted_request_aborts_when_connection_disappears_before_ack() {
        unsafe extern "system" fn disconnected(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
            if msg == WM_COPYDATA {
                unsafe { RemovePropW(hwnd, OWNER); }
                MAGIC as isize
            } else { unsafe { DefWindowProcW(hwnd, msg, wp, lp) } }
        }
        let window = Window::with_proc(windows_sys::w!("LucidDeskDisconnectBeforeAckTest"), Some(disconnected));
        let hwnd = window.hwnd;
        let session = std::mem::ManuallyDrop::new(test_session(hwnd, hwnd, 0));
        window.owner(hwnd);
        let started = Instant::now();
        assert!(session.set_hidden(&[]).unwrap_err().contains("已断开"));
        assert!(started.elapsed() < Duration::from_secs(1));
        window.owner(hwnd);
        assert!(session.request(wire::DETACH, &[]).is_ok(), "detaching is successful once ownership is removed");
    }
    #[test]
    fn rejected_release_keeps_token_and_can_be_acknowledged_outside_ipc() {
        unsafe {
            let window = Window::new();
            let hwnd = window.hwnd;
            window.owner(hwnd);
            // STATIC rejects WM_COPYDATA, so this exercises a real transport
            // rejection without injecting into the user's Explorer.
            let session = std::mem::ManuallyDrop::new(test_session(hwnd, hwnd, 42));
            session.update.set(Some(42));
            assert!(session.finish_update().is_err());
            assert_eq!(GetPropW(hwnd, UPDATE_RELEASE) as usize, 42);
            assert_eq!(session.update.get(), Some(42));
            assert!(session.begin_update().is_err());
            assert_eq!(
                session.update.get(),
                Some(42),
                "must not start a new freeze before release"
            );
            SetPropW(hwnd, UPDATE_RELEASED, 42usize as _);
            session.finish_update().unwrap();
            assert_eq!(session.update.get(), None);
        }
    }
}
