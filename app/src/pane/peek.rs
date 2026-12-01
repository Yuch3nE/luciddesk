//! Use the resident Peek Shell entry point for files and virtual desktop items.
mod quicklook;

use super::{app_discovery, keyboard::{self, Modifiers}};
use luciddesk_core::ShellIdentity;
use luciddesk_storage::WorkspaceStore;
use std::{
    cell::RefCell,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::mpsc,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Provider {
    Peek,
    QuickLook,
}
impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Self::Peek => "Peek",
            Self::QuickLook => "QuickLook",
        }
    }
    fn executable(self) -> &'static str {
        match self {
            Self::Peek => "PowerToys.Peek.UI.exe",
            Self::QuickLook => "QuickLook.exe",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Settings {
    pub enabled: bool,
    pub provider: Provider,
    pub quicklook_path: String,
    pub path: String,
    pub key: u16,
    pub modifiers: u8,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: Provider::Peek,
            quicklook_path: String::new(),
            path: String::new(),
            key: VK_SPACE,
            modifiers: 0,
        }
    }
}
thread_local! { static SETTINGS: RefCell<Settings> = RefCell::new(Settings::default()); }
pub(super) fn settings() -> Settings {
    SETTINGS.with(|s| s.borrow().clone())
}
impl Settings {
    pub fn active_path(&self) -> &str {
        match self.provider {
            Provider::Peek => &self.path,
            Provider::QuickLook => &self.quicklook_path,
        }
    }
    pub fn set_path(&mut self, path: String) {
        match self.provider {
            Provider::Peek => self.path = path,
            Provider::QuickLook => self.quicklook_path = path,
        }
    }
}
fn encode(s: &Settings) -> String {
    format!(
        "v2\n{}\n{}\n{}\n{}\n{}\n{}",
        u8::from(s.enabled),
        s.key,
        s.modifiers,
        s.provider.name(),
        s.path,
        s.quicklook_path
    )
}
fn decode(raw: &str) -> Option<Settings> {
    let fields: Vec<_> = raw.strip_prefix("v2\n")?.splitn(6, '\n').collect();
    if fields.len() != 6 { return None; }
    let enabled = match fields[0] { "1" => true, "0" => false, _ => return None };
    let key = fields[1].parse().ok()?;
    let modifiers = fields[2].parse().ok()?;
    let provider = match fields[3] {
        "Peek" => Provider::Peek, "QuickLook" => Provider::QuickLook, _ => return None,
    };
    let path = fields[4].to_owned();
    let quicklook_path = fields[5].to_owned();
    valid_shortcut(key, modifiers).then_some(Settings {
        enabled,
        key,
        modifiers,
        path,
        provider,
        quicklook_path,
    })
}
pub(super) fn load(store: &WorkspaceStore) -> Result<(), String> {
    let value = store
        .preference("peek")
        .map_err(|e| e.to_string())?
        .and_then(|raw| decode(&raw))
        .unwrap_or_default();
    SETTINGS.with(|s| *s.borrow_mut() = value);
    Ok(())
}
pub(super) fn save(store: &WorkspaceStore, value: Settings) -> Result<(), String> {
    store
        .save_preference("peek", &encode(&value))
        .map_err(|e| e.to_string())?;
    SETTINGS.with(|s| *s.borrow_mut() = value);
    Ok(())
}
pub(super) fn modifier_bits(m: &Modifiers) -> u8 {
    u8::from(m.ctrl)
        | (u8::from(m.shift) << 1)
        | (u8::from(m.alt) << 2)
        | (u8::from(m.windows) << 3)
}
pub(super) fn valid_shortcut(key: u16, bits: u8) -> bool {
    if bits > 7
        || !(key == VK_SPACE
            || (0x30..=0x39).contains(&key)
            || (0x41..=0x5a).contains(&key)
            || (VK_F1..=VK_F24).contains(&key))
    {
        return false;
    }
    if bits & 4 != 0 && matches!(key, VK_F4 | VK_SPACE) {
        return false;
    }
    let mods = Modifiers {
        ctrl: bits & 1 != 0,
        shift: bits & 2 != 0,
        alt: bits & 4 != 0,
        windows: false,
    };
    keyboard::command(key, &mods, false).is_none()
}
pub(super) fn matches(key: u16, mods: &Modifiers, repeat: bool) -> bool {
    let s = settings();
    s.enabled
        && !repeat
        && key == s.key
        && modifier_bits(mods) == s.modifiers
}
pub(super) fn shortcut_label(s: &Settings) -> String {
    let mut parts = Vec::new();
    if s.modifiers & 1 != 0 {
        parts.push("Ctrl".to_owned());
    }
    if s.modifiers & 2 != 0 {
        parts.push("Shift".to_owned());
    }
    if s.modifiers & 4 != 0 {
        parts.push("Alt".to_owned());
    }
    parts.push(match s.key {
        VK_SPACE => "Space".into(),
        VK_F1..=VK_F24 => format!("F{}", s.key - VK_F1 + 1),
        key => char::from_u32(u32::from(key)).unwrap_or('?').to_string(),
    });
    parts.join(" + ")
}
const PEEK_EXE: &str = "PowerToys.Peek.UI.exe";
const PEEK_PATHS: &[&str] = &[r"WinUI3Apps\PowerToys.Peek.UI.exe", PEEK_EXE];

