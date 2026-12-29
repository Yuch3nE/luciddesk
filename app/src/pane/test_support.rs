//! Resources and input state for in-process native UI tests.
use luciddesk_shell::ShellApartment;
use std::sync::OnceLock;
use super::native_graphics::GraphicsLifetime;
use luciddesk_core::Backdrop;

/// The material the desktop pane and its settings preview should display.
pub(super) fn expected_material(requested: Backdrop) -> Backdrop {
    if luciddesk_window::composition::windows_before_11()
        && matches!(requested.base(), Backdrop::Mica | Backdrop::MicaAlt)
    {
        Backdrop::Acrylic.with_strength(requested.strength().unwrap_or(50))
    } else {
        requested
    }
}

/// Center of the visible ink in a region of a transparent BGRA readback.
#[track_caller]
pub(super) fn ink_center(
    pixels: &[u8], width: u32, xs: std::ops::Range<u32>, ys: std::ops::Range<u32>,
) -> (f32, f32) {
    let (mut left, mut top, mut right, mut bottom) = (xs.end, ys.end, 0, 0);
    for y in ys {
        for x in xs.clone() {
            if pixels[((y * width + x) * 4 + 3) as usize] <= 16 { continue; }
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
    }
    assert!(left < right && top < bottom, "empty ink region");
    ((left + right) as f32 * 0.5, (top + bottom) as f32 * 0.5)
}

/// Set the keys observed by `GetKeyState` on this test thread only.
/// Restore the original state even if an assertion fails during dispatch.
#[must_use]
pub(super) fn pressed_keys(keys: &[u16]) -> impl Drop {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardState, SetKeyboardState};

    let mut saved = [0; 256];
    assert_ne!(unsafe { GetKeyboardState(saved.as_mut_ptr()) }, 0);
    let mut state = [0; 256];
    for &key in keys {
        state[usize::from(key)] = 0x80;
    }
    assert_ne!(unsafe { SetKeyboardState(state.as_ptr()) }, 0);
    std::mem::DropGuard::new(saved, |saved| {
        let restored = unsafe { SetKeyboardState(saved.as_ptr()) };
        assert!(restored != 0 || std::thread::panicking());
    })
}

// Concurrent Shell lookups of This PC from independent STAs can return
// 0x80073B02. Keep the two native icon fixtures independent of test scheduling.
pub(super) fn namespace_icon_guard() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Declare before windows, models and renderers so they drop before this guard.
/// Fields drop in declaration order: graphics caches first, then the thread STA.
#[must_use]
pub(crate) struct Apartment {
    _graphics: GraphicsLifetime,
    _sta: ShellApartment,
}

pub(crate) fn apartment() -> Apartment {
    // Keep cached agile WinRT factories valid between test threads.
    static PROCESS_COM: OnceLock<()> = OnceLock::new();
    PROCESS_COM
        .get_or_init(|| windows_core::init_mta().expect("initialize test-process COM lifetime"));
    Apartment {
        _sta: ShellApartment::initialize_sta().expect("initialize test UI STA"),
        _graphics: GraphicsLifetime,
    }
}

/// Owner-only updates should leave a native editor's surface and selection alone.
pub(super) fn assert_editor_stable(edit: windows_sys::Win32::Foundation::HWND, update: impl FnOnce()) {
    use windows_sys::Win32::{
        Foundation::HWND,
        Graphics::Gdi::UpdateWindow,
        UI::{Controls::*, Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass}, WindowsAndMessaging::*},
    };
    thread_local! {
        static MESSAGES: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    unsafe extern "system" fn observe(
        edit: HWND, msg: u32, wp: usize, lp: isize, _: usize, _: usize,
    ) -> isize {
        if matches!(msg, EM_SETRECT | EM_SETRECTNP | EM_SETCUEBANNER | WM_SETFONT
            | WM_WINDOWPOSCHANGING | WM_SHOWWINDOW | WM_ERASEBKGND | WM_PAINT)
        {
            MESSAGES.with_borrow_mut(|messages| messages.push(msg));
        }
        unsafe { DefSubclassProc(edit, msg, wp, lp) }
    }
    unsafe {
        UpdateWindow(edit);
        let selection = SendMessageW(edit, EM_GETSEL, 0, 0);
        MESSAGES.with_borrow_mut(Vec::clear);
        assert_ne!(SetWindowSubclass(edit, Some(observe), 2, 0), 0);
        update();
        UpdateWindow(edit);
        RemoveWindowSubclass(edit, Some(observe), 2);
        let messages = MESSAGES.take();
        assert!(messages.is_empty(), "unexpected editor messages: {messages:#x?}");
        assert_eq!(SendMessageW(edit, EM_GETSEL, 0, 0), selection);
    }
}

