use super::*;
use crate::materials::MaterialHost;

#[test]
fn reversing_twice_preserves_the_intermediate_mix() {
    // At curve parameter 0.5, x is elapsed time and y is exactly 0.5.
    let halfway = 0.375 * EASE_X + 0.125;
    assert!((reverse_weight(0.0, halfway) - 0.5).abs() < 0.001);
    let back = reverse_weight(0.5, halfway);
    assert!((back - 0.25).abs() < 0.001);
    assert!((reverse_weight(back, 0.0) - 0.75).abs() < 0.001);
    assert_eq!(reverse_weight(back, 1.0), 0.0);
}

#[test]
fn refracted_glass_keeps_a_backing_until_the_fade_finishes() {
    let _sta = crate::composition::ComApartment::enter();
    for masked in [false, true] {
        check_glass_backing(masked);
    }
}

fn check_glass_backing(masked: bool) {
    use crate::materials::glass::{GlassPlate, GlassStyle};
    use windows::UI::Composition::{CompositionEffectBrush, CompositionMaskBrush};

    let resources = crate::composition::material_resources().unwrap();
    let compositor = resources.compositor();
    let visual = compositor.CreateSpriteVisual().unwrap();
    let children = visual.Children().unwrap();
    let transition = MaterialTransition::new(Rc::clone(&resources), &visual, masked).unwrap();
    let solid = Backdrop::Solid {
        color: 0x20_20_20,
        opacity: 1.,
    };
    let base = resources.solid(solid_color(0x20_20_20, 1.)).unwrap();
    let mut plate = GlassPlate::new(
        Rc::clone(&resources),
        GlassStyle {
            strength: 50,
            dark: true,
            veil: None,
        },
        [160, 96],
        8.,
        1.,
        masked,
    )
    .unwrap();
    // A submitted swap chain can still have no composited pixels on its first frame.
    let empty = compositor.CreateSurfaceBrush().unwrap().cast().unwrap();
    plate.set_source(Some(&empty)).unwrap();
    let glass = Background::plain(plate.brush().clone());
    let replace = |bg: Background, kind| {
        transition
            .replace(bg, kind, true, None, |e| panic!("{e}"))
            .unwrap();
    };
    replace(base.clone(), solid);
    replace(glass.clone(), Backdrop::LiquidGlass);
    assert_eq!(visual.Brush().unwrap(), base.brush);
    assert_eq!(children.Count().unwrap(), 1);

    // Resizing updates both layers, including the downlevel effect's internal mask.
    let mut rounded = crate::composition::RoundedMask::default();
    rounded.update(compositor, 160, 96, 12.).unwrap();
    let mask = rounded.mask_brush().unwrap();
    transition.apply_mask(Some(mask.clone())).unwrap();
    let backing: CompositionMaskBrush = visual.Brush().unwrap().cast().unwrap();
    assert_eq!(backing.Mask().unwrap(), mask);
    let child = transition
        .lock_state()
        .active
        .as_ref()
        .unwrap()
        .overlay
        .as_ref()
        .unwrap()
        .visual()
        .Brush()
        .unwrap();
    if masked {
        let effect: CompositionEffectBrush = child.cast().unwrap();
        assert_eq!(
            effect.GetSourceParameter(&HSTRING::from("Mask")).unwrap(),
            mask
        );
    } else {
        let wrapper: CompositionMaskBrush = child.cast().unwrap();
        assert_eq!(wrapper.Mask().unwrap(), mask);
    }
    transition.apply_mask(None).unwrap();

    // A failed reversal must keep the original overlay, without leaking a second.
    transition.lock_state().fail_brush_installs = 2;
    assert!(
        transition
            .replace(base.clone(), solid, true, None, |_| {})
            .is_err()
    );
    assert_eq!(transition.target_brush().unwrap(), glass.brush);
    assert_eq!(children.Count().unwrap(), 1);
    replace(base.clone(), solid);
    assert_eq!(visual.Brush().unwrap(), base.brush);
    assert_eq!(children.Count().unwrap(), 1);
    transition.settle().unwrap();
    assert_eq!(children.Count().unwrap(), 0);
    replace(glass.clone(), Backdrop::LiquidGlass);
    transition.settle().unwrap();
    assert_eq!(visual.Brush().unwrap(), glass.brush);
    assert_eq!(children.Count().unwrap(), 0);
    replace(base.clone(), solid);
    transition.clear().unwrap();
    assert_eq!(children.Count().unwrap(), 0);

    // A plate can revert to a translucent tint without changing brush identity.
    replace(glass, Backdrop::LiquidGlass);
    plate.set_source(None).unwrap();
    replace(base, solid);
    assert!(transition.is_running());
    assert_eq!(children.Count().unwrap(), 0);
}

