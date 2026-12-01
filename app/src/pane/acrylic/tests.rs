use super::*;
use luciddesk_core::Backdrop;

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
fn diagnostic_bypass_never_enables_host_or_wallpaper_backdrops() {
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Backdrop isolation")
        .size(96, 64)
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create().unwrap();
    let device = super::super::native_graphics::gpu_device().unwrap();
    let swap = device.create_swap_chain(96, 64).unwrap();
    let native_swap = super::super::native_graphics::native_interface(swap.raw_swap_chain()).unwrap();
    let mut acrylic = Acrylic::new_with_content(HWND(window.hwnd().cast()), 1.0, &native_swap, true).unwrap();
    for disabled_by_policy in [false, true] {
        acrylic.disable_backdrop = !disabled_by_policy;
        acrylic.effects_override.set(Some(!disabled_by_policy));
        for dark in [true, false] {
            for material in [Backdrop::Acrylic, Backdrop::Mica, Backdrop::MicaAlt] {
                for strength in [0, 50, 100] {
                    acrylic.material(material.with_strength(strength), dark).unwrap();
                    acrylic.assert_solid_color(if material == Backdrop::Acrylic { if dark { 0x2c2c2c } else { 0xf9f9f9 } } else if dark { 0x202020 } else { 0xf3f3f3 }, 1.0);
                    assert!(acrylic.host_backdrop.borrow().is_none());
                    assert!(acrylic.material_brush.borrow().is_none());
                    acrylic.assert_content_visible(true);
                }
            }
        }
    }
    acrylic.disable_backdrop = false;
    acrylic.effects_override.set(Some(true));
    acrylic.material(Backdrop::Acrylic, false).unwrap();
    acrylic.assert_material_effect();
    acrylic.assert_content_visible(true);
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
    let native_swap =
        super::super::native_graphics::native_interface(swap.raw_swap_chain()).unwrap();
    let acrylic =
        Acrylic::new_with_content(HWND(window.hwnd().cast()), 1.0, &native_swap, true).unwrap();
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
                acrylic.assert_content_visible(true);
            }
        }
        // Fault injection must also bypass a previously cached acrylic brush.
        acrylic.unavailable_backdrops.set((true, true));
        acrylic.material(Backdrop::Mica, dark).unwrap();
        acrylic.assert_solid_color(if dark { 0x0020_2020 } else { 0x00f3_f3f3 }, 1.0);
        assert!(acrylic.material_brush.borrow().is_none());
        assert!(acrylic.host_backdrop.borrow().is_none());
        acrylic.assert_content_visible(true);
        acrylic.unavailable_backdrops.set((true, false));
    }
    acrylic.material(Backdrop::Mica, true).unwrap();
    let cached = acrylic.material_brush.borrow().as_ref().unwrap().1.clone();
    acrylic.visible(false).unwrap();
    assert!(acrylic.host_backdrop.borrow().is_none());
    acrylic.material(Backdrop::Mica, true).unwrap();
    assert_eq!(acrylic.material_brush.borrow().as_ref().unwrap().1, cached);
    assert!(acrylic.host_backdrop.borrow().is_some());
    acrylic
        .material(
            Backdrop::Solid {
                color: 0x0012_3456,
                opacity: 0.5,
            },
            true,
        )
        .unwrap();
    assert!(acrylic.host_backdrop.borrow().is_none());
    acrylic.assert_solid_color(0x0012_3456, 0.5);
    acrylic.unavailable_backdrops.set((false, false));
    acrylic.material(Backdrop::Acrylic, true).unwrap();
    acrylic.assert_material_effect();
    acrylic.assert_material_colors(Backdrop::Acrylic, true);
    acrylic.assert_content_visible(true);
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
    #[cfg(test)]
    pub fn assert_solid_color(&self, color: u32, opacity: f32) {
        let brush: windows::UI::Composition::CompositionColorBrush =
            self.backdrop.Brush().unwrap().cast().unwrap();
        let actual = brush.Color().unwrap();
        assert_eq!(
            (actual.R, actual.G, actual.B),
            ((color >> 16) as u8, (color >> 8) as u8, color as u8)
        );
        assert_eq!(actual.A, (opacity * 255.0).round() as u8);
        let tint: windows::UI::Composition::CompositionColorBrush =
            self.tint.Brush().unwrap().cast().unwrap();
        assert_eq!(tint.Color().unwrap().A, 0);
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
            self.backdrop.Brush().unwrap().cast().unwrap();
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
            .backdrop
            .Brush()
            .unwrap()
            .cast()
            .expect("Material must use the GPU blend graph, not fallback");
        for name in ["Backdrop", "Luminosity", "Tint"] {
            effect
                .GetSourceParameter(&windows::core::HSTRING::from(name))
                .unwrap();
        }
        let tint: windows::UI::Composition::CompositionColorBrush =
            self.tint.Brush().unwrap().cast().unwrap();
        assert_eq!(
            tint.Color().unwrap().A,
            0,
            "Do not overlay the old tint twice"
        );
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
        let (geometry, bounds) = self.rounded_clip.as_ref().unwrap();
        assert_eq!(*bounds, (width, height, radius));
        assert!(self.root.Clip().is_ok());
        assert_eq!(geometry.Size().unwrap(), Vector2 { x: width as f32, y: height as f32 });
        assert_eq!(geometry.CornerRadius().unwrap(), Vector2 { x: radius, y: radius });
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
    let native_swap = super::super::native_graphics::native_interface(swap.raw_swap_chain()).unwrap();
    let acrylic = Acrylic::new_with_content(HWND(window.hwnd().cast()), 1.0, &native_swap, true).unwrap();
    acrylic.animations_override.set(Some(true));
    acrylic.material(Backdrop::Acrylic, true).unwrap();
    assert!(acrylic.transition.borrow().is_none(), "first frame must not fade from an empty background");
    let original = acrylic.backdrop.Brush().unwrap();
    acrylic.material(Backdrop::Acrylic.with_strength(75), false).unwrap();
    assert_eq!(original, acrylic.backdrop.Brush().unwrap(), "strength and theme reuse the graph");
    for material in [Backdrop::Mica, Backdrop::Acrylic, Backdrop::MicaAlt,
        Backdrop::Solid { color: 0x123456, opacity: 0.4 }, Backdrop::Acrylic] {
        let before = acrylic.target_brush.borrow().as_ref().unwrap().clone();
        acrylic.material(material, true).unwrap();
        assert!(acrylic.transition.borrow().is_some());
        let fade: CompositionEffectBrush = acrylic.backdrop.Brush().unwrap().cast().unwrap();
        assert_eq!(fade.GetSourceParameter(&HSTRING::from("From")).unwrap(), before);
        let target = acrylic.target_brush.borrow().as_ref().unwrap().clone();
        assert_eq!(fade.GetSourceParameter(&HSTRING::from("To")).unwrap(), target);
        assert_eq!(acrylic.content.as_ref().unwrap().Opacity().unwrap(), 1.0);
        assert_eq!(acrylic.root.Opacity().unwrap(), 1.0);
    }
    // Completing an animation releases the outgoing source rather than retaining
    // an ever-growing chain of sampled backdrops.
    let target = acrylic.target_brush.borrow().as_ref().unwrap().clone();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while acrylic.backdrop.Brush().unwrap() != target && std::time::Instant::now() < deadline {
        windows_window::pump();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(acrylic.backdrop.Brush().unwrap(), target);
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
    assert!(!acrylic.material_initialized.get());
}
