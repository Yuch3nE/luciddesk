use super::*;
use crate::pane::backdrop::{MaterialChange, PaneBackdrop};

use luciddesk_core::Backdrop;

fn solid_desktop(hwnd: HWND, pixel: [u8; 4]) -> Desktop {
    use crate::pane::assets::Pixels;
    use windows::Win32::{Foundation::RECT, UI::Shell::DWPOS_STRETCH};
    let mut bounds = RECT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &raw mut bounds) }
        .unwrap();
    Desktop {
        monitors: vec![Monitor {
            bounds,
            image: 0,
            placement: DWPOS_STRETCH,
        }],
        images: vec![(
            [32., 32.],
            Pixels {
                width: 32,
                height: 32,
                data: pixel.repeat(32 * 32),
            },
        )],
        color: [0.; 3],
    }
}

fn pending_scene() -> Rc<Scene> {
    let scene = Rc::new(Scene::default());
    *scene.loading.lock().unwrap() = Loading::Pending(Vec::new());
    CURRENT.with_borrow_mut(|cache| *cache = Rc::downgrade(&scene));
    scene
}

#[test]
fn static_glass_survives_a_brightness_only_first_paint() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{WS_EX_NOREDIRECTIONBITMAP, WS_POPUP};

    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Shared wallpaper")
        .size(160, 120)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let pane = PaneBackdrop::new_with_opacity(hwnd, 1.).unwrap();
    // The glass pane requested a full decode, but a different pane paints first.
    let scene = Rc::new(Scene::default());
    *scene.loading.lock().unwrap() = prepare(solid_desktop(hwnd, [255; 4]), true);
    CURRENT.with_borrow_mut(|cache| *cache = Rc::downgrade(&scene));
    let mut ink = Refraction::default();
    let mut glass = Refraction::default();
    assert!(
        ink.update(None, hwnd, 160, 120, 0., 1., true, false)
            .unwrap()
            .is_none()
    );
    assert!(ink.sample().is_some());
    let paint = |glass: &mut Refraction| {
        glass
            .update(
                Some(pane.tree.compositor()),
                hwnd,
                160,
                120,
                0.,
                1.,
                true,
                false,
            )
            .unwrap()
    };
    let brush = paint(&mut glass).unwrap();
    assert!(ink.sample().unwrap().same(&glass.sample().unwrap()));

    // Do not reuse the old texture or ink grid just because the replacement
    // wallpaper has the exact same dimensions, image slot and monitor.
    let old = glass.sample().unwrap();
    desktop_changed();
    assert!(CURRENT.with_borrow(Weak::upgrade).is_none());
    let next = pending_scene();
    assert!(paint(&mut glass).is_none());
    assert!(glass.awaiting_frame());
    *next.loading.lock().unwrap() = prepare(solid_desktop(hwnd, [0, 0, 0, 255]), true);
    assert_ne!(brush, paint(&mut glass).unwrap());
    ink.update(None, hwnd, 160, 120, 0., 1., true, false)
        .unwrap();
    let sample = glass.sample().unwrap();
    assert!(sample.same(&ink.sample().unwrap()));
    let rect = [10., 10., 20., 20.];
    assert!(old.panel_grid(rect).iter().all(|rgb| rgb[0] > 0.9));
    assert!(sample.panel_grid(rect).iter().all(|rgb| rgb[0] < 0.1));
}

fn static_wallpaper_only() -> impl Drop {
    use crate::pane::interface_flags::LIVE_REFRACTION;
    // Exercise the static decoder even when a live wallpaper player is running.
    struct RestoreLive(luciddesk_storage::WorkspaceStore, bool);
    impl Drop for RestoreLive {
        fn drop(&mut self) {
            let _ = LIVE_REFRACTION.save(&self.0, self.1);
        }
    }
    let restore = RestoreLive(
        luciddesk_storage::WorkspaceStore::open_in_memory().unwrap(),
        LIVE_REFRACTION.get(),
    );
    LIVE_REFRACTION.save(&restore.0, false).unwrap();
    restore
}

