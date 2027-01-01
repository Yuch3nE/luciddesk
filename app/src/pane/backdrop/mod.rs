//! Pane material policy and lifetimes. The shared visual tree owns all
//! composition layers, masks and swap-chain attachments.
mod glass;
mod material;
mod power;

use super::menu::shadow::MenuShadow;
use luciddesk_window::{
    composition::{VisualTree, windows_before_11},
    materials::{self, Background, MaterialHost},
};
pub(super) use material::MaterialChange;
use std::cell::{Cell, RefCell};
use windows::{Win32::Foundation::HWND, core::Result};

pub(super) fn clear_thread_cache() {
    power::clear_thread_cache();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FloatingGlass {
    Window,
    Menu,
    Immersive,
}

pub(super) struct PaneBackdrop {
    #[cfg(test)]
    pub(super) fail_material_once: Cell<bool>,
    pub(super) hwnd: HWND,
    pub(super) tree: VisualTree,
    pub(super) menu_shadow: Option<MenuShadow>,
    _power_notification: power::Subscription,
    ui_settings: Option<windows::UI::ViewManagement::UISettings>,
    effects_notification: Option<i64>,
    effects_cache: Cell<Option<bool>>,
    #[cfg(test)]
    effects_override: Cell<Option<bool>>,
    #[cfg(test)]
    effects_queries: Cell<usize>,
    disable_backdrop: bool,
    pub(super) floating_glass: Option<FloatingGlass>,
    glass: RefCell<Option<glass::Glass>>,
    material_host: MaterialHost,
    #[cfg(test)]
    unavailable_backdrops: Cell<(bool, bool)>,
    #[cfg(test)]
    animations_override: Cell<Option<bool>>,
    last_corner_radius: Cell<f32>,
}

impl Drop for PaneBackdrop {
    fn drop(&mut self) {
        if let Some(settings) = self.ui_settings.as_ref()
            && let Some(token) = self.effects_notification.take()
        {
            let _ = settings.RemoveAdvancedEffectsEnabledChanged(token);
        }
    }
}

impl PaneBackdrop {
    #[cfg(test)]
    pub(super) fn has_glass(&self) -> bool {
        self.glass.borrow().is_some()
    }

    pub(super) fn has_host_backdrop(&self) -> bool {
        self.material_host.has_host_backdrop()
    }

    pub fn new_with_opacity(hwnd: HWND, initial_opacity: f32) -> Result<Self> {
        Self::new_target(hwnd, initial_opacity, false, windows_before_11())
    }

    pub fn new_with_content(
        hwnd: HWND,
        initial_opacity: f32,
        swap: &windows::Win32::Graphics::Dxgi::IDXGISwapChain1,
        above_children: bool,
    ) -> Result<Self> {
        let mut material =
            Self::new_target(hwnd, initial_opacity, above_children, windows_before_11())?;
        material.tree.attach_content(swap)?;
        Ok(material)
    }

    fn new_target(
        hwnd: HWND,
        initial_opacity: f32,
        topmost: bool,
        mask_in_effect: bool,
    ) -> Result<Self> {
        let tree = VisualTree::new(hwnd, initial_opacity, topmost, mask_in_effect)?;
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
            _power_notification: power::Subscription::for_window(hwnd.0),
            ui_settings,
            effects_notification,
            effects_cache: Cell::new(None),
            #[cfg(test)]
            // Rendering tests control policy explicitly, independent of the
            // test machine's current transparency or battery-saver setting.
            effects_override: Cell::new(Some(true)),
            #[cfg(test)]
            effects_queries: Cell::new(0),
            disable_backdrop: false,
            floating_glass: None,
            glass: RefCell::new(None),
            material_host: MaterialHost::new(hwnd, tree.resources().clone()),
            tree,
            menu_shadow: None,
            #[cfg(test)]
            unavailable_backdrops: Cell::new((false, false)),
            #[cfg(test)]
            fail_material_once: Cell::new(false),
            #[cfg(test)]
            animations_override: Cell::new(Some(false)),
            last_corner_radius: Cell::new(0.0),
        })
    }

    pub fn round_corners(&mut self, width: u32, height: u32, radius: f32) -> Result<()> {
        self.resize_glass(width, height, radius)?;
        self.tree.round_corners(width, height, radius, |error| {
            crate::pane::render_trace(format_args!(
                "hwnd={:?} rounded mask unavailable, falling back to geometric clip: {error}",
                self.hwnd
            ));
        })
    }

    pub(super) fn disable_live_backdrop(&mut self) {
        self.disable_backdrop = true;
    }

    pub(super) fn effect_uses_wallpaper(&self) -> Option<bool> {
        self.material_host.effect_uses_wallpaper()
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
        let enabled = materials::effects_enabled(self.ui_settings.as_ref());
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
        self.tree.backdrop().SetIsVisible(visible)?;
        if !visible {
            self.tree.transition().clear()?;
            self.glass.borrow_mut().take();
        }
        Ok(())
    }

    pub fn opacity(&self, opacity: f32) -> Result<()> {
        self.tree.opacity(opacity)?;
        if let Some(shadow) = &self.menu_shadow {
            shadow.opacity(opacity)?;
        }
        Ok(())
    }

    pub fn fade_in(&self) -> Result<()> {
        let continuous = self.floating_glass.is_some() && self.glass.borrow().is_some();
        let midpoint =
            (!continuous).then_some(luciddesk_ui::controls::motion::WINDOW_FADE_MIDPOINT);
        self.tree
            .fade_in(super::animation::SETTINGS_DURATION, midpoint)
    }
}

#[cfg(test)]
mod tests;
