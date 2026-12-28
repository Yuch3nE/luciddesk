use super::*;
use luciddesk_core::Backdrop;

#[test]
fn liquid_glass_installs_a_live_lens_and_respects_policy() {
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Liquid Glass test")
        .size(320, 180)
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create().unwrap();
    let mut pane = Acrylic::new_with_opacity(HWND(window.hwnd().cast()), 1.0).unwrap();
    for masked in [false, true] {
        pane.set_mask_in_effect_for_test(masked).unwrap();
        pane.round_corners(320, 180, 18.).unwrap();
        let brush = pane.glass_brush(50, true).unwrap();
        pane.material(Backdrop::LiquidGlass, true).unwrap();
        assert!(pane.has_glass());
        assert!(!pane.has_host_backdrop());
        assert_eq!(pane.target_brush.borrow().as_ref().unwrap().brush, brush);
        pane.round_corners(460, 280, 24.).unwrap();
        pane.material(Backdrop::LiquidGlass.with_strength(32), false).unwrap();
        assert_eq!(pane.target_brush.borrow().as_ref().unwrap().brush, brush);
        pane.set_effects_enabled_for_test(false);
        pane.material(Backdrop::LiquidGlass, true).unwrap();
        assert!(!pane.has_host_backdrop());
        assert!(pane.glass.borrow().is_none());
        pane.set_effects_enabled_for_test(true);
    }

    // Floating windows (Settings, flyouts) use a live frosted HostBackdrop glass body.
    pane.floating_glass = Some(FloatingGlass::Window);
    pane.material(Backdrop::LiquidGlass, true).unwrap();
    assert!(pane.has_glass());
    assert!(pane.has_host_backdrop());
    pane.material(Backdrop::LiquidGlass.with_strength(70), false).unwrap();
    assert!(pane.has_host_backdrop());
    pane.material(Backdrop::Solid { color: 0x202020, opacity: 1.0 }, true).unwrap();
    assert!(!pane.has_host_backdrop());
}

#[test]
fn content_stays_at_native_size_and_origin_while_the_window_resizes() {
    use windows::UI::Composition::{CompositionStretch, CompositionSurfaceBrush};
    use windows_sys::Win32::UI::WindowsAndMessaging::{WS_EX_NOREDIRECTIONBITMAP, WS_POPUP};

    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Content resize regression")
        .size(120, 80)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    // The compositor can still be displaying a smaller buffer after the HWND resizes.
    let device = super::super::native_graphics::gpu_device().unwrap();
    let swap = device.create_swap_chain(96, 64).unwrap();
    let acrylic = Acrylic::new_with_content(HWND(window.hwnd().cast()), 1.0, &swap, true).unwrap();
    let brush: CompositionSurfaceBrush = acrylic.content_brush.as_ref().unwrap().cast().unwrap();
    assert_eq!(brush.Stretch().unwrap(), CompositionStretch::None);
    assert_eq!(brush.HorizontalAlignmentRatio().unwrap(), 0.0);
    assert_eq!(brush.VerticalAlignmentRatio().unwrap(), 0.0);
}

#[test]
fn effects_policy_is_queried_once_until_invalidated() {
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("System effects policy")
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create().unwrap();
    let acrylic = Acrylic::new_with_opacity(HWND(window.hwnd().cast()), 1.0).unwrap();
    acrylic.effects_override.set(None);
    let enabled = acrylic.effects_enabled();
    for _ in 0..8 { assert_eq!(acrylic.effects_enabled(), enabled); }
    assert_eq!(acrylic.effects_queries.get(), 1);
    acrylic.effects_changed();
    let _ = acrylic.effects_enabled();
    let _ = acrylic.effects_enabled();
    assert_eq!(acrylic.effects_queries.get(), 2);
}

#[test]
#[ignore = "Manual system effects benchmark; uses the current system policy"]
fn system_effects_hot_path_latency() {
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Effects benchmark")
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create().unwrap();
    let acrylic = Acrylic::new_with_opacity(HWND(window.hwnd().cast()), 1.0).unwrap();
    acrylic.effects_override.set(None);
    let mut times = Vec::with_capacity(240);
    for _ in 0..240 {
        let start = std::time::Instant::now();
        for _ in 0..128 { std::hint::black_box(acrylic.effects_enabled()); }
        times.push(start.elapsed().as_nanos() / 128);
    }
    times.sort_unstable();
    println!("system_effects n=30720 p50_ns={} p95_ns={}", times[120], times[228]);
}

