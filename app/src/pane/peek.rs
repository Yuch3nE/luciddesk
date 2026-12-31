//! Preview desktop items through a running PowerToys Peek or QuickLook service.
mod process_mode;
pub(super) mod worker;
mod quicklook;
mod version;

use super::{app_discovery, availability::Probe, keyboard::{self, Modifiers}, wake::Wake};
use luciddesk_core::ShellIdentity;
use luciddesk_storage::WorkspaceStore;
use std::{
    cell::RefCell,
    os::windows::io::{AsRawHandle, OwnedHandle},
    path::PathBuf,
    rc::Rc,
    sync::atomic::Ordering,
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
    pub fn start_hint(self) -> &'static str {
        match self {
            Self::Peek => crate::i18n::text("ui-peek-service-not-running"),
            Self::QuickLook => crate::i18n::text("ui-quicklook-service-not-running"),
        }
    }
    pub fn running_label(self) -> &'static str {
        match self {
            Self::Peek => crate::i18n::text("ui-peek-running"),
            Self::QuickLook => crate::i18n::text("ui-quicklook-running"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Settings {
    pub enabled: bool,
    pub provider: Provider,
    pub key: u16,
    pub modifiers: u8,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: Provider::Peek,
            key: VK_SPACE,
            modifiers: 0,
        }
    }
}
thread_local! { static SETTINGS: RefCell<Settings> = RefCell::new(Settings::default()); }
pub(super) fn settings() -> Settings {
    SETTINGS.with(|s| *s.borrow())
}
fn encode(s: &Settings) -> String {
    format!(
        "v3\n{}\n{}\n{}\n{}",
        u8::from(s.enabled),
        s.key,
        s.modifiers,
        s.provider.name(),
    )
}
fn decode(raw: &str) -> Option<Settings> {
    // The final v2 field still contains both retired executable paths.
    let fields: Vec<_> = raw.splitn(6, '\n').collect();
    let (enabled, key, modifiers, provider) = match fields.as_slice() {
        ["v3", enabled @ ("0" | "1"), key, modifiers, provider]
        | ["v2", enabled @ ("0" | "1"), key, modifiers, provider, _] => {
            (
                *enabled == "1",
                key.parse().ok()?,
                modifiers.parse().ok()?,
                *provider,
            )
        }
        _ => return None,
    };
    let provider = match provider {
        "Peek" => Provider::Peek,
        "QuickLook" => Provider::QuickLook,
        _ => return None,
    };
    base_shortcut(key, modifiers).then_some(Settings {
        enabled,
        key,
        modifiers,
        provider,
    })
}
pub(super) fn load(store: &WorkspaceStore) -> Result<(), String> {
    let mut value = store
        .preference("peek")
        .map_err(|e| e.to_string())?
        .and_then(|raw| decode(&raw))
        .unwrap_or_default();
    // Legacy settings allowed shortcuts reserved by search or global reveal.
    // Keep the provider and avoid modifying the user's file during startup.
    if !available_shortcut(store, value) {
        value.key = VK_SPACE;
        value.modifiers = 0;
    }
    apply(value);
    Ok(())
}

fn apply(value: Settings) {
    let previous = SETTINGS.with_borrow_mut(|s| std::mem::replace(s, value));
    if !value.enabled || previous.provider != value.provider {
        worker::cancel();
    }
}

fn available_shortcut(store: &WorkspaceStore, value: Settings) -> bool {
    valid_shortcut(value.key, value.modifiers) && !(super::show_hotkey::enabled(store)
        && super::show_hotkey::settings(store) == super::show_hotkey::Shortcut {
            key: value.key, modifiers: value.modifiers,
        })
}

pub(super) fn conflict_error() -> String {
    crate::i18n::text("ui-shortcut-conflicts-or-is-unsupported-use-letters-digits-function-key").into()
}

pub(super) fn save(store: &WorkspaceStore, value: Settings) -> Result<(), String> {
    if value.enabled && !available_shortcut(store, value) {
        return Err(conflict_error());
    }
    store
        .save_preference("peek", &encode(&value))
        .map_err(|e| e.to_string())?;
    apply(value);
    Ok(())
}
pub(super) fn modifier_bits(m: &Modifiers) -> u8 {
    u8::from(m.ctrl)
        | (u8::from(m.shift) << 1)
        | (u8::from(m.alt) << 2)
        | (u8::from(m.windows) << 3)
}
pub(super) fn valid_shortcut(key: u16, bits: u8) -> bool {
    // Both pane types own F5. The result list additionally owns Ctrl+L,
    // Ctrl+A, copy (including copy path) and cut.
    base_shortcut(key, bits) && key != VK_F5
        && !(bits & 1 != 0 && matches!(key, 0x4c | 0x41 | 0x43 | 0x58))
}

