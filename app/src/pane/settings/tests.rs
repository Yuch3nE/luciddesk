use super::*;
use crate::pane::native_graphics::GpuDevice;
use std::cell::Cell;

fn settings_background(color: u32) -> windows_window::Window {
    let background = windows_window::Window::new("Settings background")
        .style(WS_POPUP)
        .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
        .on_message(move |raw, message, _, _| {
            if message != WM_PAINT {
                return None;
            }
            unsafe {
                let hwnd = raw.cast();
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &raw mut paint);
                let brush = CreateSolidBrush(color);
                FillRect(dc, &paint.rcPaint, brush);
                DeleteObject(brush);
                EndPaint(hwnd, &paint);
            }
            Some(0)
        })
        .create()
        .unwrap();
    let expected = centered_bounds(
        opening_screen(None).unwrap(),
        (DEFAULT_WIDTH, DEFAULT_HEIGHT),
    );
    let center = (expected.left + expected.right) / 2;
    unsafe {
        assert_ne!(
            SetWindowPos(
                background.hwnd().cast(),
                HWND_TOPMOST,
                center - 150,
                expected.top - 120,
                300,
                300,
                SWP_SHOWWINDOW | SWP_NOACTIVATE
            ),
            0
        );
        UpdateWindow(background.hwnd().cast());
    }
    for _ in 0..16 {
        windows_window::pump();
        unsafe { windows::Win32::Graphics::Dwm::DwmFlush().unwrap() };
    }
    background
}

fn sample_settings_frames(hwnd: windows_sys::Win32::Foundation::HWND) -> Vec<[u32; 2]> {
    unsafe {
        let mut bounds = windows_sys::Win32::Foundation::RECT::default();
        assert_ne!(GetWindowRect(hwnd, &raw mut bounds), 0);
        let x = i32::midpoint(bounds.left, bounds.right);
        let y = bounds.top + 22;
        assert_ne!(
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE
            ),
            0
        );
        let start = std::time::Instant::now();
        let mut frames = Vec::new();
        // Capture both pixels in one blit. Separate screen reads can straddle
        // a composition boundary and mix two different animation frames.
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, 1, 84);
        let previous = SelectObject(dc, bitmap);
        while start.elapsed().as_millis() < 450 {
            windows_window::pump();
            windows::Win32::Graphics::Dwm::DwmFlush().unwrap();
            assert_ne!(BitBlt(dc, 0, 0, 1, 84, screen, x, y, SRCCOPY), 0);
            let title = GetPixel(dc, 0, 0);
            let page = GetPixel(dc, 0, 83);
            assert_ne!(title, u32::MAX);
            assert_ne!(page, u32::MAX);
            frames.push([title, page]);
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        SelectObject(dc, previous);
        DeleteObject(bitmap);
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
        frames
    }
}

#[test]
#[ignore = "Samples the first visible frames of the settings window on an interactive desktop"]
fn glass_settings_cold_open() {
    const BACKGROUND: u8 = 0xd0;
    let _sta = crate::pane::test_support::apartment();
    for pass in 0..2 {
        // Drop the graphics caches between the two openings, not just the HWND.
        let _graphics = crate::pane::native_graphics::GraphicsLifetime;
        let state = Rc::new(RefCell::new(super::super::tests::test_state()));
        let color = u32::from(BACKGROUND) * 0x01_01_01;
        let _background = settings_background(color);
        state
            .borrow_mut()
            .workspace
            .set_appearance(PanelTheme::Dark, Backdrop::LiquidGlass);
        host::show_at(&state, PanelId::new(1), GENERAL_PAGE).unwrap();
        let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
        let cold = sample_settings_frames(hwnd);
        // Restore directly through Windows without re-selecting the page or
        // activating through show_at. Keep the same background across minimize.
        unsafe {
            let mut bounds = windows_sys::Win32::Foundation::RECT::default();
            assert_ne!(GetWindowRect(hwnd, &raw mut bounds), 0);
            let x = i32::midpoint(bounds.left, bounds.right);
            SendMessageW(hwnd, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
            assert_ne!(IsIconic(hwnd), 0);
            // IsIconic is already true while the minimize animation still
            // crosses our sample points. Wait for the actual background.
            let started = std::time::Instant::now();
            loop {
                windows_window::pump();
                windows::Win32::Graphics::Dwm::DwmFlush().unwrap();
                let screen = GetDC(std::ptr::null_mut());
                let title = GetPixel(screen, x, bounds.top + 22);
                let page = GetPixel(screen, x, bounds.top + 105);
                ReleaseDC(std::ptr::null_mut(), screen);
                if title == color && page == color {
                    break;
                }
                assert!(started.elapsed().as_secs() < 2, "minimize did not clear the window");
            }
            SendMessageW(hwnd, WM_SYSCOMMAND, SC_RESTORE as usize, 0);
            assert_eq!(IsIconic(hwnd), 0);
            if !windows_before_11() {
                assert_ne!(SendMessageW(hwnd, INSPECT_STARTUP, 2, 0), 0);
            }
        }
        let restored = sample_settings_frames(hwnd);
        unsafe {
            assert_eq!(SendMessageW(hwnd, INSPECT_STARTUP, 2, 0), 0);
            luciddesk_window::composition::set_window_transitions(hwnd, false);
            SendMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        windows_window::pump();
        assert!(state.borrow().settings.is_none());
        // Only the live glass veil should pick up the background color.
        let expected = if windows_before_11() {
            44
        } else {
            let veil = luciddesk_window::materials::glass::window_glass_veil(true);
            let alpha = u16::from(veil.A);
            ((u16::from(veil.R) * alpha + u16::from(BACKGROUND) * (255 - alpha) + 127) / 255) as u8
        };
        for (phase, samples) in [("cold", cold), ("restore", restored)] {
            let frames: Vec<_> = samples.iter().map(|&[t, p]| [t as u8, p as u8]).collect();
            let [title, page] = *frames.last().unwrap();
            if windows_before_11() {
                assert!(title.abs_diff(expected) <= 2 && page.abs_diff(expected) <= 3, "{frames:?}");
            }
            assert!(
                title.abs_diff(expected) <= 8 && page < 185,
                "{phase} pass {pass}, expected title near {expected}: {frames:?}"
            );
            for [t, p] in frames.iter().copied() {
                assert!(!(p < 200 && t >= 206), "{phase} content before glass: {frames:?}");
                assert!(t >= title.saturating_sub(5), "{phase} dark flash: {frames:?}");
            }
            assert!(
                frames.windows(2).all(|pair| pair[1][0] <= pair[0][0].saturating_add(5)),
                "{phase} glass disappeared during reveal: {frames:?}"
            );
        }
    }
}

#[test]
#[ignore = "Samples live settings backdrops on an interactive desktop"]
fn settings_reopen_over_changed_background() {
    let _sta = crate::pane::test_support::apartment();
    let _graphics = crate::pane::native_graphics::GraphicsLifetime;
    // GDI COLORREF stores red in the low byte.
    const RED: u32 = 0x3030e0;
    const BLUE: u32 = 0xe03030;
    for material in [Backdrop::Acrylic, Backdrop::LiquidGlass] {
        let state = Rc::new(RefCell::new(super::super::tests::test_state()));
        state
            .borrow_mut()
            .workspace
            .set_appearance(PanelTheme::Dark, material);
        let mut backgrounds = Vec::new();
        // Restore over blue, reopen over red, then cover only part of the
        // visible window and bring it back to the front without minimizing.
        let colors = [RED, BLUE, RED, BLUE, RED];
        for (pass, color) in colors.into_iter().enumerate() {
            backgrounds.push(settings_background(color));
            let previous = state.borrow().settings.as_ref().map(|window| window.hwnd());
            if pass > 2 {
                let hwnd = previous.unwrap();
                assert_eq!(unsafe { IsIconic(hwnd) }, 0);
                assert_ne!(unsafe { IsWindowVisible(hwnd) }, 0);
                let mut rect = windows_sys::Win32::Foundation::RECT::default();
                unsafe {
                    assert_ne!(GetWindowRect(hwnd, &raw mut rect), 0);
                    let dc = GetDC(std::ptr::null_mut());
                    let pixel = GetPixel(dc, (rect.left + rect.right) / 2, rect.top + 22);
                    ReleaseDC(std::ptr::null_mut(), dc);
                    assert_eq!(pixel, color, "expected a partial cover before activation");
                }
            }
            host::show_at(&state, PanelId::new(1), GENERAL_PAGE).unwrap();
            let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
            if let Some(previous) = previous {
                assert_eq!(previous, hwnd);
            }
            let frames = sample_settings_frames(hwnd);
            if windows_before_11() {
                // A hidden frame can still show the test background. The
                // revealed window must settle on the opaque dark fallback.
                for &pixel in frames.iter().flatten() {
                    let [r, g, b, _] = pixel.to_le_bytes();
                    assert!(pixel == color || (r == g && g == b),
                        "{material:?} pass {pass}: {frames:06x?}");
                }
                for &pixel in frames.last().unwrap() {
                    assert!((pixel as u8).abs_diff(44) <= 3, "{material:?} pass {pass}: {frames:06x?}");
                }
            } else {
                assert!(
                    frames.iter().flatten().all(|pixel| {
                        let red = *pixel as u8;
                        let blue = (*pixel >> 16) as u8;
                        if color == RED { red > blue } else { blue > red }
                    }),
                    "{material:?} pass {pass}: {frames:06x?}"
                );
            }
            assert_ne!(
                *frames.last().unwrap(),
                [color; 2],
                "settings never became visible"
            );
            if pass == 0 {
                unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
                assert_ne!(unsafe { IsIconic(hwnd) }, 0);
            } else if pass == 1 || pass == colors.len() - 1 {
                unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0) };
                windows_window::pump();
                assert!(state.borrow().settings.is_none());
            }
        }
    }
}

#[test]
#[ignore = "Samples composed window corners on the interactive desktop"]
fn settings_organizer_and_desktop_pane_corners_blend_with_the_desktop() {
    let _sta = crate::pane::test_support::apartment();
    let _graphics = crate::pane::native_graphics::GraphicsLifetime;
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    let area = luciddesk_window::enumerate_monitors().into_iter()
        .find(|monitor| monitor.primary).unwrap().work_area;
    let white = windows_window::Window::new("Corner test background")
        .style(WS_POPUP)
        .ex_style(WS_EX_TOOLWINDOW)
        .on_message(|raw, message, _, _| {
            if message != WM_PAINT {
                return None;
            }
            unsafe {
                let hwnd = raw.cast();
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &raw mut paint);
                let brush = CreateSolidBrush(0xffffff);
                FillRect(dc, &paint.rcPaint, brush);
                DeleteObject(brush);
                EndPaint(hwnd, &paint);
            }
            Some(0)
        })
        .create().unwrap();
    unsafe {
        assert_ne!(SetWindowPos(white.hwnd().cast(), HWND_TOPMOST, area.x, area.y,
            area.width, area.height, SWP_SHOWWINDOW | SWP_NOACTIVATE), 0);
    }
    let verify = |hwnd, name: &str, backdrop| unsafe {
        assert_ne!(SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE), 0);
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(400);
        while std::time::Instant::now() < deadline {
            windows_window::pump();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        windows::Win32::Graphics::Dwm::DwmFlush().unwrap();
        let mut bounds = windows_sys::Win32::Foundation::RECT::default();
        assert_ne!(GetWindowRect(hwnd, &raw mut bounds), 0);
        let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd).max(96);
        let radius = luciddesk_ui::control_style::WINDOW_RADIUS * dpi as f32 / 96.0;
        let cap = radius.ceil() as i32;
        let screen = GetDC(std::ptr::null_mut());
        let pixel = |x, y| GetPixel(screen, bounds.left + x, bounds.top + y);
        let outside = [pixel(-2, -2), pixel(0, 0), pixel(1, 1)];
        let interior = pixel(cap, cap);
        let blended = (0..cap).any(|y| (0..cap).any(|x| {
            let dx = radius - (x as f32 + 0.5);
            let dy = radius - (y as f32 + 0.5);
            let distance = dx.max(0.0).hypot(dy.max(0.0)) - radius;
            (-0.4..0.4).contains(&distance)
                && pixel(x, y).to_le_bytes()[..3].iter().all(|component| (70..240).contains(component))
        }));
        ReleaseDC(std::ptr::null_mut(), screen);
        assert_eq!(outside, [0xffffff; 3], "{name} {backdrop:?}: corner background");
        assert_ne!(interior, 0xffffff, "{name} {backdrop:?}: window interior");
        assert!(blended, "{name} {backdrop:?}: missing intermediate edge coverage");
    };
    for backdrop in [Backdrop::Solid { color: 0x202020, opacity: 1.0 }, Backdrop::Mica, Backdrop::Acrylic] {
        state.borrow_mut().workspace.set_appearance(PanelTheme::Dark, backdrop);
        host::show_at(&state, PanelId::new(1), 13).unwrap();
        let settings = state.borrow().settings.as_ref().unwrap().hwnd().cast();
        verify(settings, "Settings", backdrop);
        unsafe { SendMessageW(settings, WM_CLOSE, 0, 0); }
        classification::show_rules(&state).unwrap();
        let organizer = state.borrow().organizer.as_ref().unwrap().hwnd().cast();
        verify(organizer, "Organizer", backdrop);
        unsafe { SendMessageW(organizer, WM_CLOSE, 0, 0); }

        let desktop = Rc::new(RefCell::new(super::super::tests::test_state()));
        {
            let mut desktop = desktop.borrow_mut();
            desktop.workspace.set_appearance(PanelTheme::Dark, backdrop);
            desktop.workspace.set_pane_options(luciddesk_core::PaneOptions {
                corner_radius: luciddesk_ui::control_style::WINDOW_RADIUS,
                ..Default::default()
            });
            desktop.workspace.panel_mut(PanelId::new(1)).unwrap().set_always_on_top(true);
        }
        crate::pane::create_view(&desktop, PanelId::new(1)).unwrap();
        let hwnd = desktop.borrow().views[0].window.hwnd().cast();
        unsafe {
            assert_ne!(SetWindowPos(hwnd, HWND_TOPMOST, area.x + 100, area.y + 100,
                400, 260, SWP_SHOWWINDOW | SWP_NOACTIVATE), 0);
        }
        verify(hwnd, "Desktop pane", backdrop);
    }
}

#[test]
fn settings_program_probes_resume_after_activation_hide_and_minimize() {
    let _sta = crate::pane::test_support::apartment();
    let _graphics = crate::pane::native_graphics::GraphicsLifetime;
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    host::show_at(&state, PanelId::new(1), 3).unwrap();
    let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
    let send = |msg, wp| unsafe { SendMessageW(hwnd, msg, wp, 0) };
    let take_wake = || unsafe {
        let mut message = MSG::default();
        PeekMessageW(&raw mut message, hwnd, wake::READY, wake::READY, PM_REMOVE) != 0
    };
    // Windows 10 posts PREPARE_REVEAL before showing the window. Stop at
    // visibility so the first probe notification is still queued.
    crate::pane::test_support::pump_until(|| unsafe { IsWindowVisible(hwnd) != 0 }, "settings remained hidden");
    assert!(take_wake(), "visible preview must start before activation");
    send(WM_ACTIVATE, WA_ACTIVE as usize);
    for (pause, resume) in [(SW_HIDE, SW_SHOWNOACTIVATE), (SW_MINIMIZE, SW_RESTORE)] {
        unsafe { ShowWindow(hwnd, pause); }
        send(WM_TIMER, PROGRAM_PROBE_TIMER);
        assert!(!take_wake(), "paused settings must not request another probe");
        unsafe { ShowWindow(hwnd, resume); }
        send(WM_ACTIVATE, WA_ACTIVE as usize);
        assert!(take_wake(), "restoring settings must immediately request a probe");
    }
    send(SELECT_TEST_PAGE, 4);
    assert!(take_wake(), "switching to Everything requests its own probe");
    send(SELECT_TEST_PAGE, 0);
    send(WM_TIMER, PROGRAM_PROBE_TIMER);
    assert!(!take_wake(), "other pages must not request program probes");

    send(WM_ACTIVATE, WA_INACTIVE as usize);
    send(SELECT_TEST_PAGE, 4);
    assert!(take_wake(), "Everything can check while inactive");
    send(SELECT_TEST_PAGE, 3);
    assert!(take_wake(), "preview can check while inactive");
    send(WM_PAINT, 0);
    assert!(!take_wake(), "painting must not request a duplicate check");
    send(wake::READY, 0);
    assert!(peek::has_availability_worker());
    send(WM_ACTIVATE, WA_INACTIVE as usize);
    assert!(peek::has_availability_worker());
    send(WM_ACTIVATE, WA_ACTIVE as usize);
    assert!(peek::has_availability_worker());
    send(WM_ACTIVATE, WA_INACTIVE as usize);
    send(SELECT_TEST_PAGE, 4);
    assert!(!peek::has_availability_worker());
    send(SELECT_TEST_PAGE, 3);
    send(wake::READY, 0);
    send(WM_TIMER, PROGRAM_PROBE_TIMER);
    assert!(peek::has_availability_worker());
    send(SELECT_TEST_PAGE, 0);
    assert!(!peek::has_availability_worker());
    send(WM_CLOSE, 0);
}

#[test]
fn visible_settings_collects_results_and_refreshes_without_activation() {
    use std::time::{Duration, Instant};

    let _sta = crate::pane::test_support::apartment();
    let _graphics = crate::pane::native_graphics::GraphicsLifetime;
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    let _stopped = everything_settings::everything_running_for_test(false);
    host::show_at(&state, PanelId::new(1), EVERYTHING_SEARCH_PAGE).unwrap();
    let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
    let dispatch_ready = || unsafe {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut message = MSG::default();
        while PeekMessageW(&raw mut message, hwnd, wake::READY, wake::READY, PM_REMOVE) == 0 {
            assert!(Instant::now() < deadline, "missing program status notification");
            std::thread::sleep(Duration::from_millis(1));
        }
        DispatchMessageW(&raw const message);
    };
    crate::pane::test_support::pump_until(|| unsafe { IsWindowVisible(hwnd) != 0 }, "settings remained hidden");
    dispatch_ready();
    unsafe { SendMessageW(hwnd, WM_ACTIVATE, WA_INACTIVE as usize, 0); }
    dispatch_ready();
    assert_eq!(everything_settings::cached_availability(), Some(false));

    let _running = everything_settings::everything_available_for_test();
    host::refresh_programs(EVERYTHING_SEARCH_PAGE);
    unsafe { SendMessageW(hwnd, REFRESH_SNAPSHOT, 0, 0); }
    dispatch_ready();
    dispatch_ready();
    assert_eq!(everything_settings::cached_availability(), Some(true));
    unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
}

#[test]
fn global_settings_follow_the_source_once_and_preserve_window_state() {
    use windows_sys::Win32::Foundation::RECT;
    let _sta = crate::pane::test_support::apartment();
    let _graphics = crate::pane::native_graphics::GraphicsLifetime;
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    let id = PanelId::new(1);
    create_view(&state, id).unwrap();
    let source = panel_window::panel_hwnd(&state.borrow(), id).unwrap();
    if let Some(other) = luciddesk_window::enumerate_monitors().iter().find(|m| !m.primary) {
        unsafe {
            assert_ne!(SetWindowPos(source, std::ptr::null_mut(), other.work_area.x, other.work_area.y,
                360, 240, SWP_NOZORDER | SWP_NOACTIVATE), 0);
        }
    }
    let screen = luciddesk_window::PlacementScreen::for_window(source as isize).unwrap();
    let expected = centered_bounds(screen, (DEFAULT_WIDTH, DEFAULT_HEIGHT));
    show(&state, id).unwrap();
    let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
    crate::pane::test_support::wait_until_revealed(hwnd);
    unsafe {
        let mut bounds = RECT::default();
        assert_ne!(GetWindowRect(hwnd, &raw mut bounds), 0);
        assert_eq!((bounds.left, bounds.top, bounds.right, bounds.bottom),
            (expected.left, expected.top, expected.right, expected.bottom));
        let work = screen.work;
        assert_ne!(SetWindowPos(hwnd, std::ptr::null_mut(), work.left, work.top, 0, 0,
            SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER), 0);
        show_home(&state, None).unwrap();
        assert_ne!(GetWindowRect(hwnd, &raw mut bounds), 0);
        assert_eq!((bounds.left, bounds.top), (work.left, work.top));
        SendMessageW(hwnd, WM_SYSCOMMAND, SC_MAXIMIZE as usize, 0);
        show(&state, id).unwrap();
        assert_ne!(IsZoomed(hwnd), 0);
        ShowWindow(hwnd, SW_MINIMIZE);
        assert_ne!(IsIconic(hwnd), 0);
        show_home(&state, None).unwrap();
        assert_eq!(IsIconic(hwnd), 0);
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
        // A tray command has a source HWND but no panel ID.
        show_home(&state, Some(source)).unwrap();
        let home = state.borrow().settings.as_ref().unwrap().hwnd().cast();
        assert_ne!(GetWindowRect(home, &raw mut bounds), 0);
        assert_eq!((bounds.left, bounds.top), (expected.left, expected.top));
        SendMessageW(home, WM_CLOSE, 0, 0);
    }
}

#[test]
fn settings_menu_entries_open_their_pages_in_the_same_window() {
    let _sta = crate::pane::test_support::apartment();
    let _graphics = crate::pane::native_graphics::GraphicsLifetime;
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    let desktop = PanelId::new(1);
    let folder = PanelId::new(2);
    let search = PanelId::new(3);
    {
        let mut app = state.borrow_mut();
        app.workspace.panel_mut(folder).unwrap().set_folder(Some("C:/".into()));
        let mut panel = Panel::new(search, "Search", RectDip::default());
        panel.set_search(true);
        app.workspace.add_panel(panel).unwrap();
    }
    let window = || state.borrow().settings.as_ref().unwrap().hwnd().cast();
    let page = |hwnd| unsafe { SendMessageW(hwnd, INSPECT_PAGE, 0, 0) };
    handle(&state, desktop, Event::Settings).unwrap();
    let hwnd = window();
    assert_eq!(page(hwnd), PANEL_LAYOUT_PAGE as isize);
    for (id, expected) in [(folder, FOLDER_PANELS_PAGE), (search, EVERYTHING_SEARCH_PAGE)] {
        handle(&state, id, Event::Settings).unwrap();
        assert_eq!(window(), hwnd);
        assert_eq!(page(hwnd), expected as isize);
    }
    show_home(&state, None).unwrap();
    assert_eq!(window(), hwnd);
    assert_eq!(page(hwnd), GENERAL_PAGE as isize);
    unsafe {
        assert_ne!(SendMessageW(hwnd, INSPECT_STARTUP, 0, 0), 0);
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
    }
    show_home(&state, None).unwrap();
    assert_eq!(page(window()), GENERAL_PAGE as isize);
    unsafe { SendMessageW(window(), WM_CLOSE, 0, 0); }
}

#[test]
fn settings_language_change_updates_title_independently_of_snapshot_probe() {
    let _sta = crate::pane::test_support::apartment();
    let _graphics = crate::pane::native_graphics::GraphicsLifetime;
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    crate::i18n::with_locale(0, || {
        host::show_at(&state, PanelId::new(1), GENERAL_PAGE).unwrap();
        let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
        let title = || luciddesk_ui::native_edit::text(hwnd);
        let original = title();
        assert_eq!(original, crate::i18n::text("ui-luciddesk-settings"));

        crate::i18n::with_locale(2, || {
            unsafe { SendMessageW(hwnd, INSPECT_SNAPSHOT_READS, 0, 0); }
            assert_eq!(title(), original);
            unsafe { SendMessageW(hwnd, crate::i18n::CHANGED, 0, 0); }
            assert_eq!(title(), crate::i18n::text("ui-luciddesk-settings"));
        });
        unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
    });
}

