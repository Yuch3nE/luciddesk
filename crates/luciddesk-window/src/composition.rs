//! Shared graphics devices, swap chains, offscreen targets, composition layers and masking.
use crate::materials::MaterialResources;
mod device;
mod layer;
mod target;
pub use layer::Layer;
pub use target::{Offscreen, SwapTarget, bitmap_properties};
mod readback;
mod tree;
pub use tree::VisualTree;
pub use readback::{BgraReadback, MappedRows, read_swap_bgra};
pub use device::{
    AdapterChoice, GpuDevice, GraphicsStatus, adapter_choices, configure_graphics, gpu_device,
    gpu_device_with_fallback_log, graphics_status,
};

pub mod host;

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
    sync::OnceLock,
};
use windows::{
    System::DispatcherQueueController,
    UI::Composition::{
        CompositionBitmapInterpolationMode, CompositionBrush,
        CompositionMaskBrush, CompositionNineGridBrush, CompositionRoundedRectangleGeometry,
        CompositionStretch, Compositor, ContainerVisual,
        SpriteVisual,
    },
    Win32::{
        Foundation::{S_FALSE, S_OK},
        Graphics::{
            Direct3D11::{ID3D11DeviceContext, ID3D11Texture2D},
            Dxgi::{IDXGIDevice3, IDXGISwapChain1},
        },
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            WinRT::{
                Composition::ICompositorInterop,
                CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
                DispatcherQueueOptions,
            },
        },
    },
    core::{Interface, Result},
};
use windows_numerics::Vector2;

struct CompositorRuntime {
    materials: Rc<MaterialResources>,
    _queue: DispatcherQueueController,
}

thread_local! {
    static COMPOSITOR: RefCell<Option<CompositorRuntime>> = const { RefCell::new(None) };
    static GPU_DEVICE: RefCell<Option<GpuDevice>> = const { RefCell::new(None) };
    static PREFER_WARP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static MASK_CACHE: RefCell<HashMap<(u32, u32), Weak<NineGridTexture>>> = RefCell::new(HashMap::new());
}

/// Ensures STA COM is initialized on the calling thread. If this guard initialized COM
/// (`S_OK`), it clears thread-local composition/GPU caches before calling `CoUninitialize`.
pub struct ComApartment {
    owned: bool,
    uninitialize: bool,
}

impl ComApartment {
    #[must_use]
    pub fn enter() -> Self {
        // WinRT factories are cached process-wide and can outlast a modal dialog's STA.
        static PROCESS_COM: OnceLock<()> = OnceLock::new();
        PROCESS_COM.get_or_init(|| {
            let _ = windows_core::init_mta();
        });
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            owned: hr == S_OK,
            uninitialize: hr == S_OK || hr == S_FALSE,
        }
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.owned {
            clear_thread_cache();
        }
        if self.uninitialize {
            unsafe { CoUninitialize() };
        }
    }
}

/// Release thread-local composition and GPU caches before COM/STA teardown.
pub fn clear_thread_cache() {
    PREFER_WARP.set(false);
    device::clear_preferences();
    layer::clear_thread_cache();
    MASK_CACHE.with_borrow_mut(HashMap::clear);
    if let Some(runtime) = COMPOSITOR.take() {
        // Close before COM drains pending dispatcher callbacks during STA teardown.
        let compositor = runtime.materials.compositor().clone();
        drop(runtime.materials);
        let _ = compositor.Close();
    }
    drop(GPU_DEVICE.take());
}

#[must_use]
pub fn has_cached_gpu_device() -> bool {
    GPU_DEVICE.with(|slot| slot.borrow().is_some())
}

/// Release unused driver buffers without creating a device or invalidating live surfaces.
pub fn trim_cached_gpu_device() {
    let device = GPU_DEVICE.with(|slot| slot.try_borrow().ok()?.clone());
    if let Some(device) = device
        && let Ok(dxgi) = device.d3d_device().cast::<IDXGIDevice3>()
    {
        unsafe { dxgi.Trim() };
    }
}

