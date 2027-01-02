//! Transparent content surface over the system-owned backdrop; no whole-window alpha.
#![allow(clippy::wildcard_imports)]
use super::{backdrop::{MaterialChange, PaneBackdrop}, native_graphics::*};
use luciddesk_core::Backdrop;
use luciddesk_window::composition::SwapTarget;
use windows::Win32::Foundation::HWND;

use windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Error, Interface, Result};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;

mod recovery;
pub(super) use recovery::PaintRecovery;

pub(super) const SYSTEM_EFFECTS_CHANGED: u32 =
    windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 205;

pub(super) use luciddesk_window::composition::windows_before_11 as downlevel_transient_windows;

struct TextSurface {
    visual: windows::UI::Composition::SpriteVisual,
    target: SwapTarget,
    radius: f32,
    shown: std::cell::Cell<bool>,
}

pub struct Surface {
    text: Option<TextSurface>,
    text_failed: bool,
    retry_at: std::cell::Cell<Option<std::time::Instant>>,
    hwnd: HWND,
    partial_present: std::cell::Cell<bool>,
    rounded_backdrop: Option<HWND>,
    settings_region: Option<super::window::WindowShape>,
    floating_glass: Option<super::backdrop::FloatingGlass>,
    disable_live_backdrop: bool,
    pane_shadow: Option<(bool, bool, super::interface_flags::SystemCorners)>,
    pub pane_border: bool,
    pub(super) auto_ink: bool,
    pub(super) host_contrast: bool,
    pub(super) protect_text: bool,
    ink_source: Option<std::cell::RefCell<super::wallpaper::Refraction>>,
    pub pane_corner_radius: f32,
    dark: bool,
    opacity: std::cell::Cell<f32>,
    backdrop_host: Option<PaneBackdrop>,
    device: GpuDevice,
    layer: Option<Layer>,
    target: SwapTarget,
    material: Option<Backdrop>,
    effects_enabled: Option<bool>,
    backdrop_policy_cleared: bool,
    pub native: bool,
}

impl Surface {
    pub(super) fn is_current(&self) -> bool {
        self.device.is_current()
    }

    pub fn current_opacity(&self) -> f32 {
        self.opacity.get()
    }

    fn immediate_context(&self) -> Result<ID3D11DeviceContext> {
        unsafe { self.device.d3d_device().GetImmediateContext() }
    }

    pub(super) fn retire(self) {
        if let Some(layer) = &self.layer { let _ = layer.detach(); }
        if let Some(backdrop_host) = &self.backdrop_host { let _ = backdrop_host.tree.detach(); }
        let immediate = self.immediate_context();
        drop(self);
        if let Ok(immediate) = immediate {
            // A hidden pane may reopen on the same HWND. Drain D3D11's deferred
            // swap-chain destruction once the compositor and D2D references are gone.
            unsafe {
                immediate.ClearState();
                immediate.Flush();
            }
        }
        super::menu_idle::request_trim();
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
        crate::pane::render_trace(format_args!("hwnd={:?} opacity {} -> {opacity}", self.hwnd, self.opacity.get()));
        if let Some(layer) = &self.layer {
            layer.opacity(opacity)?;
        }
        if let Some(backdrop_host) = &self.backdrop_host {
            backdrop_host.opacity(opacity)?;
        }
        if let Some(layer) = &self.layer {
            layer.commit()?;
        }
        self.opacity.set(opacity);
        Ok(())
    }
    pub fn commit_ready(&self) -> Result<Box<dyn Fn() -> bool>> {
        if let Some(backdrop_host) = &self.backdrop_host {
            backdrop_host.tree.commit_ready()
        } else {
            Ok(Box::new(|| true))
        }
    }

