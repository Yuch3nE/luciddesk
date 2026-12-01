//! Use the resident Peek Shell entry point for files and virtual desktop items.
mod quicklook;

use super::{app_discovery, keyboard::{self, Modifiers}};
use luciddesk_core::ShellIdentity;
use luciddesk_storage::WorkspaceStore;
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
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
        Provider::Peek => peek_executable(value),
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
fn ensure_running(path: &std::path::Path) -> Result<Vec<Signal>, String> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::{ProcessStatus::EnumProcesses, Threading::*},
    };
    let mut ids = vec![0u32; 65536];
    let mut bytes = 0;
    if unsafe { EnumProcesses(ids.as_mut_ptr(), (ids.len() * 4) as u32, &raw mut bytes) } == 0 {
        return Err(crate::i18n::text("ui-could-not-inspect-peek-process").into());
    }
    for id in &ids[..bytes as usize / 4] {
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, *id);
            if process.is_null() {
                continue;
            }
            let mut name = [0u16; 32768];
            let mut length = name.len() as u32;
            let ok = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &raw mut length);
            CloseHandle(process);
            if ok != 0
                && String::from_utf16_lossy(&name[..length as usize])
                    .eq_ignore_ascii_case(&path.to_string_lossy())
            {
                return Ok(Vec::new());
            }
        }
    }
    // Keep auto-reset events alive until the newly started listener consumes the request.
    let mut signals = Vec::new();
    for name in [
        windows_sys::w!("Local\\ShowPeekEvent"),
        windows_sys::w!("Local\\TerminatePeekEvent"),
    ] {
        let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, name) };
        if handle.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        signals.push(Signal(handle));
    }
    std::process::Command::new(path)
        .arg(std::process::id().to_string())
        .spawn()
        .map_err(|e| crate::i18n::format("ui-could-not-start-peek", &[("e", format!("{}", e))]))?;
    Ok(signals)
}

pub(super) fn open(owner: isize, identity: &ShellIdentity) -> Result<(), String> {
    let value = settings();
    if !value.enabled {
        return Ok(());
    }
    if value.provider == Provider::QuickLook {
        return open_path(owner, identity);
    }
    let path = peek_executable(&value)
        .ok_or(crate::i18n::text("ui-peek-not-found-select-powertoys-peek-ui-exe-in-settings"))?;
    let _signals = ensure_running(&path)?;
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