pub(in crate::pane) fn delayed_wallpaper(hwnd: HWND) -> impl FnOnce() {
    // Keep the synthetic monitor outside live players' bounds without
    // changing process-wide refraction flags in parallel tests.
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
        };
        assert_ne!(
            SetWindowPos(
                hwnd.0,
                std::ptr::null_mut(),
                -30000,
                -30000,
                160,
                120,
                SWP_NOACTIVATE | SWP_NOZORDER
            ),
            0
        );
    }
    let scene = pending_scene();
    let desktop = solid_desktop(hwnd, [255; 4]);
    move || *scene.loading.lock().unwrap() = prepare(desktop, true)
}

#[test]
fn cold_glass_waits_for_a_lens_before_submitting_content() {
    use crate::pane::composition::Surface;
    use windows_sys::Win32::UI::WindowsAndMessaging::{WS_EX_NOREDIRECTIONBITMAP, WS_POPUP};

    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Delayed glass")
        .size(160, 120)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let finish = delayed_wallpaper(hwnd);
    let mut surface = Surface::new_pane(hwnd).unwrap();
    surface
        .material(hwnd, luciddesk_core::Backdrop::LiquidGlass)
        .unwrap();
    assert!(surface.try_begin_frame(160, 120).unwrap().is_none());
    assert!(surface.awaiting_first_glass());
    finish();
    BUSY_ONCE.set(true);
    assert!(surface.try_begin_frame(160, 120).unwrap().is_none());
    assert!(!BUSY_ONCE.get());
    assert!(surface.awaiting_first_glass());
    assert!(surface.try_begin_frame(160, 120).unwrap().is_some());
    assert!(!surface.awaiting_first_glass());
}

#[test]
fn live_switch_to_glass_defers_foreground_without_hiding_pane_until_lens_arrives() {
    use crate::pane::composition::Surface;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let _restore = static_wallpaper_only();
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Live glass switch")
        .size(160, 120)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let mut surface = Surface::new_pane(hwnd).unwrap();
    let solid = Backdrop::Solid {
        color: 0x20_20_20,
        opacity: 1.0,
    };
    surface.material(hwnd, solid).unwrap();
    assert!(surface.try_begin_frame(160, 120).unwrap().is_some());
    assert!(!surface.awaiting_first_glass());
    assert!(!surface.awaiting_glass_switch());

    let finish = delayed_wallpaper(hwnd);
    // Enable animations so switching Solid -> LiquidGlass defers until the lens is ready.
    surface.set_animations_for_test(true);
    surface.material(hwnd, Backdrop::LiquidGlass).unwrap();
    assert!(surface.awaiting_glass_switch());
    assert!(!surface.awaiting_first_glass());
    // Must not prematurely paint Liquid Glass foreground over the old Solid backdrop.
    assert!(surface.try_begin_frame(160, 120).unwrap().is_none());
    assert!(surface.awaiting_glass_switch());

    finish();
    assert!(surface.try_begin_frame(160, 120).unwrap().is_some());
    assert!(!surface.awaiting_glass_switch());
}

#[test]
fn software_theme_page_holds_only_requested_scenes() {
    let _restore = static_wallpaper_only();
    let _sta = crate::pane::test_support::apartment();
    crate::pane::native_graphics::configure(luciddesk_core::GraphicsPreferences {
        mode: luciddesk_core::RenderMode::Software,
        ..Default::default()
    });
    let main = warm_for_theme_page();
    let panel = warm_for_theme_page();
    assert!(
        CURRENT.with_borrow(Weak::upgrade).is_none(),
        "a sample alone must not start a decoder"
    );
    let scene = Scene::current(true);
    let weak = Rc::downgrade(&scene);
    drop(scene);
    drop(main);
    assert!(
        weak.upgrade().is_some(),
        "the second Theme page still holds the scene"
    );
    desktop_changed();
    let replacement = Scene::current(true);
    assert!(
        weak.upgrade().is_none(),
        "the old wallpaper should be released after replacement"
    );
    let weak = Rc::downgrade(&replacement);
    drop(replacement);
    assert!(
        weak.upgrade().is_some(),
        "keep the newly requested scene warm"
    );
    drop(panel);
    assert!(
        weak.upgrade().is_none(),
        "closing the last page must release it"
    );
}

