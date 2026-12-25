//! Transparent content surface over the system-owned backdrop; no whole-window alpha.
#![allow(clippy::wildcard_imports)]
use super::native_graphics::*;
use luciddesk_core::Backdrop;
use windows::Win32::Foundation::HWND;

use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Error, Interface, Result};
use windows_canvas::{GpuDevice, SwapChain};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;

mod recovery;
pub(super) use recovery::PaintRecovery;

pub(super) const SYSTEM_EFFECTS_CHANGED: u32 =
    windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 205;

pub(super) use luciddesk_window::composition::windows_before_11 as downlevel_transient_windows;

struct TextSurface {
    visual: windows::UI::Composition::SpriteVisual,
    drawing: ID2D1DeviceContext,
    present: IDXGISwapChain1,
    swap: SwapChain,
    radius: f32,
    shown: std::cell::Cell<bool>,
}

impl Drop for TextSurface {
    fn drop(&mut self) {
        // The renderer may retain the context through a resize or device reset.
        // Release its reference to the old swap chain buffer immediately.
        use windows::Win32::Graphics::Direct2D::ID2D1Image;
        if let Ok(context) = native_interface::<ID2D1DeviceContext>(&self.drawing) {
            unsafe { context.SetTarget(None::<&ID2D1Image>) };
        }
    }
}

pub struct Surface {
    text: Option<TextSurface>,
    text_failed: bool,
    retry_at: std::cell::Cell<Option<std::time::Instant>>,
    hwnd: HWND,
    present: IDXGISwapChain1,
    partial_present: std::cell::Cell<bool>,
    rounded_backdrop: Option<HWND>,
    settings_region: Option<super::window::WindowShape>,
    disable_live_backdrop: bool,
    pane_shadow: Option<(bool, bool, super::interface_flags::SystemCorners)>,
    pub pane_border: bool,
    pub(super) auto_ink: bool,
    ink_source: Option<std::cell::RefCell<super::acrylic::refraction::Refraction>>,
    pub pane_corner_radius: f32,
    dark: bool,
    opacity: std::cell::Cell<f32>,
    acrylic: Option<super::acrylic::Acrylic>,
    device: GpuDevice,
    #[cfg(test)]
    context: ID3D11DeviceContext,
    drawing: ID2D1DeviceContext,
    layer: Option<Layer>,
    swap: SwapChain,
    material: Option<Backdrop>,
    effects_enabled: Option<bool>,
    pub native: bool,
}

impl Surface {
    #[cfg(test)]
    pub(super) fn has_glass(&self) -> bool {
        self.acrylic.as_ref().is_some_and(super::acrylic::Acrylic::has_glass)
    }

    #[cfg(test)]
    pub(super) fn has_host_backdrop(&self) -> bool {
        self.acrylic.as_ref().is_some_and(super::acrylic::Acrylic::has_host_backdrop)
    }

    #[cfg(test)]
    pub(super) fn defer_frame_for_test(&self, duration: std::time::Duration) {
        self.retry_at.set(Some(std::time::Instant::now() + duration));
    }

    pub fn current_opacity(&self) -> f32 {
        self.opacity.get()
    }

    pub(super) fn retire(self) {
        if let Some(layer) = &self.layer { let _ = layer.detach(); }
        if let Some(acrylic) = &self.acrylic { let _ = acrylic.detach(); }
        let immediate = native_interface::<ID3D11Device>(self.device.d3d_device())
            .and_then(|device| unsafe { device.GetImmediateContext() });
        drop(self);
        if let Ok(immediate) = immediate {
            // A hidden pane may reopen on the same HWND. Drain D3D11's deferred
            // swap-chain destruction once the compositor and D2D references are gone.
            unsafe {
                immediate.ClearState();
                immediate.Flush();
            }
        }
    }
    /// Suppress the DWM non-client frame; forced system rounding can still cast a shadow.
    fn disable_window_shadow(hwnd: HWND) -> Result<()> {
        let policy = DWMNCRP_DISABLED;
        unsafe { set_attribute(hwnd, DWMWA_NCRENDERING_POLICY, &policy) }
    }

    pub fn opacity(&self, opacity: f32) -> Result<()> {
        if self.opacity.get() == opacity {
            return Ok(());
        }
        crate::pane::render_debug::render_trace(format_args!("hwnd={:?} opacity {} -> {opacity}", self.hwnd, self.opacity.get()));
        if let Some(layer) = &self.layer {
            layer.opacity(opacity)?;
        }
        if let Some(acrylic) = &self.acrylic {
            acrylic.opacity(opacity)?;
        }
        if let Some(layer) = &self.layer {
            layer.commit()?;
        }
        self.opacity.set(opacity);
        Ok(())
    }
    #[cfg(test)]
    pub fn new(hwnd: HWND) -> Result<Self> {
        Self::new_with_opacity(hwnd, 1.0)
    }

    pub fn commit_ready(&self) -> Result<Box<dyn Fn() -> bool>> {
        if let Some(acrylic) = &self.acrylic {
            acrylic.commit_ready()
        } else {
            Ok(Box::new(|| true))
        }
    }

    pub fn new_settings(hwnd: HWND) -> Result<Self> {
        // Keep native inline text fields above the settings visuals.
        Self::disable_window_shadow(hwnd)?;
        let mut surface = Self::create(hwnd, 1.0, gpu_device()?, true, false, DWMWCP_DONOTROUND)?;
        surface.disable_live_backdrop = !luciddesk_window::composition::transient_backdrop_enabled();
        surface.rounded_backdrop = Some(hwnd);
        surface.pane_corner_radius = 0.0;
        surface.settings_region = Some(if surface.layer.is_some() {
            super::window::WindowShape::custom()
        } else {
            // The downlevel region is needed only if the alpha mask fails.
            unsafe {
                windows_sys::Win32::Graphics::Gdi::SetWindowRgn(hwnd.0, std::ptr::null_mut(), 0);
            }
            super::window::WindowShape::default()
        });
        Ok(surface)
    }

    pub fn new_flyout(hwnd: HWND, initial_opacity: f32) -> Result<Self> {
        luciddesk_window::composition::disable_window_transitions(hwnd.0);
        let mut surface = Self::create(hwnd, initial_opacity, gpu_device()?, true, true, DWMWCP_DONOTROUND)?;
        Self::disable_system_frame(hwnd)?;
        surface.disable_live_backdrop = !luciddesk_window::composition::transient_backdrop_enabled();
        surface.rounded_backdrop = Some(hwnd);
        surface.pane_corner_radius = super::menu::CORNER_RADIUS;
        Ok(surface)
    }

    /// Each popup has fixed bounds. Install the clip once, before its first presentation.
    pub(super) fn inset_file_menu_material(&self, width: u32, height: u32, scale: f32) {
        if let Some(tree) = &self.acrylic
            && let Err(error) = tree.inset_file_menu_material(width, height, scale)
        {
            // Keep the full material and draw the rim over it if geometric clips fail.
            crate::pane::render_debug::render_trace(format_args!("file menu backdrop clip: {error}"));
        }
    }

    /// Attach after the first paint so the shadow uses the final rounded mask.
    pub(super) fn show_file_menu_shadow(&mut self) -> Result<()> {
        if self.layer.is_none()
            && let Some(tree) = &mut self.acrylic
            && tree.show_menu_shadow().is_ok()
        {
            return Ok(());
        }
        self.enable_file_menu_shadow()
    }

    pub(super) fn slide_file_menu(&mut self, from_y: i32, duration: std::time::Duration) -> bool {
        self.layer.is_none() && self.acrylic.as_mut().is_some_and(|tree| {
            tree.slide_in(from_y, duration).is_ok()
        })
    }

    pub(super) fn finish_file_menu_slide(&mut self) -> Result<()> {
        // Keep the same shadow at rest. Switching to DWM would darken it on
        // the last frame. A split tree or an unavailable shadow uses DWM.
        if self.layer.is_none()
            && let Some(tree) = &mut self.acrylic
            && tree.finish_slide().unwrap_or(false)
        {
            return Ok(());
        }
        self.enable_file_menu_shadow()
    }

