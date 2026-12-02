//! Current-user login startup; MSIX uses StartupTask, ordinary builds use Run.
//! StartupApproved is an undocumented, read-only hint.
use std::{
    borrow::Cow,
    path::{Path, PathBuf},
    sync::mpsc,
};
use windows::ApplicationModel::{
    Activation::ActivationKind, AppInstance, StartupTask, StartupTaskState,
};
use windows::Win32::System::WinRT::{
    RO_INIT_MULTITHREADED, RO_INIT_SINGLETHREADED, RO_INIT_TYPE, RoInitialize, RoUninitialize,
};
use windows_registry::{CURRENT_USER, Key};
use windows_sys::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NAME: &str = "LucidDesk";
const TASK_ID: &str = "LucidDeskStartup";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Off,
    Enabled,
    DisabledByWindows,
    Unknown,
    OtherLocation,
    DisabledByUser,
    DisabledByPolicy,
    EnabledByPolicy,
}

impl Status {
    pub fn code(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Enabled => "enabled",
            Self::DisabledByWindows => "disabled_by_windows",
            Self::Unknown => "unknown",
            Self::OtherLocation => "other_location",
            Self::DisabledByUser => "disabled_by_user",
            Self::DisabledByPolicy => "disabled_by_policy",
            Self::EnabledByPolicy => "enabled_by_policy",
        }
    }
    pub fn from_code(code: &str) -> Option<Self> {
        [
            Self::Off,
            Self::Enabled,
            Self::DisabledByWindows,
            Self::Unknown,
            Self::OtherLocation,
            Self::DisabledByUser,
            Self::DisabledByPolicy,
            Self::EnabledByPolicy,
        ]
        .into_iter()
        .find(|status| status.code() == code)
    }

    pub fn registered(self) -> bool {
        matches!(
            self,
            Self::Enabled | Self::DisabledByWindows | Self::EnabledByPolicy
        )
    }
    pub fn message(self) -> &'static str {
        crate::i18n::text(match self {
            Self::Off => "startup-off",
            Self::Enabled => "startup-enabled",
            Self::DisabledByWindows => "startup-windows-disabled",
            Self::Unknown => "startup-unknown",
            Self::OtherLocation => "startup-other-location",
            Self::DisabledByUser => "startup-user-disabled",
            Self::DisabledByPolicy => "startup-policy-disabled",
            Self::EnabledByPolicy => "startup-policy-enabled",
        })
    }
    pub fn editable(self) -> bool {
        !matches!(
            self,
            Self::Unknown
                | Self::OtherLocation
                | Self::DisabledByUser
                | Self::DisabledByPolicy
                | Self::EnabledByPolicy
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Notice {
    CustomCommand,
    DesktopEnabled,
    DesktopUnconfirmed,
}

impl Notice {
    fn message(self) -> &'static str {
        crate::i18n::text(match self {
            Self::CustomCommand => "startup-custom-command",
            Self::DesktopEnabled => "startup-msix-desktop-enabled",
            Self::DesktopUnconfirmed => "startup-msix-desktop-unconfirmed",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct State {
    pub status: Status,
    notice: Option<Notice>,
}

impl From<Status> for State {
    fn from(status: Status) -> Self {
        Self {
            status,
            notice: None,
        }
    }
}

impl State {
    pub fn warning(self) -> Option<&'static str> {
        self.notice.map(Notice::message)
    }

    fn restriction_message(self) -> &'static str {
        match (self.status, self.notice) {
            (Status::Off | Status::Enabled | Status::OtherLocation, Some(notice)) => {
                notice.message()
            }
            (status, _) => status.message(),
        }
    }

    pub fn description(self) -> Cow<'static, str> {
        if self.status == Status::EnabledByPolicy
            && let Some(warning) = self.warning()
        {
            return format!("{}\n{warning}", self.status.message()).into();
        }
        if matches!(self.status, Status::Off | Status::Enabled) && self.notice.is_none() {
            crate::i18n::text("startup-toggle-description").into()
        } else {
            self.restriction_message().into()
        }
    }

    #[cfg(test)]
    pub(crate) fn with_desktop_startup_enabled(status: Status) -> Self {
        Self {
            status,
            notice: Some(Notice::DesktopEnabled),
        }
    }

    pub fn editable(self) -> bool {
        self.status.editable() && (self.status.registered() || self.notice.is_none())
    }

    pub fn can_transfer(self) -> bool {
        self.status == Status::OtherLocation && self.notice.is_none()
    }
}

pub(crate) enum ChangeError {
    Rejected { state: State, message: String },
    Failed(String),
}

fn missing(code: i32) -> bool {
    matches!(code as u32, 0x8007_0002 | 0x8007_0003)
}

fn command(exe: &Path) -> Result<String, String> {
    let path = exe
        .to_str()
        .ok_or_else(|| crate::i18n::text("startup-invalid-path").to_string())?;
    let command = format!("\"{path}\" --startup");
    // Run values have a documented 260-character command-line limit.
    if !exe.is_absolute() || path.contains(['\"', '\0']) || command.encode_utf16().count() > 260 {
        return Err(crate::i18n::text("startup-invalid-path").into());
    }
    Ok(command)
}

fn registration(root: &Key, path: &str) -> windows_registry::Result<Option<String>> {
    let key = match root.open(path) {
        Ok(key) => key,
        Err(error) if missing(error.code().0) => return Ok(None),
        Err(error) => return Err(error),
    };
    match key.get_string(NAME) {
        Ok(value) => Ok(Some(value)),
        Err(error) if missing(error.code().0) => Ok(None),
        Err(error) => Err(error),
    }
}

fn approval(bytes: Option<&[u8]>) -> Status {
    let Some(bytes) = bytes else {
        return Status::Enabled;
    };
    if bytes.len() != 12 {
        return Status::Unknown;
    }
    // Windows Startup Apps can write 0 for On and 1 for Off.
    match u32::from_le_bytes(bytes[..4].try_into().unwrap()) {
        0 | 2 | 6 => Status::Enabled,
        1 | 3 | 7 => Status::DisabledByWindows,
        _ => Status::Unknown,
    }
}

fn is_luciddesk_exe(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("luciddesk.exe"))
}

fn startup_command_path(value: &str) -> Option<&str> {
    let path = value.strip_prefix('"')?.strip_suffix("\" --startup")?;
    (!path.is_empty()).then_some(path)
}

fn same_startup_command(left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    let (Some(left), Some(right)) = (startup_command_path(left), startup_command_path(right))
    else {
        return false;
    };
    let left: Vec<_> = left.encode_utf16().collect();
    let right: Vec<_> = right.encode_utf16().collect();
    let (Ok(left_len), Ok(right_len)) = (i32::try_from(left.len()), i32::try_from(right.len()))
    else {
        return false;
    };
    // The command switch is case-sensitive. Only compare the Windows paths ignoring case.
    unsafe {
        CompareStringOrdinal(left.as_ptr(), left_len, right.as_ptr(), right_len, 1) == CSTR_EQUAL
    }
}

fn transferable_path(value: &str) -> Option<&Path> {
    let path = Path::new(startup_command_path(value)?);
    (is_luciddesk_exe(path) && command(path).is_ok_and(|command| command == value)).then_some(path)
}

fn startup_executable(value: &str) -> Option<&Path> {
    let value = value.trim_start();
    let executable = match value.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?.0,
        None => value.split_ascii_whitespace().next()?,
    };
    Some(Path::new(executable))
}

