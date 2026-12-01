use super::{everything, super::{app_discovery, availability::Probe}};
use luciddesk_storage::WorkspaceStore;
use std::{
    cell::RefCell,
    path::PathBuf,
    time::Duration,
    sync::{LazyLock, RwLock},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::pane) struct Settings {
    pub path: String,
}
static SETTINGS: LazyLock<RwLock<Settings>> = LazyLock::new(|| RwLock::new(Settings::default()));
pub(in crate::pane) fn settings() -> Settings {
    #[cfg(test)]
    if let Some(value) = test_availability::current() {
        return value;
    }
    SETTINGS.read().unwrap().clone()
}
// Missing preferences leave search disabled until the user enables it.
pub(in crate::pane) fn enabled(store: &WorkspaceStore) -> Result<bool, String> {
    Ok(configured_enabled(store)? && available(&settings()))
}

pub(in crate::pane) fn configured_enabled(store: &WorkspaceStore) -> Result<bool, String> {
    Ok(store.preference("search_enabled").map_err(|e| e.to_string())?.as_deref() == Some("1"))
}
pub(in crate::pane) fn set_enabled(store: &WorkspaceStore, enabled: bool) -> Result<(), String> {
    store
        .save_preference("search_enabled", if enabled { "1" } else { "0" })
        .map_err(|e| e.to_string())
}
pub(in crate::pane) fn load(store: &WorkspaceStore) -> Result<(), String> {
    *SETTINGS.write().unwrap() = store
        .preference("everything")
        .map_err(|e| e.to_string())?
        .map(|path| Settings { path })
        .unwrap_or_default();
    Ok(())
}
pub(in crate::pane) fn save(store: &WorkspaceStore, value: Settings) -> Result<(), String> {
    store
        .save_preference("everything", &value.path)
        .map_err(|e| e.to_string())?;
    *SETTINGS.write().unwrap() = value;
    Ok(())
}
const EXECUTABLES: &[&str] = &["Everything64.exe", "Everything.exe", "Everything32.exe"];

fn detect() -> Option<PathBuf> {
    let roots = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .into_iter().zip(["", "", "Programs"])
        .filter_map(|(var, prefix)| std::env::var_os(var).map(|root| PathBuf::from(root).join(prefix)));
    let directories = roots.flat_map(|root| ["Everything", "Everything 1.5a"].map(|folder| root.join(folder)));
    app_discovery::in_directories(directories, EXECUTABLES)
        .or_else(|| app_discovery::registered(EXECUTABLES, EXECUTABLES, |name| {
            name == "everything" || name.starts_with("everything ")
        }))
        .or_else(|| {
            let scoop_roots = ["SCOOP", "SCOOP_GLOBAL"].into_iter().filter_map(std::env::var_os)
                .map(PathBuf::from)
                .chain(std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("scoop")))
                .chain(std::env::var_os("ProgramData").map(|data| PathBuf::from(data).join("scoop")));
            let scoop_dirs = scoop_roots.flat_map(|root| {
                [r"apps\everything\current", r"apps\everything-alpha\current"].map(|path| root.join(path))
            });
            app_discovery::in_directories(scoop_dirs, EXECUTABLES)
        })
        .or_else(|| {
            let directory = std::env::current_exe().ok()?.parent()?.to_path_buf();
            app_discovery::in_directories([directory], EXECUTABLES)
        })
        .or_else(|| app_discovery::in_directories(
            std::env::var_os("PATH").iter().flat_map(std::env::split_paths),
            EXECUTABLES,
        ))
}

pub(in crate::pane) fn resolved(value: &Settings) -> Option<PathBuf> {
    if value.path.is_empty() {
        detect()
    } else {
        let path = PathBuf::from(&value.path);
        app_discovery::executable(&path, EXECUTABLES).then_some(path)
    }
}

pub(in crate::pane) fn running() -> bool {
    everything::running()
}

pub(in crate::pane) fn available(value: &Settings) -> bool {
    running() || resolved(value).is_some()
}

#[derive(Clone, PartialEq)]
pub(in crate::pane) struct Availability {
    pub running: bool,
    pub executable: Option<PathBuf>,
}

#[derive(Default)]
struct AvailabilityProbes {
    running: Probe<(), bool>,
    installation: Probe<Settings, Option<PathBuf>>,
}

