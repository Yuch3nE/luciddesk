//! One shared wallpaper per UI graphics lifetime. Loading and failures leave
//! the clear plate in place. A panel owns only its local output surface.
use crate::pane::{render_trace, window::common};
use shader::{Output, Pipeline};
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::{Rc, Weak},
    sync::{Arc, Mutex},
};
use wallpaper::{Desktop, Monitor};
use windows::{
    UI::Composition::{CompositionBrush, Compositor},
    Win32::{
        Foundation::{E_FAIL, HWND},
        Graphics::Direct3D11::ID3D11ShaderResourceView,
    },
    core::Result,
};

mod brightness;
pub(in crate::pane) use brightness::{LabelInk, Sample};
mod capture;
mod sources;
pub(in crate::pane) use capture::{FRAME, WATCH};
mod shader;
mod wallpaper;
pub(in crate::pane) use wallpaper::primary_is_dark;

thread_local! {
    static CLEAR: RefCell<Weak<Scene>> = const {RefCell::new(Weak::new())};
    static CURRENT: RefCell<Weak<Scene>> = const {RefCell::new(Weak::new())};
    static THEME: RefCell<Weak<GlassWarmup>> = const {RefCell::new(Weak::new())};
}

pub(in crate::pane) fn invalidate_wallpaper() {
    capture::release_retired();
    desktop_changed();
}

/// A desktop notification only expires lookups. Closing capture sessions
/// can pump COM callbacks, so leave that to their usual retirement path.
pub(in crate::pane) fn desktop_changed() {
    sources::invalidate();
    CURRENT.with_borrow_mut(|cache| *cache = Weak::new());
    CLEAR.with_borrow_mut(|cache| *cache = Weak::new());
}

/// Keep a scene across material switches until the last Theme page closes.
#[derive(Default)]
pub(in crate::pane) struct GlassWarmup {
    scene: Cell<Option<Rc<Scene>>>,
}

pub(in crate::pane) fn warm_for_theme_page() -> Rc<GlassWarmup> {
    if !crate::pane::interface_flags::WALLPAPER_REFRACTION.get() {
        return Rc::default();
    }
    if luciddesk_window::composition::windows_before_11() {
        // A speculative IDesktopWallpaper query starts long-lived COM work
        // on Win10. The sample image in Settings is self-contained, so keep
        // only a scene requested by a real pane.
        if let Some(shared) = THEME.with_borrow(Weak::upgrade) {
            return shared;
        }
        let warmup = Rc::new(GlassWarmup { scene: Cell::new(CURRENT.with_borrow(Weak::upgrade)) });
        THEME.with_borrow_mut(|slot| *slot = Rc::downgrade(&warmup));
        warmup
    } else {
        Rc::new(GlassWarmup { scene: Cell::new(Some(Scene::current(true))) })
    }
}

#[derive(Default)]
enum Loading {
    #[default]
    Empty,
    Pending(Vec<usize>),
    Ready {
        desktop: Desktop,
        grids: Vec<Arc<brightness::Grid>>,
        refract: bool,
    },
}

#[derive(Default)]
struct Scene {
    loading: Arc<Mutex<Loading>>,
    renderer: OnceCell<Option<Renderer>>,
}

struct Renderer {
    shader: Option<Rc<Pipeline>>,
    images: Vec<([f32; 2], f32, Option<ID3D11ShaderResourceView>)>,
    grids: Vec<Arc<brightness::Grid>>,
    monitors: Vec<Monitor>,
    color: [f32; 3],
}