pub(super) fn base_shortcut(key: u16, bits: u8) -> bool {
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
        VK_SPACE => crate::i18n::text("key-space").into(),
        VK_F1..=VK_F24 => format!("F{}", s.key - VK_F1 + 1),
        key => char::from_u32(u32::from(key)).unwrap_or('?').to_string(),
    });
    parts.join(" + ")
}
const PEEK_EXE: &str = "PowerToys.Peek.UI.exe";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Availability {
    Ready,
    NotRunning,
    ServiceUnavailable,
    Unverified,
}

impl Availability {
    pub(super) fn message(self, provider: Provider) -> &'static str {
        match self {
            Self::Ready => provider.running_label(),
            Self::NotRunning => provider.start_hint(),
            Self::Unverified => crate::i18n::text("ui-could-not-inspect-peek-process"),
            Self::ServiceUnavailable => crate::i18n::text("ui-quicklook-preview-service-unavailable"),
        }
    }
}

thread_local! {
    static AVAILABILITY: RefCell<Probe<Provider, (Availability, Option<String>)>> = RefCell::default();
}

pub(super) fn cached_availability(provider: Provider) -> Option<Availability> {
    AVAILABILITY.with_borrow(|probe| probe.result(&provider).map(|(status, _)| *status))
}

pub(super) fn cached_version(provider: Provider) -> Option<String> {
    AVAILABILITY.with_borrow(|probe| probe.result(&provider).and_then(|(_, version)| version.clone()))
}

pub(super) fn refresh_availability() {
    AVAILABILITY.with_borrow_mut(Probe::refresh);
}

#[cfg(test)]
pub(super) fn has_availability_worker() -> bool {
    AVAILABILITY.with_borrow(Probe::has_worker)
}

pub(super) fn stop_availability_worker() {
    AVAILABILITY.with_borrow_mut(Probe::stop_worker);
}

pub(super) fn poll_availability(provider: Provider, wake: &Wake, interval: Duration) -> (bool, Option<Duration>) {
    AVAILABILITY.with_borrow_mut(|probe| {
        let ready = matches!(probe.result(&provider), Some((Availability::Ready, _)));
        let changed = probe.poll(provider, interval, wake, move |provider, publish| {
            let status = provider_availability(provider);
            if status != Availability::Ready { return (status, None); }
            // Keep the current version visible during a routine recheck.
            if !ready { publish((status, None)); }
            (status, version::running(provider))
        });
        (changed, probe.next_poll_in(interval))
    })
}

pub(super) fn check_provider(next: Settings) -> Result<(), String> {
    let previous = settings();
    if next.enabled && (!previous.enabled || previous.provider != next.provider) {
        let status = provider_availability(next.provider);
        if status != Availability::Ready {
            return Err(status.message(next.provider).into());
        }
    }
    Ok(())
}

pub(super) fn provider_availability(provider: Provider) -> Availability {
    #[cfg(test)]
    if let Some(availability) = TEST_AVAILABILITY.with(std::cell::Cell::get) {
        return availability;
    }
    match provider {
        Provider::Peek => match peek_listening().map(runner_path) {
            Ok(Ok(_)) => Availability::Ready,
            Ok(Err(RunnerUnavailable::Missing)) => Availability::NotRunning,
            _ => Availability::Unverified,
        },
        Provider::QuickLook => quicklook::availability(),
    }
}