#[test]
fn settings_snapshot_skips_pointer_animation_and_erase_until_preferences_change() {
    let _sta = crate::pane::test_support::apartment();
    let _graphics = crate::pane::native_graphics::GraphicsLifetime;
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    host::show_at(&state, PanelId::new(1), 13).unwrap();
    let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
    let reads = || unsafe { SendMessageW(hwnd, INSPECT_SNAPSHOT_READS, 0, 0) };
    unsafe {
        assert_ne!(SendMessageW(hwnd, INSPECT_STARTUP, 0, 0), 0,
            "opening directly on General should start a startup query");
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        let initial = reads();
        assert!(initial > 0);
        for _ in 0..12 {
            SendMessageW(hwnd, WM_MOUSEMOVE, 0, (130 << 16) | 400);
            SendMessageW(hwnd, WM_TIMER, CONTROL_MOTION_TIMER, 0);
            assert_eq!(SendMessageW(hwnd, WM_ERASEBKGND, 0, 0), 1);
            SendMessageW(hwnd, WM_PAINT, 0, 0);
        }
        assert_eq!(reads(), initial);

        let owner = state.borrow_mut();
        owner.store.save_preference("language", "ja").unwrap();
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        assert_eq!(reads(), initial, "reentrant paint keeps the last complete snapshot");
        drop(owner);
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        assert_eq!(reads(), initial + 1);
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        assert_eq!(reads(), initial + 1);
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}

#[test]
fn reorder_uses_icon_fonts_and_preserves_enabled_actions() {
    use luciddesk_ui::control_style::{ARROW_DOWN, ARROW_UP};

    let mut scene = Scene::empty(Backdrop::Mica, 24.0, 0.0);
    SettingsForm::continuation(&mut scene, 640.0, 24.0).reorder("Rows", vec![
        ("One".into(), None, Some(Action::Page(8))),
        ("Two".into(), Some(Action::Page(9)), None),
    ]);

    let [first_up, first_down, second_up, second_down] = scene.controls.as_slice() else {
        panic!("Expected one button per direction and row");
    };
    assert!(matches!(first_up.kind, ControlKind::IconButton(ARROW_UP)) && !first_up.enabled);
    assert!(matches!(first_down.kind, ControlKind::IconButton(ARROW_DOWN)) && first_down.enabled);
    assert!(matches!(first_down.action, Action::Page(8)));
    assert!(matches!(second_up.kind, ControlKind::IconButton(ARROW_UP)) && second_up.enabled);
    assert!(matches!(second_up.action, Action::Page(9)));
    assert!(matches!(second_down.kind, ControlKind::IconButton(ARROW_DOWN)) && !second_down.enabled);
}

#[test]
fn diagnostics_uses_one_dropdown_with_the_current_level_and_all_five_options() {
    let mut body = scene(
        800.0,
        560.0,
        usize::MAX,
        false,
        (PanelTheme::Light, Backdrop::Mica),
        Default::default(),
    );
    let before = body.controls.len();
    let mut form = SettingsForm::new(&mut body, 800.0, "");
    form.diagnostics();
    form.dropdown("Empty", "", vec![]);
    let controls = &body.controls[before..];
    assert_eq!(controls.len(), 2);
    let control = &controls[0];
    assert!(matches!(control.kind, ControlKind::Combo));
    assert!(control.label.contains(luciddesk_diagnostics::level().label()));
    let Action::Dropdown(options) = &control.action else {
        panic!("Expected dropdown");
    };
    assert_eq!(
        options
            .iter()
            .map(|(label, _, _)| label.as_str())
            .collect::<Vec<_>>(),
        ["log-level-error", "log-level-warn", "log-level-info", "log-level-debug", "log-level-trace"].map(crate::i18n::text)
    );
    assert_eq!(
        options.iter().filter(|(_, _, selected)| *selected).count(),
        1
    );
    for (label, action, selected) in options.iter() {
        let Action::LogLevel(level) = action else {
            panic!("Expected log level");
        };
        assert!(label.contains(level.label()));
        assert_eq!(*selected, *level == luciddesk_diagnostics::level());
    }
    assert!(!controls[1].enabled);
}

// Drive the live picker through its HWND, including when the test runs in the background.
fn drive_dropdown(
    hwnd: windows_sys::Win32::Foundation::HWND,
    keys: Vec<u16>,
    open: impl FnOnce(),
) {
    let completed = Rc::new(Cell::new(false));
    let observed = Rc::clone(&completed);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let driver = windows_window::Window::new("Dropdown test driver")
        .style(WS_POPUP)
        .size(1, 1)
        .ex_style(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
        .on_message(move |_, message, _, lp| {
            if unsafe { luciddesk_window::visibility::defer_show(message, lp, false) } || message == WM_DESTROY {
                return Some(0);
            }
            if message != WM_TIMER { return None; }
            // The nested popup loop can block the outer pump until dismissed.
            if std::time::Instant::now() >= deadline {
                observed.set(false);
                controls::cancel_dropdown(hwnd);
                return Some(0);
            }
            if observed.get() { return None; }
            if controls::has_dropdown(hwnd)
                && let Some(popup) = crate::pane::test_support::interactive_popup(hwnd)
                && unsafe { GetActiveWindow() } == popup
            {
                let posted = keys.iter().all(|&key| unsafe {
                    PostMessageW(popup, WM_KEYDOWN, usize::from(key), 0) != 0
                });
                observed.set(posted);
            }
            Some(0)
        })
        .create()
        .unwrap();
    assert_ne!(unsafe { SetTimer(driver.hwnd().cast(), 1, 25, None) }, 0);
    open();
    while std::time::Instant::now() < deadline {
        // The picker runs a nested loop, then posts its selection back to the owner.
        windows_window::pump();
        if completed.get() && !controls::has_dropdown(hwnd) { break; }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    unsafe { KillTimer(driver.hwnd().cast(), 1); }
    assert!(completed.get(), "the active dropdown did not receive test input before timeout");
    assert!(!controls::has_dropdown(hwnd), "dropdown did not close after input");
}

#[test]
#[ignore = "Opens settings and dropdown menus on the interactive desktop"]
fn native_log_level_dropdown_cancels_and_saves_after_the_popup_returns() {
    use luciddesk_diagnostics::{Level, level, set_level};
    let _sta = crate::pane::test_support::apartment();
    let directory = tempfile::tempdir().unwrap();
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    state.borrow_mut().store =
        WorkspaceStore::open(&directory.path().join("workspace.db")).unwrap();
    luciddesk_diagnostics::initialize(
        &directory.path().join("workspace.db"),
        "test",
        "test",
        String::new,
    );
    struct RestoreLevel(Level);
    impl Drop for RestoreLevel {
        fn drop(&mut self) {
            set_level(self.0);
        }
    }
    let _restore = RestoreLevel(level());
    set_level(Level::Error);
    let original = state.borrow().store.preference("log_level").unwrap();
    host::show_at(&state, PanelId::new(1), 13).unwrap();
    let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
    // Wait for the composition reveal separately from foreground permission.
    // A visible window is not necessarily foreground when tests are launched
    // from a background terminal.
    windows_window::pump();
    let revealed = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while unsafe { SendMessageW(hwnd, INSPECT_STARTUP, 2, 0) } != 0 {
        assert!(std::time::Instant::now() < revealed, "settings did not finish revealing");
        windows_window::pump();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // A background test runner may not steal foreground. Activate the test
    // window with a real titlebar click, after checking the exact hit target.
    // Do not attach input queues, change foreground policy, or inject fake keys.
    {
        unsafe {
            let was_topmost = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST as isize != 0;
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let mut rect = windows_sys::Win32::Foundation::RECT::default();
            assert_ne!(GetWindowRect(hwnd, &raw mut rect), 0);
            let point = windows_sys::Win32::Foundation::POINT {
                x: (rect.left + rect.right) / 2,
                y: rect.top + (16.0 * GetDpiForWindow(hwnd) as f32 / 96.0) as i32,
            };
            assert_eq!(WindowFromPoint(point), hwnd, "activation click must hit the test window");
            assert_ne!(SetCursorPos(point.x, point.y), 0);
            let events = [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP].map(|flags| INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } },
            });
            assert_eq!(SendInput(events.len() as u32, events.as_ptr(), size_of::<INPUT>() as i32), 2);
            windows_window::pump();
            if !was_topmost {
                SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
    let started = std::time::Instant::now();
    let initial_foreground = unsafe { GetForegroundWindow() };
    let timeout = std::time::Duration::from_secs(5);
    while unsafe { GetForegroundWindow() } != hwnd && started.elapsed() < timeout {
        windows_window::pump();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    println!("titlebar activation: initial={initial_foreground:?} target={hwnd:?} elapsed_ms={}", started.elapsed().as_millis());
    assert_eq!(unsafe { GetForegroundWindow() }, hwnd,
        "settings did not obtain foreground before the deadline; activate the test window on the interactive desktop");
    let settled = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while unsafe { SendMessageW(hwnd, INSPECT_STARTUP, 0, 0) } != 0 {
        assert!(std::time::Instant::now() < settled, "startup query did not finish");
        unsafe { SendMessageW(hwnd, WM_TIMER, STARTUP_TIMER, 0); }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut body = scene(
        900.0,
        600.0,
        13,
        false,
        (PanelTheme::System, Backdrop::Mica),
        Default::default(),
    );
    layout::general(
        &mut body,
        900.0,
        layout::GeneralSettings {
            graphics: graphics::View::default(),
            startup: (if unsafe { SendMessageW(hwnd, INSPECT_STARTUP, 1, 0) } != 0 {
                crate::startup::Status::Off
            } else {
                crate::startup::Status::DisabledByUser
            })
            .into(),
            startup_busy: false,
            desktop_double_click: desktop_toggle::enabled(&state.borrow().store),
            show_panels_enabled: show_hotkey::enabled(&state.borrow().store),
            show_panels_shortcut: show_hotkey::settings(&state.borrow().store),
            cli_enabled: control::enabled(&state.borrow().store),
            skill_prompt_copied: false,
            language: "system",
        },
    );
    let body = with_titlebar(body, 900.0, false);
    let index = body
        .controls
        .iter()
        .position(|c| matches!(&c.action, Action::Dropdown(options) if options.iter().any(|(_, action, _)| matches!(action, Action::LogLevel(_)))))
        .unwrap();
    unsafe {
        for _ in body.controls[..=index].iter().filter(|c| c.enabled) {
            SendMessageW(hwnd, WM_KEYDOWN, VK_TAB as usize, 0);
        }
    }
    // Reactivating this HWND after an owned popup must not start a fresh query.
    unsafe { SendMessageW(hwnd, WM_ACTIVATE, WA_ACTIVE as usize, 0); }
    assert_eq!(unsafe { SendMessageW(hwnd, INSPECT_STARTUP, 0, 0) }, 0);
    for cancel in [true, false] {
        let keys = if cancel { vec![VK_ESCAPE] } else { vec![VK_DOWN, VK_DOWN, VK_RETURN] };
        drive_dropdown(hwnd, keys, || unsafe {
            SendMessageW(hwnd, WM_KEYDOWN, usize::from(if cancel { VK_RETURN } else { VK_F4 }), 0);
        });
        assert_eq!(level(), if cancel { Level::Error } else { Level::Info });
        assert_eq!(unsafe { GetForegroundWindow() }, hwnd, "popup must return foreground to settings");
        assert_eq!(unsafe { GetFocus() }, hwnd, "popup must return keyboard focus to settings");
        println!("dropdown cancel={cancel}: level={:?}, foreground and keyboard focus returned", level());
        assert_eq!(unsafe { SendMessageW(hwnd, INSPECT_STARTUP, 0, 0) }, 0,
            "log level interaction must not refresh the startup switch");
        assert_eq!(
            state
                .borrow()
                .store
                .preference("log_level")
                .unwrap()
                .as_deref(),
            if cancel { original.as_deref() } else { Some("info") }
        );
    }
    unsafe {
        SendMessageW(hwnd, WM_ACTIVATEAPP, 1, 0);
        assert_eq!(SendMessageW(hwnd, INSPECT_STARTUP, 0, 0), 1,
            "returning from another application must still refresh startup status");
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}

#[test]
fn desktop_layout_selects_one_mode_and_exposes_all_three_actions() {
    use layout_defaults::Mode;
    let modes = [Mode::Compact, Mode::Grid, Mode::Free];
    for arrangement in modes {
        let body = layout::scene_with_mica(
            900.0,
            600.0,
            PANEL_LAYOUT_PAGE,
            false,
            (PanelTheme::Dark, Backdrop::Acrylic),
            luciddesk_core::PaneOptions::default(),
            layout::SceneOptions { arrangement, ..Default::default() },
        );
        assert!(body.controls.iter().any(|control| {
            matches!(control.action, Action::Change(Event::SetShortcutArrows(next)) if next != control.selected)
        }));
        let controls: Vec<_> = body.controls.iter().filter_map(|c| {
            if let Action::LayoutDefaults(mode) = c.action {
                assert!(c.enabled);
                Some((mode, c.selected))
            } else {
                None
            }
        }).collect();
        assert_eq!(controls, modes.map(|mode| (mode, mode == arrangement)));
    }
}

#[test]
fn solid_defaults_follow_theme_until_a_color_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let store = luciddesk_storage::WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    for (dark, color) in [(true, 0x202020), (false, 0xe9edf2)] {
        assert_eq!(
            solid_style(&store, dark),
            Backdrop::Solid {
                color,
                opacity: 0.85
            }
        );
    }
    for color in [0x123456, 0xf3f3f3] {
        store.save_preference("solid_style", &format!("{color}|0.5")).unwrap();
        for dark in [false, true] {
            assert_eq!(solid_style(&store, dark), Backdrop::Solid { color, opacity: 0.5 });
        }
    }
}

#[test]
fn changing_font_releases_app_before_editor_destruction() {
    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    create_view(&state, PanelId::new(1)).unwrap();
    let mut cancelled = 0;
    actions::refresh_font_views(&state, |hwnd| {
        assert!(!hwnd.is_null());
        assert!(
            state.try_borrow_mut().is_ok(),
            "editor destruction must allow app reentry"
        );
        cancelled += 1;
    });
    assert_eq!(cancelled, 1);
}

#[test]
fn closing_settings_retries_without_consuming_pending_styles() {
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    let mut pending = PendingStyles {
        grid: Some(100.0),
        ..Default::default()
    };
    let owner = state.borrow_mut();
    assert!(!lifecycle::close(
        &state,
        std::ptr::null_mut(),
        &mut pending
    ));
    assert_eq!(pending.grid, Some(100.0));
    drop(owner);
}

#[test]
fn close_errors_are_reported_after_borrows_and_callback_return() {
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    let reported = Rc::new(std::cell::Cell::new(false));
    let observed = reported.clone();
    let callback_state = state.clone();
    let owner = state.borrow_mut();
    let localized = crate::i18n::with_locale(0, || crate::i18n::text("ui-desktop-read-failed"));
    let english = crate::i18n::english("ui-desktop-read-failed", &[]);
    report_close_errors(
        &[localized.into(), "grid failed".into()],
        move |message, details| {
            assert!(callback_state.try_borrow_mut().is_ok());
            assert_eq!(message, format!("{localized}\ngrid failed"));
            assert!(details.contains(&english));
            assert!(details.contains("grid failed"));
            assert!(!details.contains(localized));
            observed.set(true);
        },
    );
    assert!(!reported.get());
    drop(owner);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !reported.get() && std::time::Instant::now() < deadline {
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(reported.get());
    report_close_errors(&[], |_, _| panic!("no errors must not show a dialog"));
}

#[test]
fn minimized_settings_defer_layout_until_restore() {
    let _sta = crate::pane::test_support::apartment();
    let _graphics = crate::pane::native_graphics::GraphicsLifetime;
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    let directory = tempfile::tempdir().unwrap();
    state.borrow_mut().store = WorkspaceStore::open(&directory.path().join("workspace.db")).unwrap();
    host::show_at(&state, PanelId::new(1), 16).unwrap();
    let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
    crate::pane::test_support::wait_until_revealed(hwnd);
    let send = |msg, wp| unsafe { SendMessageW(hwnd, msg, wp, 0) };
    for page in [16, 6, 11] {
        send(SELECT_TEST_PAGE, page);
        send(WM_PAINT, 0);
        let editor = unsafe { GetPropW(hwnd, windows_sys::w!("LucidDesk.FontSearch")) };
        if page == 11 {
            assert_ne!(unsafe { IsWindowVisible(editor) }, 0, "font editor must start visible");
            unsafe {
                SetFocus(editor);
                SetWindowTextW(editor, windows_sys::w!("Segoe"));
            }
            assert_eq!(unsafe { GetFocus() }, editor);
        }
        unsafe { ShowWindow(hwnd, SW_MINIMIZE); }
        assert_ne!(unsafe { IsIconic(hwnd) }, 0);
        if page == 11 {
            assert_eq!(unsafe { IsWindowVisible(editor) }, 0, "font editor must hide with settings");
        }
        let reads = send(INSPECT_SNAPSHOT_READS, 0);
        send(REFRESH_SNAPSHOT, 0);
        send(WM_PAINT, 0);
        assert_eq!(send(INSPECT_SNAPSHOT_READS, 0), reads);
        unsafe { ShowWindow(hwnd, SW_RESTORE); }
        send(WM_PAINT, 0);
        assert_eq!(unsafe { IsIconic(hwnd) }, 0);
        assert_eq!(send(INSPECT_PAGE, 0), isize::try_from(page).unwrap());
        assert!(send(INSPECT_SNAPSHOT_READS, 0) > reads);
        if page == 11 {
            assert_ne!(unsafe { IsWindowVisible(editor) }, 0, "font editor must return on restore");
            assert_eq!(luciddesk_ui::native_edit::text(editor), "Segoe");
        }
    }
    send(WM_CLOSE, 0);
}

#[test]
fn settings_buttons_fit_transient_minimized_widths() {
    let _sta = crate::pane::test_support::apartment();
    // The shell can shrink the client below the sidebar width during Win+D.
    for inner in [-142.0, 0.0, 48.0, 84.0] {
        let mut body = Scene::empty(Backdrop::Mica, 244.0, TITLE_HEIGHT);
        let width = body.content_left + Tokens::MARGIN + 2.0 * Tokens::INSET + inner;
        let mut form = SettingsForm::new(&mut body, width, "");
        form.classification_overview(false, 0, 0, 0, true);
        form.undo_delete_bar("Deleted", "Undo", Action::Classification(classification::Command::UndoDelete), true);
        form.backup_overview(&recovery::View::default(), recovery::Policy::default());
        form.backup_undo_banner("before-restore.db".into());
        form.backup_record_row(&recovery::Record {
            path: "backup.db".into(),
            date: "2026-12-31 04:15".into(),
            kind: recovery::BackupKind::Manual,
            bytes: 1024,
        });
        let run = body.controls.iter().find(|c| matches!(c.action, Action::OpenOrganizer)).unwrap();
        assert_eq!(run.bounds.right - run.bounds.left, inner.max(0.0));
    }
}

#[test]
fn backup_in_progress_preserves_policy_controls_and_prevents_duplicate_jobs() {
    for enabled in [false, true] {
        let mut body = scene(
            800.0,
            MIN_HEIGHT - TITLE_HEIGHT,
            6,
            true,
            (PanelTheme::System, Backdrop::Mica),
            luciddesk_core::PaneOptions::default(),
        );

        let view = recovery::View {
            busy: true,
            ..Default::default()
        };
        layout::backup_page(
            &mut body,
            800.0,
            &view,
            recovery::Policy {
                enabled,
                ..Default::default()
            },
            false,
            false,
        );
        assert!(body.activity.is_some());
        let toggle = body
            .controls
            .iter()
            .find(|c| matches!(c.action, Action::BackupPolicy(_)))
            .unwrap();
        assert!(toggle.enabled);
        assert_eq!(toggle.selected, enabled);
        let policy_dropdowns: Vec<_> = body
            .controls
            .iter()
            .filter(|c| matches!(
                &c.action,
                Action::Dropdown(options)
                    if options.iter().any(|(_, action, _)| matches!(action, Action::BackupPolicy(_)))
            ))
            .collect();
        assert_eq!(policy_dropdowns.len(), if enabled { 2 } else { 0 });
        assert!(policy_dropdowns.iter().all(|c| c.enabled));
        assert!(
            !body
                .controls
                .iter()
                .find(|c| matches!(c.action, Action::Change(Event::CreateBackup)))
                .unwrap()
                .enabled
        );
    }
}

#[test]
fn backup_page_groups_overview_recent_policy_and_maintenance_in_every_language() {
    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            for busy in [false, true] {
                let mut body = scene(800.0, 560.0, 6, false,
                    (PanelTheme::Dark, Backdrop::Mica), Default::default());
                let undo = std::path::PathBuf::from("before-restore.db");
                let records = vec![
                    recovery::Record {
                        path: "manual-1.db".into(),
                        date: "2026-12-31 04:15".into(),
                        kind: recovery::BackupKind::Manual,
                        bytes: 14_200,
                    },
                    recovery::Record {
                        path: "auto-1.db".into(),
                        date: "2026-12-30 22:40".into(),
                        kind: recovery::BackupKind::Automatic,
                        bytes: 14_100,
                    },
                ];
                let view = recovery::View {
                    busy,
                    undo: Some(undo.clone()),
                    records: records.into(),
                    ..Default::default()
                };
                layout::backup_page(&mut body, 800.0, &view, Default::default(), false, false);
                let find = |predicate: fn(&Action) -> bool| {
                    body.controls.iter().find(|c| predicate(&c.action)).unwrap()
                };
                let create = find(|a| matches!(a, Action::Change(Event::CreateBackup)));
                let export = find(|a| matches!(a, Action::Change(Event::ExportBackup)));
                let open_backups = find(|a| matches!(a, Action::Change(Event::OpenBackups)));
                let rollback = body
                    .controls
                    .iter()
                    .find(|c| matches!(&c.action, Action::Change(Event::RestoreBackupPath(path)) if path == &undo))
                    .unwrap();
                let restore = find(|a| matches!(a, Action::Change(Event::RestoreBackup)));
                let view_all = find(|a| matches!(a, Action::Page(9)));
                let record_menu = find(|a| matches!(a, Action::BackupRecord(_)));
                let policy = body
                    .controls
                    .iter()
                    .rev()
                    .find(|c| matches!(
                        &c.action,
                        Action::Dropdown(options)
                            if options.iter().any(|(_, action, _)| matches!(action, Action::BackupPolicy(_)))
                    ))
                    .unwrap();
                let maintenance = find(|a| matches!(a, Action::BackupAdvanced));
                assert!(matches!(create.kind, ControlKind::PrimaryButton));
                assert!(matches!(rollback.kind, ControlKind::PrimaryButton));
                assert!(matches!(maintenance.kind, ControlKind::SectionDisclosure { .. }));
                assert!(create.bounds.bottom <= rollback.bounds.top);
                assert!(rollback.bounds.bottom <= restore.bounds.top);
                assert!(restore.bounds.bottom <= record_menu.bounds.top);
                assert!(record_menu.bounds.bottom <= policy.bounds.top);
                assert!(policy.bounds.bottom <= maintenance.bounds.top);
                for control in [create, export, rollback, restore, record_menu] {
                    assert_eq!(control.enabled, !busy);
                }
                for control in [open_backups, view_all, maintenance] {
                    assert!(control.enabled);
                }
                for pair in body.cards.windows(2) {
                    assert!(pair[0].bottom <= pair[1].top, "backup cards overlap");
                }
                assert!(body.text.iter().any(|(_, text, _)| text ==
                    crate::i18n::text("ui-backups-contain-settings-and-layouts-not-your-actual-files")));
                if locale == 0 && !busy {
                    let mut expanded = scene(940.0, 640.0, 6, false,
                        (PanelTheme::Dark, Backdrop::Mica), luciddesk_core::PaneOptions::default());
                    layout::backup_page(&mut expanded, 940.0, &view, recovery::Policy::default(), true, false);
                    let mut full = with_titlebar(expanded, 940.0, false);
                    full.scroll_to(940.0, 640.0, &mut 0.0);
                    let _apartment = crate::pane::test_support::apartment();
                    let painter = Painter::new().unwrap();
                    let device = GpuDevice::new_warp().unwrap();
                    for dark in [false, true] {
                        let bitmap = super::super::canvas::Offscreen::new(&device, 940, 640).unwrap();
                        painter.paint(&bitmap.target, &full, 940.0, 640.0, 1.0, dark,
                            false, None, None, &std::collections::HashMap::default()).unwrap();
                        assert!(bitmap.pixels().unwrap().as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255));
                    }
                }
            }
        });
    }
}

#[test]
fn backup_rows_target_the_displayed_snapshots_and_respect_busy_state() {
    for busy in [false, true] {
        let view = recovery::View {
            busy,
            records: (0..8).map(|i| recovery::Record {
                path: format!("manual-{i}.db").into(),
                date: format!("2026/12/31 00:0{i}"),
                kind: recovery::BackupKind::Manual,
                bytes: 4096,
            }).collect(),
            ..recovery::View::default()
        };
        for (page, offset, expected) in [(6, 0, 0..3), (9, 0, 0..6), (9, 6, 6..8)] {
            let mut body = scene(800.0, 560.0, page, false,
                (PanelTheme::Dark, Backdrop::Mica), luciddesk_core::PaneOptions::default());
            if page == 6 {
                layout::backup_page(&mut body, 800.0, &view, recovery::Policy::default(), true, false);
            } else {
                layout::backup_history(&mut body, 800.0, &view, offset);
            }
            let mut restore = Vec::new();
            let mut more = Vec::new();
            for control in &body.controls {
                match &control.action {
                    Action::Change(Event::RestoreBackupPath(path)) => {
                        assert_eq!(control.enabled, !busy);
                        restore.push(path);
                    }
                    Action::BackupRecord(path) => {
                        assert_eq!(control.enabled, !busy);
                        more.push(path);
                    }
                    Action::Change(Event::OpenBackups | Event::OpenConfigDirectory) => assert!(control.enabled),
                    Action::Change(Event::ReloadConfig) => assert_eq!(control.enabled, !busy),
                    Action::BackupPage(direction) => assert_eq!(control.enabled, (*direction < 0) == (offset > 0)),
                    _ => {}
                }
            }
            assert_eq!(restore, more);
            assert_eq!(restore, expected.map(|i| &view.records[i].path).collect::<Vec<_>>());
        }
    }
}

#[test]
fn backup_history_refresh_cancels_a_click_on_a_replaced_snapshot() {
    let history = |paths: [&str; 2]| {
        let view = recovery::View {
            records: paths.into_iter().map(|path| recovery::Record {
                path: path.into(),
                date: "2026/12/31 00:00".into(),
                kind: recovery::BackupKind::Manual,
                bytes: 4096,
            }).collect(),
            ..recovery::View::default()
        };
        let mut body = scene(800.0, 560.0, 9, false,
            (PanelTheme::Dark, Backdrop::Mica), luciddesk_core::PaneOptions::default());
        layout::backup_history(&mut body, 800.0, &view, 0);
        body
    };
    let before = history(["one.db", "two.db"]);
    let after = history(["new.db", "one.db"]);
    for (index, control) in before.controls.iter().enumerate() {
        let (Action::Change(Event::RestoreBackupPath(path)) | Action::BackupRecord(path)) = &control.action
            else { continue; };
        assert!(before.general_pointer_still_valid(&before, index));
        assert!(!after.general_pointer_still_valid(&before, index));
        let focus = after.general_focus(&before, index);
        if path.ends_with("one.db") {
            let moved = &after.controls[focus.unwrap()];
            assert!(matches!(&moved.action,
                Action::Change(Event::RestoreBackupPath(current)) | Action::BackupRecord(current) if current == path));
        } else {
            assert!(focus.is_none());
        }
    }
}

#[test]
fn failed_history_scan_does_not_claim_there_are_no_backups() {
    let view = recovery::View {
        status: recovery::Status::Failed(recovery::Message::key("backup-history-unavailable")),
        ..recovery::View::default()
    };
    for page in [6, 9] {
        let mut body = scene(800.0, 560.0, page, false,
            (PanelTheme::Dark, Backdrop::Mica), luciddesk_core::PaneOptions::default());
        if page == 6 {
            layout::backup_page(&mut body, 800.0, &view, recovery::Policy::default(), false, false);
        } else {
            layout::backup_history(&mut body, 800.0, &view, 0);
        }
        assert!(body.controls.iter().any(|c| matches!(c.action, Action::BackupStatus)));
        assert!(!body.text.iter().any(|(_, label, _)| label == crate::i18n::text("ui-no-backups")));
    }
}

#[test]
fn backup_offset_steps_back_to_last_valid_page_when_tail_records_are_removed() {
    assert_eq!(host::clamp_backup_offset(0, 0), 0);
    assert_eq!(host::clamp_backup_offset(6, 0), 0);
    assert_eq!(host::clamp_backup_offset(6, 6), 0);
    assert_eq!(host::clamp_backup_offset(12, 12), 6);
    assert_eq!(host::clamp_backup_offset(18, 7), 6);
    assert_eq!(host::clamp_backup_offset(6, 8), 6);
}

#[test]
fn backup_maintenance_shows_reload_success_on_the_reload_row() {
    let message = crate::i18n::text("configuration-reloaded");
    for reload_succeeded in [false, true] {
        let mut body = scene(800.0, 560.0, 6, false,
            (PanelTheme::Dark, Backdrop::Mica), Default::default());
        let view = recovery::View::default();
        layout::backup_page(&mut body, 800.0, &view, Default::default(), true, reload_succeeded);
        assert_eq!(body.text.iter().any(|(_, text, _)| text == message), reload_succeeded);
    }
}

#[test]
fn backup_history_and_reload_feedback_reset_on_navigation() {
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    let mut feedback = Some(Rc::new(Cell::new(true)));
    let previous = Rc::downgrade(feedback.as_ref().unwrap());
    let mut offset = 6;
    host::sync_backup_page(&state, 6, 6, &mut feedback, &mut offset);
    assert!(feedback.as_ref().unwrap().get());
    host::sync_backup_page(&state, 6, 9, &mut feedback, &mut offset);
    assert!(previous.upgrade().is_none());
    assert!(feedback.is_none());
    assert_eq!(offset, 0);
    offset = 12;
    host::sync_backup_page(&state, 9, 6, &mut feedback, &mut offset);
    assert_eq!(offset, 0);
}

#[test]
fn backup_status_and_history_use_the_current_language() {
    let view = recovery::View {
        status: recovery::Status::Failed(recovery::Message::key("backup-restore-state-changed")),
        records: vec![recovery::Record {
            path: "auto-1.db".into(),
            date: "2026/12/03 12:00".into(),
            kind: recovery::BackupKind::Automatic,
            bytes: 4096,
        }].into(),
        ..Default::default()
    };
    let english = crate::i18n::with_locale(2, || view.status.render());
    for locale in [0, 2] {
        crate::i18n::with_locale(locale, || {
            let mut body = scene(800.0, 560.0, 6, false,
                (PanelTheme::Dark, Backdrop::Mica), Default::default());
            layout::backup_page(&mut body, 800.0, &view, Default::default(), false, false);
            assert!(body.controls.iter().any(|c| matches!(c.action, Action::BackupStatus)));
            assert_eq!(view.status.render() == english, locale == 2);

            let mut history = scene(800.0, 560.0, 9, false,
                (PanelTheme::Dark, Backdrop::Mica), Default::default());
            layout::backup_history(&mut history, 800.0, &view, 0);
            assert!(history.controls.iter().any(|c| matches!(c.action, Action::BackupStatus)));
            assert!(history.text.iter().any(|(_, text, _)| text.starts_with(crate::i18n::text("ui-automatic"))));
        });
    }
}

#[test]
fn folder_modes_fit_minimum_window_and_show_current_choice() {
    for mode in [folder::EntryMode::Inline, folder::EntryMode::Explorer] {
        let mut body = scene(
            800.0,
            MIN_HEIGHT - TITLE_HEIGHT,
            8,
            false,
            (PanelTheme::System, Backdrop::Mica),
            luciddesk_core::PaneOptions::default(),
        );
        layout::folder_defaults(&mut body, 800.0, folder::Defaults::default(), mode);
        let s = with_titlebar(body, 800.0, false);
        for bounds in s
            .text
            .iter()
            .map(|(r, _, _)| r)
            .chain(s.controls.iter().map(|c| &c.bounds))
        {
            assert!(bounds.right <= 800.0);
        }
        let columns: Vec<_> = s.controls.iter()
            .filter(|c| matches!(c.kind, ControlKind::Checkbox)).collect();
        assert_eq!(columns.len(), 3);
        for (index, c) in columns.iter().enumerate() {
            assert!(c.enabled && c.selected);
            // The label is part of the same hit target as the box.
            assert!(s.accepts_pointer(c, c.bounds.right - 6.0, (c.bounds.top + c.bounds.bottom) / 2.0));
            let Action::FolderDefaults(next) = c.action else { panic!("column must update folder defaults") };
            assert_eq!(next.columns, folder::Defaults::default().columns ^ (1 << (index + 1)));
        }
        let (control, choices) = s.controls.iter().find_map(|c| match &c.action {
            Action::Dropdown(items) if items.iter().any(|(_, action, _)| matches!(action, Action::FolderEntryMode(_)))
                => Some((c, items)),
            _ => None,
        }).unwrap();
        assert!(matches!(control.kind, ControlKind::Combo));
        assert_eq!(choices.len(), 2);
        assert_eq!(choices.iter().filter(|item| item.2).count(), 1);
        assert!(choices.iter().any(|(label, action, selected)| *selected && label == &control.label
            && matches!(action, Action::FolderEntryMode(value) if *value == mode)));
        let color_toggles: Vec<_> = s.controls.iter()
            .filter(|c| matches!(c.action, Action::Change(Event::SetFolderTitleIconColor(_))))
            .collect();
        let [toggle] = color_toggles.as_slice() else { panic!("folder icon color toggle must appear once") };
        assert!(toggle.enabled);
        assert!(matches!(toggle.action, Action::Change(Event::SetFolderTitleIconColor(color)) if color != toggle.selected));
        let mut icons_body = scene(
            800.0,
            MIN_HEIGHT - TITLE_HEIGHT,
            8,
            false,
            (PanelTheme::System, Backdrop::Mica),
            luciddesk_core::PaneOptions::default(),
        );
        layout::folder_defaults(
            &mut icons_body,
            800.0,
            folder::Defaults { list: false, ..folder::Defaults::default() },
            mode,
        );
        assert!(
            !icons_body
                .controls
                .iter()
                .any(|c| matches!(c.kind, ControlKind::Checkbox))
        );
    }
}

#[test]
fn folder_defaults_update_only_inherited_views_and_columns() {
    let mut store = WorkspaceStore::open_in_memory().unwrap();
    let mut workspace = luciddesk_core::Workspace::new();
    let (first, second) = (PanelId::new(10), PanelId::new(11));
    for id in [first, second] {
        let mut panel = Panel::new(id, "folder", luciddesk_core::RectDip::default());
        panel.set_folder(Some(std::path::PathBuf::from(r"C:\first")));
        workspace.add_panel(panel).unwrap();
    }
    workspace.panel_mut(second).unwrap().set_list_view(true);
    store.save_workspace(&workspace).unwrap();
    store.save_preference("panel_folder_visible_columns:10", "3").unwrap();
    folder::Defaults { list: false, columns: 8 }.save(&store).unwrap();
    let loaded = store.load_workspace().unwrap();
    assert!(!loaded.panel(first).unwrap().list_view());
    assert!(loaded.panel(second).unwrap().list_view());
    assert_eq!(folder::column_selection(&store, first).unwrap(), (3, false));
    assert_eq!(folder::column_selection(&store, second).unwrap(), (9, true));
    let mut prefs = store.folder_preferences(second).unwrap();
    assert!(prefs.inherit_columns);
    assert_eq!(prefs.visible_columns, 9);
    prefs.sort_column = 2;
    store.save_workspace_with_folder_preferences(&loaded, None, &[(second, prefs)]).unwrap();
    folder::Defaults::default().save(&store).unwrap();
    assert!(store.load_workspace().unwrap().panel(first).unwrap().list_view());
    assert_eq!(folder::column_selection(&store, first).unwrap(), (3, false));
    assert_eq!(folder::column_selection(&store, second).unwrap(), (15, true));
    assert_eq!(store.folder_preferences(second).unwrap().sort_column, 2);
}

#[test]
fn grid_slider_centers_default_and_scales_in_both_directions() {
    assert_eq!(grid_slider_position(100.0), 0.5);
    assert_eq!(grid_slider_value(0.5), 100.0);
    assert_eq!(grid_slider_value(0.0), grid_range().0);
    assert_eq!(grid_slider_value(1.0), grid_range().1);
    for value in 50..=200 {
        assert_eq!(
            grid_slider_value(grid_slider_position(value as f32)),
            value as f32
        );
    }
    assert!(grid_slider_value(0.25) < 100.0);
    assert!(grid_slider_value(0.75) > 100.0);
}

#[test]
fn radius_drag_preserves_fractional_values() {
    let bounds = Rect::from_xywh(0.0, 0.0, 180.0, 34.0);
    let first = radius_from_pointer(bounds, 80.0);
    let next = radius_from_pointer(bounds, 81.0);
    assert!(first.fract() != 0.0);
    assert!(next > first && next - first < 1.0);
    assert_eq!(radius_from_pointer(bounds, -10.0), 0.0);
    assert_eq!(radius_from_pointer(bounds, 190.0), 24.0);
}

#[test]
fn initial_library_show_remains_hidden_until_prepared() {
    let prepared = Rc::new(std::cell::Cell::new(false));
    let callback_prepared = Rc::clone(&prepared);
    let window = windows_window::Window::new("LucidDesk initial visibility test")
        .style(WS_OVERLAPPEDWINDOW)
        .on_message(move |_, msg, _, lp| {
            if unsafe { defer_show(msg, lp, callback_prepared.get()) } || msg == WM_DESTROY {
                Some(0)
            } else {
                None
            }
        })
        .create()
        .unwrap();
    unsafe {
        assert_eq!(IsWindowVisible(window.hwnd().cast()), 0);
        prepared.set(true);
        ShowWindow(window.hwnd().cast(), SW_SHOWNOACTIVATE);
        assert_ne!(IsWindowVisible(window.hwnd().cast()), 0);
    }
}

#[test]
fn settings_opacity_is_independent_and_rgb_preserves_other_channels() {
    for dark in [false, true] {
        for color in [0x123456, 0x7d4441, 0xffffff] {
            for opacity in [0.0, 0.5, 1.0] {
                assert_eq!(
                    Backdrop::Solid { color, opacity }.kind().window_backdrop(dark),
                    Backdrop::Solid {
                        color: if dark { 0x202020 } else { 0xf3f3f3 },
                        opacity: 1.0
                    }
                );
            }
        }
    }
    for dark in [false, true] {
        for base in [Backdrop::Acrylic, Backdrop::Mica, Backdrop::MicaAlt, Backdrop::LiquidGlass] {
            for strength in [0, 50, 100] {
                assert_eq!(base.with_strength(strength).kind().window_backdrop(dark), base);
            }
        }
        assert_eq!(
            Backdrop::Translucent { opacity: 0.1 }.kind().window_backdrop(dark),
            Backdrop::Translucent { opacity: 1.0 },
        );
    }
    assert_eq!(color_channel(0x123456, 0, 255), 0xff3456);
    assert_eq!(color_channel(0x123456, 1, 0), 0x120056);
    assert_eq!(color_channel(0x123456, 2, 255), 0x1234ff);
    let picker = with_titlebar(
        scene(
            800.0,
            480.0 - TITLE_HEIGHT,
            7,
            false,
            (
                PanelTheme::Dark,
                Backdrop::Solid {
                    color: 0x123456,
                    opacity: 0.5,
                },
            ),
            Default::default(),
        ),
        800.0,
        false,
    );
    assert!(picker.controls.iter().all(|c| c.bounds.right <= 800.0));
    assert_eq!(
        picker
            .controls
            .iter()
            .filter(|c| matches!(c.action, Action::Channel(_, _)))
            .count(),
        3
    );
    assert_eq!(picker.previews.len(), 1);
}

#[test]
fn rendering_and_reset_descriptions_fit_without_truncation() {
    let _sta = crate::pane::test_support::apartment();
    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            for (page, key) in [
                (APPEARANCE_PAGE, "ui-rendering-mode-description"),
                (PANEL_LAYOUT_PAGE, "panel-reset-description"),
            ] {
                let text = crate::i18n::text(key);
                for width in [800.0, DEFAULT_WIDTH as f32] {
                    let scene = layout::scene_with_mica(
                        width, MIN_HEIGHT - TITLE_HEIGHT, page, false,
                        (PanelTheme::System, Backdrop::Acrylic), Default::default(),
                        layout::SceneOptions { show_mica: true, ..Default::default() },
                    );
                    let (bounds, _, style) = scene.text.iter().find(|(_, s, _)| s == text).unwrap();
                    assert_eq!(*style, Tokens::SUPPORTING_TEXT);
                    assert!(components::text_height(text, 12.0, bounds.width()) <= bounds.height(),
                        "{} {width} {key}", crate::i18n::language());
                }
            }
        });
    }
}