#[test]
fn effects_policy_and_transient_backdrop_fallback_keep_content_visible() {
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Backdrop isolation")
        .size(96, 64)
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create().unwrap();
    let device = super::super::native_graphics::gpu_device().unwrap();
    let swap = device.create_swap_chain(96, 64).unwrap();
    let mut acrylic = Acrylic::new_with_content(HWND(window.hwnd().cast()), 1.0, &swap, true).unwrap();
    let check_opaque = |acrylic: &mut Acrylic| {
        for dark in [true, false] {
            for material in [Backdrop::Acrylic, Backdrop::Mica, Backdrop::MicaAlt] {
                for strength in [0, 50, 100] {
                    acrylic.material(material.with_strength(strength), dark).unwrap();
                    let color = match (material, dark) {
                        (Backdrop::Acrylic, true) => 0x2c2c2c,
                        (Backdrop::Acrylic, false) => 0xf9f9f9,
                        (Backdrop::MicaAlt, false) => 0xe8e8e8,
                        (_, true) => 0x202020,
                        (_, false) => 0xf3f3f3,
                    };
                    acrylic.assert_solid_color(color, 1.0);
                    assert!(!acrylic.has_host_backdrop());
                    assert!(acrylic.material_brush.borrow().is_none());
                    acrylic.assert_content_visible(true);
                }
            }
        }
    };
    acrylic.effects_override.set(Some(false));
    check_opaque(&mut acrylic);
    acrylic.effects_override.set(Some(true));
    acrylic.material(Backdrop::Acrylic, false).unwrap();
    acrylic.assert_material_effect();
    acrylic.assert_content_visible(true);

    // Transient windows can opt out even after a live brush has been cached.
    acrylic.disable_live_backdrop();
    check_opaque(&mut acrylic);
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
    let acrylic =
        Acrylic::new_with_content(HWND(window.hwnd().cast()), 1.0, &swap, true).unwrap();
    acrylic.unavailable_backdrops.set((true, false));
    for dark in [false, true] {
        for requested in [Backdrop::Mica, Backdrop::MicaAlt] {
            for strength in [0, 25, 50, 75, 100] {
                let requested = requested.with_strength(strength);
                acrylic.material(requested, dark).unwrap();
                assert!(!acrylic.material_brush.borrow().as_ref().unwrap().0);
                acrylic.assert_material_effect();
                acrylic.assert_material_colors(
                    Backdrop::Acrylic.with_strength(requested.strength().unwrap_or(50)),
                    dark,
                );
                assert_eq!(
                    acrylic.ink_material(requested, dark),
                    Backdrop::Acrylic.with_strength(requested.strength().unwrap_or(50))
                );
                acrylic.assert_content_visible(true);
            }
        }
        // Fault injection must also bypass a previously cached acrylic brush.
        acrylic.unavailable_backdrops.set((true, true));
        acrylic.material(Backdrop::Mica, dark).unwrap();
        acrylic.assert_solid_color(if dark { 0x0020_2020 } else { 0x00f3_f3f3 }, 1.0);
        let effective = acrylic.ink_material(Backdrop::Mica, dark);
        assert_eq!(effective, Backdrop::Solid {
            color: if dark { 0x0020_2020 } else { 0x00f3_f3f3 }, opacity: 1.,
        });
        assert!(!super::tone::MaterialTone::new(effective, dark).needs_wallpaper(dark));
        assert!(acrylic.material_brush.borrow().is_none());
        assert!(!acrylic.has_host_backdrop());
        acrylic.assert_content_visible(true);
        acrylic.unavailable_backdrops.set((true, false));
    }
    acrylic.material(Backdrop::Mica, true).unwrap();
    let cached = acrylic.material_brush.borrow().as_ref().unwrap().1.clone();
    acrylic.visible(false).unwrap();
    assert!(!acrylic.has_host_backdrop());
    acrylic.material(Backdrop::Mica, true).unwrap();
    assert_eq!(acrylic.material_brush.borrow().as_ref().unwrap().1, cached);
    assert!(acrylic.has_host_backdrop());
    acrylic
        .material(
            Backdrop::Solid {
                color: 0x0012_3456,
                opacity: 0.5,
            },
            true,
        )
        .unwrap();
    assert!(!acrylic.has_host_backdrop());
    acrylic.assert_solid_color(0x0012_3456, 0.5);
    acrylic.unavailable_backdrops.set((false, false));
    acrylic.material(Backdrop::Acrylic, true).unwrap();
    acrylic.assert_material_effect();
    acrylic.assert_material_colors(Backdrop::Acrylic, true);
    acrylic.assert_content_visible(true);
}