    // DWM casts a shadow around the entire HWND, even when only part of
    // the submenu has slid into view. Use it only for stationary menus.
    fn enable_file_menu_shadow(&mut self) -> Result<()> {
        let hwnd = self.hwnd;
        if !downlevel_transient_windows() {
            let policy = windows::Win32::Graphics::Dwm::DWMNCRP_ENABLED.0;
            let elevated = unsafe {
                set_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND)
                    .and_then(|()| set_attribute(hwnd, DWMWA_NCRENDERING_POLICY, &policy))
            };
            if elevated.is_ok() {
                // DWM clips the window and casts the shadow. A second mask
                // would expose a dark fringe underneath the rounded corners.
                self.pane_corner_radius = 0.0;
            } else {
                Self::disable_system_frame(hwnd)?;
            }
        }
        Ok(())
    }

    pub fn fade_in(&self) -> Result<()> {
        // Only a shared tree can animate content and material atomically.
        if self.layer.is_none()
            && let Some(acrylic) = &self.acrylic
        {
            acrylic.fade_in()?;
            self.opacity.set(1.0);
        }
        Ok(())
    }

    pub fn new_pane(hwnd: HWND) -> Result<Self> {
        Self::new_pane_with_opacity(hwnd, 1.0)
    }

    pub fn new_pane_with_opacity(hwnd: HWND, initial_opacity: f32) -> Result<Self> {
        let mut surface = if crate::pane::render_debug::shared_pane_tree() {
            Self::create(hwnd, initial_opacity, gpu_device()?, true, true, DWMWCP_DONOTROUND)?
        } else {
            Self::new_with_opacity(hwnd, initial_opacity)?
        };
        Self::disable_system_frame(hwnd)?;
        surface.rounded_backdrop = Some(hwnd);
        surface.pane_shadow = Some((false, true, super::interface_flags::SystemCorners::Round));
        surface.update_pane_shadow()?;
        Ok(surface)
    }

    fn disable_system_frame(hwnd: HWND) -> Result<()> {
        Self::disable_window_shadow(hwnd)?;
        // On Windows 11, forced DWM rounding casts an activation shadow even with
        // non-client rendering disabled. Round our backdrop instead of the HWND.
        // Windows 10 has no DWM corner preference (E_INVALIDARG). It does not
        // need this Windows 11 workaround; keep our own backdrop clipping active.
        if let Err(error) = unsafe {
            set_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_DONOTROUND)
        } {
            if error.code() != windows::Win32::Foundation::E_INVALIDARG {
                return Err(error);
            }
        }
        Ok(())
    }

    fn update_pane_shadow(&mut self) -> Result<()> {
        self.set_pane_shadow(super::interface_flags::effective_panel_shadow())
    }

    fn set_pane_shadow(&mut self, enabled: bool) -> Result<()> {
        let corners = super::interface_flags::system_corners();
        if self.pane_shadow.is_some_and(|old| old != (enabled, self.pane_border, corners)) {
            let policy = if enabled {
                windows::Win32::Graphics::Dwm::DWMNCRP_ENABLED.0
            } else {
                DWMNCRP_DISABLED
            };
            unsafe { set_attribute(self.hwnd, DWMWA_NCRENDERING_POLICY, &policy)?; }
            // Let DWM own both the HWND outline and shadow. Keeping a second,
            // independently rounded backdrop exposes the non-client black base.
            let corner = if !enabled { DWMWCP_DONOTROUND } else {
                match corners {
                    super::interface_flags::SystemCorners::Square => DWMWCP_DONOTROUND,
                    super::interface_flags::SystemCorners::Round => DWMWCP_ROUND,
                    super::interface_flags::SystemCorners::Small => windows::Win32::Graphics::Dwm::DWMWCP_ROUNDSMALL.0,
                }
            };
            if let Err(error) = unsafe { set_attribute(self.hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner) } {
                if error.code() != windows::Win32::Foundation::E_INVALIDARG { return Err(error); }
            }
            let border = if enabled && self.pane_border { 0xffff_ffffu32 } else { 0xffff_fffeu32 };
            let _ = unsafe { set_attribute(self.hwnd, DWMWA_BORDER_COLOR, &border) };
            self.pane_shadow = Some((enabled, self.pane_border, corners));
        }
        Ok(())
    }

    pub fn new_with_opacity(hwnd: HWND, initial_opacity: f32) -> Result<Self> {
        Self::new_with_device(hwnd, initial_opacity, gpu_device()?)
    }

    fn new_with_device(hwnd: HWND, initial_opacity: f32, device: GpuDevice) -> Result<Self> {
        Self::create(hwnd, initial_opacity, device, false, true, DWMWCP_ROUND)
    }

    fn create(
        hwnd: HWND,
        initial_opacity: f32,
        device: GpuDevice,
        shared_tree: bool,
        above_children: bool,
        corner: DWM_WINDOW_CORNER_PREFERENCE,
    ) -> Result<Self> {
        unsafe {
            let d3d: ID3D11Device = native_interface(device.d3d_device())?;
            #[cfg(test)]
            let context = d3d.GetImmediateContext()?;
            let dxgi: IDXGIDevice = d3d.cast()?;
            let mut bounds = windows_sys::Win32::Foundation::RECT::default();
            windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd.0, &raw mut bounds);
            let mut swap = canvas_result(
                device.create_swap_chain(bounds.right.max(1) as u32, bounds.bottom.max(1) as u32),
            )?;
            // Obtain Canvas's persistent context once. Subsequent frames keep the
            // renderer's explicit BeginDraw/EndDraw so all drawing errors propagate.
            let drawing: ID2D1DeviceContext = {
                let session = canvas_result(swap.begin_draw())?;
                session.as_interface::<ID2D1DeviceContext>().clone()
            };
            let native_swap: IDXGISwapChain1 = swap.to_interface()?;
            let acrylic = if shared_tree {
                match super::acrylic::Acrylic::new_with_content(hwnd, initial_opacity, &native_swap, above_children)
                {
                    Ok(material) => Some(material),
                    Err(error) => {
                        luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Warn, "pane.composition", "Shared composition unavailable: {error}");
                        crate::pane::render_debug::render_trace(format_args!("hwnd={hwnd:?} shared composition failed: {error}"));
                        None
                    }
                }
            } else {
                None
            };
            let layer = if acrylic.is_some() {
                None
            } else {
                Some(create_layer(hwnd, &dxgi, &native_swap, initial_opacity, above_children)?)
            };
            crate::pane::render_debug::render_trace(format_args!("hwnd={hwnd:?} surface created shared={} opacity={initial_opacity}", acrylic.is_some()));
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            extend_frame(hwnd, &margins)?;
            let dark = 1i32;
            // The content renderer owns the single border. Suppress the second DWM outline.
            let border = 0xffff_fffeu32;
            let _ = set_attribute(hwnd, DWMWA_BORDER_COLOR, &border);
            let _ = set_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark);
            let _ = set_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner);
            Ok(Self {
                text: None,
                text_failed: false,
                retry_at: std::cell::Cell::new(None),
                hwnd,
                present: native_swap,
                partial_present: std::cell::Cell::new(true),
                rounded_backdrop: None,
                settings_region: None,
                disable_live_backdrop: false,
                pane_shadow: None,
                pane_border: true,
                auto_ink: false,
                ink_source: None,
                pane_corner_radius: luciddesk_core::PaneOptions::DEFAULT.corner_radius,
                dark: true,
                opacity: std::cell::Cell::new(initial_opacity),
                effects_enabled: None,
                acrylic,
                device,
                #[cfg(test)]
                context,
                drawing,
                layer,
                swap,
                material: None,
                native: false,
            })
        }
    }

    /// Apply the same material, preview and frame policy to every pane. Release
    /// the model borrow before calling DWM, which can dispatch window messages.
    pub(super) fn apply_pane(&mut self, hwnd: HWND, model: &std::cell::RefCell<super::GroupModel>) -> Result<()> {
        let (dark, mut backdrop, preview, show_background) = {
            let m = model.borrow();
            self.pane_corner_radius = super::interface_flags::pane_corner_radius(m.options.corner_radius);
            self.pane_border = m.options.border;
            // Explicit contrast backing already guarantees contrast against its own tint.
            self.auto_ink = m.show_background && m.options.text == luciddesk_core::PanelText::Auto
                && !m.options.text_protection && match m.backdrop.base() {
                    Backdrop::LiquidGlass => true,
                    Backdrop::Solid { opacity, .. } => opacity < 1.0,
                    Backdrop::Acrylic | Backdrop::Mica => m.backdrop.strength().unwrap_or(50) < 50,
                    _ => false,
                };
            (m.dark, m.backdrop, m.material_preview == Some(m.backdrop), m.show_background)
        };
        if !show_background {
            backdrop = Backdrop::Translucent { opacity: 0.0 };
        }
        self.theme(hwnd, dark);
        self.set_material(hwnd, backdrop, preview)?;
        if matches!(backdrop.base(), Backdrop::Acrylic | Backdrop::Mica) {
            // An opaque system fallback has no wallpaper contribution.
            self.auto_ink &= self.acrylic.as_ref().and_then(|a| a.effect_uses_wallpaper()).is_some();
        }
        if self.auto_ink && !self.uses_glass() {
            self.ink_source.get_or_insert_with(Default::default);
        } else {
            self.ink_source = None;
        }
        let mut m = model.borrow_mut();
        if preview && m.material_preview == Some(backdrop) {
            m.material_preview = None;
        }
        m.native_material = self.native;
        Ok(())
    }

    pub fn theme(&mut self, hwnd: HWND, dark: bool) {
        if self.dark != dark {
            self.dark = dark;
            self.material = None;
            let value = i32::from(dark);
            unsafe {
                let _ = set_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &value);
            }
        }
    }

    pub(super) fn effects_changed(&self) {
        if let Some(acrylic) = &self.acrylic {
            acrylic.effects_changed();
        }
    }

    pub(super) fn ink_sample(&self) -> Option<super::acrylic::refraction::Sample> {
        if !self.auto_ink { return None; }
        let acrylic = self.acrylic.as_ref()?;
        if self.uses_glass() { return acrylic.glass_sample(); }
        let mut material = self.material?;
        if material.base() == Backdrop::Mica && acrylic.effect_uses_wallpaper() == Some(false) {
            material = Backdrop::Acrylic.with_strength(material.strength().unwrap_or(50));
        }
        Some(self.ink_source.as_ref()?.borrow().sample()?.through(material, self.dark))
    }

    /// Position changes can also switch ink when the wallpaper contrast changes.
    pub(super) fn refresh_refraction(&self, enabled: bool) -> Result<bool> {
        if self.pane_shadow.is_none() { return Ok(false); }
        let Some(acrylic) = &self.acrylic else { return Ok(false) };
        let (w, h) = (self.swap.width(), self.swap.height());
        if !self.uses_glass() {
            if let Some(source) = &self.ink_source {
                // Mica samples Windows wallpaper, not a running desktop player.
                let live = enabled && acrylic.effect_uses_wallpaper() != Some(true);
                let _ = source.borrow_mut().update(None, self.hwnd, w, h, 0., live);
            }
            return Ok(false);
        }
        let radius = self.pane_corner_radius * super::window::common::scale(self.hwnd.0);
        acrylic.update_refraction(enabled, self.auto_ink, w, h, radius.clamp(0., w.min(h) as f32 * 0.5))
    }

    pub(super) fn uses_glass(&self) -> bool {
        self.material.is_some_and(|m| m.base() == Backdrop::LiquidGlass)
    }

    pub(super) fn glass_pointer(&self, x: Option<i32>) {
        if self.uses_glass()
            && let Some(acrylic) = &self.acrylic
        {
            acrylic.glass_pointer(x);
        }
    }

    pub fn material(&mut self, hwnd: HWND, material: Backdrop) -> Result<()> {
        self.set_material(hwnd, material, false)
    }

    pub(super) fn set_material(&mut self, hwnd: HWND, material: Backdrop, preview: bool) -> Result<()> {
        let effects_enabled = self.acrylic.as_ref().is_none_or(|acrylic| acrylic.effects_enabled());
        if !preview && self.material == Some(material) && self.effects_enabled == Some(effects_enabled) {
            return Ok(());
        }
        // Cache only a completed application. Errors reach the window's bounded
        // PaintRecovery path, which discards this composition tree before retrying.
        self.material = None;
        let kind = DWMSBT_NONE;
        self.native = unsafe { set_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &kind).is_ok() }
            && kind != DWMSBT_NONE;
        if matches!(
            material.base(),
            Backdrop::Acrylic | Backdrop::LiquidGlass | Backdrop::Mica | Backdrop::MicaAlt | Backdrop::Solid { .. }
        ) {
            if self.acrylic.is_none() {
                self.acrylic =
                    Some(super::acrylic::Acrylic::new_with_opacity(hwnd, self.opacity.get())?);
            }
            let acrylic = self.acrylic.as_mut().unwrap();
            if self.disable_live_backdrop {
                // The pre-Win11 host accent can repaint the desktop whenever
                // a transient window attaches or releases its live backdrop.
                acrylic.disable_live_backdrop();
            }
            acrylic.set_material(material, self.dark, preview)?;
            self.native = true;
        } else if let Some(acrylic) = &self.acrylic {
            acrylic.visible(false)?;
        }
        self.effects_enabled = Some(effects_enabled);
        self.material = Some(material);
        crate::pane::render_debug::render_trace(format_args!("hwnd={hwnd:?} material={material:?} dark={} composition_material={}", self.dark, self.native));
        Ok(())
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        if width == 0 || height == 0 {
            return Err(Error::from_hresult(
                windows::Win32::Foundation::E_INVALIDARG,
            ));
        }
        if (self.swap.width(), self.swap.height()) != (width, height) {
            canvas_result(self.swap.resize(width, height))?;
        }
        if let (Some(hwnd), Some(acrylic)) = (self.rounded_backdrop, &mut self.acrylic) {
            let scale = super::window::common::scale(hwnd.0);
            acrylic.round_corners(
                width,
                height,
                if self.pane_shadow.is_some_and(|(enabled, _, _)| enabled) || self.pane_corner_radius == 0.0 {
                    0.0
                } else {
                    self.pane_corner_radius * scale
                },
            )?;
            self.refresh_refraction(super::interface_flags::refract_wallpaper())?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn present(&mut self, width: u32, height: u32, pixels: &[u8]) -> Result<bool> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|count| count.checked_mul(4));
        if expected != Some(pixels.len()) {
            return Err(Error::from_hresult(
                windows::Win32::Foundation::E_INVALIDARG,
            ));
        }
        self.resize(width, height)?;
        unsafe {
            let swap: IDXGISwapChain1 = self.swap.to_interface()?;
            let buffer: ID3D11Texture2D = swap.GetBuffer(0)?;
            self.context
                .UpdateSubresource(&buffer, 0, None, pixels.as_ptr().cast(), width * 4, 0);
        }
        let presented = self.end_frame()?;
        if let Some(layer) = &self.layer {
            layer.commit()?;
        }
        Ok(presented)
    }

    /// Canvas owns buffer binding and resizing; the renderer owns the draw bracket.
    pub fn begin_frame(&mut self, width: u32, height: u32) -> Result<ID2D1DeviceContext> {
        self.resize(width, height)?;
        Ok(self.drawing.clone())
    }

    /// Backpressure before rasterization, rather than drawing frames a full
    /// presentation queue cannot accept. The pending timer retains the redraw.
    pub fn try_begin_frame(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<Option<ID2D1DeviceContext>> {
        self.update_pane_shadow()?;
        if let Some(at) = self.retry_at.get() {
            let remaining = at.saturating_duration_since(std::time::Instant::now());
            if !remaining.is_zero() {
                // A timer can run just before the deadline. Preserve a wakeup
                // even after that callback validated the previous paint request.
                self.schedule_retry(remaining.as_millis() as u32 + 1)?;
                return Ok(None);
            }
        }
        self.begin_frame(width, height).map(Some)
    }

    pub(super) fn try_begin_settings_frame(
        &mut self,
        width: u32,
        height: u32,
        radius: Option<f32>,
        scale: f32,
    ) -> Result<Option<ID2D1DeviceContext>> {
        self.pane_corner_radius = radius.unwrap_or(0.0);
        let frame = self.try_begin_frame(width, height)?;
        if frame.is_some() {
            let region_radius = self.fallback_corner_radius(self.pane_corner_radius);
            if let Some(region) = &mut self.settings_region {
                region.update(self.hwnd.0, width as i32, height as i32, region_radius, scale);
            }
        }
        Ok(frame)
    }

    /// WinUI SplitOpen reveal applied to the whole material and content tree.
    pub(super) fn reveal(&mut self, band: &std::ops::Range<i32>) -> Result<()> {
        if let Some(acrylic) = self.acrylic.as_mut() {
            acrylic.reveal(self.swap.width(), self.swap.height(), band)?;
        }
        Ok(())
    }

    pub(super) fn has_composition_clip(&self) -> bool {
        self.layer.is_none() && self.acrylic.is_some()
    }

    pub(super) fn fallback_corner_radius(&self, radius: f32) -> f32 {
        // Both shared-tree composition surfaces and split-tree D2D+Acrylic
        // surfaces clip their own anti-aliased corners without GDI regions.
        if self.has_composition_clip() || self.layer.is_some() {
            0.0
        } else {
            radius
        }
    }

    /// Returns whether DXGI accepted the frame. A busy queue schedules a retry.
    pub fn end_frame(&self) -> Result<bool> {
        self.end_pane_frame(None)
    }

    pub(super) fn partial_present(&self) -> bool {
        self.partial_present.get() && self.retry_at.get().is_none()
    }

    pub(super) fn end_pane_frame(&self, dirty: Option<windows_sys::Win32::Foundation::RECT>) -> Result<bool> {
        self.submit(&self.present, dirty, false)
    }

    pub(super) fn text_target(
        &mut self,
        enabled: bool,
        scale: f32,
    ) -> Result<Option<ID2D1DeviceContext>> {
        let enabled = enabled && self.has_composition_clip() && !self.text_failed;
        let Some(acrylic) = self.acrylic.as_ref() else {
            return Ok(None);
        };
        let (w, h) = (self.swap.width(), self.swap.height());
        let radius = if self.pane_shadow.is_some_and(|(enabled, _, _)| enabled) {
            0.0
        } else {
            self.pane_corner_radius * scale
        };
        if let Some(text) = &self.text {
            if enabled && (text.swap.width(), text.swap.height(), text.radius) == (w, h, radius) {
                return Ok(Some(text.drawing.clone()));
            }
            acrylic.remove_text_visual(&text.visual)?;
            self.text = None;
        }
        if !enabled {
            return Ok(None);
        }
        let create = || -> Result<TextSurface> {
            let mut swap = canvas_result(self.device.create_swap_chain(w, h))?;
            let drawing = {
                let session = canvas_result(swap.begin_draw())?;
                session.as_interface::<ID2D1DeviceContext>().clone()
            };
            let present = swap.to_interface()?;
            let visual = acrylic.add_text_visual(&present)?;
            Ok(TextSurface {
                visual,
                drawing,
                present,
                swap,
                radius,
                shown: std::cell::Cell::new(false),
            })
        };
        match create() {
            Ok(text) => {
                let target = text.drawing.clone();
                self.text = Some(text);
                Ok(Some(target))
            }
            Err(error) => {
                self.text_failed = true;
                crate::pane::render_debug::render_trace(format_args!(
                    "text visual unavailable: {error}"
                ));
                Ok(None)
            }
        }
    }

    pub(super) fn end_text_frame(
        &self,
        ink_retry: bool,
        dirty: Option<windows_sys::Win32::Foundation::RECT>,
    ) -> Result<bool> {
        let Some(text) = &self.text else {
            return Ok(false);
        };
        let accepted = self.submit(&text.present, dirty, ink_retry)?;
        if accepted && !text.shown.get() {
            text.visual.SetOpacity(1.)?;
            text.shown.set(true);
        }
        Ok(accepted)
    }

    fn submit(
        &self,
        swap: &IDXGISwapChain1,
        dirty: Option<windows_sys::Win32::Foundation::RECT>,
        ink_retry: bool,
    ) -> Result<bool> {
        super::menu_idle::note_activity();
        // DWM owns display synchronization. Never make the common UI thread wait
        // for every pane's vertical blank; a full queue retries the latest state.
        let result = if let Some(r) = dirty {
            let mut rect = windows::Win32::Foundation::RECT {
                left: r.left, top: r.top, right: r.right, bottom: r.bottom,
            };
            let params = DXGI_PRESENT_PARAMETERS {
                DirtyRectsCount: 1, pDirtyRects: &raw mut rect, ..Default::default()
            };
            unsafe { swap.Present1(0, DXGI_PRESENT_DO_NOT_WAIT, &params) }
        } else {
            unsafe { swap.Present(0, DXGI_PRESENT_DO_NOT_WAIT) }
        };
        if result.is_err() {
            crate::pane::render_debug::render_trace(format_args!("hwnd={:?} Present={result:?}", self.hwnd));
        }
        if dirty.is_some() && result.is_err() && result != DXGI_ERROR_WAS_STILL_DRAWING {
            // Retry from a fully drawn back buffer. A persistent device error
            // then follows normal surface recovery on the full presentation.
            self.partial_present.set(false);
            self.schedule_retry(1)?;
            return Ok(false);
        }
        if result == DXGI_ERROR_WAS_STILL_DRAWING {
            // An ink-only retry has its own dirty rect and adaptive timer.
            // The general retry timer would invalidate both surfaces.
            if ink_retry && dirty.is_some() && self.partial_present() {
                return Ok(false);
            }
            self.schedule_retry(16)?;
            self.retry_at.set(Some(
                std::time::Instant::now() + std::time::Duration::from_millis(16),
            ));
            return Ok(false);
        }
        if self.retry_at.replace(None).is_some() {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::KillTimer(self.hwnd.0, PRESENT_RETRY);
            }
        }
        result.ok().map(|()| true)
    }

    fn schedule_retry(&self, millis: u32) -> Result<()> {
        if unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SetTimer(
                self.hwnd.0,
                PRESENT_RETRY,
                millis,
                Some(retry_present),
            )
        } == 0
        {
            return Err(Error::from_thread());
        }
        Ok(())
    }

    /// Read the current back buffer after drawing, before end_frame/Present.
    /// After Present, buffer zero may be the next frame rather than the one drawn.
    #[cfg(test)]
    pub fn readback(&self) -> Result<Vec<u8>> {
        Self::read_swap(&self.context, &self.swap.to_interface()?)
    }

    #[cfg(test)]
    pub(in crate::pane) fn read_swap(context: &ID3D11DeviceContext, swap: &IDXGISwapChain1) -> Result<Vec<u8>> {
        unsafe {
            let source: ID3D11Texture2D = swap.GetBuffer(0)?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            source.GetDesc(&raw mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            desc.MiscFlags = 0;
            let mut staging = None;
            context.GetDevice()?.CreateTexture2D(
                &raw const desc,
                None,
                Some(&raw mut staging),
            )?;
            let staging = staging.unwrap();
            context.CopyResource(&staging, &source);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))?;
            let mut pixels = vec![0; (desc.Width * desc.Height * 4) as usize];
            for y in 0..desc.Height as usize {
                let row = std::slice::from_raw_parts(
                    mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize),
                    desc.Width as usize * 4,
                );
                pixels[y * row.len()..(y + 1) * row.len()].copy_from_slice(row);
            }
            context.Unmap(&staging, 0);
            Ok(pixels)
        }
    }
}