#[test]
fn panel_options_text_fits_default_and_minimum_window() {
    for (width, height) in [(800.0, MIN_HEIGHT), (900.0, DEFAULT_HEIGHT as f32)] {
        let s = with_titlebar(
            layout::scene_with_mica(
                width,
                height - TITLE_HEIGHT,
                1,
                false,
                (PanelTheme::Dark, Backdrop::Mica),
                Default::default(),
                layout::SceneOptions { arrangement: layout_defaults::Mode::Free, ..Default::default() },
            ),
            width,
            false,
        );
        assert_eq!(s.controls.iter().filter(|control|
            matches!(&control.action, Action::Dropdown(choices) if choices.iter().any(|(_, action, _)| matches!(action, Action::Change(Event::SetSystemRendering(_)))))).count(), 0);
        assert_eq!(s.controls.iter().filter(|control|
            matches!(control.action, Action::SnapGap(_))).count(), 1);
        for (bounds, text, _) in &s.text {
            assert!(bounds.right <= width, "Clipped text: {text}");
        }
        let last = s
            .controls
            .iter()
            .position(|c| matches!(c.action, Action::Change(Event::ResetPaneOptions)))
            .unwrap();
        let mut scrolled = s;
        let mut offset = f32::MAX;
        scrolled.scroll_to(width, height, &mut offset);
        assert!(offset > 0.0);
        let r = scrolled.controls[last].bounds;
        assert!(r.bottom <= height - 16.0);
        assert!(scrolled.accepts_pointer(&scrolled.controls[last], r.left + 1.0, r.top + 1.0));
    }
}

#[test]
fn solid_inputs_validate_color_and_opacity_without_changing_other_channels() {
    let solid = Backdrop::Solid {
        color: 0x123456,
        opacity: 0.85,
    };
    assert_eq!(
        edited_solid(solid, false, "#A1b2C3"),
        Some(Backdrop::Solid {
            color: 0xa1b2c3,
            opacity: 0.85
        })
    );
    for value in ["0", "50%", "100"] {
        assert!(edited_solid(solid, true, value).is_some());
    }
    for value in ["101", "-1", "NaN", ""] {
        assert!(edited_solid(solid, true, value).is_none());
    }
    for value in ["123", "GG0000", "1234567"] {
        assert!(edited_solid(solid, false, value).is_none());
    }
}

#[test]
fn switch_thumb_stays_centered_with_equal_end_insets() {
    use luciddesk_ui::controls::Toggle;
    for (width, height) in [(42.0, 22.0), (48.0, 24.0)] {
        let bounds = luciddesk_ui::controls::Bounds::from(Rect::from_xywh(100.0, 50.0, width, height));
        for position in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let thumb = Toggle::thumb(bounds, position);
            assert_eq!(thumb.y + thumb.height / 2.0, 50.0 + height / 2.0);
            assert!(thumb.x >= bounds.x + 4.0);
            assert!(thumb.x + thumb.width <= bounds.x + bounds.width - 4.0);
        }
        assert_eq!(Toggle::thumb(bounds, 0.0).x, bounds.x + 4.0);
        let right = Toggle::thumb(bounds, 1.0);
        assert_eq!(right.x + right.width, bounds.x + bounds.width - 4.0);
    }
}

#[test]
fn switch_motion_reverses_continuously_and_respects_disabled_animation() {
    let now = std::time::Instant::now();
    let _sta = crate::pane::test_support::apartment();
    let mut motion = ToggleMotion::settled(0.0, now);
    assert_eq!(motion.retarget(1.0, now, true), 0.0);
    let halfway = now + std::time::Duration::from_millis(80);
    let value = motion.sample(halfway).unwrap();
    assert!(value > 0.0 && value < 1.0);
    assert_eq!(motion.retarget(0.0, halfway, true), value);
    assert_eq!(
        motion
            .sample(halfway + std::time::Duration::from_millis(160))
            .unwrap(),
        0.0
    );
    assert_eq!(motion.retarget(1.0, halfway, false), 1.0);
}

#[test]
fn custom_frame_keeps_caption_buttons_and_resize_edges_separate() {
    assert_eq!(frame_hit(80.0, 16.0, 1040.0, 760.0, false), HTCAPTION);
    assert_eq!(frame_hit(1020.0, 16.0, 1040.0, 760.0, false), HTCLIENT);
    assert_eq!(frame_hit(2.0, 2.0, 1040.0, 760.0, false), HTTOPLEFT);
    assert_eq!(
        frame_hit(1038.0, 758.0, 1040.0, 760.0, false),
        HTBOTTOMRIGHT
    );
    assert_eq!(frame_hit(80.0, 2.0, 1040.0, 760.0, true), HTCAPTION);
    let frame = |maximized| {
        let body = scene(
            1040.0,
            728.0,
            0,
            false,
            (PanelTheme::Dark, Backdrop::Mica),
            luciddesk_core::PaneOptions::default(),
        );
        with_titlebar(body, 1040.0, maximized)
    };
    let s = frame(false);
    assert!(s.window_border_radius.is_some());
    assert!(frame(true).window_border_radius.is_none());
    let named = with_named_titlebar(Scene::empty(Backdrop::Mica, 0.0, 0.0), 900.0, false, "Organizer", 24.0);
    assert_eq!(named.window_border_radius, s.window_border_radius);
    assert!(with_named_titlebar(Scene::empty(Backdrop::Mica, 0.0, 0.0), 900.0, true, "Organizer", 24.0)
        .window_border_radius
        .is_none());
    assert_eq!(
        s.controls
            .iter()
            .filter(|c| matches!(c.action, Action::Window(_)))
            .count(),
        3
    );
}
fn settings_pages() -> impl Iterator<Item = (usize, bool)> {
    [0, 1, 3, 4, 5, 6, 7, 8, 9, 11, 13, 15].into_iter()
        .map(|page| (page, false)).chain([(6, true)])
}

#[test]
fn settings_pages_keep_ordered_viewports_during_transient_resizes() {
    let _apartment = crate::pane::test_support::apartment();
    for (width, height) in [(0.0, 0.0), (1.0, 400.0), (112.0, 70.0), (244.5, 280.5), (940.0, 620.0)] {
        for (page, maintenance) in settings_pages().chain([(16, false), (ACCENT_COLOR_PAGE, false)]) {
            let mut body = scene(width, height, page, true, (PanelTheme::System, Backdrop::Mica),
                luciddesk_core::PaneOptions::DEFAULT);
            if page == 6 {
                layout::backup_page(&mut body, width, &recovery::View::default(),
                    recovery::Policy::default(), maintenance, false);
            }
            let mut navigation = f32::MAX;
            let mut content = f32::MAX;
            body.scroll_navigation(&mut navigation);
            body.scroll_to(width, height, &mut content);
            for viewport in [body.viewport, body.navigation_viewport].into_iter().flatten() {
                assert!(viewport.left <= viewport.right && viewport.top <= viewport.bottom,
                    "page {page}, size {width} by {height}");
            }
            assert!((0.0..=body.scroll_max).contains(&body.scroll_offset));
            if width <= body.content_left {
                assert!(body.scrollbar().is_none());
            }
        }
    }
}