impl Renderer {
    fn new(desktop: Desktop, grids: Vec<Arc<brightness::Grid>>, refract: bool) -> Result<Self> {
        let shader = refract.then(Pipeline::shared).transpose()?;
        let images = desktop
            .images
            .into_iter()
            .map(|(original, pixels)| {
                Ok((
                    original,
                    pixels.width as f32,
                    shader.as_ref().map(|s| s.upload(&pixels)).transpose()?,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        // Release the temporary WIC/Vec<u8> decode heap pages once quiet.
        crate::pane::menu_idle::request_trim();
        Ok(Self {
            shader,
            images,
            grids,
            monitors: desktop.monitors,
            color: desktop.color,
        })
    }
}

fn prepare(mut desktop: Desktop, refract: bool) -> Loading {
    let grids = desktop
        .images
        .iter_mut()
        .map(|(_, pixels)| {
            let grid = brightness::Grid::still(pixels);
            if !refract {
                pixels.data = Vec::new();
            }
            grid
        })
        .collect();
    Loading::Ready { desktop, grids, refract }
}

impl Scene {
    fn current(refract: bool) -> Rc<Self> {
        // Brightness readers can share a refraction scene even while it is loading.
        if !refract
            && let Some(shared) = CURRENT.with_borrow(Weak::upgrade)
        {
            return shared;
        }
        let cache = if refract { &CURRENT } else { &CLEAR };
        cache.with_borrow_mut(|cache| {
            if let Some(scene) = cache.upgrade() {
                return scene;
            }
            let scene = Rc::new(Scene::default());
            *cache = Rc::downgrade(&scene);
            if refract && let Some(warmup) = THEME.with_borrow(Weak::upgrade) {
                // A wallpaper change invalidates CURRENT even with Theme open.
                // Replace its old scene when a pane requests the new one.
                warmup.scene.set(Some(scene.clone()));
            }
            let weak = Arc::downgrade(&scene.loading);
            *scene.loading.lock().unwrap() = Loading::Pending(Vec::new());
            let job = std::thread::Builder::new()
                .name("glass-wallpaper".into())
                .spawn(move || {
                    let desktop = wallpaper::load();
                    let Some(state) = weak.upgrade() else { return };
                    let next = match desktop {
                        Ok(data) if !data.images.is_empty() => prepare(data, refract),
                        _ => Loading::Empty,
                    };
                    let previous = std::mem::replace(&mut *state.lock().unwrap(), next);
                    if let Loading::Pending(waiting) = previous {
                        for hwnd in waiting {
                            common::invalidate(hwnd as _);
                        }
                    }
                });
            if job.is_err() {
                *scene.loading.lock().unwrap() = Loading::Empty;
            }
            scene
        })
    }

    fn get(&self, hwnd: HWND) -> Option<&Renderer> {
        if let Some(cached) = self.renderer.get() {
            return cached.as_ref();
        }
        let mut state = self.loading.lock().unwrap();
        match &mut *state {
            Loading::Pending(waiting) => {
                let window = hwnd.0 as usize;
                if !waiting.contains(&window) {
                    waiting.push(window);
                }
                return None;
            }
            Loading::Empty => return None,
            Loading::Ready { .. } => {}
        }
        // The decode request determines which resources the shared renderer needs.
        // A brightness-only reader may be the first to paint after decoding.
        let Loading::Ready { desktop, grids, refract } = std::mem::take(&mut *state) else {
            unreachable!()
        };
        drop(state);
        self.renderer
            .get_or_init(|| {
                Renderer::new(desktop, grids, refract)
                    .inspect_err(|error| {
                        render_trace(format_args!("wallpaper glass unavailable: {error}"));
                    })
                    .ok()
            })
            .as_ref()
    }
}

#[derive(Default)]
pub(in crate::pane) struct Refraction {
    sample: Option<Sample>,
    live: Option<capture::Live>,
    scene: Option<Rc<Scene>>,
    output: Option<Output>,
    failed: bool,
}

impl Refraction {
    // Called only when update returned no brush. A ready decode may have
    // completed between registering for the repaint and this check.
    pub(super) fn awaiting_frame(&self) -> bool {
        !self.failed && (self.output.is_some()
            || self.live.as_ref().is_some_and(capture::Live::has_stream)
            || self.scene.as_ref().is_some_and(|scene| {
                scene.renderer.get().is_none()
                    && !matches!(*scene.loading.lock().unwrap(), Loading::Empty)
            }))
    }

    pub(in crate::pane) fn sample(&self) -> Option<Sample> {
        self.live
            .as_ref()
            .and_then(capture::Live::sample)
            .or_else(|| self.sample.clone())
    }

    pub(super) fn disable_until_reload(&mut self) {
        self.output = None;
        self.failed = true;
    }

    /// With no compositor, only collect the brightness sample for panel content.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::pane) fn update(
        &mut self,
        compositor: Option<&Compositor>,
        hwnd: HWND,
        w: u32,
        h: u32,
        radius: f32,
        optics: f32,
        dark: bool,
        allow_live: bool,
    ) -> Result<Option<CompositionBrush>> {
        let refract = compositor.is_some();
        let theme_tint = if dark { -1.0 } else { 1.0 };
        self.sample = None;
        let mut origin = windows_sys::Win32::Foundation::POINT::default();
        if unsafe { windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd.0, &raw mut origin) }
            == 0
        {
            return Err(E_FAIL.into());
        }
        let (x, y) = (origin.x, origin.y);
        if allow_live && crate::pane::interface_flags::LIVE_REFRACTION.get() {
            let live = self.live.get_or_insert_with(|| capture::Live::new(hwnd));
            let brush = live.update(compositor, [x, y], [w, h], radius, optics, theme_tint);
            if brush.is_some() || live.has_stream() {
                self.scene = None;
                self.output = None;
                return Ok(brush);
            }
            // No live wallpaper player is running on this monitor: fall back to
            // static wallpaper refraction if enabled (or auto-ink sampling when
            // `compositor` is None), while keeping `self.live` ready to attach.
            if refract && !crate::pane::interface_flags::WALLPAPER_REFRACTION.get() {
                self.scene = None;
                self.output = None;
                return Ok(None);
            }
        } else {
            self.live = None;
        }
        let scene = Scene::current(refract);
        if self
            .scene
            .as_ref()
            .is_none_or(|previous| !Rc::ptr_eq(previous, &scene))
        {
            self.output = None;
            self.scene = Some(scene.clone());
            self.failed = false;
        }
        if self.failed {
            return Ok(None);
        }
        let Some(renderer) = scene.get(hwnd) else {
            return Ok(None);
        };
        let Some(layout) = wallpaper::layout(&renderer.monitors, [x, y], [w, h], |i| {
            renderer.images[i].0
        }) else {
            self.output = None;
            return Ok(None);
        };
        let (_, texels, image) = &renderer.images[layout.image];
        let mapping = layout.mapping;
        let scale = common::scale(hwnd.0);
        let [r, g, b] = renderer.color;
        let params = [
            [w as f32, h as f32, radius, scale],
            mapping,
            [r, g, b, if layout.tile { 1. } else { 0. }],
            [(texels / mapping[2]).log2(), optics, theme_tint, 0.],
        ];
        let mut sample = Sample::new(renderer.grids[layout.image].clone(), &params);
        sample.regions = layout.regions.clone();
        self.sample = Some(sample);
        let (Some(compositor), Some(shader), Some(image)) = (compositor, &renderer.shader, image)
        else {
            return Ok(None);
        };
        if self.output.is_none() {
            self.output = Some(Output::new(compositor, hwnd, w, h)?);
        }
        let output = self.output.as_mut().unwrap();
        output.update(shader, layout.image, image, params, layout.regions)
    }
}

#[test]
fn static_glass_survives_a_brightness_only_first_paint() {
    use crate::pane::assets::Pixels;
    use windows::Win32::{Foundation::RECT, UI::Shell::DWPOS_STRETCH};
    use windows_sys::Win32::UI::WindowsAndMessaging::{WS_EX_NOREDIRECTIONBITMAP, WS_POPUP};

    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Shared wallpaper")
        .size(160, 120)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP)
        .create()
        .unwrap();
    let hwnd = HWND(window.hwnd().cast());
    let pane = super::Acrylic::new_with_opacity(hwnd, 1.).unwrap();
    let mut bounds = RECT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut bounds) }.unwrap();
    let desktop = |pixel: [u8; 4]| Desktop {
        monitors: vec![Monitor { bounds, image: 0, placement: DWPOS_STRETCH }],
        images: vec![([32., 32.], Pixels { width: 32, height: 32, data: pixel.repeat(32 * 32) })],
        color: [0.; 3],
    };
    // The glass pane requested a full decode, but a different pane paints first.
    let scene = Rc::new(Scene::default());
    *scene.loading.lock().unwrap() = prepare(desktop([255; 4]), true);
    CURRENT.with_borrow_mut(|cache| *cache = Rc::downgrade(&scene));
    let mut ink = Refraction::default();
    let mut glass = Refraction::default();
    assert!(ink.update(None, hwnd, 160, 120, 0., 1., true, false).unwrap().is_none());
    assert!(ink.sample().is_some());
    let paint = |glass: &mut Refraction| {
        glass.update(Some(&pane.runtime.compositor), hwnd, 160, 120, 0., 1., true, false).unwrap()
    };
    let brush = paint(&mut glass).unwrap();
    assert!(ink.sample().unwrap().same(&glass.sample().unwrap()));

    // Do not reuse the old texture or ink grid just because the replacement
    // wallpaper has the exact same dimensions, image slot and monitor.
    let old = glass.sample().unwrap();
    desktop_changed();
    assert!(CURRENT.with_borrow(Weak::upgrade).is_none());
    let next = Rc::new(Scene::default());
    *next.loading.lock().unwrap() = Loading::Pending(Vec::new());
    CURRENT.with_borrow_mut(|cache| *cache = Rc::downgrade(&next));
    assert!(paint(&mut glass).is_none());
    assert!(glass.awaiting_frame());
    *next.loading.lock().unwrap() = prepare(desktop([0, 0, 0, 255]), true);
    assert_ne!(brush, paint(&mut glass).unwrap());
    ink.update(None, hwnd, 160, 120, 0., 1., true, false).unwrap();
    let sample = glass.sample().unwrap();
    assert!(sample.same(&ink.sample().unwrap()));
    let rect = [10., 10., 20., 20.];
    assert!(old.panel_grid(rect).iter().all(|rgb| rgb[0] > 0.9));
    assert!(sample.panel_grid(rect).iter().all(|rgb| rgb[0] < 0.1));
}

