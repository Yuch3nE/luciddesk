//! Application graphics and interoperation with the Canvas and generated bindings.
pub use dwm::{
    DWM_WINDOW_CORNER_PREFERENCE,
    DWMNCRP_DISABLED, DWMSBT_NONE, DWMWA_BORDER_COLOR, DWMWA_NCRENDERING_POLICY,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND, MARGINS,
};
#[cfg(test)]
pub use dwm::DWMWA_USE_HOSTBACKDROPBRUSH;
use windows::Win32::Foundation::HWND;
use windows::core::{Error, HRESULT, Interface, Result};

#[allow(
    dead_code,
    non_snake_case,
    non_upper_case_globals,
    non_camel_case_types,
    clippy::upper_case_acronyms
)]
mod dcomp {
    include!("bindings/dcomp.rs");
}

#[allow(
    dead_code,
    non_snake_case,
    non_upper_case_globals,
    non_camel_case_types
)]
mod dwm {
    include!("bindings/dwm.rs");
}

mod layer;
pub(super) use layer::Layer;
pub(super) use luciddesk_window::composition::GpuDevice;

/// Declare after the COM/OLE apartment and before any windows or renderers.
/// DXGI may unload helper DLLs on final release; doing that from a Windows TLS
/// destructor during process shutdown can raise DXGI_ERROR_INVALID_CALL.
pub(super) struct GraphicsLifetime;

impl Drop for GraphicsLifetime {
    fn drop(&mut self) {
        crate::pane::render_trace(format_args!("shutdown: graphics caches begin"));
        super::menu_idle::cancel();
        crate::plugins::shutdown();
        super::label::clear_thread_cache();
        super::acrylic::clear_thread_cache();
        layer::clear_thread_cache();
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
    super::acrylic::clear_thread_cache();
    layer::clear_thread_cache();
    true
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
            hwnd.0.cast(),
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
    HRESULT(unsafe { dwm::DwmExtendFrameIntoClientArea(hwnd.0.cast(), margins) }).ok()
}

pub(super) fn create_layer(
    hwnd: HWND,
    dxgi: &windows::Win32::Graphics::Dxgi::IDXGIDevice,
    content: &windows::Win32::Graphics::Dxgi::IDXGISwapChain1,
    opacity: f32,
    above_children: bool,
) -> Result<Layer> {
    unsafe { Layer::new(hwnd.0, dxgi.into(), content.into(), opacity, above_children) }
}

/// QueryInterface returns an owned reference without transferring the source's ownership.
pub fn native_interface<T: Interface>(source: &impl windows_core::Interface) -> Result<T> {
    source.cast()
}

pub fn canvas_result<T>(result: windows_core::Result<T>) -> Result<T> {
    result.map_err(|error| Error::from_hresult(HRESULT(error.code().0)))
}

#[cfg(test)]
mod shutdown_tests {
    use super::*;

    #[test]
    fn graphics_caches_release_before_apartment_and_process_exit() {
        const CHILD: &str = "LUCIDDESK_GRAPHICS_SHUTDOWN_TEST";
        if std::env::var_os(CHILD).is_some() {
            let _apartment = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
            let graphics = GraphicsLifetime;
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
            drop(graphics);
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
