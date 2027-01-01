//! Pane glass policy, wallpaper availability and first-frame scheduling.
use super::{FloatingGlass, PaneBackdrop};
use crate::pane::{wallpaper::Refraction, window::common};
use luciddesk_window::materials::glass::{
    GlassPlate, GlassStyle, fallback_tint, menu_veil, optics_scale, window_glass_veil,
};
use std::time::{Duration, Instant};
use windows::{UI::Composition::CompositionBrush, Win32::Foundation::HWND, core::Result};
use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

// A paused player might never deliver its first frame. Wake the normal paint
// path once to crossfade to the tinted fallback instead of waiting indefinitely.
struct FirstFrameWait {
    hwnd: HWND,
    deadline: Instant,
}

impl FirstFrameWait {
    const TIMER: usize = 0x4c_52_04;
    const TIMEOUT: Duration = Duration::from_millis(350);

    fn new(hwnd: HWND) -> Option<Self> {
        unsafe extern "system" fn wake(
            hwnd: windows_sys::Win32::Foundation::HWND,
            _: u32,
            id: usize,
            _: u32,
        ) {
            unsafe { KillTimer(hwnd, id) };
            common::invalidate(hwnd);
        }
        let deadline = Instant::now() + Self::TIMEOUT;
        let timer = unsafe {
            SetTimer(
                hwnd.0,
                Self::TIMER,
                Self::TIMEOUT.as_millis() as u32,
                Some(wake),
            )
        };
        (timer != 0).then_some(Self { hwnd, deadline })
    }
}

impl Drop for FirstFrameWait {
    fn drop(&mut self) {
        unsafe { KillTimer(self.hwnd.0, Self::TIMER) };
    }
}

pub(super) struct Glass {
    pub(super) plate: GlassPlate,
    wallpaper: Refraction,
    pending: Option<FirstFrameWait>,
}

impl Glass {
    pub(super) fn defer_transition(&mut self, hwnd: HWND, entering: bool) -> bool {
        if !entering {
            self.pending = None;
        } else if self.pending.is_none() {
            self.pending = FirstFrameWait::new(hwnd);
        }
        self.pending.is_some()
    }

    pub(super) fn resize(
        &mut self,
        pane: &PaneBackdrop,
        width: u32,
        height: u32,
        radius: f32,
    ) -> Result<()> {
        let scale = common::scale(pane.hwnd.0);
        self.plate.resize([width, height], radius, scale)
    }
}

impl PaneBackdrop {
    pub(in crate::pane) fn glass_sample(&self) -> Option<crate::pane::theme::Sample> {
        self.glass.borrow().as_ref()?.wallpaper.sample()
    }

    pub(super) fn glass_ink_material(&self) -> Option<luciddesk_core::Backdrop> {
        let slot = self.glass.borrow();
        let glass = slot.as_ref()?;
        let style = glass.plate.style();
        Some(if glass.plate.source().is_none() {
            // With refraction off we still sample for ink, but the actual
            // desktop is covered only by the flat fallback tint.
            luciddesk_window::materials::solid_backdrop(fallback_tint(style.dark, style.strength))
        } else {
            luciddesk_core::Backdrop::LiquidGlass.with_strength(style.strength)
        })
    }

    pub(in crate::pane) fn resize_glass(&self, width: u32, height: u32, radius: f32) -> Result<()> {
        self.last_corner_radius.set(radius);
        if let Some(glass) = self.glass.borrow_mut().as_mut() {
            glass.resize(self, width, height, radius)?;
        }
        Ok(())
    }

    pub(in crate::pane) fn awaiting_first_glass(&self) -> bool {
        self.tree.transition().target_material().is_none()
            && self
                .glass
                .borrow()
                .as_ref()
                .is_some_and(|glass| glass.pending.is_some())
    }

    pub(in crate::pane) fn awaiting_glass_switch(&self) -> bool {
        self.tree.transition().target_material().is_some()
            && self
                .glass
                .borrow()
                .as_ref()
                .is_some_and(|glass| glass.pending.is_some())
    }