fn query(root: &Key, run: &str, approved: &str, exe: &Path) -> Result<State, String> {
    let Some(value) = registration(root, run).map_err(|e| e.to_string())? else {
        return Ok(Status::Off.into());
    };
    if !same_startup_command(&value, &command(exe)?) {
        return Ok(State {
            status: Status::OtherLocation,
            notice: transferable_path(&value)
                .is_none()
                .then_some(Notice::CustomCommand),
        });
    }
    read_approval(root, approved)
        .map(State::from)
        .map_err(|error| error.to_string())
}

fn read_approval(root: &Key, approved: &str) -> windows_registry::Result<Status> {
    let key = match root.open(approved) {
        Ok(key) => key,
        Err(error) if missing(error.code().0) => return Ok(approval(None)),
        Err(error) => return Err(error),
    };
    match key.get_value(NAME) {
        Ok(value) if value.ty() == windows_registry::Type::Bytes => Ok(approval(Some(&value))),
        Ok(_) => Ok(Status::Unknown),
        Err(error) if missing(error.code().0) => Ok(approval(None)),
        Err(error) => Err(error),
    }
}

fn desktop_startup_notice(root: &Key, run: &str, approved: &str) -> Option<Notice> {
    let command = match registration(root, run) {
        Ok(command) => command?,
        Err(_) => return Some(Notice::DesktopUnconfirmed),
    };
    if !startup_executable(&command).is_some_and(is_luciddesk_exe) {
        return None;
    }
    match read_approval(root, approved) {
        Ok(Status::Enabled) => Some(Notice::DesktopEnabled),
        Ok(Status::DisabledByWindows) => None,
        _ => Some(Notice::DesktopUnconfirmed),
    }
}

