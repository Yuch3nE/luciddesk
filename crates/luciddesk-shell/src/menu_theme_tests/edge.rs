use std::{cell::Cell, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{
        Dwm::{DWMWA_CLOAKED, DwmFlush, DwmGetWindowAttribute},
        Gdi::{
            CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC, DeleteObject,
            FillRect, GetDC, GetPixel, GetWindowDC, HDC, ReleaseDC, SelectObject,
        },
    },
    System::Threading::GetCurrentThreadId,
    UI::{
        HiDpi::GetDpiForWindow,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

const TIMER: usize = 1;
const INJECTOR: usize = 0x4c504549;
const ENTIRE_WINDOW: isize = (PRF_CLIENT | PRF_NONCLIENT) as isize;
const LIGHT_EDGE: u32 = 0x00f9_f9f9;
const DARK_FACE: u32 = 0x002c_2c2c;
const NATIVE_LINE: u32 = 0x003e_3e3e;

type Pixels = [[u32; 6]; 4];

#[derive(Clone, Copy, Debug)]
struct Capture {
    before: Pixels,
    after: Pixels,
}

thread_local! {
    static INJECT_ON: Cell<Option<u32>> = const { Cell::new(None) };
    static INJECTED: Cell<Option<Pixels>> = const { Cell::new(None) };
    static CAPTURES: Cell<Option<[Capture; 2]>> = const { Cell::new(None) };
    static INSPECTIONS: Cell<u8> = const { Cell::new(0) };
    static CLOAK_AT_SHOW: Cell<Option<u32>> = const { Cell::new(None) };
    static FIRST_SHOW: Cell<Option<(u32, u32)>> = const { Cell::new(None) };
}

struct Layout {
    width: i32,
    height: i32,
    band: i32,
}

fn cloak_flags(popup: HWND) -> Option<u32> {
    let mut flags = 0u32;
    unsafe {
        (DwmGetWindowAttribute(
            popup,
            DWMWA_CLOAKED as u32,
            (&raw mut flags).cast(),
            size_of::<u32>() as u32,
        ) >= 0)
            .then_some(flags)
    }
}

impl Layout {
    fn for_popup(popup: HWND) -> Option<Self> {
        let mut bounds = RECT::default();
        unsafe {
            (GetWindowRect(popup, &raw mut bounds) != 0).then(|| Self {
                width: bounds.right - bounds.left,
                height: bounds.bottom - bounds.top,
                band: (4 * GetDpiForWindow(popup).max(96)).div_ceil(96) as i32,
            })
        }
    }

    fn edges(&self) -> [(i32, i32, i32, i32); 4] {
        let (width, height) = (self.width, self.height);
        [
            (0, height / 2, 1, 0),
            (width - 1, height / 2, -1, 0),
            (width / 2, 0, 0, 1),
            (width / 2, height - 1, 0, -1),
        ]
    }

    unsafe fn sample(&self, dc: HDC) -> Pixels {
        self.edges().map(|(x, y, dx, dy)| {
            [0, 1, 2, self.band - 1, self.band, self.band + 1]
                .map(|i| unsafe { GetPixel(dc, x + dx * i, y + dy * i) })
        })
    }

    unsafe fn inject_edge(&self, dc: HDC) {
        unsafe {
            for (color, offset, thickness) in [
                (NATIVE_LINE, 0, 2),
                (LIGHT_EDGE, 2, self.band - 2),
                (DARK_FACE, self.band, 2),
            ] {
                let brush = CreateSolidBrush(color);
                for (x, y, dx, dy) in self.edges() {
                    let (x, y) = (x + dx * offset, y + dy * offset);
                    let rect = if dx != 0 {
                        let left = if dx > 0 { x } else { x + 1 - thickness };
                        RECT {
                            left,
                            top: y - 12,
                            right: left + thickness,
                            bottom: y + 12,
                        }
                    } else {
                        let top = if dy > 0 { y } else { y + 1 - thickness };
                        RECT {
                            left: x - 12,
                            top,
                            right: x + 12,
                            bottom: top + thickness,
                        }
                    };
                    FillRect(dc, &raw const rect, brush);
                }
                DeleteObject(brush);
            }
        }
    }
}

unsafe extern "system" fn inner_paint(
    popup: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    _: usize,
    _: usize,
) -> isize {
    unsafe {
        if msg == WM_NCDESTROY {
            RemoveWindowSubclass(popup, Some(inner_paint), INJECTOR);
        }
        let show_position = matches!(msg, WM_WINDOWPOSCHANGING | WM_WINDOWPOSCHANGED)
            && lp != 0
            && (*(lp as *const WINDOWPOS)).flags & SWP_SHOWWINDOW != 0;
        if ((msg == WM_SHOWWINDOW && wp != 0) || (msg == WM_WINDOWPOSCHANGING && show_position))
            && CLOAK_AT_SHOW.get().is_none()
        {
            CLOAK_AT_SHOW.set(cloak_flags(popup));
        }
        let result = DefSubclassProc(popup, msg, wp, lp);
        if ((msg == WM_WINDOWPOSCHANGED && show_position) || matches!(msg, WM_PAINT | WM_NCPAINT))
            && FIRST_SHOW.get().is_none()
            && cloak_flags(popup) == Some(1)
            && let Some(layout) = Layout::for_popup(popup)
            && layout.width > 20
            && layout.height > 20
        {
            let window = GetWindowDC(popup);
            let brush = CreateSolidBrush(LIGHT_EDGE);
            let mut bounds = RECT::default();
            GetWindowRect(popup, &raw mut bounds);
            let x = layout.band + 1;
            let y = layout.height / 2;
            let pale_area = RECT {
                left: 0,
                top: y - 4,
                right: x + 4,
                bottom: y + 4,
            };
            FillRect(window, &raw const pale_area, brush);
            let native = GetPixel(window, x, y);
            DeleteObject(brush);
            ReleaseDC(popup, window);
            DwmFlush();
            let screen = GetDC(null_mut());
            let visible = GetPixel(screen, bounds.left + x, bounds.top + y);
            ReleaseDC(null_mut(), screen);
            if native != u32::MAX && visible != u32::MAX {
                FIRST_SHOW.set(Some((native, visible)));
            }
        }
        if INJECT_ON.get() == Some(msg)
            && let Some(layout) = Layout::for_popup(popup)
        {
            let dc = if msg == WM_PRINT {
                wp as HDC
            } else {
                GetWindowDC(popup)
            };
            if !dc.is_null() {
                layout.inject_edge(dc);
                INJECTED.set(Some(layout.sample(dc)));
                if msg != WM_PRINT {
                    ReleaseDC(popup, dc);
                }
            }
        }
        result
    }
}

unsafe extern "system" fn install_injector(code: i32, wp: usize, lp: isize) -> isize {
    unsafe {
        let popup = wp as HWND;
        if code == HCBT_CREATEWND as i32 && GetClassLongPtrW(popup, GCW_ATOM) == 32768 {
            // The production hook runs next and installs the outer subclass.
            SetWindowSubclass(popup, Some(inner_paint), INJECTOR, 0);
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }
}

unsafe fn capture(popup: HWND, layout: &Layout, surface: HDC, message: u32) -> Option<Capture> {
    unsafe {
        INJECTED.set(None);
        INJECT_ON.set(Some(message));
        if message == WM_PRINT {
            SendMessageW(popup, message, surface as usize, ENTIRE_WINDOW);
        } else {
            SendMessageW(popup, message, 1, 0);
        }
        INJECT_ON.set(None);
        // Sample before dispatching another message. A posted repair cannot
        // affect the already-returned animation buffer or this window frame.
        let before = INJECTED.take()?;
        let after = layout.sample(surface);
        Some(Capture { before, after })
    }
}

unsafe extern "system" fn inspect_popup(popup: HWND, _: isize) -> i32 {
    unsafe {
        if IsWindowVisible(popup) == 0
            || GetClassLongPtrW(popup, GCW_ATOM) != 32768
            || cloak_flags(popup) != Some(0)
        {
            return 1;
        }
        let Some(layout) = Layout::for_popup(popup) else {
            return 1;
        };
        let window = GetWindowDC(popup);
        if window.is_null() {
            return 1;
        }
        let live = capture(popup, &layout, window, WM_NCPAINT);
        let buffer = CreateCompatibleDC(window);
        let bitmap = CreateCompatibleBitmap(window, layout.width, layout.height);
        if !buffer.is_null() && !bitmap.is_null() {
            let previous = SelectObject(buffer, bitmap);
            let animation = capture(popup, &layout, buffer, WM_PRINT);
            SelectObject(buffer, previous);
            CAPTURES.set(
                live.zip(animation)
                    .map(|(live, animation)| [live, animation]),
            );
        }
        DeleteObject(bitmap);
        DeleteDC(buffer);
        ReleaseDC(popup, window);
        0
    }
}

unsafe extern "system" fn inspect(owner: HWND, _: u32, timer: usize, _: u32) {
    unsafe {
        EnumThreadWindows(GetCurrentThreadId(), Some(inspect_popup), 0);
        let inspections = INSPECTIONS.get() + 1;
        INSPECTIONS.set(inspections);
        if CAPTURES.get().is_some() || inspections == 5 {
            KillTimer(owner, timer);
            EndMenu();
        }
    }
}

#[test]
#[ignore = "opens a native classic popup on a standalone interactive Windows desktop in dark mode"]
fn explorer_popup_repairs_edges_before_returning_from_native_paint() {
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
    };
    unsafe {
        let previous_dpi = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let owner = CreateWindowExW(
            0,
            windows_sys::w!("STATIC"),
            windows_sys::w!("LucidDesk legacy menu edge regression"),
            WS_OVERLAPPEDWINDOW,
            180,
            150,
            480,
            320,
            null_mut(),
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!owner.is_null());
        ShowWindow(owner, SW_SHOW);
        SetForegroundWindow(owner);
        let menu = CreatePopupMenu();
        assert!(!menu.is_null());
        for id in 1..=4 {
            assert_ne!(
                AppendMenuW(menu, MF_STRING, id, windows_sys::w!("Native menu item")),
                0
            );
        }
        let frame = luciddesk_menu::MenuFrame::follow_system_theme(owner).unwrap();
        let injection = SetWindowsHookExW(
            WH_CBT,
            Some(install_injector),
            null_mut(),
            GetCurrentThreadId(),
        );
        assert!(!injection.is_null());
        INSPECTIONS.set(0);
        assert_ne!(SetTimer(owner, TIMER, 400, Some(inspect)), 0);
        TrackPopupMenuEx(menu, TPM_RETURNCMD, 280, 250, owner, std::ptr::null());
        KillTimer(owner, TIMER);
        UnhookWindowsHookEx(injection);
        drop(frame);
        DestroyMenu(menu);
        DestroyWindow(owner);
        SetThreadDpiAwarenessContext(previous_dpi);
    }
    let [live, animation] = CAPTURES
        .take()
        .expect("both native paint surfaces must be sampled");
    let cloak = CLOAK_AT_SHOW
        .take()
        .expect("the opening cloak state must be sampled");
    assert_eq!(cloak & 1, 1, "the first native surface must be cloaked");
    // A newly cloaked popup can have a clipped window DC before its first
    // paint. The cloak and later visible draw are checked on every run.
    if let Some((native, screen)) = FIRST_SHOW.take() {
        eprintln!("first show: cloak={cloak}, native={native:06x}, screen={screen:06x}");
        assert_eq!(native, LIGHT_EDGE);
        assert_ne!(
            screen, LIGHT_EDGE,
            "the white frame must not reach the display"
        );
    }
    for (surface, sample) in [("window", live), ("animation", animation)] {
        eprintln!("{surface}: {sample:06x?}");
        assert_eq!(
            sample.before,
            [[
                NATIVE_LINE,
                NATIVE_LINE,
                LIGHT_EDGE,
                LIGHT_EDGE,
                DARK_FACE,
                DARK_FACE
            ]; 4],
            "{surface}: the injected white edge must be present during native paint"
        );
        assert_eq!(
            sample.after,
            [[
                NATIVE_LINE,
                NATIVE_LINE,
                DARK_FACE,
                DARK_FACE,
                DARK_FACE,
                DARK_FACE
            ]; 4],
            "{surface}: the white edge must be repaired before native paint returns"
        );
    }
}
