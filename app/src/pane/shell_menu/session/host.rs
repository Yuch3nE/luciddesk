//! Complete Shell enumeration may load in-process handlers that retain bitmaps
//! and unattached HMENUs even after their final Release. Reuse a small number of
//! menus on the same host STA, then release the entire process with the worker.
mod pipe;
mod protocol;
mod server;
mod work_folders;

pub(crate) use server::run_menu_host;

use super::{MenuKind, Outcome, Request, Warmup, Worker};
use pipe::{Inbox, send};
use protocol::{Completion, Outgoing as ToHost, ToPane};
use std::{
    os::windows::{
        io::{AsRawHandle, RawHandle},
        process::CommandExt,
    },
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use windows::Win32::Foundation::HWND;
use windows_sys::Win32::{
    System::Threading::CREATE_NO_WINDOW,
    UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, GetForegroundWindow, GetWindowThreadProcessId, PostMessageW,
        WM_CANCELMODE,
    },
};

// The worker's five-second idle expiry handles occasional use. Also bound a
// continuous right-click session where the idle timeout may never fire.
const MAX_MENUS: u32 = 16;
const BUILD_LIMIT: Duration = Duration::from_secs(15);
// First launch of a newly installed executable can spend much of the
// first second in process creation. A pending click has its own shorter cap.
const WARM_LIMIT: Duration = Duration::from_secs(2);
// Once a real gesture arrives allow only the current stage to finish.
// A broken handler must never hold the click for the full warm-up budget.
const TAKEOVER_LIMIT: Duration = Duration::from_millis(550);

#[derive(Default)]
pub(super) struct Cache(Option<Client>);