fn msix(exe: &Path, has_identity: bool) -> Result<bool, String> {
    match exe.parent().map(crate::msix::has_marker) {
        Some(Ok(true)) => Ok(has_identity),
        Some(Ok(false)) if !has_identity => Ok(false),
        _ => Err(crate::i18n::text("startup-package-invalid").into()),
    }
}

fn task_status(state: StartupTaskState) -> Status {
    match state {
        StartupTaskState::Disabled => Status::Off,
        StartupTaskState::Enabled => Status::Enabled,
        StartupTaskState::DisabledByUser => Status::DisabledByUser,
        StartupTaskState::DisabledByPolicy => Status::DisabledByPolicy,
        StartupTaskState::EnabledByPolicy => Status::EnabledByPolicy,
        _ => Status::Unknown,
    }
}

struct WinRtApartment;

impl WinRtApartment {
    fn initialize(kind: RO_INIT_TYPE) -> windows::core::Result<Self> {
        unsafe { RoInitialize(kind) }.ok()?;
        Ok(Self)
    }
}

impl Drop for WinRtApartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

pub(crate) fn is_package_startup_activation() -> bool {
    if !matches!(crate::msix::has_identity(), Ok(true)) {
        return false;
    }
    let Ok(_apartment) = WinRtApartment::initialize(RO_INIT_SINGLETHREADED) else {
        return false;
    };
    AppInstance::GetActivatedEventArgs()
        .and_then(|args| args.Kind())
        .is_ok_and(|kind| kind == ActivationKind::StartupTask)
}

fn package_operation(
    enabled: Option<bool>,
    expected: Option<Status>,
) -> Result<(State, State), ChangeError> {
    let _apartment = WinRtApartment::initialize(RO_INIT_MULTITHREADED)
        .map_err(|error| ChangeError::Failed(error.to_string()))?;
    let task = StartupTask::GetAsync(&TASK_ID.into())
        .and_then(|operation| operation.join())
        .map_err(|error| ChangeError::Failed(error.to_string()))?;
    let notice = desktop_startup_notice(&CURRENT_USER, RUN, APPROVED);
    let before = State {
        status: task_status(
            task.State()
                .map_err(|error| ChangeError::Failed(error.to_string()))?,
        ),
        notice,
    };
    let Some(enabled) = requested_change(before, enabled, expected)? else {
        return Ok((before, before));
    };
    let result = if enabled {
        task.RequestEnableAsync()
            .and_then(|operation| operation.join())
    } else {
        task.Disable().and_then(|()| task.State())
    };
    let after = State {
        status: task_status(result.map_err(|error| ChangeError::Failed(error.to_string()))?),
        notice: desktop_startup_notice(&CURRENT_USER, RUN, APPROVED),
    };
    Ok((before, after))
}