#[test]
fn settings_layout_and_rendering_at_multiple_scales() {
    let _apartment = crate::pane::test_support::apartment();
    let painter = Painter::new().unwrap();
    let export_snapshots = std::env::var_os("LUCIDDESK_TEST_EXPORT_SNAPSHOTS").is_some();
    {
        let device = GpuDevice::new_warp().unwrap();
        for (viewport_width, viewport_height) in [(800.0, 560.0), (940.0, 620.0)] {
            for at_bottom in [false, true] {
                for scale in [1.0, 1.5, 2.0] {
                    for (page, maintenance) in settings_pages() {
                        for dark in [false, true] {
                            let mut body = layout::scene_with_mica(
                                viewport_width,
                                viewport_height - TITLE_HEIGHT,
                                page,
                                true,
                                (
                                    PanelTheme::System,
                                    if page == 0 {
                                        Backdrop::Acrylic.with_strength(65)
                                    } else if page == 7 {
                                        Backdrop::Solid {
                                            color: 0x24364b,
                                            opacity: 0.85,
                                        }
                                    } else {
                                        Backdrop::Mica
                                    },
                                ),
                                luciddesk_core::PaneOptions {
                                    text_shadow: if page == 0 && viewport_width == 800.0 {
                                        luciddesk_core::TextShadow::On
                                    } else {
                                        luciddesk_core::TextShadow::Auto
                                    },
                                    ..Default::default()
                                },
                                layout::SceneOptions { arrangement: layout_defaults::Mode::Free, ..Default::default() },
                            );
                            if matches!(page, 6 | 9) {
                                let view = recovery::View {
                                    status: recovery::Status::Info(recovery::Message::Text("手动备份成功 · 上次备份：今天 14:32".into())),
                                    records: (0..5)
                                        .map(|i| recovery::Record {
                                            path: std::path::PathBuf::from(format!(
                                                "backup-{i}.db"
                                            )),
                                            date: "2026/09/14 14:32".into(),
                                            kind: if i == 0 { recovery::BackupKind::Manual } else { recovery::BackupKind::Automatic },
                                            bytes: 131072,
                                        })
                                        .collect(),
                                    ..Default::default()
                                };
                                if page == 9 {
                                    layout::backup_history(&mut body, viewport_width, &view, 0);
                                } else {
                                    layout::backup_page(
                                        &mut body,
                                        viewport_width,
                                        &view,
                                        recovery::Policy::default(),
                                        maintenance,
                                        false,
                                    );
                                }
                            }
                            if page == 11 {
                                layout::fonts(&mut body, viewport_width, &fonts::installed(), 0);
                            }
                            if page == 8 {
                                layout::folder_defaults(
                                    &mut body,
                                    viewport_width,
                                    folder::Defaults::default(),
                                    if dark {
                                        folder::EntryMode::Explorer
                                    } else {
                                        folder::EntryMode::Inline
                                    },
                                );
                            }
                            if page == 5 {
                                layout::about_status(
                                    &mut body,
                                    viewport_width,
                                    false,
                                );
                            }
                            if page == 15 {
                                plugin_page::draw(&mut body, viewport_width);
                            }
                            if page == 13 {
                                layout::general(
                                    &mut body,
                                    viewport_width,
                                    layout::GeneralSettings {
                                        graphics: graphics::View::default(),
                                        startup: crate::startup::Status::DisabledByWindows.into(),
                                        startup_busy: false,
                                        desktop_double_click: false,
                                        show_panels_enabled: true,
                                        show_panels_shortcut: show_hotkey::default_shortcut(),
                                        cli_enabled: true,
                                        skill_prompt_copied: false,
                                        language: "system",
                                    },
                                );
                            }
                            let mut s = with_titlebar(body, viewport_width, false);
                            s.scroll_navigation(&mut if at_bottom { f32::MAX } else { 0.0 });
                            s.scroll_to(
                                viewport_width,
                                viewport_height,
                                &mut if at_bottom { f32::MAX } else { 0.0 },
                            );
                            for c in &s.controls {
                                let scroll_max = if matches!(c.kind, ControlKind::Navigation(_)) {
                                    s.navigation_max
                                } else { s.scroll_max };
                                assert!(
                                    c.bounds.left >= 0.0
                                        && c.bounds.top >= -scroll_max
                                        && c.bounds.right <= viewport_width
                                        && c.bounds.bottom <= viewport_height + scroll_max
                                );
                                assert!(contains(
                                    &c.bounds,
                                    (c.bounds.left + c.bounds.right) / 2.0,
                                    (c.bounds.top + c.bounds.bottom) / 2.0
                                ));
                            }
                            let width = (viewport_width * scale) as u32;
                            let height = (viewport_height * scale) as u32;
                            let bitmap =
                                super::super::canvas::Offscreen::new(&device, width, height)
                                    .unwrap();
                            let target = bitmap.target.clone();
                            painter
                                .paint(
                                    &target,
                                    &s,
                                    viewport_width,
                                    viewport_height,
                                    scale,
                                    dark,
                                    false,
                                    None,
                                    None,
                                    &std::collections::HashMap::new(),
                                )
                                .unwrap();
                            let pixels = bitmap.pixels().unwrap();
                            assert!(pixels.chunks_exact(4).all(|p| p[3] == 255));
                            assert_eq!(pixels[0] < 128, dark);
                            let at = |x, y| pixels[((y * width + x) * 4) as usize];
                            let center = width / 2;
                            let edge = at(center, 0);
                            let titlebar = at(center, 1);
                            assert!(if dark { edge > titlebar } else { edge < titlebar });
                            assert_eq!(titlebar, at(center, 2), "frame stroke is one physical pixel");
                            if export_snapshots && scale == 1.0 {
                                // Standalone raster for visual review, independent of the live desktop.
                                let mut bmp = vec![0u8; 54];
                                bmp[0..2].copy_from_slice(b"BM");
                                bmp[2..6]
                                    .copy_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
                                bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
                                bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
                                bmp[18..22].copy_from_slice(&(width as i32).to_le_bytes());
                                bmp[22..26].copy_from_slice(&(-(height as i32)).to_le_bytes());
                                bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
                                bmp[28..30].copy_from_slice(&32u16.to_le_bytes());
                                bmp.extend(pixels);
                                let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                                    .join("../target")
                                    .join(match (page, dark) {
                                        (15, true) => "settings-plugins-dark.bmp",
                                        (15, false) => "settings-plugins-light.bmp",
                                        (13, true) => "settings-general-dark.bmp",
                                        (13, false) => "settings-general-light.bmp",
                                        (11, true) => "settings-fonts-dark.bmp",
                                        (11, false) => "settings-fonts-light.bmp",
                                        (8, true) => "settings-folder-dark.bmp",
                                        (8, false) => "settings-folder-light.bmp",
                                        (3, true) => "settings-peek-dark.bmp",
                                        (3, false) => "settings-peek-light.bmp",
                                        (4, true) => "settings-search-dark.bmp",
                                        (4, false) => "settings-search-light.bmp",
                                        (9, true) => "settings-backup-history-dark.bmp",
                                        (9, false) => "settings-backup-history-light.bmp",
                                        (6, true) if maintenance => "settings-backup-advanced-dark.bmp",
                                        (6, false) if maintenance => "settings-backup-advanced-light.bmp",
                                        (6, true) => "settings-backup-dark.bmp",
                                        (6, false) => "settings-backup-light.bmp",
                                        (7, true) => "settings-colors-dark.bmp",
                                        (7, false) => "settings-colors-light.bmp",
                                        (5, true) => "settings-about-dark.bmp",
                                        (5, false) => "settings-about-light.bmp",
                                        (1, true) => "settings-pane-dark.bmp",
                                        (1, false) => "settings-pane-light.bmp",
                                        (_, true) => "settings-dark.bmp",
                                        (_, false) => "settings-light.bmp",
                                    });
                                let path = if viewport_width == 800.0 || at_bottom {
                                    path.with_file_name(format!(
                                        "{}-{}{}.bmp",
                                        path.file_stem().unwrap().to_string_lossy(),
                                        viewport_width as u32,
                                        if at_bottom { "-bottom" } else { "" }
                                    ))
                                } else {
                                    path
                                };
                                std::fs::write(path, bmp).unwrap();
                            }
                            if page == 0 && !at_bottom {
                                painter
                                    .paint(
                                        &target,
                                        &s,
                                        viewport_width,
                                        viewport_height,
                                        scale,
                                        dark,
                                        true,
                                        None,
                                        None,
                                        &std::collections::HashMap::new(),
                                    )
                                    .unwrap();
                                let overlay = bitmap.pixels().unwrap();
                                let alpha = |x, y| overlay[((y * width + x) * 4 + 3) as usize];
                                assert!(alpha(center, 0) > 0, "frame is visible over native material");
                                assert_eq!(
                                    alpha(center, 1), 0,
                                    "the native material must remain visible beneath the titlebar"
                                );
                                let first_card = s.cards[0];
                                let card_at = ((((first_card.top + 8.0) * scale) as u32 * width
                                    + ((first_card.left + 8.0) * scale) as u32)
                                    * 4) as usize;
                                assert!(
                                    overlay[card_at + 3] > 0 && overlay[card_at + 3] < 255,
                                    "settings content must retain material transparency"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn font_picker_fits_minimum_window_and_exposes_list_and_reset() {
    let names: Vec<_> = (0..19).map(|i| format!("Font {i}")).collect();
    for offset in [0, 7, 14] {
        let mut body = scene(
            800.0,
            MIN_HEIGHT - TITLE_HEIGHT,
            11,
            false,
            (PanelTheme::Dark, Backdrop::Mica),
            luciddesk_core::PaneOptions::default(),
        );
        layout::fonts(&mut body, 800.0, &names, offset);
        let s = with_titlebar(body, 800.0, false);
        for r in s
            .text
            .iter()
            .map(|(r, _, _)| r)
            .chain(s.controls.iter().map(|c| &c.bounds))
        {
            assert!(r.right <= 800.0);
        }
        assert_eq!(
            s.controls
                .iter()
                .filter(|c| matches!(&c.action, Action::Font(name) if name.starts_with("Font ")))
                .count(),
            names.len()
        );
        assert!(
            s.controls
                .iter()
                .any(|c| matches!(&c.action, Action::Font(name) if name == assets::UI_FONT))
        );
    }
}

#[test]
fn setting_cards_scroll_without_moving_navigation_or_hitting_caption() {
    for (page, maintenance) in settings_pages() {
        for width in [800.0, 940.0, 1440.0] {
            let build = || {
                let mut body = scene(
                    width,
                    520.0,
                    page,
                    false,
                    (
                        PanelTheme::Dark,
                        Backdrop::Solid {
                            color: 0x24364b,
                            opacity: 0.85,
                        },
                    ),
                    Default::default(),
                );
                let view = recovery::View {
                    records: (0..8)
                        .map(|i| recovery::Record {
                            path: std::path::PathBuf::from(format!("backup-{i}.db")),
                            date: "2026/09/27 14:32".into(),
                            kind: recovery::BackupKind::Manual,
                            bytes: 131072,
                        })
                        .collect(),
                    undo: Some("undo.db".into()),
                    ..Default::default()
                };
                match page {
                    5 => layout::about_status(&mut body, width, false),
                    6 => layout::backup_page(
                        &mut body,
                        width,
                        &view,
                        recovery::Policy::default(),
                        maintenance,
                        false,
                    ),
                    8 => layout::folder_defaults(
                        &mut body,
                        width,
                        folder::Defaults::default(),
                        folder::EntryMode::Inline,
                    ),
                    9 => layout::backup_history(&mut body, width, &view, 0),
                    11 => layout::fonts(
                        &mut body,
                        width,
                        &(0..19).map(|i| format!("Font {i}")).collect::<Vec<_>>(),
                        0,
                    ),
                    _ => {}
                }
                with_titlebar(body, width, false)
            };
            let original = build();
            for pair in original.cards.windows(2) {
                assert!(pair[0].bottom <= pair[1].top);
            }
            for index in 0..original.controls.len() {
                let control = &original.controls[index];
                if control.bounds.left < Tokens::content_x()
                    || matches!(control.kind, ControlKind::Caption)
                {
                    continue;
                }
                let mut body = build();
                let origin = if body.fixed_list() && Scene::list_row(control) {
                    body.controls
                        .iter()
                        .filter(|c| Scene::list_row(c))
                        .map(|c| c.bounds.top)
                        .fold(f32::MAX, f32::min)
                } else {
                    TITLE_HEIGHT + 16.0
                };
                let mut offset = (control.bounds.top - origin).max(0.0);
                body.scroll_to(width, 560.0, &mut offset);
                assert_eq!(body.controls[0].bounds.top, original.controls[0].bounds.top);
                let c = &body.controls[index];
                assert!(body.accepts_pointer(c, c.bounds.left + 1.0, c.bounds.top + 1.0));
                assert!(!body.accepts_pointer(c, c.bounds.left + 1.0, TITLE_HEIGHT - 1.0));
            }
        }
    }
}

#[test]
fn settings_cards_align_and_long_paths_do_not_overlap_actions() {
    for width in [800.0, 940.0, 1440.0] {
        let mut s = scene(
            width,
            520.0,
            usize::MAX,
            false,
            (PanelTheme::Dark, Backdrop::Mica),
            Default::default(),
        );
        let path = format!(
            r"C:\Users\测试用户\{}\Everything.exe",
            "很长的文件夹名称".repeat(20)
        );
        let mut form = SettingsForm::new(&mut s, width, "布局测试");
        form.toggle("开关", "说明", true, Action::PeekEnable);
        form.slider(
            "滑块",
            "说明",
            Slider::linear(50.0, 100.0),
            "50%",
            Action::Opacity(50),
        );
        form.button("按钮", "说明", "浏览", Action::RefreshProgramStatus);
        form.combo("下拉", "说明", "5 分钟", Action::BackupPolicy(recovery::Policy::default()));
        form.actions(
            "程序路径",
            &path,
            vec![
                ("浏览", Action::RefreshProgramStatus),
                ("自动检测", Action::PeekReset),
            ],
        );
        form.shortcut(
            "全局快捷键",
            "说明",
            "Ctrl + Shift + D",
            Action::ShowPanelsShortcut,
            Action::ShowPanelsReset,
        );
        let right = Tokens::content_x()
            + (width - Tokens::content_x() - Tokens::MARGIN).min(Tokens::MAX_WIDTH);
        for card in &s.cards {
            assert_eq!(card.left, Tokens::content_x());
            assert_eq!(card.right, right);
            for control in s.controls.iter().filter(|c| {
                c.bounds.top >= card.top
                    && c.bounds.bottom <= card.bottom
                    && c.bounds.left >= card.left
            }) {
                assert!(control.bounds.left >= card.left + Tokens::INSET);
                assert!(control.bounds.right <= card.right - Tokens::INSET);
                for (text, _, _) in s
                    .text
                    .iter()
                    .filter(|(r, _, _)| r.top >= card.top && r.bottom <= card.bottom)
                {
                    assert!(
                        text.right <= control.bounds.left
                            || text.left >= control.bounds.right
                            || text.bottom <= control.bounds.top
                            || text.top >= control.bounds.bottom,
                        "text and control overlap"
                    );
                }
            }
        }
        let path_bounds = s.text.iter().find(|(_, text, _)| text == &path).unwrap().0;
        let path_card = s
            .cards
            .iter()
            .find(|r| path_bounds.top >= r.top && path_bounds.bottom <= r.bottom)
            .unwrap();
        assert!(
            s.controls
                .iter()
                .filter(|c| c.bounds.left >= path_card.left
                    && c.bounds.right <= path_card.right
                    && c.bounds.top >= path_card.top
                    && c.bounds.bottom <= path_card.bottom)
                .all(|c| c.bounds.left > path_bounds.right && c.bounds.top < path_bounds.top)
        );
        let (_, tip) = s.description_tip(path_bounds.left + 1.0, path_bounds.top + 1.0).unwrap();
        assert_eq!(tip, path);
        let shortcut = s
            .controls
            .iter()
            .find(|c| matches!(c.action, Action::ShowPanelsShortcut))
            .unwrap();
        assert_eq!(shortcut.bounds.right - shortcut.bounds.left, 232.0);
    }
}

#[test]
fn description_tips_follow_the_scrolled_text_and_clip_at_the_viewport() {
    let _sta = crate::pane::test_support::apartment();
    let mut scene = Scene::empty(Backdrop::Mica, 24.0, 48.0);
    let description = "Detailed information ".repeat(12);
    let mut form = SettingsForm::new(&mut scene, 520.0, "");
    form.toggle("Switch", &description, true, Action::PeekEnable);
    form.info("Information", &description);
    let mut scene = with_titlebar(scene, 520.0, false);
    let before = scene.text[1].0;
    let mut offset = before.top - scene.content_top + 5.0;
    scene.scroll_to(520.0, 170.0, &mut offset);
    let bounds = scene.text[1].0;
    let top = scene.viewport.unwrap().top;
    assert!(bounds.top < top && top < bounds.bottom);
    let x = bounds.left + 1.0;
    assert!(scene.description_tip(x, top - 1.0).is_none());
    let (visible, text) = scene.description_tip(x, top + 1.0).unwrap();
    assert_eq!(text, description);
    assert_eq!(visible.top, top);
    assert_eq!(visible.bottom, bounds.bottom);
    assert!(scene.description_tip(x, before.top + 1.0).is_none());
    assert_eq!(scene.description_tips.len(), 1);
    assert!(scene.text[3].0.height() > bounds.height());
}

#[test]
fn pagination_disables_unavailable_directions_and_short_pages_do_not_scroll() {
    let mut s = with_titlebar(
        scene(
            940.0,
            968.0,
            8,
            false,
            (PanelTheme::Dark, Backdrop::Mica),
            Default::default(),
        ),
        940.0,
        false,
    );
    let mut form = SettingsForm::new(&mut s, 940.0, "短页面");
    form.info("状态", "无需滚动");
    s.scroll_to(940.0, 1000.0, &mut 100.0);
    assert_eq!(s.scroll_max, 0.0);
    assert_eq!(s.scroll_offset, 0.0);
    assert!(s.scrollbar().is_none());
}

#[test]
fn slider_readouts_align_without_changing_the_drag_range() {
    for width in [800.0, 940.0, 1440.0] {
        let mut s = scene(width, 520.0, usize::MAX, false, (PanelTheme::Dark, Backdrop::Mica), Default::default());
        let mut form = SettingsForm::new(&mut s, width, "布局测试");
        let rows = [
            ("6.0", Action::Radius(6.0)),
            ("100%", Action::Opacity(100)),
            ("8", Action::SnapGap(8)),
            ("+15", Action::Strength(65)),
            (crate::i18n::text("ui-default"), Action::Strength(50)),
        ];
        for (label, action) in &rows {
            form.slider("滑块", "", Slider::linear(50.0, 100.0), label, action.clone());
        }
        let sliders: Vec<_> = s.controls.iter().filter_map(|control| {
            let ControlKind::Slider(slider) = control.kind else { return None };
            Some((control, slider.readout_bounds(control.bounds)))
        }).collect();
        assert_eq!(sliders.len(), rows.len());
        for ((control, readout), (label, _)) in sliders.iter().zip(rows) {
            let track = control.bounds;
            assert_eq!(control.label, label);
            assert_eq!(track.right - track.left, 196.0);
            assert_eq!(readout.left - track.right, Tokens::GAP);
            assert_eq!(readout.top + readout.bottom, track.top + track.bottom);
            assert_eq!(readout.right, sliders[0].1.right);
            assert!(components::text_width_with_weight(label, Slider::VALUE_SIZE, Slider::VALUE_WEIGHT)
                <= readout.right - readout.left);
        }
        assert_eq!(sliders[0].1.left, sliders[1].1.left);
        assert_eq!(sliders[0].1.left, sliders[2].1.left);
        assert_eq!(sliders[3].1.left, sliders[4].1.left);
    }
}

#[test]
fn color_channel_titles_align_with_slider_centers() {
    for width in [800.0, 940.0, 1440.0] {
        let s = scene(
            width,
            520.0,
            7,
            false,
            (
                PanelTheme::Dark,
                Backdrop::Solid {
                    color: 0x24364b,
                    opacity: 0.85,
                },
            ),
            Default::default(),
        );
        for (i, title) in ["红 R", "绿 G", "蓝 B"].iter().enumerate() {
            let label = s.text.iter().find(|(_, text, _)| text == title).unwrap().0;
            let control = s
                .controls
                .iter()
                .find(|c| matches!(c.action, Action::Channel(channel, _) if channel as usize == i))
                .unwrap()
                .bounds;
            assert_eq!(
                (label.top + label.bottom) / 2.0,
                (control.top + control.bottom) / 2.0
            );
        }
    }
}

#[test]
fn global_refraction_toggles_are_both_available_and_keep_their_own_state() {
    let _sta = crate::pane::test_support::apartment();
    let mut s = Scene::empty(Backdrop::LiquidGlass, 220.0, 32.0);
    layout::theme_materials(
        &mut s,
        940.0,
        (PanelTheme::Dark, Backdrop::LiquidGlass),
        Default::default(),
        true,
        layout::ThemeTarget::Global { panel_theme: None, editing: false },
    );
    let live = s
        .controls
        .iter()
        .find(|c| matches!(c.action, Action::Change(Event::ToggleLiveRefraction)))
        .unwrap();
    let fallback = s
        .controls
        .iter()
        .find(|c| matches!(c.action, Action::Change(Event::ToggleWallpaperRefraction)))
        .unwrap();
    assert!(live.enabled && fallback.enabled);
    assert!(live.bounds.bottom <= fallback.bounds.top);
    assert_eq!(live.selected, interface_flags::LIVE_REFRACTION.get());
    assert_eq!(fallback.selected, interface_flags::WALLPAPER_REFRACTION.get());
}

#[test]
fn global_text_shadow_and_adaptive_segments_select_the_saved_mode() {
    use luciddesk_core::{AdaptiveText, PaneOptions, PanelText, TextShadow, TextShadowStyle};
    let _sta = crate::pane::test_support::apartment();
    let shadows = [
        (TextShadow::Auto, crate::i18n::text("ui-automatic")),
        (TextShadow::On, crate::i18n::text("ui-text-shadow-on")),
        (TextShadow::Off, crate::i18n::text("ui-text-shadow-off")),
    ];
    let styles = [
        (TextShadowStyle::Windows, crate::i18n::text("ui-text-shadow-style-windows")),
        (TextShadowStyle::Soft, crate::i18n::text("ui-text-shadow-style-soft")),
    ];
    fn find_text_dropdown(s: &Scene) -> (&Control, &[(String, Action, bool)]) {
        s.controls
            .iter()
            .find_map(|c| {
                let Action::Dropdown(items) = &c.action else {
                    return None;
                };
                items
                    .iter()
                    .any(|(label, _, _)| label == crate::i18n::text("ui-follow-theme"))
                    .then_some((c, items.as_ref()))
            })
            .expect("merged text color dropdown")
    }
    for (mode, _) in shadows {
        let options = PaneOptions { text_shadow: mode, ..Default::default() };
        let mut s = Scene::empty(Backdrop::Mica, 220.0, 32.0);
        layout::theme_materials(
            &mut s, 940.0, (PanelTheme::Dark, Backdrop::Mica), options, true,
            layout::ThemeTarget::Global { panel_theme: None, editing: false },
        );
        let shadow_labels = shadows.map(|(_, label)| label);
        let buttons = s.controls.iter().filter_map(|c| {
            if !matches!(c.kind, ControlKind::Segment) || !shadow_labels.contains(&c.label.as_str()) {
                return None;
            }
            match &c.action {
                Action::Change(Event::SetTextShadow(value)) => Some((c, *value)),
                _ => None,
            }
        }).collect::<Vec<_>>();
        assert_eq!(buttons.len(), shadows.len());
        for ((control, value), (expected, _)) in buttons.into_iter().zip(shadows) {
            assert_eq!(value, expected);
            assert_eq!(control.selected, mode == expected);
        }
        let style_labels = styles.map(|(_, label)| label);
        let style_buttons = s.controls.iter().filter_map(|c| {
            if !matches!(c.kind, ControlKind::Segment) || !style_labels.contains(&c.label.as_str()) {
                return None;
            }
            match &c.action {
                Action::Change(Event::SetTextShadowStyle(value)) => Some((c, *value)),
                _ => None,
            }
        }).collect::<Vec<_>>();
        if mode == TextShadow::Off {
            assert!(style_buttons.is_empty(), "shadow style row should hide when shadow is Off");
        } else {
            assert_eq!(style_buttons.len(), styles.len());
            for ((control, value), (expected, _)) in style_buttons.into_iter().zip(styles) {
                assert_eq!(value, expected);
                assert!(control.enabled);
            }
        }
    }
    for (style, _) in styles {
        let options = PaneOptions { text_shadow_style: style, ..Default::default() };
        let mut s = Scene::empty(Backdrop::Mica, 220.0, 32.0);
        layout::theme_materials(
            &mut s, 940.0, (PanelTheme::Dark, Backdrop::Mica), options, true,
            layout::ThemeTarget::Global { panel_theme: None, editing: false },
        );
        let style_labels = styles.map(|(_, label)| label);
        let buttons = s.controls.iter().filter_map(|c| {
            if !matches!(c.kind, ControlKind::Segment) || !style_labels.contains(&c.label.as_str()) {
                return None;
            }
            match &c.action {
                Action::Change(Event::SetTextShadowStyle(value)) => Some((c, *value)),
                _ => None,
            }
        }).collect::<Vec<_>>();
        assert_eq!(buttons.len(), styles.len());
        for ((control, value), (expected, _)) in buttons.into_iter().zip(styles) {
            assert_eq!(value, expected);
            assert_eq!(control.selected, style == expected);
            assert!(control.enabled);
        }
    }
    for (text, adaptive, expected_label) in [
        (PanelText::Auto, AdaptiveText::Panel, "ui-panel-text-adaptive-panel"),
        (PanelText::Auto, AdaptiveText::Local, "ui-panel-text-adaptive-local"),
        (PanelText::Auto, AdaptiveText::Off, "ui-follow-theme"),
        (PanelText::Light, AdaptiveText::Panel, "ui-light-text"),
        (PanelText::Dark, AdaptiveText::Local, "ui-dark-text"),
    ] {
        let options = PaneOptions {
            text,
            adaptive_text: adaptive,
            text_protection: false,
            ..Default::default()
        };
        let mut s = Scene::empty(Backdrop::Mica, 220.0, 32.0);
        layout::theme_materials(
            &mut s, 940.0, (PanelTheme::Dark, Backdrop::Mica), options, true,
            layout::ThemeTarget::Global { panel_theme: None, editing: false },
        );
        let (combo, items) = find_text_dropdown(&s);
        assert_eq!(items.len(), 5);
        assert_eq!(combo.label, crate::i18n::text(expected_label));
        assert_eq!(items.iter().filter(|(_, _, selected)| *selected).count(), 1);
        assert!(items.iter().any(|(label, _, selected)| *selected && label == crate::i18n::text(expected_label)));
    }
    // Toggling text_protection or switching text color keeps layout height and
    // contrast-backing toggle position stable, narrowing the text-color menu to
    // theme/fixed options without discarding the saved adaptive mode.
    let build = |options: PaneOptions| {
        let mut s = Scene::empty(Backdrop::LiquidGlass, 220.0, 32.0);
        layout::theme_materials(
            &mut s, 940.0, (PanelTheme::Dark, Backdrop::LiquidGlass), options, true,
            layout::ThemeTarget::Global { panel_theme: None, editing: false },
        );
        s
    };
    let off = build(PaneOptions { text_protection: false, ..Default::default() });
    let on = build(PaneOptions { text_protection: true, ..Default::default() });
    let forced = build(PaneOptions { text: PanelText::Light, text_protection: false, ..Default::default() });
    let has_hint = |scene: &Scene, key| scene.text.iter().any(|(_, text, _)| text == crate::i18n::text(key));
    assert!(has_hint(&off, "ui-panel-text-description"));
    assert!(!has_hint(&on, "ui-panel-text-description"));
    assert!(has_hint(&on, "ui-panel-text-protected-description"));
    assert!(!has_hint(&off, "ui-panel-text-protected-description"));
    let panel = Panel::new(PanelId::new(987_654), "Panel", RectDip::default());
    let mut panel_scene = Scene::empty(Backdrop::LiquidGlass, 220.0, 32.0);
    {
        let mut form = super::components::SettingsForm::new(&mut panel_scene, 940.0, "");
        layout::panel_text(&mut form, PaneOptions { text_protection: false, ..Default::default() }, &panel, false);
    }
    assert!(has_hint(&panel_scene, "ui-panel-text-description"));
    assert_eq!(off.cards.len(), on.cards.len());
    assert_eq!(off.cards.len(), forced.cards.len());
    assert!((off.cards.last().unwrap().bottom - on.cards.last().unwrap().bottom).abs() < 0.01);
    assert!((off.cards.last().unwrap().bottom - forced.cards.last().unwrap().bottom).abs() < 0.01);
    let toggle_y = |s: &Scene| {
        s.controls
            .iter()
            .find(|c| matches!(c.kind, ControlKind::Toggle)
                && matches!(c.action, Action::Change(Event::ToggleTextProtection)))
            .unwrap()
            .bounds
            .top
    };
    assert!((toggle_y(&off) - toggle_y(&on)).abs() < 0.01);
    let (combo_on, items_on) = find_text_dropdown(&on);
    assert_eq!(items_on.len(), 3);
    assert_eq!(combo_on.label, crate::i18n::text("ui-follow-theme"));
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    let id = PanelId::new(1);
    events::handle(&state, id, Event::SetTextColor(PanelText::Auto, Some(AdaptiveText::Local))).unwrap();
    let opts = state.borrow().workspace.pane_options();
    assert_eq!((opts.text, opts.adaptive_text), (PanelText::Auto, AdaptiveText::Local));
    events::handle(&state, id, Event::SetTextColor(PanelText::Light, None)).unwrap();
    let opts = state.borrow().workspace.pane_options();
    assert_eq!((opts.text, opts.adaptive_text), (PanelText::Light, AdaptiveText::Local));
}

#[test]
fn segmented_pill_has_symmetric_pixel_insets() {
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let painter = Painter::new().unwrap();
    let mut scene = Scene::empty(Backdrop::Mica, 24.0, 0.0);
    // Same two choices as Tab style, with whole and half-DIP card origins.
    for (i, (x, y)) in [(40.5, 64.5), (40.0, 112.0)].into_iter().enumerate() {
        let first = scene.controls.len();
        scene.segment(Rect::from_xywh(x + 3.0, y + 3.0, 72.0, 26.0), "标签页", Action::Page(0), i == 0);
        scene.segment(Rect::from_xywh(x + 77.0, y + 3.0, 72.0, 26.0), "按钮", Action::Page(1), i == 1);
        scene.segment_tracks.push(SegmentTrack {
            bounds: Rect::from_xywh(x, y, 152.0, 32.0),
            members: first..first + 2,
        });
    }
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let width = (240.0 * scale) as u32;
        let bitmap = canvas::Offscreen::new(&device, width, (168.0 * scale) as u32).unwrap();
        for dark in [true, false] {
            painter.paint(
                &bitmap.target, &scene, 240.0, 168.0, scale, dark, false,
                None, None, &Default::default(),
            ).unwrap();
            let pixels = bitmap.pixels().unwrap();
            let px = |v: f32| (v * scale).round() as u32;
            let at = |x: u32, y: u32| pixels[((y * width + x) * 4 + 1) as usize];
            for (i, track) in scene.segment_tracks.iter().enumerate() {
                let r = track.bounds;
                let x = px(if i == 0 { r.left + 14.0 } else { r.right - 14.0 });
                let y = px(r.top + 16.0);
                let edge = |d| if i == 0 { px(r.left) + d } else { px(r.right) - 1 - d };
                let strip = |d| [at(x, px(r.top) + d), at(x, px(r.bottom) - 1 - d), at(edge(d), y)];
                // Sample the track just outside the pill and its fill just inside the border.
                let pad = px(3.0);
                let background = at(x, px(r.top) + 1);
                let fill = at(x, y);
                assert_ne!(background, fill);
                assert_eq!(strip(pad - 1), [background; 3], "scale={scale} dark={dark} side={i}");
                assert_eq!(strip(pad + 1), [fill; 3], "scale={scale} dark={dark} side={i}");
            }
        }
    }
}

#[test]
fn reset_pill_icon_and_text_share_a_visible_center() {
    use luciddesk_ui::controls::ResetPill;
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let painter = Painter::new().unwrap();
    let mut scene = Scene::empty(Backdrop::Mica, 24.0, 0.0);
    // Exercise both whole and half-DIP origins from centered card layouts.
    for y in [64.0, 96.5, 129.0, 161.5] {
        scene.control(ControlKind::ResetPill, Rect::from_xywh(48.0, y, 80.0, ResetPill::HEIGHT),
            "跟随全局", Action::Page(1), false);
    }
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let width = (240.0 * scale) as u32;
        let bitmap = canvas::Offscreen::new(&device, width, (200.0 * scale) as u32).unwrap();
        for dark in [true, false] {
            painter.paint(
                &bitmap.target, &scene, 240.0, 200.0, scale, dark, false,
                None, None, &Default::default(),
            ).unwrap();
            let pixels = bitmap.pixels().unwrap();
            for control in &scene.controls {
                let badge = control.bounds;
                // The green channel distinguishes both glyph colors from the background.
                let center = |left: f32, right: f32| {
                    let x = |offset: f32| ((badge.left + offset) * scale).round() as u32;
                    let mut rows = ((badge.top * scale) as u32..(badge.bottom * scale) as u32)
                        .filter(|y| (x(left)..x(right)).any(|x| {
                            let green = pixels[((y * width + x) * 4 + 1) as usize];
                            if dark { green > 104 } else { green < 194 }
                        }));
                    let top = rows.next().unwrap();
                    (top + rows.next_back().unwrap() + 1) as f32 * 0.5
                };
                let icon = center(3.0, 19.0);
                let label = center(20.0, 78.0);
                assert!((icon - label).abs() <= 0.5, "scale={scale} dark={dark} icon={icon} label={label}");
            }
        }
    }
}

#[test]
fn inherited_value_aligns_with_the_heading_and_reserves_room_when_wrapped() {
    use luciddesk_ui::controls::NeutralPill;
    let _sta = crate::pane::test_support::apartment();
    for (width, label, inline) in [
        (800.0, "仅影响新增面板", true),
        (260.0, "This setting only affects panels created after the change", false),
    ] {
        let mut scene = Scene::empty(Backdrop::Mica, 24.0, 0.0);
        let mut form = SettingsForm::new(&mut scene, width, "");
        let mut choices = vec![(label, Action::Page(1), true)];
        form.add_global_choice(&mut choices, Event::PanelInheritView(PanelId::new(1)), true);
        form.dropdown("Default view", "Description", choices);
        let rect = |text: &str| scene.text.iter().find(|(_, s, _)| s == text).unwrap().0;
        let title = rect("Default view");
        let badge = rect(label);
        let card = scene.cards[0];
        assert!(badge.left >= card.left + Tokens::INSET);
        assert!(badge.right <= card.right - Tokens::INSET);
        assert!(badge.bottom < rect("Description").top);
        assert_eq!(badge.bottom - badge.top, NeutralPill::HEIGHT);
        if inline {
            assert_eq!(title.top + title.bottom, badge.top + badge.bottom);
            assert!(badge.left >= title.left + components::text_width("Default view", 14.0) + Tokens::GAP);
        } else {
            assert!(badge.top > title.bottom);
            assert!(badge.bottom < scene.controls[0].bounds.top);
        }
    }
}

#[test]
fn narrow_choices_use_one_combo_and_keep_selection_and_action() {
    let _sta = crate::pane::test_support::apartment();
    for width in [800.0, 260.0, 800.0] {
        let mut scene = Scene::empty(Backdrop::Mica, 24.0, 0.0);
        let mut form = SettingsForm::new(&mut scene, width, "");
        let mut choices = vec![
            ("System", Action::Page(1), false),
            ("Light", Action::Page(2), true),
            ("Dark", Action::Page(3), false),
        ];
        form.add_global_choice(&mut choices, Event::PanelInheritTheme(PanelId::new(1)), true);
        form.choices("Theme", "", choices);
        assert_eq!(scene.cards.len(), 1);
        assert!(scene.text.iter().any(|(_, label, token)| *token == Tokens::NEUTRAL_BADGE && label == "Light"));
        if width == 800.0 {
            assert_eq!(scene.segment_tracks.len(), 1);
            assert_eq!(scene.controls.len(), 4);
            assert!(scene.controls[0].selected);
        } else {
            assert!(scene.segment_tracks.is_empty());
            assert_eq!(scene.controls.len(), 1);
            let combo = &scene.controls[0];
            assert!(matches!(combo.kind, ControlKind::Combo));
            assert_eq!(combo.label, crate::i18n::text("ui-follow-global"));
            assert!(combo.bounds.left >= scene.cards[0].left && combo.bounds.right <= scene.cards[0].right);
            let Action::Dropdown(items) = &combo.action else { panic!("missing choices") };
            assert_eq!(items.len(), 4);
            assert!(matches!(items[0], (_, Action::Change(Event::PanelInheritTheme(_)), true)));
            assert!(matches!(items[2], (_, Action::Page(2), false)));
            assert!(matches!(items[3], (_, Action::Page(3), false)));
        }
    }
}

#[test]
fn material_preview_fits_the_card_with_wrapped_text_and_narrow_windows() {
    let _apartment = crate::pane::test_support::apartment();
    for (width, stacked) in [(260.0, true), (440.0, true), (560.0, false), (940.0, false)] {
        let mut scene = Scene::empty(Backdrop::Mica, 24.0, 0.0);
        let mut form = SettingsForm::new(&mut scene, width, "");
        form.material_preview(&"Material preview ".repeat(8), Backdrop::Mica);
        let card = scene.cards[0];
        let image = scene.previews[0].0;
        assert!(image.left >= card.left && image.right <= card.right);
        assert!(image.top >= card.top && image.bottom <= card.bottom);
        assert!((image.width() * preview::HEIGHT - image.height() * preview::WIDTH).abs() < 0.01);
        let mut previous = card.top;
        for (text, _, _) in &scene.text {
            assert!(text.left >= card.left && text.right <= card.right);
            assert!(text.top >= previous && text.bottom <= card.bottom);
            assert!(if stacked { text.top > image.bottom } else { text.left > image.right });
            previous = text.bottom;
        }
    }
}

#[test]
fn new_workspace_selects_system_theme_system_accent_and_acrylic() {
    use luciddesk_core::AccentColor;
    use ThemePreset::Unified;

    let _sta = crate::pane::test_support::apartment();
    let _restore = preserve_accent_color();
    let dir = tempfile::tempdir().unwrap();
    let store = luciddesk_storage::WorkspaceStore::open(&dir.path().join("workspace.db")).unwrap();
    let workspace = store.load_workspace().unwrap();
    interface_flags::load_accent_color(&store).unwrap();
    for show_mica in [false, true] {
        let page = layout::scene_with_mica(
            940.0,
            588.0,
            0,
            false,
            workspace.appearance_or_default(),
            workspace.pane_options(),
            layout::SceneOptions {
                show_mica,
                panel_theme: workspace.panel_theme_override(),
                ..Default::default()
            },
        );
        let selected = || page.controls.iter().flat_map(|c| match &c.action {
            Action::Dropdown(options) => options.iter().filter(|(_, _, s)| *s).map(|(_, a, _)| a).collect::<Vec<_>>(),
            _ if c.selected => vec![&c.action],
            _ => Vec::new(),
        });
        assert!(selected().any(|a| matches!(a, Action::ThemePreset(Unified(PanelTheme::System)))));
        assert!(selected().any(|a| matches!(a, Action::Change(Event::SetAccentColor(AccentColor::System)))));
        assert!(selected().any(|a| matches!(a, Action::Change(Event::Material(Backdrop::Acrylic)))));
        assert_eq!(page.previews[0].1, Backdrop::Acrylic);
    }
}

#[test]
fn material_choices_reach_the_preview_with_their_strength() {
    let _apartment = crate::pane::test_support::apartment();
    let painter = Painter::new().unwrap();
    let device = GpuDevice::new_warp().unwrap();
    for dark in [false, true] {
        for (name, material) in [
            ("mica", Backdrop::Mica),
            ("mica-alt", Backdrop::MicaAlt),
            ("acrylic", Backdrop::Acrylic),
            ("liquid-glass", Backdrop::LiquidGlass),
        ] {
            for strength in [0, 50, 100] {
                let material = material.with_strength(strength);
                let mut s = with_titlebar(
                    scene(
                        940.0,
                        588.0,
                        0,
                        false,
                        (
                            if dark {
                                PanelTheme::Dark
                            } else {
                                PanelTheme::Light
                            },
                            material,
                        ),
                        Default::default(),
                    ),
                    940.0,
                    false,
                );
                let expected = crate::pane::test_support::expected_material(material);
                assert_eq!(s.previews[0].1, expected);
                s.scroll_to(940.0, 620.0, &mut 0.0);
                if strength != 50 {
                    continue;
                }
                let bitmap = super::super::canvas::Offscreen::new(&device, 940, 620).unwrap();
                painter
                    .paint(
                        &bitmap.target,
                        &s,
                        940.0,
                        620.0,
                        1.0,
                        dark,
                        false,
                        None,
                        None,
                        &Default::default(),
                    )
                    .unwrap();
                if std::env::var_os("LUCIDDESK_TEST_EXPORT_SNAPSHOTS").is_some() {
                    let pixels = bitmap.pixels().unwrap();
                    let mut bmp = vec![0u8; 54];
                    bmp[0..2].copy_from_slice(b"BM");
                    bmp[2..6].copy_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
                    bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
                    bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
                    bmp[18..22].copy_from_slice(&940i32.to_le_bytes());
                    bmp[22..26].copy_from_slice(&(-620i32).to_le_bytes());
                    bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
                    bmp[28..30].copy_from_slice(&32u16.to_le_bytes());
                    bmp.extend(pixels);
                    std::fs::write(
                        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                            .join("../target")
                            .join(format!(
                                "settings-{name}-{}.bmp",
                                if dark { "dark" } else { "light" }
                            )),
                        bmp,
                    )
                    .unwrap();
                }
            }
        }
    }
}

#[test]
fn layout_segments_update_inherited_panels_in_the_open_settings_window() {
    use layout_defaults::Mode;
    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    let id = PanelId::new(1);
    let other = PanelId::new(2);
    Mode::Grid.set(&mut state.borrow_mut().workspace, other, false).unwrap();
    host::show_at(&state, id, PANEL_LAYOUT_PAGE).unwrap();
    let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
    for mode in [Mode::Free, Mode::Grid, Mode::Compact] {
        let point = control_position(&state, hwnd, PANEL_LAYOUT_PAGE,
            |action| matches!(action, Action::LayoutDefaults(value) if *value == mode), 0.5);
        unsafe {
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point);
            SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
            SendMessageW(hwnd, WM_PAINT, 0, 0);
        }
        let app = state.borrow();
        assert_eq!(Mode::load(&app.store).unwrap(), mode);
        let saved = app.store.load_workspace().unwrap();
        assert_eq!(Mode::current(saved.panel(id).unwrap()), mode);
        assert!(saved.panel(id).unwrap().view_inheritance().arrangement);
        assert_eq!(Mode::current(saved.panel(other).unwrap()), Mode::Grid);
        assert!(!saved.panel(other).unwrap().view_inheritance().arrangement);
    }
    unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
}

#[test]
fn snap_gap_drag_defers_storage_and_snapshot_reload_until_release() {
    let _sta = crate::pane::test_support::apartment();
    let _restore = snap::restore_gap_after_test();
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    snap::load_gap(&state.borrow().store).unwrap();
    host::show_at(&state, PanelId::new(1), 1).unwrap();
    let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
    let gap = |x| control_position(&state, hwnd, 1, |a| matches!(a, Action::SnapGap(_)), x);
    let (left, right) = (gap(0.0), gap(1.0));
    let changes = || state.borrow().store.change_count();
    let saved = || snap::read_gap(&state.borrow().store).unwrap();
    let reads = || unsafe { SendMessageW(hwnd, INSPECT_SNAPSHOT_READS, 0, 0) };
    let (x0, x1) = (left as u16, right as u16);
    assert!(x0 < x1);
    unsafe {
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        let (before, initial) = (changes(), reads());
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, left);
        for x in (x0 + 1)..=x1 {
            SendMessageW(hwnd, WM_MOUSEMOVE, 1, (left & !0xffff_isize) | isize::try_from(x).unwrap());
        }
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        assert_eq!(changes(), before);
        assert_eq!(reads(), initial);
        assert_eq!((saved(), snap::gap()), (snap::DEFAULT_GAP, snap::DEFAULT_GAP));
        SendMessageW(hwnd, WM_LBUTTONUP, 0, right);
        assert_eq!(changes(), before + 1);
        assert_eq!((saved(), snap::gap()), (snap::MAX_GAP, snap::MAX_GAP));
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        assert_eq!(reads(), initial + 1);

        // Moving back to the start is a no-op. Losing capture commits the last value.
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, left);
        SendMessageW(hwnd, WM_LBUTTONUP, 0, right);
        assert_eq!(changes(), before + 1);
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, left);
        SendMessageW(hwnd, WM_CAPTURECHANGED, 0, 0);
        assert_eq!(saved(), 0);
        assert_eq!(changes(), before + 2);
        SendMessageW(hwnd, WM_KEYDOWN, usize::from(VK_RIGHT), 0);
        assert_eq!(saved(), 1);
        assert_eq!(changes(), before + 3);
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, left);
        SendMessageW(hwnd, WM_MOUSEMOVE, 1, right);
        assert_eq!(saved(), 1);
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
        assert_eq!(saved(), snap::MAX_GAP);
        assert_eq!(changes(), before + 4);
    }
}

#[test]
fn corner_slider_drags_to_both_limits_and_saves() {
    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    state
        .borrow_mut()
        .workspace
        .set_appearance(PanelTheme::Dark, Backdrop::Mica);
    host::show_at(&state, PanelId::new(1), 0).unwrap();
    let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
    let nav = control_position(&state, hwnd, 0, |a| matches!(a, Action::Page(1)), 0.5);
    unsafe {
        SendMessageW(hwnd, WM_LBUTTONDOWN, 0, nav);
        SendMessageW(hwnd, WM_LBUTTONUP, 0, nav);
    }
    let radius = |fraction| {
        control_position(
            &state,
            hwnd,
            1,
            |a| matches!(a, Action::Radius(_)),
            fraction,
        )
    };
    let (middle, left, right) = (radius(0.5), radius(0.0), radius(1.0));
    let saved = || {
        state
            .borrow()
            .store
            .load_workspace()
            .unwrap()
            .pane_options()
            .corner_radius
    };
    unsafe {
        SendMessageW(hwnd, WM_LBUTTONDOWN, 0, middle);
        assert_eq!(state.borrow().visible_options().corner_radius, 12.0);
        assert_eq!(state.borrow().workspace.pane_options().corner_radius, saved());
        SendMessageW(hwnd, WM_MOUSEMOVE, 1, left);
        assert_eq!(state.borrow().visible_options().corner_radius, 0.0);
        assert_eq!(
            saved(),
            luciddesk_core::PaneOptions::DEFAULT.corner_radius,
            "preview must not write storage"
        );
        SendMessageW(hwnd, WM_MOUSEMOVE, 1, right);
        SendMessageW(hwnd, WM_LBUTTONUP, 0, right);
        assert_eq!(saved(), 24.0);
        SendMessageW(hwnd, WM_LBUTTONDOWN, 0, middle);
        SendMessageW(hwnd, WM_CAPTURECHANGED, 0, 0);
        assert_eq!(saved(), 12.0, "losing capture must finish the preview");
        // Size can arrive before activation or capture notifications.
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, left);
        SendMessageW(hwnd, WM_SIZE, SIZE_MINIMIZED as usize, 0);
        assert_eq!(saved(), 0.0, "minimizing must finish the current preview");
        SendMessageW(hwnd, WM_SIZE, 0, 0);
        SendMessageW(hwnd, WM_MOUSEMOVE, 1, right);
        SendMessageW(hwnd, WM_LBUTTONUP, 0, right);
        assert_eq!(saved(), 0.0, "a stale drag must not resume after restore");
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}

fn control_position(
    state: &Rc<RefCell<PaneApp>>,
    hwnd: windows_sys::Win32::Foundation::HWND,
    page: usize,
    mut predicate: impl FnMut(&Action) -> bool,
    fraction: f32,
) -> isize {
    unsafe {
        // The reference scene below uses the final row bounds. Advance the
        // native layout until its conditional rows match those bounds.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while SendMessageW(hwnd, INSPECT_REVEAL, 0, 0) != 0 {
            assert!(std::time::Instant::now() < deadline, "settings rows never settled");
            std::thread::sleep(std::time::Duration::from_millis(8));
            SendMessageW(hwnd, WM_PAINT, 0, 0);
        }
        // Reset actual scrolling, then locate the semantic control in the current layout.
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        let mut pointer = windows_sys::Win32::Foundation::POINT {
            x: ((Tokens::content_x() + 32.0) * scale) as i32,
            y: (200.0 * scale) as i32,
        };
        ClientToScreen(hwnd, &raw mut pointer);
        let screen_point = ((pointer.y as isize) << 16) | (pointer.x as isize & 0xffff);
        SendMessageW(hwnd, WM_MOUSEWHEEL, (32760usize) << 16, screen_point);
        let mut rect = RECT::default();
        GetClientRect(hwnd, &raw mut rect);
        let w = rect.right as f32 / scale;
        let h = rect.bottom as f32 / scale;
        let s = state.borrow();
        let appearance = s
            .workspace
            .appearance()
            .unwrap_or((PanelTheme::System, Backdrop::Mica));
        let content = layout::scene_with_mica(
            w,
            h - TITLE_HEIGHT,
            page,
            false,
            appearance,
            Default::default(),
            layout::SceneOptions { panel_theme: s.workspace.panel_theme_override(), ..Default::default() },
        );
        let mut body = with_titlebar(content, w, false);
        let mut scroll = 0.0;
        body.scroll_to(w, h, &mut scroll);
        let bounds = body
            .controls
            .iter()
            .find(|c| predicate(&c.action))
            .expect("settings control missing")
            .bounds;
        drop(s);
        let viewport = body.viewport.unwrap();
        while bounds.bottom - scroll > viewport.bottom {
            SendMessageW(
                hwnd,
                WM_MOUSEWHEEL,
                ((-120i16) as u16 as usize) << 16,
                screen_point,
            );
            let next = (scroll + 64.0).min(body.scroll_max);
            assert!(next > scroll, "control cannot be scrolled into view");
            scroll = next;
        }
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        let x = (bounds.left + (bounds.right - bounds.left) * fraction) * scale;
        let y = ((bounds.top + bounds.bottom) * 0.5 - scroll) * scale;
        ((y as isize) << 16) | (x as isize & 0xffff)
    }
}

fn select_appearance_option(
    state: &Rc<RefCell<PaneApp>>,
    hwnd: windows_sys::Win32::Foundation::HWND,
    matches_option: impl Fn(&Action) -> bool,
) {
    let mut index = None;
    let point = control_position(state, hwnd, 0, |action| {
        let Action::Dropdown(options) = action else { return false; };
        index = options.iter().position(|(_, action, _)| matches_option(action));
        index.is_some()
    }, 0.5);
    let mut keys = vec![VK_HOME];
    keys.extend(std::iter::repeat_n(VK_DOWN, index.unwrap()));
    keys.push(VK_RETURN);
    drive_dropdown(hwnd, keys, || unsafe {
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point);
        SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
    });
    unsafe { SendMessageW(hwnd, WM_PAINT, 0, 0); }
}

