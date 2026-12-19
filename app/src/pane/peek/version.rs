//! Read the running provider's numeric product version on the settings worker.
use super::{Provider, RUNNER_PEEK, app_discovery, process_is_running};
use std::{cell::RefCell, os::windows::io::OwnedHandle, path::Path};

pub(super) fn running(provider: Provider) -> Option<String> {
    thread_local! {
        static QUICKLOOK: RefCell<Option<(OwnedHandle, String)>> = const { RefCell::new(None) };
    }
    match provider {
        // The availability check already validated the listener and runner on this thread.
        Provider::Peek => RUNNER_PEEK.with_borrow_mut(|cached| {
            let runner = cached.as_mut()?;
            if runner.version.is_none() {
                runner.version = product_version(&runner.path);
            }
            runner.version.clone()
        }),
        Provider::QuickLook => QUICKLOOK.with_borrow_mut(|cached| {
            if let Some((process, version)) = cached.as_ref()
                && process_is_running(process)
            {
                return Some(version.clone());
            }
            *cached = None;
            let app_discovery::RunningProcess::Found(path, process) =
                app_discovery::running_process("QuickLook.exe", process_is_running)
            else {
                return None;
            };
            let version = product_version(&path)?;
            *cached = Some((process, version.clone()));
            Some(version)
        }),
    }
}

fn product_version(path: &Path) -> Option<String> {
    crate::file_version::FileVersion::read(path)?.product_version()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires QuickLook in this Windows session; does not open a preview"]
    fn live_quicklook_status() {
        assert_eq!(
            super::super::provider_availability(Provider::QuickLook),
            super::super::Availability::Ready
        );
        let version = running(Provider::QuickLook).unwrap();
        eprintln!("Watching via QuickLook {version}");
    }
}
