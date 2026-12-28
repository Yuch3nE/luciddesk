//! Native HMENU theme opt-in. Unsupported builds keep Windows' default behavior.
//! uxtheme ordinals are undocumented; 135 changed ABI before Windows 10 1903.
use std::sync::OnceLock;
use windows::{
    UI::ViewManagement::{UIColorType, UISettings},
    Win32::System::WinRT::{
        RO_INIT_SINGLETHREADED, RoActivateInstance, RoInitialize, RoUninitialize,
    },
    core::{HSTRING, Interface, RuntimeName},
};
use windows_sys::Win32::{
    Foundation::{FARPROC, FreeLibrary, HWND},
    Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
    System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW},
    },
};

type PreferredMode = unsafe extern "system" fn(i32) -> i32;
type AllowWindow = unsafe extern "system" fn(HWND, bool) -> bool;
type Flush = unsafe extern "system" fn();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub(super) enum Mode {
    Default = 0,
    AllowDark = 1,
    Dark = 2,
    Light = 3,
}

struct ThemeApi {
    preferred: PreferredMode,
    flush: Flush,
    allow_window: Option<AllowWindow>,
    refresh_policy: Option<Flush>,
}

impl ThemeApi {
    // The setter returns the actual previous mode. A cached value could miss
    // changes made by Shell extensions during enumeration or painting.
    fn prefer(&self, mode: i32) -> i32 {
        unsafe {
            let previous = (self.preferred)(mode);
            if previous != mode {
                (self.flush)();
            }
            previous
        }
    }

    fn set_window(&self, hwnd: HWND, dark: bool) {
        if let Some(allow) = self.allow_window {
            unsafe { allow(hwnd, dark) };
        }
    }

    // SAFETY: the caller resolves these ordinals from the system uxtheme on a
    // compatible build and keeps it loaded as long as these pointers are used.
    unsafe fn resolve(lookup: impl Fn(usize) -> FARPROC) -> Option<Self> {
        type Proc = unsafe extern "system" fn() -> isize;
        // Changing the process preference without flushing the menu cache can
        // leave later popups in the wrong mode. Window opt-in is independent.
        let preferred = lookup(135)?;
        let flush = lookup(136)?;
        unsafe {
            Some(Self {
                preferred: std::mem::transmute::<Proc, PreferredMode>(preferred),
                flush: std::mem::transmute::<Proc, Flush>(flush),
                allow_window: lookup(133).map(|f| std::mem::transmute::<Proc, AllowWindow>(f)),
                refresh_policy: lookup(104).map(|f| std::mem::transmute::<Proc, Flush>(f)),
            })
        }
    }
}

const fn struct_size<T>() -> u32 {
    assert!(size_of::<T>() <= u32::MAX as usize);
    #[allow(clippy::cast_possible_truncation)]
    {
        size_of::<T>() as u32
    }
}

fn api() -> Option<&'static ThemeApi> {
    static API: OnceLock<Option<ThemeApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let version = windows_version::OsVersion::current();
        if version.major < 10 || version.build < 18362 {
            return None;
        }
        let module = LoadLibraryExW(
            windows_sys::w!("uxtheme.dll"),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if module.is_null() {
            return None;
        }
        // Keep the loader reference for the lifetime of the cached functions.
        let functions = ThemeApi::resolve(|id| GetProcAddress(module, id as *const u8));
        if functions.is_none() {
            FreeLibrary(module);
        }
        functions
    })
    .as_ref()
}

fn foreground_is_light(r: u8, g: u8, b: u8) -> bool {
    2 * u32::from(r) + 5 * u32::from(g) + u32::from(b) > 8 * 128
}

fn app_uses_dark() -> Option<bool> {
    // Menu STAs can shut down between calls. Avoid UISettings::new's static
    // factory cache, which can outlive the last apartment and Windows.UI.dll.
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() };
        }
    }

    unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }.ok()?;
    let _apartment = Apartment;
    let name = HSTRING::from(UISettings::NAME);
    let settings: UISettings = unsafe { RoActivateInstance(&name) }.ok()?.cast().ok()?;
    let color = settings.GetColorValue(UIColorType::Foreground).ok()?;
    Some(foreground_is_light(color.R, color.G, color.B))
}

fn select_mode(
    high_contrast: bool,
    dark_override: Option<bool>,
    read_dark: impl FnOnce() -> Option<bool>,
) -> Option<Mode> {
    if high_contrast {
        // Preserve the accessibility theme even if WinRT isn't available.
        Some(Mode::Default)
    } else if dark_override.or_else(read_dark)? {
        Some(Mode::Dark)
    } else {
        Some(Mode::Light)
    }
}

