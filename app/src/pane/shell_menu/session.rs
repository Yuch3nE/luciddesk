//! Keep Shell's temporary wait cursor on a separate input queue. The live
//! `IContextMenu` and extension objects never leave their creating apartment.
use super::{ItemMenuAction, ModernMenuOptions, ShellIdentity, build_action_bar, convert_item};
use crate::pane::menu::FileMenu;
use luciddesk_shell::{ModernContextMenu, ModernMenuContents as Contents, ModernMenuSession};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    path::Path,
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, WAIT_TIMEOUT},
    System::Threading::{CreateEventW, SetEvent},
    UI::WindowsAndMessaging::{
        DispatchMessageW, GetForegroundWindow, IsWindow, MSG, MWMO_INPUTAVAILABLE,
        MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, PostQuitMessage, QS_ALLINPUT,
        TranslateMessage, WM_CANCELMODE, WM_CLOSE, WM_CONTEXTMENU, WM_KEYDOWN, WM_QUIT,
    },
};

mod host;
mod worker;
pub(crate) use host::run_menu_host;
pub(in crate::pane) use worker::prewarm_host;
use worker::{Warmup, Worker};
pub(super) use worker::{has_worker, prewarm_catalog};

fn event() -> Result<OwnedHandle, String> {
    let handle = unsafe { CreateEventW(null(), 0, 0, null()) };
    if handle.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

fn wait(handles: &[RawHandle], timeout: Option<Duration>) -> Result<u32, String> {
    pump(handles, timeout, false)?.ok_or_else(|| "Shell menu wait cancelled".into())
}

// All STA waits must dispatch posted messages, including paint and timers. While
// preparing a flyout, a new gesture belongs to the pane, never to the late menu.
fn pump(
    handles: &[RawHandle],
    timeout: Option<Duration>,
    preparing: bool,
) -> Result<Option<u32>, String> {
    let started = Instant::now();
    let count = handles.len() as u32;
    unsafe {
        loop {
            let remaining = if let Some(limit) = timeout {
                let left = limit.saturating_sub(started.elapsed());
                if left.is_zero() {
                    return Ok(Some(WAIT_TIMEOUT));
                }
                (left.as_millis() as u32).max(1)
            } else {
                u32::MAX
            };
            let status = MsgWaitForMultipleObjectsEx(
                count,
                handles.as_ptr(),
                remaining,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            if status < count || status == WAIT_TIMEOUT {
                return Ok(Some(status));
            }
            if status != count {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let mut msg = MSG::default();
            if PeekMessageW(&raw mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                continue;
            }
            if msg.message == WM_QUIT {
                PostQuitMessage((msg.wParam as u32).cast_signed());
                return Err("Shell menu STA stopped".into());
            }
            if preparing
                && msg.message == WM_KEYDOWN
                && msg.wParam == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE as usize
            {
                return Ok(None);
            }
            TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
            if preparing
                && (super::press::button_down(msg.message)
                    || matches!(msg.message, WM_CONTEXTMENU | WM_CANCELMODE | WM_CLOSE))
            {
                return Ok(None);
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
enum Outcome {
    Done(ItemMenuAction),
    Created(Vec<u16>),
}

// At button-down the invocation point is not known yet. The release position
// travels with the chosen command, including across the host pipe.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Choice {
    id: u32,
    x: i32,
    y: i32,
}

struct Exchange {
    kind: MenuKind<'static>,
    ready: OwnedHandle,
    reply: OwnedHandle,
    finished: OwnedHandle,
    result: Mutex<Option<Result<Outcome, String>>>,
    view: Mutex<Option<FileMenu>>,
    choice: OnceLock<Choice>,
    cancelled: AtomicBool,
    popup: OnceLock<host::ActivePopup>,
}

// Bound the entire time from button-up to the first view, including a slow
// local query, process startup, and any queued work from a previous press.
const VIEW_LIMIT: Duration = Duration::from_millis(2500);
thread_local! {
    static NATIVE: Cell<Option<Arc<Exchange>>> = const { Cell::new(None) };
}

// Non-activating desktop windows can receive clicks without deactivating
// the menu owner. Observe only the pane's own input, never global mouse input.
pub(super) fn dismiss_native() {
    if let Some(exchange) = NATIVE.take() {
        exchange.cancel();
    }
}

impl Exchange {
    // Cancellation wakes the same waiter as an answer. Only an explicit,
    // single-use choice may authorize a command or a native popup.
    fn await_reply(&self, timeout: Option<Duration>) -> Result<Option<Choice>, String> {
        if unsafe { SetEvent(self.ready.as_raw_handle()) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        if wait(&[self.reply.as_raw_handle()], timeout)? != 0
            || self.cancelled.load(Ordering::Acquire)
        {
            return Ok(None);
        }
        Ok(self.choice.get().copied())
    }

    fn answer(&self, choice: Choice) -> Result<(), String> {
        self.choice
            .set(choice)
            .map_err(|_| "Shell menu already answered")?;
        if unsafe { SetEvent(self.reply.as_raw_handle()) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        // A command or its dialog may outlive the menu preparation deadline.
        wait(&[self.finished.as_raw_handle()], None)?;
        Ok(())
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(popup) = self.popup.get() {
            popup.dismiss();
        }
        unsafe { SetEvent(self.reply.as_raw_handle()) };
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum MenuKind<'a> {
    #[serde(borrow)]
    Compact(ModernMenuOptions<'a>),
    #[serde(borrow)]
    Classic(luciddesk_shell::ClassicMenuOptions<'a>),
    Folder {
        extended: bool,
        #[serde(default)]
        theme: luciddesk_core::PanelTheme,
    },
}

impl MenuKind<'_> {
    fn benefits_from_warmup(self, selected: &[ShellIdentity]) -> bool {
        match self {
            Self::Classic(options) => options.batch.is_none(),
            Self::Compact(options) => !options.may_build_locally(selected),
            Self::Folder { .. } => false,
        }
    }
}

struct Request {
    exchange: Arc<Exchange>,
    owner: isize,
    foreground: isize,
    selected: Arc<[ShellIdentity]>,
}

// Signal even if initialization fails or the thread unwinds before publishing a view.
impl Drop for Request {
    fn drop(&mut self) {
        unsafe {
            SetEvent(self.exchange.finished.as_raw_handle());
        }
    }
}

impl Request {
    // Consuming the request releases the result lock before Drop signals the UI.
    fn finish(self, result: Result<Outcome, String>) {
        if let Ok(mut slot) = self.exchange.result.lock() {
            *slot = Some(result);
        }
    }

    fn execute(
        &self,
        session: &mut ModernMenuSession,
        host: &mut host::Cache,
    ) -> Result<Outcome, String> {
        if self.exchange.cancelled.load(Ordering::Acquire) {
            return Ok(Outcome::Done(ItemMenuAction::None));
        }
        let owner = windows::Win32::Foundation::HWND(self.owner as _);
        if let MenuKind::Compact(options) = self.exchange.kind {
            let fast = session
                .try_build_fast(&self.selected, options)
                .map_err(|e| e.to_string())?;
            // Don't retire a warm host or start a fallback for a press
            // abandoned while the local Shell calls were in progress.
            if self.exchange.cancelled.load(Ordering::Acquire) {
                return Ok(Outcome::Done(ItemMenuAction::None));
            }
            if let Some(menu) = fast {
                let result = present(menu, owner, |contents| self.choose(contents));
                // A handoff can use the existing STA immediately.
                if !matches!(result, Ok(Outcome::Done(ItemMenuAction::ShowMoreOptions))) {
                    host.retire();
                }
                return result;
            }
        }
        host.execute(self)
    }

    fn choose(&self, contents: Contents) -> Result<Choice, String> {
        let exchange = &self.exchange;
        if exchange.cancelled.load(Ordering::Acquire) {
            return Ok(Choice::default());
        }
        let view = FileMenu {
            actions: build_action_bar(contents.actions),
            rows: contents.rows.into_iter().map(convert_item).collect(),
            more: Some(contents.more.cast_signed()),
        };
        *exchange
            .view
            .lock()
            .map_err(|_| "Compact menu view unavailable")? = Some(view);
        Ok(exchange.await_reply(None)?.unwrap_or_default())
    }
}

// Both routes own their COM interfaces until the pane returns a command ID.
fn present(
    mut menu: ModernContextMenu,
    owner: windows::Win32::Foundation::HWND,
    choose: impl FnOnce(Contents) -> Result<Choice, String>,
) -> Result<Outcome, String> {
    let Choice { id: command, x, y } = choose(menu.take_contents())?;
    if command == 0 || unsafe { IsWindow(owner.0) } == 0 {
        return Ok(Outcome::Done(ItemMenuAction::None));
    }
    menu.invoke(owner, command, windows::Win32::Foundation::POINT { x, y })
        .map(Outcome::Done)
        .map_err(|e| e.to_string())
}

/// A single, unclaimed right-click. Only the UI side of the exchange is
/// retained here. The command objects stay on the STA that built them.
pub(in crate::pane) struct Prepared {
    pub(super) owner: crate::pane::window::MenuOwner,
    started: Instant,
    selected: Arc<[ShellIdentity]>,
    pending: Pending,
}

pub(super) const PRESS_LIMIT: Duration = Duration::from_secs(2);

impl Prepared {
    pub(super) fn expired(&self) -> bool {
        self.started.elapsed() >= PRESS_LIMIT
    }

    fn matches(&self, owner: HWND, items: &[ShellIdentity], kind: MenuKind<'static>) -> bool {
        self.owner.hwnd() == owner
            && self.owner.is_current()
            && !self.expired()
            && self.pending.exchange.kind == kind
            && self.selected.as_ref() == items
    }
}

pub(super) fn prepare(
    owner: HWND,
    selected: Arc<[ShellIdentity]>,
    kind: MenuKind<'static>,
) -> Option<Prepared> {
    if selected.is_empty() {
        return None;
    }
    crate::pane::menu_idle::note_activity();
    Some(Prepared {
        owner: crate::pane::window::MenuOwner::capture(owner),
        started: Instant::now(),
        pending: Pending::start(owner, Arc::clone(&selected), kind).ok()?,
        selected,
    })
}

pub(super) fn run_items(
    menu: &super::ItemMenu<'_>,
    kind: MenuKind<'static>,
    prepared: Option<Prepared>,
    current: &impl Fn() -> bool,
) -> Result<ItemMenuAction, String> {
    let owner = menu.owner.hwnd();
    let point = menu.anchor.point();
    let pending = Pending::claim(owner, menu.items, kind, prepared)?;
    let finish = |outcome: Outcome| outcome.action(menu, current);
    let MenuKind::Compact(options) = kind else {
        return finish(pending.finish_native(point, current)?);
    };
    let _menu = crate::pane::menu_idle::MenuScope::enter(false);
    let foreground = unsafe { GetForegroundWindow() };
    let exchange = &pending.exchange;
    let Some(ready) = pump(
        &[
            exchange.ready.as_raw_handle(),
            exchange.finished.as_raw_handle(),
        ],
        Some(VIEW_LIMIT),
        true,
    )?
    else {
        return Ok(ItemMenuAction::None);
    };
    if ready == 1 {
        // The worker can fail before publishing a view (including invalid input).
        return finish(pending.result()?);
    }
    if !current() || (foreground == owner && unsafe { GetForegroundWindow() } != owner) {
        return Ok(ItemMenuAction::None);
    }
    // The flyout pumps window messages. Its command belongs only to the
    // selection it was built for, including when using the timeout fallback.
    let show = |view: FileMenu| {
        let id = view.show(owner, menu.anchor, menu.theme, menu.backdrop);
        if current() { id } else { 0 }
    };
    if ready == WAIT_TIMEOUT {
        // Drop signals cancellation before the fallback opens. A late
        // reply cannot replace the menu or receive one of its command IDs.
        drop(pending);
        luciddesk_diagnostics::emit!(
            luciddesk_diagnostics::Level::Warn,
            "shell.menu",
            "Compact menu preparation exceeded {} ms, using basic commands",
            VIEW_LIMIT.as_millis()
        );
        return finish(Outcome::Done(basic_menu(owner, menu.items, options, show)?));
    }
    let view = exchange
        .view
        .lock()
        .map_err(|_| "Compact menu view unavailable")?
        .take()
        .ok_or("Missing compact menu view")?;
    let id = show(view).max(0).cast_unsigned();
    exchange.answer(Choice {
        id,
        x: point.x,
        y: point.y,
    })?;
    finish(pending.result()?)
}

// Assemble without Shell queries. Only an explicit choice can start a file
// operation or hand the selection to the regular classic menu.
fn basic_menu(
    owner: HWND,
    identities: &[ShellIdentity],
    options: ModernMenuOptions<'static>,
    show: impl FnOnce(FileMenu) -> i32,
) -> Result<ItemMenuAction, String> {
    use crate::pane::menu::entry;
    use luciddesk_shell::{FileCommand, QuickAction, QuickActionKind};
    const CUT: i32 = 1;
    const COPY: i32 = 2;
    const RENAME: i32 = 3;
    const OPEN: i32 = 4;
    const MORE: i32 = 5;

    let single = identities.len() == 1;
    let files = !identities.is_empty() && identities.iter().all(|i| i.file_system_path().is_some());
    let rename = files && single && options.allow_rename;
    let actions = [
        (CUT, QuickActionKind::Cut, options.cut_label, files),
        (COPY, QuickActionKind::Copy, options.copy_label, files),
        (
            RENAME,
            QuickActionKind::Rename,
            options.rename_label,
            rename,
        ),
    ]
    .into_iter()
    .filter(|item| item.3)
    .map(|(id, kind, label, _)| QuickAction {
        kind,
        id: id as u32,
        enabled: true,
        label: label.to_owned(),
    });
    let mut rows = Vec::new();
    if single {
        rows.push(entry(OPEN, crate::i18n::text("ui-open"), "", "Enter"));
        rows.push(entry(0, "", "", ""));
    }
    let (glyph, svg) = super::MORE_ICONS;
    let mut more = entry(MORE, options.show_more_options_label, glyph, "");
    more.svg_icon = svg;
    rows.push(more);
    let id = show(FileMenu {
        actions: build_action_bar(actions),
        rows,
        more: Some(MORE),
    });
    match id {
        CUT | COPY if files => {
            let command = if id == CUT {
                FileCommand::Cut
            } else {
                FileCommand::Copy
            };
            Ok(ItemMenuAction::Clipboard(command))
        }
        RENAME if rename => Ok(ItemMenuAction::Rename),
        OPEN if single => luciddesk_shell::open_shell_identity(owner as isize, &identities[0])
            .map(|()| ItemMenuAction::Invoked)
            .map_err(|e| e.to_string()),
        MORE => Ok(ItemMenuAction::ShowMoreOptions),
        _ => Ok(ItemMenuAction::None),
    }
}

pub(in crate::pane) fn run_folder(
    owner: HWND,
    point: POINT,
    path: &Path,
    extended: bool,
    theme: luciddesk_core::PanelTheme,
    current: impl Fn() -> bool,
) -> Result<luciddesk_shell::FolderMenuResult, String> {
    use luciddesk_shell::FolderMenuResult;
    let item = ShellIdentity::FileSystem {
        path: path.to_owned(),
        file_id: None,
        volume_id: None,
    };
    let theme = crate::pane::theme::resolved(theme);
    let result = Pending::start(owner, Arc::from([item]), MenuKind::Folder { extended, theme })
        .and_then(|pending| pending.finish_native(point, &current));
    luciddesk_shell::clear_file_menu_busy_cursor();
    match result? {
        Outcome::Created(wide) => Ok(FolderMenuResult::Invoked {
            created: Some(OsString::from_wide(&wide).into()),
        }),
        Outcome::Done(ItemMenuAction::Invoked) => Ok(FolderMenuResult::Invoked { created: None }),
        Outcome::Done(ItemMenuAction::None) => Ok(FolderMenuResult::Cancelled),
        Outcome::Done(_) => Err("Unexpected folder menu response".into()),
    }
}

struct Pending {
    exchange: Arc<Exchange>,
    worker: Weak<Worker>,
    finished: bool,
}

impl Pending {
    fn claim(
        owner: HWND,
        items: &[ShellIdentity],
        kind: MenuKind<'static>,
        prepared: Option<Prepared>,
    ) -> Result<Self, String> {
        match prepared.filter(|p| p.matches(owner, items, kind)) {
            Some(p) => Ok(p.pending),
            None => Self::start(owner, items.into(), kind),
        }
    }

    fn start(
        owner: HWND,
        selected: Arc<[ShellIdentity]>,
        kind: MenuKind<'static>,
    ) -> Result<Self, String> {
        let exchange = Arc::new(Exchange {
            kind,
            ready: event()?,
            reply: event()?,
            finished: event()?,
            result: Mutex::new(None),
            view: Mutex::new(None),
            choice: OnceLock::new(),
            cancelled: AtomicBool::new(false),
            popup: OnceLock::new(),
        });
        let worker = Worker::submit(Request {
            exchange: Arc::clone(&exchange),
            owner: owner as isize,
            foreground: unsafe { GetForegroundWindow() } as isize,
            selected,
        })?;
        Ok(Self {
            exchange,
            worker,
            finished: false,
        })
    }

    fn finish_native(self, point: POINT, current: &impl Fn() -> bool) -> Result<Outcome, String> {
        let _menu = crate::pane::menu_idle::MenuScope::enter(false);
        let previous = NATIVE.replace(Some(Arc::clone(&self.exchange)));
        let result = self.track_native(point, current);
        NATIVE.set(previous);
        result
    }

    fn track_native(self, point: POINT, current: &impl Fn() -> bool) -> Result<Outcome, String> {
        let exchange = &self.exchange;
        let handles = [
            exchange.ready.as_raw_handle(),
            exchange.finished.as_raw_handle(),
        ];
        if wait(&handles, None)? == 0 {
            // Waiting can change the selection or navigate the pane. Drop the
            // pending request without authorizing a popup for an old target.
            if !current() {
                return Ok(Outcome::Done(ItemMenuAction::None));
            }
            exchange.answer(Choice {
                id: 0,
                x: point.x,
                y: point.y,
            })?;
        }
        self.result()
    }

    fn result(mut self) -> Result<Outcome, String> {
        self.finished = true;
        // A discarded build can have been interrupted during either process
        // startup or a blocking extension query. Never mask invocation errors.
        if self.exchange.cancelled.load(Ordering::Acquire) && self.exchange.popup.get().is_none() {
            return Ok(Outcome::Done(ItemMenuAction::None));
        }
        self.exchange
            .result
            .lock()
            .map_err(|_| "Shell menu result unavailable")?
            .take()
            .ok_or_else(|| "Shell menu STA stopped unexpectedly".to_owned())?
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        // Cancellation must never wait inside a window procedure. A request
        // already building will see this flag or receive the default choice.
        if !self.finished {
            self.exchange.cancel();
        }
        Worker::release(std::mem::take(&mut self.worker));
    }
}

impl Outcome {
    fn action(
        self,
        menu: &super::ItemMenu<'_>,
        current: &impl Fn() -> bool,
    ) -> Result<ItemMenuAction, String> {
        match self {
            Self::Done(ItemMenuAction::Clipboard(command)) => {
                if !current() {
                    return Ok(ItemMenuAction::None);
                }
                let completed = luciddesk_shell::invoke_menu_clipboard(
                    windows::Win32::Foundation::HWND(menu.owner.hwnd()),
                    menu.items,
                    command,
                )
                .map_err(|e| e.to_string())?;
                Ok(if completed {
                    ItemMenuAction::Invoked
                } else {
                    ItemMenuAction::None
                })
            }
            Self::Done(action) => Ok(action),
            Self::Created(_) => Err("Unexpected item menu response".into()),
        }
    }
}