const PRESENT_RETRY: usize = 0x4c50_4750;
unsafe extern "system" fn retry_present(
    hwnd: windows_sys::Win32::Foundation::HWND,
    _: u32,
    id: usize,
    _: u32,
) {
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, id);
        windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, ID2D1Image};
        crate::pane::render_debug::render_trace(format_args!("hwnd={:?} surface dropped", self.hwnd));
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::KillTimer(self.hwnd.0, PRESENT_RETRY);
            if let Ok(context) = native_interface::<ID2D1DeviceContext>(&self.drawing) {
                context.SetTarget(None::<&ID2D1Image>);
            }
        }
    }
}

#[cfg(test)]
pub(super) mod animation_tests {
    use super::*;

    #[test]
    fn solid_transient_policy_keeps_themed_backdrops_opaque() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let _sta = crate::pane::test_support::apartment();
        for settings in [true, false] {
            let window = windows_window::Window::new("Opaque transient backdrop")
                .size(96, 64)
                .style(WS_POPUP)
                .ex_style(WS_EX_NOREDIRECTIONBITMAP)
                .create()
                .unwrap();
            let hwnd = HWND(window.hwnd().cast());
            let mut surface = if settings {
                Surface::new_settings(hwnd)
            } else {
                Surface::new_flyout(hwnd, 1.0)
            }.unwrap();
            assert_eq!(surface.disable_live_backdrop, downlevel_transient_windows());
            surface.disable_live_backdrop = true;
            surface.theme(hwnd, false);
            for (material, color) in [(Backdrop::Acrylic, 0xf9f9f9), (Backdrop::Mica, 0xf3f3f3)] {
                surface.material(hwnd, material).unwrap();
                assert!(!surface.has_host_backdrop());
                surface.acrylic.as_ref().unwrap().assert_solid_color(color, 1.0);
            }
        }
    }

    #[test]
    fn failed_material_is_not_cached_and_same_request_can_recover() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("Material failure")
            .size(96, 64).style(WS_POPUP).ex_style(WS_EX_NOREDIRECTIONBITMAP)
            .create().unwrap();
        let hwnd = HWND(window.hwnd().cast());
        let mut surface = Surface::new_settings(hwnd).unwrap();
        let old = Backdrop::Solid { color: 0x123456, opacity: 1.0 };
        let next = Backdrop::Solid { color: 0x654321, opacity: 1.0 };
        surface.material(hwnd, old).unwrap();
        surface.acrylic.as_ref().unwrap().fail_material_once.set(true);
        assert_eq!(surface.material(hwnd, next).unwrap_err().code(), windows::Win32::Foundation::E_FAIL);
        assert_eq!(surface.material, None);
        assert!(!surface.native);
        surface.material(hwnd, next).unwrap();
        assert_eq!(surface.material, Some(next));
        assert!(surface.native);
        surface.acrylic.as_ref().unwrap().assert_solid_color(0x654321, 1.0);
    }

    #[test]
    fn menu_flyout_reuses_the_pane_graphics_device() {
        use windows::core::Interface;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;

        let _sta = crate::pane::test_support::apartment();
        let make_window = || {
            windows_window::Window::new("Menu device reuse")
                .size(96, 64).style(WS_POPUP).ex_style(WS_EX_NOREDIRECTIONBITMAP)
                .create().unwrap()
        };
        let pane_window = make_window();
        let pane = Surface::new_pane(HWND(pane_window.hwnd().cast())).unwrap();
        let popup = make_window();
        let menu = Surface::new_flyout(HWND(popup.hwnd().cast()), 1.0).unwrap();
        assert_eq!(pane.device.d3d_device().as_raw(), menu.device.d3d_device().as_raw());
    }

    #[test]
    fn system_policy_changes_invalidate_cached_material_and_restore_effects() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("System material fallback")
            .size(96, 64).style(WS_POPUP).ex_style(WS_EX_NOREDIRECTIONBITMAP)
            .create().unwrap();
        let hwnd = HWND(window.hwnd().cast());
        let mut surface = Surface::new_settings(hwnd).unwrap();
        surface.disable_live_backdrop = false;
        for dark in [false, true] {
            surface.theme(hwnd, dark);
            for material in [Backdrop::Acrylic, Backdrop::Mica, Backdrop::MicaAlt] {
                surface.acrylic.as_ref().unwrap().set_effects_enabled_for_test(true);
                surface.material(hwnd, material).unwrap();
                surface.acrylic.as_ref().unwrap().set_effects_enabled_for_test(false);
                surface.material(hwnd, material).unwrap();
                let acrylic = surface.acrylic.as_ref().unwrap();
                let color = match (material, dark) {
                    (Backdrop::Acrylic, true) => 0x2c2c2c,
                    (Backdrop::Acrylic, false) => 0xf9f9f9,
                    (Backdrop::MicaAlt, false) => 0xe8e8e8,
                    (_, true) => 0x202020,
                    (_, false) => 0xf3f3f3,
                };
                acrylic.assert_solid_color(color, 1.0);
                acrylic.assert_content_visible(false);
                acrylic.set_effects_enabled_for_test(true);
                surface.material(hwnd, material).unwrap();
                surface.acrylic.as_ref().unwrap().assert_material_effect();
                assert_eq!(surface.material, Some(material), "policy must not change the requested material");
            }
        }
    }

    #[test]
    fn pane_shadow_switches_system_corners_and_restores_custom_clipping() {
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_NCRENDERING_ENABLED};
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("Pane shadow regression")
            .size(240, 160).style(WS_POPUP | WS_THICKFRAME | WS_SYSMENU)
            .ex_style(WS_EX_NOREDIRECTIONBITMAP).create().unwrap();
        let hwnd = HWND(window.hwnd().cast());
        let mut surface = Surface::new_pane_with_opacity(hwnd, 1.0).unwrap();
        assert_eq!(surface.has_composition_clip(), crate::pane::render_debug::shared_pane_tree());
        surface.material(hwnd, Backdrop::Acrylic).unwrap();
        surface.pane_corner_radius = 24.0;
        let store = luciddesk_storage::WorkspaceStore::open_in_memory().unwrap();
        use super::super::interface_flags::{self, SystemCorners};
        struct Restore(SystemCorners);
        impl Drop for Restore {
            fn drop(&mut self) { interface_flags::save_system_corners(&luciddesk_storage::WorkspaceStore::open_in_memory().unwrap(), self.0).unwrap(); }
        }
        let _restore = Restore(interface_flags::system_corners());
        for (enabled, corners) in [(true, SystemCorners::Round), (true, SystemCorners::Small), (true, SystemCorners::Square), (false, SystemCorners::Small), (true, SystemCorners::Small), (false, SystemCorners::Round)] {
            interface_flags::save_system_corners(&store, corners).unwrap();
            surface.set_pane_shadow(enabled).unwrap();
            surface.resize(240, 160).unwrap();
            let scale = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd.0) } as f32 / 96.0;
            surface.acrylic.as_ref().unwrap().assert_rounded_clip(240, 160,
                if enabled { 0.0 } else { 24.0 * scale });
            let mut actual = 0i32;
            unsafe {
                DwmGetWindowAttribute(hwnd, DWMWA_NCRENDERING_ENABLED,
                    (&raw mut actual).cast(), size_of::<i32>() as u32).unwrap();
            }
            assert_eq!(actual != 0, enabled);
            let mut corner = 0i32;
            let result = unsafe {
                DwmGetWindowAttribute(hwnd,
                    windows::Win32::Graphics::Dwm::DWMWA_WINDOW_CORNER_PREFERENCE,
                    (&raw mut corner).cast(), size_of::<i32>() as u32)
            };
            if result.is_ok() { assert_eq!(corner, if !enabled || corners == SystemCorners::Square { DWMWCP_DONOTROUND } else if corners == SystemCorners::Small { windows::Win32::Graphics::Dwm::DWMWCP_ROUNDSMALL.0 } else { DWMWCP_ROUND }); }
            else { assert_eq!(result.unwrap_err().code(), windows::Win32::Foundation::E_INVALIDARG); }
        }
        // Border and material changes must remain live while DWM owns the outline.
        for enabled in [true, false, true] {
            for border in [false, true, false] {
                surface.pane_border = border;
                surface.set_pane_shadow(enabled).unwrap();
                let mut actual = 0u32;
                let result = unsafe {
                    DwmGetWindowAttribute(hwnd, windows::Win32::Graphics::Dwm::DWMWA_BORDER_COLOR,
                        (&raw mut actual).cast(), size_of::<u32>() as u32)
                };
                if result.is_ok() {
                    assert_eq!(actual, if enabled && border { 0xffff_ffff } else { 0xffff_fffe });
                } else {
                    assert_eq!(result.unwrap_err().code(), windows::Win32::Foundation::E_INVALIDARG);
                }
            }
            for dark in [true, false] {
                surface.theme(hwnd, dark);
                for material in [Backdrop::Acrylic, Backdrop::Mica, Backdrop::MicaAlt] {
                    for strength in [0, 50, 100] {
                        let material = material.with_strength(strength);
                        surface.material(hwnd, material).unwrap();
                        assert!(surface.native);
                        surface.acrylic.as_ref().unwrap().assert_material_colors(material, dark);
                    }
                }
                for opacity in [0.0, 0.5, 1.0] {
                    surface.material(hwnd, Backdrop::Solid { color: 0x123456, opacity }).unwrap();
                    surface.acrylic.as_ref().unwrap().assert_solid_color(0x123456, opacity);
                }
            }
        }
        let flyout_window = windows_window::Window::new("Flyout shadow regression")
            .size(160, 100).style(WS_POPUP).ex_style(WS_EX_NOREDIRECTIONBITMAP)
            .create().unwrap();
        let mut flyout = Surface::new_flyout(HWND(flyout_window.hwnd().cast()), 1.0).unwrap();
        flyout.set_pane_shadow(false).unwrap();
        assert!(flyout.pane_shadow.is_none());
    }

    #[test]
    fn wallpaper_ink_respects_panel_text_and_backing() {
        use luciddesk_core::PanelText;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("Glass label contrast")
            .size(240, 160).style(WS_POPUP).ex_style(WS_EX_NOREDIRECTIONBITMAP)
            .create().unwrap();
        let hwnd = HWND(window.hwnd().cast());
        let mut surface = Surface::new_pane(hwnd).unwrap();
        let model = std::cell::RefCell::new(crate::pane::tests::test_model("Contrast"));
        model.borrow_mut().backdrop = Backdrop::LiquidGlass;
        for (text, backing, expected) in [
            (PanelText::Auto, false, true),
            (PanelText::Light, false, false),
            (PanelText::Dark, false, false),
            (PanelText::Auto, true, false),
            (PanelText::Auto, false, true),
        ] {
            model.borrow_mut().options.text = text;
            model.borrow_mut().options.text_protection = backing;
            surface.apply_pane(hwnd, &model).unwrap();
            assert_eq!(surface.auto_ink, expected);
        }
        model.borrow_mut().backdrop = Backdrop::Acrylic;
        surface.apply_pane(hwnd, &model).unwrap();
        assert!(!surface.auto_ink);
        for opacity in [0.35, 1.0] {
            model.borrow_mut().backdrop = Backdrop::Solid { color: 0x252525, opacity };
            surface.apply_pane(hwnd, &model).unwrap();
            assert_eq!(surface.ink_source.is_some(), opacity < 1.0);
        }
    }

    #[test]
    fn pane_surface_uses_requested_composition_tree() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("Pane composition isolation")
            .size(240, 160).style(WS_POPUP).ex_style(WS_EX_NOREDIRECTIONBITMAP)
            .create().unwrap();
        let hwnd = HWND(window.hwnd().cast());
        let mut surface = Surface::new_pane(hwnd).unwrap();
        assert_eq!(surface.layer.is_none(), crate::pane::render_debug::shared_pane_tree());
        surface.material(hwnd, Backdrop::Acrylic).unwrap();
        surface.present(240, 160, &[255; 240 * 160 * 4]).unwrap();
        assert!(surface.native);
        surface.opacity(0.75).unwrap();
        assert_eq!(surface.acrylic.as_ref().unwrap().opacity_value().unwrap(), 0.75);
        if crate::pane::render_debug::shared_pane_tree() {
            surface.acrylic.as_ref().unwrap().assert_content_visible(true);
        }
    }
    #[test]
    fn flyout_material_and_content_share_the_rounded_clip() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("Rounded flyout regression")
            .size(240, 160).style(WS_POPUP).ex_style(WS_EX_NOREDIRECTIONBITMAP)
            .create().unwrap();
        let hwnd = HWND(window.hwnd().cast());
        let mut surface = Surface::new_flyout(hwnd, 0.0).unwrap();
        assert!(surface.layer.is_none());
        let scale = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd.0) } as f32 / 96.0;
        for material in [Backdrop::Acrylic, Backdrop::Mica, Backdrop::Solid { color: 0x123456, opacity: 0.5 }, Backdrop::Translucent { opacity: 0.8 }] {
            surface.material(hwnd, material).unwrap();
            surface.resize(240, 160).unwrap();
            let acrylic = surface.acrylic.as_ref().unwrap();
            acrylic.assert_content_visible(true);
            acrylic.assert_rounded_clip(240, 160, super::super::menu::CORNER_RADIUS * scale);
            if surface.disable_live_backdrop {
                assert!(!surface.has_host_backdrop(), "flyouts using the solid fallback must not change the host accent");
            } else if material == Backdrop::Acrylic {
                assert!(surface.has_host_backdrop(), "the Acrylic flyout must sample the desktop");
            }
            for opacity in [0.0, 0.5, 1.0] {
                surface.opacity(opacity).unwrap();
                assert_eq!(acrylic.opacity_value().unwrap(), opacity);
            }
        }
    }

    #[test]
    fn win11_root_menu_starts_opaque_and_dismisses_with_its_shadow() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let _sta = crate::pane::test_support::apartment();
        if downlevel_transient_windows() {
            return;
        }
        let window = windows_window::Window::new("Root menu shadow")
            .size(330, 240).style(WS_POPUP)
            .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE)
            .create().unwrap();
        let hwnd = HWND(window.hwnd().cast());
        let mut surface = Surface::new_flyout(hwnd, 1.0).unwrap();
        surface.material(hwnd, Backdrop::Acrylic).unwrap();
        surface.resize(330, 240).unwrap();
        surface.show_file_menu_shadow().unwrap();
        let tree = surface.acrylic.as_ref().unwrap();
        assert_eq!(tree.menu_shadow_opacity(), Some(1.0));
        assert_eq!(surface.pane_corner_radius, super::super::menu::CORNER_RADIUS);
        for opacity in [0.5, 0.0] {
            surface.opacity(opacity).unwrap();
            assert_eq!(tree.menu_shadow_opacity(), Some(opacity));
        }
    }

    #[test]
    #[ignore = "Requires a visible Windows 11 desktop for cross-thread hit testing"]
    fn file_menu_shadow_passes_input_to_other_threads() {
        use windows_sys::Win32::{Foundation::{POINT, RECT}, UI::WindowsAndMessaging::*};
        let _sta = crate::pane::test_support::apartment();
        if downlevel_transient_windows() { return; }
        let background = windows_window::Window::new("Desktop hit target")
            .style(WS_POPUP).size(500, 400).create().unwrap();
        let window = windows_window::Window::new("File menu hit target")
            .size(180, 90).style(WS_POPUP)
            .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE)
            .create().unwrap();
        let hwnd = HWND(window.hwnd().cast());
        let mut area = RECT::default();
        unsafe {
            let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            assert_ne!(SetWindowPos(background.hwnd().cast(), HWND_TOPMOST, 100, 100, 500, 400, flags), 0);
            assert_ne!(SetWindowPos(hwnd.0, HWND_TOPMOST, 250, 220, 180, 90, flags), 0);
            assert_ne!(GetWindowRect(hwnd.0, &raw mut area), 0);
        }
        let x = (area.left + area.right) / 2;
        let y = (area.top + area.bottom) / 2;
        let check = |surface: &Surface| {
            let shadow = surface.acrylic.as_ref().unwrap().menu_shadow_window().unwrap();
            assert_ne!(unsafe { IsWindowVisible(shadow) }, 0);
            // Sample inside each actual margin, including the shallow top edge.
            let mut host = RECT::default();
            assert_ne!(unsafe { GetWindowRect(shadow, &raw mut host) }, 0);
            assert!(host.left < area.left && area.right < host.right);
            assert!(host.top < area.top && area.bottom < host.bottom);
            let points = [(x, y), ((host.left + area.left) / 2, y),
                ((host.right + area.right) / 2, y), (x, (host.top + area.top) / 2),
                (x, (host.bottom + area.bottom) / 2)];
            // A same-thread WM_NCHITTEST can report HTTRANSPARENT even when
            // Explorer would hit the shadow instead of its desktop ListView.
            let hits = std::thread::spawn(move || points.map(|(x, y)| unsafe {
                WindowFromPoint(POINT { x, y }) as usize
            })).join().unwrap();
            assert_eq!(hits[0], hwnd.0 as usize);
            assert_eq!(hits[1..], [background.hwnd() as usize; 4]);
        };
        let mut surface = Surface::new_flyout(hwnd, 1.0).unwrap();
        surface.material(hwnd, Backdrop::Acrylic).unwrap();
        surface.resize(180, 90).unwrap();
        surface.show_file_menu_shadow().unwrap();
        check(&surface);
        for from in [-45, 45] {
            assert!(surface.slide_file_menu(from, std::time::Duration::from_millis(258)));
            check(&surface);
            surface.finish_file_menu_slide().unwrap();
            check(&surface);
        }
    }

    #[test]
    fn interrupted_file_submenu_slide_keeps_its_composited_shadow() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let _sta = crate::pane::test_support::apartment();
        if downlevel_transient_windows() {
            return;
        }
        let window = windows_window::Window::new("Submenu slide regression")
            .size(180, 90).style(WS_POPUP)
            .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE)
            .create().unwrap();
        let hwnd = HWND(window.hwnd().cast());
        let mut surface = Surface::new_flyout(hwnd, 0.0).unwrap();
        surface.material(hwnd, Backdrop::Acrylic).unwrap();
        surface.inset_file_menu_material(180, 90, 1.5);
        surface.resize(180, 90).unwrap();
        assert!(surface.slide_file_menu(-45, std::time::Duration::from_millis(258)));
        surface.acrylic.as_ref().unwrap().assert_file_menu_clip(180, 90, 1.5);
        let shadow = surface.acrylic.as_ref().unwrap().menu_shadow_window().unwrap();
        assert_ne!(unsafe { IsWindowVisible(shadow) }, 0);
        assert_eq!(unsafe { SendMessageW(shadow, WM_NCHITTEST, 0, 0) }, HTTRANSPARENT as isize);
        surface.opacity(1.0).unwrap();
        assert_eq!(surface.pane_corner_radius, super::super::menu::CORNER_RADIUS);
        surface.finish_file_menu_slide().unwrap();
        surface.resize(180, 90).unwrap();
        surface.acrylic.as_ref().unwrap().assert_file_menu_clip(180, 90, 1.5);
        assert_eq!(surface.pane_corner_radius, super::super::menu::CORNER_RADIUS);
        assert_eq!(surface.current_opacity(), 1.0);
        surface.acrylic.as_ref().unwrap().assert_content_visible(true);
        assert_eq!(surface.acrylic.as_ref().unwrap().menu_shadow_window(), Some(shadow));
        drop(surface);
        assert_eq!(unsafe { IsWindow(shadow) }, 0);
    }

    #[test]
    fn closing_an_upward_submenu_during_slide_releases_the_shadow() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let _sta = crate::pane::test_support::apartment();
        if downlevel_transient_windows() {
            return;
        }
        let window = windows_window::Window::new("Submenu shadow lifetime")
            .size(180, 90).style(WS_POPUP)
            .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE)
            .create().unwrap();
        let hwnd = HWND(window.hwnd().cast());
        let mut surface = Surface::new_flyout(hwnd, 0.0).unwrap();
        surface.material(hwnd, Backdrop::Acrylic).unwrap();
        surface.resize(180, 90).unwrap();
        assert!(surface.slide_file_menu(45, std::time::Duration::from_millis(258)));
        let shadow = surface.acrylic.as_ref().unwrap().menu_shadow_window().unwrap();
        drop(surface);
        assert_eq!(unsafe { IsWindow(shadow) }, 0);
    }

    #[test]
    fn win11_file_menu_fallback_enables_native_shadow_without_a_second_border() {
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_NCRENDERING_ENABLED};
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("File menu shadow regression")
            .size(180, 90).style(WS_POPUP)
            .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE)
            .create().unwrap();
        let hwnd = HWND(window.hwnd().cast());
        let mut surface = Surface::new_flyout(hwnd, 0.0).unwrap();
        surface.enable_file_menu_shadow().unwrap();
        surface.material(hwnd, Backdrop::Acrylic).unwrap();
        surface.resize(180, 90).unwrap();
        surface.opacity(1.0).unwrap();
        if downlevel_transient_windows() {
            assert_eq!(surface.pane_corner_radius, super::super::menu::CORNER_RADIUS);
            return;
        }
        let read = |attr| {
            let mut value = 0i32;
            unsafe {
                DwmGetWindowAttribute(hwnd, attr, (&raw mut value).cast(), size_of::<i32>() as u32)
                    .map(|()| value)
            }
        };
        assert_ne!(read(DWMWA_NCRENDERING_ENABLED).unwrap(), 0);
        for (attr, expected) in [
            (windows::Win32::Graphics::Dwm::DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND),
            (windows::Win32::Graphics::Dwm::DWMWA_BORDER_COLOR, -2),
        ] {
            match read(attr) {
                Ok(value) => assert_eq!(value, expected),
                Err(e) => assert_eq!(e.code(), windows::Win32::Foundation::E_INVALIDARG),
            }
        }
        assert_eq!(surface.pane_corner_radius, 0.0);
    }

    #[test]
    fn menu_fades_with_custom_corners_and_no_system_shadow() {
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_NCRENDERING_ENABLED};
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let _sta = crate::pane::test_support::apartment();
        for initial_opacity in [0.0, 1.0] {
            let window = windows_window::Window::new("Shadowless menu regression")
                .size(180, 90).style(WS_POPUP).ex_style(WS_EX_NOREDIRECTIONBITMAP)
                .create().unwrap();
            let hwnd = HWND(window.hwnd().cast());
            let mut surface = Surface::new_flyout(hwnd, initial_opacity).unwrap();
            assert_eq!(surface.current_opacity(), initial_opacity);
            surface.material(hwnd, Backdrop::Acrylic).unwrap();
            surface.resize(180, 90).unwrap();
            let acrylic = surface.acrylic.as_ref().unwrap();
            let dpi = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd.0) };
            acrylic.assert_rounded_clip(180, 90, super::super::menu::CORNER_RADIUS * (dpi as f32 / 96.0));
            for opacity in [1.0, 0.5, 0.0] {
                surface.opacity(opacity).unwrap();
                assert_eq!(acrylic.opacity_value().unwrap(), opacity);
                let mut native_rendering = 1i32;
                unsafe {
                    DwmGetWindowAttribute(hwnd, DWMWA_NCRENDERING_ENABLED,
                        (&raw mut native_rendering).cast(), size_of::<i32>() as u32).unwrap();
                }
                assert_eq!(native_rendering, 0);
            }
            let mut corner = 0;
            let result = unsafe {
                DwmGetWindowAttribute(hwnd, windows::Win32::Graphics::Dwm::DWMWA_WINDOW_CORNER_PREFERENCE,
                    (&raw mut corner).cast(), size_of::<i32>() as u32)
            };
            if result.is_ok() {
                assert_eq!(corner, DWMWCP_DONOTROUND);
            } else {
                assert_eq!(result.unwrap_err().code(), windows::Win32::Foundation::E_INVALIDARG);
            }
        }
    }

    pub(crate) fn settings_content_survives_material_changes_and_resize() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("Settings composition regression")
            .size(240, 160)
            .style(WS_POPUP)
            .ex_style(WS_EX_NOREDIRECTIONBITMAP)
            .create()
            .unwrap();
        let hwnd = HWND(window.hwnd().cast());
        {
            let mut surface = Surface::new_settings(hwnd).unwrap();
            assert!(
                surface.layer.is_none(),
                "settings must use one composition target"
            );
            let scale = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd.0) } as f32 / 96.0;
            let verify_clip = |surface: &mut Surface, width, height, radius| {
                surface.try_begin_settings_frame(width, height, radius, scale).unwrap().unwrap();
                surface.acrylic.as_ref().unwrap()
                    .assert_rounded_clip(width, height, radius.unwrap_or(0.0) * scale);
            };
            let verify_material = |surface: &Surface, material, dark| {
                let acrylic = surface.acrylic.as_ref().unwrap();
                if surface.disable_live_backdrop {
                    assert!(!surface.has_host_backdrop(), "settings using the solid fallback must not change the host accent");
                    let channel = super::super::theme::mica_fallback_channel(material, dark)
                        .unwrap_or(if dark { 44 } else { 249 });
                    acrylic.assert_solid_color(u32::from(channel) * 0x010101, 1.0);
                } else {
                    acrylic.assert_material_colors(material, dark);
                    if material.base() == Backdrop::Acrylic {
                        assert!(surface.has_host_backdrop(), "Acrylic settings must sample the desktop");
                    }
                }
            };
            verify_clip(&mut surface, 240, 160, Some(8.0));
            verify_clip(&mut surface, 320, 200, None);
            verify_clip(&mut surface, 240, 160, Some(8.0));
            for material in [
                Backdrop::Acrylic,
                Backdrop::Mica,
                Backdrop::MicaAlt,
                Backdrop::Solid {
                    color: 0x123456,
                    opacity: 0.0,
                },
                Backdrop::Solid {
                    color: 0x123456,
                    opacity: 0.5,
                },
                Backdrop::Solid {
                    color: 0x123456,
                    opacity: 1.0,
                },
                Backdrop::Translucent { opacity: 0.8 },
                Backdrop::Acrylic,
            ] {
                surface.material(hwnd, material).unwrap();
                assert_eq!(
                    surface.native,
                    !matches!(material, Backdrop::Translucent { .. })
                );
                surface.acrylic.as_ref().unwrap().assert_content_visible(false);
                if matches!(
                    material,
                    Backdrop::Acrylic | Backdrop::Mica | Backdrop::MicaAlt
                ) {
                    verify_material(&surface, material, true);
                }
                if let Backdrop::Solid { color, opacity } = material {
                    surface
                        .acrylic
                        .as_ref()
                        .unwrap()
                        .assert_solid_color(color, opacity);
                }
                surface.resize(320, 200).unwrap();
            }
            for dark in [false, true] {
                surface.theme(hwnd, dark);
                for material in [Backdrop::Acrylic, Backdrop::Mica, Backdrop::MicaAlt] {
                    for strength in [0, 25, 50, 75, 100] {
                        let tuned = material.with_strength(strength);
                        surface.material(hwnd, tuned).unwrap();
                        verify_material(&surface, tuned, dark);
                        surface.acrylic.as_ref().unwrap().assert_content_visible(false);
                    }
                }
            }
        }
        unsafe {
            DestroyWindow(hwnd.0);
        }
    }

    #[test]
    fn warp_surface_draws_resizes_and_defers_without_losing_the_wakeup() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("WARP rendering regression")
            .size(96, 64)
            .style(WS_POPUP)
            .ex_style(WS_EX_NOREDIRECTIONBITMAP)
            .create()
            .unwrap();
        let hwnd = HWND(window.hwnd().cast());
        let mut surface =
            Surface::new_with_device(hwnd, 1.0, GpuDevice::new_warp().unwrap()).unwrap();
        // Simulate an early retry callback: try_begin_frame must rearm a wakeup.
        surface.retry_at.set(Some(
            std::time::Instant::now() + std::time::Duration::from_millis(16),
        ));
        assert!(surface.try_begin_frame(96, 64).unwrap().is_none());
        unsafe {
            windows_sys::Win32::Graphics::Gdi::ValidateRect(hwnd.0, std::ptr::null());
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            let mut message = MSG::default();
            unsafe {
                while PeekMessageW(&raw mut message, hwnd.0, WM_TIMER, WM_TIMER, PM_REMOVE) != 0 {
                    DispatchMessageW(&message);
                }
                if windows_sys::Win32::Graphics::Gdi::GetUpdateRect(hwnd.0, std::ptr::null_mut(), 0)
                    != 0
                {
                    break;
                }
            }
            assert!(
                std::time::Instant::now() < deadline,
                "retry lost the final redraw"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        surface.retry_at.set(None);
        for (width, height) in [(96, 64), (144, 96), (96, 64)] {
            let target = surface.try_begin_frame(width, height).unwrap().unwrap();
            super::super::canvas::draw(&target, 1.0, |frame| {
                frame.clear(windows_canvas::ColorF::new(1.0, 0.0, 0.0, 1.0));
                frame.finish()
            })
            .unwrap();
            let pixels = surface.readback().unwrap();
            assert!(
                pixels
                    .chunks_exact(4)
                    .all(|pixel| pixel == [0, 0, 255, 255])
            );
            surface.end_frame().unwrap();
            surface.retry_at.set(None);
        }
        // Exercise the flip-sequential dirty-rectangle path on a real swap chain.
        let target = surface.begin_frame(96, 64).unwrap();
        super::super::canvas::draw(&target, 1.0, |frame| {
            frame.push_clip(&windows_canvas::Rect::from_xywh(8.0, 42.0, 40.0, 16.0));
            frame.clear(windows_canvas::ColorF::new(0.0, 1.0, 0.0, 1.0));
            frame.finish()
        }).unwrap();
        let dirty = windows_sys::Win32::Foundation::RECT { left: 8, top: 42, right: 48, bottom: 58 };
        let accepted = surface.end_pane_frame(Some(dirty)).unwrap();
        assert!(surface.partial_present.get(), "dirty present was rejected by the swap chain");
        assert!(accepted || surface.retry_at.get().is_some());
        // Destruction must cancel even a still-pending queue retry.
        surface.schedule_retry(16).unwrap();
        drop(surface);
        assert_eq!(unsafe { KillTimer(hwnd.0, PRESENT_RETRY) }, 0);
    }

    #[test]
    fn fade_applies_to_native_material_and_finishes_after_a_delayed_tick() {
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("Fade integration")
            .size(240, 160)
            .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
            .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
            .create()
            .unwrap();
        let hwnd = HWND(window.hwnd().cast());
        {
            let mut surface = Surface::new_with_opacity(hwnd, 0.0).unwrap();
            surface.material(hwnd, Backdrop::Acrylic).unwrap();
            assert!(surface.native);
            // Material attachment and the first content upload must not expose
            // an opaque frame before the fade gets its first sample.
            assert_eq!(
                surface.acrylic.as_ref().unwrap().opacity_value().unwrap(),
                0.0
            );
            surface.present(240, 160, &[255; 240 * 160 * 4]).unwrap();
            assert_eq!(
                surface.acrylic.as_ref().unwrap().opacity_value().unwrap(),
                0.0
            );
            let fade =
                super::super::animation::Fade::new(std::time::Duration::from_millis(120)).unwrap();
            for (millis, expected) in [(0, 0.0), (60, 0.75), (800, 1.0)] {
                let opacity = fade
                    .sample(std::time::Duration::from_millis(millis))
                    .unwrap();
                surface.opacity(opacity).unwrap();
                let material = surface.acrylic.as_ref().unwrap().opacity_value().unwrap();
                assert!((material - expected).abs() < 0.001);
            }
        }
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd.0);
        }
    }
}