fn menu_mode(dark_override: Option<bool>) -> Option<Mode> {
    let mut contrast = HIGHCONTRASTW {
        cbSize: struct_size::<HIGHCONTRASTW>(),
        ..Default::default()
    };
    if unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            (&raw mut contrast).cast(),
            0,
        )
    } == 0
    {
        return None;
    }
    select_mode(
        contrast.dwFlags & HCF_HIGHCONTRASTON != 0,
        dark_override,
        app_uses_dark,
    )
}

pub struct ScopedTheme {
    preferred: i32,
    pub(super) mode: Mode,
}

/// Opts the current process into Windows' system dark mode (`AllowDark`) so
/// Shell-owned dialogs (file delete/empty-recycle-bin confirmations, progress,
/// properties) match Explorer while still honoring high-contrast mode and
/// allowing scoped per-menu overrides to restore this baseline on drop.
pub fn allow_process_dark_mode() -> bool {
    let Some(api) = api() else { return false };
    unsafe {
        if let Some(refresh) = api.refresh_policy {
            refresh();
        }
    }
    api.prefer(Mode::AllowDark as i32);
    true
}

/// Re-reads Windows' immersive dark-mode policy cache after a runtime system
/// theme change or before a long-lived menu worker invokes Shell UI.
pub fn refresh_process_dark_mode() {
    let Some(api) = api() else { return };
    unsafe {
        if let Some(refresh) = api.refresh_policy {
            refresh();
        }
        (api.flush)();
    }
}

/// Keep the original process preference until tracking ends, including
/// cancellation before the popup appears.
pub fn apply_scoped(owner: HWND, dark_override: Option<bool>) -> Option<ScopedTheme> {
    let api = api()?;
    let mode = menu_mode(dark_override)?;
    let preferred = api.prefer(mode as i32);
    api.set_window(owner, mode == Mode::Dark);
    Some(ScopedTheme { preferred, mode })
}

impl Mode {
    fn dark(self) -> Option<bool> {
        match self {
            Self::Default | Self::AllowDark => None,
            Self::Dark => Some(true),
            Self::Light => Some(false),
        }
    }

    pub(super) fn popup_created(self, popup: HWND, root: bool) {
        let Some(api) = api() else { return };
        if root {
            // Shell enumeration may have changed the preference. The outer
            // menu scope already owns its restoration.
            api.prefer(self as i32);
        }
        if let Some(dark) = self.dark() {
            api.set_window(popup, dark);
        }
    }

    // A reentrant paint must hand control back to the extension in its own mode.
    pub(super) fn popup_paint(self, popup: HWND) -> Option<ScopedTheme> {
        let dark = self.dark()?;
        let api = api()?;
        let preferred = api.prefer(self as i32);
        if preferred == self as i32 {
            return None;
        }
        api.set_window(popup, dark);
        if dark {
            dark_frame_fallback(popup);
        }
        Some(ScopedTheme {
            preferred,
            mode: self,
        })
    }
}

// DWM requires a created HWND. Never change the owner's frame as a fallback.
// On unsupported systems the popup keeps the native frame.
pub(super) fn dark_frame_fallback(popup: HWND) {
    if api().is_some_and(|api| api.allow_window.is_none()) {
        let dark = 1i32;
        unsafe {
            DwmSetWindowAttribute(
                popup,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&raw const dark).cast(),
                struct_size::<i32>(),
            );
        }
    }
}

