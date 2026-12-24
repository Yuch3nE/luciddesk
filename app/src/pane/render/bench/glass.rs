use super::*;

#[test]
#[ignore = "Shows two native panels on a moving test pattern for 12 seconds"]
fn liquid_glass_preview() {
    compare(Preview::Backdrop);
}

#[test]
#[ignore = "Moves two native panels over an identical static wallpaper for 12 seconds"]
fn liquid_glass_static_preview() {
    compare(Preview::Static);
}

#[test]
#[ignore = "Captures an animated child via its host with two stationary panels for 12 seconds"]
fn liquid_glass_live_preview() {
    compare(Preview::Live);
}

#[test]
#[ignore = "Compare the same live wallpaper with and without refraction"]
fn liquid_glass_ribbons_preview() {
    compare(Preview::Ribbons);
}

#[test]
#[ignore = "Compare theme and local contrast over the same moving light and dark regions"]
fn liquid_glass_ink_preview() {
    compare(Preview::Ink);
}

#[test]
#[ignore = "Compare the same auto-colored text with shadows disabled and adaptive"]
fn liquid_glass_readability_preview() {
    compare(Preview::Readability);
}

enum Preview {
    Readability,
    Ink,
    Backdrop,
    Static,
    Live,
    Ribbons,
}

// Smooth ribbons with both hard silhouettes and low-contrast gradients.
fn ribbons(t: f32, v: f32) -> [u8; 4] {
    let mix = |a: [f32; 3], b: [f32; 3], k: f32| -> [f32; 3] {
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k.clamp(0., 1.))
    };
    let mut c = mix([23., 10., 91.], [170., 31., 130.], v + 0.26 * t.sin());
    for (i, (a, b)) in [
        ([255., 201., 128.], [236., 42., 87.]),
        ([255., 152., 157.], [119., 36., 183.]),
        ([68., 235., 255.], [24., 61., 200.]),
        ([134., 125., 255.], [19., 20., 103.]),
    ]
    .into_iter()
    .enumerate()
    {
        let k = i as f32;
        let wave = t + k * 0.66 + 0.65;
        let d = v - 0.11 - 0.205 * k + 0.24 * wave.sin() + 0.06 * (2. * wave + 0.9 * k).cos();
        let face = mix(a, b, 1. - (-d.max(0.) * 7.).exp());
        let face = mix(face, [255., 244., 232.], 0.64 * (-d.abs() * 190.).exp());
        c = mix(c, face, d * 420. + 0.5);
    }
    [c[2] as u8, c[1] as u8, c[0] as u8, 255]
}