pub(in crate::pane) fn exercise_theme_presets(
    state: &Rc<RefCell<PaneApp>>,
    hwnd: windows_sys::Win32::Foundation::HWND,
) {
    use ThemePreset::{Unified, WallpaperPanels};
    use PanelTheme::{Dark, System, Wallpaper};
    let select_theme = |preset: ThemePreset| {
        select_appearance_option(state, hwnd, |a| matches!(a, Action::ThemePreset(value) if *value == preset));
    };
    let click = |predicate: fn(&Action) -> bool| {
        let point = control_position(state, hwnd, 0, predicate, 0.5);
        unsafe {
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point);
            SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
            SendMessageW(hwnd, WM_PAINT, 0, 0);
        }
    };
    let check = |app, panel| {
        let saved = state.borrow().store.load_workspace().unwrap();
        assert_eq!(saved.appearance_or_default().0, app);
        assert_eq!(saved.panel_theme_override(), panel);
    };
    select_theme(WallpaperPanels);
    check(System, Some(Wallpaper));
    click(|a| matches!(a, Action::ThemePreset(Unified(Wallpaper))));
    check(Wallpaper, None);
    click(|a| matches!(a, Action::ThemePreset(WallpaperPanels)));
    check(System, Some(Wallpaper));
    select_theme(Unified(Dark));
    check(Dark, None);
}

// Called by the isolated native-window scenario so composition stays on one STA.
pub(in crate::pane) fn preference_pages_survive_reentry(
    state: &Rc<RefCell<PaneApp>>,
    hwnd: windows_sys::Win32::Foundation::HWND,
) {
    for choose in [
        (|a: &Action| matches!(a, Action::Page(1))) as fn(&Action) -> bool,
        |a| matches!(a, Action::Page(13)),
        |a| matches!(a, Action::Page(0)),
    ] {
        let point = control_position(state, hwnd, 0, choose, 0.5);
        unsafe {
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point);
            SendMessageW(hwnd, WM_LBUTTONUP, 0, point);
            let _updating = state.borrow_mut();
            // Force a layout rebuild as well as repaint while configuration is unavailable.
            SendMessageW(hwnd, crate::i18n::CHANGED, 0, 0);
            SendMessageW(hwnd, WM_SIZE, 0, 0);
            SendMessageW(hwnd, WM_PAINT, 0, 0);
        }
    }
}

fn assert_material_batch_before_paint(state: &RefCell<PaneApp>, latest: Backdrop) {
    let pending = || state.borrow().views.iter()
        .filter(|view| view.model.borrow().material_preview == Some(latest))
        .count();
    assert_eq!(pending(), 2);
    let host = state.borrow().views[0].window.hwnd().cast();
    let posted = window::RUN_POSTED_ACTION;
    // Desktop layer checks use the same queue. Whichever action consumes
    // the preview must update both panes before either WM_PAINT runs.
    let mut message = MSG::default();
    while pending() == 2 {
        unsafe {
            assert_ne!(PeekMessageW(&raw mut message, host, posted, posted, PM_REMOVE), 0);
            DispatchMessageW(&raw const message);
        }
    }
    for view in &state.borrow().views {
        let model = view.model.borrow();
        assert_eq!(model.backdrop, latest);
        assert_eq!(model.material_preview, None, "{:?}", view.id);
        assert_ne!(unsafe { GetUpdateRect(view.window.hwnd().cast(), std::ptr::null_mut(), 0) }, 0);
    }
}

pub(in crate::pane) fn solid_settings_edit_preview_save_and_remember_style() {
    use luciddesk_core::BackdropKind;
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    host::show_at(&state, PanelId::new(1), 0).unwrap();
    let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
    // Initial reveal activates the settings window. Its timer must finish before
    // a synthetic click can open a picker and transfer keyboard focus to it.
    crate::pane::test_support::wait_until_revealed(hwnd);
    let point =
        |page, predicate: fn(&Action) -> bool, fraction| control_position(&state, hwnd, page, predicate, fraction);
    let alternate = if windows_before_11() { BackdropKind::LiquidGlass } else { BackdropKind::Mica };
    let select_material = |kind| {
        select_appearance_option(&state, hwnd, |a| matches!(a,
            Action::Change(Event::Material(value)) if value.kind() == kind
        ));
        assert_eq!(state.borrow().workspace.appearance_or_default().1.kind(), kind);
    };
    let click = |p| unsafe {
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, p);
        SendMessageW(hwnd, WM_LBUTTONUP, 0, p);
        SendMessageW(hwnd, WM_PAINT, 0, 0);
    };
    select_material(BackdropKind::Acrylic);
    let before = state.borrow().store.change_count();
    let slider = point(0, |a| matches!(a, Action::Strength(_)), 0.75);
    unsafe {
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, slider);
    }
    let adjusted = state.borrow().visible_appearance().1;
    assert_ne!(state.borrow().workspace.appearance_or_default().1, adjusted);
    assert_ne!(adjusted.strength(), Some(50));
    assert_eq!(
        state.borrow().store.change_count(),
        before,
        "drag must defer persistence"
    );
    unsafe {
        SendMessageW(hwnd, WM_LBUTTONUP, 0, slider);
    }
    assert_eq!(
        state
            .borrow()
            .store
            .load_workspace()
            .unwrap()
            .appearance()
            .unwrap()
            .1,
        adjusted
    );
    select_material(alternate);
    assert_eq!(
        state.borrow().workspace.appearance().unwrap().1.strength(),
        Some(50)
    );
    select_material(BackdropKind::Acrylic);
    assert_eq!(state.borrow().workspace.appearance().unwrap().1, adjusted);
    click(point(0, |a| matches!(a, Action::StrengthReset), 0.5));
    assert_eq!(
        state.borrow().workspace.appearance().unwrap().1,
        Backdrop::Acrylic
    );
    click(point(0, |a| matches!(a, Action::Strength(_)), 0.5));
    for (key, value) in [(VK_HOME, 0), (VK_END, 100)] {
        unsafe {
            SendMessageW(hwnd, WM_KEYDOWN, key as usize, 0);
        }
        assert_eq!(
            state.borrow().workspace.appearance().unwrap().1.strength(),
            Some(value)
        );
    }
    select_material(BackdropKind::Solid);
    click(point(0, |a| matches!(a, Action::SolidColor), 0.5));
    click(point(7, |a| matches!(a, Action::StyleInput(false)), 0.5));
    unsafe {
        for c in "#1234AB".chars() {
            SendMessageW(hwnd, WM_CHAR, c as usize, 0);
        }
        SendMessageW(hwnd, WM_KEYDOWN, VK_RETURN as usize, 0);
    }
    assert!(matches!(
        state
            .borrow()
            .store
            .load_workspace()
            .unwrap()
            .appearance()
            .unwrap()
            .1,
        Backdrop::Solid {
            color: 0x1234ab,
            ..
        }
    ));
    unsafe {
        SendMessageW(hwnd, WM_KEYDOWN, VK_ESCAPE as usize, 0);
        SendMessageW(hwnd, WM_PAINT, 0, 0);
    }
    assert!(
        state.borrow().settings.is_some(),
        "Escape should leave the picker"
    );
    // Use a search window as the batch host and leave both content paints
    // pending while two successive slider positions are delivered.
    let search = PanelId::new(2);
    state.borrow_mut().workspace.panel_mut(search).unwrap().set_search(true);
    for id in [search, PanelId::new(1)] {
        create_view(&state, id).unwrap();
    }
    let start = point(0, |a| matches!(a, Action::Opacity(_)), 0.25);
    let opacity = point(0, |a| matches!(a, Action::Opacity(_)), 0.5);
    let before = state.borrow().store.change_count();
    unsafe {
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, start);
        SendMessageW(hwnd, WM_MOUSEMOVE, 1, opacity);
    }
    let solid = state.borrow().visible_appearance().1;
    assert_ne!(state.borrow().workspace.appearance_or_default().1, solid);
    assert_material_batch_before_paint(&state, solid);
    assert_eq!(state.borrow().store.change_count(), before);
    unsafe {
        SendMessageW(hwnd, WM_LBUTTONUP, 0, opacity);
    }
    assert_eq!(state.borrow().workspace.appearance().unwrap().1, solid);
    assert!(
        matches!(solid, Backdrop::Solid { color: 0x1234ab, opacity } if (opacity - 0.5).abs() < 0.02)
    );
    let saved = || state.borrow().store.load_workspace().unwrap().appearance().unwrap().1;
    assert_eq!(saved(), solid);
    unsafe {
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        SendMessageW(hwnd, WM_KEYDOWN, usize::from(VK_RIGHT), 0);
    }
    let stepped = state.borrow().workspace.appearance().unwrap().1;
    assert_ne!(stepped, solid);
    assert_eq!(saved(), stepped);
    assert_material_batch_before_paint(&state, stepped);
    select_material(alternate);
    select_material(BackdropKind::Solid);
    assert_eq!(state.borrow().workspace.appearance().unwrap().1, stepped);
    unsafe {
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}