/// Shared UI-thread `Compositor` backed by a single `DispatcherQueueController`.
pub fn compositor() -> Result<Compositor> {
    Ok(material_resources()?.compositor().clone())
}

/// Share one set of effect factories per compositor, including nested dialogs.
/// Release the returned handle before clearing graphics caches on this thread.
///
/// # Errors
/// Returns the dispatcher or compositor initialization error on first use.
pub fn material_resources() -> Result<Rc<MaterialResources>> {
    COMPOSITOR.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(runtime) = slot.as_ref() {
            return Ok(Rc::clone(&runtime.materials));
        }
        const DISPATCHER_QUEUE_OPTIONS_SIZE: u32 = {
            assert!(size_of::<DispatcherQueueOptions>() <= u32::MAX as usize);
            #[allow(clippy::cast_possible_truncation)]
            {
                size_of::<DispatcherQueueOptions>() as u32
            }
        };
        let queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: DISPATCHER_QUEUE_OPTIONS_SIZE,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?
        };
        let materials = Rc::new(MaterialResources::new(Compositor::new()?));
        *slot = Some(CompositorRuntime {
            materials: Rc::clone(&materials),
            _queue: queue,
        });
        Ok(materials)
    })
}

/// Composition animation durations use 100-nanosecond ticks.
#[must_use]
pub fn time_span(duration: std::time::Duration) -> windows::Foundation::TimeSpan {
    windows::Foundation::TimeSpan {
        Duration: i64::try_from(duration.as_nanos() / 100).unwrap_or(i64::MAX),
    }
}

/// Control whether DWM plays native show/close/minimize transitions for a window.
pub fn set_window_transitions(hwnd: windows_sys::Win32::Foundation::HWND, enabled: bool) {
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
    let disabled = i32::from(!enabled);
    unsafe {
        DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED as u32,
            (&raw const disabled).cast(), size_of::<i32>() as u32);
    }
}

/// Let a custom-drawn window control its own first visible frame.
pub fn disable_window_transitions(hwnd: windows_sys::Win32::Foundation::HWND) {
    set_window_transitions(hwnd, false);
}

pub fn windows_before_11() -> bool {
    static DOWNLEVEL: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let os = windows_version::OsVersion::current();
        windows_version_before_11(os.major, os.build)
    });
    *DOWNLEVEL
}

fn windows_version_before_11(major: u32, build: u32) -> bool {
    (major, build) < (10, 22000)
}

pub fn commit_ready(compositor: &Compositor) -> Result<Box<dyn Fn() -> bool>> {
    let commit = compositor.RequestCommitAsync()?;
    Ok(Box::new(move || commit.Status().map_or(true, |status| status.0 != 0)))
}

/// Poll the first commit while the message loop keeps processing composition work.
pub struct FirstFrame {
    ready: Box<dyn Fn() -> bool>,
    started: std::time::Instant,
}

impl FirstFrame {
    pub fn new(ready: Box<dyn Fn() -> bool>) -> Self {
        Self { ready, started: std::time::Instant::now() }
    }

    pub fn ready(&self) -> bool {
        (self.ready)() || self.started.elapsed() >= std::time::Duration::from_millis(250)
    }
}

/// Set the default before creating any UI on a dedicated, low-refresh renderer thread.
/// Explicit renderer overrides take precedence. Device recreation keeps the preference.
pub fn prefer_warp_for_thread() {
    PREFER_WARP.set(true);
}