#[test]
fn theme_page_warmup_keeps_scene_alive_until_dropped() {
    let _restore = static_wallpaper_only();
    let _sta = crate::pane::test_support::apartment();
    let scene = Rc::new(Scene::default());
    *scene.loading.lock().unwrap() = Loading::Pending(Vec::new());
    CURRENT.with_borrow_mut(|cache| *cache = Rc::downgrade(&scene));

    let warmup = warm_for_theme_page();
    drop(scene);
    assert!(
        CURRENT.with_borrow(Weak::upgrade).is_some(),
        "warmup guard must keep the shared scene alive while on the Theme page"
    );
    drop(warmup);
    assert!(
        CURRENT.with_borrow(Weak::upgrade).is_none(),
        "dropping warmup must release the scene immediately"
    );
}

fn sample_crossfade(before: [u8; 3], next: Backdrop, sample: &impl Fn() -> [u8; 3]) -> [u8; 3] {
    let start = std::time::Instant::now();
    let mut frames = vec![];
    while start.elapsed().as_millis() < 350 {
        let color = sample();
        if frames.last() != Some(&color) {
            frames.push(color);
        }
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    // The synthetic wallpaper has a strong blue channel. It must
    // interpolate in both directions, never jump via the desktop.
    let after = *frames.last().unwrap();
    let (lo, hi) = (before[2].min(after[2]), before[2].max(after[2]));
    assert!(
        hi - lo > 50,
        "test requires contrasting endpoints: {before:?} {after:?}"
    );
    assert!(
        frames
            .iter()
            .filter(|c| c[2] > lo + 8 && c[2] < hi - 8)
            .count()
            >= 2,
        "missing intermediate colors for {next:?}: {frames:?}"
    );
    for pixel in &frames {
        for i in 0..3 {
            let lower = before[i].min(after[i]).saturating_sub(6);
            let upper = before[i].max(after[i]).saturating_add(6);
            assert!(
                (lower..=upper).contains(&pixel[i]),
                "flash for {next:?}: {frames:?}"
            );
        }
    }
    after
}

fn check_wallpaper_replacement(
    pane: &PaneBackdrop,
    hwnd: HWND,
    scene: &Rc<Scene>,
    after: [u8; 3],
    sample: &impl Fn() -> [u8; 3],
) {
    // Replacing the decoder must not detach the last good output.
    let loading = pending_scene();
    assert!(!pane.update_refraction(true, false, 128, 128, 0.).unwrap());
    for _ in 0..8 {
        assert_eq!(sample(), after);
    }
    let green = solid_desktop(hwnd, [32, 255, 32, 255]);
    *loading.loading.lock().unwrap() = prepare(green, true);
    assert!(pane.update_refraction(true, false, 128, 128, 0.).unwrap());
    let start = std::time::Instant::now();
    let mut mixed = false;
    while start.elapsed().as_millis() < 300 {
        let [_, g, b] = sample();
        mixed |= g > 85 && b > 85;
    }
    assert!(mixed, "wallpaper replacement skipped its crossfade");
    assert!(sample()[1] > 150);
    CURRENT.with_borrow_mut(|cache| *cache = Rc::downgrade(scene));
    assert!(pane.update_refraction(true, false, 128, 128, 0.).unwrap());
    let start = std::time::Instant::now();
    while start.elapsed().as_millis() < 300 {
        sample();
    }
    assert_eq!(sample(), after);
}

fn check_reversal(pane: &PaneBackdrop, solid: Backdrop, sample: &impl Fn() -> [u8; 3]) {
    pane.set_material(solid, true, MaterialChange::Preview)
        .unwrap();
    for _ in 0..10 {
        sample();
    }
    let red = sample();
    pane.set_material(Backdrop::LiquidGlass, true, MaterialChange::Refract)
        .unwrap();
    assert!(pane.update_refraction(true, false, 128, 128, 0.).unwrap());
    let start = std::time::Instant::now();
    let mut turning = sample();
    while start.elapsed().as_millis() < 48 {
        turning = sample();
    }
    pane.set_material(solid, true, MaterialChange::Apply)
        .unwrap();
    let mut reverse = Vec::new();
    while start.elapsed().as_millis() < 350 {
        reverse.push(sample());
    }
    assert!(
        turning[2] > red[2] && turning[2] < 160,
        "turning={turning:?}"
    );
    assert!(
        reverse
            .iter()
            .all(|rgb| rgb[2] <= turning[2].saturating_add(30)),
        "jump on reversal: {turning:?} -> {reverse:?}"
    );
    assert_eq!(reverse.last(), Some(&red));
}

#[test]
#[ignore = "Samples a small visible test window on an interactive desktop"]
fn glass_crossfade_keeps_the_background_visible_on_screen() {
    use crate::pane::test_support::{composed_rgb, show_sample_window};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    let _restore = static_wallpaper_only();
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Glass crossfade")
        .size(128, 128)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let pane = PaneBackdrop::new_with_opacity(hwnd, 1.0).unwrap();
    pane.set_animations_for_test(true);
    let solid = Backdrop::Solid {
        color: 0xe0_30_30,
        opacity: 1.0,
    };
    pane.set_material(solid, true, MaterialChange::Apply)
        .unwrap();
    let center = [144, 144];
    show_sample_window(hwnd, center, 128);
    let sample = || composed_rgb(hwnd, center);
    let scene = pending_scene();
    let desktop = solid_desktop(hwnd, [255, 72, 32, 255]);
    let mut delayed = Some(prepare(desktop, true));
    for material in [solid, Backdrop::Acrylic, Backdrop::Mica, Backdrop::MicaAlt] {
        pane.set_material(material, true, MaterialChange::Preview)
            .unwrap();
        for _ in 0..12 {
            sample();
        }
        for next in [Backdrop::LiquidGlass, material] {
            let before = sample();
            if next == Backdrop::LiquidGlass {
                pane.set_material(next, true, MaterialChange::Refract)
                    .unwrap();
                if let Some(ready) = delayed.take() {
                    assert!(!pane.update_refraction(true, false, 128, 128, 0.).unwrap());
                    for _ in 0..4 {
                        assert_eq!(sample(), before);
                    }
                    *scene.loading.lock().unwrap() = ready;
                }
                assert!(pane.update_refraction(true, false, 128, 128, 0.).unwrap());
            } else {
                pane.set_material(next, true, MaterialChange::Apply)
                    .unwrap();
            }
            let after = sample_crossfade(before, next, &sample);
            if material == solid && next == Backdrop::LiquidGlass {
                check_wallpaper_replacement(&pane, hwnd, &scene, after, &sample);
            }
        }
    }
    check_reversal(&pane, solid, &sample);
}

#[test]
#[ignore = "Requires a static Windows wallpaper on the primary monitor"]
fn current_wallpaper_reaches_the_glass_brush() {
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    let _restore = static_wallpaper_only();
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Static wallpaper test")
        .size(160, 120)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    unsafe {
        SetWindowPos(
            hwnd.0,
            std::ptr::null_mut(),
            64,
            64,
            160,
            120,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    let mut pane = PaneBackdrop::new_with_opacity(hwnd, 1.).unwrap();
    pane.set_material(
        luciddesk_core::Backdrop::LiquidGlass,
        true,
        MaterialChange::Apply,
    )
    .unwrap();
    pane.round_corners(160, 120, 16.).unwrap();
    let start = Instant::now();
    while !pane.update_refraction(true, true, 160, 120, 16.).unwrap() {
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "no usable wallpaper"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(pane.update_refraction(true, true, 240, 150, 20.).unwrap());
    assert!(pane.glass_sample().is_some());
    let glass = luciddesk_core::Backdrop::LiquidGlass;
    assert_eq!(pane.ink_material(glass, true), glass);
    let start = Instant::now();
    loop {
        assert!(!pane.update_refraction(false, true, 240, 150, 20.).unwrap());
        if pane.glass_sample().is_some() {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "missing brightness without refraction"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(matches!(pane.ink_material(glass, true),
        luciddesk_core::Backdrop::Solid { opacity, .. } if (opacity - 0.28).abs() < 1. / 255.));
    assert!(!pane.update_refraction(false, false, 240, 150, 20.).unwrap());
    assert!(pane.glass_sample().is_none());
    assert!(pane.has_glass());
    assert!(!pane.has_host_backdrop());
}