// Serialize GUI and CLI operations, including transfers.
fn with_operation_lock<T, E>(
    lock_error: fn(&'static str) -> E,
    run: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    static OPERATION: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = OPERATION
        .lock()
        .map_err(|_| lock_error("Startup operation lock unavailable"))?;
    run()
}

pub(crate) fn operation_checked(
    enabled: Option<bool>,
    expected: Option<Status>,
) -> Result<(State, State), ChangeError> {
    with_operation_lock(|error| ChangeError::Failed(error.into()), || {
        apply_enabled(enabled, expected)
    })
}

fn apply_enabled(
    enabled: Option<bool>,
    expected: Option<Status>,
) -> Result<(State, State), ChangeError> {
    let exe = std::env::current_exe().map_err(|error| ChangeError::Failed(error.to_string()))?;
    let has_identity =
        crate::msix::has_identity().map_err(|error| ChangeError::Failed(error.to_string()))?;
    if msix(&exe, has_identity).map_err(ChangeError::Failed)? {
        return package_operation(enabled, expected);
    }
    let before = query(&CURRENT_USER, RUN, APPROVED, &exe).map_err(ChangeError::Failed)?;
    let Some(enabled) = requested_change(before, enabled, expected)? else {
        return Ok((before, before));
    };
    update(&CURRENT_USER, RUN, &exe, enabled).map_err(ChangeError::Failed)?;
    let after = query(&CURRENT_USER, RUN, APPROVED, &exe).map_err(ChangeError::Failed)?;
    Ok((before, after))
}

fn requested_change(
    before: State,
    enabled: Option<bool>,
    expected: Option<Status>,
) -> Result<Option<bool>, ChangeError> {
    validate_change(before, enabled, expected).map_err(|message| ChangeError::Rejected {
        state: before,
        message,
    })?;
    Ok(enabled.filter(|enabled| {
        before.status
            != if *enabled {
                Status::Enabled
            } else {
                Status::Off
            }
    }))
}
fn validate_change(
    before: State,
    enabled: Option<bool>,
    expected: Option<Status>,
) -> Result<(), String> {
    if expected.is_some_and(|expected| expected != before.status) {
        return Err("Startup state changed; query and preview again".into());
    }
    if enabled.is_some_and(|enabled| !before.status.editable() || (enabled && !before.editable())) {
        return Err(before.restriction_message().into());
    }
    Ok(())
}

#[derive(Clone)]
pub(crate) struct Transfer {
    previous: String,
    replacement: String,
    from: PathBuf,
    to: PathBuf,
}

impl Transfer {
    pub(crate) fn preview() -> Result<Self, String> {
        let to = std::env::current_exe().map_err(|error| error.to_string())?;
        let has_identity = crate::msix::has_identity().map_err(|error| error.to_string())?;
        if msix(&to, has_identity)? {
            return Err(crate::i18n::text("startup-transfer-unavailable").into());
        }
        let previous = registration(&CURRENT_USER, RUN)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| crate::i18n::text("startup-transfer-changed").to_string())?;
        Self::new(previous, to)
    }

    fn new(previous: String, to: PathBuf) -> Result<Self, String> {
        let replacement = command(&to)?;
        if same_startup_command(&previous, &replacement) {
            return Err(crate::i18n::text("startup-transfer-changed").into());
        }
        let from = transferable_path(&previous)
            .ok_or_else(|| crate::i18n::text("startup-transfer-unavailable").to_string())?
            .to_path_buf();
        Ok(Self {
            previous,
            replacement,
            from,
            to,
        })
    }

    pub(crate) fn from(&self) -> &Path {
        &self.from
    }

    pub(crate) fn to(&self) -> &Path {
        &self.to
    }

    fn apply(&self, root: &Key, run: &str, approved: &str) -> Result<State, String> {
        let key = root.options().read().write().open(run).map_err(|error| {
            if missing(error.code().0) {
                crate::i18n::text("startup-transfer-changed").into()
            } else {
                error.to_string()
            }
        })?;
        match key.get_string(NAME) {
            Ok(value) if value == self.previous => {}
            Ok(_) => return Err(crate::i18n::text("startup-transfer-changed").into()),
            Err(error) if missing(error.code().0) => {
                return Err(crate::i18n::text("startup-transfer-changed").into());
            }
            Err(error) => return Err(error.to_string()),
        }
        key.set_string(NAME, &self.replacement)
            .map_err(|error| error.to_string())?;
        query(root, run, approved, &self.to)
    }
}