/// Generate a `(2*cap + 2) x (2*cap + 2)` premultiplied BGRA alpha mask whose four
/// `cap x cap` corners have exact 8x8 stratified supersampled circular coverage.
/// Wrapped in a `CompositionNineGridBrush` with `inset = cap`, the corners map 1:1
/// to physical pixels at any window size without `dwmcore` polygon tessellation.
pub(crate) fn supersampled_corner_mask(cap: u32, radius: f32) -> Vec<u32> {
    let side = (cap * 2 + 2) as usize;
    let mut pixels = vec![0xffff_ffffu32; side * side];
    let r2 = radius * radius;
    let cap_usize = cap as usize;
    for y in 0..cap_usize {
        for x in 0..cap_usize {
            let cx = x as f32 + 0.5;
            let cy = y as f32 + 0.5;
            let dx = (radius - cx).max(0.0);
            let dy = (radius - cy).max(0.0);
            let d = dx.hypot(dy) - radius;
            let a = if d <= -0.75 {
                255u8
            } else if d >= 0.75 {
                0u8
            } else {
                let mut hits = 0u32;
                for sy in 0..8 {
                    let py = y as f32 + (sy as f32 + 0.5) / 8.0;
                    let qy = (radius - py).max(0.0);
                    for sx in 0..8 {
                        let px = x as f32 + (sx as f32 + 0.5) / 8.0;
                        let qx = (radius - px).max(0.0);
                        if qx * qx + qy * qy <= r2 {
                            hits += 1;
                        }
                    }
                }
                ((hits * 255 + 32) / 64) as u8
            };
            let pixel = u32::from_le_bytes([a, a, a, a]);
            let rx = side - 1 - x;
            let by = side - 1 - y;
            pixels[y * side + x] = pixel;
            pixels[y * side + rx] = pixel;
            pixels[by * side + x] = pixel;
            pixels[by * side + rx] = pixel;
        }
    }
    pixels
}

pub struct NineGridTexture {
    _swap: IDXGISwapChain1,
    context: ID3D11DeviceContext,
    nine_grid: CompositionNineGridBrush,
}

impl NineGridTexture {
    fn shared(compositor: &Compositor, cap: u32, radius: f32) -> Result<Rc<Self>> {
        let key = (cap, radius.to_bits());
        MASK_CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            if let Some(existing) = cache.get(&key).and_then(Weak::upgrade) {
                return Ok(existing);
            }
            let texture = Rc::new(Self::upload(compositor, cap, &supersampled_corner_mask(cap, radius))?);
            cache.retain(|_, weak| weak.strong_count() > 0);
            cache.insert(key, Rc::downgrade(&texture));
            Ok(texture)
        })
    }

    pub fn brush(&self) -> &CompositionNineGridBrush {
        &self.nine_grid
    }

    /// Upload a square of premultiplied BGRA with a stretchable 2x2 center.
    pub fn upload(compositor: &Compositor, cap: u32, pixels: &[u32]) -> Result<Self> {
        Self::upload_insets(compositor, [cap, cap, cap, cap], false, pixels)
    }

    /// Upload a premultiplied BGRA nine-grid with asymmetric `[left, top, right, bottom]`
    /// insets around a stretchable 2x2 center. Set `hollow` to skip center rasterization.
    pub fn upload_insets(
        compositor: &Compositor,
        [left, top, right, bottom]: [u32; 4],
        hollow: bool,
        pixels: &[u32],
    ) -> Result<Self> {
        let width = left
            .checked_add(right)
            .and_then(|v| v.checked_add(2))
            .filter(|&v| v <= 16384)
            .ok_or(windows::Win32::Foundation::E_INVALIDARG)?;
        let height = top
            .checked_add(bottom)
            .and_then(|v| v.checked_add(2))
            .filter(|&v| v <= 16384)
            .ok_or(windows::Win32::Foundation::E_INVALIDARG)?;
        if (width as usize).checked_mul(height as usize) != Some(pixels.len()) {
            return Err(windows::Win32::Foundation::E_INVALIDARG.into());
        }
        let device = gpu_device()?;
        let context = unsafe { device.d3d_device().GetImmediateContext()? };
        let present = device.create_swap_chain(width, height)?;
        unsafe {
            let buffer: ID3D11Texture2D = present.GetBuffer(0)?;
            context.UpdateSubresource(&buffer, 0, None, pixels.as_ptr().cast(), width * 4, 0);
            present.Present(0, Default::default()).ok()?;
        }
        let interop: ICompositorInterop = compositor.cast()?;
        let surface = unsafe { interop.CreateCompositionSurfaceForSwapChain(&present)? };
        let surface_brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
        surface_brush.SetStretch(CompositionStretch::Fill)?;
        surface_brush.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::NearestNeighbor)?;
        let nine_grid = compositor.CreateNineGridBrush()?;
        nine_grid.SetSource(&surface_brush)?;
        nine_grid.SetInsetsWithValues(left as f32, top as f32, right as f32, bottom as f32)?;
        if hollow {
            nine_grid.SetIsCenterHollow(true)?;
        }
        Ok(Self {
            _swap: present,
            context,
            nine_grid,
        })
    }
}