fn peek_executable(value: &Settings) -> Option<PathBuf> {
    if !value.path.is_empty() {
        let path = PathBuf::from(&value.path);
        return app_discovery::executable(&path, &[PEEK_EXE]).then_some(path);
    }
    let directories = [
        ("ProgramFiles", "PowerToys"),
        ("LOCALAPPDATA", "PowerToys"),
        ("LOCALAPPDATA", r"Programs\PowerToys"),
    ].into_iter().filter_map(|(var, base)| std::env::var_os(var).map(|root| PathBuf::from(root).join(base)));
    app_discovery::in_directories(directories, PEEK_PATHS)
        .or_else(|| app_discovery::registered(&[PEEK_EXE], PEEK_PATHS, |name| {
            name == "powertoys" || name.starts_with("powertoys (") || name.starts_with("powertoys ")
        }))
        .or_else(|| app_discovery::running_executable(&[PEEK_EXE], |path| app_discovery::executable(path, &[PEEK_EXE])))
        .or_else(|| {
            let runner = app_discovery::running_executable(&["PowerToys.exe"], |path| {
                path.parent().is_some_and(|dir| PEEK_PATHS.iter().any(|name| dir.join(name).is_file()))
            })?;
            app_discovery::in_directories([runner.parent()?.to_path_buf()], PEEK_PATHS)
        })
}

type AvailabilityKey = (Provider, String);
thread_local! {
    static AVAILABILITY: RefCell<Option<(AvailabilityKey, Option<String>)>> = const { RefCell::new(None) };
}

fn availability_key(value: &Settings) -> AvailabilityKey {
    (value.provider, value.active_path().to_owned())
}

pub(super) fn availability(value: &Settings) -> Option<String> {
    AVAILABILITY.with(|slot| {
        slot.borrow().as_ref().filter(|(key, _)| *key == availability_key(value))
            .and_then(|(_, label)| label.clone())
    })
}

struct PendingAvailability {
    key: AvailabilityKey,
    revision: u64,
    result: mpsc::Receiver<Option<String>>,
}

#[derive(Default)]
pub(super) struct AvailabilityProbe {
    pending: Option<PendingAvailability>,
    previous: Option<(AvailabilityKey, Instant)>,
    revision: u64,
}

impl AvailabilityProbe {
    pub(super) fn refresh(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.previous = None;
    }

    // Only the settings window polls. A refresh supersedes pending results
    // without starting another scan until the current worker has finished.
    pub(super) fn poll(&mut self, value: Settings) -> bool {
        use mpsc::TryRecvError;

        let key = availability_key(&value);
        let mut changed = false;
        if let Some(pending) = &self.pending {
            let label = match pending.result.try_recv() {
                Ok(label) => label,
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => None,
            };
            if pending.key == key && pending.revision == self.revision {
                changed = availability(&value) != label;
                AVAILABILITY.with(|slot| *slot.borrow_mut() = Some((key.clone(), label)));
                self.previous = Some((key.clone(), Instant::now()));
            }
            self.pending = None;
        }
        if self.previous.as_ref().is_none_or(|(previous, at)| {
            *previous != key || at.elapsed() >= Duration::from_secs(3)
        }) {
            let (sender, result) = mpsc::channel();
            if std::thread::Builder::new().name("preview-discovery".into())
                .spawn(move || { let _ = sender.send(detect_availability(&value)); }).is_ok()
            {
                self.pending = Some(PendingAvailability { key, revision: self.revision, result });
            } else {
                self.previous = Some((key, Instant::now()));
            }
        }
        changed
    }
}

