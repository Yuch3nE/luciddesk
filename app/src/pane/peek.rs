//! Preview desktop items through Peek, preferring the PowerToys-managed listener.
mod process_mode;
mod quicklook;
mod resident;

use super::{app_discovery, availability::Probe, keyboard::{self, Modifiers}};
use luciddesk_core::ShellIdentity;
use luciddesk_storage::WorkspaceStore;
use std::{
    cell::RefCell,
    os::windows::io::{AsRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc,
    time::Duration,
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

#[derive(PartialEq)]
enum Installation {
    Executable(PathBuf),
    QuickLookStore,
}

#[derive(Default)]
struct AvailabilityProbes {
    running: Probe<AvailabilityKey, bool>,
    installed: Probe<AvailabilityKey, Option<Installation>>,
}

pub(super) enum Availability {
    Detecting,
    Missing,
    Ready(String),
}

thread_local! {
    static AVAILABILITY: RefCell<AvailabilityProbes> = RefCell::new(AvailabilityProbes::default());
}

fn availability_key(value: &Settings) -> AvailabilityKey {
    (value.provider, value.active_path().to_owned())
}

pub(super) fn availability(value: &Settings) -> Availability {
    let key = availability_key(value);
    AVAILABILITY.with_borrow(|probes| {
        if probes.running.result(&key) == Some(&true) {
            let label = match value.provider {
                Provider::Peek => "ui-peek-running",
                Provider::QuickLook => "ui-quicklook-running",
            };
            return Availability::Ready(crate::i18n::text(label).into());
        }
        match probes.installed.result(&key) {
            Some(Some(Installation::Executable(path))) => Availability::Ready(app_discovery::display_path(path)),
            Some(Some(Installation::QuickLookStore)) => Availability::Ready(crate::i18n::text("ui-quicklook-store").into()),
            Some(None) if probes.running.result(&key).is_some() => Availability::Missing,
            _ => Availability::Detecting,
        }
    })
}

pub(super) fn refresh_availability(include_installation: bool) {
    AVAILABILITY.with_borrow_mut(|probes| {
        probes.running.refresh();
        if include_installation {
            probes.installed.refresh();
        }
    });
}

pub(super) fn poll_availability(value: Settings) -> bool {
    let key = availability_key(&value);
    let running = value.clone();
    AVAILABILITY.with_borrow_mut(|probes| {
        let running_changed = probes.running.poll(key.clone(), Duration::from_secs(10), move |_| detect_running(&running));
        let installed_changed = probes.installed.poll(key, Duration::from_secs(60), move |_| detect_installation(&value));
        running_changed || installed_changed
    })
}

fn detect_running(value: &Settings) -> bool {
    match value.provider {
        Provider::Peek => peek_listening().unwrap_or(false)
            && runner_status(true, configured_peek_path(value), None) == RunnerStatus::Matching,
        Provider::QuickLook => quicklook::listening(),
    }
}

fn detect_installation(value: &Settings) -> Option<Installation> {
    match value.provider {
        Provider::Peek => peek_executable(value).map(Installation::Executable),
        Provider::QuickLook => match quicklook::discover(value)? {
            quicklook::Launch::Store(_) => Some(Installation::QuickLookStore),
            quicklook::Launch::Executable(path) => Some(Installation::Executable(path)),
        },
    }
}

pub(super) fn provider_available(value: &Settings) -> bool {
    detect_running(value) || detect_installation(value).is_some()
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

const SHOW_EVENT: windows_sys::core::PCWSTR = windows_sys::w!("Local\\ShowPeekEvent");

fn peek_listening() -> std::io::Result<bool> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND},
        System::Threading::{EVENT_MODIFY_STATE, OpenEventW},
    };
    let event = unsafe {
        OpenEventW(EVENT_MODIFY_STATE, 0, SHOW_EVENT)
    };
    if !event.is_null() {
        unsafe { CloseHandle(event) };
        return Ok(true);
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) {
        Ok(false)
    } else {
        Err(error)
    }
}

fn matches_executable(running: &Path, configured: &Path) -> bool {
    running.as_os_str().eq_ignore_ascii_case(configured.as_os_str())
        || configured.canonicalize().ok().is_some_and(|path| {
            running.canonicalize().ok().is_some_and(|actual| {
                actual.as_os_str().eq_ignore_ascii_case(path.as_os_str())
            })
        })
}

struct RunnerPeek {
    process: OwnedHandle,
    path: PathBuf,
}

thread_local! {
    static RUNNER_PEEK: RefCell<Option<RunnerPeek>> = const { RefCell::new(None) };
}