    pub(in crate::pane) fn update_refraction(
        &self,
        enabled: bool,
        auto_ink: bool,
        w: u32,
        h: u32,
        radius: f32,
    ) -> Result<bool> {
        let mut slot = self.glass.borrow_mut();
        let Some(glass) = slot.as_mut() else {
            return Ok(false);
        };
        let style = glass.plate.style();
        let strength = optics_scale(style.strength);
        let dark = style.dark;
        let next = if enabled || auto_ink {
            glass
                .wallpaper
                .update(
                    enabled.then_some(self.tree.compositor()),
                    self.hwnd,
                    w,
                    h,
                    radius,
                    strength,
                    dark,
                    enabled,
                )
                .unwrap_or_else(|error| {
                    crate::pane::render_trace(format_args!("glass output unavailable: {error}"));
                    glass.wallpaper.disable_until_reload();
                    None
                })
        } else {
            glass.wallpaper = Refraction::default();
            None
        };
        if enabled && next.is_none() && glass.wallpaper.awaiting_frame() {
            // Reloads replace the decoder/stream before the next output exists.
            // The installed surface brush still owns the last presented image.
            if glass.plate.source().is_some()
                || glass
                    .pending
                    .as_ref()
                    .is_some_and(|wait| Instant::now() < wait.deadline)
            {
                return Ok(false);
            }
        }
        if next.as_ref() == glass.plate.source() && glass.pending.is_none() {
            return Ok(next.is_some());
        }
        // A new swap chain replaces a wallpaper (or upgrades the post-timeout
        // clear tint), while ordinary video frames reuse the existing brush.
        // Fade only replacements, keeping the same rim and strength.
        if let Some(source) = next.as_ref()
            && Some(source) != glass.plate.source()
            && glass.pending.is_none()
            && self.animate_material()
            && let Ok(plate) = glass.plate.with_source(source)
        {
            let background = super::Background::plain(plate.brush().clone());
            drop(slot);
            self.replace_background(background, luciddesk_core::Backdrop::LiquidGlass, true)?;
            if let Some(glass) = self.glass.borrow_mut().as_mut() {
                glass.plate = plate;
            }
            return Ok(true);
        }
        glass.plate.set_source(next.as_ref())?;
        if glass.pending.is_some() {
            let background = super::Background::plain(glass.plate.brush().clone());
            drop(slot);
            self.replace_background(
                background,
                luciddesk_core::Backdrop::LiquidGlass,
                self.animate_material(),
            )?;
            self.visible(true)?;
            if let Some(glass) = self.glass.borrow_mut().as_mut() {
                glass.pending = None;
            }
        }
        Ok(next.is_some())
    }

    pub(super) fn glass_brush(&self, strength: u8, dark: bool) -> Result<CompositionBrush> {
        // Pin both the body and the rim, including when reusing an existing brush.
        let (strength, veil_color) = match self.floating_glass {
            Some(FloatingGlass::Window) => (50, Some(window_glass_veil(dark))),
            Some(FloatingGlass::Menu) => (50, Some(menu_veil(dark))),
            Some(FloatingGlass::Immersive) => (strength, Some(fallback_tint(dark, strength))),
            None => (strength, None),
        };
        let mut slot = self.glass.borrow_mut();
        let style = GlassStyle {
            strength,
            dark,
            veil: veil_color,
        };
        if let Some(glass) = slot.as_mut()
            && glass.plate.restyle(style)?
        {
            return Ok(glass.plate.brush().clone());
        }
        let rect = common::client(self.hwnd.0);
        let (w, h, r) = self.tree.bounds().unwrap_or((
            rect.right as u32,
            rect.bottom as u32,
            self.last_corner_radius.get(),
        ));
        let plate = GlassPlate::new(
            self.tree.resources().clone(),
            style,
            [w, h],
            r,
            common::scale(self.hwnd.0),
            self.tree.transition().mask_in_effect(),
        )?;
        let brush = plate.brush().clone();
        *slot = Some(Glass {
            plate,
            wallpaper: Refraction::default(),
            pending: None,
        });
        Ok(brush)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use luciddesk_window::materials::glass::coverage;
    use windows::{
        UI::Composition::{CompositionColorBrush, CompositionEffectBrush},
        core::{HSTRING, Interface},
    };

    #[test]
    fn only_immersive_glass_menus_follow_the_panel_tint_and_rim() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{WS_EX_NOREDIRECTIONBITMAP, WS_POPUP};
        let _sta = crate::pane::test_support::apartment();
        let window = windows_window::Window::new("Glass strength")
            .size(160, 96)
            .style(WS_POPUP)
            .ex_style(WS_EX_NOREDIRECTIONBITMAP)
            .create()
            .unwrap();
        let mut tree = PaneBackdrop::new_with_opacity(HWND(window.hwnd().cast()), 1.0).unwrap();
        for role in [
            FloatingGlass::Window,
            FloatingGlass::Menu,
            FloatingGlass::Immersive,
        ] {
            tree.floating_glass = Some(role);
            for dark in [false, true] {
                for strength in [0, 50, 100] {
                    tree.glass_brush(strength, dark).unwrap();
                    let slot = tree.glass.borrow();
                    let glass = slot.as_ref().unwrap();
                    let (expected, alpha) = match role {
                        FloatingGlass::Window => (window_glass_veil(dark), coverage(50)),
                        FloatingGlass::Menu => (menu_veil(dark), coverage(50)),
                        FloatingGlass::Immersive => {
                            (fallback_tint(dark, strength), coverage(strength))
                        }
                    };
                    let effect: CompositionEffectBrush = glass.plate.brush().cast().unwrap();
                    let body: CompositionEffectBrush = effect
                        .GetSourceParameter(&HSTRING::from("Body"))
                        .unwrap()
                        .cast()
                        .unwrap();
                    let veil: CompositionColorBrush = body
                        .GetSourceParameter(&HSTRING::from("Veil"))
                        .unwrap()
                        .cast()
                        .unwrap();
                    let rim: CompositionColorBrush = effect
                        .GetSourceParameter(&HSTRING::from("Strength"))
                        .unwrap()
                        .cast()
                        .unwrap();
                    assert_eq!(veil.Color().unwrap(), expected);
                    assert_eq!(rim.Color().unwrap().A, alpha);
                }
            }
        }
    }
}