fn detect_availability(value: &Settings) -> Option<String> {
    let path = match value.provider {
        Provider::Peek => {
            if peek_listening().unwrap_or(false) {
                return Some(crate::i18n::text("ui-peek-running").into());
            }
            peek_executable(value)
        }
        Provider::QuickLook => {
            if quicklook::listening() {
                return Some(crate::i18n::text("ui-quicklook-running").into());
            }
            match quicklook::discover(value) {
                Some(quicklook::Launch::Store(_)) => {
                    return Some(crate::i18n::text("ui-quicklook-store").into());
                }
                Some(quicklook::Launch::Executable(path)) => Some(path),
                None => None,
            }
        }
    };
    path.map(|path| app_discovery::display_path(&path))
}

pub(super) fn browse(owner: isize, provider: Provider) -> Result<Option<String>, String> {
    super::executable_picker::browse(
        owner,
        match provider { Provider::Peek => "PowerToys Peek", Provider::QuickLook => "QuickLook" },
        &[provider.executable()],
        "preview-program-picker-failed",
        &crate::i18n::format("ui-select", &[("arg0", provider.executable().into())]),
    )
}

struct Signal(windows_sys::Win32::Foundation::HANDLE);
impl Drop for Signal {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
const PEEK_SHOW: windows_sys::core::PCWSTR = windows_sys::w!("Local\\ShowPeekEvent");
const PEEK_TERMINATE: windows_sys::core::PCWSTR = windows_sys::w!("Local\\TerminatePeekEvent");

fn peek_listening() -> std::io::Result<bool> {
    event_exists(PEEK_SHOW)
}

fn event_exists(name: windows_sys::core::PCWSTR) -> std::io::Result<bool> {
    use windows_sys::Win32::{
        Foundation::ERROR_FILE_NOT_FOUND,
        System::Threading::{EVENT_MODIFY_STATE, OpenEventW},
    };
    let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name) };
    if !event.is_null() {
        drop(Signal(event));
        return Ok(true);
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) {
        Ok(false)
    } else {
        Err(error)
    }
}

fn matches_executable(running: &Path, configured: &Path, canonical: Option<&Path>) -> bool {
    running.as_os_str().eq_ignore_ascii_case(configured.as_os_str())
        || canonical.is_some_and(|path| running.canonicalize().ok().is_some_and(|actual| {
            actual.as_os_str().eq_ignore_ascii_case(path.as_os_str())
        }))
}

struct ResidentPeek {
    process: OwnedHandle,
    _job: Option<OwnedHandle>,
}

thread_local! {
    static RESIDENT_PEEK: RefCell<Option<ResidentPeek>> = const { RefCell::new(None) };
}

fn process_is_running(process: &OwnedHandle) -> bool {
    use windows_sys::Win32::{Foundation::WAIT_TIMEOUT, System::Threading::WaitForSingleObject};
    unsafe { WaitForSingleObject(process.as_raw_handle(), 0) == WAIT_TIMEOUT }
}

fn running_peek(explicit_path: Option<&Path>) -> bool {
    RESIDENT_PEEK.with_borrow_mut(|cached| {
        if cached.as_ref().is_some_and(|peek| process_is_running(&peek.process)) {
            return true;
        }
        let canonical = explicit_path.and_then(|path| path.canonicalize().ok());
        *cached = app_discovery::running_process(PEEK_EXE, |running| {
            explicit_path.is_none_or(|path| matches_executable(running, path, canonical.as_deref()))
        }).map(|process| ResidentPeek { process, _job: None });
        cached.as_ref().is_some_and(|peek| process_is_running(&peek.process))
    })
}

fn own_resident_peek(child: &Child) -> std::io::Result<OwnedHandle> {
    use std::ptr::null;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    let raw = unsafe { CreateJobObjectW(null(), null()) };
    if raw.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if unsafe {
        SetInformationJobObject(raw, JobObjectExtendedLimitInformation,
            (&raw const limits).cast(), size_of_val(&limits) as u32)
    } == 0 || unsafe { AssignProcessToJobObject(raw, child.as_raw_handle()) } == 0
    {
        return Err(std::io::Error::last_os_error());
    }
    Ok(job)
}