#[cfg(test)]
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

#[cfg(test)]
pub(in crate::pane) fn delayed_wallpaper(hwnd: HWND) -> impl FnOnce() {
    use crate::pane::assets::Pixels;
    use windows::Win32::{Foundation::RECT, UI::Shell::DWPOS_STRETCH};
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
    let mut bounds = RECT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut bounds) }.unwrap();
    let scene = Rc::new(Scene::default());
    *scene.loading.lock().unwrap() = Loading::Pending(Vec::new());
    CURRENT.with_borrow_mut(|cache| *cache = Rc::downgrade(&scene));
    let desktop = Desktop {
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
                data: vec![255; 32 * 32 * 4],
            },
        )],
        color: [0.; 3],
    };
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
    shader::BUSY_ONCE.set(true);
    assert!(surface.try_begin_frame(160, 120).unwrap().is_none());
    assert!(!shader::BUSY_ONCE.get());
    assert!(surface.awaiting_first_glass());
    assert!(surface.try_begin_frame(160, 120).unwrap().is_some());
    assert!(!surface.awaiting_first_glass());
}

#[test]
fn live_switch_to_glass_defers_foreground_without_hiding_pane_until_lens_arrives() {
    use crate::pane::composition::Surface;
    use luciddesk_core::Backdrop;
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
        color: 0x202020,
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
fn theme_page_on_windows_10_holds_only_requested_scenes() {
    if !luciddesk_window::composition::windows_before_11() { return; }
    let _restore = static_wallpaper_only();
    let _sta = crate::pane::test_support::apartment();
    let main = warm_for_theme_page();
    let panel = warm_for_theme_page();
    assert!(CURRENT.with_borrow(Weak::upgrade).is_none(), "a sample alone must not start a decoder");
    let scene = Scene::current(true);
    let weak = Rc::downgrade(&scene);
    drop(scene);
    drop(main);
    assert!(weak.upgrade().is_some(), "the second Theme page still holds the scene");
    desktop_changed();
    let replacement = Scene::current(true);
    assert!(weak.upgrade().is_none(), "the old wallpaper should be released after replacement");
    let weak = Rc::downgrade(&replacement);
    drop(replacement);
    assert!(weak.upgrade().is_some(), "keep the newly requested scene warm");
    drop(panel);
    assert!(weak.upgrade().is_none(), "closing the last page must release it");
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

#[test]
#[ignore = "Samples a small visible test window on an interactive desktop"]
fn glass_crossfade_keeps_the_background_visible_on_screen() {
    use super::{Acrylic, MaterialChange};
    use crate::pane::assets::Pixels;
    use luciddesk_core::Backdrop;
    use windows::Win32::{Foundation::RECT, UI::Shell::DWPOS_STRETCH};
    use windows_sys::Win32::{
        Graphics::Gdi::{GetDC, GetPixel, ReleaseDC},
        UI::WindowsAndMessaging::*,
    };
    let _restore = static_wallpaper_only();
    let _sta = crate::pane::test_support::apartment();
    let window = windows_window::Window::new("Glass crossfade")
        .size(128, 128)
        .style(WS_POPUP)
        .ex_style(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
        .create().unwrap();
    let hwnd = window.hwnd().cast();
    let pane = Acrylic::new_with_opacity(HWND(hwnd), 1.0).unwrap();
    pane.animations_override.set(Some(true));
    let solid = Backdrop::Solid { color: 0xe03030, opacity: 1.0 };
    pane.set_material(solid, true, MaterialChange::Apply).unwrap();
    unsafe {
        assert_ne!(SetWindowPos(hwnd, HWND_TOPMOST, 80, 80, 128, 128, SWP_NOACTIVATE | SWP_SHOWWINDOW), 0);
    }
    let sample = || {
        windows_window::pump();
        unsafe {
            windows::Win32::Graphics::Dwm::DwmFlush().unwrap();
            let dc = GetDC(std::ptr::null_mut());
            let pixel = GetPixel(dc, 144, 144);
            ReleaseDC(std::ptr::null_mut(), dc);
            assert_ne!(pixel, 0xffff_ffff);
            let [r, g, b, _] = pixel.to_le_bytes();
            [r, g, b]
        }
    };
    let mut bounds = RECT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(HWND(hwnd), &mut bounds) }.unwrap();
    let scene = Rc::new(Scene::default());
    *scene.loading.lock().unwrap() = Loading::Pending(Vec::new());
    CURRENT.with_borrow_mut(|cache| *cache = Rc::downgrade(&scene));
    let desktop = Desktop {
        monitors: vec![Monitor { bounds, image: 0, placement: DWPOS_STRETCH }],
        images: vec![([32., 32.], Pixels { width: 32, height: 32, data: [255, 72, 32, 255].repeat(32 * 32) })],
        color: [0.; 3],
    };
    let mut delayed = Some(prepare(desktop, true));
    for material in [solid, Backdrop::Acrylic, Backdrop::Mica, Backdrop::MicaAlt] {
        pane.set_material(material, true, MaterialChange::Preview).unwrap();
        for _ in 0..12 { sample(); }
        for next in [Backdrop::LiquidGlass, material] {
            let before = sample();
            if next == Backdrop::LiquidGlass {
                pane.set_material(next, true, MaterialChange::Refract).unwrap();
                if let Some(ready) = delayed.take() {
                    assert!(!pane.update_refraction(true, false, 128, 128, 0.).unwrap());
                    for _ in 0..4 { assert_eq!(sample(), before); }
                    *scene.loading.lock().unwrap() = ready;
                }
                assert!(pane.update_refraction(true, false, 128, 128, 0.).unwrap());
            } else {
                pane.set_material(next, true, MaterialChange::Apply).unwrap();
            }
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
            assert!(hi - lo > 50, "test requires contrasting endpoints: {before:?} {after:?}");
            assert!(
                frames.iter().filter(|c| c[2] > lo + 8 && c[2] < hi - 8).count() >= 2,
                "missing intermediate colors for {next:?}: {frames:?}"
            );
            for pixel in &frames {
                for i in 0..3 {
                    let lower = before[i].min(after[i]).saturating_sub(6);
                    let upper = before[i].max(after[i]).saturating_add(6);
                    assert!((lower..=upper).contains(&pixel[i]), "flash for {next:?}: {frames:?}");
                }
            }
            if material == solid && next == Backdrop::LiquidGlass {
                // Replacing the decoder must not detach the last good output.
                let loading = Rc::new(Scene::default());
                *loading.loading.lock().unwrap() = Loading::Pending(Vec::new());
                CURRENT.with_borrow_mut(|cache| *cache = Rc::downgrade(&loading));
                assert!(!pane.update_refraction(true, false, 128, 128, 0.).unwrap());
                for _ in 0..8 { assert_eq!(sample(), after); }
                let green = Desktop {
                    monitors: vec![Monitor { bounds, image: 0, placement: DWPOS_STRETCH }],
                    images: vec![([32., 32.], Pixels {
                        width: 32, height: 32, data: [32, 255, 32, 255].repeat(32 * 32),
                    })],
                    color: [0.; 3],
                };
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
                CURRENT.with_borrow_mut(|cache| *cache = Rc::downgrade(&scene));
                assert!(pane.update_refraction(true, false, 128, 128, 0.).unwrap());
                let start = std::time::Instant::now();
                while start.elapsed().as_millis() < 300 { sample(); }
                assert_eq!(sample(), after);
            }
        }
    }

    pane.set_material(solid, true, MaterialChange::Preview).unwrap();
    for _ in 0..10 { sample(); }
    let red = sample();
    pane.set_material(Backdrop::LiquidGlass, true, MaterialChange::Refract).unwrap();
    assert!(pane.update_refraction(true, false, 128, 128, 0.).unwrap());
    let start = std::time::Instant::now();
    let mut turning = sample();
    while start.elapsed().as_millis() < 48 { turning = sample(); }
    pane.set_material(solid, true, MaterialChange::Apply).unwrap();
    let mut reverse = Vec::new();
    while start.elapsed().as_millis() < 350 { reverse.push(sample()); }
    assert!(turning[2] > red[2] && turning[2] < 160, "turning={turning:?}");
    assert!(reverse.iter().all(|rgb| rgb[2] <= turning[2].saturating_add(30)),
        "jump on reversal: {turning:?} -> {reverse:?}");
    assert_eq!(reverse.last(), Some(&red));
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
    let mut pane = super::Acrylic::new_with_opacity(hwnd, 1.).unwrap();
    pane.set_material(luciddesk_core::Backdrop::LiquidGlass, true, super::MaterialChange::Apply)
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
