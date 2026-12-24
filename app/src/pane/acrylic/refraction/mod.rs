//! One shared wallpaper per UI graphics lifetime. Loading and failures leave
//! the clear plate in place. A panel owns only its local output surface.
use crate::pane::{render_debug::render_trace, window::common};
use shader::{Output, Pipeline};
use std::{
    cell::{OnceCell, RefCell},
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
pub(in crate::pane) use brightness::Sample;
mod capture;
mod sources;
#[cfg(test)]
pub(in crate::pane) use capture::{COPIES, preview_subscribers};
pub(in crate::pane) use capture::{FRAME, WATCH};
#[cfg(test)]
pub(in crate::pane) use sources::preview_live;
mod shader;
mod wallpaper;

thread_local! {
    static CLEAR: RefCell<Weak<Scene>> = const {RefCell::new(Weak::new())};
    static CURRENT: RefCell<Weak<Scene>> = const {RefCell::new(Weak::new())};
}

pub(in crate::pane) fn invalidate_wallpaper() {
    capture::release_retired();
    sources::invalidate();
    CURRENT.with_borrow_mut(|cache| *cache = Weak::new());
    CLEAR.with_borrow_mut(|cache| *cache = Weak::new());
}

#[derive(Default)]
enum Loading {
    #[default]
    Empty,
    Pending(Vec<usize>),
    Ready(Desktop, Vec<Arc<brightness::Grid>>),
}

#[derive(Default)]
struct Scene {
    loading: Arc<Mutex<Loading>>,
    renderer: OnceCell<Option<Renderer>>,
}

struct Renderer {
    shader: Option<Pipeline>,
    images: Vec<([f32; 2], f32, Option<ID3D11ShaderResourceView>)>,
    grids: Vec<Arc<brightness::Grid>>,
    monitors: Vec<Monitor>,
    color: [f32; 3],
}

impl Renderer {
    fn new(desktop: Desktop, grids: Vec<Arc<brightness::Grid>>, refract: bool) -> Result<Self> {
        let shader = refract.then(Pipeline::new).transpose()?;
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
    Loading::Ready(desktop, grids)
}

impl Scene {
    fn current(refract: bool) -> Rc<Self> {
        let cache = if refract { &CURRENT } else { &CLEAR };
        cache.with_borrow_mut(|cache| {
            if let Some(scene) = cache.upgrade() {
                return scene;
            }
            let scene = Rc::new(Scene::default());
            *cache = Rc::downgrade(&scene);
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

    fn get(&self, hwnd: HWND, refract: bool) -> Option<&Renderer> {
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
            Loading::Ready(..) => {}
        }
        let Loading::Ready(data, grids) = std::mem::take(&mut *state) else {
            unreachable!()
        };
        drop(state);
        self.renderer
            .get_or_init(|| {
                Renderer::new(data, grids, refract)
                    .inspect_err(|error| {
                        render_trace(format_args!("wallpaper glass unavailable: {error}"));
                        #[cfg(test)]
                        eprintln!("renderer: {error}");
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
    pub(in crate::pane) fn update(
        &mut self,
        compositor: Option<&Compositor>,
        hwnd: HWND,
        w: u32,
        h: u32,
        radius: f32,
        allow_live: bool,
    ) -> Result<Option<CompositionBrush>> {
        let refract = compositor.is_some();
        self.sample = None;
        let mut origin = windows_sys::Win32::Foundation::POINT::default();
        if unsafe { windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd.0, &raw mut origin) }
            == 0
        {
            return Err(E_FAIL.into());
        }
        let (x, y) = (origin.x, origin.y);
        if allow_live && sources::enabled() {
            self.scene = None;
            self.output = None;
            let live = self.live.get_or_insert_with(|| capture::Live::new(hwnd));
            return Ok(live.update(compositor, [x, y], [w, h], radius));
        }
        self.live = None;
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
        let Some(renderer) = scene.get(hwnd, refract) else {
            return Ok(None);
        };
        // Across independent wallpapers there is no single continuous texture.
        let Some(monitor) = renderer.monitors.iter().find(|m| m.contains(x, y, w, h)) else {
            self.output = None;
            return Ok(None);
        };
        let (size, texels, image) = &renderer.images[monitor.image];
        let mapping = monitor.mapping(x, y, *size);
        let scale = common::scale(hwnd.0);
        let [r, g, b] = renderer.color;
        let tile = monitor.placement == windows::Win32::UI::Shell::DWPOS_TILE;
        let params = [
            [w as f32, h as f32, radius, scale],
            mapping,
            [r, g, b, if tile { 1. } else { 0. }],
            [(texels / mapping[2]).log2(), 0., 0., 0.],
        ];
        self.sample = Some(Sample::new(renderer.grids[monitor.image].clone(), &params));
        let (Some(compositor), Some(shader), Some(image)) = (compositor, &renderer.shader, image)
        else {
            return Ok(None);
        };
        if self.output.is_none() {
            self.output = Some(Output::new(compositor, w, h)?);
        }
        let output = self.output.as_mut().unwrap();
        output.update(shader, monitor.image, image, params)?;
        Ok(Some(output.brush.clone()))
    }
}

#[cfg(test)]
pub(in crate::pane) fn preview_wallpaper(
    bounds: windows::Win32::Foundation::RECT,
    pixels: crate::pane::assets::Pixels,
) -> impl Sized {
    let scene = Rc::new(Scene::default());
    *scene.loading.lock().unwrap() = prepare(
        Desktop {
            images: vec![([pixels.width as f32, pixels.height as f32], pixels)],
            monitors: vec![Monitor {
                bounds,
                image: 0,
                placement: windows::Win32::UI::Shell::DWPOS_STRETCH,
            }],
            color: [0.; 3],
        },
        true,
    );
    CURRENT.with_borrow_mut(|cache| *cache = Rc::downgrade(&scene));
    scene
}

#[test]
#[ignore = "Requires a static Windows wallpaper on the primary monitor"]
fn current_wallpaper_reaches_the_glass_brush() {
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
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
    pane.set_material(luciddesk_core::Backdrop::LiquidGlass, true, false)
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
    assert!(!pane.update_refraction(false, false, 240, 150, 20.).unwrap());
    assert!(pane.glass_sample().is_none());
    assert!(pane.has_glass());
    assert!(!pane.has_host_backdrop());
}