pub(crate) enum Request {
    Refresh,
    Retry { report_error: bool },
    SetEnabled(bool),
    Transfer(Transfer),
}

impl Request {
    fn run(self) -> Result<State, ChangeError> {
        with_operation_lock(|error| ChangeError::Failed(error.into()), || match self {
            Self::Refresh | Self::Retry { .. } => apply_enabled(None, None).map(|(_, after)| after),
            Self::SetEnabled(enabled) => {
                apply_enabled(Some(enabled), None).map(|(_, after)| after)
            }
            Self::Transfer(transfer) => transfer
                .apply(&CURRENT_USER, RUN, APPROVED)
                .map_err(ChangeError::Failed),
        })
    }
}

struct Completion {
    state: State,
    error: Option<String>,
}

pub(crate) struct Controller {
    state: State,
    pending: Option<mpsc::Receiver<Completion>>,
    report_error: bool,
}
impl Default for Controller {
    fn default() -> Self {
        Self {
            state: Status::Unknown.into(),
            pending: None,
            report_error: false,
        }
    }
}
impl Controller {
    pub fn state(&self) -> State {
        self.state
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub(crate) fn start(&mut self, request: Request) -> Result<(), String> {
        if self.busy() {
            if matches!(request, Request::Refresh | Request::SetEnabled(_)) {
                return Ok(());
            }
            if self.report_error {
                return if matches!(request, Request::Retry { report_error: false }) {
                    Ok(())
                } else {
                    Err(crate::i18n::text("startup-working").into())
                };
            }
            // An explicit retry or a confirmed transfer supersedes a background refresh.
        }
        let report_error = match request {
            Request::Refresh => false,
            Request::Retry { report_error } => report_error,
            Request::SetEnabled(_) | Request::Transfer(_) => true,
        };
        let recheck_on_failure = matches!(request, Request::SetEnabled(_) | Request::Transfer(_));
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("login-startup".into())
            .spawn(move || {
                let completion = match request.run() {
                    Ok(state) => Completion { state, error: None },
                    Err(ChangeError::Rejected { state, message }) => Completion {
                        state,
                        error: Some(message),
                    },
                    Err(ChangeError::Failed(error)) => Completion {
                        state: if recheck_on_failure {
                            Request::Refresh
                                .run()
                                .unwrap_or_else(|_| Status::Unknown.into())
                        } else {
                            Status::Unknown.into()
                        },
                        error: Some(error),
                    },
                };
                let _ = sender.send(completion);
            })
            .map_err(|error| error.to_string())?;
        self.pending = Some(receiver);
        self.report_error = report_error;
        Ok(())
    }
    pub fn poll(&mut self) -> Option<String> {
        let completion = match self.pending.as_ref()?.try_recv() {
            Ok(completion) => completion,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Completion {
                state: Status::Unknown.into(),
                error: Some("Startup worker disconnected".into()),
            },
        };
        self.pending = None;
        self.state = completion.state;
        let error = completion.error?;
        if self.report_error {
            Some(error)
        } else {
            luciddesk_diagnostics::log(
                luciddesk_diagnostics::Level::Error,
                "startup",
                &format!("Startup status: {error}"),
            );
            None
        }
    }
}

fn update(root: &Key, run: &str, exe: &Path, enabled: bool) -> Result<(), String> {
    let expected = command(exe)?;
    let previous = registration(root, run).map_err(|e| e.to_string())?;
    if let Some(value) = &previous {
        if !same_startup_command(value, &expected) {
            return Err(if transferable_path(value).is_some() {
                Status::OtherLocation.message().into()
            } else {
                Notice::CustomCommand.message().into()
            });
        }
        if enabled {
            return Ok(());
        }
    }
    if enabled {
        root.create(run)
            .and_then(|key| key.set_string(NAME, expected))
            .map_err(|e| e.to_string())
    } else if previous.is_some() {
        root.options()
            .read()
            .write()
            .open(run)
            .and_then(|key| key.remove_value(NAME))
            .map_err(|e| e.to_string())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checked_changes_reject_stale_or_protected_state() {
        for status in [
            Status::Unknown,
            Status::OtherLocation,
            Status::DisabledByUser,
            Status::DisabledByPolicy,
            Status::EnabledByPolicy,
        ] {
            assert!(validate_change(status.into(), Some(true), Some(status)).is_err());
            assert!(validate_change(status.into(), Some(false), Some(status)).is_err());
            assert!(validate_change(status.into(), None, None).is_ok());
            assert_eq!(Status::from_code(status.code()), Some(status));
        }
        assert!(validate_change(Status::Enabled.into(), Some(false), Some(Status::Off)).is_err());
        assert!(validate_change(Status::Off.into(), Some(true), Some(Status::Off)).is_ok());
        assert!(
            validate_change(
                Status::DisabledByWindows.into(),
                Some(false),
                Some(Status::DisabledByWindows)
            )
            .is_ok()
        );
    }

    #[test]
    fn desktop_conflict_blocks_enabling_msix_but_allows_disabling_it() {
        for notice in [Notice::DesktopEnabled, Notice::DesktopUnconfirmed] {
            let off = State {
                status: Status::Off,
                notice: Some(notice),
            };
            assert!(!off.editable());
            assert!(!off.can_transfer());
            assert_eq!(off.description(), notice.message());
            assert_eq!(
                validate_change(off, Some(true), Some(Status::Off)).unwrap_err(),
                notice.message()
            );
            let enabled = State {
                status: Status::Enabled,
                ..off
            };
            assert!(enabled.editable());
            assert_eq!(enabled.description(), notice.message());
            assert!(validate_change(enabled, Some(false), Some(Status::Enabled)).is_ok());

            for locked in [
                Status::DisabledByUser,
                Status::DisabledByPolicy,
                Status::EnabledByPolicy,
                Status::Unknown,
            ] {
                let state = State {
                    status: locked,
                    notice: Some(notice),
                };
                if locked == Status::EnabledByPolicy {
                    assert_eq!(
                        state.description(),
                        format!("{}\n{}", locked.message(), notice.message())
                    );
                } else {
                    assert_eq!(state.description(), locked.message());
                }
                assert_eq!(
                    validate_change(state, Some(true), Some(locked)).unwrap_err(),
                    locked.message()
                );
            }
        }
    }

    #[test]
    fn startup_poll_keeps_the_rechecked_state_when_a_change_fails() {
        let (sender, receiver) = mpsc::channel();
        let mut controller = Controller {
            state: Status::OtherLocation.into(),
            pending: Some(receiver),
            report_error: true,
        };
        sender
            .send(Completion {
                state: Status::Off.into(),
                error: Some("registration changed".into()),
            })
            .unwrap();
        assert_eq!(controller.poll().as_deref(), Some("registration changed"));
        assert!(!controller.busy());
        assert_eq!(controller.state().status, Status::Off);
        assert!(controller.state().editable());
    }
    #[test]
    fn msix_requires_a_regular_marker_and_package_identity() {
        let directory = tempfile::tempdir().unwrap();
        let exe = directory.path().join("luciddesk.exe");
        assert!(!msix(&exe, false).unwrap());
        assert!(msix(&exe, true).is_err());
        let marker = directory.path().join("msix");
        std::fs::write(&marker, []).unwrap();
        assert!(msix(&exe, true).unwrap());
        assert!(!msix(&exe, false).unwrap());
        std::fs::remove_file(&marker).unwrap();
        std::fs::create_dir(&marker).unwrap();
        assert!(msix(&exe, true).is_err());
        assert!(msix(&exe, false).is_err());
    }
    #[test]
    fn package_state_mapping_respects_user_and_policy_controls() {
        for (state, status, editable, selected) in [
            (StartupTaskState::Disabled, Status::Off, true, false),
            (StartupTaskState::Enabled, Status::Enabled, true, true),
            (
                StartupTaskState::DisabledByUser,
                Status::DisabledByUser,
                false,
                false,
            ),
            (
                StartupTaskState::DisabledByPolicy,
                Status::DisabledByPolicy,
                false,
                false,
            ),
            (
                StartupTaskState::EnabledByPolicy,
                Status::EnabledByPolicy,
                false,
                true,
            ),
        ] {
            assert_eq!(task_status(state), status);
            assert_eq!(status.editable(), editable);
            assert_eq!(status.registered(), selected);
        }
        assert_eq!(task_status(StartupTaskState(99)), Status::Unknown);
        assert!(!Status::Unknown.editable());
        assert!(!Status::Unknown.registered());
    }
    #[test]
    fn approval_handles_disabled_and_unknown_without_guessing() {
        assert_eq!(approval(None), Status::Enabled);
        for (value, expected) in [
            (0_u32, Status::Enabled),
            (1, Status::DisabledByWindows),
            (2, Status::Enabled),
            (3, Status::DisabledByWindows),
            (6, Status::Enabled),
            (7, Status::DisabledByWindows),
            (99, Status::Unknown),
        ] {
            let mut blob = [0; 12];
            blob[..4].copy_from_slice(&value.to_le_bytes());
            assert_eq!(approval(Some(&blob)), expected);
        }
        assert_eq!(approval(Some(&[2])), Status::Unknown);
    }
    #[test]
    fn command_quotes_spaces_and_rejects_invalid_or_long_paths() {
        assert_eq!(
            command(Path::new(r"C:\Program Files\LucidDesk\luciddesk.exe")).unwrap(),
            r#""C:\Program Files\LucidDesk\luciddesk.exe" --startup"#
        );
        assert!(command(Path::new("luciddesk.exe")).is_err());
        assert!(
            command(Path::new(&format!(
                "C:\\{}\\luciddesk.exe",
                "a".repeat(260)
            )))
            .is_err()
        );
    }

    #[test]
    fn startup_command_uses_windows_case_matching_for_paths_only() {
        let path = Path::new(r"C:\Öffentlich\ПРИМЕР\luciddesk.exe");
        let current = command(path).unwrap();
        let other_casing = r#""c:\öffentlich\пример\LucidDesk.exe" --startup"#;
        assert!(same_startup_command(other_casing, &current));
        assert!(Transfer::new(other_casing.into(), path.to_path_buf()).is_err());
        assert!(!same_startup_command(
            &other_casing.replace("--startup", "--STARTUP"),
            &current
        ));
        assert!(!same_startup_command(
            &other_casing.replace("пример", "папка"),
            &current
        ));
    }
    #[test]
    fn transfer_accepts_old_luciddesk_commands_and_rejects_other_commands() {
        let target = PathBuf::from(r"C:\New Location\luciddesk.exe");
        assert!(Transfer::new(command(&target).unwrap(), target.clone()).is_err());
        assert!(
            Transfer::new(
                r#""C:\Old Location\luciddesk.exe" --startup"#.into(),
                target.clone()
            )
            .is_ok()
        );
        for previous in [
            r#""C:\Windows\notepad.exe" --startup"#,
            r#""C:\Old Location\luciddesk.exe" --startup --custom"#,
            r#""relative\luciddesk.exe" --startup"#,
        ] {
            assert!(Transfer::new(previous.into(), target.clone()).is_err());
        }
    }
    // Isolated HKCU fixture only; never creates a real Run entry or starts an app.
    #[test]
    fn registry_round_trip_preserves_system_approval_and_other_installations() {
        let path = format!(r"Software\LucidDesk.Tests\Startup-{}", std::process::id());
        let root = CURRENT_USER.create(&path).unwrap();
        let exe = Path::new(r"C:\LucidDesk Test\luciddesk.exe");
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            assert_eq!(
                query(&root, "Run", "Approved", exe).unwrap().status,
                Status::Off
            );
            assert_eq!(desktop_startup_notice(&root, "Run", "Approved"), None);
            update(&root, "Run", exe, true).unwrap();
            assert_eq!(
                desktop_startup_notice(&root, "Run", "Approved"),
                Some(Notice::DesktopEnabled)
            );
            assert_eq!(
                query(&root, "Run", "Approved", exe).unwrap().status,
                Status::Enabled
            );
            let approved = root.create("Approved").unwrap();
            let mut blob = [0; 12];
            approved
                .set_bytes(NAME, windows_registry::Type::Bytes, &blob)
                .unwrap();
            assert_eq!(
                query(&root, "Run", "Approved", exe).unwrap().status,
                Status::Enabled
            );
            blob[0] = 1;
            blob[4] = 42;
            approved
                .set_bytes(NAME, windows_registry::Type::Bytes, &blob)
                .unwrap();
            assert_eq!(
                query(&root, "Run", "Approved", exe).unwrap().status,
                Status::DisabledByWindows
            );
            assert_eq!(desktop_startup_notice(&root, "Run", "Approved"), None);
            update(&root, "Run", exe, true).unwrap();
            assert_eq!(approved.get_bytes(NAME).unwrap(), blob);
            approved.set_string(NAME, "unexpected format").unwrap();
            assert_eq!(
                query(&root, "Run", "Approved", exe).unwrap().status,
                Status::Unknown
            );
            assert_eq!(
                desktop_startup_notice(&root, "Run", "Approved"),
                Some(Notice::DesktopUnconfirmed)
            );
            approved
                .set_bytes(NAME, windows_registry::Type::Bytes, &blob)
                .unwrap();
            let other = Path::new(r"C:\Other\luciddesk.exe");
            let state = query(&root, "Run", "Approved", other).unwrap();
            assert_eq!(state.status, Status::OtherLocation);
            assert!(state.can_transfer());
            assert!(update(&root, "Run", other, false).is_err());
            assert!(update(&root, "Run", other, true).is_err());
            let move_to_other = Transfer::new(command(exe).unwrap(), other.to_path_buf()).unwrap();
            assert_eq!(
                registration(&root, "Run").unwrap(),
                Some(command(exe).unwrap()),
                "preparing a transfer must leave the previous startup path registered"
            );
            assert_eq!(
                move_to_other
                    .apply(&root, "Run", "Approved")
                    .unwrap()
                    .status,
                Status::DisabledByWindows
            );
            assert_eq!(
                registration(&root, "Run").unwrap(),
                Some(command(other).unwrap())
            );
            assert_eq!(approved.get_bytes(NAME).unwrap(), blob);
            assert!(move_to_other.apply(&root, "Run", "Approved").is_err());
            assert_eq!(
                registration(&root, "Run").unwrap(),
                Some(command(other).unwrap())
            );

            let move_back = Transfer::new(command(other).unwrap(), exe.to_path_buf()).unwrap();
            let enabled = [0; 12];
            approved
                .set_bytes(NAME, windows_registry::Type::Bytes, &enabled)
                .unwrap();
            assert_eq!(
                move_back.apply(&root, "Run", "Approved").unwrap().status,
                Status::Enabled
            );
            assert_eq!(approved.get_bytes(NAME).unwrap(), enabled);
            update(&root, "Run", exe, false).unwrap();
            assert_eq!(
                query(&root, "Run", "Approved", exe).unwrap().status,
                Status::Off
            );
            assert_eq!(approved.get_bytes(NAME).unwrap(), enabled);

            let run = root.create("Run").unwrap();
            let custom = format!("{} --title Work", command(exe).unwrap());
            run.set_string(NAME, &custom).unwrap();
            let state = query(&root, "Run", "Approved", other).unwrap();
            assert_eq!(state.status, Status::OtherLocation);
            assert_eq!(state.notice, Some(Notice::CustomCommand));
            assert!(!state.can_transfer());
            assert_eq!(
                desktop_startup_notice(&root, "Run", "Approved"),
                Some(Notice::DesktopEnabled)
            );
            run.set_string(NAME, r#""C:\Windows\notepad.exe""#).unwrap();
            assert_eq!(desktop_startup_notice(&root, "Run", "Approved"), None);
            drop(run);
            root.remove_tree("Run").unwrap();
            assert_eq!(
                move_back.apply(&root, "Run", "Approved").unwrap_err(),
                crate::i18n::text("startup-transfer-changed")
            );
        }));
        drop(root);
        CURRENT_USER.remove_tree(&path).unwrap();
        if let Err(error) = result {
            std::panic::resume_unwind(error);
        }
    }
}