#[test]
fn failed_background_install_keeps_the_previous_fade_live() {
    use windows::Win32::{Foundation::HWND, System::WinRT::Composition::ICompositorDesktopInterop};
    let _sta = crate::composition::ComApartment::enter();
    let window = windows_window::Window::new("Material transition failure")
        .size(96, 64)
        .style(windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP)
        .ex_style(windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let resources = crate::composition::material_resources().unwrap();
    let compositor = resources.compositor();
    let interop: ICompositorDesktopInterop = compositor.cast().unwrap();
    let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, false).unwrap() };
    let visual = compositor.CreateSpriteVisual().unwrap();
    visual
        .SetRelativeSizeAdjustment(Vector2 { x: 1., y: 1. })
        .unwrap();
    target.SetRoot(&visual).unwrap();
    let host = MaterialHost::new(hwnd, Rc::clone(&resources));
    let transition = MaterialTransition::new(Rc::clone(&resources), &visual, false).unwrap();
    let acrylic = || host.tinted(Backdrop::Acrylic, true, false, false).unwrap();
    transition
        .replace(acrylic(), Backdrop::Acrylic, true, None, |_| panic!())
        .unwrap();
    let solid = Backdrop::Solid {
        color: 0x0012_3456,
        opacity: 1.0,
    };
    let color = solid_color(0x0012_3456, 1.);
    transition
        .replace(
            resources.solid(color).unwrap(),
            solid,
            true,
            None,
            |_| panic!(),
        )
        .unwrap();
    let fade = visual.Brush().unwrap();
    assert!(host.has_host_backdrop());

    transition.lock_state().fail_brush_installs = 2;
    assert!(
        transition
            .replace(acrylic(), Backdrop::Acrylic, true, None, |_| {})
            .is_err()
    );
    assert_eq!(visual.Brush().unwrap(), fade);
    transition.lock_state().fail_brush_installs = 1;
    assert!(transition.preview_solid(0x0012_3456, 1.).is_err());
    assert_eq!(visual.Brush().unwrap(), fade);
    assert_eq!(transition.target_material(), Some(solid));

    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while host.has_host_backdrop() && Instant::now() < deadline {
        windows_window::pump();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!host.has_host_backdrop());
    let brush: CompositionColorBrush = visual.Brush().unwrap().cast().unwrap();
    assert_eq!(brush.Color().unwrap(), color);
}

#[test]
fn a_failed_masked_switch_keeps_the_old_mask_and_can_retry_directly() {
    use crate::materials::material_colors;
    let _sta = crate::composition::ComApartment::enter();
    let resources = crate::composition::material_resources().unwrap();
    let visual = resources.compositor().CreateSpriteVisual().unwrap();
    let mut rounded = crate::composition::RoundedMask::default();
    rounded
        .update(resources.compositor(), 160, 96, 12.)
        .unwrap();
    let mask = rounded.mask_brush().unwrap();
    let transition = MaterialTransition::new(Rc::clone(&resources), &visual, true).unwrap();
    let opaque = resources.opaque_mask().unwrap();
    transition.apply_mask(Some(mask.clone())).unwrap();
    let (base, tint) = material_colors(Backdrop::Acrylic, true);
    let old = resources
        .tinted_brush(&opaque, base, tint, Some(&opaque))
        .unwrap();
    transition
        .replace(
            Background::plain(old.clone()),
            Backdrop::Acrylic,
            false,
            None,
            |_| panic!(),
        )
        .unwrap();
    let effect: windows::UI::Composition::CompositionEffectBrush = old.cast().unwrap();
    let next = Backdrop::Solid {
        color: 0x0012_3456,
        opacity: 1.,
    };
    let solid = resources.solid(solid_color(0x0012_3456, 1.)).unwrap();
    transition.lock_state().fail_brush_installs = 2;
    assert!(
        transition
            .replace(solid.clone(), next, true, None, |_| {})
            .is_err()
    );
    assert_eq!(transition.target_brush().unwrap(), old);
    assert_eq!(visual.Brush().unwrap(), old);
    assert_eq!(
        effect.GetSourceParameter(&HSTRING::from("Mask")).unwrap(),
        mask
    );

    transition.lock_state().fail_brush_installs = 1;
    let mut recovered = false;
    transition
        .replace(solid.clone(), next, true, None, |_| recovered = true)
        .unwrap();
    assert!(recovered);
    assert!(!transition.is_running());
    assert_eq!(transition.target_brush().unwrap(), solid.brush);
    let wrapper: windows::UI::Composition::CompositionMaskBrush =
        visual.Brush().unwrap().cast().unwrap();
    assert_eq!(wrapper.Mask().unwrap(), mask);
    assert_eq!(wrapper.Source().unwrap(), solid.brush);
}
