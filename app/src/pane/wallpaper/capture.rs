//! A single free-threaded WGC pool per desktop host. Only the UI thread
//! consumes frames or touches the shared D3D11 context.
use super::{GlassFrame, Image, Output, Pipeline, common, gpu_device, render_trace, sources};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
    sync::{Arc, Mutex},
};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
            GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    UI::Composition::{CompositionBrush, Compositor},
    Win32::{
        Foundation::{E_FAIL, HWND, S_OK},
        Graphics::{Direct3D11::ID3D11Texture2D, Dxgi::IDXGIDevice},
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
    },
    core::{Interface, Result, factory},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetForegroundWindow, GetShellWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, PostMessageW, WM_APP,
    WS_EX_LAYERED, WS_EX_TOPMOST,
};

pub(in crate::pane) const FRAME: u32 = WM_APP + 217;

#[derive(Default)]
struct Wake {
    pending: HashMap<usize, bool>,
    dirty: bool,
    closed: bool,
    close_handled: bool,
}

impl Wake {
    fn post(&mut self, closed: bool) {
        self.closed |= closed;
        self.dirty = true;
        for (&hwnd, posted) in &mut self.pending {
            if !*posted {
                *posted = unsafe { PostMessageW(hwnd as _, FRAME, 0, 0) } != 0;
            }
        }
    }
}

struct Stream {
    item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    arrived: i64,
    closed: i64,
    wake: Arc<Mutex<Wake>>,
    size: SizeInt32,
    image: Image,
    readback: RefCell<crate::pane::theme::sampling::Readback>,
    occluded: RefCell<HashMap<usize, bool>>,
    version: Cell<usize>,
}