fn launch_resident_peek(mut command: Command) -> std::io::Result<()> {
    let mut child = command.spawn()?;
    let job = match own_resident_peek(&child) {
        Ok(job) => job,
        Err(error) => {
            let _ = child.kill();
            return Err(error);
        }
    };
    RESIDENT_PEEK.with_borrow_mut(|cached| {
        *cached = Some(ResidentPeek { process: child.into(), _job: Some(job) });
    });
    Ok(())
}

fn prepare_peek_listener(
    events: [windows_sys::core::PCWSTR; 2],
    process_running: impl FnOnce(bool) -> bool,
    executable: impl FnOnce() -> Option<PathBuf>,
    launch: impl FnOnce(Command) -> std::io::Result<()>,
) -> Result<Vec<Signal>, String> {
    use windows_sys::Win32::System::Threading::CreateEventW;

    let show_exists = event_exists(events[0]).map_err(|error| error.to_string())?;
    // The runner can create these events before it starts any Peek process.
    let running = process_running(show_exists);
    if show_exists && running {
        return Ok(Vec::new());
    }
    // Keep auto-reset events alive until the newly started listener consumes the request.
    let mut signals = Vec::new();
    for name in events {
        let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, name) };
        if handle.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        signals.push(Signal(handle));
    }
    if !running {
        let path = executable()
            .ok_or(crate::i18n::text("ui-peek-not-found-select-powertoys-peek-ui-exe-in-settings"))?;
        // Old and new Peek both wait for ShowPeekEvent when launched with no arguments.
        // New Peek reserves the runner PID option for PowerToys.exe.
        launch(Command::new(path))
            .map_err(|e| crate::i18n::format("ui-could-not-start-peek", &[("e", e.to_string())]))?;
    }
    Ok(signals)
}

fn ensure_running(value: &Settings) -> Result<Vec<Signal>, String> {
    prepare_peek_listener(
        [PEEK_SHOW, PEEK_TERMINATE],
        |show_exists| {
            let explicit = (!show_exists && !value.path.is_empty()).then(|| Path::new(&value.path));
            running_peek(explicit)
        },
        || peek_executable(value),
        launch_resident_peek,
    )
}

pub(super) fn open(owner: isize, identity: &ShellIdentity) -> Result<(), String> {
    let value = settings();
    if !value.enabled {
        return Ok(());
    }
    if value.provider == Provider::QuickLook {
        return open_path(owner, identity);
    }
    let _signals = ensure_running(&value)?;
    luciddesk_shell::peek_desktop_item(windows::Win32::Foundation::HWND(owner as _), identity)
        .map_err(peek_error_message)
}

fn peek_error_message(error: luciddesk_shell::PeekError) -> String {
    use luciddesk_shell::PeekError;
    luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Warn, "pane.peek", "{error}");
    match error {
        PeekError::Unavailable(_) => crate::i18n::text("ui-peek-service-not-running").into(),
        PeekError::SelectionMismatch | PeekError::ForegroundUnavailable =>
            crate::i18n::text("ui-peek-handoff-failed").into(),
        PeekError::TimedOut => crate::i18n::text("ui-peek-did-not-load-selection").into(),
        PeekError::Cancelled => crate::i18n::text("ui-preview-canceled").into(),
        PeekError::Shell(error) => crate::i18n::format(
            "ui-could-not-open-powertoys-peek",
            &[("error", error.to_string())],
        ),
    }
}

struct PreviewRequest {
    owner: isize,
    timer: usize,
    result: mpsc::Receiver<Result<(), String>>,
}

thread_local! {
    static PREVIEW: RefCell<Option<PreviewRequest>> = const { RefCell::new(None) };
}

