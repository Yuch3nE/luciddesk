//! Keep the D3D11 device, Direct2D contexts and DXGI swap chains on one adapter.
use super::{GPU_DEVICE, MASK_CACHE, PREFER_WARP};
use luciddesk_core::{GraphicsPreferences, RenderMode};
use std::{cell::RefCell, rc::Rc};
use windows::{
    Win32::{
        Foundation::{E_FAIL, HMODULE},
        Graphics::{
            Direct2D::{
                D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
                D2D1CreateFactory, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1,
            },
            Direct3D::{
                D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN,
                D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
            },
            Direct3D11::{
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
                ID3D11Device,
            },
            Dxgi::{
                Common::{
                    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
                },
                DXGI_ERROR_NOT_FOUND, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIAdapter, IDXGIAdapter1, IDXGIDevice,
                IDXGIFactory2, IDXGISwapChain1,
            },
        },
    },
    core::{Interface, Result},
    gpu,
};

thread_local! {
    static PREFERENCES: RefCell<GraphicsPreferences> = const { RefCell::new(GraphicsPreferences {
        mode: RenderMode::Auto, adapter: String::new(),
    }) };
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterChoice {
    pub id: String,
    pub name: String,
}

// DXGI ordinals and LUIDs can change across boots. On drivers without a PnP
// key, distinguish equal hardware IDs within their model, not the entire list.
fn adapters() -> Result<Vec<(AdapterChoice, IDXGIAdapter1)>> {
    let mut result = Vec::<(AdapterChoice, IDXGIAdapter1)>::new();
    for adapter in gpu::hardware_adapters()? {
        let desc = &adapter.desc;
        let id = adapter.physical_id.unwrap_or_else(|| {
            let prefix = format!(
                "dxgi:{:04x}:{:04x}:{:08x}:{:02x}:",
                desc.VendorId, desc.DeviceId, desc.SubSysId, desc.Revision
            );
            let index = result
                .iter()
                .filter(|(item, _)| item.id.starts_with(&prefix))
                .count();
            format!("{prefix}{index}")
        });
        if !result.iter().any(|(item, _)| item.id == id) {
            result.push((
                AdapterChoice {
                    id,
                    name: gpu::name(desc),
                },
                adapter.native,
            ));
        }
    }
    Ok(result)
}

/// Enumerate selectable GPUs. Do not retain native adapter handles in a menu.
///
/// # Errors
/// Returns the error from DXGI discovery.
pub fn adapter_choices() -> Result<Vec<AdapterChoice>> {
    Ok(adapters()?.into_iter().map(|(choice, _)| choice).collect())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphicsStatus {
    pub name: String,
    pub software: bool,
    pub fallback: bool,
    pub forced: bool,
}

struct Device {
    d3d: ID3D11Device,
    d2d: ID2D1Device,
    factory: IDXGIFactory2,
    name: String,
    software: bool,
}

/// The UI thread owns the single-threaded D2D device.
#[derive(Clone)]
pub struct GpuDevice {
    inner: Rc<Device>,
    fallback: bool,
    forced: bool,
}

impl GpuDevice {
    /// # Errors
    /// Returns the driver error if the default hardware device cannot be created.
    pub fn new() -> Result<Self> {
        Self::open(D3D_DRIVER_TYPE_HARDWARE, None)
    }

    /// # Errors
    /// Returns the driver error if the software rasterizer is unavailable.
    pub fn new_warp() -> Result<Self> {
        Self::open(D3D_DRIVER_TYPE_WARP, None)
    }

    fn hardware(id: &str, on_fallback: &mut impl FnMut(&windows_core::Error)) -> Result<Self> {
        if id.is_empty() {
            return Self::new();
        }
        Self::selected(id).or_else(|error| {
            on_fallback(&error);
            Ok(Self {
                fallback: true,
                ..Self::new()?
            })
        })
    }

    fn selected(id: &str) -> Result<Self> {
        let (_, adapter) = adapters()?
            .into_iter()
            .find(|(gpu, _)| gpu.id == id)
            .ok_or(DXGI_ERROR_NOT_FOUND)?;
        Self::open(D3D_DRIVER_TYPE_UNKNOWN, Some(&adapter))
    }

    fn open(driver: D3D_DRIVER_TYPE, adapter: Option<&IDXGIAdapter>) -> Result<Self> {
        // Match Canvas's BGRA, feature level and threading settings. D3D11
        // requires UNKNOWN when an explicit IDXGIAdapter is supplied.
        let mut device = None;
        unsafe {
            D3D11CreateDevice(
                adapter,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&raw mut device),
                None,
                None,
            )?;
            let d3d = device.ok_or(E_FAIL)?;
            let dxgi: IDXGIDevice = d3d.cast()?;
            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = d2d_factory.CreateDevice(&dxgi)?;
            let actual = dxgi.GetAdapter()?;
            let factory = actual.GetParent()?;
            let desc = actual.cast::<IDXGIAdapter1>()?.GetDesc1()?;
            let inner = Rc::new(Device {
                d3d,
                d2d,
                factory,
                name: gpu::name(&desc),
                software: driver == D3D_DRIVER_TYPE_WARP || gpu::is_software(&desc),
            });
            Ok(Self {
                inner,
                fallback: false,
                forced: false,
            })
        }
    }

    #[must_use]
    pub fn d3d_device(&self) -> &ID3D11Device {
        &self.inner.d3d
    }

    #[must_use]
    pub fn is_software(&self) -> bool {
        self.inner.software
    }

    /// # Errors
    /// Returns the Direct2D context creation error.
    pub fn create_context(&self) -> Result<ID2D1DeviceContext> {
        unsafe {
            self.inner
                .d2d
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
        }
    }

    /// # Errors
    /// Returns the DXGI error for an unsupported surface or a removed device.
    pub fn create_swap_chain(&self, width: u32, height: u32) -> Result<IDXGISwapChain1> {
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        unsafe {
            // Win10 WARP can retain an event per transient swap chain when a
            // live pane has just presented. Submit its pending work before
            // creating the next chain, without waiting on the UI thread.
            if self.inner.software && super::windows_before_11() {
                self.inner.d3d.GetImmediateContext()?.Flush();
            }
            self.inner
                .factory
                .CreateSwapChainForComposition(&self.inner.d3d, &raw const desc, None)
        }
    }

    /// Existing surfaces release their buffers before switching to another device.
    #[must_use]
    pub fn is_current(&self) -> bool {
        GPU_DEVICE.with_borrow(|slot| {
            slot.as_ref()
                .is_some_and(|other| Rc::ptr_eq(&self.inner, &other.inner))
        })
    }
}

#[must_use]
pub fn graphics_status() -> Option<GraphicsStatus> {
    GPU_DEVICE.with_borrow(|slot| {
        slot.as_ref().map(|device| GraphicsStatus {
            name: device.inner.name.clone(),
            software: device.inner.software,
            fallback: device.fallback,
            forced: device.forced,
        })
    })
}

fn invalidate_device() {
    super::layer::clear_thread_cache();
    MASK_CACHE.with_borrow_mut(std::collections::HashMap::clear);
    drop(GPU_DEVICE.take());
}

/// Keep the chosen GPU dormant while using software rendering.
/// Returns true when existing surfaces need to be recreated.
#[must_use]
pub fn configure_graphics(preferences: GraphicsPreferences) -> bool {
    let changed = PREFERENCES.with_borrow_mut(|old| {
        let changed = old.mode != preferences.mode
            || (preferences.mode != RenderMode::Software && old.adapter != preferences.adapter);
        *old = preferences;
        changed
    });
    if changed {
        invalidate_device();
    }
    changed
}

pub(super) fn clear_preferences() {
    PREFERENCES.take();
}

fn create_device(mut on_fallback: impl FnMut(&windows_core::Error)) -> Result<GpuDevice> {
    let override_value = std::env::var_os("LUCIDDESK_RENDERER");
    let forced = override_value
        .as_deref()
        .is_some_and(|value| value.eq_ignore_ascii_case("warp"));
    let prefs = PREFERENCES.with_borrow(Clone::clone);
    if forced || prefs.mode == RenderMode::Software {
        return Ok(GpuDevice {
            forced,
            ..GpuDevice::new_warp()?
        });
    }

    // Automatic acceleration keeps the low-refresh monitor on WARP. When
    // hardware is used, the GPU selection applies independently of that policy.
    let prefer_warp =
        prefs.mode == RenderMode::Auto && PREFER_WARP.get() && override_value.is_none();
    let preferred = if prefer_warp {
        GpuDevice::new_warp()
    } else {
        GpuDevice::hardware(&prefs.adapter, &mut on_fallback)
    };
    preferred.or_else(|error| {
        on_fallback(&error);
        let mut backup = if prefer_warp {
            GpuDevice::hardware(&prefs.adapter, &mut on_fallback)?
        } else {
            GpuDevice::new_warp()?
        };
        backup.fallback = true;
        Ok(backup)
    })
}

/// # Errors
/// Returns the driver error if no compatible device can be created.
pub fn gpu_device_with_fallback_log(
    on_fallback: impl FnMut(&windows_core::Error),
) -> Result<GpuDevice> {
    if let Some(device) = GPU_DEVICE.with_borrow(Clone::clone) {
        if unsafe { device.d3d_device().GetDeviceRemovedReason() }.is_ok() {
            return Ok(device);
        }
        invalidate_device();
    }
    let device = create_device(on_fallback)?;
    GPU_DEVICE.set(Some(device.clone()));
    Ok(device)
}

/// # Errors
/// Returns the driver error if no compatible device can be created.
pub fn gpu_device() -> Result<GpuDevice> {
    gpu_device_with_fallback_log(|_| {})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composition::{ComApartment, clear_thread_cache};

    #[test]
    fn switches_devices_only_when_the_effective_preference_changes() {
        let _com = ComApartment::enter();
        clear_thread_cache();
        let mut prefs = GraphicsPreferences {
            mode: RenderMode::Software,
            adapter: String::new(),
        };
        assert!(configure_graphics(prefs.clone()));
        let software = gpu_device().unwrap();
        let active = graphics_status().unwrap();
        assert!(active.software && !active.fallback);
        prefs.adapter = "missing-device".into();
        assert!(!configure_graphics(prefs.clone()));
        assert!(software.is_current());

        prefs.mode = RenderMode::Hardware;
        assert!(configure_graphics(prefs));
        assert!(!software.is_current());
        assert!(graphics_status().is_none());
        let mut failures = 0;
        let current = gpu_device_with_fallback_log(|_| failures += 1).unwrap();
        let status = graphics_status().unwrap();
        if status.forced {
            assert!(status.software && !status.fallback && failures == 0);
        } else {
            assert!(status.fallback && failures >= 1);
        }
        eprintln!("Unavailable GPU: {status:?}");
        assert!(current.is_current());
        assert!(!configure_graphics(PREFERENCES.with_borrow(Clone::clone)));
        assert!(current.is_current());
        clear_thread_cache();
        assert_eq!(
            PREFERENCES.with_borrow(Clone::clone),
            GraphicsPreferences::default()
        );
    }

    #[test]
    fn explicit_adapter_matches_the_actual_d3d_device() {
        let _com = ComApartment::enter();
        let choices = adapters().unwrap();
        eprintln!("DXGI hardware adapter count: {}", choices.len());
        for (choice, adapter) in choices {
            let expected = unsafe { adapter.GetDesc1().unwrap() };
            assert!(!gpu::is_software(&expected));
            // A display-only adapter can enumerate but lack feature level 11.
            if GpuDevice::open(D3D_DRIVER_TYPE_UNKNOWN, Some(&adapter)).is_err() {
                continue;
            }
            let selected = GpuDevice::selected(&choice.id).unwrap();
            let dxgi: IDXGIDevice = selected.d3d_device().cast().unwrap();
            let actual = unsafe {
                dxgi.GetAdapter()
                    .unwrap()
                    .cast::<IDXGIAdapter1>()
                    .unwrap()
                    .GetDesc1()
                    .unwrap()
            };
            assert_eq!(expected.AdapterLuid, actual.AdapterLuid);
            assert!(!selected.inner.software);
            selected.create_context().unwrap();
            selected.create_swap_chain(64, 48).unwrap();
            eprintln!("Selected hardware: {}", selected.inner.name);
        }
    }
}