#[test]
fn theme_presets_save_both_defaults_together_and_keep_local_choices() {
    use ThemePreset::{Custom, Unified, WallpaperPanels};
    use PanelTheme::{Dark, Light, System, Wallpaper};
    let _sta = crate::pane::test_support::apartment();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.db");
    let mut app = crate::pane::tests::test_state();
    app.store = luciddesk_storage::WorkspaceStore::open(&path).unwrap();
    let (one, two) = (PanelId::new(1), PanelId::new(2));
    let material = Backdrop::Acrylic.with_strength(20);
    app.workspace.set_appearance_and_panel_theme(Light, material, Some(Light));
    app.workspace.panel_mut(two).unwrap().set_theme(Dark);
    app.store.save_workspace(&app.workspace).unwrap();
    let state = Rc::new(RefCell::new(app));
    let mut editing = false;
    let before = state.borrow().store.change_count();
    Custom.select(&state, one, &mut editing).unwrap();
    assert!(editing);
    Unified(Light).select(&state, one, &mut editing).unwrap();
    assert!(!editing);
    assert_eq!(before, state.borrow().store.change_count());
    assert_eq!(state.borrow().workspace.panel_theme_override(), Some(Light));
    for (preset, theme, panel) in [
        (WallpaperPanels, System, Some(Wallpaper)),
        (Unified(Wallpaper), Wallpaper, None),
        (Unified(System), System, None),
        (Unified(Dark), Dark, None),
        (Unified(Light), Light, None),
    ] {
        preset.select(&state, one, &mut editing).unwrap();
        let s = state.borrow();
        let saved = s.store.load_workspace().unwrap();
        assert_eq!(saved.appearance_or_default(), (theme, material));
        assert_eq!(saved.panel_theme_override(), panel);
        assert_eq!(saved.panel(one).unwrap().theme(), panel.unwrap_or(theme));
        assert_eq!(saved.panel(two).unwrap().theme(), Dark);
        assert!(!saved.panel(two).unwrap().inherits_theme());
    }
    Custom.select(&state, one, &mut editing).unwrap();
    let previous = state.borrow().workspace.clone();
    let path = dir.path().join("config.toml");
    let content = std::fs::read_to_string(&path).unwrap() + "\n# external edit\n";
    std::fs::write(&path, &content).unwrap();
    assert!(WallpaperPanels.select(&state, one, &mut editing).is_err());
    assert!(editing);
    assert_eq!(state.borrow().workspace, previous);
    assert_eq!(std::fs::read_to_string(path).unwrap(), content);
}

#[test]
fn all_languages_layout_and_render_without_control_overflow() {
    let _apartment = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            let painter = Painter::new().unwrap();
            let pages = [0, 1, 3, 4, 5, 6, 7, 8, 9, 11, 13, 15, 16];
            for (page, app, panel, suffix) in pages.into_iter()
                .map(|page| (page, PanelTheme::Light, None, ""))
                .chain([
                    (6, PanelTheme::Light, None, "-maintenance"),
                    (0, PanelTheme::System, Some(PanelTheme::Wallpaper), "-panels"),
                    (0, PanelTheme::Wallpaper, None, "-app"),
                    (0, PanelTheme::Light, Some(PanelTheme::Dark), "-custom"),
                ])
            {
                let maintenance = suffix == "-maintenance";
                let width = 800.0;
                let height = MIN_HEIGHT;
                let material = if page == 7 {
                    Backdrop::Solid {
                        color: 0xf3f3f3,
                        opacity: 1.0,
                    }
                } else {
                    Backdrop::Acrylic
                };
                let mut body = layout::scene_with_mica(
                    width,
                    height - TITLE_HEIGHT,
                    page,
                    true,
                    (app, material),
                    luciddesk_core::PaneOptions::default(),
                    layout::SceneOptions { panel_theme: panel, ..Default::default() },
                );
                match page {
                    5 => layout::about_status(&mut body, width, true),
                    8 => layout::folder_defaults(
                        &mut body,
                        width,
                        folder::Defaults::default(),
                        folder::EntryMode::Inline,
                    ),
                    9 => layout::backup_history(&mut body, width, &recovery::View::default(), 0),
                    6 => layout::backup_page(
                        &mut body,
                        width,
                        &recovery::View::default(),
                        recovery::Policy::default(),
                        maintenance,
                        false,
                    ),
                    11 => layout::fonts(&mut body, width, &fonts::installed(), 0),
                    13 => layout::general(
                        &mut body,
                        width,
                        layout::GeneralSettings {
                            graphics: graphics::View::default(),
                            startup: crate::startup::Status::DisabledByWindows.into(),
                            startup_busy: false,
                            desktop_double_click: false,
                            show_panels_enabled: true,
                            show_panels_shortcut: show_hotkey::default_shortcut(),
                            cli_enabled: true,
                            skill_prompt_copied: false,
                            language: "system",
                        },
                    ),
                    15 => plugin_page::draw(&mut body, width),
                    16 => {
                        let panels = [Panel::new(PanelId::new(1), "Work", luciddesk_core::RectDip::default())];
                        let config = luciddesk_core::Classification {
                            enabled: true,
                            rules: vec![
                                luciddesk_core::ClassificationRule {
                                    target_panel: 1,
                                    enabled: true,
                                    item_type: Some(luciddesk_core::ClassificationItemType::File),
                                    extensions: vec!["pdf".into(), "docx".into()],
                                    name_contains: None,
                                    name_regex: None,
                                },
                                luciddesk_core::ClassificationRule {
                                    target_panel: 1,
                                    enabled: false,
                                    item_type: None,
                                    extensions: vec!["zip".into()],
                                    name_contains: None,
                                    name_regex: None,
                                },
                            ],
                        };
                        classification::settings_entry(&mut body, width, &panels, None, Ok(&config), &Default::default());
                    }
                    _ => {}
                }
                let mut scene = with_titlebar(body, width, false);
                scene.scroll_to(width, height, &mut 0.0);
                for bounds in scene
                    .text
                    .iter()
                    .map(|(bounds, _, _)| bounds)
                    .chain(scene.app_icon.iter())
                    .chain(scene.cards.iter())
                    .chain(scene.controls.iter().map(|control| &control.bounds))
                {
                    assert!(
                        bounds.left >= 0.0 && bounds.right <= width,
                        "locale={locale}, page={page}"
                    );
                }
                let navigation: Vec<_> = scene
                    .controls
                    .iter()
                    .filter(|c| matches!(c.kind, ControlKind::Navigation(_)))
                    .collect();
                for pair in navigation.windows(2) {
                    assert!(pair[0].bounds.bottom <= pair[1].bounds.top);
                }
                for c in &scene.controls {
                    if matches!(c.kind, ControlKind::Navigation(_)) {
                        assert!(
                            painter.label_width(&c.label).unwrap()
                                <= c.bounds.right
                                    - c.bounds.left
                                    - NavigationItem::SIDEBAR_LABEL_INSET
                                    - NavigationItem::END_INSET,
                            "Navigation truncated: {}",
                            c.label
                        );
                    }
                }
                let scale = 1.0;
                let w = (width * scale) as u32;
                let h = (height * scale) as u32;
                let bitmap = super::super::canvas::Offscreen::new(&device, w, h).unwrap();
                painter
                    .paint(
                        &bitmap.target,
                        &scene,
                        width,
                        height,
                        scale,
                        false,
                        false,
                        None,
                        None,
                        &Default::default(),
                    )
                    .unwrap();
                if std::env::var_os("LUCIDDESK_TEST_EXPORT_SNAPSHOTS").is_some() {
                    let pixels = bitmap.pixels().unwrap();
                    let mut bmp = vec![0u8; 54];
                    bmp[..2].copy_from_slice(b"BM");
                    bmp[2..6].copy_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
                    bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
                    bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
                    bmp[18..22].copy_from_slice(&(w as i32).to_le_bytes());
                    bmp[22..26].copy_from_slice(&(-(h as i32)).to_le_bytes());
                    bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
                    bmp[28..30].copy_from_slice(&32u16.to_le_bytes());
                    bmp.extend(pixels);
                    std::fs::write(
                        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                            .join(format!("../target/i18n-{locale}-{page}{suffix}.bmp")),
                        bmp,
                    )
                    .unwrap();
                }
            }
        });
    }
}

#[test]
fn show_panels_shortcut_collapses_when_off_and_is_accessible_in_every_language() {
    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            for enabled in [false, true] {
                let mut body = scene(
                    800.0,
                    560.0 - TITLE_HEIGHT,
                    13,
                    false,
                    (PanelTheme::Light, Backdrop::Acrylic),
                    Default::default(),
                );
                layout::general(
                    &mut body,
                    800.0,
                    layout::GeneralSettings {
                        graphics: graphics::View::default(),
                        startup: crate::startup::Status::Off.into(),
                        startup_busy: false,
                        desktop_double_click: false,
                        show_panels_enabled: enabled,
                        show_panels_shortcut: show_hotkey::default_shortcut(),
                        cli_enabled: false,
                        skill_prompt_copied: false,
                        language: "system",
                    },
                );
                let mut s = with_titlebar(body, 800.0, false);
                let toggle = s
                    .controls
                    .iter()
                    .find(|c| matches!(c.action, Action::ShowPanelsEnable))
                    .unwrap();
                assert_eq!(toggle.selected, enabled);
                let shortcut_controls: Vec<_> = s
                    .controls
                    .iter()
                    .filter(|c| matches!(c.action, Action::ShowPanelsShortcut | Action::ShowPanelsReset))
                    .collect();
                assert_eq!(shortcut_controls.len(), if enabled { 2 } else { 0 });
                let mut offset = toggle.bounds.top - TITLE_HEIGHT - 16.0;
                s.scroll_to(800.0, 560.0, &mut offset);
                for c in s.controls.iter().filter(|c| {
                    matches!(
                        c.action,
                        Action::ShowPanelsEnable | Action::ShowPanelsShortcut | Action::ShowPanelsReset
                    )
                }) {
                    assert!(c.bounds.right <= 800.0 && c.bounds.left >= Tokens::content_x());
                    assert!(s.accepts_pointer(c, c.bounds.left + 1.0, c.bounds.top + 1.0));
                }
            }
        });
    }
}

#[test]
fn general_page_orders_desktop_actions_before_automation_and_collapses_agent_skill() {
    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            for cli_enabled in [false, true] {
                let mut body = scene(
                    800.0,
                    700.0,
                    13,
                    false,
                    (PanelTheme::Light, Backdrop::Acrylic),
                    Default::default(),
                );
                layout::general(
                    &mut body,
                    800.0,
                    layout::GeneralSettings {
                        graphics: graphics::View::default(),
                        startup: crate::startup::Status::Off.into(),
                        startup_busy: false,
                        desktop_double_click: false,
                        show_panels_enabled: false,
                        show_panels_shortcut: show_hotkey::default_shortcut(),
                        cli_enabled,
                        skill_prompt_copied: false,
                        language: "system",
                    },
                );
                let startup = body.controls.iter().find(|c| matches!(c.action, Action::Startup(_))).unwrap();
                let gesture = body.controls.iter().find(|c| matches!(c.action, Action::DesktopDoubleClick(true))).unwrap();
                let show_panels = body.controls.iter().find(|c| matches!(c.action, Action::ShowPanelsEnable)).unwrap();
                let cli = body.controls.iter().find(|c| matches!(c.action, Action::CliEnabled(_))).unwrap();
                assert!(gesture.bounds.top > startup.bounds.bottom);
                assert!(show_panels.bounds.top > gesture.bounds.bottom);
                assert!(cli.bounds.top > show_panels.bounds.bottom);
                assert!(!gesture.selected);
                assert_ne!(gesture.label, "desktop-gesture-title");
                assert!(!crate::i18n::text("desktop-gesture-description").starts_with("desktop-gesture-"));
                assert_eq!(
                    body.controls.iter().any(|c| matches!(c.action, Action::CopySkillPrompt)),
                    cli_enabled
                );
            }
        });
    }
}

#[test]
fn font_search_uses_owned_surface_and_accepts_unicode_text() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let owner = windows_window::Window::new("Font search test")
        .style(WS_POPUP)
        .on_message(|_, message, _, _| (message == WM_DESTROY).then_some(0))
        .create()
        .unwrap();
    let mut body = scene(940.0, 588.0, 11, false, (PanelTheme::Dark, Backdrop::Mica), Default::default());
    layout::fonts(&mut body, 940.0, &[], 0);
    let mut editor = font_search::Editor::default();
    let parent = owner.hwnd().cast();
    assert!(editor.sync(parent, 11, &body, 1.0, true));
    let hwnd = editor.hwnd;
    assert!(!hwnd.is_null());
    unsafe {
        assert_eq!(GetWindow(hwnd, GW_OWNER), owner.hwnd().cast());
        assert_eq!(GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CHILD, 0);
        assert_ne!(GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_POPUP, 0);
        SetWindowTextW(hwnd, windows_sys::w!("微软雅黑 UI"));
        crate::pane::test_support::assert_editor_stable(hwnd, || {
            assert!(editor.sync(parent, 11, &body, 1.0, true));
        });
        assert!(editor.sync(parent, 11, &body, 1.0, false));
        let mut key = 0;
        assert_ne!(GetLayeredWindowAttributes(hwnd, &raw mut key, std::ptr::null_mut(), std::ptr::null_mut()), 0);
        assert_eq!(key, 0xf5f5f5);
        let mut text = [0u16; 64];
        let length = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);
        assert_eq!(
            String::from_utf16_lossy(&text[..length as usize]),
            "微软雅黑 UI"
        );
        DestroyWindow(hwnd);
    }
}

#[test]
fn font_list_scroll_keeps_search_and_current_font_fixed() {
    let names: Vec<_> = (0..200).map(|i| format!("Font {i}")).collect();
    let make = || {
        let mut body = scene(
            940.0,
            588.0,
            11,
            false,
            (PanelTheme::Dark, Backdrop::Mica),
            Default::default(),
        );
        layout::fonts(&mut body, 940.0, &names, 0);
        with_titlebar(body, 940.0, false)
    };
    let mut first = make();
    first.scroll_to(940.0, 620.0, &mut 0.0);
    let mut scrolled = make();
    scrolled.scroll_to(940.0, 620.0, &mut 480.0);
    let field = |s: &Scene| {
        s.controls
            .iter()
            .find(|c| matches!(c.action, Action::FontSearch))
            .unwrap()
            .bounds
    };
    assert_eq!(field(&first), field(&scrolled));
    assert_eq!(first.cards, scrolled.cards);
    assert!(scrolled.scroll_max > 0.0);
    let r = field(&scrolled);
    assert!(font_search_hit(&scrolled, r.left + 10.0, r.top + 10.0));
    let row = scrolled
        .controls
        .iter()
        .find(|c| Scene::list_row(c))
        .unwrap();
    assert!(!scrolled.accepts_pointer(row, row.bounds.left + 1.0, row.bounds.top + 1.0));
    let visible = scrolled
        .controls
        .iter()
        .filter(|c| {
            Scene::list_row(c)
                && scrolled
                    .viewport
                    .is_some_and(|v| c.bounds.bottom > v.top && c.bounds.top < v.bottom)
        })
        .count();
    assert!(visible > 0 && visible < 10);
}

#[test]
fn font_list_handles_empty_and_short_results_without_ghost_viewport() {
    let build = |names: &[String]| {
        let mut body = scene(
            940.0,
            588.0,
            11,
            false,
            (PanelTheme::Dark, Backdrop::Mica),
            Default::default(),
        );
        layout::fonts(&mut body, 940.0, names, 0);
        let mut s = with_titlebar(body, 940.0, false);
        s.scroll_to(940.0, 620.0, &mut 0.0);
        s
    };

    // Empty search results omit the scrollable list container so only the empty card shows.
    let empty = build(&[]);
    assert!(empty.fixed_list());
    assert!(!empty.has_fixed_list_rows());
    assert!(empty.viewport.is_none());
    assert_eq!(empty.scroll_max, 0.0);
    assert!(empty.controls.iter().any(|c| matches!(c.action, Action::ClearFontSearch)));

    // Short filtered lists without scrollbars keep symmetric left/right row insets inside the card.
    let short = build(&["Microsoft YaHei UI".into(), "Segoe UI".into()]);
    let viewport = short.viewport.expect("non-empty font list should have a viewport");
    assert_eq!(short.scroll_max, 0.0);
    for row in short.controls.iter().filter(|c| Scene::list_row(c)) {
        assert_eq!(row.bounds.left - viewport.left, 4.0);
        assert_eq!(viewport.right - row.bounds.right, 4.0);
    }
}

#[test]
#[ignore = "Native composition window; run alone to isolate STA graphics lifetime"]
fn native_font_search_tracks_window_and_handles_clear_and_page_leave() {
    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    host::show_at(&state, PanelId::new(1), 0).unwrap();
    let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
    crate::pane::test_support::wait_until_revealed(hwnd);
    unsafe {
        assert!(windows_sys::Win32::UI::Input::Ime::ImmGetContext(hwnd).is_null(),
            "non-text settings canvas must not activate an IME");
        let mut bounds = RECT::default();
        GetClientRect(hwnd, &raw mut bounds);
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        let width = bounds.right as f32 / scale;
        let nav = with_titlebar(
            scene(
                width,
                bounds.bottom as f32 / scale - TITLE_HEIGHT,
                0,
                false,
                (PanelTheme::Dark, Backdrop::Mica),
                Default::default(),
            ),
            width,
            false,
        );
        let click = |rect: Rect| {
            let x = ((rect.left + rect.right) * 0.5 * scale) as u16;
            let y = ((rect.top + rect.bottom) * 0.5 * scale) as u16;
            let lp = (u32::from(x) | (u32::from(y) << 16)) as isize;
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, lp);
            SendMessageW(hwnd, WM_LBUTTONUP, 0, lp);
            SendMessageW(hwnd, WM_PAINT, 0, 0);
        };
        click(
            nav.controls
                .iter()
                .find(|c| matches!(c.action, Action::Page(11)))
                .unwrap()
                .bounds,
        );
        let editor = GetPropW(hwnd, windows_sys::w!("LucidDesk.FontSearch"));
        assert!(!editor.is_null());
        assert!(windows_sys::Win32::UI::Input::Ime::ImmGetContext(editor).is_null(),
            "opening the font page must not activate an IME");
        SetFocus(editor);
        let input = windows_sys::Win32::UI::Input::Ime::ImmGetContext(editor);
        assert!(!input.is_null(), "focused font search must restore its default IME context");
        windows_sys::Win32::UI::Input::Ime::ImmReleaseContext(editor, input);

        assert_ne!(IsWindowVisible(editor), 0);
        SetWindowTextW(editor, windows_sys::w!("微软雅黑"));
        assert_eq!(GetWindowTextLengthW(editor), 4);
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        crate::pane::test_support::assert_editor_stable(editor, || {
            for x in [40, 320, 440] {
                SendMessageW(hwnd, WM_MOUSEMOVE, 0, (200 << 16) | x);
                SendMessageW(hwnd, WM_PAINT, 0, 0);
            }
        });
        crate::i18n::with_locale(2, || {
            SendMessageW(hwnd, crate::i18n::CHANGED, 0, 0);
            SendMessageW(hwnd, WM_PAINT, 0, 0);
            assert_eq!(
                GetPropW(hwnd, windows_sys::w!("LucidDesk.FontSearch")),
                editor
            );
            let mut query = [0u16; 32];
            let count = GetWindowTextW(editor, query.as_mut_ptr(), query.len() as i32);
            assert_eq!(
                String::from_utf16_lossy(&query[..count as usize]),
                "微软雅黑"
            );
        });

        SendMessageW(editor, WM_KEYDOWN, VK_ESCAPE as usize, 0);
        assert_eq!(GetWindowTextLengthW(editor), 0);
        SetWindowTextW(editor, windows_sys::w!("missing-font"));
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        let mut field = RECT::default();
        GetWindowRect(editor, &raw mut field);
        let mut point = windows_sys::Win32::Foundation::POINT {
            x: field.right + (16.0 * scale) as i32,
            y: (field.top + field.bottom) / 2,
        };
        ScreenToClient(hwnd, &raw mut point);
        let lp = (point.x as u16 as u32 | ((point.y as u16 as u32) << 16)) as isize;
        SendMessageW(hwnd, WM_LBUTTONDOWN, 1, lp);
        SendMessageW(hwnd, WM_LBUTTONUP, 0, lp);
        assert_eq!(
            GetWindowTextLengthW(editor),
            0,
            "clear button must clear the native editor"
        );
        ShowWindow(hwnd, SW_MINIMIZE);
        assert_ne!(IsIconic(hwnd), 0, "settings did not minimize");
        assert_eq!(IsWindowVisible(editor), 0, "font editor stayed visible while minimized");
        ShowWindow(hwnd, SW_RESTORE);
        SendMessageW(hwnd, WM_PAINT, 0, 0);
        assert_ne!(IsWindowVisible(editor), 0);
        let mut before = RECT::default();
        GetWindowRect(editor, &raw mut before);
        let mut owner = RECT::default();
        GetWindowRect(hwnd, &raw mut owner);
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            owner.left + 20,
            owner.top + 20,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let mut after = RECT::default();
        GetWindowRect(editor, &raw mut after);
        assert_eq!((after.left - before.left, after.top - before.top), (20, 20));
        click(
            nav.controls
                .iter()
                .find(|c| matches!(c.action, Action::Page(0)))
                .unwrap()
                .bounds,
        );
        assert_eq!(IsWindowVisible(editor), 0);
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
    }
}

#[test]
fn font_search_matches_words_fullwidth_and_separators() {
    let names: Vec<String> = [
        "Microsoft YaHei UI",
        "Maple Mono NF-CN",
        "Noto Sans SC",
        "微软雅黑",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    for query in [
        "yahei microsoft",
        "ＭＩＣＲＯＳＯＦＴ　ＵＩ",
        "microsoftyahei",
    ] {
        assert_eq!(filter_fonts(&names, query), names[..1]);
    }
    for query in ["CN maple", "nf_cn", "MapleMono"] {
        assert_eq!(filter_fonts(&names, query), names[1..2]);
    }
    assert_eq!(filter_fonts(&names, "软 雅"), names[3..]);
    assert_eq!(filter_fonts(&names, "  UI  "), names[..1]);
    assert_eq!(filter_fonts(&names, "雅黑"), names[3..]);
    assert_eq!(filter_fonts(&names, ""), names);
    assert!(filter_fonts(&names, "missing-font").is_empty());
    assert_eq!(filter_fonts(&names, "  "), names);
    assert!(filter_fonts(&names, "maple yahei").is_empty());
}

#[test]
#[ignore = "Process-wide GDI counts; run alone to exclude other rendering tests"]
fn search_font_lifetime_survives_detached_callback_and_releases_on_close() {
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe {
        for detached_first in [false, true] {
            for _ in 0..32 {
                use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetGuiResources};
                let process = GetCurrentProcess();
                let before = windows_sys::Win32::System::Threading::GetGuiResources(process, 0);
                let owner = CreateWindowExW(
                    0,
                    windows_sys::w!("STATIC"),
                    windows_sys::w!("Font lifetime"),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                );
                assert!(!owner.is_null());
                windows_sys::Win32::UI::Shell::SetWindowSubclass(owner, Some(frame_proc), 1, 0);
                let editor = luciddesk_ui::native_edit::create_search_popup(owner);
                assert!(!editor.is_null());
                let font = luciddesk_ui::native_edit::EditFont::new("Segoe UI", 14).unwrap();
                let resources: SearchFontOwner = Rc::new(RefCell::new(Some(font)));
                let weak = Rc::downgrade(&resources);
                assert!(attach_search_lifetime(editor, &resources));
                SetPropW(owner, windows_sys::w!("LucidDesk.FontSearch"), editor);
                resources.borrow().as_ref().unwrap().apply(editor, false);
                assert!(
                    GetGuiResources(process, 0) > before,
                    "probe must allocate GDI resources"
                );
                assert_eq!(Rc::strong_count(&resources), 2);
                if detached_first {
                    drop(resources);
                    assert!(
                        weak.upgrade().is_some(),
                        "editor must keep its selected font alive"
                    );
                    DestroyWindow(owner);
                } else {
                    DestroyWindow(owner);
                    assert!(
                        resources.borrow().is_none(),
                        "native destruction releases the font even with a live callback"
                    );
                    drop(resources);
                }
                assert_eq!(IsWindow(editor), 0);
                assert!(weak.upgrade().is_none());
                GdiFlush();
                let after = windows_sys::Win32::System::Threading::GetGuiResources(process, 0);
                // GDI can retain a deleted font in its internal cache, so a stale
                // handle's GetObjectType is not a measure of process ownership.
                assert_eq!(
                    after, before,
                    "closing the editor must restore the GDI resource count"
                );
            }
        }
    }
}

