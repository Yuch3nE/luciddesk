use super::*;
use windows::Win32::Graphics::Direct3D11::*;

// Test uploads and readback share the live device without a separate cached context.
impl Surface {
    pub(in crate::pane) fn fail_next_material_for_test(&mut self) {
        self.material = None;
        self.acrylic.as_ref().unwrap().fail_material_once.set(true);
    }

    pub(in crate::pane) fn defer_frame_for_test(&self, duration: std::time::Duration) {
        self.retry_at
            .set(Some(std::time::Instant::now() + duration));
    }

    pub fn new(hwnd: HWND) -> Result<Self> {
        Self::new_with_opacity(hwnd, 1.0)
    }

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
            let buffer: ID3D11Texture2D = self.target.swap.GetBuffer(0)?;
            self.immediate_context()?.UpdateSubresource(
                &buffer,
                0,
                None,
                pixels.as_ptr().cast(),
                width * 4,
                0,
            );
        }
        let presented = self.end_frame()?;
        if let Some(layer) = &self.layer {
            layer.commit()?;
        }
        Ok(presented)
    }

    /// Read buffer zero before `Present` rotates the swap chain.
    pub fn readback(&self) -> Result<Vec<u8>> {
        Self::read_swap(&self.immediate_context()?, &self.target.swap)
    }

    pub(in crate::pane) fn read_swap(
        context: &ID3D11DeviceContext,
        swap: &IDXGISwapChain1,
    ) -> Result<Vec<u8>> {
        unsafe {
            let source: ID3D11Texture2D = swap.GetBuffer(0)?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            source.GetDesc(&raw mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            desc.MiscFlags = 0;
            let mut staging = None;
            context
                .GetDevice()?
                .CreateTexture2D(&raw const desc, None, Some(&raw mut staging))?;
            let staging = staging.unwrap();
            context.CopyResource(&staging, &source);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))?;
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
        }
        .unwrap();
        assert_eq!(surface.disable_live_backdrop, downlevel_transient_windows());
        surface.disable_live_backdrop = true;
        surface.theme(hwnd, false);
        for (material, color) in [(Backdrop::Acrylic, 0xf9f9f9), (Backdrop::Mica, 0xf3f3f3)] {
            surface.material(hwnd, material).unwrap();
            assert!(!surface.has_host_backdrop());
            surface
                .acrylic
                .as_ref()
                .unwrap()
                .assert_solid_color(color, 1.0);
        }
    }
}

#[test]
fn split_settings_and_menu_trees_attach_floating_glass_on_first_material() {
    use super::super::acrylic::FloatingGlass;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    if downlevel_transient_windows() {
        return;
    }
    let _sta = crate::pane::test_support::apartment();
    for role in [FloatingGlass::Window, FloatingGlass::Menu, FloatingGlass::Immersive] {
        let menu = role != FloatingGlass::Window;
        let window = windows_window::Window::new("Split floating background")
            .size(240, 160)
            .style(WS_POPUP)
            .ex_style(WS_EX_NOREDIRECTIONBITMAP)
            .create()
            .unwrap();
        let hwnd = HWND(window.hwnd().cast());
        // Force both fallbacks with each constructor's child-window ordering.
        let mut surface = Surface::create(
            hwnd,
            1.0,
            gpu_device().unwrap(),
            false,
            menu,
            DWMWCP_DONOTROUND,
        )
        .unwrap();
        if !menu {
            surface.settings_region = Some(super::super::window::WindowShape::custom());
        }
        surface.floating_glass = Some(role);
        surface.rounded_backdrop = Some(hwnd);
        assert!(surface.acrylic.is_none());
        surface.material(hwnd, Backdrop::LiquidGlass).unwrap();
        assert!(surface.has_host_backdrop());
        assert_eq!(surface.acrylic.as_ref().unwrap().floating_glass, Some(role));
    }
}

#[test]
fn failed_material_is_not_cached_and_same_request_can_recover() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Material failure")
        .size(96, 64)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let mut surface = Surface::new_settings(hwnd).unwrap();
    let old = Backdrop::Solid {
        color: 0x123456,
        opacity: 1.0,
    };
    let next = Backdrop::Solid {
        color: 0x654321,
        opacity: 1.0,
    };
    surface.material(hwnd, old).unwrap();
    surface
        .acrylic
        .as_ref()
        .unwrap()
        .fail_material_once
        .set(true);
    assert_eq!(
        surface.material(hwnd, next).unwrap_err().code(),
        windows::Win32::Foundation::E_FAIL
    );
    assert_eq!(surface.material, None);
    assert!(!surface.native);
    surface.material(hwnd, next).unwrap();
    assert_eq!(surface.material, Some(next));
    assert!(surface.native);
    surface
        .acrylic
        .as_ref()
        .unwrap()
        .assert_solid_color(0x654321, 1.0);
}