pub(super) fn wait_until_revealed(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    pump_until(|| unsafe {
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(windows::Win32::Foundation::HWND(hwnd), DWMWA_CLOAKED,
            (&raw mut cloaked).cast(), size_of::<u32>() as u32).unwrap();
        IsWindowVisible(hwnd) != 0 && cloaked == 0
    }, "window did not reveal its first frame");
}

pub(super) fn pump_until(ready: impl Fn() -> bool, failure: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !ready() {
        assert!(std::time::Instant::now() < deadline, "{failure}");
        unsafe {
            // Check after each dispatch so notifications posted by the
            // first visible frame remain available to the caller.
            let mut message = MSG::default();
            if PeekMessageW(&raw mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
                continue;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn winrt_factories_survive_sequential_sta_threads() {
    // Without the process anchor, activation on the second thread raises an
    // access violation after Windows.UI.dll unloads at the first STA shutdown.
    for _ in 0..3 {
        std::thread::spawn(|| {
            let _apartment = apartment();
            use windows::Win32::System::Com::{CoGetApartmentType, APTTYPE, APTTYPEQUALIFIER, APTTYPE_STA, APTTYPE_MAINSTA};
            let mut kind = APTTYPE::default();
            let mut qualifier = APTTYPEQUALIFIER::default();
            unsafe { CoGetApartmentType(&raw mut kind, &raw mut qualifier) }.unwrap();
            assert!(kind == APTTYPE_STA || kind == APTTYPE_MAINSTA);
            let settings = windows::UI::ViewManagement::UISettings::new().unwrap();
            settings.GetColorValue(windows::UI::ViewManagement::UIColorType::Foreground).unwrap();
        }).join().unwrap();
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ProcessResources {
    pub(super) private: usize,
    pub(super) working_set: usize,
    pub(super) private_working_set: Option<usize>,
    pub(super) handles: u32,
    pub(super) gdi: u32,
    pub(super) user: u32,
}

impl ProcessResources {
    pub(super) fn current() -> Self {
        Self::read(unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() })
    }

    pub(super) fn read(process: windows_sys::Win32::Foundation::HANDLE) -> Self {
        use windows_sys::Win32::System::Threading::*;
        let memory = super::diagnostics::memory::counters(process).expect("read process memory");
        let mut handles = 0;
        unsafe {
            assert_ne!(GetProcessHandleCount(process, &raw mut handles), 0);
            Self {
                private: memory.PrivateUsage,
                working_set: memory.WorkingSetSize,
                private_working_set: (memory.PrivateWorkingSetSize != 0)
                    .then_some(memory.PrivateWorkingSetSize),
                handles,
                gdi: GetGuiResources(process, GR_GDIOBJECTS),
                user: GetGuiResources(process, GR_USEROBJECTS),
            }
        }
    }
}

pub(super) fn assert_memory_stable(name: &str, samples: &[ProcessResources], warm: std::ops::Range<usize>) {
    let last = samples.len() - warm.len()..samples.len();
    for (label, working_set) in [("private", false), ("working set", true)] {
        let mean = |range: std::ops::Range<usize>| {
            let values = &samples[range];
            values.iter().map(|s| if working_set { s.working_set } else { s.private })
                .sum::<usize>() / values.len()
        };
        let baseline = mean(warm.clone());
        let current = mean(last.clone());
        assert!(current <= baseline + 8 * 1024 * 1024,
            "{name} {label} grew after warmup from {baseline} to {current} bytes");
    }
}

pub(super) fn single_line_trimmed(layout: &windows::canvas::TextLayout) -> bool {
    use windows::Win32::Graphics::DirectWrite::DWRITE_LINE_METRICS;
    let mut line = [DWRITE_LINE_METRICS::default()];
    let mut count = 0;
    unsafe { layout.raw().GetLineMetrics(Some(&mut line), &raw mut count) }.unwrap();
    assert_eq!(count, 1);
    line[0].isTrimmed.as_bool()
}

/// Show Desktop regression tests sample an opaque pixel of the actual
/// composition visual, independently of wallpaper and backdrop tint.
pub(super) fn draw_visibility_marker(
    target: &super::canvas::DrawPass<'_>,
    model: &super::GroupModel,
) -> windows::core::Result<()> {
    use windows::canvas::{ColorF, Rect};
    let bounds = match model.title.as_str() {
        "Shell visibility regression" => Rect::from_xywh(10.0, 45.0, 30.0, 25.0),
        "Shell search visibility regression" => Rect::from_xywh(8.0, 8.0, 20.0, 20.0),
        _ => return Ok(()),
    };
    let marker = target.cached_solid_brush(ColorF::new(1.0, 0.0, 1.0, 1.0))?;
    target.fill_rect(&bounds, &*marker);
    Ok(())
}