pub(super) fn open_path(owner: isize, identity: &ShellIdentity) -> Result<(), String> {
    let value = settings();
    if !value.enabled || PREVIEW.with_borrow(Option::is_some) {
        return Ok(());
    }
    let path = match value.provider {
        Provider::QuickLook => PathBuf::from(identity.activation_name()),
        Provider::Peek => identity.file_system_path()
            .ok_or(crate::i18n::text("ui-this-item-has-no-file-path"))?.to_path_buf(),
    };
    start_path_preview(owner, move || match value.provider {
        Provider::QuickLook => quicklook::preview(&value, &path),
        Provider::Peek => {
            let executable = peek_executable(&value)
                .ok_or(crate::i18n::text("ui-peek-not-found-select-powertoys-peek-ui-exe-in-settings"))?;
            std::process::Command::new(executable)
                .arg(path)
                .spawn()
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
    })
}

fn start_path_preview(
    owner: isize,
    work: impl FnOnce() -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};

    unsafe extern "system" fn complete(_: HWND, _: u32, timer: usize, _: u32) {
        let finished = PREVIEW.with(|slot| {
            let mut slot = slot.borrow_mut();
            let request = slot.as_ref().filter(|request| request.timer == timer)?;
            let result = match request.result.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => Err(crate::i18n::text("ui-preview-canceled").into()),
            };
            Some((slot.take().unwrap().owner, result))
        });
        if let Some((owner, result)) = finished {
            unsafe { KillTimer(std::ptr::null_mut(), timer); }
            if let Err(error) = result
                && unsafe { IsWindow(owner as HWND) } != 0
            {
                super::window::error_for(owner as HWND, &error);
            }
        }
    }

    let (sender, result) = mpsc::channel();
    let timer = unsafe { SetTimer(std::ptr::null_mut(), 0, 25, Some(complete)) };
    if timer == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let worker = std::thread::Builder::new().name("file-preview".into()).spawn(move || {
        let _ = sender.send(work());
    });
    if let Err(error) = worker {
        unsafe { KillTimer(std::ptr::null_mut(), timer); }
        return Err(error.to_string());
    }
    PREVIEW.with_borrow_mut(|slot| *slot = Some(PreviewRequest { owner, timer, result }));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_event(prefix: &str, name: &str) -> Vec<u16> {
        format!(r"Local\LucidDesk.Peek.Test.{prefix}.{name}")
            .encode_utf16().chain([0]).collect()
    }

    fn open_fixture_event(name: &[u16], access: u32) -> Signal {
        use windows_sys::Win32::System::Threading::OpenEventW;
        let event = unsafe { OpenEventW(access, 0, name.as_ptr()) };
        assert!(!event.is_null(), "{}", std::io::Error::last_os_error());
        Signal(event)
    }

    #[test]
    #[ignore = "subprocess for the Peek startup and reuse regression test"]
    fn peek_listener_fixture() {
        use windows_sys::Win32::{
            Foundation::WAIT_OBJECT_0,
            System::Threading::{EVENT_MODIFY_STATE, SetEvent, WaitForSingleObject},
        };
        let prefix = std::env::var("LUCIDDESK_TEST_PEEK_EVENT_PREFIX").unwrap();
        let show = open_fixture_event(&fixture_event(&prefix, "Show"), 0x0010_0000);
        let ack = open_fixture_event(&fixture_event(&prefix, "Ack"), EVENT_MODIFY_STATE);
        assert!(event_exists(fixture_event(&prefix, "Terminate").as_ptr()).unwrap());

        for _ in 0..2 {
            assert_eq!(unsafe { WaitForSingleObject(show.0, 5000) }, WAIT_OBJECT_0);
            assert_ne!(unsafe { SetEvent(ack.0) }, 0);
        }
    }

    #[test]
    fn cold_peek_launches_without_arguments_and_the_same_process_handles_two_previews() {
        use std::os::windows::process::CommandExt;
        use std::process::Stdio;
        use windows_sys::Win32::{
            Foundation::WAIT_OBJECT_0,
            System::Threading::{CREATE_NO_WINDOW, CreateEventW, SetEvent, WaitForSingleObject},
        };

        let running = || RESIDENT_PEEK.with_borrow(|cached| {
            cached.as_ref().is_some_and(|peek| process_is_running(&peek.process))
        });
        let cached_process = || RESIDENT_PEEK.with_borrow(|cached| {
            cached.as_ref().unwrap().process.as_raw_handle()
        });
        let create = |name: &[u16]| {
            let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
            assert!(!handle.is_null(), "{}", std::io::Error::last_os_error());
            Signal(handle)
        };
        for preexisting_event in [false, true] {
            let prefix = format!("{}.{}", std::process::id(), preexisting_event);
            let show = fixture_event(&prefix, "Show");
            let terminate = fixture_event(&prefix, "Terminate");
            let ack = create(&fixture_event(&prefix, "Ack"));
            let external_show = preexisting_event.then(|| create(&show));
            let events = [show.as_ptr(), terminate.as_ptr()];
            let cold = prepare_peek_listener(
                events,
                |exists| {
                    assert_eq!(exists, preexisting_event);
                    running()
                },
                || std::env::current_exe().ok(),
                |mut command| {
                    assert_eq!(command.get_args().len(), 0);
                    // These arguments select the test fixture, not the production executable.
                    command.args(["--ignored", "--exact", "pane::peek::tests::peek_listener_fixture"])
                        .env("LUCIDDESK_TEST_PEEK_EVENT_PREFIX", &prefix)
                        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
                        .creation_flags(CREATE_NO_WINDOW);
                    launch_resident_peek(command)
                },
            ).unwrap();
            assert_eq!(cold.len(), 2);
            let signal = || {
                assert_ne!(unsafe { SetEvent(cold[0].0) }, 0);
                assert_eq!(unsafe { WaitForSingleObject(ack.0, 5000) }, WAIT_OBJECT_0);
            };
            let first_process = cached_process();
            signal();

            let reused = prepare_peek_listener(
                events,
                |exists| exists && running(),
                || panic!("reuse must not resolve an executable"),
                |_| panic!("reuse must not spawn another process"),
            ).unwrap();
            assert!(reused.is_empty());
            assert_eq!(cached_process(), first_process);
            signal();
            assert_eq!(unsafe { WaitForSingleObject(first_process, 5000) }, WAIT_OBJECT_0);
            RESIDENT_PEEK.with_borrow_mut(|cached| { cached.take(); });
            drop(external_show);
        }
    }

    #[test]
    #[ignore = "requires a running PowerToys Peek resident in the current Windows session"]
    fn live_peek_reuses_the_current_process() {
        assert!(peek_listening().unwrap());
        assert!(running_peek(None), "PowerToys Peek must already be running");
        let before = RESIDENT_PEEK.with_borrow(|cached| {
            cached.as_ref().unwrap().process.as_raw_handle()
        });
        assert!(ensure_running(&Settings::default()).unwrap().is_empty());
        RESIDENT_PEEK.with_borrow(|cached| {
            let resident = cached.as_ref().unwrap();
            assert_eq!(resident.process.as_raw_handle(), before);
            assert!(resident._job.is_none(), "the resident must remain owned by PowerToys");
            assert!(process_is_running(&resident.process));
        });
    }

    #[test]
    fn peek_process_identity_handles_mixed_path_separators() {
        let fixture = tempfile::tempdir().unwrap();
        let exe = fixture.path().join(PEEK_EXE);
        std::fs::write(&exe, []).unwrap();
        let configured = PathBuf::from(exe.to_string_lossy().replace('\\', "/"));
        let canonical = configured.canonicalize().unwrap();
        assert!(matches_executable(&exe, &configured, Some(&canonical)));
    }

    #[test]
    fn executable_availability_tracks_configured_path() {
        let dir = std::env::temp_dir().join(format!(
            "luciddesk-availability-PowerToys.Peek.UI.exe-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("PowerToys.Peek.UI.exe");
        let value = Settings {
            path: path.to_string_lossy().into_owned(),
            ..Default::default()
        };
        assert!(peek_executable(&value).is_none());
        std::fs::write(&path, b"availability fixture").unwrap();
        assert_eq!(peek_executable(&value), Some(path.clone()));
        std::fs::remove_file(&path).unwrap();
        assert!(peek_executable(&value).is_none());
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn quicklook_keeps_namespace_parsing_names() {
        let item = ShellIdentity::Namespace {
            parsing_name: "::{645FF040-5081-101B-9F08-00AA002F954E}".into(),
        };
        let path = PathBuf::from(item.activation_name());
        assert_eq!(
            path.to_str().unwrap(),
            "::{645FF040-5081-101B-9F08-00AA002F954E}"
        );
    }
    #[test]
    #[ignore = "requires running QuickLook on the interactive desktop"]
    fn live_quicklook_recycle_bin_preview() {
        let store = WorkspaceStore::open_in_memory().unwrap();
        save(
            &store,
            Settings {
                enabled: true,
                provider: Provider::QuickLook,
                ..Default::default()
            },
        )
        .unwrap();
        let item = ShellIdentity::Namespace {
            parsing_name: "::{645FF040-5081-101B-9F08-00AA002F954E}".into(),
        };
        let result = quicklook::preview(&settings(), Path::new(item.activation_name()));
        save(&store, Default::default()).unwrap();
        result.unwrap();
    }
    #[test]
    fn explicit_refresh_restarts_a_probe_with_the_same_automatic_settings() {
        let value = Settings { provider: Provider::QuickLook, ..Default::default() };
        let key = availability_key(&value);
        let (send, result) = mpsc::channel();
        let mut probe = AvailabilityProbe {
            pending: Some(PendingAvailability { key: key.clone(), revision: 0, result }),
            previous: Some((key.clone(), Instant::now())),
            revision: 0,
        };
        probe.refresh();
        assert!(!probe.poll(value.clone()));
        assert_eq!(probe.pending.as_ref().unwrap().revision, 0);

        send.send(Some("stale result".into())).unwrap();
        assert!(!probe.poll(value.clone()));
        assert_eq!(availability(&value), None);
        let pending = probe.pending.unwrap();
        assert_eq!(pending.key, key);
        assert_eq!(pending.revision, 1);
    }

    #[test]
    fn unavailable_provider_does_not_clear_the_enabled_preference() {
        let store = WorkspaceStore::open_in_memory().unwrap();
        let mut value = Settings {
            enabled: true,
            provider: Provider::QuickLook,
            quicklook_path: "Z:/missing/QuickLook.exe".into(),
            ..Default::default()
        };
        save(&store, value.clone()).unwrap();
        load(&store).unwrap();
        assert_eq!(settings(), value);
        assert!(matches(VK_SPACE, &Modifiers::default(), false));
        value.key = 0x50;
        save(&store, value.clone()).unwrap();
        load(&store).unwrap();
        assert_eq!(settings(), value);
    }

    #[test]
    fn preview_preferences_preserve_both_provider_paths() {
        assert!(decode("1\n32\n0\nC:/Peek.exe").is_none());
        let mut value = decode("v2\n1\n32\n0\nPeek\nC:/Peek.exe\n").unwrap();
        assert_eq!(value.provider, Provider::Peek);
        value.provider = Provider::QuickLook;
        value.set_path("C:/QuickLook.exe".into());
        assert_eq!(value.path, "C:/Peek.exe");
        assert_eq!(decode(&encode(&value)), Some(value));
    }
    #[test]
    #[ignore = "requires running QuickLook on the interactive desktop"]
    fn live_quicklook_path_preview() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../README.md");
        assert!(quicklook::listening());
        let value = Settings { provider: Provider::QuickLook, ..Default::default() };
        quicklook::preview(&value, &path.canonicalize().unwrap()).unwrap();
    }
    #[test]
    fn preferences_round_trip_and_shortcut_conflicts() {
        let store = WorkspaceStore::open_in_memory().unwrap();
        let value = Settings {
            enabled: false,
            provider: Provider::QuickLook,
            quicklook_path: "C:/QuickLook/QuickLook.exe".into(),
            path: "C:\\应用\\PowerToys.Peek.UI.exe".into(),
            key: 0x50,
            modifiers: 3,
        };
        save(&store, value.clone()).unwrap();
        load(&store).unwrap();
        assert_eq!(settings(), value);
        assert!(!matches(
            0x50,
            &Modifiers {
                ctrl: true,
                shift: true,
                ..Modifiers::default()
            },
            false
        ));
        assert!(valid_shortcut(VK_SPACE, 0));
        assert!(!valid_shortcut(VK_SPACE, 1));
        assert!(!valid_shortcut(0x43, 1));
        assert!(!valid_shortcut(VK_F4, 4));
        assert!(decode("broken").is_none());
        let fixture = tempfile::tempdir().unwrap();
        let executable = fixture.path().join("PowerToys.Peek.UI.exe");
        std::fs::write(&executable, []).unwrap();
        save(
            &store,
            Settings {
                enabled: true,
                path: executable.to_string_lossy().into_owned(),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(matches(VK_SPACE, &Modifiers::default(), false));
        assert!(!matches(VK_SPACE, &Modifiers::default(), true));
    }
}
