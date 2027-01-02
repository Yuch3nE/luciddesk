//! One shared wallpaper per UI graphics lifetime. Loading and failures leave
//! the clear plate in place. A panel owns only its local output surface.
use crate::pane::native_graphics::gpu_device;
use crate::pane::{render_trace, window::common};
use desktop::{Desktop, Monitor};
use luciddesk_window::materials::glass::{
    GlassFrame, Region,
    shader::{Image, Output, Pipeline},
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::{Rc, Weak},
    sync::{Arc, Mutex},
};
use windows::{
    UI::Composition::{CompositionBrush, Compositor},
    Win32::Foundation::{E_FAIL, HWND},
    core::Result,
};

use crate::pane::theme::{Sample, sampling::Grid};
mod capture;
mod sources;
pub(in crate::pane) use capture::FRAME;
#[cfg(test)]
pub(in crate::pane) use sources::cache_test_source;
pub(in crate::pane) use sources::{invalidate as invalidate_sources, source_window};
mod desktop;
#[cfg(test)]
mod rendering_tests;
pub(in crate::pane) use desktop::primary_is_dark;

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
    if crate::pane::native_graphics::limit_transient_resources() {
        // The sample image is self-contained. Only a real pane needs to
        // start the long-lived IDesktopWallpaper work.
        if let Some(shared) = THEME.with_borrow(Weak::upgrade) {
            return shared;
        }
        let warmup = Rc::new(GlassWarmup {
            scene: Cell::new(CURRENT.with_borrow(Weak::upgrade)),
        });
        THEME.with_borrow_mut(|slot| *slot = Rc::downgrade(&warmup));
        warmup
    } else {
        Rc::new(GlassWarmup {
            scene: Cell::new(Some(Scene::current(true))),
        })
    }
}

#[derive(Default)]
enum Loading {
    #[default]
    Empty,
    Pending(Vec<usize>),
    Ready {
        desktop: Desktop,
        grids: Vec<Arc<Grid>>,
        refract: bool,
    },
}

#[derive(Default)]
struct Scene {
    loading: Arc<Mutex<Loading>>,
    renderer: OnceCell<Option<Renderer>>,
}

struct StillImage {
    original: [f32; 2],
    texels: f32,
    image: Option<Image>,
}

struct Renderer {
    images: Vec<StillImage>,
    grids: Vec<Arc<Grid>>,
    monitors: Vec<Monitor>,
    color: [f32; 3],
}

impl Renderer {
    fn new(desktop: Desktop, grids: Vec<Arc<Grid>>, refract: bool) -> Result<Self> {
        let shader = refract
            .then(|| Pipeline::shared(gpu_device()?))
            .transpose()?;
        let images = desktop
            .images
            .into_iter()
            .map(|(original, pixels)| {
                Ok(StillImage {
                    original,
                    texels: pixels.width as f32,
                    image: shader
                        .as_ref()
                        .map(|s| s.upload(pixels.width, pixels.height, &pixels.data))
                        .transpose()?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        // Release the temporary WIC/Vec<u8> decode heap pages once quiet.
        crate::pane::menu_idle::request_trim();
        Ok(Self {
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
            let grid = Grid::still(pixels);
            if !refract {
                pixels.data = Vec::new();
            }
            grid
        })
        .collect();
    Loading::Ready {
        desktop,
        grids,
        refract,
    }
}

impl Scene {
    fn current(refract: bool) -> Rc<Self> {
        // Brightness readers can share a refraction scene even while it is loading.
        if !refract && let Some(shared) = CURRENT.with_borrow(Weak::upgrade) {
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
                    let desktop = desktop::load();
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
        let Loading::Ready {
            desktop,
            grids,
            refract,
        } = std::mem::take(&mut *state)
        else {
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
        !self.failed
            && (self.output.is_some()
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
        let Some(layout) = desktop::layout(&renderer.monitors, [x, y], [w, h], |i| {
            renderer.images[i].original
        }) else {
            self.output = None;
            return Ok(None);
        };
        let StillImage { texels, image, .. } = &renderer.images[layout.image];
        let mapping = layout.mapping;
        let scale = common::scale(hwnd.0);
        let params = GlassFrame {
            outside: renderer.color,
            tile: layout.tile,
            lod: (texels / mapping[2]).log2(),
            optics,
            theme_tint,
            ..GlassFrame::new([w, h], radius, scale, mapping)
        };
        let mut sample = Sample::new(renderer.grids[layout.image].clone(), &params);
        sample.regions.clone_from(&layout.regions);
        self.sample = Some(sample);
        let (Some(compositor), Some(image)) = (compositor, image) else {
            return Ok(None);
        };
        present(
            &mut self.output,
            compositor,
            hwnd,
            layout.image,
            image,
            params,
            layout.regions,
        )
    }
}

#[cfg(test)]
thread_local! {
    static BUSY_ONCE: Cell<bool> = const { Cell::new(false) };
}

// Static images and the last frame of a move may have no further notifications.
// Leave the current brush installed and schedule a pane retry when DXGI is busy.
fn present(
    slot: &mut Option<Output>,
    compositor: &Compositor,
    hwnd: HWND,
    index: usize,
    image: &Image,
    params: GlassFrame,
    regions: Option<Rc<[Region]>>,
) -> Result<Option<CompositionBrush>> {
    let output = match slot {
        Some(output) => output,
        None => slot.insert(Output::new(
            compositor,
            image,
            params.size[0],
            params.size[1],
        )?),
    };
    let draw = || output.update(index, image, params, regions);
    #[cfg(test)]
    let brush = if BUSY_ONCE.replace(false) {
        None
    } else {
        draw()?
    };
    #[cfg(not(test))]
    let brush = draw()?;
    if brush.is_none() {
        crate::pane::composition::retry_glass(hwnd)?;
    }
    Ok(brush)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(super) use tests::delayed_wallpaper;