#[test]
#[ignore = "Native window memory measurement; run alone on an interactive desktop"]
fn native_daily_memory_lifecycle() {
    use crate::pane::test_support::{ProcessResources, assert_memory_stable};
    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    let settle = || {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(250);
        while std::time::Instant::now() < until {
            unsafe {
                let mut message = MSG::default();
                while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    let mut closed = Vec::with_capacity(60);
    for _ in 0..60 {
        for page in [GENERAL_PAGE, 0, PANEL_LAYOUT_PAGE, FOLDER_PANELS_PAGE, 11, 5, 3] {
            host::show_at(&state, PanelId::new(1), page).unwrap();
            let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
            unsafe {
                SendMessageW(hwnd, SELECT_TEST_PAGE, page, 0);
                SendMessageW(hwnd, WM_PAINT, 0, 0);
            }
            settle();
            let editor = unsafe { GetPropW(hwnd, windows_sys::w!("LucidDesk.FontSearch")) };
            assert_eq!(!editor.is_null() && unsafe { IsWindowVisible(editor) } != 0, page == 11,
                "font editor visibility must match the actual page");
        }
        let hwnd = state.borrow().settings.as_ref().unwrap().hwnd().cast();
        let editor = unsafe { GetPropW(hwnd, windows_sys::w!("LucidDesk.FontSearch")) };
        unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
        settle();
        assert!(editor.is_null() || unsafe { IsWindow(editor) } == 0, "search window survived settings close");
        assert!(state.borrow().settings.is_none());
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        assert_eq!(Rc::strong_count(&state), 1);
        let current = ProcessResources::current();
        closed.push(current);
        if closed.len() > 12 {
            let warm = closed[11];
            // Input services may initialize lazily during the first few cycles.
            assert!(current.gdi <= warm.gdi + 1 && current.user <= warm.user + 2 && current.handles <= warm.handles + 8,
                "native resources accumulated: warm={warm:?}, current={current:?}");
        }
    }
    assert_memory_stable("settings", &closed, 20..30);

    // Exercise the real pane window, model, and renderer with 8 MiB of icons.
    for _ in 0..8 {
        create_view(&state, PanelId::new(1)).unwrap();
        let model = state.borrow().views[0].model.clone();
        let weak_model = Rc::downgrade(&model);
        let template = model.borrow().items[0].clone();
        model.borrow_mut().items = (0..128).map(|index| {
            let mut item = template.clone();
            item.identity = ShellIdentity::Namespace { parsing_name: format!("memory-icon:{index}") };
            item.label = format!("Memory icon {index}");
            item.image = Some(Arc::new(super::super::assets::Pixels {
                width: 128, height: 128, data: vec![index as u8; 128 * 128 * 4],
            }));
            item
        }).collect();
        drop(template);
        let images: Vec<_> = model.borrow().items.iter()
            .map(|item| Arc::downgrade(item.image.as_ref().unwrap())).collect();
        let hwnd = state.borrow().views[0].window.hwnd().cast();
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0); }
        settle();
        drop(model);
        let view = state.borrow_mut().views.remove(0);
        drop(view);
        settle();
        assert!(weak_model.upgrade().is_none(), "pane callback retained the model");
        assert!(images.iter().all(|image| image.upgrade().is_none()), "renderer retained closed pane icons");
    }
}
#[test]
fn grouped_navigation_keeps_routes_selection_and_scrolling_in_all_languages() {
    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            let entries = layout::navigation();
            for entry in &entries {
                assert!(luciddesk_ui::control_style::ICON_GLYPHS.contains(&entry.icon),
                    "Navigation icon missing from font coverage check: {}", entry.label);
            }
            let builtin: Vec<_> = entries.iter().filter_map(|entry| match entry.action {
                Action::Page(id) if id != 15 => Some(id), _ => None,
            }).collect();
            assert_eq!(builtin, [13, 11, 0, 1, 8, 4, 16, 3, 6, 5]);
            let headings: Vec<_> = entries.iter().filter_map(|entry| {
                entry.section.and_then(|_| match entry.action { Action::Page(id) => Some(id), _ => None })
            }).collect();
            assert!(headings.starts_with(&[13, 0, 4, 6]));
            assert_ne!(entries[1].icon, entries[2].icon);
            for (page, selected_page) in [(13, 13), (7, 0), (9, 6), (6, 6), (5, 5)] {
                for (height, mut offset) in [
                    (260.0, 0.0), (600.0, 0.0), (900.0, 0.0),
                    (260.0, 1000.0), (600.0, 1000.0), (900.0, 1000.0),
                ] {
                    let mut scene = layout::scene(1000.0, height, page, false,
                        (PanelTheme::Dark, Backdrop::Acrylic), Default::default());
                    let selected: Vec<_> = scene.controls.iter().filter(|control|
                        matches!(control.kind, ControlKind::Navigation(_)) && control.selected).collect();
                    assert_eq!(selected.len(), 1);
                    assert!(matches!(selected[0].action, Action::Page(id) if id == selected_page));
                    for (bounds, _, style) in &scene.text[scene.navigation_text.clone()] {
                        if *style == 8 {
                            assert_eq!(bounds.left, Tokens::NAV_LEADING);
                            for control in scene.controls.iter().filter(|c| matches!(c.kind, ControlKind::Navigation(_))) {
                                assert!(bounds.bottom <= control.bounds.top || bounds.top >= control.bounds.bottom);
                            }
                        }
                    }
                    let icons: Vec<_> = scene.controls.iter().filter_map(|control| {
                        let ControlKind::Navigation(icon) = control.kind else { return None; };
                        assert_eq!(control.bounds.left, Tokens::NAV_LEFT);
                        assert_eq!(control.bounds.bottom - control.bounds.top, NavigationItem::HEIGHT);
                        Some(icon)
                    }).collect();
                    assert!(icons.into_iter().eq(entries.iter().map(|entry| entry.icon)));
                    let heading = scene.text.iter().position(|(_, _, style)| *style == 3).unwrap();
                    let heading_top = scene.text[heading].0.top;
                    scene.reveal_navigation(&mut offset);
                    scene.scroll_navigation(&mut offset);
                    assert_eq!(scene.text[heading].0.top, heading_top);
                    let viewport = scene.navigation_viewport.unwrap();
                    let selected = scene.controls.iter().find(|c| matches!(c.kind, ControlKind::Navigation(_)) && c.selected).unwrap();
                    assert!(selected.bounds.top >= viewport.top && selected.bounds.bottom <= viewport.bottom);
                    assert_eq!(with_titlebar(scene, 1000.0, false).caption_icon.unwrap().left, Tokens::NAV_LEADING);
                }
            }
        });
    }
}

#[test]
fn about_glass_animates_only_during_entry_and_pointer_transitions() {
    use std::time::{Duration, Instant};
    let _sta = crate::pane::test_support::apartment();
    let device = GpuDevice::new_warp().unwrap();
    let target = super::super::canvas::Offscreen::new(&device, 720, 144).unwrap();
    let painter = Painter::new().unwrap();
    let mut scene = Scene::empty(Backdrop::Mica, 24.0, 0.0);
    SettingsForm::continuation(&mut scene, 720.0, 20.0).brand(crate::i18n::text("edition-portable"));
    let mut motion = motions::InterfaceMotion::default();
    let start = Instant::now();
    let mut rest = Vec::new();
    let mut export = std::env::var_os("LUCIDDESK_TEST_EXPORT_BRAND").map(|_| {
        std::fs::File::create(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/brand.bgra")).unwrap()
    });
    for ms in (0..2000).step_by(20) {
        motion.brand_pointer = (640..1320).contains(&ms).then_some((505.0 + (ms % 90) as f32, 60.0));
        let (frame, active) = motion.frame(&scene, motions::MotionInput {
            owner: std::ptr::null_mut(), hover: None, pressed: None, scrollbar: None,
            now: start + Duration::from_millis(ms), enabled: true,
        });
        assert_eq!(active, ms < 400 || (640..960).contains(&ms) || (1320..1640).contains(&ms), "{ms} ms");
        if ms == 100 {
            let [a, b, c] = frame.brand.slide;
            assert!(0.0 < a && a < b && b < c);
        }
        if (960..1320).contains(&ms) {
            assert!(frame.brand.sweep.is_none() && frame.brand.hover > 0.99);
        }
        if export.is_none() && !matches!(ms, 400 | 800 | 960 | 1640) { continue; }
        painter.paint_animated(&target.target, &scene, 720.0, 144.0, 1.0, true, false,
            None, None, &std::collections::HashMap::new(), frame, false).unwrap();
        let pixels = target.pixels().unwrap();
        if let Some(file) = &mut export {
            use std::io::Write;
            file.write_all(&pixels).unwrap();
        }
        match ms {
            400 => rest = pixels,
            800 | 960 => {
                assert!(pixels != rest);
                // Only the glass panes may move. The logo and the labels must remain pixel-stable.
                for bounds in scene.app_icon.iter().chain(scene.text.iter().map(|(r, _, _)| r)) {
                    for y in bounds.top as usize..bounds.bottom.ceil() as usize {
                        let row = y * 720;
                        let span = (row + bounds.left as usize) * 4..(row + bounds.right.ceil() as usize) * 4;
                        assert!(pixels[span.clone()] == rest[span]);
                    }
                }
            }
            1640 => assert!(pixels == rest),
            _ => {}
        }
    }
}

#[test]
fn about_shows_the_embedded_build_commit_in_all_languages() {
    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            let mut body = layout::scene(1000.0, 700.0, 5, false,
                (PanelTheme::Dark, Backdrop::Acrylic), Default::default());
            layout::about_status(&mut body, 1000.0, false);
            let version = concat!("v", env!("CARGO_PKG_VERSION"), " (", env!("LUCIDDESK_BUILD_REVISION"), ")");
            assert_eq!(body.text.iter().filter(|(_, text, _)|
                text.starts_with(version)).count(), 1);
        });
    }
}

#[test]
fn msix_about_only_offers_the_store_link_for_store_installs() {
    use crate::updates::{Channel, Controller, PAGE, STORE_PAGE};
    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            for channel in [Channel::Store, Channel::Managed] {
                let updates = Controller::with_channel(channel);
                let mut body = layout::scene(800.0, 568.0, 5, false,
                    (PanelTheme::Dark, Backdrop::Mica), Default::default());
                layout::about_updates(&mut body, 800.0, runtime::DesktopStatus::Connected, false, &updates, true);
                let message = updates.status();
                assert!(body.text.iter().any(|(_, label, style)| label == updates.edition() && *style == Tokens::MONO_BADGE));
                assert!(!body.update_available);
                assert!(body.text.iter().any(|(_, text, _)| text == &message));
                assert!(body.controls.iter().any(|c| matches!(c.action, Action::CurrentReleaseNotes)
                    && matches!(c.kind, ControlKind::Button) && c.enabled));
                assert!(!body.controls.iter().any(|c| matches!(c.action,
                    Action::Update | Action::ViewUpdate | Action::AutoCheckUpdates(_)
                    | Action::ProjectLink(PAGE))));
                let mut links = body.controls.iter().filter(|c| matches!(c.action,
                    Action::ProjectLink(STORE_PAGE)));
                if channel == Channel::Store {
                    let button = links.next().unwrap();
                    assert_eq!(button.label, crate::i18n::text("update-open-store"));
                    assert!(button.enabled && button.bounds.right <= 800.0);
                    assert!(message.contains("Microsoft Store"));
                }
                assert!(links.next().is_none());
            }
        });
    }
}

#[test]
fn available_update_keeps_the_title_and_emphasizes_view_in_all_languages() {
    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            for width in [800.0, 940.0] {
                let mut body = layout::scene(width, 568.0, 5, false,
                    (PanelTheme::Dark, Backdrop::Mica), Default::default());
                let updates = crate::updates::Controller::with_available_version("99.1.2");
                layout::about_updates(&mut body, width, runtime::DesktopStatus::Connected, false, &updates, true);
                assert!(body.update_available);
                let time = body.text.iter().find(|(_, text, _)| text.contains(updates.last_checked().unwrap())).unwrap().0;
                for control in body.controls.iter().filter(|c| matches!(c.action, Action::AutoCheckUpdates(_) | Action::Dropdown(_))) {
                    let b = control.bounds;
                    assert!(time.top >= b.bottom || time.right <= b.left || time.left >= b.right);
                }
                let title = body.text.iter().find(|(_, text, _)| text == crate::i18n::text("update-title")).unwrap().0;
                let status = body.text.iter().find(|(_, text, _)| text.contains("99.1.2")).unwrap().0;
                assert!(title.bottom <= status.top);
                let view = body.controls.iter().find(|c| matches!(c.action,
                    Action::ViewUpdate)).unwrap();
                let notes = body.controls.iter().find(|c| matches!(c.action, Action::CurrentReleaseNotes)).unwrap();
                assert_ne!(notes.label, view.label);
                assert!(view.enabled && matches!(view.kind, ControlKind::PrimaryButton));
                assert!(notes.enabled && matches!(notes.kind, ControlKind::Button));
                let card = body.cards.iter().find(|r| contains(r, title.left, title.top)).unwrap();
                for bounds in [view.bounds, notes.bounds] {
                    assert!(bounds.left >= card.left && bounds.right <= card.right);
                    assert!(bounds.top >= card.top && bounds.bottom <= card.bottom);
                }
                let mut scene = with_titlebar(body, width, false);
                if locale <= 1 {
                    scene.scroll_to(width, if width >= 940.0 { 620.0 } else { 560.0 }, &mut 0.0);
                    assert_eq!(scene.scroll_max, 0.0, "locale={locale}, width={width}");
                }
                if locale == 0 && width == 940.0 {
                    let _apartment = crate::pane::test_support::apartment();
                    let painter = Painter::new().unwrap();
                    let device = GpuDevice::new_warp().unwrap();
                    scene.scroll_to(width, 700.0, &mut 0.0);
                    for dark in [false, true] {
                        let bitmap = super::super::canvas::Offscreen::new(&device, 940, 700).unwrap();
                        painter.paint(&bitmap.target, &scene, width, 700.0, 1.0, dark,
                            false, None, None, &Default::default()).unwrap();
                        let pixels = bitmap.pixels().unwrap();
                        assert!(pixels.chunks_exact(4).all(|pixel| pixel[3] == 255));
                        if std::env::var_os("LUCIDDESK_TEST_EXPORT_SNAPSHOTS").is_some() {
                            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                                .join(format!("../target/update-available-{}.bgra", if dark { "dark" } else { "light" }));
                            std::fs::write(path, pixels).unwrap();
                        }
                    }
                }
            }
        });
    }
}

#[test]
fn about_exposes_automatic_update_switch_and_manual_actions_in_all_languages() {
    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            for enabled in [false, true] {
                let mut body = layout::scene(900.0, 568.0, 5, false,
                    (PanelTheme::Dark, Backdrop::Mica), Default::default());
                layout::about_updates(&mut body, 900.0, runtime::DesktopStatus::Connected, false,
                    &crate::updates::Controller::default(), enabled);
                let toggle = body.controls.iter().find(|c| matches!(c.action, Action::AutoCheckUpdates(_))).unwrap();
                assert!(toggle.enabled);
                assert!(matches!(toggle.action, Action::AutoCheckUpdates(value) if value != enabled));
                let route = body.controls.iter().find(|c| matches!(&c.action, Action::Dropdown(options)
                    if matches!(options[0].1, Action::UpdateRoute("auto")) && options[0].2 && options.len() == 3)).unwrap();
                assert!(route.enabled && route.bounds.left >= toggle.bounds.right);
                assert!(toggle.is_toggle());
                assert_eq!(toggle.selected, enabled);
                let card = body.cards.iter().find(|card|
                    contains(card, toggle.bounds.left, toggle.bounds.top)).unwrap();
                for control in body.controls.iter().filter(|c|
                    matches!(c.action, Action::Update | Action::CurrentReleaseNotes)) {
                    assert!(contains(card, control.bounds.left, control.bounds.top));
                    assert!(control.bounds.bottom < toggle.bounds.top);
                }
                assert!(body.controls.iter().any(|c| matches!(c.action, Action::Update)
                    && c.enabled && matches!(c.kind, ControlKind::PrimaryButton)));
                assert!(!body.controls.iter().any(|c| matches!(c.action, Action::ProjectLink(crate::updates::PAGE))));
                let label = |key| body.text.iter().find(|(_, text, _)| text == crate::i18n::text(key)).unwrap().0;
                let connection = label("ui-desktop-connection");
                assert!(card.bottom <= connection.top);
                let summary = crate::system_info::system().summary();
                let system = body.text.iter().find(|(_, value, _)| value.contains(&summary)).unwrap();
                let arch = body.text.iter().find(|(_, value, style)| value == crate::system_info::display_arch() && *style == Tokens::NEUTRAL_BADGE).unwrap();
                assert!(connection.bottom <= system.0.top && arch.0.top >= connection.bottom);
                let notice = crate::i18n::format("update-available", &[("version", "99.1.2".into())]);
                assert!(notice.contains("99.1.2"));
                assert!(!notice.contains("update-available"));
            }
        });
    }
}

#[test]
fn about_opens_update_details_for_both_verified_and_manual_releases() {
    for installable in [false, true] {
        let mut body = layout::scene(
            900.0,
            568.0,
            5,
            false,
            (PanelTheme::Dark, Backdrop::Mica),
            Default::default(),
        );
        let updates = crate::updates::Controller::with_release("99.1.2", installable);
        layout::about_updates(&mut body, 900.0, runtime::DesktopStatus::Connected, false, &updates, true);
        assert!(body.controls.iter().any(|control|
            matches!(control.action, Action::ViewUpdate) && matches!(control.kind, ControlKind::PrimaryButton)));
        assert!(body.controls.iter().any(|control| matches!(control.action, Action::CurrentReleaseNotes)));
        assert!(!body.controls.iter().any(|control| matches!(control.action, Action::ProjectLink(crate::updates::PAGE))));
    }
}

#[test]
fn about_offers_retry_and_current_notes_when_manifest_verification_fails() {
    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            let mut body = layout::scene(800.0, 568.0, 5, false,
                (PanelTheme::Dark, Backdrop::Mica), Default::default());
            let updates = crate::updates::Controller::with_failed_manifest("99.1.2", "invalid signature");
            layout::about_updates(&mut body, 800.0, runtime::DesktopStatus::Connected, false, &updates, true);
            let expected = crate::i18n::format("update-available-unverified", &[("version", "99.1.2".into())]);
            assert!(body.text.iter().any(|(_, text, style)|
                text.contains(&expected) && *style != Tokens::STATUS_GOOD));
            let retry = body.controls.iter().find(|c| matches!(c.action, Action::Update)).unwrap();
            assert_eq!(retry.label, crate::i18n::text("update-retry-check"));
            assert!(retry.enabled && matches!(retry.kind, ControlKind::PrimaryButton));
            assert!(body.controls.iter().any(|c| matches!(c.action, Action::CurrentReleaseNotes)
                && c.enabled && matches!(c.kind, ControlKind::Button)));
            assert!(!body.controls.iter().any(|c| matches!(c.action, Action::ProjectLink(crate::updates::PAGE))));
            assert!(!body.controls.iter().any(|c| matches!(c.action, Action::ViewUpdate)));
        });
    }
}

#[test]
fn about_keeps_the_same_cancel_button_when_confirmation_wins() {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let directory = tempfile::tempdir().unwrap();
    let mut child = Command::new("cmd.exe").arg("/D").stdin(Stdio::piped())
        .stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let input = child.stdin.take().unwrap();
    let mut updates = crate::updates::Controller::with_running_installer(child, directory.path().to_path_buf());
    let update_controls = |updates: &crate::updates::Controller, enabled| {
        let mut body = layout::scene(900.0, 568.0, 5, false,
            (PanelTheme::Dark, Backdrop::Mica), Default::default());
        layout::about_updates(&mut body, 900.0, runtime::DesktopStatus::Connected, false, updates, true);
        let cancel = body.controls.iter().find(|control| matches!(control.action, Action::CancelUpdate)).unwrap();
        assert_eq!(cancel.enabled, enabled);
        assert!(!body.controls.iter().any(|control| matches!(control.action,
            Action::Update | Action::ViewUpdate | Action::ProjectLink(crate::updates::PAGE))));
        cancel.bounds
    };
    let original = update_controls(&updates, true);

    // The updater claims confirmation while Settings still holds the preparation stage.
    std::fs::write(directory.path().join("status.json"), br#"{"Downloading":100}"#).unwrap();
    std::fs::write(directory.path().join("decision"), b"").unwrap();
    updates.cancel_install().unwrap();
    updates.poll();
    assert_eq!(updates.status(), crate::i18n::text("update-awaiting-confirmation"));
    let confirming = update_controls(&updates, false);
    assert_eq!((confirming.left, confirming.right), (original.left, original.right));

    std::fs::write(directory.path().join("status.json"), br#""Applying""#).unwrap();
    updates.poll();
    assert_eq!(updates.status(), crate::i18n::text("update-applying"));
    update_controls(&updates, false);

    drop(input);
    let until = Instant::now() + Duration::from_secs(5);
    while updates.busy() {
        assert!(Instant::now() < until, "fixture did not exit after closing its input");
        updates.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn about_hero_status_and_resource_grid_fit_cleanly_in_all_languages() {
    use luciddesk_ui::controls::BadgeTone;

    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            for width in [800.0, 940.0, 1440.0] {
                let mut body = layout::scene(
                    width,
                    620.0 - TITLE_HEIGHT,
                    5,
                    false,
                    (PanelTheme::Dark, Backdrop::Mica),
                    Default::default(),
                );
                layout::about_status(&mut body, width, false);
                let mut scene = with_titlebar(body, width, false);
                scene.scroll_to(width, 620.0, &mut 0.0);

                let hero = scene.hero_banner.expect("about page must include hero banner");
                assert!(!scene.update_available);
                assert!(hero.left >= Tokens::content_x() && hero.right <= width);
                let notes = scene.controls.iter().find(|c| matches!(c.action, Action::CurrentReleaseNotes)).unwrap();
                assert!(notes.enabled && matches!(notes.kind, ControlKind::Button));
                assert_eq!(notes.label, crate::i18n::text("update-view-current-notes"));
                let toggle = scene.controls.iter().find(|c| matches!(c.action, Action::AutoCheckUpdates(_))).unwrap();
                let check = scene.controls.iter().find(|c| matches!(c.action, Action::Update)).unwrap();
                let card = scene.cards.iter().find(|r| contains(r, toggle.bounds.left, toggle.bounds.top)).unwrap();
                assert!(card.top > hero.bottom && notes.bounds.top >= card.top);
                assert!(notes.bounds.bottom < toggle.bounds.top);
                assert!(notes.bounds.left > check.bounds.right || notes.bounds.top > check.bounds.bottom);
                assert!(notes.bounds.left >= card.left && notes.bounds.right <= card.right);
                assert_eq!(scene.icon_badges.len(), 2);
                let edition = crate::updates::Controller::default().edition();
                if !edition.is_empty() {
                    assert!(scene.text.iter().any(|(r, text, _)| text == edition && r.top > hero.top && r.bottom < hero.bottom));
                }
                for (bounds, _) in &scene.meta_pills {
                    assert!(bounds.left >= Tokens::content_x() && bounds.right <= width);
                }
                let tiles: Vec<_> = scene
                    .controls
                    .iter()
                    .filter(|c| matches!(c.kind, ControlKind::ResourceTile(_)))
                    .collect();
                assert_eq!(tiles.len(), 6);
                let links = scene.cards.last().unwrap();
                assert!(tiles.iter().all(|tile| tile.bounds.top > links.top && tile.bounds.bottom < links.bottom));
                for path in ["guide", "privacy"] {
                    let expected = format!("https://luciddesk.bbkingdom365.com/{path}/");
                    assert!(tiles.iter().any(|tile| matches!(tile.action, Action::ProjectLink(url) if url == expected)));
                }
                for (i, a) in tiles.iter().enumerate() {
                    assert!(a.bounds.left >= Tokens::content_x() && a.bounds.right <= width);
                    for b in &tiles[i + 1..] {
                        assert!(
                            a.bounds.right <= b.bounds.left
                                || b.bounds.right <= a.bounds.left
                                || a.bounds.bottom <= b.bounds.top
                                || b.bounds.bottom <= a.bounds.top,
                            "resource tiles must not overlap (locale={locale}, width={width})"
                        );
                    }
                }
                if width >= 940.0 {
                    let columns = tiles.iter().take_while(|tile| tile.bounds.top < tiles[0].bounds.bottom).count();
                    assert!((2..=3).contains(&columns));
                    assert!(tiles[0].bounds.bottom < tiles[columns].bounds.top);
                    if locale == 0 || locale == 1 {
                        assert_eq!(columns, 3);
                        assert_eq!(scene.scroll_max, 0.0, "about page should fit default viewport without scroll");
                    }
                }
            }
        });
    }

    // Verify semantic badge tones for available update and failed manifest.
    let mut available_body = layout::scene(940.0, 580.0, 5, false, (PanelTheme::Dark, Backdrop::Mica), Default::default());
    layout::about_updates(&mut available_body, 940.0, runtime::DesktopStatus::Connected, false, &crate::updates::Controller::with_available_version("99.1.2"), true);
    assert_eq!(available_body.icon_badges[0].2, BadgeTone::Accent);
    assert!(available_body.text.iter().any(|(_, t, style)| t.contains("99.1.2") && *style == Tokens::STATUS_ACCENT_SMALL));

    let mut failed_body = layout::scene(940.0, 580.0, 5, false, (PanelTheme::Dark, Backdrop::Mica), Default::default());
    layout::about_updates(&mut failed_body, 940.0, runtime::DesktopStatus::Unavailable, false, &crate::updates::Controller::with_failed_manifest("99.1.2", "bad sig"), true);
    assert_eq!(failed_body.icon_badges[0].2, BadgeTone::Danger);
    assert_eq!(failed_body.icon_badges[1].2, BadgeTone::Danger);
    assert!(failed_body.text.iter().any(|(_, t, style)| t.contains("99.1.2") && *style == Tokens::STATUS_ERROR_SMALL));
}

#[test]
fn about_connection_and_system_share_one_card_in_all_states() {
    for locale in 0..7 {
        crate::i18n::with_locale(locale, || {
            for width in [800.0, 940.0, 1440.0] {
                use runtime::DesktopStatus;
                for status in [DesktopStatus::Unavailable, DesktopStatus::Connected, DesktopStatus::Reconnecting,
                    DesktopStatus::Failure { occupied: false, manager: None },
                    DesktopStatus::Failure { occupied: true, manager: None },
                    DesktopStatus::Failure { occupied: false, manager: Some("Stardock Fences") }] {
                    let make = |copied| {
                        let mut body = scene(width, 560.0, usize::MAX, false,
                            (PanelTheme::Dark, Backdrop::Mica), Default::default());
                        SettingsForm::continuation(&mut body, width, 76.0).desktop_connection(status, copied);
                        body
                    };
                    let body = make(false);
                    let copied = make(true);
                    assert_eq!(body.cards.len(), 1);
                    assert_eq!(body.separators.len(), 1);
                    let card = body.cards[0];
                    let sep = body.separators[0];
                    assert!(sep.top > card.top && sep.bottom < card.bottom);
                    let summary = crate::system_info::system().summary();
                    let info = body.text.iter().find(|(_, label, _)| label.contains(&summary)).unwrap().0;
                    let arch = body.text.iter().find(|(_, label, style)| {
                        label == crate::system_info::display_arch() && *style == Tokens::NEUTRAL_BADGE
                    }).unwrap().0;
                    assert!(info.top >= sep.bottom && info.bottom <= card.bottom);
                    assert!(arch.top >= sep.bottom && arch.bottom <= card.bottom);
                    let actions: Vec<_> = body.controls.iter().filter(|c|
                        matches!(c.action, Action::CopyDiagnostics | Action::Change(Event::RetryDesktop))).collect();
                    assert_eq!(actions.len(), 2);
                    let guidance = status.guidance();
                    let hint = body.text.iter().find(|(_, text, _)| Some(text.as_str()) == guidance.as_deref());
                    assert_eq!(hint.is_some(), matches!(status,
                        DesktopStatus::Failure { occupied: true, .. } | DesktopStatus::Failure { manager: Some(_), .. }));
                    if matches!(status, DesktopStatus::Failure { occupied: false, manager: None }) {
                        assert!(body.text.iter().any(|(_, text, _)| text == crate::i18n::text("desktop-status-unavailable-description")));
                    }
                    if let Some((bounds, text, _)) = hint {
                        assert!(bounds.bottom <= sep.top && bounds.right <= card.right - Tokens::INSET);
                        assert!(bounds.bottom - bounds.top + 0.1 >= components::text_height(text, 12.0, bounds.right - bounds.left));
                    }
                    let emphasize_retry = matches!(status, DesktopStatus::Unavailable | DesktopStatus::Failure { .. });
                    for action in actions {
                        let is_retry = matches!(action.action, Action::Change(Event::RetryDesktop));
                        assert_eq!(action.enabled, !is_retry || emphasize_retry);
                        assert_eq!(matches!(action.kind, ControlKind::PrimaryButton), emphasize_retry && is_retry);
                        if is_retry {
                            assert!(action.bounds.bottom <= sep.top);
                        } else {
                            assert!(matches!(action.kind, ControlKind::QuietButton(_)));
                            assert!(action.bounds.top >= sep.bottom);
                        }
                        assert!(action.bounds.left >= card.left + Tokens::INSET);
                        assert!(action.bounds.right <= card.right - Tokens::INSET);
                        assert!(action.bounds.bottom <= card.bottom - 4.0);
                        for (bounds, _, _) in body.text.iter().filter(|(bounds, _, _)| bounds.left >= card.left && bounds.top >= card.top) {
                            assert!(bounds.right <= action.bounds.left || bounds.left >= action.bounds.right
                                || bounds.bottom <= action.bounds.top || bounds.top >= action.bounds.bottom);
                        }
                        let after = copied.controls.iter().find(|c| std::mem::discriminant(&c.action) == std::mem::discriminant(&action.action)
                            && c.bounds.top == action.bounds.top).unwrap();
                        assert_eq!(action.bounds, after.bounds);
                    }
                    let (expected_tone, expected_style) = match status {
                        DesktopStatus::Connected => (luciddesk_ui::controls::BadgeTone::Success, Tokens::STATUS_PILL_GOOD),
                        DesktopStatus::Reconnecting => (luciddesk_ui::controls::BadgeTone::Accent, Tokens::STATUS_PILL_ACCENT),
                        DesktopStatus::Unavailable | DesktopStatus::Failure { .. } => {
                            (luciddesk_ui::controls::BadgeTone::Danger, Tokens::STATUS_PILL_ERROR)
                        }
                    };
                    assert_eq!(body.icon_badges[0].2, expected_tone);
                    assert_eq!(body.status_pills[0].1, expected_tone);
                    assert_eq!(body.activity.is_some(), status == DesktopStatus::Reconnecting);
                    assert!(body.text.iter().any(|(_, _, style)| *style == expected_style));
                }
            }
            let state = super::super::tests::test_state();
            assert_ne!(runtime::status(&state), crate::i18n::text("ui-desktop-groups-connected"));
        });
    }
}

#[test]
fn rendering_mode_shows_matching_corner_controls_without_losing_saved_radius() {
    let _sta = crate::pane::test_support::apartment();
    let store = WorkspaceStore::open_in_memory().unwrap();
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            interface_flags::PANEL_SHADOW.save(&WorkspaceStore::open_in_memory().unwrap(), self.0).unwrap();
        }
    }
    let _restore = Restore(interface_flags::PANEL_SHADOW.get());
    for enabled in [true, false] {
        interface_flags::PANEL_SHADOW.save(&store, enabled).unwrap();
        let options = luciddesk_core::PaneOptions { corner_radius: 24.0, ..Default::default() };
        let page = scene(800.0, 560.0, 1, false, (PanelTheme::Dark, Backdrop::Mica), options);
        let appearance = scene(800.0, 600.0, 0, false, (PanelTheme::Dark, Backdrop::Mica), options);
        let mode: Vec<_> = appearance.controls.iter().filter(|control|
            matches!(control.action, Action::Change(Event::SetSystemRendering(_)))).collect();
        if windows_before_11() {
            assert!(mode.is_empty());
        } else {
            let first = appearance.controls.iter().find(|control| control.bounds.left >= Tokens::content_x()).unwrap();
            assert!(matches!(first.action, Action::Change(Event::SetSystemRendering(_))));
            assert_eq!(mode.len(), 2);
            assert_eq!(mode.iter().filter(|control| control.selected).count(), 1);
            for control in mode {
                let Action::Change(Event::SetSystemRendering(system)) = control.action else { unreachable!() };
                assert_eq!(control.selected, system == enabled);
            }
        }
        let system = enabled && !windows_before_11();
        assert_eq!(interface_flags::PANEL_SHADOW.get(), enabled);
        assert_eq!(interface_flags::effective_panel_shadow(), system);
        let radius = page.controls.iter().find(|control| matches!(control.action, Action::Radius(_)));
        let styles = page.controls.iter().find_map(|control| match &control.action {
            Action::Dropdown(choices) if choices.iter().any(|(_, action, _)| matches!(action, Action::Change(Event::SetSystemCorners(_)))) => Some(choices),
            _ => None,
        });
        if system {
            assert!(radius.is_none());
            let styles = styles.unwrap();
            assert_eq!(styles.len(), 3);
            assert_eq!(styles.iter().filter(|(_, _, selected)| *selected).count(), 1);
        } else {
            assert!(styles.is_none());
            let radius = radius.unwrap();
            assert!(radius.enabled);
            assert!(matches!(radius.action, Action::Radius(24.0)));
        }
        assert_eq!(interface_flags::pane_corner_radius(24.0), if system { 0.0 } else { 24.0 });
    }
}