impl Cache {
    pub(super) fn prewarm(&mut self, worker: &Worker, mode: Warmup) -> bool {
        if !worker.is_warming() {
            return false;
        }
        let started = Instant::now();
        let Ok(mut client) = Client::spawn() else {
            return false;
        };
        if client.warm(worker, mode, started).is_err() {
            // No Open or command has been sent. A pending request may safely
            // start a clean process even after a timeout or extension crash.
            let _ = client.child.kill();
            return false;
        }
        self.0 = Some(client);
        true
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
        // Before the host gets Track or Select it has no authority to invoke a
        // command. A superseded gesture can interrupt a stalled query safely.
        let cancel = request.exchange.reply.as_raw_handle();
        let mut client = if let Some(client) = self.0.take() {
            client
        } else {
            Client::start(cancel)?
        };
        // No retry on a broken connection. The extension may already have
        // executed a non-idempotent command before its response was lost.
        let completion = match client.execute(request, cancel) {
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
    fn start(cancel: RawHandle) -> Result<Self, String> {
        let started = Instant::now();
        let mut client = Self::spawn()?;
        match client.replies.receive_until(
            client.child.as_raw_handle(),
            Some(BUILD_LIMIT.saturating_sub(started.elapsed())),
            Some(cancel),
        ) {
            Ok(ToPane::Connected) => Ok(client),
            other => {
                let _ = client.child.kill();
                Err(other
                    .err()
                    .unwrap_or_else(|| "Invalid Shell menu host handshake".into()))
            }
        }
    }

    fn spawn() -> Result<Self, String> {
        let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
            .arg("--shell-menu-host")
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Start Shell menu host: {e}"))?;
        let output = child.stdout.take().ok_or("Shell menu output closed")?;
        let replies = Inbox::new(output).inspect_err(|_| {
            let _ = child.kill();
        })?;
        Ok(Self {
            child,
            replies,
            served: 0,
        })
    }

    fn warm(&mut self, worker: &Worker, mode: Warmup, started: Instant) -> Result<(), String> {
        let stages: &[ToHost] = match mode {
            Warmup::Compact => &[ToHost::Warm],
            Warmup::Classic => &[ToHost::WarmCatalog, ToHost::WarmClassic],
            Warmup::Catalog => &[ToHost::WarmCatalog],
        };
        // A click during the handshake can take this very process directly
        // to Open. Never discard a healthy child just because wake won the race.
        if !matches!(self.warm_reply(worker, started)?, ToPane::Connected) {
            return Err("Invalid Shell menu host handshake".into());
        }
        for stage in stages {
            if !worker.is_warming() {
                break;
            }
            self.send(stage)?;
            if !matches!(self.warm_reply(worker, started)?, ToPane::Warmed) {
                return Err("Expected a Shell menu warm-up response".into());
            }
        }
        Ok(())
    }

    fn warm_reply(&self, worker: &Worker, started: Instant) -> Result<ToPane, String> {
        let peer = self.child.as_raw_handle();
        let remaining = || WARM_LIMIT.saturating_sub(started.elapsed());
        if let Some(reply) =
            self.replies
                .receive_or_wake(peer, Some(remaining()), Some(worker.wake_handle()))?
        {
            return Ok(reply);
        }
        let exchange = worker
            .pending_exchange()
            .ok_or("Shell menu warm-up superseded")?;
        self.replies.receive_until(
            peer,
            Some(remaining().min(TAKEOVER_LIMIT)),
            Some(exchange.reply.as_raw_handle()),
        )
    }

    fn send(&mut self, message: &ToHost) -> Result<(), String> {
        let input = self.child.stdin.as_mut().ok_or("Shell menu input closed")?;
        send(input, message)
    }

    fn execute(&mut self, request: &Request, cancel: RawHandle) -> Result<Completion, String> {
        let kind = request.exchange.kind;
        self.send(&ToHost::from(request))?;
        // Before View or Prepared, only cancellation can signal reply. Once
        // ready, the same event hands off a command or the final popup point.
        match self.replies.receive_until(
            self.child.as_raw_handle(),
            Some(BUILD_LIMIT),
            Some(cancel),
        )? {
            ToPane::View(contents) if matches!(kind, MenuKind::Compact(_)) => {
                self.send(&ToHost::Select(request.choose(contents)?))?;
            }
            ToPane::Prepared { popup } if !matches!(kind, MenuKind::Compact(_)) => {
                let active = ActivePopup {
                    hwnd: popup,
                    pid: self.child.id(),
                };
                if !owner_matches(HWND(popup as _), active.pid) {
                    return Err("Invalid Shell popup owner".into());
                }
                let point = request.confirm_popup(active)?;
                if point.is_some() {
                    // The foreground grant can expire on the next user input.
                    // Limit it to this verified host immediately before tracking.
                    unsafe { AllowSetForegroundWindow(self.child.id()) };
                }
                self.send(&ToHost::Track(point))?;
            }
            ToPane::Finished(completion) => return Ok(completion),
            _ => return Err("Unexpected Shell menu host response".into()),
        }
        // Never apply a build timeout to the user or a command dialog.
        match self.replies.receive(self.child.as_raw_handle(), None)? {
            ToPane::Finished(completion) => Ok(completion),
            _ => Err("Expected a Shell menu result".into()),
        }
    }
}

pub(super) struct ActivePopup {
    hwnd: isize,
    pid: u32,
}

impl ActivePopup {
    pub(super) fn dismiss(&self) {
        let owner = HWND(self.hwnd as _);
        if owner_matches(owner, self.pid) {
            // A fresh, unowned HWND per popup scopes cancellation to this menu.
            // Never synthesize input or end another application's menu loop.
            unsafe { PostMessageW(owner.0, WM_CANCELMODE, 0, 0) };
        }
    }
}

impl Request {
    fn confirm_popup(&self, active: ActivePopup) -> Result<Option<(i32, i32)>, String> {
        let exchange = &self.exchange;
        exchange
            .popup
            .set(active)
            .map_err(|_| "Shell popup already prepared")?;
        // A speculative button-down may have completed before button-up. Only
        // a matching, claimed request supplies the final screen coordinates.
        let Some(choice) = exchange.await_reply(Some(BUILD_LIMIT))? else {
            return Ok(None);
        };
        if !owner_matches(HWND(self.owner as _), std::process::id()) {
            return Ok(None);
        }
        let foreground = unsafe { GetForegroundWindow() } as isize;
        if foreground != 0 && foreground != self.foreground && foreground != self.owner {
            return Ok(None);
        }
        Ok(Some((choice.x, choice.y)))
    }
}

fn owner_matches(owner: HWND, pid: u32) -> bool {
    let mut actual = 0;
    unsafe { GetWindowThreadProcessId(owner.0, &raw mut actual) };
    actual != 0 && actual == pid
}
