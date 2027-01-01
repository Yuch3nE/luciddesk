//! Exercise actual Windows Composition brushes. The optional screen test uses
//! synthetic colors so the result is independent of the user's wallpaper.
use crate::{
    composition::{ComApartment, material_resources},
    materials::{MaterialHost, glass::window_glass_veil, solid_color},
};
use luciddesk_core::{Backdrop, BackdropKind};
use std::rc::Rc;
use windows::{
    UI::{
        Color,
        Composition::{CompositionBrush, CompositionColorBrush, CompositionEffectBrush},
    },
    Win32::{Foundation::HWND, System::WinRT::Composition::ICompositorDesktopInterop},
    core::{HSTRING, Interface},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{WS_EX_NOREDIRECTIONBITMAP, WS_POPUP};

fn input(brush: &CompositionBrush, name: &str) -> CompositionBrush {
    brush
        .cast::<CompositionEffectBrush>()
        .unwrap()
        .GetSourceParameter(&HSTRING::from(name))
        .unwrap()
}

fn color(brush: &CompositionBrush) -> Color {
    brush
        .cast::<CompositionColorBrush>()
        .unwrap()
        .Color()
        .unwrap()
}

#[test]
fn pane_and_dialog_share_factories_but_keep_independent_brushes_and_host_guards() {
    let _sta = ComApartment::enter();
    let resources = material_resources().unwrap();
    let nested = material_resources().unwrap();
    assert!(Rc::ptr_eq(&resources, &nested));
    let window = || {
        windows_window::Window::new("Material isolation")
            .size(160, 96)
            .style(WS_POPUP)
            .ex_style(WS_EX_NOREDIRECTIONBITMAP)
            .create()
            .unwrap()
    };
    let pane = window();
    let dialog = window();
    let first = MaterialHost::new(HWND(pane.hwnd().cast()), Rc::clone(&resources));
    let second = MaterialHost::new(HWND(dialog.hwnd().cast()), nested);
    let pane_brush = first.tinted(Backdrop::Acrylic, true, false, false).unwrap();
    let factory = resources.tints[0].get().unwrap().clone();
    let dialog_brush = second
        .dialog_background(BackdropKind::Acrylic, false)
        .unwrap();
    assert_eq!(resources.tints[0].get(), Some(&factory));
    assert_ne!(pane_brush.brush, dialog_brush.brush);
    let tint = input(&pane_brush.brush, "Tint");
    let other = input(&dialog_brush.brush, "Tint");
    assert_ne!(tint, other);
    assert_eq!(color(&tint).A, 38);
    assert_eq!(color(&other).A, 0);

    let preview = first
        .tinted(Backdrop::Acrylic.with_strength(100), true, false, false)
        .unwrap();
    assert_eq!(preview.brush, pane_brush.brush);
    assert_eq!(color(&tint).A, 255);
    assert_eq!(color(&other).A, 0);
    let masked = first.tinted(Backdrop::Acrylic, true, true, false).unwrap();
    assert_ne!(masked.brush, preview.brush);
    assert_eq!(
        input(&masked.brush, "Mask"),
        resources.opaque_mask().unwrap()
    );
    assert_ne!(resources.tints[1].get(), Some(&factory));

    drop((pane_brush, preview, masked));
    assert!(!first.has_host_backdrop());
    assert!(second.has_host_backdrop());
    drop(dialog_brush);
    assert!(!second.has_host_backdrop());
}

#[test]
fn glass_plate_keeps_the_body_separate_from_strength_and_mask_inputs() {
    let _sta = ComApartment::enter();
    let resources = material_resources().unwrap();
    let (body, veil) = resources.frosted_glass(window_glass_veil(false)).unwrap();
    let factory = resources.frosted.get().unwrap().clone();
    let (dark, _) = resources.frosted_glass(window_glass_veil(true)).unwrap();
    assert_eq!(resources.frosted.get(), Some(&factory));
    assert_ne!(input(&body, "Veil"), input(&dark, "Veil"));
    veil.SetColor(solid_color(0x0001_0203, 0.5)).unwrap();
    assert_eq!(color(&input(&body, "Veil")), solid_color(0x0001_0203, 0.5));
    assert_eq!(color(&input(&dark, "Veil")), window_glass_veil(true));

    let strength = resources
        .compositor()
        .CreateColorBrushWithColor(solid_color(0x00ff_ffff, 0.5))
        .unwrap();
    let rim = resources.solid(solid_color(0x00ff_0000, 1.)).unwrap();
    let opaque = resources.opaque_mask().unwrap();
    assert_eq!(color(&opaque), solid_color(0x00ff_ffff, 1.));
    for mask in [None, Some(&opaque)] {
        let plate = resources.glass_plate(&body, &strength, mask).unwrap();
        plate
            .SetSourceParameter(&HSTRING::from("Rim"), &rim.brush)
            .unwrap();
        let brush = plate.cast().unwrap();
        assert_eq!(input(&brush, "Body"), body);
        assert_eq!(input(&brush, "Rim"), rim.brush);
        assert_eq!(
            input(&brush, "Strength"),
            strength.cast::<CompositionBrush>().unwrap()
        );
        if let Some(mask) = mask {
            assert_eq!(&input(&brush, "Mask"), mask);
        }
    }
    assert_ne!(resources.plates[0].get(), resources.plates[1].get());
}

#[test]
#[ignore = "Samples the center of a temporary non-activating window on an interactive desktop"]
fn glass_strength_changes_the_rim_without_fading_the_body_pixels() {
    use std::time::{Duration, Instant};
    use windows::Win32::Graphics::Dwm::DwmFlush;
    use windows_numerics::Vector2;
    use windows_sys::Win32::{
        Graphics::Gdi::{GetDC, GetPixel, ReleaseDC},
        UI::WindowsAndMessaging::{
            HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW,
        },
    };
    let _sta = ComApartment::enter();
    let resources = material_resources().unwrap();
    let compositor = resources.compositor();
    let window = windows_window::Window::new("Glass plate pixels")
        .size(96, 96)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let interop: ICompositorDesktopInterop = compositor.cast().unwrap();
    let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, false).unwrap() };
    let visual = compositor.CreateSpriteVisual().unwrap();
    visual
        .SetRelativeSizeAdjustment(Vector2 { x: 1., y: 1. })
        .unwrap();
    target.SetRoot(&visual).unwrap();
    let body = resources.solid(solid_color(0x00ff_0000, 1.)).unwrap();
    let rim = resources.solid(solid_color(0x0000_00ff, 1.)).unwrap();
    let strength = compositor.CreateColorBrush().unwrap();
    let opaque = resources.opaque_mask().unwrap();
    unsafe {
        assert_ne!(
            SetWindowPos(
                hwnd.0,
                HWND_TOPMOST,
                80,
                80,
                96,
                96,
                SWP_NOACTIVATE | SWP_SHOWWINDOW
            ),
            0
        );
    }
    for mask in [None, Some(&opaque)] {
        let plate = resources.glass_plate(&body.brush, &strength, mask).unwrap();
        plate
            .SetSourceParameter(&HSTRING::from("Rim"), &rim.brush)
            .unwrap();
        visual.SetBrush(&plate).unwrap();
        for alpha in [0, 128, 255] {
            strength
                .SetColor(Color {
                    A: alpha,
                    R: 255,
                    G: 255,
                    B: 255,
                })
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                windows_window::pump();
                let [r, g, b, _] = unsafe {
                    DwmFlush().unwrap();
                    let dc = GetDC(std::ptr::null_mut());
                    let pixel = GetPixel(dc, 128, 128);
                    ReleaseDC(std::ptr::null_mut(), dc);
                    pixel.to_le_bytes()
                };
                let expected = g < 20
                    && match alpha {
                        0 => r > 230 && b < 20,
                        255 => r < 20 && b > 230,
                        _ => {
                            (85..=205).contains(&r) && (85..=205).contains(&b) && r.abs_diff(b) < 15
                        }
                    };
                if expected {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "masked={} rim alpha={alpha} observed RGB {r} {g} {b}",
                    mask.is_some()
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}
