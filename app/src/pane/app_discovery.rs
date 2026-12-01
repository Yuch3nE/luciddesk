//! Find desktop application binaries without relying on the current directory.
use std::path::{Path, PathBuf};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

pub(super) fn display_path(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\")
}

pub(super) fn executable(path: &Path, names: &[&str]) -> bool {
    path.is_absolute()
        && path.file_name().is_some_and(|name| {
            names
                .iter()
                .any(|expected| name.eq_ignore_ascii_case(expected))
        })
        && path.is_file()
}

pub(super) fn in_directories(
    directories: impl IntoIterator<Item = PathBuf>,
    relative_paths: &[&str],
) -> Option<PathBuf> {
    directories
        .into_iter()
        .filter(|dir| dir.is_absolute())
        .find_map(|dir| {
            relative_paths
                .iter()
                .map(|name| dir.join(name))
                .find(|file| file.is_file())
        })
}

pub(super) fn registered(
    names: &[&str],
    installed_paths: &[&str],
    is_product: impl Fn(&str) -> bool,
) -> Option<PathBuf> {
    for root in [CURRENT_USER, LOCAL_MACHINE] {
        for is_32_bit in [false, true] {
            let mut options = root.options();
            if is_32_bit {
                options.wow64_32();
            } else {
                options.wow64_64();
            }
            options.read();
            for name in names {
                let path = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{name}");
                if let Ok(value) = options.open(&path).and_then(|key| key.get_string("")) {
                    let file = PathBuf::from(value.trim().trim_matches('"'));
                    if executable(&file, names) {
                        return Some(file);
                    }
                }
            }
            let uninstall_path = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
            let Ok(uninstall) = options.open(uninstall_path) else {
                continue;
            };
            let Ok(keys) = uninstall.keys() else {
                continue;
            };
            for name in keys {
                let Ok(key) = options.open(format!(r"{uninstall_path}\{name}")) else {
                    continue;
                };
                let Ok(display_name) = key.get_string("DisplayName") else {
                    continue;
                };
                if is_product(&display_name.to_ascii_lowercase())
                    && let Ok(location) = key.get_string("InstallLocation")
                    && let Some(file) = in_directories(
                        [PathBuf::from(location.trim().trim_matches('"'))],
                        installed_paths,
                    )
                {
                    return Some(file);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_path_uses_windows_separators() {
        let path = Path::new(r"C:\Users\Example\Programs/QuickLook\QuickLook.exe");
        assert_eq!(
            display_path(path),
            r"C:\Users\Example\Programs\QuickLook\QuickLook.exe"
        );
        assert!(path.to_string_lossy().contains('/'));
    }
}