thread_local! {
    static AVAILABILITY: RefCell<AvailabilityProbes> = RefCell::default();
}

pub(in crate::pane) fn cached_availability(value: &Settings) -> Option<Availability> {
    AVAILABILITY.with_borrow(|probes| {
        let running = probes.running.result(&()).copied();
        let path = probes.installation.result(value);
        if running == Some(true) || path.is_some_and(Option::is_some)
            || (running.is_some() && path.is_some())
        {
            Some(Availability {
                running: running == Some(true),
                executable: path.cloned().flatten(),
            })
        } else {
            None
        }
    })
}

pub(in crate::pane) fn refresh_availability(include_installation: bool) {
    AVAILABILITY.with_borrow_mut(|probes| {
        probes.running.refresh();
        if include_installation {
            probes.installation.refresh();
        }
    });
}

pub(in crate::pane) fn poll_availability(value: Settings) -> bool {
    AVAILABILITY.with_borrow_mut(|probes| {
        let running_changed = probes.running.poll((), Duration::from_secs(2), |_| running());
        let installation_changed = probes.installation.poll(value, Duration::from_secs(30), |value| resolved(&value));
        running_changed || installation_changed
    })
}

pub(in crate::pane) fn launch() -> Result<(), String> {
    if running() {
        return Ok(());
    }
    let path = resolved(&settings())
        .filter(|p| p.is_file())
        .ok_or(crate::i18n::text("ui-everything-not-found-select-everything-exe-in-settings"))?;
    std::process::Command::new(path)
        .arg("-startup")
        .spawn()
        .map_err(|e| crate::i18n::format("ui-could-not-start-everything", &[("e", format!("{}", e))]))?;
    Ok(())
}
pub(in crate::pane) fn browse(owner: isize) -> Result<Option<String>, String> {
    super::super::executable_picker::browse(
        owner, "Everything", EXECUTABLES, "search-program-picker-failed",
        crate::i18n::text("ui-select-everything-exe"),
    )
}

#[cfg(test)]
pub(in crate::pane) use test_availability::everything_available_for_test;

#[cfg(test)]
mod test_availability {
    use super::Settings;
    use std::{cell::RefCell, marker::PhantomData, rc::Rc};

    thread_local! {
        static OVERRIDE: RefCell<Option<Settings>> = const { RefCell::new(None) };
    }

    pub(super) fn current() -> Option<Settings> {
        OVERRIDE.with(|slot| slot.borrow().clone())
    }

    pub(in crate::pane) fn everything_available_for_test() -> impl Drop {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("Everything.exe");
        // The window lifecycle tests only need the resolver's file check.
        std::fs::write(&path, b"Everything availability fixture").unwrap();
        let previous = OVERRIDE.with(|slot| {
            slot.replace(Some(Settings {
                path: path.into_os_string().into_string().unwrap(),
            }))
        });
        Availability {
            previous,
            _directory: directory,
            _thread_bound: PhantomData,
        }
    }

    struct Availability {
        previous: Option<Settings>,
        _directory: tempfile::TempDir,
        _thread_bound: PhantomData<Rc<()>>,
    }

    impl Drop for Availability {
        fn drop(&mut self) {
            OVERRIDE.with(|slot| slot.replace(self.previous.take()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executable_availability_tracks_configured_path() {
        let dir = std::env::temp_dir().join(format!(
            "luciddesk-availability-Everything.exe-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Everything64.exe");
        let value = Settings {
            path: path.to_string_lossy().into_owned(),
        };
        assert!(resolved(&value).is_none());
        std::fs::write(&path, b"availability fixture").unwrap();
        assert_eq!(resolved(&value), Some(path.clone()));
        std::fs::remove_file(&path).unwrap();
        assert!(resolved(&value).is_none());
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn settings_preserve_unicode_path_without_unused_flags() {
        let previous = settings();
        let store = WorkspaceStore::open_in_memory().unwrap();
        let value = Settings { path: "D:/应用/Everything.exe".into() };
        save(&store, value.clone()).unwrap();
        assert_eq!(store.preference("everything").unwrap().as_deref(), Some(value.path.as_str()));
        load(&store).unwrap();
        assert_eq!(settings(), value);
        *SETTINGS.write().unwrap() = previous;
    }
}