impl Drop for NineGridTexture {
    fn drop(&mut self) {
        let _ = self.nine_grid.SetSource(None::<&CompositionBrush>);
        unsafe {
            self.context.ClearState();
            self.context.Flush();
        }
    }
}

/// Unified exact 8x8 supersampled rounded-corner mask shared across all composition
/// windows on the UI thread by `(cap, radius)`. Avoids `dwmcore`'s coarse polygon
/// tessellation on `RectangleClip`/`GeometricClip` while keeping VRAM & SwapChain
/// overhead constant regardless of how many panes share the same corner radius.
#[derive(Default)]
pub struct RoundedMask {
    texture: Option<Rc<NineGridTexture>>,
    bounds: Option<(u32, u32, f32)>,
}

impl RoundedMask {
    /// Update the rounded mask for `(width, height, radius)` in physical pixels.
    /// Returns `Ok(true)` only when the active mask brush itself changed (radius
    /// changed or toggled between rounded and square); pure window resizes with
    /// an unchanged radius reuse the existing NineGrid mask with zero work.
    pub fn update(
        &mut self,
        compositor: &Compositor,
        width: u32,
        height: u32,
        radius: f32,
    ) -> Result<bool> {
        let radius = radius.clamp(0.0, (width as f32 * 0.5).min(height as f32 * 0.5));
        let bounds = (width, height, radius);
        if self.bounds == Some(bounds) {
            return Ok(false);
        }
        let previous = self.texture.as_ref().map(Rc::as_ptr);
        let cap = (radius.ceil() as u32).min(width / 2).min(height / 2);
        if radius > 0.0 && cap > 0 {
            self.texture = Some(NineGridTexture::shared(compositor, cap, radius)?);
        } else {
            self.texture = None;
        }
        self.bounds = Some(bounds);
        Ok(self.texture.as_ref().map(Rc::as_ptr) != previous)
    }

    #[must_use]
    pub fn active(&self) -> bool {
        self.texture.is_some()
    }

    #[must_use]
    pub fn mask_brush(&self) -> Option<CompositionBrush> {
        self.texture
            .as_ref()
            .and_then(|texture| texture.nine_grid.cast::<CompositionBrush>().ok())
    }

    /// Wrap `source` in a `CompositionMaskBrush` when rounding is active, or return
    /// `source` unwrapped when square (`radius == 0`).
    pub fn apply_to_visual(
        &self,
        compositor: &Compositor,
        visual: &SpriteVisual,
        mask_slot: &mut Option<CompositionMaskBrush>,
        source: Option<&CompositionBrush>,
    ) -> Result<()> {
        if let Some(mask) = self.mask_brush() {
            let mask_brush = match mask_slot.as_ref() {
                Some(existing) => existing.clone(),
                None => {
                    let created = compositor.CreateMaskBrush()?;
                    *mask_slot = Some(created.clone());
                    created
                }
            };
            mask_brush.SetMask(&mask)?;
            if let Some(source) = source {
                mask_brush.SetSource(source)?;
                visual.SetBrush(&mask_brush)
            } else {
                let _ = mask_brush.SetSource(None::<&CompositionBrush>);
                visual.SetBrush(None::<&CompositionBrush>)
            }
        } else {
            if let Some(mask_brush) = mask_slot.as_ref() {
                let _ = mask_brush.SetSource(None::<&CompositionBrush>);
            }
            match source {
                Some(source) => visual.SetBrush(source),
                None => visual.SetBrush(None::<&CompositionBrush>),
            }
        }
    }