#[test]
#[ignore = "Reads the composed screen on an interactive Windows 11 desktop with a contrasting wallpaper"]
fn mica_wallpaper_pixels_survive_acrylic_host_release() {
    use windows_sys::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetDC, GetPixel, ReleaseDC},
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
                SetThreadDpiAwarenessContext,
            },
            WindowsAndMessaging::*,
        },
    };
    struct RestoreDpi(DPI_AWARENESS_CONTEXT);
    impl Drop for RestoreDpi {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { SetThreadDpiAwarenessContext(self.0); }
            }
        }
    }

    let _sta = crate::pane::test_support::apartment();
    let _dpi = RestoreDpi(unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
    });
    let monitor = luciddesk_window::enumerate_monitors().into_iter()
        .find(|monitor| monitor.primary).expect("a primary monitor is required");
    let area = monitor.work_area;
    let left = area.x + area.width / 4;
    let right = area.x + area.width * 3 / 4;
    let y = area.y + area.height / 2;
    let side = 140;
    let sample = |hwnd, x, y| {
        assert_ne!(unsafe { SetWindowPos(hwnd, HWND_TOPMOST, x - side / 2, y - side / 2, side, side, SWP_NOACTIVATE | SWP_SHOWWINDOW) }, 0);
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
        while std::time::Instant::now() < deadline {
            windows_window::pump();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        unsafe {
            windows::Win32::Graphics::Dwm::DwmFlush().unwrap();
            assert_eq!(WindowFromPoint(POINT { x, y }), hwnd, "test window must be visible at the sample point");
            let screen = GetDC(std::ptr::null_mut());
            let pixel = GetPixel(screen, x, y);
            ReleaseDC(std::ptr::null_mut(), screen);
            assert_ne!(pixel, 0xffff_ffff);
            pixel.to_le_bytes()[..3].try_into().unwrap()
        }
    };
    let difference = |a: [u8; 3], b: [u8; 3]| a.into_iter().zip(b).map(|(a, b)| a.abs_diff(b)).max().unwrap();
    for material in [Backdrop::MicaAlt, Backdrop::Mica.with_strength(15)] {
        let window = windows_window::Window::new("Mica screen-pixel regression")
            .size(side, side)
            .style(WS_POPUP)
            .ex_style(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
            .create().unwrap();
        let hwnd = window.hwnd().cast();
        let acrylic = Acrylic::new_with_opacity(HWND(hwnd), 1.0).unwrap();
        acrylic.animations_override.set(Some(true));
        acrylic.material(material, true).unwrap();
        assert!(!acrylic.has_host_backdrop());
        let cold_left = sample(hwnd, left, y);
        let cold_right = sample(hwnd, right, y);
        use crate::pane::native_graphics::{DWMWA_USE_HOSTBACKDROPBRUSH, set_attribute};
        unsafe { set_attribute(HWND(hwnd), DWMWA_USE_HOSTBACKDROPBRUSH, &1i32) }.unwrap();
        let enabled_reference = sample(hwnd, right, y);
        unsafe { set_attribute(HWND(hwnd), DWMWA_USE_HOSTBACKDROPBRUSH, &0i32) }.unwrap();

        acrylic.material(Backdrop::Acrylic, true).unwrap();
        let _ = sample(hwnd, right, y);
        assert!(acrylic.has_host_backdrop());
        acrylic.material(material, true).unwrap();
        assert!(acrylic.has_host_backdrop(), "outgoing Acrylic must remain live during the fade");
        let settled_right = sample(hwnd, right, y);
        let settled_left = sample(hwnd, left, y);
        assert!(!acrylic.has_host_backdrop());
        eprintln!("{material:?}: cold RGB {cold_left:?} / {cold_right:?}, host flag on {enabled_reference:?}, after Acrylic {settled_left:?} / {settled_right:?}");
        assert_ne!(enabled_reference, [0; 3], "the reference must show a nonblack backdrop");
        assert!(difference(cold_right, enabled_reference) <= 6);
        if material.base() == Backdrop::Mica {
            assert_ne!(cold_left, cold_right, "the wallpaper must differ at the two sample points");
        }
        assert!(difference(cold_left, settled_left) <= 6);
        assert!(difference(cold_right, settled_right) <= 6);
    }
}

#[test]
fn wallpaper_source_is_shared_across_windows_with_independent_effects() {
    use windows::{UI::Composition::CompositionEffectBrush, core::HSTRING};

    let version = windows_version::OsVersion::current();
    if version.major == 10 && version.build < 22000 {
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
    let first = Acrylic::new_with_opacity(HWND(first_window.hwnd().cast()), 1.0).unwrap();
    let second = Acrylic::new_with_opacity(HWND(second_window.hwnd().cast()), 1.0).unwrap();

    first.material(Backdrop::Mica, false).unwrap();
    second.material(Backdrop::MicaAlt, true).unwrap();
    assert!(!first.has_host_backdrop());
    assert!(!second.has_host_backdrop());
    let first_effect: CompositionEffectBrush = first.backdrop.Brush().unwrap().cast().unwrap();
    let second_effect: CompositionEffectBrush = second.backdrop.Brush().unwrap().cast().unwrap();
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
    first.assert_solid_color(0xf3f3f3, 1.0);
    second.assert_material_colors(Backdrop::MicaAlt, true);
}

impl Acrylic {
    fn material(&self, material: Backdrop, dark: bool) -> Result<()> {
        self.set_material(material, dark, MaterialChange::Apply)
    }

    #[cfg(test)]
    fn effective_backdrop_brush(&self) -> CompositionBrush {
        let brush = self.backdrop.Brush().unwrap();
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
        if let Some(content) = &self.content {
            assert_eq!(content.Opacity().unwrap(), 1.0);
        }
    }

    #[cfg(test)]
    pub fn assert_material_colors(&self, material: luciddesk_core::Backdrop, dark: bool) {
        let (luminosity, tint) = if material.base() == luciddesk_core::Backdrop::Acrylic {
            effects::acrylic_palette(dark)
        } else {
            effects::mica_palette(dark, material.base() == luciddesk_core::Backdrop::MicaAlt)
        };
        let (luminosity, tint) =
            effects::adjust_strength(luminosity, tint, material.strength().unwrap_or(50));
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
        assert_eq!(self.target.IsTopmost().unwrap(), above_children);
        assert!(self.root.IsVisible().unwrap());
        assert!(self.content.as_ref().unwrap().IsVisible().unwrap());
    }

    #[cfg(test)]
    pub fn opacity_value(&self) -> Result<f32> {
        self.root.Opacity()
    }

    #[cfg(test)]
    pub fn assert_rounded_clip(&self, width: u32, height: u32, radius: f32) {
        assert_eq!(self.root.BorderMode().unwrap(), CompositionBorderMode::Soft);
        if self.use_rounded_mask {
            assert_eq!(self.rounded_mask.bounds(), Some((width, height, radius)));
            let expected_masked = radius > 0.0;
            assert_eq!(self.rounded_mask.active(), expected_masked);
            if expected_masked {
                if self.backdrop.IsVisible().unwrap() {
                    let brush = self.backdrop.Brush().unwrap();
                    if self.mask_in_effect
                        && let Ok(effect) = brush.cast::<windows::UI::Composition::CompositionEffectBrush>()
                    {
                        let mask = effect
                            .GetSourceParameter(&windows::core::HSTRING::from("Mask"))
                            .unwrap();
                        assert_eq!(mask, self.rounded_mask.mask_brush().unwrap());
                    } else {
                        let mask: CompositionMaskBrush = brush.cast().unwrap();
                        assert!(mask.Mask().is_ok());
                    }
                }
                if let Some(content) = &self.content {
                    let content_mask: CompositionMaskBrush = content.Brush().unwrap().cast().unwrap();
                    assert!(content_mask.Mask().is_ok());
                }
            }
        } else {
            assert_eq!(self.geometric_clip.bounds(), Some((width, height, radius)));
            assert!(self.root.Clip().is_ok());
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
        .create().unwrap();
    let acrylic = Acrylic::new_with_opacity(HWND(window.hwnd().cast()), 1.0).unwrap();
    acrylic.animations_override.set(Some(true));
    acrylic.material(Backdrop::Acrylic, true).unwrap();
    acrylic.material(Backdrop::Solid { color: 0x123456, opacity: 1.0 }, true).unwrap();
    assert!(acrylic.transition.borrow().is_some());
    let target = acrylic.target_brush.borrow().as_ref().unwrap().brush.clone();

    for (color, opacity) in [(0xcab123, 1.0), (0xcab123, 0.35)] {
        acrylic.set_material(Backdrop::Solid { color, opacity }, true, MaterialChange::Preview).unwrap();
        assert_eq!(acrylic.backdrop.Brush().unwrap(), target);
        acrylic.assert_solid_color(color, opacity);
        assert!(acrylic.transition.borrow().is_none());
        assert!(!acrylic.has_host_backdrop());
    }
}

#[test]
fn failed_background_install_keeps_the_previous_fade_live() {
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Material transition failure")
        .size(96, 64)
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create().unwrap();
    let acrylic = Acrylic::new_with_opacity(HWND(window.hwnd().cast()), 1.0).unwrap();
    acrylic.animations_override.set(Some(true));
    acrylic.material(Backdrop::Acrylic, true).unwrap();
    let solid = Backdrop::Solid { color: 0x123456, opacity: 1.0 };
    acrylic.material(solid, true).unwrap();
    let fade = acrylic.backdrop.Brush().unwrap();
    assert!(acrylic.has_host_backdrop());

    acrylic.fail_brush_installs.set(2);
    assert!(acrylic.material(Backdrop::Acrylic, true).is_err());
    assert_eq!(acrylic.backdrop.Brush().unwrap(), fade);

    acrylic.fail_brush_installs.set(1);
    assert!(acrylic.set_material(solid, true, MaterialChange::Preview).is_err());
    assert_eq!(acrylic.backdrop.Brush().unwrap(), fade);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while acrylic.has_host_backdrop() && std::time::Instant::now() < deadline {
        windows_window::pump();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!acrylic.has_host_backdrop());
    acrylic.assert_solid_color(0x123456, 1.0);
}

#[test]
fn glass_fades_hold_the_rim_until_completion_or_cancellation() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{WS_EX_NOREDIRECTIONBITMAP, WS_POPUP};
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Glass resources")
        .size(160, 100)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create().unwrap();
    let mut pane = Acrylic::new_with_opacity(HWND(window.hwnd().cast()), 1.0).unwrap();
    let solid = Backdrop::Solid { color: 0x123456, opacity: 1.0 };
    pane.animations_override.set(Some(true));
    pane.material(solid, true).unwrap();
    let old = pane.backdrop.Brush().unwrap();
    pane.set_material(Backdrop::LiquidGlass, true, MaterialChange::Refract).unwrap();
    assert_eq!(pane.backdrop.Brush().unwrap(), old);
    // Cancel before the first frame. A late refresh cannot restore glass.
    pane.set_material(solid, true, MaterialChange::Preview).unwrap();
    assert!(!pane.has_glass());
    assert!(!pane.update_refraction(true, false, 160, 100, 0.).unwrap());
    assert_eq!(pane.backdrop.Brush().unwrap(), old);

    pane.animations_override.set(Some(false));
    pane.set_material(Backdrop::LiquidGlass, true, MaterialChange::Refract).unwrap();
    assert_ne!(pane.backdrop.Brush().unwrap(), old);
    assert!(pane.transition.borrow().is_none());
    pane.material(solid, true).unwrap();
    assert!(!pane.has_glass());
    assert!(pane.transition.borrow().is_none());
    pane.animations_override.set(Some(true));

    for floating in [false, true] {
        if floating {
            pane.floating_glass = Some(FloatingGlass::Window);
            pane.material(Backdrop::LiquidGlass, true).unwrap();
        } else {
            pane.set_material(Backdrop::LiquidGlass, true, MaterialChange::Refract).unwrap();
            // A disabled or unavailable wallpaper must still fade to the tint.
            assert!(!pane.update_refraction(false, false, 160, 100, 0.).unwrap());
        }
        assert!(pane.transition.borrow().is_some());
        let rim = Arc::downgrade(pane.glass.borrow().as_ref().unwrap().rim.as_ref().unwrap());
        pane.material(solid, true).unwrap();
        assert!(!pane.has_glass());
        assert!(rim.upgrade().is_some(), "the outgoing glass still samples its rim");
        if floating {
            pane.clear_transition().unwrap();
        } else {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while rim.upgrade().is_some() && std::time::Instant::now() < deadline {
                windows_window::pump();
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        assert!(rim.upgrade().is_none());
        assert!(!pane.has_host_backdrop());
        pane.assert_solid_color(0x123456, 1.);
    }
}

#[test]
fn material_background_transitions_preserve_content() {
    use windows::UI::Composition::CompositionEffectBrush;
    use windows::core::HSTRING;
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Material transition regression")
        .size(160, 100).style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create().unwrap();
    let device = super::super::native_graphics::gpu_device().unwrap();
    let swap = device.create_swap_chain(160, 100).unwrap();
    let acrylic = Acrylic::new_with_content(HWND(window.hwnd().cast()), 1.0, &swap, true).unwrap();
    acrylic.animations_override.set(Some(true));
    acrylic.material(Backdrop::Acrylic, true).unwrap();
    assert!(acrylic.transition.borrow().is_none(), "first frame must not fade from an empty background");
    let original = acrylic.backdrop.Brush().unwrap();
    acrylic.material(Backdrop::Acrylic.with_strength(75), false).unwrap();
    assert_eq!(original, acrylic.backdrop.Brush().unwrap(), "strength and theme reuse the graph");
    let preview = Backdrop::Acrylic.with_strength(25);
    acrylic.set_material(preview, false, MaterialChange::Preview).unwrap();
    acrylic.assert_material_colors(preview, false);
    assert!(acrylic.transition.borrow().is_none());
    for material in [Backdrop::Mica, Backdrop::Acrylic, Backdrop::MicaAlt,
        Backdrop::Solid { color: 0x123456, opacity: 0.4 }, Backdrop::Acrylic, Backdrop::Mica] {
        let before = acrylic.target_brush.borrow().as_ref().unwrap().brush.clone();
        acrylic.material(material, true).unwrap();
        assert!(acrylic.transition.borrow().is_some());
        let fade: CompositionEffectBrush = acrylic.backdrop.Brush().unwrap().cast().unwrap();
        assert_eq!(fade.GetSourceParameter(&HSTRING::from("From")).unwrap(), before);
        let target = acrylic.target_brush.borrow().as_ref().unwrap().brush.clone();
        assert_eq!(fade.GetSourceParameter(&HSTRING::from("To")).unwrap(), target);
        assert_eq!(acrylic.content.as_ref().unwrap().Opacity().unwrap(), 1.0);
        assert_eq!(acrylic.root.Opacity().unwrap(), 1.0);
    }
    // Completing an animation releases the outgoing source rather than retaining
    // an ever-growing chain of sampled backdrops.
    let target = acrylic.target_brush.borrow().as_ref().unwrap().brush.clone();
    assert!(acrylic.has_host_backdrop(), "the outgoing Acrylic still samples the host");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while acrylic.backdrop.Brush().unwrap() != target && std::time::Instant::now() < deadline {
        windows_window::pump();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(acrylic.backdrop.Brush().unwrap(), target);
    assert!(!acrylic.has_host_backdrop(), "Mica alone does not sample the host");
    acrylic.animations_override.set(Some(false));
    acrylic.material(Backdrop::Mica, false).unwrap();
    assert!(acrylic.transition.borrow().is_none());
    acrylic.assert_material_colors(Backdrop::Mica, false);
    acrylic.animations_override.set(Some(true));
    acrylic.material(Backdrop::Acrylic, true).unwrap();
    acrylic.set_effects_enabled_for_test(false);
    acrylic.material(Backdrop::Acrylic, true).unwrap();
    assert!(acrylic.transition.borrow().is_none());
    acrylic.assert_solid_color(0x2c2c2c, 1.0);
    acrylic.visible(false).unwrap();
    assert!(acrylic.target_material.get().is_none());
}

#[test]
fn geometric_clip_fallback_rounds_acrylic_without_mask_brush() {
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Geometric clip fallback")
        .size(160, 100)
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let device = super::super::native_graphics::gpu_device().unwrap();
    let swap = device.create_swap_chain(160, 100).unwrap();
    let mut acrylic = Acrylic::new_with_content(HWND(window.hwnd().cast()), 1.0, &swap, true).unwrap();
    acrylic.material(Backdrop::Acrylic, true).unwrap();
    acrylic.reveal(160, 100, &(34..66)).unwrap();
    acrylic.transition_state.lock().unwrap().mask_failed = true;
    acrylic.round_corners(160, 100, 12.0).unwrap();
    acrylic.assert_rounded_clip(160, 100, 12.0);
    let corners = acrylic.root.Clip().unwrap();
    for rows in [0..75, 25..100, 14..82] {
        acrylic.reveal(160, 100, &rows).unwrap();
        let clip = acrylic.backdrop.Clip().unwrap()
            .cast::<windows::UI::Composition::CompositionGeometricClip>().unwrap();
        let band = clip.Geometry().unwrap()
            .cast::<windows::UI::Composition::CompositionRoundedRectangleGeometry>().unwrap();
        assert_eq!(band.Size().unwrap().y, rows.len() as f32);
        assert_eq!(band.Offset().unwrap().y, rows.start as f32);
        acrylic.reveal(160, 100, &(0..100)).unwrap();
        assert!(acrylic.backdrop.Clip().is_err());
        assert_eq!(acrylic.root.Clip().unwrap(), corners);
    }
    assert!(acrylic.backdrop.Brush().unwrap().cast::<CompositionMaskBrush>().is_err());
    acrylic.round_corners(240, 140, 0.0).unwrap();
    acrylic.assert_rounded_clip(240, 140, 0.0);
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
    let mut acrylic =
        Acrylic::new_with_content(HWND(window.hwnd().cast()), 1.0, &swap, true).unwrap();
    acrylic.set_mask_in_effect_for_test(true).unwrap();

    // Acrylic uses Composite(DestinationIn) inside the EffectBrush instead of CompositionMaskBrush.
    acrylic.material(Backdrop::Acrylic, true).unwrap();
    acrylic.round_corners(180, 120, 12.0).unwrap();
    acrylic.assert_rounded_clip(180, 120, 12.0);
    assert!(acrylic.backdrop.Brush().unwrap().cast::<CompositionMaskBrush>().is_err());
    acrylic.assert_material_colors(Backdrop::Acrylic, true);

    // Solid color still uses CompositionMaskBrush and updates cleanly.
    acrylic.animations_override.set(Some(true));
    let solid = Backdrop::Solid { color: 0x2468ac, opacity: 0.9 };
    acrylic.material(solid, true).unwrap();
    let fade: CompositionEffectBrush = acrylic.backdrop.Brush().unwrap().cast().unwrap();
    assert_eq!(
        fade.GetSourceParameter(&HSTRING::from("Mask")).unwrap(),
        acrylic.rounded_mask.mask_brush().unwrap()
    );
    acrylic.animations_override.set(Some(false));
    acrylic.material(Backdrop::Solid { color: 0x334455, opacity: 1.0 }, true).unwrap();
    acrylic.assert_rounded_clip(180, 120, 12.0);
    assert!(acrylic.backdrop.Brush().unwrap().cast::<CompositionMaskBrush>().is_ok());

    // Switching back to Acrylic restores EffectBrush masking and updates radius in place.
    acrylic.material(Backdrop::Acrylic, false).unwrap();
    acrylic.assert_rounded_clip(180, 120, 12.0);
    acrylic.round_corners(200, 140, 8.0).unwrap();
    acrylic.assert_rounded_clip(200, 140, 8.0);
    acrylic.round_corners(200, 140, 0.0).unwrap();
    acrylic.assert_rounded_clip(200, 140, 0.0);
    let effect: CompositionEffectBrush = acrylic.backdrop.Brush().unwrap().cast().unwrap();
    assert_eq!(
        effect.GetSourceParameter(&HSTRING::from("Mask")).unwrap(),
        acrylic.runtime.opaque_mask().unwrap()
    );

    // If the runtime rejects effect-graph masking later, round_corners degrades cleanly to GeometricClip.
    acrylic.round_corners(200, 140, 10.0).unwrap();
    acrylic.transition_state.lock().unwrap().mask_failed = true;
    acrylic.round_corners(200, 140, 10.0).unwrap();
    assert!(!acrylic.use_rounded_mask);
    acrylic.assert_rounded_clip(200, 140, 10.0);
}
