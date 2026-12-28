//! Current-user login startup; MSIX uses `StartupTask`, ordinary builds use `Run`.
//! `StartupApproved` is an undocumented, read-only hint.
use std::{
    borrow::Cow,
    path::{Path, PathBuf},
};
use windows::ApplicationModel::{
    Activation::ActivationKind, AppInstance, StartupTask, StartupTaskState,
};
use windows::Win32::System::WinRT::{
    RO_INIT_MULTITHREADED, RO_INIT_SINGLETHREADED, RO_INIT_TYPE, RoInitialize, RoUninitialize,
};
use windows_registry::{CURRENT_USER, Key, Transaction};
use windows_sys::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};

mod service;
#[cfg(test)]
pub(crate) use service::Completion;
pub(crate) use service::{Commit, Controller, Operation, Service};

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

    pub(crate) fn effective_enabled(self) -> bool {
        matches!(self, Self::Enabled | Self::EnabledByPolicy)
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
    ApprovalUnknown,
    CustomCommand,
    InvalidPath,
    DesktopEnabled,
    DesktopUnconfirmed,
}

impl Notice {
    fn message(self) -> &'static str {
        crate::i18n::text(match self {
            Self::ApprovalUnknown => "startup-approval-unknown",
            Self::CustomCommand => "startup-custom-command",
            Self::InvalidPath => "startup-invalid-path",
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
    pub fn registered(self) -> bool {
        self.status.registered() || self.notice == Some(Notice::ApprovalUnknown)
    }

    fn confirmed_path(approval: windows_registry::Result<Status>) -> Self {
        // The Run command has already been verified. Approval is a separate,
        // read-only hint which can be inaccessible as well as unrecognizable.
        let status = approval.unwrap_or(Status::Unknown);
        Self {
            status,
            notice: (status == Status::Unknown).then_some(Notice::ApprovalUnknown),
        }
    }

    pub fn warning(self) -> Option<&'static str> {
        self.notice.map(Notice::message)
    }

    fn restriction_message(self) -> &'static str {
        match (self.status, self.notice) {
            (_, Some(Notice::InvalidPath)) => Notice::InvalidPath.message(),
            (Status::Unknown, Some(Notice::ApprovalUnknown)) => Notice::ApprovalUnknown.message(),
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

    pub fn can_toggle(self) -> bool {
        self.can_transfer() || (self.editable() && self.status != Status::DisabledByWindows)
    }

    pub fn can_transfer(self) -> bool {
        self.status == Status::OtherLocation && self.notice.is_none()
    }
}

enum ChangeError {
    Rejected { state: State, message: String },
    Failed(String),
}

fn missing(code: i32) -> bool {
    matches!(code.cast_unsigned(), 0x8007_0002 | 0x8007_0003)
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
    use std::path::{Component, Prefix};
    use windows_sys::Win32::{
        Storage::FileSystem::GetDriveTypeW,
        System::WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
    };

    // Keep recognizing old registrations after a move or uninstall.
    if path
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("luciddesk.exe"))
    {
        return true;
    }
    // Never use an arbitrary executable's name or probe a network share to
    // infer that a custom Run command belongs to a renamed portable copy.
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return false;
    }
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return false;
    };
    let drive = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
    if !matches!(
        unsafe { GetDriveTypeW(drive.as_ptr()) },
        DRIVE_REMOVABLE | DRIVE_FIXED | DRIVE_RAMDISK
    ) {
        return false;
    }
    crate::file_version::FileVersion::read(path).is_some_and(|info| {
        info.matches_string("ProductName", "LucidDesk")
            && info.matches_string("OriginalFilename", "luciddesk.exe")
            && info.matches_string("InternalName", "luciddesk")
            && info.matches_string("CompanyName", "Yuchen95")
    })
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
    (command(path).is_ok_and(|command| command == value) && is_luciddesk_exe(path)).then_some(path)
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
    let value = registration(root, run).map_err(|e| e.to_string())?;
    // Absence is still known even when this executable cannot be registered.
    // Report the restriction before either client offers an enable operation.
    let Ok(expected) = command(exe) else {
        return Ok(State {
            status: if value.is_none() {
                Status::Off
            } else {
                Status::Unknown
            },
            notice: Some(Notice::InvalidPath),
        });
    };
    let Some(value) = value else {
        return Ok(Status::Off.into());
    };
    if !same_startup_command(&value, &expected) {
        return Ok(State {
            status: Status::OtherLocation,
            notice: transferable_path(&value)
                .is_none()
                .then_some(Notice::CustomCommand),
        });
    }
    Ok(State::confirmed_path(read_approval(root, approved)))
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
        unsafe { RoInitialize(kind) }?;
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
    let notice = desktop_startup_notice(CURRENT_USER, RUN, APPROVED);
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
        notice: desktop_startup_notice(CURRENT_USER, RUN, APPROVED),
    };
    Ok((before, after))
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
    let before = query(CURRENT_USER, RUN, APPROVED, &exe).map_err(ChangeError::Failed)?;
    let Some(enabled) = requested_change(before, enabled, expected)? else {
        return Ok((before, before));
    };
    update(CURRENT_USER, RUN, &exe, enabled).map_err(ChangeError::Failed)?;
    let after = query(CURRENT_USER, RUN, APPROVED, &exe).map_err(ChangeError::Failed)?;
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
        let previous = registration(CURRENT_USER, RUN)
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

    fn check_previous(&self, root: &Key, run: &str) -> Result<(), String> {
        let current = registration(root, run).map_err(|error| Self::transfer_error(&error))?;
        if current.as_deref() != Some(self.previous.as_str()) {
            return Err(crate::i18n::text("startup-transfer-changed").into());
        }
        Ok(())
    }

    fn stage(&self, root: &Key, run: &str) -> Result<Transaction, String> {
        let transaction = Transaction::new().map_err(|error| error.to_string())?;
        // Opening/reading a transacted key alone does not protect the value.
        // Stage the write first, then read the still-visible original outside
        // the transaction. A mismatch drops the transaction without committing.
        root.options()
            .write()
            .transaction(&transaction)
            .open(run)
            .and_then(|key| key.set_string(NAME, &self.replacement))
            .map_err(|error| Self::transfer_error(&error))?;
        self.check_previous(root, run)?;
        Ok(transaction)
    }

    fn transfer_error(error: &windows::core::Error) -> String {
        // ERROR_TRANSACTION_ALREADY_ABORTED / ERROR_TRANSACTIONAL_CONFLICT
        if missing(error.code().0)
            || matches!(error.code().0.cast_unsigned(), 0x8007_1a30 | 0x8007_1a90)
        {
            crate::i18n::text("startup-transfer-changed").into()
        } else {
            error.to_string()
        }
    }

    fn apply(&self, root: &Key, run: &str, approved: &str) -> Result<State, String> {
        // Recheck a renamed executable before acquiring the registry write lock.
        self.check_previous(root, run)?;
        if !is_luciddesk_exe(&self.from) {
            return Err(crate::i18n::text("startup-transfer-changed").into());
        }
        self.stage(root, run)?
            .commit()
            .map_err(|error| Self::transfer_error(&error))?;
        // Ownership is independent of Windows' read-only approval hint.
        let current = registration(root, run).map_err(|error| error.to_string())?;
        if !current.is_some_and(|value| same_startup_command(&value, &self.replacement)) {
            return Err(crate::i18n::text("startup-transfer-changed").into());
        }
        Ok(State::confirmed_path(read_approval(root, approved)))
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Request {
    Refresh { report_error: bool },
    SetEnabled { enabled: bool, expected: Status },
}

impl Request {
    pub(crate) const AUTO_REFRESH: Self = Self::Refresh {
        report_error: false,
    };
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

    fn with_test_registry(name: &str, test: impl FnOnce(Key)) {
        let path = format!(r"Software\LucidDesk.Tests\{name}-{}", std::process::id());
        let root = CURRENT_USER.create(&path).unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| test(root)));
        CURRENT_USER.remove_tree(&path).unwrap();
        if let Err(error) = result {
            std::panic::resume_unwind(error);
        }
    }

    #[test]
    fn startup_transfer_preserves_external_edits_before_and_after_staging() {
        with_test_registry("ConcurrentTransfer", |root| {
            let original = command(Path::new(r"C:\Old\luciddesk.exe")).unwrap();
            let transfer = Transfer::new(original.clone(), r"C:\New\luciddesk.exe".into()).unwrap();
            let other = root.create("Run").unwrap();
            let custom = format!("{original} --title Work");
            let changed = crate::i18n::text("startup-transfer-changed");

            // Simulate an edit during the executable check, after the first read.
            other.set_string(NAME, &original).unwrap();
            transfer.check_previous(&root, "Run").unwrap();
            other.set_string(NAME, &custom).unwrap();
            assert_eq!(transfer.stage(&root, "Run").unwrap_err(), changed);
            assert_eq!(other.get_string(NAME).unwrap(), custom);
            other.remove_value(NAME).unwrap();
            assert_eq!(transfer.stage(&root, "Run").unwrap_err(), changed);
            assert_eq!(registration(&root, "Run").unwrap(), None);

            // A separate, non-transacted writer wins even after the last check.
            other.set_string(NAME, &original).unwrap();
            let staged = transfer.stage(&root, "Run").unwrap();
            assert_eq!(other.get_string(NAME).unwrap(), original);
            other.set_string(NAME, &custom).unwrap();
            assert_eq!(
                Transfer::transfer_error(&staged.commit().unwrap_err()),
                changed
            );
            assert_eq!(other.get_string(NAME).unwrap(), custom);
        });
    }

    #[test]
    fn startup_command_limit_is_checked_before_off_is_offered_as_editable() {
        with_test_registry("CommandLimit", |root| {
            let exe = |n| {
                PathBuf::from(format!(
                    r"C:\{}\{}\luciddesk.exe",
                    "a".repeat(117),
                    "b".repeat(n)
                ))
            };
            let limit = exe(113);
            assert_eq!(command(&limit).unwrap().encode_utf16().count(), 260);
            let off = query(&root, "Run", "Approved", &limit).unwrap();
            assert_eq!(off, Status::Off.into());
            assert!(off.can_toggle());

            let warning = crate::i18n::text("startup-invalid-path");
            for path in [exe(114), exe(117)] {
                let state = query(&root, "Run", "Approved", &path).unwrap();
                assert_eq!(state.status, Status::Off);
                assert!(!state.registered() && !state.editable() && !state.can_toggle());
                assert_eq!(state.description(), warning);
                assert_eq!(state.warning(), Some(warning));
                assert!(matches!(
                    requested_change(state, Some(true), Some(Status::Off)),
                    Err(ChangeError::Rejected { state: observed, message })
                        if observed == state && message == warning
                ));
                assert!(matches!(
                    requested_change(state, Some(false), Some(Status::Off)),
                    Ok(None)
                ));
            }
            assert_eq!(registration(&root, "Run").unwrap(), None);
            update(&root, "Run", &limit, true).unwrap();
            let blocked = query(&root, "Run", "Approved", &exe(117)).unwrap();
            assert!(!blocked.can_transfer() && !blocked.editable());
            assert_eq!(blocked.warning(), Some(warning));
            assert_eq!(
                registration(&root, "Run").unwrap(),
                Some(command(&limit).unwrap())
            );
        });
    }

    #[test]
    fn startup_approval_access_denied_preserves_verified_registration() {
        let denied = windows::core::Error::from_hresult(windows::core::HRESULT(
            0x8007_0005u32.cast_signed(),
        ));
        let state = State::confirmed_path(Err(denied));
        assert_eq!(state, State::confirmed_path(Ok(Status::Unknown)));
        assert!(state.registered());
        assert!(!state.editable());
        assert_eq!(
            state.warning(),
            Some(crate::i18n::text("startup-approval-unknown"))
        );
    }

    #[test]
    fn startup_renamed_portable_copy_is_recognized_without_accepting_custom_commands() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Portable Copy.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        with_test_registry("Renamed", |root| {
            let target = Path::new(r"C:\new\luciddesk.exe");
            update(&root, "Run", &exe, true).unwrap();
            assert_eq!(
                desktop_startup_notice(&root, "Run", "Approved"),
                Some(Notice::DesktopEnabled)
            );
            assert!(
                query(&root, "Run", "Approved", target)
                    .unwrap()
                    .can_transfer()
            );
            let previous = command(&exe).unwrap();
            let transfer = Transfer::new(previous.clone(), target.into()).unwrap();
            let run = root.open("Run").unwrap();
            assert_eq!(run.get_string(NAME).unwrap(), previous);
            assert!(Transfer::new(format!("{previous} --title Work"), target.into()).is_err());
            assert!(
                Transfer::new(previous.replace("--startup", "--STARTUP"), target.into()).is_err()
            );
            assert_eq!(
                transfer.apply(&root, "Run", "Approved").unwrap().status,
                Status::Enabled
            );
            let back = Transfer::new(command(target).unwrap(), exe.clone()).unwrap();
            back.apply(&root, "Run", "Approved").unwrap();
            std::fs::write(&exe, b"unrelated file").unwrap();
            assert!(
                !query(&root, "Run", "Approved", target)
                    .unwrap()
                    .can_transfer()
            );
            assert!(transfer.apply(&root, "Run", "Approved").is_err());
            assert_eq!(run.get_string(NAME).unwrap(), previous);
        });
    }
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
        let exe = Path::new(r"C:\LucidDesk Test\luciddesk.exe");
        with_test_registry("Startup", |root| {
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
            // An unreadable approval hint must not invalidate a confirmed path.
            let target = Path::new(r"C:\Transferred\luciddesk.exe");
            let transfer = Transfer::new(command(exe).unwrap(), target.to_path_buf()).unwrap();
            let transferred = transfer.apply(&root, "Run", "Approved").unwrap();
            assert_eq!(transferred.status, Status::Unknown);
            assert!(transferred.registered());
            assert!(!transferred.editable());
            assert_eq!(
                transferred.description(),
                crate::i18n::text("startup-approval-unknown")
            );
            assert_eq!(
                registration(&root, "Run").unwrap(),
                Some(command(target).unwrap())
            );
            assert_eq!(approved.get_string(NAME).unwrap(), "unexpected format");
            Transfer::new(command(target).unwrap(), exe.to_path_buf())
                .unwrap()
                .apply(&root, "Run", "Approved")
                .unwrap();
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
        });
    }
}