    #[must_use]
    pub fn bounds(&self) -> Option<(u32, u32, f32)> {
        self.bounds
    }

    pub fn detach(&mut self) {
        self.texture = None;
        self.bounds = None;
    }
}

/// Rectangular reveal band layered over the rounded masks while a flyout splits open.
#[derive(Default)]
pub struct RevealClip {
    inner: Option<(CompositionRoundedRectangleGeometry, windows::UI::Composition::CompositionGeometricClip)>,
}

impl RevealClip {
    pub fn apply(
        &mut self,
        compositor: &Compositor,
        visual: &ContainerVisual,
        width: f32,
        top: f32,
        height: f32,
    ) -> Result<()> {
        let (geometry, _clip) = match &self.inner {
            Some(value) => value.clone(),
            None => {
                let geometry = compositor.CreateRoundedRectangleGeometry()?;
                let clip = compositor.CreateGeometricClipWithGeometry(&geometry)?;
                visual.SetClip(&clip)?;
                self.inner = Some((geometry.clone(), clip.clone()));
                (geometry, clip)
            }
        };
        geometry.SetOffset(Vector2 { x: 0.0, y: top })?;
        geometry.SetSize(Vector2 { x: width, y: height })?;
        Ok(())
    }

    pub fn clear(&mut self, visual: &ContainerVisual) -> Result<()> {
        if self.inner.take().is_some() {
            visual.SetClip(None::<&windows::UI::Composition::CompositionClip>)?;
        }
        Ok(())
    }
}

/// Geometric fallback when `CompositionMaskBrush` cannot be used.
#[derive(Default)]
pub struct GeometricClip {
    inner: Option<(CompositionRoundedRectangleGeometry, (u32, u32, f32))>,
}

impl GeometricClip {
    pub fn apply(
        &mut self,
        compositor: &Compositor,
        visual: &ContainerVisual,
        width: u32,
        height: u32,
        radius: f32,
    ) -> Result<()> {
        let radius = radius.clamp(0.0, (width as f32 * 0.5).min(height as f32 * 0.5));
        let bounds = (width, height, radius);
        if self.inner.as_ref().is_some_and(|(_, old)| *old == bounds) {
            return Ok(());
        }
        let geometry = if let Some((geometry, _)) = &self.inner {
            geometry.clone()
        } else {
            compositor.CreateRoundedRectangleGeometry()?
        };
        geometry.SetSize(Vector2 {
            x: width as f32,
            y: height as f32,
        })?;
        geometry.SetCornerRadius(Vector2 {
            x: radius,
            y: radius,
        })?;
        if self.inner.is_none() {
            let clip = compositor.CreateGeometricClipWithGeometry(&geometry)?;
            visual.SetClip(&clip)?;
        }
        self.inner = Some((geometry, bounds));
        Ok(())
    }