#[test]
fn menu_flyout_reuses_the_pane_graphics_device() {
    use windows::core::Interface;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    let _sta = crate::pane::test_support::apartment();
    let make_window = || {
        windows_window::Window::new("Menu device reuse")
            .size(96, 64)
            .style(WS_POPUP)
            .ex_style(WS_EX_NOREDIRECTIONBITMAP)
            .create()
            .unwrap()
    };
    let pane_window = make_window();
    let pane = Surface::new_pane(HWND(pane_window.hwnd().cast())).unwrap();
    let popup = make_window();
    let menu = Surface::new_flyout(HWND(popup.hwnd().cast()), 1.0).unwrap();
    assert_eq!(
        pane.device.d3d_device().as_raw(),
        menu.device.d3d_device().as_raw()
    );
}

#[test]
fn system_policy_changes_invalidate_cached_material_and_restore_effects() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("System material fallback")
        .size(96, 64)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let mut surface = Surface::new_settings(hwnd).unwrap();
    surface.disable_live_backdrop = false;
    for dark in [false, true] {
        surface.theme(hwnd, dark);
        for material in [Backdrop::Acrylic, Backdrop::Mica, Backdrop::MicaAlt] {
            surface
                .acrylic
                .as_ref()
                .unwrap()
                .set_effects_enabled_for_test(true);
            surface.material(hwnd, material).unwrap();
            surface
                .acrylic
                .as_ref()
                .unwrap()
                .set_effects_enabled_for_test(false);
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
            assert_eq!(
                surface.material,
                Some(material),
                "policy must not change the requested material"
            );
        }
    }
}

#[test]
fn pane_shadow_switches_system_corners_and_restores_custom_clipping() {
    use windows::Win32::Graphics::Dwm::{DWMWA_NCRENDERING_ENABLED, DwmGetWindowAttribute};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Pane shadow regression")
        .size(240, 160)
        .style(WS_POPUP | WS_THICKFRAME | WS_SYSMENU)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let mut surface = Surface::new_pane_with_opacity(hwnd, 1.0).unwrap();
    assert_eq!(
        surface.has_composition_clip(),
        !luciddesk_window::composition::windows_before_11()
    );
    surface.material(hwnd, Backdrop::Acrylic).unwrap();
    surface.pane_corner_radius = 24.0;
    let store = luciddesk_storage::WorkspaceStore::open_in_memory().unwrap();
    use super::super::interface_flags::{self, SystemCorners};
    struct Restore(SystemCorners);
    impl Drop for Restore {
        fn drop(&mut self) {
            interface_flags::save_system_corners(
                &luciddesk_storage::WorkspaceStore::open_in_memory().unwrap(),
                self.0,
            )
            .unwrap();
        }
    }
    let _restore = Restore(interface_flags::system_corners());
    for (enabled, corners) in [
        (true, SystemCorners::Round),
        (true, SystemCorners::Small),
        (true, SystemCorners::Square),
        (false, SystemCorners::Small),
        (true, SystemCorners::Small),
        (false, SystemCorners::Round),
    ] {
        interface_flags::save_system_corners(&store, corners).unwrap();
        surface.set_pane_shadow(enabled).unwrap();
        surface.resize(240, 160).unwrap();
        let scale = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd.0) } as f32 / 96.0;
        surface.acrylic.as_ref().unwrap().assert_rounded_clip(
            240,
            160,
            if enabled { 0.0 } else { 24.0 * scale },
        );
        let mut actual = 0i32;
        unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_ENABLED,
                (&raw mut actual).cast(),
                size_of::<i32>() as u32,
            )
            .unwrap();
        }
        assert_eq!(actual != 0, enabled);
        let mut corner = 0i32;
        let result = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw mut corner).cast(),
                size_of::<i32>() as u32,
            )
        };
        if result.is_ok() {
            assert_eq!(
                corner,
                if !enabled || corners == SystemCorners::Square {
                    DWMWCP_DONOTROUND
                } else if corners == SystemCorners::Small {
                    windows::Win32::Graphics::Dwm::DWMWCP_ROUNDSMALL.0
                } else {
                    DWMWCP_ROUND
                }
            );
        } else {
            assert_eq!(
                result.unwrap_err().code(),
                windows::Win32::Foundation::E_INVALIDARG
            );
        }
    }
    // Border and material changes must remain live while DWM owns the outline.
    for enabled in [true, false, true] {
        for border in [false, true, false] {
            surface.pane_border = border;
            surface.set_pane_shadow(enabled).unwrap();
            let mut actual = 0u32;
            let result = unsafe {
                DwmGetWindowAttribute(
                    hwnd,
                    windows::Win32::Graphics::Dwm::DWMWA_BORDER_COLOR,
                    (&raw mut actual).cast(),
                    size_of::<u32>() as u32,
                )
            };
            if result.is_ok() {
                assert_eq!(
                    actual,
                    if enabled && border {
                        0xffff_ffff
                    } else {
                        0xffff_fffe
                    }
                );
            } else {
                assert_eq!(
                    result.unwrap_err().code(),
                    windows::Win32::Foundation::E_INVALIDARG
                );
            }
        }
        for dark in [true, false] {
            surface.theme(hwnd, dark);
            for material in [Backdrop::Acrylic, Backdrop::Mica, Backdrop::MicaAlt] {
                for strength in [0, 50, 100] {
                    let material = material.with_strength(strength);
                    surface.material(hwnd, material).unwrap();
                    assert!(surface.native);
                    let expected = crate::pane::test_support::expected_material(material);
                    assert_eq!(surface.material, Some(material));
                    assert_eq!(surface.ink_material(), Some(expected));
                    surface.acrylic.as_ref().unwrap().assert_material_colors(expected, dark);
                }
            }
            for opacity in [0.0, 0.5, 1.0] {
                surface
                    .material(
                        hwnd,
                        Backdrop::Solid {
                            color: 0x123456,
                            opacity,
                        },
                    )
                    .unwrap();
                surface
                    .acrylic
                    .as_ref()
                    .unwrap()
                    .assert_solid_color(0x123456, opacity);
            }
        }
    }
    let flyout_window = windows_window::Window::new("Flyout shadow regression")
        .size(160, 100)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let mut flyout = Surface::new_flyout(HWND(flyout_window.hwnd().cast()), 1.0).unwrap();
    flyout.set_pane_shadow(false).unwrap();
    assert!(flyout.pane_shadow.is_none());
}

