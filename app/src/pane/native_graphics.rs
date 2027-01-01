//! Application graphics preferences, lifetime and failure reporting.
use windows_sys::Win32::Graphics::Dwm as dwm;
pub(super) use windows_sys::Win32::UI::Controls::MARGINS;
pub use dwm::{
    DWM_WINDOW_CORNER_PREFERENCE,
    DWMNCRP_DISABLED, DWMSBT_NONE, DWMWA_BORDER_COLOR, DWMWA_NCRENDERING_POLICY,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
};
#[cfg(test)]
pub use dwm::DWMWA_USE_HOSTBACKDROPBRUSH;
use windows::Win32::Foundation::HWND;
use windows::core::{HRESULT, Result};

pub(super) use luciddesk_window::composition::{GpuDevice, Layer};

/// Declare after the COM/OLE apartment and before any windows or renderers.
/// DXGI may unload helper DLLs on final release; doing that from a Windows TLS
/// destructor during process shutdown can raise DXGI_ERROR_INVALID_CALL.
pub(super) struct GraphicsLifetime;

impl Drop for GraphicsLifetime {
    fn drop(&mut self) {
        crate::pane::render_trace(format_args!("shutdown: graphics caches begin"));
        super::menu_idle::cancel();
        super::menu::clear_dismissing_popups();
        crate::plugins::shutdown();
        super::label::clear_thread_cache();
        super::canvas::clear_font_fallback();
        release_surface_caches();
        luciddesk_window::composition::clear_thread_cache();
        crate::pane::render_trace(format_args!("shutdown: graphics caches released"));
    }
}

pub(super) fn load(store: &luciddesk_storage::WorkspaceStore) -> std::result::Result<bool, String> {
    let preferences = store.graphics_preferences().map_err(|e| e.to_string())?;
    Ok(configure(preferences))
}

pub(super) fn configure(preferences: luciddesk_core::GraphicsPreferences) -> bool {
    if !luciddesk_window::composition::configure_graphics(preferences) {
        return false;
    }
    // Discard shared textures and DComp devices, keeping the dispatcher and HWNDs alive.
    release_surface_caches();
    true
}

fn release_surface_caches() {
    super::wallpaper::invalidate_wallpaper();
    super::menu::shadow::clear_thread_cache();
    super::backdrop::clear_thread_cache();
}

// Repeated power registrations and speculative wallpaper lookups retain
// handles on Windows 10 and on Windows 11 with software rendering. The Theme
// page can open before its first surface, so resolve the actual device here.
pub(super) fn limit_transient_resources() -> bool {
    luciddesk_window::composition::windows_before_11()
        || gpu_device().is_ok_and(|device| device.is_software())
}

/// All pane, flyout, settings, and dialog contexts on the UI thread share one graphics device.
pub fn gpu_device() -> Result<GpuDevice> {
    luciddesk_window::composition::gpu_device_with_fallback_log(|error| {
        luciddesk_diagnostics::log(
            luciddesk_diagnostics::Level::Warn,
            "pane.native_graphics",
            &format!("Preferred graphics device unavailable, trying fallback: {error}"),
        );
    })
}

/// # Safety
/// The attribute and value must match the DWM API's expected layout.
pub unsafe fn set_attribute<T>(hwnd: HWND, attribute: i32, value: &T) -> Result<()> {
    HRESULT(unsafe {
        dwm::DwmSetWindowAttribute(
            hwnd.0,
            attribute as u32,
            std::ptr::from_ref(value).cast(),
            size_of::<T>() as u32,
        )
    })
    .ok()
}

/// # Safety
/// The HWND must belong to a live window.
pub unsafe fn extend_frame(hwnd: HWND, margins: &MARGINS) -> Result<()> {
    HRESULT(unsafe { dwm::DwmExtendFrameIntoClientArea(hwnd.0, margins) }).ok()
}

#[cfg(test)]
mod shutdown_tests {
    use super::*;

    // Run in the isolated graphics process below. Handle counts include all
    // threads, so concurrently running unit tests would mask this regression.
    fn check_warp_swap_chain_retirement() {
        use crate::pane::test_support::ProcessResources;
        use luciddesk_window::composition::SwapTarget;
        use windows::Win32::Graphics::Dxgi::DXGI_PRESENT;

        let device = GpuDevice::new_warp().unwrap();
        let pane = SwapTarget::new(&device, 120, 96).unwrap();
        let cycle = || unsafe {
            pane.drawing().BeginDraw();
            pane.drawing().Clear(None);
            pane.drawing().EndDraw(None, None).unwrap();
            pane.swap().Present(0, DXGI_PRESENT::default()).ok().unwrap();
            // Opening a transient window after a pane repaint used to leave
            // one WARP event behind, even with no HWND or compositor involved.
            let transient = device.create_swap_chain(96, 64).unwrap();
            transient.Present(0, DXGI_PRESENT::default()).ok().unwrap();
        };
        for _ in 0..12 {
            cycle();
        }
        let warm = ProcessResources::current().handles;
        for _ in 0..48 {
            cycle();
        }
        let closed = ProcessResources::current().handles;
        assert!(closed <= warm + 8, "WARP handles grew from {warm} to {closed}");
    }

    #[test]
    fn graphics_caches_release_before_apartment_and_process_exit() {
        const CHILD: &str = "LUCIDDESK_GRAPHICS_SHUTDOWN_TEST";
        if std::env::var_os(CHILD).is_some() {
            let _apartment = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
            let graphics = GraphicsLifetime;
            if luciddesk_window::composition::windows_before_11() {
                check_warp_swap_chain_retirement();
            }
            for shared in [false, true] {
                use windows_sys::Win32::UI::WindowsAndMessaging::*;
                let window = windows_window::Window::new("Graphics shutdown regression")
                    .size(96, 64)
                    .style(WS_POPUP)
                    .ex_style(WS_EX_NOREDIRECTIONBITMAP)
                    .on_message(|_, msg, _, _| (msg == WM_DESTROY).then_some(0))
                    .create()
                    .unwrap();
                let hwnd = HWND(window.hwnd().cast());
                let mut surface = if shared {
                    super::super::composition::Surface::new_settings(hwnd)
                } else {
                    super::super::composition::Surface::new_with_opacity(hwnd, 1.0)
                }
                .unwrap();
                surface.material(hwnd, luciddesk_core::Backdrop::Acrylic).unwrap();
                surface.present(96, 64, &[255; 96 * 64 * 4]).unwrap();
            }
            assert!(luciddesk_window::composition::has_cached_gpu_device());
            let materials = std::rc::Rc::downgrade(
                &luciddesk_window::composition::material_resources().unwrap(),
            );
            assert!(materials.upgrade().is_some());
            drop(graphics);
            assert!(materials.upgrade().is_none(), "material resources outlived the graphics runtime");
            assert!(!luciddesk_window::composition::has_cached_gpu_device());
            return;
        }
        // Check the actual process exit: an in-process assertion cannot catch
        // a later crash from TLS destruction after the test has returned.
        for _ in 0..3 {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "pane::native_graphics::shutdown_tests::graphics_caches_release_before_apartment_and_process_exit",
                    "--test-threads=1", "--nocapture"])
                .env(CHILD, "1")
                .output().unwrap();
            assert!(
                output.status.success(),
                "graphics shutdown failed: {:?}\n{}\n{}",
                output.status,
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}
