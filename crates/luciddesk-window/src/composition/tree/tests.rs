use super::*;
use crate::{
    composition::{ComApartment, gpu_device},
    materials::MaterialHost,
};
use luciddesk_core::Backdrop;
use windows::UI::Composition::{CompositionMaskBrush, CompositionStretch, CompositionSurfaceBrush};
use windows_sys::Win32::UI::WindowsAndMessaging::{WS_EX_NOREDIRECTIONBITMAP, WS_POPUP};

fn host() -> windows_window::Window {
    windows_window::Window::new("Visual tree")
        .size(160, 100)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap()
}

#[test]
fn content_stays_at_native_size_and_origin_while_the_window_resizes() {
    let _sta = ComApartment::enter();
    let window = host();
    let mut tree = VisualTree::new(HWND(window.hwnd().cast()), 1., true, false).unwrap();
    let swap = gpu_device().unwrap().create_swap_chain(96, 64).unwrap();
    tree.attach_content(&swap).unwrap();
    assert!(tree.attach_content(&swap).is_err());
    let brush: CompositionSurfaceBrush = tree.content().unwrap().Brush().unwrap().cast().unwrap();
    assert_eq!(brush.Stretch().unwrap(), CompositionStretch::None);
    assert_eq!(brush.HorizontalAlignmentRatio().unwrap(), 0.0);
    assert_eq!(brush.VerticalAlignmentRatio().unwrap(), 0.0);
}

#[test]
fn overlays_share_the_corner_mask_and_detach_releases_surface_brushes() {
    let _sta = ComApartment::enter();
    let window = host();
    let mut tree = VisualTree::new(HWND(window.hwnd().cast()), 0.5, true, false).unwrap();
    let swap = gpu_device().unwrap().create_swap_chain(160, 100).unwrap();
    tree.round_corners(160, 100, 8., |e| panic!("{e}")).unwrap();
    tree.attach_content(&swap).unwrap();
    let overlay = tree
        .add_overlay(&gpu_device().unwrap().create_swap_chain(160, 100).unwrap())
        .unwrap();
    let mask = tree.rounded_mask().unwrap().mask_brush().unwrap();
    for visual in [tree.content().unwrap(), &overlay] {
        let wrapped: CompositionMaskBrush = visual.Brush().unwrap().cast().unwrap();
        assert_eq!(wrapped.Mask().unwrap(), mask);
    }
    assert_eq!(overlay.Opacity().unwrap(), 0.);
    tree.remove_overlay(&overlay).unwrap();
    tree.opacity(0.75).unwrap();
    assert_eq!(tree.root().Opacity().unwrap(), 0.75);
    tree.detach().unwrap();
    assert!(tree.target.Root().is_err());
    assert!(tree.content().unwrap().Brush().is_err());
}

#[test]
fn geometric_clip_fallback_rounds_acrylic_without_mask_brush() {
    let _sta = ComApartment::enter();
    let window = host();
    let hwnd = HWND(window.hwnd().cast());
    let mut tree = VisualTree::new(hwnd, 1., true, false).unwrap();
    let swap = gpu_device().unwrap().create_swap_chain(160, 100).unwrap();
    tree.attach_content(&swap).unwrap();
    let material = MaterialHost::new(hwnd, tree.resources().clone())
        .tinted(Backdrop::Acrylic, true, false, false)
        .unwrap();
    tree.transition()
        .replace(material, Backdrop::Acrylic, false, None, |e| panic!("{e}"))
        .unwrap();
    tree.round_corners(160, 100, 8., |e| panic!("{e}")).unwrap();
    tree.reveal(160, 100, &(34..66)).unwrap();
    tree.fail_next_mask = true;
    let mut fallback = false;
    tree.round_corners(160, 100, 12., |_| fallback = true)
        .unwrap();
    assert!(fallback);
    assert!(tree.rounded_mask().is_none());
    assert_eq!(tree.bounds(), Some((160, 100, 12.)));
    assert!(
        tree.content()
            .unwrap()
            .Brush()
            .unwrap()
            .cast::<CompositionMaskBrush>()
            .is_err()
    );
    let corners = tree.root.Clip().unwrap();
    for (rows, offset, height) in [(0..75, 0., 75.), (25..100, 25., 75.), (14..82, 14., 68.)] {
        tree.reveal(160, 100, &rows).unwrap();
        let clip = tree
            .backdrop
            .Clip()
            .unwrap()
            .cast::<windows::UI::Composition::CompositionGeometricClip>()
            .unwrap();
        let band = clip
            .Geometry()
            .unwrap()
            .cast::<windows::UI::Composition::CompositionRoundedRectangleGeometry>()
            .unwrap();
        assert_eq!(band.Size().unwrap().y, height);
        assert_eq!(band.Offset().unwrap().y, offset);
        tree.reveal(160, 100, &(0..100)).unwrap();
        assert!(tree.backdrop.Clip().is_err());
        assert_eq!(tree.root.Clip().unwrap(), corners);
    }
    assert!(
        tree.backdrop
            .Brush()
            .unwrap()
            .cast::<CompositionMaskBrush>()
            .is_err()
    );
    tree.round_corners(240, 140, 0., |e| panic!("{e}")).unwrap();
    assert_eq!(tree.bounds(), Some((240, 140, 0.)));
}
