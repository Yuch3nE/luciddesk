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
}

impl ThemeApi {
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
    api()?;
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

fn configure(owner: HWND, mode: Mode) -> Option<i32> {
    let api = api()?;
    unsafe {
        let preferred = (api.preferred)(mode as i32);
        if let Some(allow) = api.allow_window {
            allow(owner, mode == Mode::Dark);
        }
        (api.flush)();
        Some(preferred)
    }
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
        (api.preferred)(Mode::AllowDark as i32);
        (api.flush)();
    }
    true
}

/// An explicit pane preference applies only to this popup tree. With no
/// override, resolve the Windows app theme when the host builds the menu.
pub fn apply_scoped(owner: HWND, dark_override: Option<bool>) -> Option<ScopedTheme> {
    menu_mode(dark_override)?.apply_scoped(owner)
}

impl Mode {
    pub(super) fn apply_scoped(self, owner: HWND) -> Option<ScopedTheme> {
        Some(ScopedTheme {
            preferred: configure(owner, self)?,
            mode: self,
        })
    }
}

pub(super) fn set_popup_theme(popup: HWND, dark: bool) {
    if let Some(allow) = api().and_then(|api| api.allow_window) {
        unsafe { allow(popup, dark) };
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

// Shell extensions can change the process mode during the popup loop.
pub(super) fn popup_paint(popup: HWND, dark: bool) -> Option<ScopedTheme> {
    let api = api()?;
    let mode = if dark { Mode::Dark } else { Mode::Light };
    unsafe {
        let preferred = (api.preferred)(mode as i32);
        if preferred == mode as i32 {
            return None;
        }
        if let Some(allow) = api.allow_window {
            allow(popup, dark);
        } else if dark {
            dark_frame_fallback(popup);
        }
        (api.flush)();
        Some(ScopedTheme { preferred, mode })
    }
}

impl Drop for ScopedTheme {
    fn drop(&mut self) {
        if let Some(api) = api() {
            unsafe {
                (api.preferred)(self.preferred);
                (api.flush)();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_mode_requires_both_exports_but_window_opt_in_is_optional() {
        let Some(_) = api() else { return };
        unsafe {
            let module = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(
                windows_sys::w!("uxtheme.dll"),
            );
            let without = |skip| {
                ThemeApi::resolve(|id| {
                    assert!(matches!(id, 133 | 135 | 136));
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
        }
    }

    #[test]
    fn high_contrast_takes_priority_over_forced_and_system_themes() {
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
                assert_eq!((api.preferred)(other as i32), mode as i32);
                let paint = popup_paint(hwnd, dark).unwrap();
                assert_eq!(paint.mode, mode);
                assert!(popup_paint(hwnd, dark).is_none());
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
            for prior in [Mode::AllowDark as i32, Mode::Dark as i32, Mode::Light as i32] {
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
