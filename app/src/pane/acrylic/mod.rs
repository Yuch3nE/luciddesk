//! Host backdrop composition has no window-activation policy. Windows still controls
//! backdrop transparency through accessibility settings and power policy.
mod effects;
mod glass;
#[cfg(test)]
pub(super) use glass::menu_veil as glass_menu_veil;
pub(super) mod refraction;
pub(super) mod tone;
pub(super) use glass::{
    coverage as glass_coverage, optics_scale as glass_optics_scale, profile as glass_profile,
    tint_alpha as glass_tint_alpha,
};
mod transition;
use luciddesk_window::composition::host;
mod runtime;
mod menu_shadow;
mod material;
pub(super) use material::MaterialChange;
use runtime::Runtime;

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex, Weak},
};
use windows::{
    UI::{
        Color,
        Composition::{
            CompositionBorderMode, CompositionBrush, CompositionMaskBrush, ContainerVisual,
            Desktop::DesktopWindowTarget,
        },
    },
    Win32::{
        Foundation::HWND,
        System::WinRT::Composition::ICompositorDesktopInterop,
    },
    core::{Interface, Result},
};
use windows_numerics::Vector2;

struct PowerNotification(windows_sys::Win32::System::Power::HPOWERNOTIFY);
impl Drop for PowerNotification {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { windows_sys::Win32::System::Power::UnregisterPowerSettingNotification(self.0); }
        }
    }
}

