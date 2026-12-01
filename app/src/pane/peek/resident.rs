//! Manage the fallback Peek listener and hand off to PowerToys on the next preview.
use super::{
    RunnerStatus, SHOW_EVENT, Settings, configured_peek_path, matches_executable, peek_executable,
    peek_listening, runner_status,
};
use std::{
    cell::RefCell,
    io,
    os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    process::{Child, Command},
    ptr::null,
};
use windows_sys::{
    Win32::{
        Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            },
            Threading::{CreateEventW, WaitForSingleObject},
        },
    },
    core::PCWSTR,
};

struct StandalonePeek {
    process: OwnedHandle,
    pid: u32,
    job: Option<OwnedHandle>,
    path: PathBuf,
}

impl StandalonePeek {
    fn is_reusable(&self, explicit_path: Option<&Path>) -> bool {
        self.job.is_some()
            && super::process_is_running(&self.process)
            && explicit_path.is_none_or(|path| matches_executable(&self.path, path))
    }

    fn stop(&mut self) -> io::Result<()> {
        drop(self.job.take());
        match unsafe { WaitForSingleObject(self.process.as_raw_handle(), 500) } {
            WAIT_OBJECT_0 => Ok(()),
            WAIT_TIMEOUT => Err(io::ErrorKind::TimedOut.into()),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

thread_local! {
    static STANDALONE: RefCell<Option<StandalonePeek>> = const { RefCell::new(None) };
}

pub(super) fn prepare(value: &Settings) -> Result<(), String> {
    let explicit_path = configured_peek_path(value);
    if use_runner(explicit_path)? {
        return Ok(());
    }
    if STANDALONE.with_borrow(|cached| {
        cached
            .as_ref()
            .is_some_and(|peek| peek.is_reusable(explicit_path))
    }) {
        return Ok(());
    }

    let executable = peek_executable(value).ok_or_else(|| {
        crate::i18n::text("ui-peek-not-found-select-powertoys-peek-ui-exe-in-settings").to_string()
    })?;
    stop_standalone()?;

    // Recheck after executable discovery in case PowerToys started meanwhile.
    if use_runner(explicit_path)? {
        return Ok(());
    }
    let events = [
        create_event(SHOW_EVENT).map_err(start_error)?,
        create_event(windows_sys::w!("Local\\TerminatePeekEvent")).map_err(start_error)?,
    ];
    // Both legacy and current Peek wait for the Shell event with no arguments.
    // Current Peek only accepts a real PowerToys process as its runner.
    let peek = launch(Command::new(executable), events).map_err(start_error)?;
    STANDALONE.with_borrow_mut(|cached| *cached = Some(peek));

    Ok(())
}

pub(super) fn confirm(value: &Settings) -> Result<(), String> {
    if STANDALONE.with_borrow(Option::is_none) {
        return Ok(());
    }
    let explicit_path = configured_peek_path(value);
    if use_runner(explicit_path)?
        || STANDALONE.with_borrow(|cached| {
            cached
                .as_ref()
                .is_some_and(|peek| peek.is_reusable(explicit_path))
        })
    {
        return Ok(());
    }
    Err(crate::i18n::text("ui-peek-service-not-running").into())
}

fn use_runner(explicit_path: Option<&Path>) -> Result<bool, String> {
    let show_exists = peek_listening().map_err(|error| error.to_string())?;
    let excluded_pid = STANDALONE.with_borrow(|cached| cached.as_ref().map(|peek| peek.pid));
    apply_runner_status(runner_status(show_exists, explicit_path, excluded_pid))
}

fn apply_runner_status(status: RunnerStatus) -> Result<bool, String> {
    if matches!(status, RunnerStatus::Matching | RunnerStatus::DifferentPath) {
        stop_standalone()?;
    }
    match status {
        RunnerStatus::Matching => Ok(true),
        RunnerStatus::DifferentPath => {
            Err(crate::i18n::text("ui-peek-different-resident-path").into())
        }
        RunnerStatus::Unverified => {
            Err(crate::i18n::text("ui-could-not-inspect-peek-process").into())
        }
        RunnerStatus::Missing => Ok(false),
    }
}

fn stop_standalone() -> Result<(), String> {
    STANDALONE.with_borrow_mut(|cached| {
        if let Some(peek) = cached {
            // Keep the process handle if shutdown has not completed so a retry
            // cannot launch another fallback or signal the official listener early.
            peek.stop().map_err(|error| match error.kind() {
                io::ErrorKind::TimedOut => {
                    crate::i18n::text("ui-peek-previous-instance-stopping").into()
                }
                _ => error.to_string(),
            })?;
        }
        *cached = None;
        Ok(())
    })
}

fn start_error(error: io::Error) -> String {
    crate::i18n::format("ui-could-not-start-peek", &[("e", error.to_string())])
}

fn create_event(name: PCWSTR) -> io::Result<OwnedHandle> {
    let event = unsafe { CreateEventW(null(), 0, 0, name) };
    if event.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(event) })
}

fn own(child: &Child) -> io::Result<OwnedHandle> {
    let raw = unsafe { CreateJobObjectW(null(), null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if unsafe {
        SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )
    } == 0
        || unsafe { AssignProcessToJobObject(raw, child.as_raw_handle()) } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

fn launch(mut command: Command, events: [OwnedHandle; 2]) -> io::Result<StandalonePeek> {
    let path = PathBuf::from(command.get_program());
    let mut child = command.spawn()?;
    let job = match own(&child) {
        Ok(job) => job,
        Err(error) => {
            let _ = child.kill();
            return Err(error);
        }
    };
    let pid = child.id();
    let process = child.as_handle().try_clone_to_owned()?;
    std::thread::Builder::new()
        .name("peek-process-wait".into())
        .spawn(move || {
            // Keep the shared events alive while the fallback runs. Only the
            // next preview may detect PowerToys and shut the fallback down.
            let _events = events;
            let _ = child.wait();
        })?;
    Ok(StandalonePeek {
        process,
        pid,
        job: Some(job),
        path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::windows::process::CommandExt,
        process::Stdio,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::ERROR_FILE_NOT_FOUND,
        System::Threading::{CREATE_NO_WINDOW, EVENT_MODIFY_STATE, OpenEventW, SetEvent},
    };

    fn wide(name: &str) -> Vec<u16> {
        name.encode_utf16().chain([0]).collect()
    }

    fn event_exists(name: &str) -> bool {
        let name = wide(name);
        let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
        if event.is_null() {
            assert_eq!(
                io::Error::last_os_error().raw_os_error(),
                Some(ERROR_FILE_NOT_FOUND as i32),
            );
            return false;
        }
        drop(unsafe { OwnedHandle::from_raw_handle(event) });
        true
    }

    #[test]
    #[ignore = "subprocess for Peek listener handoff tests"]
    fn listener_fixture() {
        let show = std::env::var("LUCIDDESK_TEST_PEEK_SHOW").unwrap();
        let ack = std::env::var("LUCIDDESK_TEST_PEEK_ACK").unwrap();
        let show = create_event(wide(&show).as_ptr()).unwrap();
        let ack = create_event(wide(&ack).as_ptr()).unwrap();
        loop {
            assert_eq!(
                unsafe { WaitForSingleObject(show.as_raw_handle(), 8000) },
                WAIT_OBJECT_0
            );
            assert_ne!(unsafe { SetEvent(ack.as_raw_handle()) }, 0);
        }
    }

    #[test]
    fn next_preview_hands_off_from_the_fallback_and_releases_its_events() {
        let prefix = format!("Local\\LucidDesk.PeekTest.{}", std::process::id());
        let show = format!("{prefix}.Show");
        let owned_terminate = format!("{prefix}.OwnedTerminate");
        let runner_terminate = format!("{prefix}.RunnerTerminate");
        let owned_ack = format!("{prefix}.Owned");
        let runner_ack = format!("{prefix}.Runner");
        let create = |name: &str| create_event(wide(name).as_ptr()).unwrap();
        let event = create(&show);
        let owned_event = create(&owned_ack);
        let runner_event = create(&runner_ack);
        let fixture = |ack: &str| {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--ignored",
                    "--exact",
                    "pane::peek::resident::tests::listener_fixture",
                ])
                .env("LUCIDDESK_TEST_PEEK_SHOW", &show)
                .env("LUCIDDESK_TEST_PEEK_ACK", ack)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW);
            command
        };
        let owned = launch(
            fixture(&owned_ack),
            [create(&show), create(&owned_terminate)],
        )
        .unwrap();
        let owned_process = owned.process.try_clone().unwrap();
        STANDALONE.with_borrow_mut(|cached| *cached = Some(owned));
        assert_eq!(
            apply_runner_status(RunnerStatus::Unverified).unwrap_err(),
            crate::i18n::text("ui-could-not-inspect-peek-process"),
        );
        assert!(event_exists(&owned_terminate));
        let signal = |ack: &OwnedHandle| {
            assert_ne!(unsafe { SetEvent(event.as_raw_handle()) }, 0);
            assert_eq!(
                unsafe { WaitForSingleObject(ack.as_raw_handle(), 4000) },
                WAIT_OBJECT_0
            );
        };
        assert!(!apply_runner_status(RunnerStatus::Missing).unwrap());
        signal(&owned_event);
        assert!(!apply_runner_status(RunnerStatus::Missing).unwrap());
        signal(&owned_event);

        let runner = launch(
            fixture(&runner_ack),
            [create(&show), create(&runner_terminate)],
        )
        .unwrap();
        assert_eq!(
            unsafe { WaitForSingleObject(owned_process.as_raw_handle(), 500) },
            WAIT_TIMEOUT,
            "an idle LucidDesk must leave its fallback running",
        );
        assert!(event_exists(&owned_terminate));

        // The next preview discovers the runner and waits for the fallback
        // to exit before signalling the shared event.
        assert!(apply_runner_status(RunnerStatus::Matching).unwrap());
        assert!(STANDALONE.with_borrow(Option::is_none));
        assert_eq!(
            unsafe { WaitForSingleObject(owned_process.as_raw_handle(), 0) },
            WAIT_OBJECT_0
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        while event_exists(&owned_terminate) {
            assert!(Instant::now() < deadline, "fallback event was not released");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(event_exists(&runner_terminate));
        signal(&runner_event);
        assert!(runner.is_reusable(None));
    }
}