fn process_is_running(process: &OwnedHandle) -> bool {
    use windows_sys::Win32::{Foundation::WAIT_TIMEOUT, System::Threading::WaitForSingleObject};
    unsafe { WaitForSingleObject(process.as_raw_handle(), 0) == WAIT_TIMEOUT }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunnerStatus {
    Missing,
    Matching,
    DifferentPath,
    Unverified,
}

fn configured_peek_path(value: &Settings) -> Option<&Path> {
    (!value.path.is_empty()).then(|| Path::new(&value.path))
}

fn runner_status(
    show_exists: bool,
    explicit_path: Option<&Path>,
    excluded_pid: Option<u32>,
) -> RunnerStatus {
    RUNNER_PEEK.with_borrow_mut(|cached| {
        if cached.as_ref().is_some_and(|peek| !process_is_running(&peek.process)) {
            *cached = None;
        }
        if !show_exists {
            return RunnerStatus::Missing;
        }
        if let Some(peek) = cached.as_ref() {
            return runner_path_status(&peek.path, explicit_path);
        }
        let mut unverified = false;
        let resident = app_discovery::running_process(PEEK_EXE, excluded_pid, |_, process| {
            if !process_is_running(process) {
                return false;
            }
            let mode = process_mode::is_runner_peek(process);
            unverified |= mode.is_none();
            mode == Some(true)
        });
        match resident {
            app_discovery::RunningProcess::Found(path, process) => {
                let status = runner_path_status(&path, explicit_path);
                *cached = Some(RunnerPeek { process, path });
                status
            }
            app_discovery::RunningProcess::Missing if !unverified => RunnerStatus::Missing,
            app_discovery::RunningProcess::Missing | app_discovery::RunningProcess::Unverified => RunnerStatus::Unverified,
        }
    })
}

fn runner_path_status(running: &Path, explicit: Option<&Path>) -> RunnerStatus {
    if explicit.is_none_or(|path| matches_executable(running, path)) {
        RunnerStatus::Matching
    } else {
        RunnerStatus::DifferentPath
    }
}

pub(super) fn open_desktop(
    state: &Rc<RefCell<super::PaneApp>>,
    owner: isize,
    identity: &ShellIdentity,
) -> Result<(), String> {
    let value = settings();
    if !value.enabled {
        return Ok(());
    }
    if value.provider == Provider::QuickLook {
        return open_path(owner, identity);
    }

    super::hybrid::with_desktop_preview(state, || {
        resident::prepare(&value)?;
        luciddesk_shell::peek_desktop_item_with_check(
            windows::Win32::Foundation::HWND(owner as _),
            identity,
            || resident::confirm(&value).map_err(luciddesk_shell::PeekError::Provider),
        ).map_err(peek_error_message)
    })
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
        PeekError::Provider(error) => error,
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

    #[test]
    #[ignore = "requires a PowerToys-managed Peek in the current Windows session"]
    fn live_peek_reuses_the_current_process() {
        let show_exists = peek_listening().unwrap();
        assert!(show_exists);
        assert_eq!(runner_status(show_exists, None, None), RunnerStatus::Matching);
        let before = RUNNER_PEEK.with_borrow(|cached| {
            cached.as_ref().unwrap().process.as_raw_handle()
        });
        resident::prepare(&Settings::default()).unwrap();
        assert_eq!(runner_status(show_exists, None, None), RunnerStatus::Matching);
        RUNNER_PEEK.with_borrow(|cached| {
            let runner = cached.as_ref().unwrap();
            assert_eq!(runner.process.as_raw_handle(), before);
            assert!(process_is_running(&runner.process));
            assert_eq!(process_mode::is_runner_peek(&runner.process), Some(true));
        });
    }

    #[test]
    fn cached_runner_checks_the_event_and_configured_path() {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
        let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, std::process::id()) };
        assert!(!process.is_null());
        let path = PathBuf::from(r"C:\PowerToys\PowerToys.Peek.UI.exe");
        RUNNER_PEEK.with_borrow_mut(|cached| *cached = Some(RunnerPeek {
            process: unsafe { OwnedHandle::from_raw_handle(process) },
            path: path.clone(),
        }));
        assert_eq!(runner_status(false, Some(&path), None), RunnerStatus::Missing);
        assert_eq!(runner_status(true, Some(&path), None), RunnerStatus::Matching);
        assert_eq!(
            runner_status(true, Some(Path::new(r"D:\PowerToys\PowerToys.Peek.UI.exe")), None),
            RunnerStatus::DifferentPath,
        );
        RUNNER_PEEK.with_borrow_mut(|cached| { cached.take(); });
    }

    #[test]
    fn peek_process_identity_handles_mixed_path_separators() {
        let fixture = tempfile::tempdir().unwrap();
        let exe = fixture.path().join(PEEK_EXE);
        std::fs::write(&exe, []).unwrap();
        let configured = PathBuf::from(exe.to_string_lossy().replace('\\', "/"));
        assert!(matches_executable(&exe, &configured));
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
