use super::*;
use windows::{
    UI::Composition::{CompositionBorderMode, CompositionBrush, CompositionMaskBrush},
    core::Interface,
};

use luciddesk_core::Backdrop;

#[test]
fn liquid_glass_installs_a_live_lens_and_respects_policy() {
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Liquid Glass test")
        .size(320, 180)
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    for masked in [false, true] {
        let mut pane =
            PaneBackdrop::new_target(HWND(window.hwnd().cast()), 1., false, masked).unwrap();
        pane.round_corners(320, 180, 18.).unwrap();
        let brush = pane.glass_brush(50, true).unwrap();
        pane.material(Backdrop::LiquidGlass, true).unwrap();
        assert!(pane.has_glass());
        assert!(!pane.has_host_backdrop());
        assert_eq!(pane.tree.transition().target_brush().unwrap(), brush);
        pane.round_corners(460, 280, 24.).unwrap();
        pane.material(Backdrop::LiquidGlass.with_strength(32), false)
            .unwrap();
        assert_eq!(pane.tree.transition().target_brush().unwrap(), brush);
        pane.set_effects_enabled_for_test(false);
        pane.material(Backdrop::LiquidGlass, true).unwrap();
        assert!(!pane.has_host_backdrop());
        assert!(pane.glass.borrow().is_none());
        pane.set_effects_enabled_for_test(true);
    }

    // Floating windows (Settings, flyouts) use a live frosted HostBackdrop glass body.
    let mut pane = PaneBackdrop::new_with_opacity(HWND(window.hwnd().cast()), 1.).unwrap();
    pane.floating_glass = Some(FloatingGlass::Window);
    pane.material(Backdrop::LiquidGlass, true).unwrap();
    assert!(pane.has_glass());
    assert!(pane.has_host_backdrop());
    pane.material(Backdrop::LiquidGlass.with_strength(70), false)
        .unwrap();
    assert!(pane.has_host_backdrop());
    pane.material(
        Backdrop::Solid {
            color: 0x20_20_20,
            opacity: 1.0,
        },
        true,
    )
    .unwrap();
    assert!(!pane.has_host_backdrop());
}

#[test]
fn effects_policy_is_queried_once_until_invalidated() {
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("System effects policy")
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let host = PaneBackdrop::new_with_opacity(HWND(window.hwnd().cast()), 1.0).unwrap();
    host.effects_override.set(None);
    let enabled = host.effects_enabled();
    for _ in 0..8 {
        assert_eq!(host.effects_enabled(), enabled);
    }
    assert_eq!(host.effects_queries.get(), 1);
    host.effects_changed();
    let _ = host.effects_enabled();
    let _ = host.effects_enabled();
    assert_eq!(host.effects_queries.get(), 2);
}

#[test]
fn effects_policy_and_transient_backdrop_fallback_keep_content_visible() {
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Backdrop isolation")
        .size(96, 64)
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let device = super::super::native_graphics::gpu_device().unwrap();
    let swap = device.create_swap_chain(96, 64).unwrap();
    let mut host =
        PaneBackdrop::new_with_content(HWND(window.hwnd().cast()), 1.0, &swap, true).unwrap();
    let check_opaque = |host: &mut PaneBackdrop| {
        for dark in [true, false] {
            for material in [Backdrop::Acrylic, Backdrop::Mica, Backdrop::MicaAlt] {
                for strength in [0, 50, 100] {
                    host.material(material.with_strength(strength), dark)
                        .unwrap();
                    let color = match (material, dark) {
                        (Backdrop::Acrylic, true) => 0x2c_2c_2c,
                        (Backdrop::Acrylic, false) => 0xf9_f9_f9,
                        (Backdrop::MicaAlt, false) => 0xe8_e8_e8,
                        (_, true) => 0x20_20_20,
                        (_, false) => 0xf3_f3_f3,
                    };
                    host.assert_solid_color(color, 1.0);
                    assert!(!host.has_host_backdrop());
                    assert!(host.effect_uses_wallpaper().is_none());
                    host.assert_content_visible(true);
                }
            }
        }
    };
    host.effects_override.set(Some(false));
    check_opaque(&mut host);
    host.effects_override.set(Some(true));
    host.material(Backdrop::Acrylic, false).unwrap();
    host.assert_material_effect();
    host.assert_content_visible(true);

    // Transient windows can opt out even after a live brush has been cached.
    host.disable_live_backdrop();
    check_opaque(&mut host);
}