thread_local! {
    static STREAMS: RefCell<HashMap<usize, Weak<Stream>>> = RefCell::default();
    // Keep the weak host lookup usable across a synchronous pane rebuild.
    // The deferred callback must not itself own GPU resources at shutdown.
    static RETIRING: RefCell<Vec<Rc<Stream>>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn release_retired() {
    // Closing a session may dispatch callbacks. Drop outside the TLS borrow.
    drop(RETIRING.with_borrow_mut(std::mem::take));
}

impl Stream {
    fn shared(host: usize) -> Result<Rc<Self>> {
        if let Some(stream) = STREAMS.with_borrow(|map| map.get(&host).and_then(Weak::upgrade))
            && !stream.wake.lock().unwrap().closed
        {
            return Ok(stream);
        }
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(HWND(host as _))? };
        let size = item.Size()?;
        if size.Width <= 0
            || size.Height <= 0
            || i64::from(size.Width) * i64::from(size.Height) > 33_554_432
        {
            return Err(E_FAIL.into());
        }
        let gpu = gpu_device()?;
        let dxgi: IDXGIDevice = gpu.d3d_device().cast()?;
        let device: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        // Capture and display use desktop pixels. The brightness grid needs
        // the deepest level, beyond the LOD used by the glass bevel.
        let (w, h) = (size.Width as u32, size.Height as u32);
        let image = Pipeline::shared(gpu)?.live_image(w, h)?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        session.SetIsCursorCaptureEnabled(false)?;
        // Cap live wallpaper capture at ~30 FPS (33.3 ms) to cut GPU/DWM and
        // UI-thread wakeups in half while keeping refracted motion fluid.
        let _ = session.SetMinUpdateInterval(TimeSpan { Duration: 333_333 });
        let wake = Arc::new(Mutex::new(Wake::default()));
        let signal = wake.clone();
        let arrived = pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            signal.lock().unwrap().post(false);
            Ok(())
        }))?;
        let signal = wake.clone();
        let closed = item.Closed(&TypedEventHandler::new(move |_, _| {
            signal.lock().unwrap().post(true);
            Ok(())
        }))?;
        let stream = Rc::new(Self {
            item,
            pool,
            session,
            arrived,
            closed,
            wake,
            size,
            image,
            readback: RefCell::default(),
            occluded: RefCell::default(),
            version: Cell::new(0),
        });
        stream.session.StartCapture()?;
        STREAMS.with_borrow_mut(|map| {
            map.retain(|_, v| v.strong_count() > 0);
            map.insert(host, Rc::downgrade(&stream));
        });
        Ok(stream)
    }

    fn next_frame(&self) -> Result<Option<Direct3D11CaptureFrame>> {
        // An empty pool returns S_OK with a null interface. The Rust projection
        // represents that null as Error::empty(), retaining the success code.
        match self.pool.TryGetNextFrame() {
            Ok(frame) => Ok(Some(frame)),
            Err(error) if error.code() == S_OK => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn advance(&self, pane: usize, occluded: bool) -> Result<usize> {
        let all_occluded = {
            let mut map = self.occluded.borrow_mut();
            map.insert(pane, occluded);
            map.values().all(|&v| v)
        };
        let dirty = {
            let mut wake = self.wake.lock().unwrap();
            wake.pending.insert(pane, false);
            if wake.closed {
                return Err(E_FAIL.into());
            }
            std::mem::take(&mut wake.dirty)
        };
        if dirty && let Some(mut frame) = self.next_frame()? {
            // At most two buffers are in flight. Drop a stale one before drawing.
            if let Some(newest) = self.next_frame()? {
                frame.Close()?;
                frame = newest;
            }
            // When every subscribed pane is completely covered by a maximized or
            // fullscreen opaque window, drop the captured frame without copying
            // or generating mipmaps to keep idle/gaming GPU usage near zero.
            if all_occluded && self.version.get() > 0 {
                frame.Close()?;
                return Ok(self.version.get());
            }
            if frame.ContentSize()? != self.size {
                frame.Close()?;
                self.wake.lock().unwrap().post(true);
                return Err(E_FAIL.into());
            }
            let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            let src: ID3D11Texture2D = unsafe { access.GetInterface()? };
            let copied = self.image.copy_frame(&src);
            frame.Close()?;
            copied?;
            self.version.set(self.version.get().wrapping_add(1));
        }
        Ok(self.version.get())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.item.RemoveClosed(self.closed);
        let _ = self.pool.RemoveFrameArrived(self.arrived);
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

struct Subscription {
    pane: usize,
    host: usize,
    stream: Rc<Stream>,
    output: Option<Output>,
    sample_params: Option<GlassFrame>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.stream.occluded.borrow_mut().remove(&self.pane);
        let closed = {
            let mut wake = self.stream.wake.lock().unwrap();
            wake.pending.remove(&self.pane);
            wake.closed
        };
        if closed
            || Rc::strong_count(&self.stream) != 1
            || !crate::pane::interface_flags::LIVE_REFRACTION.get()
            || unsafe { IsWindowVisible(self.host as _) } == 0
        {
            return;
        }
        // The last pane may be replaced in this dispatch. Give its successor
        // one timer tick to acquire the same stream; no pane gets frame posts
        // in the meantime. A failed timer falls back to immediate teardown.
        RETIRING.with_borrow_mut(|batch| {
            if !batch.is_empty() || crate::pane::window::defer_action(release_retired) {
                batch.push(self.stream.clone());
            }
        });
    }
}

pub(super) struct Live {
    pane: usize,
    subscription: Option<Subscription>,
    failed: Option<Rc<sources::Target>>,
}

impl Live {
    pub(super) fn sample(&self) -> Option<super::Sample> {
        let sub = self.subscription.as_ref()?;
        let stream = &sub.stream;
        let params = sub.sample_params.as_ref()?;
        stream
            .readback
            .borrow_mut()
            .sample(&stream.image, stream.version.get(), params)
    }

    pub(super) fn has_stream(&self) -> bool {
        self.subscription.is_some()
    }

    pub(super) fn new(hwnd: HWND) -> Self {
        Self {
            pane: hwnd.0 as usize,
            subscription: None,
            failed: None,
        }
    }

    pub(super) fn update(
        &mut self,
        compositor: Option<&Compositor>,
        origin: [i32; 2],
        size: [u32; 2],
        radius: f32,
        optics: f32,
        theme_tint: f32,
    ) -> Option<CompositionBrush> {
        let Some(target) = sources::find(origin[0], origin[1], size[0], size[1]) else {
            self.subscription = None;
            self.failed = None;
            return None;
        };
        // A fresh source notification replaces the cached target, even for a
        // player restarted on the same host. Ordinary repaints must not retry.
        if self
            .failed
            .as_ref()
            .is_some_and(|old| Rc::ptr_eq(old, &target))
        {
            return None;
        }
        self.failed = None;
        match self.render(
            &target,
            compositor,
            (origin, size),
            radius,
            optics,
            theme_tint,
        ) {
            Ok(brush) => brush,
            Err(err) => {
                if let Some(sub) = self.subscription.take() {
                    let mut wake = sub.stream.wake.lock().unwrap();
                    if wake.closed {
                        // Closure or a capture size change affects every pane sharing this stream.
                        if !std::mem::replace(&mut wake.close_handled, true) {
                            drop(wake);
                            crate::pane::window::wallpaper_sources_changed();
                        }
                        return None;
                    }
                }
                self.failed = Some(target);
                render_trace(format_args!("live wallpaper unavailable: {err}"));
                None
            }
        }
    }

    fn render(
        &mut self,
        target: &sources::Target,
        compositor: Option<&Compositor>,
        ([x, y], [w, h]): ([i32; 2], [u32; 2]),
        radius: f32,
        optics: f32,
        theme_tint: f32,
    ) -> Result<Option<CompositionBrush>> {
        if self
            .subscription
            .as_ref()
            .is_none_or(|s| s.host != target.host)
        {
            self.subscription = None;
            let stream = Stream::shared(target.host)?;
            self.subscription = Some(Subscription {
                pane: self.pane,
                host: target.host,
                stream,
                output: None,
                sample_params: None,
            });
        }
        let sub = self.subscription.as_mut().unwrap();
        let stream = &sub.stream;
        let occluded = is_occluded_by_foreground(self.pane as _, [x, y], [w, h], target.bounds);
        let version = stream.advance(self.pane, occluded)?;
        if version == 0 {
            return Ok(None);
        }
        if occluded && let Some(output) = &sub.output {
            return Ok(output.presented_brush());
        }
        let scale = common::scale(self.pane as _);
        let bounds = target.bounds;
        let width = (bounds.right - bounds.left) as f32;
        let mapping = [
            (x - bounds.left) as f32,
            (y - bounds.top) as f32,
            width,
            (bounds.bottom - bounds.top) as f32,
        ];
        let params = GlassFrame {
            lod: (1.5 * scale * stream.size.Width as f32 / width).log2(),
            optics,
            theme_tint,
            ..GlassFrame::new([w, h], radius, scale, mapping)
        };
        sub.sample_params = Some(params);
        let Some(compositor) = compositor else {
            return Ok(None);
        };
        super::present(
            &mut sub.output,
            compositor,
            HWND(self.pane as _),
            version,
            &stream.image,
            params,
            None,
        )
    }
}

/// Returns true when a non-topmost desktop panel is completely hidden behind an
/// opaque maximized or fullscreen foreground window belonging to another app.
fn is_occluded_by_foreground(
    pane: windows_sys::Win32::Foundation::HWND,
    [x, y]: [i32; 2],
    [w, h]: [u32; 2],
    monitor: windows_sys::Win32::Foundation::RECT,
) -> bool {
    unsafe {
        if (GetWindowLongW(pane, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST) != 0 {
            return false;
        }
        let fg = GetForegroundWindow();
        if fg.is_null() || fg == pane || fg == GetShellWindow() {
            return false;
        }
        let mut fg_pid = 0u32;
        GetWindowThreadProcessId(fg, &raw mut fg_pid);
        if fg_pid == 0 || fg_pid == windows_sys::Win32::System::Threading::GetCurrentProcessId() {
            return false;
        }
        if IsWindowVisible(fg) == 0 || IsIconic(fg) != 0 {
            return false;
        }
        if (GetWindowLongW(fg, GWL_EXSTYLE) as u32 & WS_EX_LAYERED) != 0 {
            return false;
        }
        let mut cloaked = 0u32;
        if windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(
            HWND(fg),
            windows::Win32::Graphics::Dwm::DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
        {
            return false;
        }
        let mut fg_rect = windows_sys::Win32::Foundation::RECT::default();
        if GetWindowRect(fg, &raw mut fg_rect) == 0 {
            return false;
        }
        let fullscreen = fg_rect.left <= monitor.left
            && fg_rect.top <= monitor.top
            && fg_rect.right >= monitor.right
            && fg_rect.bottom >= monitor.bottom;
        if IsZoomed(fg) == 0 && !fullscreen {
            return false;
        }
        let right = x.saturating_add_unsigned(w);
        let bottom = y.saturating_add_unsigned(h);
        fg_rect.left <= x && fg_rect.top <= y && fg_rect.right >= right && fg_rect.bottom >= bottom
    }
}

#[test]
#[ignore = "Starts a real Windows Graphics Capture session on a test window"]
fn last_subscriber_hands_off_once_then_capture_stops() {
    use crate::pane::interface_flags::LIVE_REFRACTION;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetFocus};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetSystemMetrics, HWND_BOTTOM, MSG, PM_REMOVE, PeekMessageW,
        SM_XVIRTUALSCREEN, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetWindowPos, ShowWindow,
        WM_TIMER, WS_POPUP,
    };

    struct Restore(luciddesk_storage::WorkspaceStore, bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = LIVE_REFRACTION.save(&self.0, self.1);
        }
    }

    let _sta = crate::pane::test_support::apartment();
    // Windows 10 rejects tool and no-activate windows as capture targets.
    // The builder normally calls SW_SHOWNORMAL before create() returns.
    let original = unsafe { (GetActiveWindow(), GetFocus()) };
    let window = windows_window::Window::new("Capture lifetime test")
        .size(96, 64)
        .style(WS_POPUP)
        .visible(false)
        .create()
        .unwrap();
    let host = window.hwnd() as usize;
    unsafe {
        let hwnd = window.hwnd().cast();
        assert_eq!(IsWindowVisible(hwnd), 0);
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN) - 128;
        assert_ne!(
            SetWindowPos(hwnd, HWND_BOTTOM, x, 0, 96, 64, SWP_NOACTIVATE),
            0
        );
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        assert_ne!(IsWindowVisible(hwnd), 0);
        assert_ne!(GetForegroundWindow(), hwnd);
        assert_eq!((GetActiveWindow(), GetFocus()), original);
    }
    let restore = Restore(
        luciddesk_storage::WorkspaceStore::open_in_memory().unwrap(),
        LIVE_REFRACTION.get(),
    );
    LIVE_REFRACTION.save(&restore.0, true).unwrap();
    let subscribe = || Subscription {
        pane: host,
        host,
        stream: Stream::shared(host).unwrap(),
        output: None,
        sample_params: None,
    };
    let first = subscribe();
    // Consume a real WGC frame through the shared GPU pipeline before
    // testing the hand-off. Receiving a notification alone does not prove
    // that the capture surface and the destination texture are compatible.
    let deadline = Instant::now() + Duration::from_secs(3);
    while first.stream.advance(host, false).unwrap() == 0 {
        assert!(Instant::now() < deadline, "capture did not produce a frame");
        std::thread::sleep(Duration::from_millis(5));
    }
    let original = Rc::downgrade(&first.stream);
    drop(first);
    for _ in 0..8 {
        let next = subscribe();
        assert!(Weak::ptr_eq(&original, &Rc::downgrade(&next.stream)));
        assert_eq!(RETIRING.with_borrow(Vec::len), 1);
    }
    let until = Instant::now() + Duration::from_secs(2);
    while original.strong_count() != 0 {
        let mut msg = MSG::default();
        unsafe {
            if PeekMessageW(
                &raw mut msg,
                std::ptr::null_mut(),
                WM_TIMER,
                WM_TIMER,
                PM_REMOVE,
            ) != 0
            {
                DispatchMessageW(&raw const msg);
            }
        }
        assert!(Instant::now() < until, "idle capture was not released");
        std::thread::sleep(Duration::from_millis(1));
    }
    let last = subscribe();
    let stream = Rc::downgrade(&last.stream);
    unsafe { ShowWindow(window.hwnd().cast(), SW_HIDE) };
    drop(last);
    assert!(stream.upgrade().is_none());
}