pub(super) fn clear_thread_cache() {
    refraction::invalidate_wallpaper();
    menu_shadow::clear_thread_cache();
    runtime::clear_thread_cache();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FloatingGlass {
    Window,
    Menu,
    Immersive,
}

pub struct Acrylic {
    #[cfg(test)]
    pub(super) fail_material_once: std::cell::Cell<bool>,
    hwnd: HWND,
    _power_notification: PowerNotification,
    ui_settings: Option<windows::UI::ViewManagement::UISettings>,
    effects_notification: Option<i64>,
    effects_cache: std::cell::Cell<Option<bool>>,
    #[cfg(test)]
    effects_override: std::cell::Cell<Option<bool>>,
    #[cfg(test)]
    effects_queries: std::cell::Cell<usize>,
    disable_backdrop: bool,
    pub(super) floating_glass: Option<FloatingGlass>,
    glass: RefCell<Option<glass::Glass>>,
    material_brush: RefCell<Option<(bool, windows::UI::Composition::CompositionBrush)>>,
    // Only an installed background or a running fade owns the HWND policy.
    host_backdrop: RefCell<Weak<host::HostBackdrop>>,
    #[cfg(test)]
    unavailable_backdrops: std::cell::Cell<(bool, bool)>,
    runtime: Rc<Runtime>,
    target: DesktopWindowTarget,
    root: ContainerVisual,
    menu_shadow: Option<menu_shadow::MenuShadow>,
    backdrop: windows::UI::Composition::SpriteVisual,
    transition: RefCell<Option<transition::Pending>>,
    transition_state: Arc<Mutex<transition::TransitionState>>,
    #[cfg(test)]
    fail_brush_installs: std::cell::Cell<u8>,
    target_brush: RefCell<Option<material::Background>>,
    #[cfg(test)]
    animations_override: std::cell::Cell<Option<bool>>,
    target_material: std::cell::Cell<Option<luciddesk_core::Backdrop>>,
    mask_in_effect: bool,
    use_rounded_mask: bool,
    last_corner_radius: std::cell::Cell<f32>,
    rounded_mask: luciddesk_window::composition::RoundedMask,
    geometric_clip: luciddesk_window::composition::GeometricClip,
    reveal_clip: luciddesk_window::composition::RevealClip,
    content: Option<windows::UI::Composition::SpriteVisual>,
    content_brush: Option<CompositionBrush>,
    content_mask: Option<CompositionMaskBrush>,
}

impl Drop for Acrylic {
    fn drop(&mut self) {
        if let Some(settings) = self.ui_settings.as_ref()
            && let Some(token) = self.effects_notification.take()
        {
            let _ = settings.RemoveAdvancedEffectsEnabledChanged(token);
        }
        self.transition_state.lock().unwrap().cancel();
        self.transition.get_mut().take();
        self.rounded_mask.detach();
    }
}

impl Acrylic {
    #[cfg(test)]
    pub(super) fn has_glass(&self) -> bool {
        self.glass.borrow().is_some()
    }

    pub(super) fn has_host_backdrop(&self) -> bool {
        self.host_backdrop.borrow().upgrade().is_some()
    }

    pub fn new_with_opacity(hwnd: HWND, initial_opacity: f32) -> Result<Self> {
        Self::new_target(hwnd, initial_opacity, false)
    }

    pub fn new_with_content(
        hwnd: HWND,
        initial_opacity: f32,
        swap: &windows::Win32::Graphics::Dxgi::IDXGISwapChain1,
        above_children: bool,
    ) -> Result<Self> {
        let mut material = Self::new_target(hwnd, initial_opacity, above_children)?;
        material.attach_content(swap)?;
        Ok(material)
    }

    fn new_target(hwnd: HWND, initial_opacity: f32, topmost: bool) -> Result<Self> {
        let runtime = Runtime::shared()?;
        let compositor = &runtime.compositor;
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        // The target layer determines whether native child controls appear
        // above or below the composition visuals.
        let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, topmost)? };
        let root = compositor.CreateContainerVisual()?;
        root.SetOpacity(initial_opacity)?;
        root.SetBorderMode(CompositionBorderMode::Soft)?;
        root.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        let backdrop = compositor.CreateSpriteVisual()?;
        backdrop.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        let initial_brush: CompositionBrush = compositor.CreateColorBrush()?.cast()?;
        backdrop.SetBrush(&initial_brush)?;
        root.Children()?.InsertAtBottom(&backdrop)?;
        target.SetRoot(&root)?;
        let mask_in_effect = luciddesk_window::composition::windows_before_11();
        let opaque_mask = if mask_in_effect {
            Some(runtime.opaque_mask()?)
        } else {
            None
        };
        let transition_state = Arc::new(Mutex::new(transition::TransitionState::new(
            initial_brush,
            mask_in_effect,
            opaque_mask,
        )));
        let ui_settings = windows::UI::ViewManagement::UISettings::new().ok();
        let window = hwnd.0 as usize;
        let effects_notification = ui_settings.as_ref().and_then(|settings| {
            let handler = windows::Foundation::TypedEventHandler::new(move |_, _| {
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                        window as _,
                        super::composition::SYSTEM_EFFECTS_CHANGED,
                        0,
                        0,
                    );
                }
                Ok(())
            });
            settings.AdvancedEffectsEnabledChanged(&handler).ok()
        });
        Ok(Self {
            hwnd,
            _power_notification: PowerNotification(unsafe {
                windows_sys::Win32::System::Power::RegisterPowerSettingNotification(
                    hwnd.0,
                    &windows_sys::Win32::System::SystemServices::GUID_POWER_SAVING_STATUS,
                    windows_sys::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_WINDOW_HANDLE,
                )
            }),
            ui_settings,
            effects_notification,
            effects_cache: std::cell::Cell::new(None),
            #[cfg(test)]
            // Rendering tests control policy explicitly, independent of the
            // test machine's current transparency or battery-saver setting.
            effects_override: std::cell::Cell::new(Some(true)),
            #[cfg(test)]
            effects_queries: std::cell::Cell::new(0),
            disable_backdrop: false,
            floating_glass: None,
            glass: RefCell::new(None),
            material_brush: RefCell::new(None),
            host_backdrop: RefCell::new(Weak::new()),
            #[cfg(test)]
            unavailable_backdrops: std::cell::Cell::new((false, false)),
            #[cfg(test)]
            fail_material_once: std::cell::Cell::new(false),
            runtime,
            target,
            root,
            backdrop,
            transition: RefCell::new(None),
            transition_state,
            #[cfg(test)]
            fail_brush_installs: std::cell::Cell::new(0),
            target_brush: RefCell::new(None),
            #[cfg(test)]
            animations_override: std::cell::Cell::new(Some(false)),
            target_material: std::cell::Cell::new(None),
            mask_in_effect,
            use_rounded_mask: true,
            last_corner_radius: std::cell::Cell::new(0.0),
            rounded_mask: luciddesk_window::composition::RoundedMask::default(),
            geometric_clip: luciddesk_window::composition::GeometricClip::default(),
            reveal_clip: luciddesk_window::composition::RevealClip::default(),
            menu_shadow: None,
            content: None,
            content_brush: None,
            content_mask: None,
        })
    }

    pub fn round_corners(&mut self, width: u32, height: u32, radius: f32) -> Result<()> {
        self.last_corner_radius.set(radius);
        if let Some(glass) = self.glass.borrow_mut().as_mut() {
            glass.resize(self, width, height, radius)?;
        }
        if self.use_rounded_mask {
            if self.transition_state.lock().unwrap().mask_failed {
                crate::pane::render_trace(format_args!(
                    "hwnd={:?} effect mask unavailable, falling back to geometric clip",
                    self.hwnd
                ));
            } else {
                match self.apply_rounded_mask(width, height, radius) {
                    Ok(()) => return Ok(()),
                    Err(error) => {
                        crate::pane::render_trace(format_args!(
                            "hwnd={:?} rounded mask unavailable, falling back to geometric clip: {error}",
                            self.hwnd
                        ));
                    }
                }
            }
            self.clear_rounded_mask();
            self.use_rounded_mask = false;
            // The geometric corner clip now owns the root, even on a mid-animation fallback.
            self.reveal_clip.clear(&self.root)?;
        }
        self.geometric_clip
            .apply(&self.runtime.compositor, &self.root, width, height, radius)
    }

    #[cfg(test)]
    pub(super) fn set_mask_in_effect_for_test(&mut self, enabled: bool) -> Result<()> {
        self.mask_in_effect = enabled;
        self.material_brush.borrow_mut().take();
        let opaque = if enabled {
            Some(self.runtime.opaque_mask()?)
        } else {
            None
        };
        let mut state = self.transition_state.lock().unwrap();
        state.mask_in_effect = enabled;
        state.mask_failed = false;
        state.opaque_mask = opaque;
        Ok(())
    }

    pub(super) fn disable_live_backdrop(&mut self) {
        self.disable_backdrop = true;
    }

    fn apply_rounded_mask(&mut self, width: u32, height: u32, radius: f32) -> Result<()> {
        if !self
            .rounded_mask
            .update(&self.runtime.compositor, width, height, radius)?
        {
            return Ok(());
        }
        let mask = self.rounded_mask.mask_brush();
        {
            let mut state = self.transition_state.lock().unwrap();
            state.apply_mask(&self.runtime.compositor, &self.backdrop, mask.clone())?;
        }
        if let Some(content) = &self.content {
            self.rounded_mask.apply_to_visual(
                &self.runtime.compositor,
                content,
                &mut self.content_mask,
                self.content_brush.as_ref(),
            )?;
            if mask.is_none() {
                self.content_mask = None;
            }
        }
        Ok(())
    }

    fn clear_rounded_mask(&mut self) {
        self.rounded_mask.detach();
        {
            let mut state = self.transition_state.lock().unwrap();
            state.active_mask = None;
            if let Some(mask) = state.backdrop_mask.take() {
                let _ = mask.SetSource(None::<&CompositionBrush>);
                let _ = mask.SetMask(None::<&CompositionBrush>);
            }
            if let Some(source) = &state.current_source {
                if state.mask_in_effect
                    && let Some(opaque) = &state.opaque_mask
                {
                    let _ = effects::set_mask(source, opaque);
                }
                let _ = self.backdrop.SetBrush(source);
            }
        }
        if let Some(mask) = self.content_mask.take() {
            let _ = mask.SetSource(None::<&CompositionBrush>);
            let _ = mask.SetMask(None::<&CompositionBrush>);
        }
        if let (Some(content), Some(brush)) = (&self.content, &self.content_brush) {
            let _ = content.SetBrush(brush);
        }
    }

    pub(super) fn effect_uses_wallpaper(&self) -> Option<bool> {
        self.material_brush.borrow().as_ref().map(|(wallpaper, _)| *wallpaper)
    }

    pub(super) fn effects_enabled(&self) -> bool {
        #[cfg(test)]
        if let Some(enabled) = self.effects_override.get() {
            return enabled;
        }
        if let Some(enabled) = self.effects_cache.get() {
            return enabled;
        }
        #[cfg(test)]
        self.effects_queries.set(self.effects_queries.get() + 1);
        let advanced = self.ui_settings.as_ref()
            .and_then(|settings| settings.AdvancedEffectsEnabled().ok())
            .unwrap_or(true);
        let mut power = windows_sys::Win32::System::Power::SYSTEM_POWER_STATUS::default();
        let saver = unsafe {
            windows_sys::Win32::System::Power::GetSystemPowerStatus(&raw mut power) != 0
                && power.SystemStatusFlag == 1
        };
        let enabled = advanced && !saver;
        self.effects_cache.set(Some(enabled));
        enabled
    }

    pub(super) fn effects_changed(&self) {
        self.effects_cache.set(None);
    }

    #[cfg(test)]
    pub(super) fn set_effects_enabled_for_test(&self, enabled: bool) {
        self.effects_override.set(Some(enabled));
    }

    #[cfg(test)]
    pub(super) fn set_animations_for_test(&self, enabled: bool) {
        self.animations_override.set(Some(enabled));
    }

    pub fn visible(&self, visible: bool) -> Result<()> {
        // Content can share this tree; switching to a plain background must
        // hide only the material, never the application's content visual.
        self.backdrop.SetIsVisible(visible)?;
        if !visible {
            self.clear_transition()?;
            self.clear_backdrop_brush()?;
            self.target_brush.borrow_mut().take();
            self.glass.borrow_mut().take();
            self.target_material.set(None);
        }
        Ok(())
    }

    fn swap_brush(
        &self,
        swap: &windows::Win32::Graphics::Dxgi::IDXGISwapChain1,
    ) -> Result<CompositionBrush> {
        use windows::UI::Composition::CompositionStretch;
        use windows::Win32::System::WinRT::Composition::ICompositorInterop;
        let compositor = &self.runtime.compositor;
        let interop: ICompositorInterop = compositor.cast()?;
        let surface = unsafe { interop.CreateCompositionSurfaceForSwapChain(swap)? };
        let surface_brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
        // The window can resize before the next frame arrives. Keep the previous
        // buffer at its original pixel size and client origin until it is replaced.
        surface_brush.SetStretch(CompositionStretch::None)?;
        surface_brush.SetHorizontalAlignmentRatio(0.0)?;
        surface_brush.SetVerticalAlignmentRatio(0.0)?;
        surface_brush.cast()
    }

    pub(super) fn add_text_visual(
        &self,
        swap: &windows::Win32::Graphics::Dxgi::IDXGISwapChain1,
    ) -> Result<windows::UI::Composition::SpriteVisual> {
        let compositor = &self.runtime.compositor;
        let visual = compositor.CreateSpriteVisual()?;
        visual.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        visual.SetOpacity(0.)?;
        // The text surface is recreated when the size or corner radius changes.
        self.rounded_mask.apply_to_visual(
            compositor,
            &visual,
            &mut None,
            Some(&self.swap_brush(swap)?),
        )?;
        self.root.Children()?.InsertAtTop(&visual)?;
        Ok(visual)
    }

    pub(super) fn remove_text_visual(
        &self,
        visual: &windows::UI::Composition::SpriteVisual,
    ) -> Result<()> {
        self.root.Children()?.Remove(visual)
    }

    fn attach_content(
        &mut self,
        swap: &windows::Win32::Graphics::Dxgi::IDXGISwapChain1,
    ) -> Result<()> {
        let compositor = &self.runtime.compositor;
        let brush = self.swap_brush(swap)?;
        let visual = compositor.CreateSpriteVisual()?;
        visual.SetRelativeSizeAdjustment(Vector2 { x: 1.0, y: 1.0 })?;
        self.rounded_mask.apply_to_visual(
            compositor,
            &visual,
            &mut self.content_mask,
            Some(&brush),
        )?;
        self.root.Children()?.InsertAtTop(&visual)?;
        self.content_brush = Some(brush);
        self.content = Some(visual);
        Ok(())
    }

    pub fn commit_ready(&self) -> Result<Box<dyn Fn() -> bool>> {
        luciddesk_window::composition::commit_ready(&self.runtime.compositor)
    }

    pub(super) fn detach(&self) -> Result<()> {
        use windows::UI::Composition::Visual;
        if let Some(mask) = &self.content_mask {
            let _ = mask.SetSource(None::<&CompositionBrush>);
            let _ = mask.SetMask(None::<&CompositionBrush>);
        }
        if let Some(content) = &self.content {
            content.SetBrush(None::<&CompositionBrush>)?;
        }
        {
            let mut state = self.transition_state.lock().unwrap();
            state.active_mask = None;
            state.opaque_mask = None;
            if let Some(mask) = state.backdrop_mask.take() {
                let _ = mask.SetSource(None::<&CompositionBrush>);
                let _ = mask.SetMask(None::<&CompositionBrush>);
            }
            state.current_source = None;
        }
        self.backdrop.SetBrush(None::<&CompositionBrush>)?;
        self.target.SetRoot(None::<&Visual>)?;
        self.runtime.compositor.RequestCommitAsync()?;
        Ok(())
    }

    pub fn opacity(&self, opacity: f32) -> Result<()> {
        self.root.StopAnimation(&windows::core::HSTRING::from("Opacity"))?;
        self.root.SetOpacity(opacity)?;
        if let Some(shadow) = &self.menu_shadow {
            shadow.opacity(opacity)?;
        }
        Ok(())
    }

    pub fn animate_opacity(&self, from: Option<f32>, to: f32, duration: std::time::Duration) -> Result<()> {
        let animation = self.runtime.compositor.CreateScalarKeyFrameAnimation()?;
        if let Some(start) = from {
            animation.InsertKeyFrame(0.0, start)?;
        }
        animation.InsertKeyFrameWithEasingFunction(
            1.0,
            to,
            &transition::ease_out(&self.runtime.compositor)?,
        )?;
        animation.SetDuration(windows::Foundation::TimeSpan {
            Duration: (duration.as_nanos() / 100) as i64,
        })?;
        self.root.SetOpacity(to)?;
        self.root
            .StartAnimation(&windows::core::HSTRING::from("Opacity"), &animation)
    }

    /// Only the material is inset. The content and shadow keep the outer silhouette
    /// so the translucent stroke blends with the actual scene behind the popup.
    pub(super) fn inset_file_menu_material(&self, width: u32, height: u32, scale: f32) -> Result<()> {
        let inset = super::menu::WIN11_BORDER_WIDTH * scale;
        let radius = (super::menu::CORNER_RADIUS * scale - inset).max(0.0);
        let compositor = &self.runtime.compositor;
        let inner = compositor.CreateRoundedRectangleGeometry()?;
        inner.SetOffset(Vector2 { x: inset, y: inset })?;
        inner.SetSize(Vector2 {
            x: (width as f32 - 2.0 * inset).max(0.0),
            y: (height as f32 - 2.0 * inset).max(0.0),
        })?;
        inner.SetCornerRadius(Vector2 { x: radius, y: radius })?;
        self.backdrop.SetClip(&compositor.CreateGeometricClipWithGeometry(&inner)?)
    }

    #[cfg(test)]
    pub(super) fn assert_file_menu_clip(&self, width: u32, height: u32, scale: f32) {
        use windows::UI::Composition::{CompositionGeometricClip, CompositionRoundedRectangleGeometry};
        let clip: CompositionGeometricClip = self.backdrop.Clip().unwrap().cast().unwrap();
        let rect: CompositionRoundedRectangleGeometry = clip.Geometry().unwrap().cast().unwrap();
        let r = (super::menu::CORNER_RADIUS - 1.0) * scale;
        assert_eq!(rect.Offset().unwrap(), Vector2 { x: scale, y: scale });
        assert_eq!(rect.Size().unwrap(), Vector2 {
            x: width as f32 - 2.0 * scale, y: height as f32 - 2.0 * scale,
        });
        assert_eq!(rect.CornerRadius().unwrap(), Vector2 { x: r, y: r });
    }

    pub(super) fn show_menu_shadow(&mut self) -> Result<()> {
        self.menu_shadow = Some(self.create_menu_shadow(None)?);
        Ok(())
    }

    /// Move the material and the swap chain together. The fixed popup bounds
    /// crop the entering edge without scaling the text or the rounded corners.
    pub(super) fn slide_in(&mut self, from_y: i32, duration: std::time::Duration) -> Result<()> {
        let compositor = &self.runtime.compositor;
        let animation = compositor.CreateScalarKeyFrameAnimation()?;
        // Use the same split-open curve as the picker, evaluated by Composition.
        let easing = compositor.CreateCubicBezierEasingFunction(
            Vector2 { x: 0.0, y: 0.0 },
            Vector2 { x: 0.0, y: 1.0 },
        )?;
        // Composition advances before presentation. Hold the initial position
        // for the first sample so the steep start of the curve stays visible.
        const FIRST_SAMPLE: f32 = 0.0325;
        animation.InsertKeyFrame(0.0, from_y as f32)?;
        animation.InsertKeyFrame(FIRST_SAMPLE, from_y as f32)?;
        animation.InsertKeyFrameWithEasingFunction(1.0, 0.0, &easing)?;
        animation.SetDuration(windows::Foundation::TimeSpan {
            Duration: (duration.as_nanos() / 100) as i64,
        })?;
        let property = windows::core::HSTRING::from("Offset.Y");
        // Start both visuals in the same compositor commit. A missing shadow
        // must not prevent the menu from opening.
        let shadow = self.create_menu_shadow(Some((from_y, &animation))).ok();
        self.root.StartAnimation(&property, &animation)?;
        self.menu_shadow = shadow;
        Ok(())
    }

    pub(super) fn finish_slide(&mut self) -> Result<bool> {
        let shadow = self.menu_shadow.take();
        self.root.StopAnimation(&windows::core::HSTRING::from("Offset.Y"))?;
        self.root.SetOffset(windows_numerics::Vector3::default())?;
        if let Some(mut shadow) = shadow {
            shadow.settle()?;
            self.menu_shadow = Some(shadow);
            return Ok(true);
        }
        Ok(false)
    }

    /// Clip the material to the same physical rows as the dropdown content.
    pub(super) fn reveal(&mut self, width: u32, height: u32, band: &std::ops::Range<i32>) -> Result<()> {
        // With geometric corners the root already has a clip. The painter clips the
        // content, so apply the same band to the backdrop without replacing the corners.
        let visual = if self.use_rounded_mask {
            &self.root
        } else {
            &self.backdrop.cast::<ContainerVisual>()?
        };
        if band.start == 0 && band.end == height as i32 {
            return self.reveal_clip.clear(visual);
        }
        self.reveal_clip.apply(
            &self.runtime.compositor, visual, width as f32, band.start as f32, band.len() as f32,
        )
    }

    pub fn fade_in(&self) -> Result<()> {
        let animation = self.runtime.compositor.CreateScalarKeyFrameAnimation()?;
        animation.InsertKeyFrame(0.0, 0.0)?;
        if self.floating_glass.is_some() && self.glass.borrow().is_some() {
            // Ease the glass and content together on one continuous curve.
            animation.InsertKeyFrameWithEasingFunction(
                1.0,
                1.0,
                &transition::ease_out(&self.runtime.compositor)?,
            )?;
        } else {
            let (time, opacity) = luciddesk_window::controls::motion::WINDOW_FADE_MIDPOINT;
            animation.InsertKeyFrame(time, opacity)?;
            animation.InsertKeyFrame(1.0, 1.0)?;
        }
        animation.SetDuration(windows::Foundation::TimeSpan {
            Duration: (super::animation::SETTINGS_DURATION.as_nanos() / 100) as i64,
        })?;
        self.root
            .StartAnimation(&windows::core::HSTRING::from("Opacity"), &animation)
    }
}

/// Shared material recipe for the compositor and the illustrative settings preview.
pub(super) fn material_colors(material: luciddesk_core::Backdrop, dark: bool) -> (Color, Color) {
    let colors = if matches!(
        material.base(),
        luciddesk_core::Backdrop::Mica | luciddesk_core::Backdrop::MicaAlt
    ) {
        effects::mica_palette(dark, material.base() == luciddesk_core::Backdrop::MicaAlt)
    } else {
        effects::acrylic_palette(dark)
    };
    effects::adjust_strength(colors.0, colors.1, material.strength().unwrap_or(50))
}

#[cfg(test)]
mod tests;