#[cfg(test)]
thread_local! {
    static TEST_AVAILABILITY: std::cell::Cell<Option<Availability>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(super) fn provider_availability_for_test(availability: Availability) -> impl Drop {
    let previous = TEST_AVAILABILITY.with(|slot| slot.replace(Some(availability)));
    std::mem::DropGuard::new(previous, |value| TEST_AVAILABILITY.with(|slot| slot.set(value)))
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

struct RunnerPeek {
    process: OwnedHandle,
    path: PathBuf,
    version: Option<String>,
}

thread_local! {
    static RUNNER_PEEK: RefCell<Option<RunnerPeek>> = const { RefCell::new(None) };
}

fn process_is_running(process: &OwnedHandle) -> bool {
    use windows_sys::Win32::{Foundation::WAIT_TIMEOUT, System::Threading::WaitForSingleObject};
    unsafe { WaitForSingleObject(process.as_raw_handle(), 0) == WAIT_TIMEOUT }
}

#[derive(Debug, PartialEq, Eq)]
enum RunnerUnavailable {
    Missing,
    Unverified,
}

fn runner_path(show_exists: bool) -> Result<PathBuf, RunnerUnavailable> {
    RUNNER_PEEK.with_borrow_mut(|cached| {
        if cached.as_ref().is_some_and(|peek| !process_is_running(&peek.process)) {
            *cached = None;
        }
        if !show_exists {
            return Err(RunnerUnavailable::Missing);
        }
        if let Some(peek) = cached.as_ref() {
            return Ok(peek.path.clone());
        }
        let mut unverified = false;
        let resident = app_discovery::running_process(PEEK_EXE, |process| {
            if !process_is_running(process) {
                return false;
            }
            let mode = process_mode::is_runner_peek(process);
            unverified |= mode.is_none();
            mode == Some(true)
        });
        match resident {
            app_discovery::RunningProcess::Found(path, process) => {
                *cached = Some(RunnerPeek { process, path: path.clone(), version: None });
                Ok(path)
            }
            app_discovery::RunningProcess::Missing if !unverified => Err(RunnerUnavailable::Missing),
            app_discovery::RunningProcess::Missing | app_discovery::RunningProcess::Unverified =>
                Err(RunnerUnavailable::Unverified),
        }
    })
}

fn require_peek() -> Result<PathBuf, String> {
    let show_exists = peek_listening().map_err(|error| error.to_string())?;
    runner_path(show_exists).map_err(|error| match error {
        RunnerUnavailable::Missing => Provider::Peek.start_hint().into(),
        RunnerUnavailable::Unverified => crate::i18n::text("ui-could-not-inspect-peek-process").into(),
    })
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
    if super::hybrid::desktop_preview_busy(&state.borrow()) {
        return Ok(());
    }
    if value.provider == Provider::QuickLook || identity.file_system_path().is_some() {
        return open_path(owner, identity);
    }

    // Only virtual Shell items need Explorer selection and foreground handoff.
    worker::cancel();
    require_peek()?;
    super::hybrid::with_desktop_preview(state, || {
        luciddesk_shell::peek_desktop_item_with_check(
            windows::Win32::Foundation::HWND(owner as _),
            identity,
            || require_peek().map(|_| ()).map_err(luciddesk_shell::PeekError::Provider),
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

pub(super) fn open_path(owner: isize, identity: &ShellIdentity) -> Result<(), String> {
    let value = settings();
    if !value.enabled {
        return Ok(());
    }
    let path = match value.provider {
        Provider::QuickLook => PathBuf::from(identity.activation_name()),
        Provider::Peek => identity.file_system_path()
            .ok_or(crate::i18n::text("ui-this-item-has-no-file-path"))?.to_path_buf(),
    };
    worker::start(owner, move |cancelled| match value.provider {
        Provider::QuickLook => quicklook::preview(&path, cancelled),
        Provider::Peek => {
            let executable = require_peek()?;
            if cancelled.load(Ordering::Acquire) { return Ok(()); }
            std::process::Command::new(executable)
                .arg(path)
                .spawn()
                .map(|_| ())
                .map_err(|error| error.to_string())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a PowerToys-managed Peek in the current Windows session"]
    fn live_peek_reuses_the_current_process() {
        let path = require_peek().unwrap();
        let before = RUNNER_PEEK.with_borrow(|cached| cached.as_ref().unwrap().process.as_raw_handle());
        assert_eq!(require_peek().unwrap(), path);
        RUNNER_PEEK.with_borrow(|cached| {
            let runner = cached.as_ref().unwrap();
            assert_eq!(runner.process.as_raw_handle(), before);
            assert!(process_is_running(&runner.process));
            assert_eq!(process_mode::is_runner_peek(&runner.process), Some(true));
        });
    }

    #[test]
    fn a_cached_peek_process_requires_its_listener() {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
        let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, std::process::id()) };
        assert!(!process.is_null());
        let path = PathBuf::from(r"C:\PowerToys\PowerToys.Peek.UI.exe");
        RUNNER_PEEK.with_borrow_mut(|cached| *cached = Some(RunnerPeek {
            process: unsafe { OwnedHandle::from_raw_handle(process) },
            path: path.clone(),
            version: None,
        }));
        assert_eq!(runner_path(false), Err(RunnerUnavailable::Missing));
        assert_eq!(runner_path(true), Ok(path));
        RUNNER_PEEK.with_borrow_mut(|cached| { cached.take(); });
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
        let result = quicklook::preview(std::path::Path::new(item.activation_name()), &Default::default());
        save(&store, Default::default()).unwrap();
        result.unwrap();
    }
    #[test]
    fn enabled_preview_preferences_reload_with_updated_shortcut() {
        let store = WorkspaceStore::open_in_memory().unwrap();
        let mut value = Settings {
            enabled: true,
            provider: Provider::QuickLook,
            ..Default::default()
        };
        save(&store, value).unwrap();
        load(&store).unwrap();
        assert_eq!(settings(), value);
        assert!(matches(VK_SPACE, &Modifiers::default(), false));
        value.key = 0x50;
        save(&store, value).unwrap();
        load(&store).unwrap();
        assert_eq!(settings(), value);
    }

    #[test]
    fn legacy_preview_preferences_keep_enabled_provider_and_shortcut() {
        assert!(decode("1\n32\n0\nC:/Peek.exe").is_none());
        let value = decode("v2\n1\n80\n3\nQuickLook\nC:/Peek.exe\nC:/QuickLook.exe").unwrap();
        assert_eq!(
            value,
            Settings {
                enabled: true,
                provider: Provider::QuickLook,
                key: 0x50,
                modifiers: 3,
            }
        );
        assert_eq!(encode(&value), "v3\n1\n80\n3\nQuickLook");
    }
    #[test]
    #[ignore = "requires running QuickLook on the interactive desktop"]
    fn live_quicklook_path_preview() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../README.md");
        assert_eq!(quicklook::availability(), Availability::Ready);
        quicklook::preview(&path.canonicalize().unwrap(), &Default::default()).unwrap();
    }
    #[test]
    fn unavailable_provider_does_not_replace_an_enabled_provider() {
        let current = Settings { enabled: true, provider: Provider::QuickLook, ..Default::default() };
        apply(current);
        let _offline = provider_availability_for_test(Availability::NotRunning);
        let next = Settings { provider: Provider::Peek, ..current };
        assert!(check_provider(next).is_err());
        assert_eq!(settings(), current);
        assert!(check_provider(Settings { enabled: false, ..next }).is_ok());
        assert!(check_provider(current).is_ok());
    }

    #[test]
    fn preview_and_reveal_shortcuts_are_checked_in_both_directions() {
        use super::super::show_hotkey;
        let store = WorkspaceStore::open_in_memory().unwrap();
        let reveal = show_hotkey::default_shortcut();
        let preview = Settings {
            enabled: true, provider: Provider::QuickLook, key: reveal.key, modifiers: reveal.modifiers
        };
        save(&store, preview).unwrap();
        assert!(show_hotkey::set_enabled(&store, true).is_err());
        assert!(!show_hotkey::enabled(&store));
        assert!(show_hotkey::save(&store, reveal).is_err());
        save(&store, Settings { key: VK_SPACE, modifiers: 0, ..preview }).unwrap();
        show_hotkey::set_enabled(&store, true).unwrap();
        assert!(save(&store, preview).is_err());
        assert_eq!(settings().key, VK_SPACE);
        store.save_preference("peek", &encode(&preview)).unwrap();
        load(&store).unwrap();
        assert_eq!(settings().key, VK_SPACE);
        assert_eq!(settings().provider, Provider::QuickLook);
        assert_eq!(store.preference("peek").unwrap(), Some(encode(&preview)));
    }

    #[test]
    fn search_commands_remain_available_with_preview_enabled() {
        assert!(valid_shortcut(0x50, 4));
        for (key, bits) in [(0x4c, 1), (0x43, 3), (0x41, 3), (0x58, 3), (VK_F5, 1)] {
            assert!(!valid_shortcut(key, bits));
        }
    }

    #[test]
    fn preferences_round_trip_and_shortcut_conflicts() {
        let store = WorkspaceStore::open_in_memory().unwrap();
        let value = Settings {
            enabled: false,
            provider: Provider::QuickLook,
            key: 0x50,
            modifiers: 3,
        };
        save(&store, value).unwrap();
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
        save(
            &store,
            Settings {
                enabled: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(matches(VK_SPACE, &Modifiers::default(), false));
        assert!(!matches(VK_SPACE, &Modifiers::default(), true));
    }
}