#[test]
fn missing_wallpaper_uses_acrylic_then_opaque_color_without_hiding_content() {
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Material fallback regression")
        .size(96, 64)
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let device = super::super::native_graphics::gpu_device().unwrap();
    let swap = device.create_swap_chain(96, 64).unwrap();
    let host =
        PaneBackdrop::new_with_content(HWND(window.hwnd().cast()), 1.0, &swap, true).unwrap();
    host.unavailable_backdrops.set((true, false));
    for dark in [false, true] {
        for requested in [Backdrop::Mica, Backdrop::MicaAlt] {
            for strength in [0, 25, 50, 75, 100] {
                let requested = requested.with_strength(strength);
                host.material(requested, dark).unwrap();
                assert_eq!(host.effect_uses_wallpaper(), Some(false));
                host.assert_material_effect();
                host.assert_material_colors(
                    Backdrop::Acrylic.with_strength(requested.strength().unwrap_or(50)),
                    dark,
                );
                assert_eq!(
                    host.ink_material(requested, dark),
                    Backdrop::Acrylic.with_strength(requested.strength().unwrap_or(50))
                );
                host.assert_content_visible(true);
            }
        }
        // Fault injection must also bypass a previously cached host brush.
        host.unavailable_backdrops.set((true, true));
        host.material(Backdrop::Mica, dark).unwrap();
        host.assert_solid_color(if dark { 0x0020_2020 } else { 0x00f3_f3f3 }, 1.0);
        let effective = host.ink_material(Backdrop::Mica, dark);
        assert_eq!(
            effective,
            Backdrop::Solid {
                color: if dark { 0x0020_2020 } else { 0x00f3_f3f3 },
                opacity: 1.,
            }
        );
        assert!(!crate::pane::theme::MaterialTone::new(effective, dark).needs_wallpaper(dark));
        assert!(host.effect_uses_wallpaper().is_none());
        assert!(!host.has_host_backdrop());
        host.assert_content_visible(true);
        host.unavailable_backdrops.set((true, false));
    }
    host.material(Backdrop::Mica, true).unwrap();
    let cached = host.tree.transition().target_brush().unwrap();
    host.visible(false).unwrap();
    assert!(!host.has_host_backdrop());
    host.material(Backdrop::Mica, true).unwrap();
    assert_eq!(host.tree.transition().target_brush().unwrap(), cached);
    assert!(host.has_host_backdrop());
    host.material(
        Backdrop::Solid {
            color: 0x0012_3456,
            opacity: 0.5,
        },
        true,
    )
    .unwrap();
    assert!(!host.has_host_backdrop());
    host.assert_solid_color(0x0012_3456, 0.5);
    host.unavailable_backdrops.set((false, false));
    host.material(Backdrop::Acrylic, true).unwrap();
    host.assert_material_effect();
    host.assert_material_colors(Backdrop::Acrylic, true);
    host.assert_content_visible(true);
}

