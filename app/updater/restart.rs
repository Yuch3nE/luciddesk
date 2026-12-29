//! A successful `CreateProcess` does not mean the new workspace has opened.
use crate::{handoff, log_apply, package, platform};
use luciddesk_diagnostics::{Level, log};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    process::{Child, Command},
    ptr::null,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{CreateEventW, WaitForMultipleObjects},
};

fn start_event(command: &mut Command) -> io::Result<OwnedHandle> {
    let pid = std::process::id();
    let name = handoff::ready_event(pid);
    let raw = unsafe { CreateEventW(null(), 1, 0, name.as_ptr()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    command.env(handoff::READY_PARENT, pid.to_string());
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

fn wait_until_ready(
    child: &mut Child,
    event: Option<&OwnedHandle>,
    timeout: Duration,
) -> io::Result<()> {
    let exited = |status| {
        io::Error::other(format!(
            "Application exited before startup completed: {status}"
        ))
    };
    let timed_out = || {
        io::Error::new(
            io::ErrorKind::TimedOut,
            "Application did not confirm startup",
        )
    };
    if let Some(event) = event {
        // Process first: an early exit wins if both handles are signaled.
        let handles = [child.as_raw_handle(), event.as_raw_handle()];
        let millis = u32::try_from(timeout.as_millis()).map_err(io::Error::other)?;
        return match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, millis) } {
            WAIT_OBJECT_0 => Err(exited(child.wait()?)),
            ready if ready == WAIT_OBJECT_0 + 1 => Ok(()),
            WAIT_TIMEOUT => Err(timed_out()),
            _ => Err(io::Error::last_os_error()),
        };
    }

    // Legacy builds require a responsive tray in the correct process for 300 ms.
    let started = Instant::now();
    let mut responsive = None;
    loop {
        if let Some(status) = child.try_wait()? {
            return Err(exited(status));
        }
        if !platform::tray_responds(child.id()) {
            responsive = None;
        } else if responsive.get_or_insert_with(Instant::now).elapsed()
            >= Duration::from_millis(300)
        {
            return Ok(());
        }
        if started.elapsed() >= timeout {
            return Err(timed_out());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub(super) fn launch(
    exe: &Path,
    root: &Path,
    spawn: impl FnOnce(&mut Command) -> io::Result<Child>,
) -> io::Result<Child> {
    let mut command = Command::new(exe);
    command.current_dir(root).env_remove(handoff::READY_PARENT)
        .env_remove(crate::assets::SHA256_ENV)
        .env_remove(crate::assets::ROUTE_ENV);
    let event = if package::build(root).is_ok_and(|build| build.signals_ready) {
        start_event(&mut command)
            .inspect_err(|error| {
                log(
                    Level::Warn,
                    "update.restart",
                    &format!("Using tray readiness check: {error}"),
                );
            })
            .ok()
    } else {
        None
    };
    let mut child = spawn(&mut command)?;
    log_apply(&format!("Application started, pid={}", child.id()));
    wait_until_ready(&mut child, event.as_ref(), Duration::from_secs(30))?;
    log(Level::Info, "update.restart", "Application ready");
    Ok(child)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    #[test]
    fn early_exit_is_not_a_successful_restart_even_with_zero_exit_code() {
        for status in ["0", "1"] {
            let mut child = Command::new("cmd.exe")
                .args(["/D", "/C", &format!("exit /B {status}")])
                .spawn()
                .unwrap();
            child.wait().unwrap();
            let error = wait_until_ready(&mut child, None, Duration::from_secs(1)).unwrap_err();
            assert!(error.to_string().contains("exited before"));
        }
    }

    #[test]
    fn timeout_does_not_terminate_a_slow_start_and_event_confirms_readiness() {
        let mut command = Command::new("cmd.exe");
        let event = start_event(&mut command).unwrap();
        let mut child = command
            .arg("/D")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let error = wait_until_ready(&mut child, Some(&event), Duration::ZERO).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(child.try_wait().unwrap().is_none());
        assert_ne!(
            unsafe { windows_sys::Win32::System::Threading::SetEvent(event.as_raw_handle()) },
            0
        );
        wait_until_ready(&mut child, Some(&event), Duration::from_secs(1)).unwrap();
        drop(input);
        child.wait().unwrap();
        // A stale signal must not let the updater discard the recovery files.
        let error = wait_until_ready(&mut child, Some(&event), Duration::ZERO).unwrap_err();
        assert!(error.to_string().contains("exited before startup"));
    }
}