#[test]
fn wallpaper_ink_respects_panel_text_and_backing() {
    use luciddesk_core::{AdaptiveText, PanelText};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Glass label contrast")
        .size(240, 160)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let mut surface = Surface::new_pane(hwnd).unwrap();
    let model = std::cell::RefCell::new(crate::pane::tests::test_model("Contrast"));
    model.borrow_mut().backdrop = Backdrop::LiquidGlass;
    for (text, adaptive, backing, expected) in [
        (PanelText::Auto, AdaptiveText::Panel, false, true),
        (PanelText::Auto, AdaptiveText::Local, false, true),
        (PanelText::Auto, AdaptiveText::Off, false, false),
        (PanelText::Light, AdaptiveText::Panel, false, false),
        (PanelText::Dark, AdaptiveText::Local, false, false),
        (PanelText::Auto, AdaptiveText::Panel, true, false),
        (PanelText::Auto, AdaptiveText::Panel, false, true),
    ] {
        model.borrow_mut().options.text = text;
        model.borrow_mut().options.adaptive_text = adaptive;
        model.borrow_mut().options.text_protection = backing;
        surface.apply_pane(hwnd, &model).unwrap();
        assert_eq!(surface.auto_ink, expected);
        assert_eq!(surface.protect_text, backing);
    }
    model.borrow_mut().backdrop = Backdrop::Acrylic;
    surface.apply_pane(hwnd, &model).unwrap();
    assert!(!surface.auto_ink);
    for opacity in [0.35, 1.0] {
        model.borrow_mut().backdrop = Backdrop::Solid {
            color: 0x252525,
            opacity,
        };
        surface.apply_pane(hwnd, &model).unwrap();
        assert_eq!(surface.ink_source.is_some(), opacity < 1.0);
        model.borrow_mut().options.text_protection = true;
        surface.apply_pane(hwnd, &model).unwrap();
        assert!(!surface.auto_ink);
        assert_eq!(surface.protect_text, opacity < 1.0);
        assert_eq!(surface.ink_source.is_some(), surface.protect_text);
        model.borrow_mut().options.text_protection = false;
    }
    // The same brush can be safe for dark ink and still need the actual
    // wallpaper for the opposite manual choice.
    for (base, strength) in [(Backdrop::Acrylic, 28), (Backdrop::Mica, 26)] {
        {
            let mut m = model.borrow_mut();
            m.dark = false;
            m.backdrop = base.with_strength(strength);
            m.options.text_protection = true;
            m.options.text = PanelText::Light;
        }
        surface.apply_pane(hwnd, &model).unwrap();
        if surface.has_live_backdrop() {
            assert!(surface.protect_text && surface.ink_source.is_some());
        }
    }
    // A topmost acrylic panel can overlap an unrelated application.
    unsafe { SetWindowPos(hwnd.0, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
    model.borrow_mut().backdrop = Backdrop::Acrylic.with_strength(0);
    surface.apply_pane(hwnd, &model).unwrap();
    if surface.has_host_backdrop() {
        assert!(surface.host_contrast && surface.ink_source.is_none());
    }
    model.borrow_mut().show_background = false;
    model.borrow_mut().options.text_protection = true;
    model.borrow_mut().backdrop = Backdrop::LiquidGlass;
    surface.apply_pane(hwnd, &model).unwrap();
    assert!(!surface.auto_ink && !surface.protect_text && surface.ink_source.is_none());
}

#[test]
fn pane_surface_uses_requested_composition_tree() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Pane composition isolation")
        .size(240, 160)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let mut surface = Surface::new_pane(hwnd).unwrap();
    assert_eq!(
        surface.layer.is_none(),
        !luciddesk_window::composition::windows_before_11()
    );
    surface.material(hwnd, Backdrop::Acrylic).unwrap();
    surface.present(240, 160, &[255; 240 * 160 * 4]).unwrap();
    assert!(surface.native);
    surface.opacity(0.75).unwrap();
    assert_eq!(
        surface.acrylic.as_ref().unwrap().opacity_value().unwrap(),
        0.75
    );
    if !luciddesk_window::composition::windows_before_11() {
        surface
            .acrylic
            .as_ref()
            .unwrap()
            .assert_content_visible(true);
    }
}
#[test]
fn flyout_material_and_content_share_the_rounded_clip() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Rounded flyout regression")
        .size(240, 160)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let mut surface = Surface::new_flyout(hwnd, 0.0).unwrap();
    assert!(surface.layer.is_none());
    let scale = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd.0) } as f32 / 96.0;
    for material in [
        Backdrop::Acrylic,
        Backdrop::Mica,
        Backdrop::Solid {
            color: 0x123456,
            opacity: 0.5,
        },
        Backdrop::Translucent { opacity: 0.8 },
    ] {
        surface.material(hwnd, material).unwrap();
        surface.resize(240, 160).unwrap();
        let acrylic = surface.acrylic.as_ref().unwrap();
        acrylic.assert_content_visible(true);
        acrylic.assert_rounded_clip(240, 160, super::super::menu::CORNER_RADIUS * scale);
        if surface.disable_live_backdrop {
            assert!(
                !surface.has_host_backdrop(),
                "flyouts using the solid fallback must not change the host accent"
            );
        } else if material == Backdrop::Acrylic {
            assert!(
                surface.has_host_backdrop(),
                "the Acrylic flyout must sample the desktop"
            );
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
        .size(330, 240)
        .style(WS_POPUP)
        .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let mut surface = Surface::new_flyout(hwnd, 1.0).unwrap();
    surface.material(hwnd, Backdrop::Acrylic).unwrap();
    surface.resize(330, 240).unwrap();
    surface.show_file_menu_shadow().unwrap();
    let tree = surface.acrylic.as_ref().unwrap();
    assert_eq!(tree.menu_shadow_opacity(), Some(1.0));
    assert_eq!(
        surface.pane_corner_radius,
        super::super::menu::CORNER_RADIUS
    );
    for opacity in [0.5, 0.0] {
        surface.opacity(opacity).unwrap();
        assert_eq!(tree.menu_shadow_opacity(), Some(opacity));
    }
}

#[test]
#[ignore = "Requires a visible Windows 11 desktop for cross-thread hit testing"]
fn file_menu_shadow_passes_input_to_other_threads() {
    use windows_sys::Win32::{
        Foundation::{POINT, RECT},
        UI::WindowsAndMessaging::*,
    };
    let _sta = crate::pane::test_support::apartment();
    if downlevel_transient_windows() {
        return;
    }
    let background = windows_window::Window::new("Desktop hit target")
        .style(WS_POPUP)
        .size(500, 400)
        .create()
        .unwrap();
    let window = windows_window::Window::new("File menu hit target")
        .size(180, 90)
        .style(WS_POPUP)
        .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let mut area = RECT::default();
    unsafe {
        let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        assert_ne!(
            SetWindowPos(
                background.hwnd().cast(),
                HWND_TOPMOST,
                100,
                100,
                500,
                400,
                flags
            ),
            0
        );
        assert_ne!(
            SetWindowPos(hwnd.0, HWND_TOPMOST, 250, 220, 180, 90, flags),
            0
        );
        assert_ne!(GetWindowRect(hwnd.0, &raw mut area), 0);
    }
    let x = (area.left + area.right) / 2;
    let y = (area.top + area.bottom) / 2;
    let check = |surface: &Surface| {
        let shadow = surface
            .acrylic
            .as_ref()
            .unwrap()
            .menu_shadow_window()
            .unwrap();
        assert_ne!(unsafe { IsWindowVisible(shadow) }, 0);
        // Sample inside each actual margin, including the shallow top edge.
        let mut host = RECT::default();
        assert_ne!(unsafe { GetWindowRect(shadow, &raw mut host) }, 0);
        assert!(host.left < area.left && area.right < host.right);
        assert!(host.top < area.top && area.bottom < host.bottom);
        let points = [
            (x, y),
            ((host.left + area.left) / 2, y),
            ((host.right + area.right) / 2, y),
            (x, (host.top + area.top) / 2),
            (x, (host.bottom + area.bottom) / 2),
        ];
        // A same-thread WM_NCHITTEST can report HTTRANSPARENT even when
        // Explorer would hit the shadow instead of its desktop ListView.
        let hits = std::thread::spawn(move || {
            points.map(|(x, y)| unsafe { WindowFromPoint(POINT { x, y }) as usize })
        })
        .join()
        .unwrap();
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
        .size(180, 90)
        .style(WS_POPUP)
        .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let mut surface = Surface::new_flyout(hwnd, 0.0).unwrap();
    surface.material(hwnd, Backdrop::Acrylic).unwrap();
    surface.inset_file_menu_material(180, 90, 1.5);
    surface.resize(180, 90).unwrap();
    assert!(surface.slide_file_menu(-45, std::time::Duration::from_millis(258)));
    surface
        .acrylic
        .as_ref()
        .unwrap()
        .assert_file_menu_clip(180, 90, 1.5);
    let shadow = surface
        .acrylic
        .as_ref()
        .unwrap()
        .menu_shadow_window()
        .unwrap();
    assert_ne!(unsafe { IsWindowVisible(shadow) }, 0);
    assert_eq!(
        unsafe { SendMessageW(shadow, WM_NCHITTEST, 0, 0) },
        HTTRANSPARENT as isize
    );
    surface.opacity(1.0).unwrap();
    assert_eq!(
        surface.pane_corner_radius,
        super::super::menu::CORNER_RADIUS
    );
    surface.finish_file_menu_slide().unwrap();
    surface.resize(180, 90).unwrap();
    surface
        .acrylic
        .as_ref()
        .unwrap()
        .assert_file_menu_clip(180, 90, 1.5);
    assert_eq!(
        surface.pane_corner_radius,
        super::super::menu::CORNER_RADIUS
    );
    assert_eq!(surface.current_opacity(), 1.0);
    surface
        .acrylic
        .as_ref()
        .unwrap()
        .assert_content_visible(true);
    assert_eq!(
        surface.acrylic.as_ref().unwrap().menu_shadow_window(),
        Some(shadow)
    );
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
        .size(180, 90)
        .style(WS_POPUP)
        .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let mut surface = Surface::new_flyout(hwnd, 0.0).unwrap();
    surface.material(hwnd, Backdrop::Acrylic).unwrap();
    surface.resize(180, 90).unwrap();
    assert!(surface.slide_file_menu(45, std::time::Duration::from_millis(258)));
    let shadow = surface
        .acrylic
        .as_ref()
        .unwrap()
        .menu_shadow_window()
        .unwrap();
    drop(surface);
    assert_eq!(unsafe { IsWindow(shadow) }, 0);
}

#[test]
fn win11_file_menu_fallback_enables_native_shadow_without_a_second_border() {
    use windows::Win32::Graphics::Dwm::{DWMWA_NCRENDERING_ENABLED, DwmGetWindowAttribute};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("File menu shadow regression")
        .size(180, 90)
        .style(WS_POPUP)
        .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let mut surface = Surface::new_flyout(hwnd, 0.0).unwrap();
    surface.enable_file_menu_shadow().unwrap();
    surface.material(hwnd, Backdrop::Acrylic).unwrap();
    surface.resize(180, 90).unwrap();
    surface.opacity(1.0).unwrap();
    if downlevel_transient_windows() {
        assert_eq!(
            surface.pane_corner_radius,
            super::super::menu::CORNER_RADIUS
        );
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
        (
            windows::Win32::Graphics::Dwm::DWMWA_WINDOW_CORNER_PREFERENCE,
            DWMWCP_ROUND,
        ),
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
    use windows::Win32::Graphics::Dwm::{DWMWA_NCRENDERING_ENABLED, DwmGetWindowAttribute};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let _sta = crate::pane::test_support::apartment();
    for initial_opacity in [0.0, 1.0] {
        let window = windows_window::Window::new("Shadowless menu regression")
            .size(180, 90)
            .style(WS_POPUP)
            .ex_style(WS_EX_NOREDIRECTIONBITMAP)
            .create()
            .unwrap();
        let hwnd = HWND(window.hwnd().cast());
        let mut surface = Surface::new_flyout(hwnd, initial_opacity).unwrap();
        assert_eq!(surface.current_opacity(), initial_opacity);
        surface.material(hwnd, Backdrop::Acrylic).unwrap();
        surface.resize(180, 90).unwrap();
        let acrylic = surface.acrylic.as_ref().unwrap();
        let dpi = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd.0) };
        acrylic.assert_rounded_clip(
            180,
            90,
            super::super::menu::CORNER_RADIUS * (dpi as f32 / 96.0),
        );
        for opacity in [1.0, 0.5, 0.0] {
            surface.opacity(opacity).unwrap();
            assert_eq!(acrylic.opacity_value().unwrap(), opacity);
            let mut native_rendering = 1i32;
            unsafe {
                DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_NCRENDERING_ENABLED,
                    (&raw mut native_rendering).cast(),
                    size_of::<i32>() as u32,
                )
                .unwrap();
            }
            assert_eq!(native_rendering, 0);
        }
        let mut corner = 0;
        let result = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                windows::Win32::Graphics::Dwm::DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw mut corner).cast(),
                size_of::<i32>() as u32,
            )
        };
        if result.is_ok() {
            assert_eq!(corner, DWMWCP_DONOTROUND);
        } else {
            assert_eq!(
                result.unwrap_err().code(),
                windows::Win32::Foundation::E_INVALIDARG
            );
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
            surface
                .try_begin_settings_frame(width, height, radius, scale)
                .unwrap()
                .unwrap();
            surface.acrylic.as_ref().unwrap().assert_rounded_clip(
                width,
                height,
                radius.unwrap_or(0.0) * scale,
            );
        };
        let verify_material = |surface: &Surface, material, dark| {
            let acrylic = surface.acrylic.as_ref().unwrap();
            if surface.disable_live_backdrop {
                assert!(
                    !surface.has_host_backdrop(),
                    "settings using the solid fallback must not change the host accent"
                );
                let channel = super::super::theme::mica_fallback_channel(material, dark)
                    .unwrap_or(if dark { 44 } else { 249 });
                acrylic.assert_solid_color(u32::from(channel) * 0x010101, 1.0);
            } else {
                acrylic.assert_material_colors(material, dark);
                if material.base() == Backdrop::Acrylic {
                    assert!(
                        surface.has_host_backdrop(),
                        "Acrylic settings must sample the desktop"
                    );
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
            surface
                .acrylic
                .as_ref()
                .unwrap()
                .assert_content_visible(false);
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
                    surface
                        .acrylic
                        .as_ref()
                        .unwrap()
                        .assert_content_visible(false);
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
    let mut surface = Surface::new_with_device(hwnd, 1.0, GpuDevice::new_warp().unwrap()).unwrap();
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
            Ok(())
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
        let dirty = windows_canvas::Rect::from_xywh(8.0, 42.0, 40.0, 16.0);
        frame.with_clip(&dirty, || frame.clear(windows_canvas::ColorF::new(0.0, 1.0, 0.0, 1.0)));
        Ok(())
    })
    .unwrap();
    let dirty = windows_sys::Win32::Foundation::RECT {
        left: 8,
        top: 42,
        right: 48,
        bottom: 58,
    };
    let accepted = surface.end_pane_frame(Some(dirty)).unwrap();
    assert!(
        surface.partial_present.get(),
        "dirty present was rejected by the swap chain"
    );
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