fn compare(mode: Preview) {
    let refract = !matches!(mode, Preview::Backdrop);
    let readability = matches!(mode, Preview::Readability);
    let ink = readability || matches!(mode, Preview::Ink);
    let live = ink || matches!(mode, Preview::Live | Preview::Ribbons);
    let soft = matches!(mode, Preview::Ribbons);
    use crate::pane::acrylic::refraction;
    use crate::pane::{assets, tests::test_model};
    use luciddesk_core::{Backdrop, ShellIdentity};
    use windows::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::HiDpi::*;

    let _sta = crate::pane::test_support::apartment();
    let _graphics = crate::pane::native_graphics::GraphicsLifetime;
    let old_dpi =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let (x, y) = unsafe {
        (
            (GetSystemMetrics(0) - 1120) / 2,
            (GetSystemMetrics(1) - 480) / 2,
        )
    };
    let window = |name: &str, dx, dy, w, h| {
        let window = windows_window::Window::new(name)
            .size(w, h)
            .style(WS_POPUP)
            .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP)
            .create()
            .unwrap();
        unsafe {
            SetWindowPos(
                window.hwnd().cast(),
                HWND_TOPMOST,
                x + dx,
                y + dy,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        window
    };
    // Two identical periods let both panes sample the same moving colors.
    let mut strip = Vec::new();
    for y in 0..480 {
        for x in 0..1680 {
            let t = (x % 560) as f32 * std::f32::consts::TAU / 560.;
            let v = y as f32 / 480.;
            if readability {
                // Smooth fields, a sharp edge and narrow ripples in the same period.
                let u = (t / std::f32::consts::TAU + 0.13 * (v * 4.5).sin()).rem_euclid(1.);
                let band = (u - 0.5).abs();
                let light = if band < 0.095 {
                    (0.5 + 0.58 * (150. * u + v * 12.).cos()).clamp(0., 1.)
                } else if u < 0.5 {
                    0.
                } else {
                    1.
                };
                strip.extend([
                    (63. + 52. * v + light * 110.) as u8,
                    (24. + 44. * v + light * 188.) as u8,
                    (13. + light * (226. - 85. * v)) as u8,
                    255,
                ]);
                continue;
            }
            if ink {
                let wave = (t + v * 1.2 + 0.2 * (v * 7.).sin()).cos();
                let light = (0.5 + 1.6 * wave).clamp(0., 1.);
                strip.extend([
                    (78. + 52. * v + light * 103.) as u8,
                    (32. + 36. * v + light * 173.) as u8,
                    (18. + light * (224. - 56. * v)) as u8,
                    255,
                ]);
                continue;
            }
            if soft {
                strip.extend(ribbons(t, v));
                continue;
            }
            let d = (v * 2.4 + 0.32 * t.cos() + 0.11 * (2. * t + v).sin()).rem_euclid(1.);
            let u = 0.5 + 0.5 * (t + v * 3.).cos();
            let shine = (1. - d).powf(6.);
            // Narrow white contour lines reveal displacement and channel separation.
            let stripe =
                (v * 4.0 + 0.37 * (t + v * 2.5).sin() + 0.45 * (t * 2.).cos()).rem_euclid(1.);
            if refract && (stripe - 0.5).abs() < 0.023 {
                strip.extend([253, 253, 253, 255]);
                continue;
            }
            strip.extend([
                (95. + 120. * u + 65. * shine) as u8,
                (42. + u * 108. + 92. * shine) as u8,
                (38. + (1. - u) * 175. + 58. * shine) as u8,
                255,
            ]);
        }
    }
    let bg = window("LucidDesk moving backdrop", 0, 0, 1120, 480);
    let player = live.then(|| window("Animated player", 0, 0, 1120, 480));
    let mut background = Surface::new(HWND(player.as_ref().unwrap_or(&bg).hwnd().cast())).unwrap();
    if let Some(child) = &player {
        let hwnd = child.hwnd().cast();
        unsafe {
            SetWindowLongW(hwnd, GWL_STYLE, (WS_CHILD | WS_VISIBLE) as i32);
            SetParent(hwnd, bg.hwnd().cast());
            assert_eq!(GetParent(hwnd), bg.hwnd().cast());
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                1120,
                480,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        refraction::preview_live(bg.hwnd() as usize);
    }
    let _source = (refract && !live).then(|| {
        let data: Vec<u8> = strip
            .chunks_exact(1680 * 4)
            .flat_map(|row| row[..1120 * 4].iter().copied())
            .collect();
        background.present(1120, 480, &data).unwrap();
        crate::pane::acrylic::refraction::preview_wallpaper(
            windows::Win32::Foundation::RECT {
                left: x,
                top: y,
                right: x + 1120,
                bottom: y + 480,
            },
            assets::Pixels {
                width: 1120,
                height: 480,
                data,
            },
        )
    });
    let mut panes = Vec::new();
    for (index, material) in [Backdrop::Acrylic, Backdrop::LiquidGlass]
        .into_iter()
        .enumerate()
    {
        let material = if refract {
            Backdrop::LiquidGlass
        } else {
            material
        };
        let title = if ink && index == 1 {
            "Auto contrast"
        } else if soft && index == 1 {
            "Favorites"
        } else if live && index == 1 {
            "Live refraction + RGB"
        } else if refract && index == 1 {
            "Refraction + RGB"
        } else {
            material.label()
        };
        let pane = window(title, 40 + index as i32 * 560, 114, 480, 252);
        let hwnd = HWND(pane.hwnd().cast());
        // Keep both samples above the host even if Windows raises it when
        // starting capture. Owned popups are outside the captured HWND.
        unsafe {
            SetWindowLongPtrW(hwnd.0, GWLP_HWNDPARENT, bg.hwnd() as isize);
        }
        let mut surface = Surface::new_pane(hwnd).unwrap();
        let mut model = test_model(if readability {
            "Design resources"
        } else {
            title
        });
        if readability && index == 0 {
            model.options.text_shadow = luciddesk_core::TextShadow::Off;
        }
        model.backdrop = material;
        model.options.corner_radius = 22.;
        model.native_material = true;
        for (label, name) in [
            ("Computer", "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"),
            ("Projects", r"C:\Windows\System32"),
            ("Network", "::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}"),
        ] {
            let identity = ShellIdentity::Namespace {
                parsing_name: name.into(),
            };
            model.items.push(crate::pane::Item {
                image: assets::load(&identity, 96).ok().map(std::sync::Arc::new),
                label: label.into(),
                identity,
                details: Default::default(),
            });
        }
        surface.auto_ink = readability || (ink && index == 1);
        surface.pane_corner_radius = model.options.corner_radius;
        panes.push((surface, pane, model));
    }
    let start = Instant::now();
    let mut dark = None;
    let mut live_frames = 0;
    let mut ink_redraws = 0;
    let mut ink_changes = 0;
    let mut fading = [false; 2];
    let mut adaptive = [Renderer::new().unwrap(), Renderer::new().unwrap()];
    let mut ink_target = [None, None];
    let mut frame = Vec::with_capacity(1120 * 480 * 4);
    while start.elapsed() < Duration::from_secs(12) {
        let mut refresh = false;
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if live && msg.hwnd == panes[1].1.hwnd().cast() && msg.message == refraction::FRAME
                {
                    refresh = true;
                }
                TranslateMessage(&raw const msg);
                DispatchMessageW(&raw const msg);
            }
        }
        let time = start.elapsed().as_secs_f32();
        let night = ink || (time as u32 / 4).is_multiple_of(2);
        if dark != Some(night) {
            for (index, (surface, pane, model)) in panes.iter_mut().enumerate() {
                let hwnd = HWND(pane.hwnd().cast());
                model.dark = night;
                surface.theme(hwnd, night);
                surface.material(hwnd, model.backdrop).unwrap();
                assert_eq!(surface.has_glass(), model.backdrop == Backdrop::LiquidGlass);
                assert_eq!(
                    surface.has_host_backdrop(),
                    model.backdrop == Backdrop::Acrylic
                );
                let target = surface.begin_frame(480, 252).unwrap();
                let scale = crate::pane::window::common::scale(hwnd.0);
                if surface.auto_ink {
                    // This comparison keeps a fixed-size swap chain for the whole run.
                    adaptive[index]
                        .paint_animated(&target, 480, 252, scale, model, true, true)
                        .unwrap();
                    ink_target[index] = Some((target, scale));
                } else {
                    Renderer::new()
                        .unwrap()
                        .paint_animated(&target, 480, 252, scale, model, false, true)
                        .unwrap();
                }
                surface.end_frame().unwrap();
            }
            dark = Some(night);
            refresh = true;
        }
        if refract && !live {
            for (index, (_, pane, _)) in panes.iter().enumerate() {
                unsafe {
                    SetWindowPos(
                        pane.hwnd().cast(),
                        std::ptr::null_mut(),
                        x + 40 + index as i32 * 560 + (26. * (time * 1.6).sin()) as i32,
                        y + 114 + (74. * (time * 1.3).cos()) as i32,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
                    );
                }
            }
            assert!(panes[1].0.refresh_refraction(true).unwrap());
            panes[0]
                .0
                .glass_pointer(Some((240. + 220. * time.sin()) as i32));
        } else {
            frame.clear();
            let offset = (time
                * if soft {
                    58.
                } else if readability {
                    78.
                } else {
                    92.
                }) as usize
                % 560
                * 4;
            for row in strip.chunks_exact(1680 * 4) {
                frame.extend_from_slice(&row[offset..offset + 1120 * 4]);
            }
            background.present(1120, 480, &frame).unwrap();
            if live && refresh && panes[1].0.refresh_refraction(true).unwrap() {
                live_frames += 1;
                if ink {
                    panes[0].0.refresh_refraction(true).unwrap();
                    for i in 0..2 {
                        if ink_target[i].is_some() && adaptive[i].sync_ink(&panes[i].0) {
                            ink_changes += usize::from(i == 1);
                            fading[i] = true;
                        }
                    }
                }
            }
            // Keep advancing the foreground even if the wallpaper stops sending frames.
            for i in 0..2 {
                if fading[i]
                    && let Some((target, scale)) = &ink_target[i]
                {
                    let (surface, _, model) = &panes[i];
                    fading[i] = adaptive[i]
                        .paint_animated(target, 480, 252, *scale, model, true, true)
                        .unwrap();
                    surface.end_frame().unwrap();
                    ink_redraws += usize::from(i == 1);
                }
            }
        }
        panes[1]
            .0
            .glass_pointer(Some((240. + 220. * time.sin()) as i32));
        std::thread::sleep(Duration::from_millis(22));
    }
    if live {
        eprintln!("live refreshes: {live_frames}");
        assert!(live_frames > 60);
        let host = bg.hwnd() as usize;
        let listeners = refraction::preview_subscribers(host).unwrap();
        let frames = refraction::COPIES.get();
        eprintln!("GPU frame copies: {frames}");
        assert!(frames > 60);
        if ink {
            eprintln!("contrast changes: {ink_changes}, animation frames: {ink_redraws}");
            assert!(ink_changes > 2 && ink_changes < ink_redraws && ink_redraws < live_frames);
        }
        assert_eq!(listeners, if ink { 2 } else { 1 });
        assert!(panes[0].0.refresh_refraction(true).unwrap());
        assert_eq!(refraction::preview_subscribers(host).unwrap(), 2);
        assert!(!panes[0].0.refresh_refraction(false).unwrap());
        assert_eq!(refraction::preview_subscribers(host).unwrap(), 1);
        unsafe {
            ShowWindow(bg.hwnd().cast(), SW_HIDE);
        }
        assert!(!panes[1].0.refresh_refraction(true).unwrap());
        assert_eq!(refraction::preview_subscribers(host), None);
        assert!(panes[1].0.has_glass());
        assert!(!panes[1].0.has_host_backdrop());
        assert!(!panes[1].0.refresh_refraction(false).unwrap());
        refraction::preview_live(0);
    }
    unsafe {
        SetThreadDpiAwarenessContext(old_dpi);
    }
}