#[test]
#[ignore = "Reads the composed screen on an interactive Windows 11 desktop with a contrasting wallpaper"]
fn mica_wallpaper_pixels_survive_acrylic_host_release() {
    use crate::pane::native_graphics::{DWMWA_USE_HOSTBACKDROPBRUSH, set_attribute};
    use crate::pane::test_support::{composed_rgb, show_sample_window};
    use windows_sys::Win32::UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            SetThreadDpiAwarenessContext,
        },
        WindowsAndMessaging::{
            WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP,
        },
    };
    struct RestoreDpi(DPI_AWARENESS_CONTEXT);
    impl Drop for RestoreDpi {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    SetThreadDpiAwarenessContext(self.0);
                }
            }
        }
    }

    let _sta = crate::pane::test_support::apartment();
    let _dpi = RestoreDpi(unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
    });
    let monitor = luciddesk_window::enumerate_monitors()
        .into_iter()
        .find(|monitor| monitor.primary)
        .expect("a primary monitor is required");
    let area = monitor.work_area;
    let left = area.x + area.width / 4;
    let right = area.x + area.width * 3 / 4;
    let y = area.y + area.height / 2;
    let side = 140;
    let sample = |hwnd, x, y| {
        show_sample_window(HWND(hwnd), [x, y], side);
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
        while std::time::Instant::now() < deadline {
            windows_window::pump();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        composed_rgb(HWND(hwnd), [x, y])
    };
    let difference = |a: [u8; 3], b: [u8; 3]| {
        a.into_iter()
            .zip(b)
            .map(|(a, b)| a.abs_diff(b))
            .max()
            .unwrap()
    };
    for material in [Backdrop::MicaAlt, Backdrop::Mica.with_strength(15)] {
        let window = windows_window::Window::new("Mica screen-pixel regression")
            .size(side, side)
            .style(WS_POPUP)
            .ex_style(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
            .create()
            .unwrap();
        let hwnd = window.hwnd().cast();
        let host = PaneBackdrop::new_with_opacity(HWND(hwnd), 1.0).unwrap();
        host.animations_override.set(Some(true));
        host.material(material, true).unwrap();
        assert!(!host.has_host_backdrop());
        let cold_left = sample(hwnd, left, y);
        let cold_right = sample(hwnd, right, y);
        unsafe { set_attribute(HWND(hwnd), DWMWA_USE_HOSTBACKDROPBRUSH, &1i32) }.unwrap();
        let enabled_reference = sample(hwnd, right, y);
        unsafe { set_attribute(HWND(hwnd), DWMWA_USE_HOSTBACKDROPBRUSH, &0i32) }.unwrap();

        host.material(Backdrop::Acrylic, true).unwrap();
        let _ = sample(hwnd, right, y);
        assert!(host.has_host_backdrop());
        host.material(material, true).unwrap();
        assert!(
            host.has_host_backdrop(),
            "outgoing Acrylic must remain live during the fade"
        );
        let settled_right = sample(hwnd, right, y);
        let settled_left = sample(hwnd, left, y);
        assert!(!host.has_host_backdrop());
        eprintln!(
            "{material:?}: cold RGB {cold_left:?} / {cold_right:?}, host flag on {enabled_reference:?}, after Acrylic {settled_left:?} / {settled_right:?}"
        );
        assert_ne!(
            enabled_reference, [0; 3],
            "the reference must show a nonblack backdrop"
        );
        assert!(difference(cold_right, enabled_reference) <= 6);
        if material.base() == Backdrop::Mica {
            assert_ne!(
                cold_left, cold_right,
                "the wallpaper must differ at the two sample points"
            );
        }
        assert!(difference(cold_left, settled_left) <= 6);
        assert!(difference(cold_right, settled_right) <= 6);
    }
}

#[test]
fn wallpaper_source_is_shared_across_windows_with_independent_effects() {
    use windows::{UI::Composition::CompositionEffectBrush, core::HSTRING};

    if luciddesk_window::composition::windows_before_11() {
        return;
    }
    let _sta = crate::pane::test_support::apartment();
    let window = |title| {
        windows_window::Window::new(title)
            .size(96, 64)
            .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
            .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
            .create()
            .unwrap()
    };
    let first_window = window("Mica");
    let second_window = window("Mica Alt");
    let first = PaneBackdrop::new_with_opacity(HWND(first_window.hwnd().cast()), 1.0).unwrap();
    let second = PaneBackdrop::new_with_opacity(HWND(second_window.hwnd().cast()), 1.0).unwrap();

    first.material(Backdrop::Mica, false).unwrap();
    second.material(Backdrop::MicaAlt, true).unwrap();
    assert!(!first.has_host_backdrop());
    assert!(!second.has_host_backdrop());
    let first_effect: CompositionEffectBrush =
        first.tree.backdrop().Brush().unwrap().cast().unwrap();
    let second_effect: CompositionEffectBrush =
        second.tree.backdrop().Brush().unwrap().cast().unwrap();
    let backdrop = HSTRING::from("Backdrop");
    assert_eq!(
        first_effect.GetSourceParameter(&backdrop).unwrap(),
        second_effect.GetSourceParameter(&backdrop).unwrap(),
    );
    let preview = Backdrop::Mica.with_strength(15);
    first.material(preview, false).unwrap();
    first.assert_material_colors(preview, false);
    second.assert_material_colors(Backdrop::MicaAlt, true);

    first.set_effects_enabled_for_test(false);
    first.material(Backdrop::Mica, false).unwrap();
    first.assert_solid_color(0xf3_f3_f3, 1.0);
    second.assert_material_colors(Backdrop::MicaAlt, true);
}

impl PaneBackdrop {
    fn material(&self, material: Backdrop, dark: bool) -> Result<()> {
        self.set_material(material, dark, MaterialChange::Apply)
    }

    #[cfg(test)]
    fn effective_backdrop_brush(&self) -> CompositionBrush {
        let brush = self.tree.backdrop().Brush().unwrap();
        if let Ok(mask) = brush.cast::<CompositionMaskBrush>() {
            mask.Source().unwrap()
        } else {
            brush
        }
    }

    #[cfg(test)]
    pub fn assert_solid_color(&self, color: u32, opacity: f32) {
        let brush: windows::UI::Composition::CompositionColorBrush =
            self.effective_backdrop_brush().cast().unwrap();
        let actual = brush.Color().unwrap();
        assert_eq!(
            (actual.R, actual.G, actual.B),
            ((color >> 16) as u8, (color >> 8) as u8, color as u8)
        );
        assert_eq!(actual.A, (opacity * 255.0).round() as u8);
        if let Some(content) = self.tree.content() {
            assert_eq!(content.Opacity().unwrap(), 1.0);
        }
    }

    #[cfg(test)]
    pub fn assert_material_colors(&self, material: luciddesk_core::Backdrop, dark: bool) {
        let (luminosity, tint) = luciddesk_window::materials::material_colors(material, dark);
        let effect: windows::UI::Composition::CompositionEffectBrush =
            self.effective_backdrop_brush().cast().unwrap();
        for (name, expected) in [("Luminosity", luminosity), ("Tint", tint)] {
            let brush: windows::UI::Composition::CompositionColorBrush = effect
                .GetSourceParameter(&windows::core::HSTRING::from(name))
                .unwrap()
                .cast()
                .unwrap();
            assert_eq!(brush.Color().unwrap(), expected);
        }
    }

    #[cfg(test)]
    pub fn assert_material_effect(&self) {
        let effect: windows::UI::Composition::CompositionEffectBrush = self
            .effective_backdrop_brush()
            .cast()
            .expect("Material must use the GPU blend graph, not fallback");
        for name in ["Backdrop", "Luminosity", "Tint"] {
            effect
                .GetSourceParameter(&windows::core::HSTRING::from(name))
                .unwrap();
        }
    }

    #[cfg(test)]
    pub fn assert_content_visible(&self, above_children: bool) {
        assert_eq!(self.tree.above_children().unwrap(), above_children);
        assert!(self.tree.root().IsVisible().unwrap());
        assert!(self.tree.content().unwrap().IsVisible().unwrap());
    }

    #[cfg(test)]
    pub fn opacity_value(&self) -> Result<f32> {
        self.tree.root().Opacity()
    }

    #[cfg(test)]
    pub fn assert_rounded_clip(&self, width: u32, height: u32, radius: f32) {
        assert_eq!(
            self.tree.root().BorderMode().unwrap(),
            CompositionBorderMode::Soft
        );
        if let Some(rounded) = self.tree.rounded_mask() {
            assert_eq!(rounded.bounds(), Some((width, height, radius)));
            let expected_masked = radius > 0.0;
            assert_eq!(rounded.active(), expected_masked);
            if expected_masked {
                if self.tree.backdrop().IsVisible().unwrap() {
                    let brush = self.tree.backdrop().Brush().unwrap();
                    if self.tree.transition().mask_in_effect()
                        && let Ok(effect) =
                            brush.cast::<windows::UI::Composition::CompositionEffectBrush>()
                    {
                        let mask = effect
                            .GetSourceParameter(&windows::core::HSTRING::from("Mask"))
                            .unwrap();
                        assert_eq!(mask, rounded.mask_brush().unwrap());
                    } else {
                        let mask: CompositionMaskBrush = brush.cast().unwrap();
                        assert!(mask.Mask().is_ok());
                    }
                }
                if let Some(content) = self.tree.content() {
                    let content_mask: CompositionMaskBrush =
                        content.Brush().unwrap().cast().unwrap();
                    assert!(content_mask.Mask().is_ok());
                }
            }
        } else {
            assert_eq!(self.tree.bounds(), Some((width, height, radius)));
            assert!(self.tree.root().Clip().is_ok());
        }
    }
}

#[test]
fn solid_preview_reuses_the_target_brush_and_settles_crossfade() {
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Solid preview reuse")
        .size(96, 64)
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let host = PaneBackdrop::new_with_opacity(HWND(window.hwnd().cast()), 1.0).unwrap();
    host.animations_override.set(Some(true));
    host.material(Backdrop::Acrylic, true).unwrap();
    host.material(
        Backdrop::Solid {
            color: 0x12_34_56,
            opacity: 1.0,
        },
        true,
    )
    .unwrap();
    assert!(host.tree.transition().is_running());
    let target = host.tree.transition().target_brush().unwrap();

    for (color, opacity) in [(0xca_b1_23, 1.0), (0xca_b1_23, 0.35)] {
        host.set_material(
            Backdrop::Solid { color, opacity },
            true,
            MaterialChange::Preview,
        )
        .unwrap();
        assert_eq!(host.tree.backdrop().Brush().unwrap(), target);
        host.assert_solid_color(color, opacity);
        assert!(!host.tree.transition().is_running());
        assert!(!host.has_host_backdrop());
    }
}

#[test]
fn glass_fades_hold_the_rim_until_completion_or_cancellation() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{WS_EX_NOREDIRECTIONBITMAP, WS_POPUP};
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Glass resources")
        .size(160, 100)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let mut pane = PaneBackdrop::new_with_opacity(HWND(window.hwnd().cast()), 1.0).unwrap();
    let solid = Backdrop::Solid {
        color: 0x12_34_56,
        opacity: 1.0,
    };
    pane.animations_override.set(Some(true));
    pane.material(solid, true).unwrap();
    let old = pane.tree.backdrop().Brush().unwrap();
    pane.set_material(Backdrop::LiquidGlass, true, MaterialChange::Refract)
        .unwrap();
    assert_eq!(pane.tree.backdrop().Brush().unwrap(), old);
    // Cancel before the first frame. A late refresh cannot restore glass.
    pane.set_material(solid, true, MaterialChange::Preview)
        .unwrap();
    assert!(!pane.has_glass());
    assert!(!pane.update_refraction(true, false, 160, 100, 0.).unwrap());
    assert_eq!(pane.tree.backdrop().Brush().unwrap(), old);

    pane.animations_override.set(Some(false));
    pane.set_material(Backdrop::LiquidGlass, true, MaterialChange::Refract)
        .unwrap();
    assert_ne!(pane.tree.backdrop().Brush().unwrap(), old);
    assert!(!pane.tree.transition().is_running());
    pane.material(solid, true).unwrap();
    assert!(!pane.has_glass());
    assert!(!pane.tree.transition().is_running());
    pane.animations_override.set(Some(true));

    for floating in [false, true] {
        if floating {
            pane.floating_glass = Some(FloatingGlass::Window);
            pane.material(Backdrop::LiquidGlass, true).unwrap();
        } else {
            pane.set_material(Backdrop::LiquidGlass, true, MaterialChange::Refract)
                .unwrap();
            // A disabled or unavailable wallpaper must still fade to the tint.
            assert!(!pane.update_refraction(false, false, 160, 100, 0.).unwrap());
        }
        assert!(pane.tree.transition().is_running());
        let rim = std::sync::Arc::downgrade(pane.glass.borrow().as_ref().unwrap().plate.rim());
        pane.material(solid, true).unwrap();
        assert!(!pane.has_glass());
        assert!(
            rim.upgrade().is_some(),
            "the outgoing glass still samples its rim"
        );
        if floating {
            pane.tree.transition().settle().unwrap();
        } else {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while rim.upgrade().is_some() && std::time::Instant::now() < deadline {
                windows_window::pump();
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        assert!(rim.upgrade().is_none());
        assert!(!pane.has_host_backdrop());
        pane.assert_solid_color(0x12_34_56, 1.);
    }
}

#[test]
fn material_background_transitions_preserve_content() {
    use crate::pane::test_support::expected_material;
    use windows::UI::Composition::CompositionEffectBrush;
    use windows::core::HSTRING;
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Material transition regression")
        .size(160, 100)
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let device = super::super::native_graphics::gpu_device().unwrap();
    let swap = device.create_swap_chain(160, 100).unwrap();
    let host =
        PaneBackdrop::new_with_content(HWND(window.hwnd().cast()), 1.0, &swap, true).unwrap();
    host.animations_override.set(Some(true));
    host.material(Backdrop::Acrylic, true).unwrap();
    assert!(
        !host.tree.transition().is_running(),
        "first frame must not fade from an empty background"
    );
    let original = host.tree.backdrop().Brush().unwrap();
    host.material(Backdrop::Acrylic.with_strength(75), false)
        .unwrap();
    assert_eq!(
        original,
        host.tree.backdrop().Brush().unwrap(),
        "strength and theme reuse the graph"
    );
    let preview = Backdrop::Acrylic.with_strength(25);
    host.set_material(preview, false, MaterialChange::Preview)
        .unwrap();
    host.assert_material_colors(preview, false);
    assert!(!host.tree.transition().is_running());
    let mut previous = preview.base();
    for material in [
        Backdrop::Mica,
        Backdrop::Acrylic,
        Backdrop::MicaAlt,
        Backdrop::Solid {
            color: 0x12_34_56,
            opacity: 0.4,
        },
        Backdrop::Acrylic,
        Backdrop::Mica,
    ] {
        let before = host.tree.transition().target_brush().unwrap();
        let displayed = host.tree.backdrop().Brush().unwrap();
        host.material(material, true).unwrap();
        let effective = expected_material(material);
        assert_eq!(host.ink_material(material, true), effective);
        let target = host.tree.transition().target_brush().unwrap();
        if effective.base() == previous {
            // On Windows 10 Mica reuses Acrylic, even during an existing fade.
            assert_eq!(target, before);
            assert_eq!(host.tree.backdrop().Brush().unwrap(), displayed);
        } else {
            assert!(host.tree.transition().is_running());
            let fade: CompositionEffectBrush =
                host.tree.backdrop().Brush().unwrap().cast().unwrap();
            assert_eq!(
                fade.GetSourceParameter(&HSTRING::from("From")).unwrap(),
                before
            );
            assert_eq!(
                fade.GetSourceParameter(&HSTRING::from("To")).unwrap(),
                target
            );
        }
        previous = effective.base();
        assert_eq!(host.tree.content().unwrap().Opacity().unwrap(), 1.0);
        assert_eq!(host.tree.root().Opacity().unwrap(), 1.0);
    }
    // Completing an animation releases the outgoing source rather than retaining
    // an ever-growing chain of sampled backdrops.
    let target = host.tree.transition().target_brush().unwrap();
    assert!(
        host.has_host_backdrop(),
        "the outgoing Acrylic still samples the host"
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while host.tree.backdrop().Brush().unwrap() != target && std::time::Instant::now() < deadline {
        windows_window::pump();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(host.tree.backdrop().Brush().unwrap(), target);
    let mica = expected_material(Backdrop::Mica);
    assert_eq!(host.has_host_backdrop(), mica == Backdrop::Acrylic);
    host.animations_override.set(Some(false));
    host.material(Backdrop::Mica, false).unwrap();
    assert!(!host.tree.transition().is_running());
    host.assert_material_colors(mica, false);
    host.animations_override.set(Some(true));
    host.material(Backdrop::Acrylic, true).unwrap();
    host.set_effects_enabled_for_test(false);
    host.material(Backdrop::Acrylic, true).unwrap();
    assert!(!host.tree.transition().is_running());
    host.assert_solid_color(0x2c_2c_2c, 1.0);
    host.visible(false).unwrap();
    assert!(host.tree.transition().target_material().is_none());
}

#[test]
fn effect_graph_mask_rounds_acrylic_and_solid_without_wrapping_effect_in_mask_brush() {
    use windows::UI::Composition::CompositionEffectBrush;
    use windows::core::HSTRING;
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Win10 effect graph mask")
        .size(180, 120)
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let device = super::super::native_graphics::gpu_device().unwrap();
    let swap = device.create_swap_chain(180, 120).unwrap();
    let mut host = PaneBackdrop::new_target(HWND(window.hwnd().cast()), 1., true, true).unwrap();
    host.tree.attach_content(&swap).unwrap();

    // Acrylic uses Composite(DestinationIn) inside the EffectBrush instead of CompositionMaskBrush.
    host.material(Backdrop::Acrylic, true).unwrap();
    host.round_corners(180, 120, 12.0).unwrap();
    host.assert_rounded_clip(180, 120, 12.0);
    assert!(
        host.tree
            .backdrop()
            .Brush()
            .unwrap()
            .cast::<CompositionMaskBrush>()
            .is_err()
    );
    host.assert_material_colors(Backdrop::Acrylic, true);

    // Solid color still uses CompositionMaskBrush and updates cleanly.
    host.animations_override.set(Some(true));
    let solid = Backdrop::Solid {
        color: 0x24_68_ac,
        opacity: 0.9,
    };
    host.material(solid, true).unwrap();
    let fade: CompositionEffectBrush = host.tree.backdrop().Brush().unwrap().cast().unwrap();
    assert_eq!(
        fade.GetSourceParameter(&HSTRING::from("Mask")).unwrap(),
        host.tree.rounded_mask().unwrap().mask_brush().unwrap()
    );
    host.animations_override.set(Some(false));
    host.material(
        Backdrop::Solid {
            color: 0x33_44_55,
            opacity: 1.0,
        },
        true,
    )
    .unwrap();
    host.assert_rounded_clip(180, 120, 12.0);
    assert!(
        host.tree
            .backdrop()
            .Brush()
            .unwrap()
            .cast::<CompositionMaskBrush>()
            .is_ok()
    );

    // Switching back to Acrylic restores EffectBrush masking and updates radius in place.
    host.material(Backdrop::Acrylic, false).unwrap();
    host.assert_rounded_clip(180, 120, 12.0);
    host.round_corners(200, 140, 8.0).unwrap();
    host.assert_rounded_clip(200, 140, 8.0);
    host.round_corners(200, 140, 0.0).unwrap();
    host.assert_rounded_clip(200, 140, 0.0);
    let effect: CompositionEffectBrush = host.tree.backdrop().Brush().unwrap().cast().unwrap();
    assert_eq!(
        effect.GetSourceParameter(&HSTRING::from("Mask")).unwrap(),
        host.tree.resources().opaque_mask().unwrap()
    );

    // The geometric mode also removes an existing mask inside the effect graph.
    host.round_corners(200, 140, 10.0).unwrap();
    host.tree.use_geometric_clip().unwrap();
    host.round_corners(200, 140, 10.0).unwrap();
    assert!(host.tree.rounded_mask().is_none());
    host.assert_rounded_clip(200, 140, 10.0);
}