    #[must_use]
    pub fn bounds(&self) -> Option<(u32, u32, f32)> {
        self.inner.as_ref().map(|(_, bounds)| *bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_neither_initializes_nor_replaces_the_shared_device() {
        let _com = ComApartment::enter();
        clear_thread_cache();
        trim_cached_gpu_device();
        assert!(!has_cached_gpu_device());
        prefer_warp_for_thread();
        let device = gpu_device_with_fallback_log(|_| {}).unwrap();
        trim_cached_gpu_device();
        let reused = gpu_device_with_fallback_log(|_| {}).unwrap();
        assert_eq!(device.d3d_device().as_raw(), reused.d3d_device().as_raw());
        clear_thread_cache();
    }

    #[test]
    fn warp_preference_is_thread_local_and_cleared_with_graphics() {
        prefer_warp_for_thread();
        assert!(PREFER_WARP.get());
        assert!(!std::thread::spawn(|| PREFER_WARP.get()).join().unwrap());
        clear_thread_cache();
        assert!(!PREFER_WARP.get());
    }

    #[test]
    fn detects_windows_11_by_build_number() {
        assert!(windows_version_before_11(10, 19045));
        assert!(!windows_version_before_11(10, 22000));
    }


    #[test]
    fn supersampled_mask_produces_true_circular_curve_without_flat_chords() {
        let mask = supersampled_corner_mask(12, 12.0);
        let side = 26usize;
        let alpha = |x: usize, y: usize| (mask[y * side + x] >> 24) as u8;
        // Outside corner is clear, center is opaque.
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(12, 12), 255);
        // Top row transitions quadratically (true circle), not linearly (polygon chord).
        let row0: Vec<u8> = (7..=12).map(|x| alpha(x, 0)).collect();
        let diffs: Vec<i16> = row0.windows(2).map(|w| i16::from(w[1]) - i16::from(w[0])).collect();
        assert!(diffs[0] > diffs[1] && diffs[1] > diffs[2], "expected true curved arc, got {row0:?}");
        // Exact 4-corner symmetry.
        for y in 0..12 {
            for x in 0..12 {
                let a = alpha(x, y);
                assert_eq!(alpha(side - 1 - x, y), a);
                assert_eq!(alpha(x, side - 1 - y), a);
                assert_eq!(alpha(side - 1 - x, side - 1 - y), a);
            }
        }
    }

    #[test]
    fn rounded_mask_applies_and_unwraps_cleanly_on_sprite_visual() {
        let _com = ComApartment::enter();
        let compositor = compositor().unwrap();
        let visual = compositor.CreateSpriteVisual().unwrap();
        let source: CompositionBrush = compositor.CreateColorBrush().unwrap().cast().unwrap();
        let mut mask = RoundedMask::default();
        let mut slot = None;
        assert!(mask.update(&compositor, 320, 200, 12.0).unwrap());
        assert!(mask.active());
        mask.apply_to_visual(&compositor, &visual, &mut slot, Some(&source)).unwrap();
        let applied: CompositionMaskBrush = visual.Brush().unwrap().cast().unwrap();
        assert_eq!(applied.Source().unwrap(), source);
        assert!(applied.Mask().is_ok());

        // Switching to square unwraps the source brush cleanly.
        assert!(mask.update(&compositor, 320, 200, 0.0).unwrap());
        assert!(!mask.active());
        mask.apply_to_visual(&compositor, &visual, &mut slot, Some(&source)).unwrap();
        assert_eq!(visual.Brush().unwrap(), source);
        mask.detach();
    }

    #[test]
    fn rounded_mask_shares_texture_across_windows_and_releases_when_unused() {
        let _com = ComApartment::enter();
        let compositor = compositor().unwrap();
        let mut first = RoundedMask::default();
        let mut second = RoundedMask::default();
        assert!(first.update(&compositor, 320, 200, 12.0).unwrap());
        assert!(second.update(&compositor, 640, 480, 12.0).unwrap());
        // Different window sizes with the same radius share one NineGrid/SwapChain.
        assert_eq!(first.mask_brush().unwrap(), second.mask_brush().unwrap());
        // Pure window resize with unchanged radius is a no-op (returns false).
        assert!(!first.update(&compositor, 500, 300, 12.0).unwrap());
        drop(first);
        drop(second);
        let key = (12u32, 12.0f32.to_bits());
        MASK_CACHE.with(|cache| {
            assert!(cache.borrow().get(&key).and_then(Weak::upgrade).is_none());
        });
    }

    #[test]
    fn geometric_clip_fallback_applies_and_updates_bounds() {
        let _com = ComApartment::enter();
        let compositor = compositor().unwrap();
        let visual = compositor.CreateContainerVisual().unwrap();
        let mut clip = GeometricClip::default();
        clip.apply(&compositor, &visual, 240, 160, 8.0).unwrap();
        assert_eq!(clip.bounds(), Some((240, 160, 8.0)));
        assert!(visual.Clip().is_ok());
        clip.apply(&compositor, &visual, 320, 200, 0.0).unwrap();
        assert_eq!(clip.bounds(), Some((320, 200, 0.0)));
    }

}