impl Drop for ScopedTheme {
    fn drop(&mut self) {
        if let Some(api) = api() {
            api.prefer(self.preferred);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_process_mode_changes_flush_the_menu_cache() {
        use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering::Relaxed};
        static MODE: AtomicI32 = AtomicI32::new(Mode::AllowDark as i32);
        static FLUSHES: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "system" fn preferred(mode: i32) -> i32 {
            MODE.swap(mode, Relaxed)
        }
        unsafe extern "system" fn flush() {
            FLUSHES.fetch_add(1, Relaxed);
        }

        let api = ThemeApi {
            preferred,
            flush,
            allow_window: None,
            refresh_policy: None,
        };
        let original = api.prefer(Mode::Dark as i32);
        assert_eq!(original, Mode::AllowDark as i32);
        assert_eq!(api.prefer(Mode::Dark as i32), Mode::Dark as i32);
        api.prefer(original);
        assert_eq!(FLUSHES.load(Relaxed), 2);
    }

    #[test]
    fn process_mode_requires_both_exports_but_window_opt_in_is_optional() {
        let Some(_) = api() else { return };
        unsafe {
            let module = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(
                windows_sys::w!("uxtheme.dll"),
            );
            let without = |skip| {
                ThemeApi::resolve(|id| {
                    assert!(matches!(id, 104 | 133 | 135 | 136));
                    if id == skip {
                        None
                    } else {
                        GetProcAddress(module, id as *const u8)
                    }
                })
            };
            assert!(without(135).is_none());
            assert!(without(136).is_none());
            assert!(without(133).unwrap().allow_window.is_none());
            assert!(without(104).unwrap().refresh_policy.is_none());
        }
    }

    #[test]
    fn high_contrast_takes_priority_over_forced_and_system_themes() {
        assert_eq!(Mode::Default.dark(), None);
        assert_eq!(Mode::AllowDark.dark(), None);
        for preference in [None, Some(false), Some(true)] {
            assert_eq!(
                select_mode(true, preference, || panic!("unexpected query")),
                Some(Mode::Default)
            );
        }
    }

    #[test]
    fn only_a_system_theme_reads_windows_colors() {
        for (dark, mode) in [(false, Mode::Light), (true, Mode::Dark)] {
            assert_eq!(select_mode(false, None, || Some(dark)), Some(mode));
            assert_eq!(
                select_mode(false, Some(dark), || panic!("unexpected query")),
                Some(mode)
            );
        }
        assert_eq!(select_mode(false, None, || None), None);
    }

    #[test]
    fn light_foreground_indicates_a_dark_app_theme() {
        assert!(foreground_is_light(255, 255, 255));
        assert!(foreground_is_light(129, 129, 129));
        assert!(!foreground_is_light(128, 128, 128));
        assert!(!foreground_is_light(0, 0, 0));
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop and independent STA lifetimes"]
    fn theme_reads_survive_repeated_sta_shutdown() {
        for _ in 0..8 {
            assert!(std::thread::spawn(app_uses_dark).join().unwrap().is_some());
        }
    }

    #[test]
    #[ignore = "changes only the test process theme; run in a standalone native test process"]
    fn explicit_theme_survives_extension_paint_and_restores_the_host() {
        let Some(api) = api() else { return };
        let hwnd = std::ptr::null_mut();
        unsafe {
            let _restore = ScopedTheme {
                preferred: (api.preferred)(1),
                mode: Mode::Default,
            };
            for (dark, mode, other) in [
                (false, Mode::Light, Mode::Dark),
                (true, Mode::Dark, Mode::Light),
            ] {
                let scope = apply_scoped(hwnd, Some(dark)).unwrap();
                if scope.mode == Mode::Default {
                    // Windows high contrast wins over the requested appearance.
                    return;
                }
                assert_eq!(scope.mode, mode);
                // Enumeration changed the mode. Root creation must correct it
                // before the first paint, and cascades reuse that preference.
                assert_eq!((api.preferred)(other as i32), mode as i32);
                scope.mode.popup_created(hwnd, true);
                assert!(scope.mode.popup_paint(hwnd).is_none());
                scope.mode.popup_created(hwnd, false);
                assert_eq!((api.preferred)(other as i32), mode as i32);
                let paint = scope.mode.popup_paint(hwnd).unwrap();
                assert_eq!(paint.mode, mode);
                assert!(scope.mode.popup_paint(hwnd).is_none());
                drop(paint);
                assert_eq!((api.preferred)(mode as i32), other as i32);
                drop(scope);
                assert_eq!((api.preferred)(1), 1);
            }
        }
    }

    #[test]
    #[ignore = "changes only the test process theme; run in a standalone native test process"]
    fn scoped_theme_reads_system_preference_and_restores_previous_process_mode() {
        let Some(api) = api() else { return };
        unsafe {
            let _restore = ScopedTheme {
                preferred: (api.preferred)(1),
                mode: Mode::Default,
            };
            let expected = menu_mode(None).unwrap();
            for prior in [
                Mode::AllowDark as i32,
                Mode::Dark as i32,
                Mode::Light as i32,
            ] {
                (api.preferred)(prior);
                let scope = apply_scoped(std::ptr::null_mut(), None).unwrap();
                assert_eq!(
                    scope.mode, expected,
                    "process preference must not change the user's mode"
                );
                assert_eq!(scope.preferred, prior);
                drop(scope);
                assert_eq!(
                    (api.preferred)(Mode::AllowDark as i32),
                    prior,
                    "popup cleanup must restore the original process mode"
                );
            }
            // The restore check above leaves AllowDark active. Start from a different mode.
            (api.preferred)(Mode::Light as i32);
            assert!(allow_process_dark_mode());
            assert_eq!(
                (api.preferred)(Mode::AllowDark as i32),
                Mode::AllowDark as i32,
                "allow_process_dark_mode must install AllowDark for Shell dialogs"
            );
        }
    }
}