    pub fn new_settings(hwnd: HWND) -> Result<Self> {
        // Keep native inline text fields above the settings visuals.
        Self::disable_window_shadow(hwnd)?;
        let mut surface = Self::create(hwnd, 1.0, gpu_device()?, true, false, DWMWCP_DONOTROUND)?;
        surface.disable_live_backdrop = !luciddesk_window::materials::transient_backdrop_enabled();
        surface.floating_glass = Some(super::backdrop::FloatingGlass::Window);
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

    #[cfg(test)]
    pub fn new_flyout(hwnd: HWND, initial_opacity: f32) -> Result<Self> {
        Self::new_flyout_with_glass(hwnd, initial_opacity, super::backdrop::FloatingGlass::Menu)
    }

    pub(super) fn new_flyout_with_glass(
        hwnd: HWND,
        initial_opacity: f32,
        glass: super::backdrop::FloatingGlass,
    ) -> Result<Self> {
        luciddesk_window::composition::disable_window_transitions(hwnd.0);
        let mut surface = Self::create(hwnd, initial_opacity, gpu_device()?, true, true, DWMWCP_DONOTROUND)?;
        Self::disable_system_frame(hwnd)?;
        surface.disable_live_backdrop = !luciddesk_window::materials::transient_backdrop_enabled();
        surface.floating_glass = Some(glass);
        surface.rounded_backdrop = Some(hwnd);
        surface.pane_corner_radius = super::menu::CORNER_RADIUS;
        Ok(surface)
    }

    /// Each popup has fixed bounds. Install the clip once, before its first presentation.
    pub(super) fn inset_file_menu_material(&self, width: u32, height: u32, scale: f32) {
        if let Some(tree) = &self.backdrop_host
            && let Err(error) = tree.inset_file_menu_material(width, height, scale)
        {
            // Keep the full material and draw the rim over it if geometric clips fail.
            crate::pane::render_trace(format_args!("file menu backdrop clip: {error}"));
        }
    }

    /// Attach after the first paint so the shadow uses the final rounded mask.
    pub(super) fn show_file_menu_shadow(&mut self) -> Result<()> {
        if self.layer.is_none()
            && let Some(tree) = &mut self.backdrop_host
            && tree.show_menu_shadow().is_ok()
        {
            return Ok(());
        }
        self.enable_file_menu_shadow()
    }

    pub(super) fn slide_file_menu(&mut self, from_y: i32, duration: std::time::Duration) -> bool {
        self.layer.is_none() && self.backdrop_host.as_mut().is_some_and(|tree| {
            tree.slide_in(from_y, duration).is_ok()
        })
    }

    pub(super) fn finish_file_menu_slide(&mut self) -> Result<()> {
        // Keep the same shadow at rest. Switching to DWM would darken it on
        // the last frame. A split tree or an unavailable shadow uses DWM.
        if self.layer.is_none()
            && let Some(tree) = &mut self.backdrop_host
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
            && let Some(backdrop_host) = &self.backdrop_host
        {
            backdrop_host.fade_in()?;
            self.opacity.set(1.0);
        }
        Ok(())
    }

    pub fn animate_opacity(
        &self,
        from: Option<f32>,
        to: f32,
        duration: std::time::Duration,
    ) -> Result<()> {
        if self.layer.is_none()
            && let Some(backdrop_host) = &self.backdrop_host
        {
            backdrop_host.tree.animate_opacity(from, to, duration)?;
            self.opacity.set(to);
            return Ok(());
        }
        self.opacity(to)
    }

    pub fn new_pane(hwnd: HWND) -> Result<Self> {
        Self::new_pane_with_opacity(hwnd, 1.0)
    }

    pub fn new_pane_with_opacity(hwnd: HWND, initial_opacity: f32) -> Result<Self> {
        // Destroying a shared pane tree can flash the desktop on Windows 10.
        let mut surface = if luciddesk_window::composition::windows_before_11() {
            Self::new_with_opacity(hwnd, initial_opacity)?
        } else {
            Self::create(hwnd, initial_opacity, gpu_device()?, true, true, DWMWCP_DONOTROUND)?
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
        Self::set_corner_preference(hwnd, DWMWCP_DONOTROUND)
    }

    fn set_corner_preference(hwnd: HWND, corner: DWM_WINDOW_CORNER_PREFERENCE) -> Result<()> {
        // Windows 10 lacks the DWM corner attribute. Keep custom clipping there.
        match unsafe { set_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner) } {
            Err(error) if error.code() == windows::Win32::Foundation::E_INVALIDARG => Ok(()),
            result => result,
        }
    }

    fn update_pane_shadow(&mut self) -> Result<()> {
        self.set_pane_shadow(super::interface_flags::effective_panel_shadow())
    }

    fn set_pane_shadow(&mut self, enabled: bool) -> Result<()> {
        use super::interface_flags::{SystemCorners, system_corners};
        let corners = system_corners();
        let state = (enabled, self.pane_border, corners);
        if self.pane_shadow.is_none_or(|old| old == state) {
            return Ok(());
        }
        let policy = if enabled {
            windows::Win32::Graphics::Dwm::DWMNCRP_ENABLED.0
        } else {
            DWMNCRP_DISABLED
        };
        unsafe { set_attribute(self.hwnd, DWMWA_NCRENDERING_POLICY, &policy)?; }
        // DWM owns both the outline and shadow. A second, independently
        // rounded backdrop would expose the non-client black base.
        let corner = match (enabled, corners) {
            (false, _) | (_, SystemCorners::Square) => DWMWCP_DONOTROUND,
            (true, SystemCorners::Round) => DWMWCP_ROUND,
            (true, SystemCorners::Small) => windows::Win32::Graphics::Dwm::DWMWCP_ROUNDSMALL.0,
        };
        Self::set_corner_preference(self.hwnd, corner)?;
        let border = if enabled && self.pane_border { 0xffff_ffffu32 } else { 0xffff_fffeu32 };
        let _ = unsafe { set_attribute(self.hwnd, DWMWA_BORDER_COLOR, &border) };
        self.pane_shadow = Some(state);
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
            let dxgi: IDXGIDevice = device.d3d_device().cast()?;
            let mut bounds = windows_sys::Win32::Foundation::RECT::default();
            windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd.0, &raw mut bounds);
            let target = SwapTarget::new(
                &device, bounds.right.max(1) as u32, bounds.bottom.max(1) as u32,
            )?;
            let backdrop_host = if shared_tree {
                match PaneBackdrop::new_with_content(hwnd, initial_opacity, target.swap(), above_children)
                {
                    Ok(material) => Some(material),
                    Err(error) => {
                        luciddesk_diagnostics::emit!(luciddesk_diagnostics::Level::Warn, "pane.composition", "Shared composition unavailable: {error}");
                        crate::pane::render_trace(format_args!("hwnd={hwnd:?} shared composition failed: {error}"));
                        None
                    }
                }
            } else {
                None
            };
            let layer = if backdrop_host.is_some() {
                None
            } else {
                // Split trees need both HWND targets. Reserve the lower slot for
                // PaneBackdrop::new_with_opacity, or the first material fails with
                // DCOMPOSITION_ERROR_WINDOW_ALREADY_COMPOSED.
                Some(Layer::new(hwnd, &dxgi, target.swap(), initial_opacity, true)?)
            };
            crate::pane::render_trace(format_args!("hwnd={hwnd:?} surface created shared={} opacity={initial_opacity}", backdrop_host.is_some()));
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
                partial_present: std::cell::Cell::new(true),
                rounded_backdrop: None,
                floating_glass: None,
                settings_region: None,
                disable_live_backdrop: false,
                pane_shadow: None,
                pane_border: true,
                auto_ink: false,
                host_contrast: false,
                protect_text: false,
                ink_source: None,
                pane_corner_radius: luciddesk_core::PaneOptions::DEFAULT.corner_radius,
                dark: true,
                opacity: std::cell::Cell::new(initial_opacity),
                effects_enabled: None,
                backdrop_host,
                device,
                layer,
                target,
                material: None,
                backdrop_policy_cleared: false,
                native: false,
            })
        }
    }

    /// Only touch a live surface. The pending paint still updates text and
    /// contrast, and retries through `PaintRecovery` if this early apply fails.
    pub(super) fn preview_pane(&mut self, model: &std::cell::RefCell<super::GroupModel>) {
        if self.native
            && self.is_current()
            && super::visibility::drawable(self.hwnd.0)
            && model.try_borrow_mut().is_ok_and(|m| {
                m.show_background && m.material_preview == Some(m.backdrop)
            })
        {
            let _ = self.apply_pane(self.hwnd, model);
        }
    }

    /// Apply the same material, preview and frame policy to every pane. Release
    /// the model borrow before calling DWM, which can dispatch window messages.
    pub(super) fn apply_pane(&mut self, hwnd: HWND, model: &std::cell::RefCell<super::GroupModel>) -> Result<()> {
        use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongW, WS_EX_TOPMOST};
        let (dark, mut backdrop, preview, show_background, adaptive, protected, text) = {
            let m = model.borrow();
            self.pane_corner_radius = super::interface_flags::pane_corner_radius(m.options.corner_radius);
            self.pane_border = m.options.border;
            let adaptive = m.options.text == luciddesk_core::PanelText::Auto
                && m.options.adaptive_text != luciddesk_core::AdaptiveText::Off;
            (m.dark, m.backdrop, m.material_preview == Some(m.backdrop), m.show_background,
                adaptive, m.options.text_protection, m.options.text)
        };
        if !show_background {
            backdrop = Backdrop::Translucent { opacity: 0.0 };
        }
        self.theme(hwnd, dark);
        self.set_material(hwnd, backdrop, preview)?;
        // The effective brush can differ from the request on older Windows or
        // with transparency effects disabled. Only track a visible source.
        let sample = show_background && (adaptive || protected)
            && self.ink_material().is_some_and(|material| {
                let light = super::theme::text_polarity(material, dark, text, true);
                super::theme::MaterialTone::new(material, dark).needs_wallpaper(light)
            });
        // A topmost host brush can show an application instead of wallpaper.
        // Use the brush bound, without capturing another window's contents.
        self.host_contrast = sample && self.has_host_backdrop()
            && self.ink_material().is_some_and(|m| m.base() == Backdrop::Acrylic)
            && unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0;
        let sample = sample && !self.host_contrast;
        self.auto_ink = sample && adaptive && !protected;
        self.protect_text = sample && protected;
        if sample && !self.uses_glass() {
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
        if let Some(backdrop_host) = &self.backdrop_host {
            backdrop_host.effects_changed();
        }
    }

    pub(super) fn ink_material(&self) -> Option<Backdrop> {
        if !self.native { return None; }
        Some(self.backdrop_host.as_ref()?.ink_material(self.material?, self.dark))
    }

    fn material_sample(&self) -> Option<super::theme::Sample> {
        let source = if self.uses_glass() {
            self.backdrop_host.as_ref()?.glass_sample()?
        } else {
            self.ink_source.as_ref()?.borrow().sample()?
        };
        Some(source.through(self.ink_material()?, self.dark))
    }

    pub(super) fn ink_sample(&self) -> Option<super::theme::Sample> {
        if self.auto_ink { self.material_sample() } else { None }
    }

    pub(super) fn protection_sample(&self) -> Option<super::theme::Sample> {
        if self.protect_text { self.material_sample() } else { None }
    }

    fn glass_corner_radius(&self) -> f32 {
        use super::interface_flags::SystemCorners;
        match self.pane_shadow {
            Some((true, _, SystemCorners::Round)) => 8.0,
            Some((true, _, SystemCorners::Small)) => 4.0,
            Some((true, _, SystemCorners::Square)) => 0.0,
            _ => self.pane_corner_radius,
        }
    }

    /// Position changes can also switch ink when the wallpaper contrast changes.
    pub(super) fn refresh_refraction(&self, enabled: bool) -> Result<bool> {
        if self.pane_shadow.is_none() { return Ok(false); }
        let Some(backdrop_host) = &self.backdrop_host else { return Ok(false) };
        let (w, h) = self.target.size();
        if !self.uses_glass() {
            if let Some(source) = &self.ink_source {
                // Mica samples Windows wallpaper, not a running desktop player.
                let live = enabled && backdrop_host.effect_uses_wallpaper() != Some(true);
                let _ = source.borrow_mut().update(None, self.hwnd, w, h, 0., 1., self.dark, live);
            }
            return Ok(false);
        }
        let radius = (self.glass_corner_radius() * super::window::common::scale(self.hwnd.0))
            .clamp(0., w.min(h) as f32 * 0.5);
        backdrop_host.resize_glass(w, h, radius)?;
        backdrop_host.update_refraction(enabled, self.auto_ink || self.protect_text, w, h, radius)
    }

    pub(super) fn uses_glass(&self) -> bool {
        self.material.is_some_and(|m| m.base() == Backdrop::LiquidGlass)
    }

    pub(super) fn has_host_backdrop(&self) -> bool {
        self.backdrop_host
            .as_ref()
            .is_some_and(PaneBackdrop::has_host_backdrop)
    }

    pub(super) fn has_live_backdrop(&self) -> bool {
        self.backdrop_host.as_ref().is_some_and(|tree| {
            tree.has_host_backdrop() || tree.effect_uses_wallpaper() == Some(true)
        })
    }

    pub fn material(&mut self, hwnd: HWND, material: Backdrop) -> Result<()> {
        self.set_material(hwnd, material, false)
    }

    pub(super) fn set_material(&mut self, hwnd: HWND, material: Backdrop, preview: bool) -> Result<()> {
        let effects_enabled = self.backdrop_host.as_ref().is_none_or(PaneBackdrop::effects_enabled);
        if !preview && self.material == Some(material) && self.effects_enabled == Some(effects_enabled) {
            return Ok(());
        }
        // Cache only a completed application. Errors reach the window's bounded
        // PaintRecovery path, which discards this composition tree before retrying.
        self.material = None;
        if !self.backdrop_policy_cleared {
            let kind = DWMSBT_NONE;
            let _ = unsafe { set_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &kind) };
            self.backdrop_policy_cleared = true;
        }
        self.native = false;
        if luciddesk_window::materials::is_live_material(material.kind())
            || matches!(material, Backdrop::Solid { .. })
        {
            if self.backdrop_host.is_none() {
                self.backdrop_host = Some(PaneBackdrop::new_with_opacity(hwnd, self.opacity.get())?);
            }
            let backdrop_host = self.backdrop_host.as_mut().unwrap();
            // Split composition trees create the backdrop lazily. Apply the
            // window's role for both eager and deferred creation.
            backdrop_host.floating_glass = self.floating_glass;
            if self.disable_live_backdrop {
                // The pre-Win11 host accent can repaint the desktop whenever
                // a transient window attaches or releases its live backdrop.
                backdrop_host.disable_live_backdrop();
            }
            let change = if preview {
                MaterialChange::Preview
            } else if self.pane_shadow.is_some()
                && material.base() == Backdrop::LiquidGlass
                && super::interface_flags::refract_wallpaper()
            {
                MaterialChange::Refract
            } else {
                MaterialChange::Apply
            };
            backdrop_host.set_material(material, self.dark, change)?;
            self.native = true;
        } else if let Some(backdrop_host) = &self.backdrop_host {
            backdrop_host.visible(false)?;
        }
        self.effects_enabled = Some(effects_enabled);
        self.material = Some(material);
        crate::pane::render_trace(format_args!("hwnd={hwnd:?} material={material:?} dark={} composition_material={}", self.dark, self.native));
        Ok(())
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        if width == 0 || height == 0 {
            return Err(Error::from_hresult(
                windows::Win32::Foundation::E_INVALIDARG,
            ));
        }
        self.target.resize(width, height)?;
        let uses_glass = self.uses_glass();
        if let (Some(hwnd), Some(backdrop_host)) = (self.rounded_backdrop, &mut self.backdrop_host) {
            let scale = super::window::common::scale(hwnd.0);
            let radius = if self.pane_shadow.is_some_and(|(enabled, _, _)| enabled)
                || self.pane_corner_radius == 0.0
            {
                0.0
            } else {
                self.pane_corner_radius * scale
            };
            backdrop_host.round_corners(width, height, radius)?;
            if self.pane_shadow.is_some() {
                self.refresh_refraction(super::interface_flags::refract_wallpaper())?;
            } else if uses_glass {
                // Floating Liquid Glass (Settings, Flyouts) uses HostBackdrop
                // rather than wallpaper refraction; keep its 20 DIP optical
                // bevel rim synced to the live window dimensions and radius.
                backdrop_host.resize_glass(width, height, radius)?;
            }
        }
        Ok(())
    }

    pub fn begin_frame(&mut self, width: u32, height: u32) -> Result<ID2D1DeviceContext> {
        self.resize(width, height)?;
        Ok(self.target.drawing().clone())
    }

    /// Backpressure before rasterization, rather than drawing frames a full
    /// presentation queue cannot accept. The pending timer retains the redraw.
    pub fn try_begin_frame(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<Option<ID2D1DeviceContext>> {
        if self.pane_shadow.is_some() {
            self.update_pane_shadow()?;
        }
        if let Some(at) = self.retry_at.get() {
            let remaining = at.saturating_duration_since(std::time::Instant::now());
            if !remaining.is_zero() {
                // A timer can run just before the deadline. Preserve a wakeup
                // even after that callback validated the previous paint request.
                self.schedule_retry(remaining.as_millis() as u32 + 1)?;
                return Ok(None);
            }
        }
        let target = self.begin_frame(width, height)?;
        // resize() drives refraction. Never submit content alone on cold start
        // or prematurely repaint Liquid Glass chrome while the previous material
        // is still held awaiting the first refracted lens frame.
        Ok((!self.awaiting_first_glass() && !self.awaiting_glass_switch()).then_some(target))
    }

    pub(super) fn awaiting_first_glass(&self) -> bool {
        self.pane_shadow.is_some() && self.uses_glass()
            && self.backdrop_host.as_ref().is_some_and(PaneBackdrop::awaiting_first_glass)
    }

    pub(super) fn awaiting_glass_switch(&self) -> bool {
        self.pane_shadow.is_some() && self.uses_glass()
            && self.backdrop_host.as_ref().is_some_and(PaneBackdrop::awaiting_glass_switch)
    }

    #[cfg(test)]
    pub(super) fn set_animations_for_test(&self, enabled: bool) {
        if let Some(backdrop_host) = &self.backdrop_host {
            backdrop_host.set_animations_for_test(enabled);
        }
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
        if let Some(backdrop_host) = self.backdrop_host.as_mut() {
            let (w, h) = self.target.size();
            backdrop_host.tree.reveal(w, h, band)?;
        }
        Ok(())
    }

    pub(super) fn has_composition_clip(&self) -> bool {
        self.layer.is_none() && self.backdrop_host.is_some()
    }

    pub(super) fn fallback_corner_radius(&self, radius: f32) -> f32 {
        // Both shared-tree composition surfaces and split-tree D2D + backdrop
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
        self.submit(self.target.swap(), dirty, false)
    }

    pub(super) fn text_target(
        &mut self,
        enabled: bool,
        scale: f32,
    ) -> Result<Option<ID2D1DeviceContext>> {
        if !enabled || !self.has_composition_clip() || self.text_failed {
            // Keep the visible overlay until the inline replacement is accepted.
            return Ok(None);
        }
        let Some(backdrop_host) = self.backdrop_host.as_ref() else {
            return Ok(None);
        };
        let (w, h) = self.target.size();
        let radius = if self.pane_shadow.is_some_and(|(enabled, _, _)| enabled) {
            0.0
        } else {
            self.pane_corner_radius * scale
        };
        if let Some(text) = &self.text {
            if (text.target.size(), text.radius) == ((w, h), radius) {
                return Ok(Some(text.target.drawing().clone()));
            }
            backdrop_host.tree.remove_overlay(&text.visual)?;
            self.text = None;
        }
        let create = || -> Result<TextSurface> {
            let target = SwapTarget::new(&self.device, w, h)?;
            let visual = backdrop_host.tree.add_overlay(target.swap())?;
            Ok(TextSurface {
                visual,
                target,
                radius,
                shown: std::cell::Cell::new(false),
            })
        };
        match create() {
            Ok(text) => {
                let target = text.target.drawing().clone();
                self.text = Some(text);
                Ok(Some(target))
            }
            Err(error) => {
                self.text_failed = true;
                crate::pane::render_trace(format_args!(
                    "text visual unavailable: {error}"
                ));
                Ok(None)
            }
        }
    }

    pub(super) fn text_needs_first_frame(&self) -> bool {
        self.text.as_ref().is_some_and(|text| !text.shown.get())
    }

    pub(super) fn retire_text(&mut self) -> Result<()> {
        if let (Some(text), Some(host)) = (&self.text, &self.backdrop_host) {
            host.tree.remove_overlay(&text.visual)?;
            self.text = None;
        }
        Ok(())
    }

    pub(super) fn end_text_frame(
        &self,
        ink_retry: bool,
        dirty: Option<windows_sys::Win32::Foundation::RECT>,
    ) -> Result<bool> {
        let Some(text) = &self.text else {
            return Ok(false);
        };
        let accepted = self.submit(text.target.swap(), dirty, ink_retry)?;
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
            crate::pane::render_trace(format_args!("hwnd={:?} Present={result:?}", self.hwnd));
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
}

const PRESENT_RETRY: usize = 0x4c50_4750;
const GLASS_RETRY: usize = 0x4c50_4751;

// A successful foreground Present must not cancel a pending wallpaper retry.
pub(super) fn retry_glass(hwnd: HWND) -> Result<()> {
    if unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SetTimer(
            hwnd.0, GLASS_RETRY, 16, Some(retry_present),
        )
    } == 0 {
        return Err(Error::from_thread());
    }
    Ok(())
}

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
        crate::pane::render_trace(format_args!("hwnd={:?} surface dropped", self.hwnd));
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::KillTimer(self.hwnd.0, GLASS_RETRY);
            windows_sys::Win32::UI::WindowsAndMessaging::KillTimer(self.hwnd.0, PRESENT_RETRY);
        }
    }
}

#[cfg(test)]
pub(super) mod animation_tests;