#[test]
fn icon_defaults_keep_existing_panels_scale_available() {
    let store = luciddesk_storage::WorkspaceStore::open_in_memory().unwrap();
    struct Restore<'a>(&'a luciddesk_storage::WorkspaceStore, bool);
    impl Drop for Restore<'_> {
        fn drop(&mut self) { interface_flags::ICON_ONLY.save(self.0, self.1).unwrap(); }
    }
    let _restore = Restore(&store, interface_flags::ICON_ONLY.get());
    let options = luciddesk_core::PaneOptions { grid_scale: 150.0, ..Default::default() };
    for enabled in [false, true, false] {
        interface_flags::ICON_ONLY.save(&store, enabled).unwrap();
        let s = scene(800.0, 600.0, 1, false, (PanelTheme::Dark, Backdrop::Mica), options);
        let size_choices: Vec<_> = s.controls.iter().filter(|c|
            matches!(c.action, Action::Change(Event::SetIconSize(_)))).collect();
        let scales: Vec<_> = s.controls.iter().filter(|c|
            matches!(c.action, Action::GridSize(_))).collect();
        assert_eq!(size_choices.len(), if enabled { 3 } else { 0 });
        assert_eq!(scales.len(), 1);
        if !enabled { assert!(matches!(scales[0].action, Action::GridSize(150.0))); }
        if enabled { assert_eq!(size_choices.iter().filter(|c| c.selected).count(), 1); }
    }
}

#[test]
fn switch_motion_does_not_transfer_to_a_different_or_moved_control() {
    let old = Control {
        bounds: Rect::from_xywh(300.0, 200.0, 40.0, 24.0),
        label: String::new(),
        action: Action::Change(Event::SetTitleEmojiColor(true)),
        selected: false,
        kind: ControlKind::Toggle,
        enabled: true,
    };
    let mut new = old.clone();
    new.action = Action::Change(Event::SetTitleEmojiColor(false));
    new.selected = true;
    assert!(old.same_toggle(&new));
    new.action = Action::Change(Event::ToggleIconOnly);
    assert!(!old.same_toggle(&new));
    new = old.clone();
    new.bounds.top += 50.0;
    assert!(!old.same_toggle(&new));
    new = old.clone();
    new.kind = ControlKind::Button;
    assert!(!old.same_toggle(&new));
}

#[test]
fn graphics_controls_preserve_choices_and_show_missing_adapters() {
    use luciddesk_core::{GraphicsPreferences, RenderMode};
    use luciddesk_window::composition::AdapterChoice;
    let _sta = crate::pane::test_support::apartment();
    let long_name = "Example Graphics Professional 8000 Mobile";
    let mut adapters = Some(vec![
        AdapterChoice { id: "first".into(), name: "Integrated GPU".into() },
        AdapterChoice { id: "second".into(), name: long_name.into() },
    ]);
    let mut scene = |mode, id: &str| {
        let preferences = GraphicsPreferences { mode, adapter: id.into() };
        let mut body = Scene::empty(Backdrop::Mica, 212.0, 32.0);
        graphics::View::capture(&preferences, &mut adapters)
            .draw(&mut SettingsForm::new(&mut body, 800.0, ""));
        body
    };
    for mode in [RenderMode::Auto, RenderMode::Software, RenderMode::Hardware] {
        let body = scene(mode, "second");
        assert_eq!(body.controls.len(), if mode == RenderMode::Software { 1 } else { 2 });
        let toggle = &body.controls[0];
        assert!(toggle.is_toggle());
        assert_eq!(toggle.selected, mode != RenderMode::Software);
        let next = if toggle.selected { RenderMode::Software } else { RenderMode::Auto };
        assert!(matches!(toggle.action, Action::GraphicsMode(value) if value == next));
    }
    let body = scene(RenderMode::Hardware, "second");
    let Action::Dropdown(options) = &body.controls[1].action else { panic!() };
    assert_eq!(options.len(), 3);
    assert!(matches!(&options[0].1, Action::GraphicsAdapter(id) if id.is_empty()));
    assert!(matches!(&options[2].1, Action::GraphicsAdapter(id) if id == "second"));
    assert!(options[2].2);
    assert_eq!(body.controls[1].label, long_name);
    let bounds = body.controls[1].bounds;
    let padding = control_style::COMBO_TEXT_INSET + control_style::COMBO_CHEVRON_INSET
        + control_style::ICON_SIZE + control_style::ICON_GAP;
    assert!(bounds.right - bounds.left >= components::text_width(long_name, control_style::TEXT) + padding);
    let missing = scene(RenderMode::Hardware, "unplugged");
    assert_eq!(missing.controls[1].label, crate::i18n::text("graphics-missing"));
    let defaults = GraphicsPreferences::default();
    let reset = scene(defaults.mode, &defaults.adapter);
    assert!(reset.controls[0].selected);
    assert_eq!(reset.controls[1].label, crate::i18n::text("graphics-auto"));
}

#[test]
fn graphics_actions_apply_immediately_and_keep_the_saved_adapter() {
    let _sta = crate::pane::test_support::apartment();
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    graphics::save(&state, "graphics_mode", "software").unwrap();
    let device = native_graphics::gpu_device().unwrap();
    assert!(luciddesk_window::composition::graphics_status().unwrap().software);
    graphics::save(&state, "graphics_adapter", "unplugged").unwrap();
    assert!(device.is_current());
    graphics::save(&state, "graphics_mode", "auto").unwrap();
    assert!(!device.is_current());
    native_graphics::gpu_device().unwrap();
    let status = luciddesk_window::composition::graphics_status().unwrap();
    assert!(status.fallback || status.forced);
    assert_eq!(state.borrow().store.graphics_preferences().unwrap().adapter, "unplugged");
    graphics::save(&state, "graphics_adapter", "").unwrap();
    assert_eq!(state.borrow().store.graphics_preferences().unwrap(), luciddesk_core::GraphicsPreferences::default());
}

#[test]
fn general_language_dropdown_preserves_selected_preference_and_native_names() {
    for &(selected, _) in crate::i18n::LANGUAGES.iter() {
        let mut body = scene(800.0, 560.0, 13, false,
            (PanelTheme::System, Backdrop::Mica), Default::default());
        layout::general(
            &mut body,
            800.0,
            layout::GeneralSettings {
                graphics: graphics::View::default(),
                startup: crate::startup::Status::Off.into(),
                startup_busy: false,
                desktop_double_click: false,
                show_panels_enabled: false,
                show_panels_shortcut: show_hotkey::default_shortcut(),
                cli_enabled: false,
                skill_prompt_copied: false,
                language: selected,
            },
        );
        let control = body.controls.iter().find(|c| matches!(&c.action,
            Action::Dropdown(options) if options.iter().any(|(_, a, _)| matches!(a, Action::Language(_))))).unwrap();
        let Action::Dropdown(options) = &control.action else { unreachable!() };
        assert_eq!(options.len(), crate::i18n::LANGUAGES.len());
        assert_eq!(options.iter().filter(|(_, _, checked)| *checked).count(), 1);
        for ((label, action, checked), &(code, name)) in options.iter().zip(crate::i18n::LANGUAGES.iter()) {
            assert!(matches!(action, Action::Language(value) if *value == code));
            assert_eq!(*checked, code == selected);
            assert_eq!(label, if code == "system" { crate::i18n::text("language-system") } else { name });
        }
        assert!(!body.controls.iter().any(|c| matches!(c.action, Action::Page(12))));
    }
}

#[test]
fn file_preview_page_collapses_shortcut_section_when_disabled() {
    for enabled in [false, true] {
        let mut page = Scene::empty(Backdrop::Mica, Tokens::content_x(), TITLE_HEIGHT);
        layout::file_preview(
            &mut page,
            800.0,
            peek::Settings {
                enabled,
                ..peek::Settings::default()
            },
            Some(peek::Availability::Ready),
        );
        assert_eq!(
            page.controls.iter().any(|c| matches!(c.action, Action::PeekShortcut)),
            enabled
        );
        assert_eq!(
            page.controls.iter().any(|c| matches!(c.action, Action::PeekReset)),
            enabled
        );
    }
}

#[test]
fn classification_settings_page_displays_rule_summary_and_toggles_auto_organize() {
    let directory = tempfile::tempdir().unwrap();
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    state.borrow_mut().store =
        WorkspaceStore::open(&directory.path().join("workspace.db")).unwrap();
    let empty_config = state.borrow().store.classification_rules().unwrap();
    assert!(!empty_config.enabled && empty_config.rules.is_empty());
    let mut empty_body = scene(
        800.0,
        600.0,
        16,
        false,
        (PanelTheme::Dark, Backdrop::Mica),
        Default::default(),
    );
    classification::settings_entry(&mut empty_body, 800.0, &[], None, Ok(&empty_config), &Default::default());
    assert!(
        empty_body
            .text
            .iter()
            .any(|(_, text, _)| text == crate::i18n::text("classification-empty"))
    );

    classification::set_auto_organize(&state, true).unwrap();
    let enabled_config = state.borrow().store.classification_rules().unwrap();
    assert!(enabled_config.enabled && enabled_config.rules.is_empty());

    classification::set_auto_organize(&state, false).unwrap();
    assert!(!state.borrow().store.classification_rules().unwrap().enabled);

    let mut populated = scene(
        800.0,
        600.0,
        16,
        false,
        (PanelTheme::Dark, Backdrop::Mica),
        Default::default(),
    );
    let panels = [Panel::new(PanelId::new(1), "Work", luciddesk_core::RectDip::default())];
    let populated_config = luciddesk_core::Classification {
        enabled: true,
        rules: vec![
            luciddesk_core::ClassificationRule {
                target_panel: 1,
                enabled: true,
                item_type: Some(luciddesk_core::ClassificationItemType::File),
                extensions: vec!["pdf".into()],
                name_contains: None,
                name_regex: None,
            },
            luciddesk_core::ClassificationRule {
                target_panel: 1,
                enabled: true,
                item_type: None,
                extensions: vec!["png".into()],
                name_contains: None,
                name_regex: None,
            },
            luciddesk_core::ClassificationRule {
                target_panel: 99,
                enabled: false,
                item_type: None,
                extensions: vec!["zip".into()],
                name_contains: None,
                name_regex: None,
            },
        ],
    };
    classification::settings_entry(&mut populated, 800.0, &panels, None, Ok(&populated_config), &Default::default());
    let expected = crate::i18n::format(
        "classification-overview-summary",
        &[("enabled", "2".into()), ("total", "3".into())],
    );
    assert!(populated.text.iter().any(|(_, text, _)| text == &expected));
    assert!(populated.text.iter().any(|(_, text, _)| text == crate::i18n::text("classification-missing")));
    assert_eq!(populated.rule_rows.len(), 3);
    assert!(
        populated
            .controls
            .iter()
            .any(|c| matches!(c.action, Action::ClassificationAuto(false)) && c.selected)
    );
    assert!(
        populated
            .controls
            .iter()
            .any(|c| matches!(c.action, Action::OpenOrganizer))
    );
}

#[test]
fn tab_style_segments_expose_tab_and_button() {
    let body = scene(800.0, 600.0, PANEL_LAYOUT_PAGE, false, (PanelTheme::Light, Backdrop::Mica), luciddesk_core::PaneOptions::default());
    let underline = body.controls.iter().find(|control| {
        matches!(control.action, Action::Change(Event::ToggleTabUnderlineAccent))
    }).expect("tab underline accent switch");
    assert_eq!(underline.selected, interface_flags::TAB_UNDERLINE_ACCENT.get());
    let options: Vec<_> = body.controls.iter().filter_map(|c| match c.action {
        Action::Change(Event::SetTabStyle(style)) => {
            assert!(matches!(c.kind, ControlKind::Segment) && c.enabled);
            Some((style, c.selected))
        }
        _ => None,
    }).collect();
    assert_eq!(options, [PanelTabStyle::Tab, PanelTabStyle::Button]
        .map(|style| (style, style == interface_flags::tab_style())));
}

#[test]
fn tab_alignment_segments_expose_both_modes_and_current_selection() {
    let body = scene(800.0, 600.0, PANEL_LAYOUT_PAGE, false, (PanelTheme::Light, Backdrop::Mica), luciddesk_core::PaneOptions::default());
    let options: Vec<_> = body.controls.iter().filter_map(|c| match c.action {
        Action::Change(Event::SetTabLeftAligned(left)) => {
            assert!(matches!(c.kind, ControlKind::Segment) && c.enabled);
            Some((left, c.selected))
        }
        _ => None,
    }).collect();
    assert_eq!(options, [false, true].map(|left| (left, left == interface_flags::TAB_LEFT_ALIGNED.get())));
}

fn preserve_accent_color() -> impl Drop {
    use luciddesk_core::AccentColor;

    struct RestoreAccent {
        accent: AccentColor,
        last_custom: u32,
    }
    impl Drop for RestoreAccent {
        fn drop(&mut self) {
            interface_flags::preview_accent_color(AccentColor::Custom(self.last_custom));
            interface_flags::preview_accent_color(self.accent);
        }
    }
    RestoreAccent {
        accent: accent_color(),
        last_custom: interface_flags::last_custom_accent(),
    }
}

#[test]
fn accent_color_settings_follow_system_or_custom_and_persist() {
    use luciddesk_core::AccentColor;
    let _restore = preserve_accent_color();
    let state = Rc::new(RefCell::new(super::super::tests::test_state()));
    let panel_id = PanelId::new(1);

    events::handle(&state, panel_id, Event::SetAccentColor(AccentColor::System)).unwrap();
    assert_eq!(accent_color(), AccentColor::System);
    let system_page = scene(
        800.0,
        700.0,
        0,
        false,
        (PanelTheme::Dark, Backdrop::Mica),
        Default::default(),
    );
    let accent_choices: Vec<_> = system_page
        .controls
        .iter()
        .filter_map(|control| match control.action {
            Action::Change(Event::SetAccentColor(color)) => Some((color, control.selected)),
            _ => None,
        })
        .collect();
    assert_eq!(accent_choices.len(), 2);
    assert_eq!(accent_choices[0], (AccentColor::System, true));
    assert!(matches!(accent_choices[1], (AccentColor::Custom(_), false)));
    assert!(!system_page
        .controls
        .iter()
        .any(|c| matches!(c.action, Action::AccentPreset(_) | Action::AccentColorEdit)));

    events::handle(
        &state,
        panel_id,
        Event::SetAccentColor(AccentColor::Custom(0xC239B3)),
    )
    .unwrap();
    assert_eq!(accent_color(), AccentColor::Custom(0xC239B3));
    assert_eq!(interface_flags::last_custom_accent(), 0xC239B3);
    interface_flags::preview_accent_color(AccentColor::System);
    interface_flags::load_accent_color(&state.borrow().store).unwrap();
    assert_eq!(accent_color(), AccentColor::Custom(0xC239B3));

    let custom_page = scene(
        800.0,
        700.0,
        0,
        false,
        (PanelTheme::Dark, Backdrop::Mica),
        Default::default(),
    );
    let presets: Vec<_> = custom_page
        .controls
        .iter()
        .filter(|c| matches!(c.action, Action::AccentPreset(_)))
        .collect();
    assert_eq!(presets.len(), 8);
    assert!(presets
        .iter()
        .any(|c| matches!(c.action, Action::AccentPreset(0xC239B3)) && c.selected));
    assert!(custom_page
        .controls
        .iter()
        .any(|c| matches!(c.action, Action::AccentColorEdit)));

    let editor_page = scene(
        800.0,
        700.0,
        ACCENT_COLOR_PAGE,
        false,
        (PanelTheme::Dark, Backdrop::Mica),
        Default::default(),
    );
    assert_eq!(
        editor_page
            .controls
            .iter()
            .filter(|c| matches!(c.action, Action::AccentPreset(_)))
            .count(),
        8
    );
    let channels: Vec<_> = editor_page
        .controls
        .iter()
        .filter_map(|c| match c.action {
            Action::AccentChannel(channel, value) => Some((channel, value)),
            _ => None,
        })
        .collect();
    assert_eq!(channels, vec![(0, 0xC2), (1, 0x39), (2, 0xB3)]);
    assert!(editor_page
        .controls
        .iter()
        .any(|c| matches!(c.action, Action::StyleInput(false)) && c.label == "#C239B3"));
    assert!(editor_page
        .controls
        .iter()
        .any(|c| matches!(c.action, Action::AccentReset)));
}

#[test]
fn reveal_motions_animate_conditional_rows_with_clip_opacity_and_hit_blocking() {
    use luciddesk_core::{PaneOptions, TextShadow};
    use std::time::{Duration, Instant};

    let mut reveals = motions::RevealMotions::default();
    let t0 = Instant::now();
    let build = |reveals: &mut motions::RevealMotions, shadow: TextShadow, now: Instant| {
        reveals.scope(0, now, true, || {
            scene(
                800.0,
                700.0,
                0,
                false,
                (PanelTheme::Dark, Backdrop::Mica),
                PaneOptions {
                    text_shadow: shadow,
                    ..Default::default()
                },
            )
        })
    };

    // Initial paint on a page must settle immediately without playing an entrance.
    let initial = build(&mut reveals, TextShadow::Auto, t0);
    assert!(!reveals.is_playing());
    assert!(initial.reveal_regions.is_empty());
    let initial_bottom = initial.content_bottom();

    // Turning text shadow off starts a collapse reveal for "text-shadow-style".
    let collapse_start = build(&mut reveals, TextShadow::Off, t0);
    assert!(reveals.is_playing());
    assert!(collapse_start.reveal_regions[0].leaving);
    let collapse_mid = build(&mut reveals, TextShadow::Off, t0 + Duration::from_millis(80));
    assert!(reveals.is_playing());
    assert_eq!(collapse_mid.reveal_regions.len(), 1);
    let region = &collapse_mid.reveal_regions[0];
    assert!(region.leaving);
    assert!(region.opacity > 0.0 && region.opacity < 1.0);
    assert!(collapse_mid.content_bottom() < initial_bottom);
    // Collapsing controls must reject pointer hit-testing.
    let style_ctrl = &collapse_mid.controls[region.controls.start];
    let cx = (style_ctrl.bounds.left + style_ctrl.bounds.right) * 0.5;
    let cy = (style_ctrl.bounds.top + style_ctrl.bounds.bottom) * 0.5;
    assert_eq!(collapse_mid.hit_test(cx, cy, |_| true), None);

    // After duration completes, the block disappears cleanly and timer can stop.
    let collapsed = build(&mut reveals, TextShadow::Off, t0 + Duration::from_millis(300));
    assert!(!reveals.is_playing());
    assert!(collapsed.reveal_regions.is_empty());
    assert!(collapsed.content_bottom() < collapse_mid.content_bottom());
    assert!(collapse_start.content_bottom() >= collapse_mid.content_bottom());

    // Turning text shadow back on animates expansion smoothly back to initial_bottom.
    let _expand_start = build(&mut reveals, TextShadow::Auto, t0 + Duration::from_millis(300));
    let expand_mid = build(&mut reveals, TextShadow::Auto, t0 + Duration::from_millis(380));
    assert!(reveals.is_playing());
    assert_eq!(expand_mid.reveal_regions.len(), 1);
    assert!(!expand_mid.reveal_regions[0].leaving);
    assert!(expand_mid.content_bottom() > collapsed.content_bottom());
    assert!(expand_mid.content_bottom() < initial_bottom);
    let expanded = build(&mut reveals, TextShadow::Auto, t0 + Duration::from_millis(600));
    assert!(!reveals.is_playing());
    assert!(expanded.reveal_regions.is_empty());
    assert!((expanded.content_bottom() - initial_bottom).abs() < 0.01);
}
