use super::*;
use windows_sys::Win32::{
    Graphics::Gdi::ClientToScreen,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

fn rows(count: usize) -> Vec<Entry> {
    (0..count)
        .map(|i| super::super::menu::entry(i as i32 + 1, format!("Device {i:03}"), "", ""))
        .collect()
}

#[test]
fn popup_scrolls_to_align_the_selection_inside_negative_monitor_bounds() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let work = RECT {
            left: -1920,
            top: -900,
            right: 0,
            bottom: 180,
        };
        let anchor = RECT {
            left: -300,
            top: 120,
            right: -20,
            bottom: 160,
        };
        let (r, visible, first) = placement(anchor, work, scale, 232.0, 40, 20);
        let selected = Popup::row_band(20 - first, scale);
        assert!((r.top + (selected.start + selected.end) / 2 - 140).abs() <= 1);
        assert!(r.top < anchor.top && r.bottom >= anchor.bottom);
        assert!(
            r.left >= work.left
                && r.right <= work.right
                && r.top >= work.top
                && r.bottom <= work.bottom
        );
        assert!(r.right - r.left >= anchor.right - anchor.left);
        assert_eq!(visible, 15);
    }
    let (r, visible, first) = placement(
        RECT {
            left: 0,
            top: 40,
            right: 232,
            bottom: 72,
        },
        RECT {
            left: 0,
            top: 0,
            right: 180,
            bottom: 120,
        },
        1.0,
        480.0,
        100,
        40,
    );
    assert!(r.left >= 0 && r.right <= 180 && r.top >= 0 && r.bottom <= 120);
    assert_eq!((visible, first), (3, 39));
}

#[test]
fn short_lists_cover_the_field_and_center_each_selected_row() {
    let work = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let half = (16.0 * scale) as i32;
        let anchor = RECT { left: 400, top: 540 - half, right: 700, bottom: 540 + half };
        for count in [1, 2, 4, 8] {
            for current in 0..count {
                let (r, visible, first) = placement(anchor, work, scale, 232.0, count, current);
                assert_eq!((visible, first), (count, 0));
                assert!(r.left <= anchor.left && r.right >= anchor.right);
                assert!(r.top <= anchor.top && r.bottom >= anchor.bottom);
                let slot = Popup::row_band(current, scale);
                assert_eq!(r.top + slot.start, anchor.top);
                assert_eq!(r.top + slot.end, anchor.bottom);
            }
        }
    }
}

#[test]
fn long_lists_shorten_at_the_first_and_last_item_to_stay_aligned() {
    let work = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
    let anchor = RECT { left: 200, top: 508, right: 664, bottom: 572 };
    for current in [0, 1, 98, 99] {
        let (r, visible, first) = placement(anchor, work, 2.0, 232.0, 100, current);
        let slot = Popup::row_band(current - first, 2.0);
        assert!((2..15).contains(&visible));
        assert!(r.top >= work.top && r.bottom <= work.bottom);
        assert_eq!((r.top + slot.start, r.top + slot.end), (anchor.top, anchor.bottom));
    }
}

#[test]
fn full_short_list_shifts_only_as_far_as_the_screen_edge_requires() {
    let work = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
    let anchor = RECT { left: 1456, top: 508, right: 1920, bottom: 572 };
    for current in [0, 9] {
        let (r, visible, first) = placement(anchor, work, 2.0, 232.0, 10, current);
        assert_eq!((visible, first), (10, 0));
        assert_eq!(r.right, work.right);
        assert!(r.top <= anchor.top && r.bottom >= anchor.bottom);
        assert_eq!(if current == 0 { r.bottom } else { r.top }, if current == 0 { 1080 } else { 0 });
    }
}

#[test]
fn current_selection_is_visible_keyboard_skips_disabled_and_wheel_never_commits() {
    let mut rows = rows(100);
    rows[98].enabled = false;
    let mut model = Model::new(&rows, Some(95), 8);
    assert_eq!(model.focus, Some(95));
    assert!(model.range().contains(&95));
    model.step(1);
    assert_eq!(model.focus, Some(96));
    model.edge(true);
    assert_eq!(model.focus, Some(99));
    model.step(-1);
    assert_eq!(model.focus, Some(97));
    model.step(-7);
    assert!(model.range().contains(&model.focus.unwrap()));
    model.wheel(120 * 100);
    assert_eq!(model.first, 0);
    model.wheel(-120 * 100);
    assert_eq!(model.first, 92);
    assert_eq!(model.current, Some(95));
    assert!(model.hit(20.0, 3.0, 232.0).is_none());
    assert!(model.hit(230.0, 20.0, 232.0).is_none());
    assert_eq!(model.hit(20.0, 5.0, 232.0), Some(92));
    let (top, _) = model.scrollbar(264.0).unwrap();
    model.drag_scrollbar(top + 4.0, 4.0, 264.0);
    assert_eq!(model.first, 92, "grabbing the thumb must not jump");
    model.drag_scrollbar(-100.0, 4.0, 264.0);
    assert_eq!(model.first, 0);
    model.drag_scrollbar(1000.0, 4.0, 264.0);
    assert_eq!(model.first, 92);
    assert_eq!(model.current, Some(95));
}

#[test]
fn type_ahead_matches_prefix_cycles_and_expires_without_changing_value() {
    let rows = ["AMD", "NVIDIA", "Network", "Intel", "日本語"]
        .into_iter()
        .enumerate()
        .map(|(i, label)| super::super::menu::entry(i as i32 + 1, label, "", ""))
        .collect::<Vec<_>>();
    let mut model = Model::new(&rows, Some(0), 2);
    let now = Instant::now();
    model.type_char('n', now);
    assert_eq!(model.focus, Some(1));
    model.type_char('n', now);
    assert_eq!(model.focus, Some(2));
    model.type_char('e', now);
    assert_eq!(model.focus, Some(2));
    model.type_char('i', now + Duration::from_secs(2));
    assert_eq!(model.focus, Some(3));
    model.type_char('日', now + Duration::from_secs(4));
    assert_eq!(model.focus, Some(4));
    assert!(model.range().contains(&4));
    assert_eq!(model.current, Some(0));
    let mut empty = Model::new(&[], None, 8);
    empty.type_char('n', now);
    empty.step(1);
    empty.edge(true);
    assert!(empty.focus.is_none());
}

#[test]
fn cached_layouts_render_visible_rows_and_selection_at_multiple_scales() {
    let _sta = crate::pane::test_support::apartment();
    let device = windows_canvas::GpuDevice::new_warp().unwrap();
    let mut entries = rows(80);
    entries[40].label =
        "NVIDIA GeForce RTX 4080 SUPER — very long device description for overflow validation"
            .into();
    for dark in [false, true] {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let mut popup = Popup::new(
                &entries,
                Options {
                    anchor: RECT {
                        left: 50,
                        top: 50,
                        right: 282,
                        bottom: 82,
                    },
                    current: Some(40),
                },
                RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                },
                scale,
            )
            .unwrap();
            assert!(popup.model.range().contains(&40));
            assert!(popup.painter.truncated(40));
            let r = popup.bounds;
            let bitmap = crate::pane::canvas::Offscreen::new(
                &device,
                (r.right - r.left) as u32,
                (r.bottom - r.top) as u32,
            )
            .unwrap();
            let mut highlights = vec![0.0; entries.len()];
            highlights[41] = 1.0;
            popup
                .paint(&bitmap.target, scale, &highlights, false, dark, false, 1.0)
                .unwrap();
            let first = bitmap.pixels().unwrap();
            // Idle redraws reuse the exact text layouts and palette.
            popup
                .paint(&bitmap.target, scale, &highlights, false, dark, false, 1.0)
                .unwrap();
            assert_eq!(first, bitmap.pixels().unwrap());
            if std::env::var_os("LUCIDDESK_TEST_EXPORT_SNAPSHOTS").is_some() && scale == 1.0 {
                let width = (r.right - r.left) as u32;
                let height = (r.bottom - r.top) as u32;
                let mut bmp = vec![0_u8; 54];
                bmp[..2].copy_from_slice(b"BM");
                bmp[2..6].copy_from_slice(&(54 + first.len() as u32).to_le_bytes());
                bmp[10..14].copy_from_slice(&54_u32.to_le_bytes());
                bmp[14..18].copy_from_slice(&40_u32.to_le_bytes());
                bmp[18..22].copy_from_slice(&width.to_le_bytes());
                bmp[22..26].copy_from_slice(&(-(height as i32)).to_le_bytes());
                bmp[26..28].copy_from_slice(&1_u16.to_le_bytes());
                bmp[28..30].copy_from_slice(&32_u16.to_le_bytes());
                bmp.extend_from_slice(&first);
                std::fs::write(
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../target")
                        .join(if dark {
                            "dropdown-dark.bmp"
                        } else {
                            "dropdown-light.bmp"
                        }),
                    bmp,
                )
                .unwrap();
            }
        }
    }
}

#[test]
fn scrollbar_expands_smoothly_and_stays_open_during_capture() {
    let mut scroll = Scrollbar::default();
    let now = Instant::now();
    assert_eq!(scroll.width(), 3.0);
    scroll.hovered = true;
    assert!(scroll.frame(now, true));
    assert!(scroll.frame(now + Duration::from_millis(15), true));
    assert!(scroll.width() > 3.0 && scroll.width() < 6.0);
    scroll.hovered = false;
    scroll.grab = Some(4.0);
    assert!(!scroll.frame(now + Duration::from_secs(1), true));
    assert_eq!(scroll.width(), 6.0);
    scroll.grab = None;
    assert!(!scroll.frame(now + Duration::from_secs(1), false));
    assert_eq!(scroll.width(), 3.0);
}

#[test]
fn selection_hover_and_scrollbar_drag_have_distinct_contrast() {
    let _sta = crate::pane::test_support::apartment();
    let device = windows_canvas::GpuDevice::new_warp().unwrap();
    let entries = rows(40);
    let anchor = RECT { left: 20, top: 384, right: 252, bottom: 416 };
    let work = RECT { left: 0, top: 0, right: 800, bottom: 800 };
    let mut popup = Popup::new(&entries, Options { anchor, current: Some(18) }, work, 1.0).unwrap();
    let width = (popup.bounds.right - popup.bounds.left) as usize;
    let height = (popup.bounds.bottom - popup.bounds.top) as usize;
    let bitmap = crate::pane::canvas::Offscreen::new(&device, width as u32, height as u32).unwrap();
    let (top, thumb) = popup.model.scrollbar(height as f32).unwrap();
    let bar_y = (top + thumb * 0.5) as usize;
    let selected_y = (PADDING + (18 - popup.model.first) as f32 * ROW_HEIGHT + ROW_HEIGHT * 0.5) as usize;
    for dark in [false, true] {
        let mut render = |hovered: bool, grab: Option<f32>, focus: usize| {
            popup.model.scroll.hovered = hovered;
            popup.model.scroll.grab = grab;
            popup.model.scroll.frame(Instant::now(), false);
            let mut highlights = vec![0.0; entries.len()];
            highlights[focus] = 1.0;
            popup.paint(&bitmap.target, 1.0, &highlights, false, dark, false, 1.0).unwrap();
            let pixels = bitmap.pixels().unwrap();
            let contrast = |x: usize, y: usize| {
                pixels[4 * (y * width + x)].abs_diff(pixels[4 * (20 * width + 150)])
            };
            (
                contrast(150, selected_y), contrast(150, selected_y + ROW_HEIGHT as usize),
                contrast(width - 5, bar_y), contrast(width - 8, bar_y),
            )
        };
        let (selected, hover, thin, gutter) = render(false, None, 19);
        let (both, _, _, expanded) = render(true, None, 18);
        let (_, _, dragged, _) = render(false, Some(2.0), 18);
        assert!(both > selected && selected > hover && hover > 0);
        assert!(thin > 0 && gutter == 0 && expanded == thin && dragged > expanded);
    }
}

#[test]
fn split_open_band_excludes_hidden_pixels_in_both_directions() {
    use super::super::animation::split_open_band;
    for height in [136, 487, 488, 610, 732] {
        for origin in [4..36, height / 2 - 16..height / 2 + 16, height - 36..height - 4] {
            let initial = split_open_band(&origin, &(0..height), 0.0);
            let partial = split_open_band(&origin, &(0..height), 0.5);
            assert_eq!(initial, origin);
            assert!(partial.start < initial.start && partial.end > initial.end);
            assert!(!partial.contains(&0) && !partial.contains(&(height - 1)));
            assert_eq!(split_open_band(&origin, &(0..height), 1.0), 0..height);
        }
    }
    assert_eq!(split_open_band(&(150..182), &(70..160), 0.0), 150..160);
}

#[test]
fn split_open_reveals_from_the_current_row_and_closes_on_the_chosen_row() {
    assert_eq!(split_open(0.0), 0.0);
    assert_eq!(split_open(1.0), 1.0);
    assert!(split_open(0.5) > 0.8);
    let _sta = crate::pane::test_support::apartment();
    let device = windows_canvas::GpuDevice::new_warp().unwrap();
    let entries = rows(4);
    let work = RECT { left: 0, top: 0, right: 400, bottom: 400 };
    let highlights = vec![0.0; entries.len()];
    let anchor = RECT { left: 40, top: 140, right: 240, bottom: 172 };
    let mut popup = Popup::new(&entries, Options { anchor, current: Some(1) }, work, 1.0).unwrap();
    let render = |popup: &mut Popup, reveal: f32| {
        let r = popup.bounds;
        let (w, h) = ((r.right - r.left) as u32, (r.bottom - r.top) as u32);
        let bitmap = crate::pane::canvas::Offscreen::new(&device, w, h).unwrap();
        popup.paint(&bitmap.target, 1.0, &highlights, false, true, false, reveal).unwrap();
        let pixels = bitmap.pixels().unwrap();
        let alpha = move |y: u32| pixels[((y * w + w / 2) * 4 + 3) as usize];
        [20, 52, 84, 116].map(|y| alpha(y) > 0)
    };
    assert_eq!(render(&mut popup, 0.0), [false, true, false, false]);
    assert_eq!(render(&mut popup, 1.0), [true; 4]);
    popup.model.current = Some(2);
    popup.begin_close(popup.band(1.0), 1.0);
    assert_eq!(render(&mut popup, 0.0), [false, false, true, false]);
    let partial = popup.band(0.4);
    popup.begin_close(partial.clone(), 1.0);
    assert_eq!(popup.band(1.0), partial);
}

#[test]
#[ignore = "Opens real dropdowns and drives native keyboard/mouse input; run on the interactive desktop"]
fn native_popup_selects_current_navigates_scrolls_searches_and_cancels() {
    use std::{cell::Cell, rc::Rc};
    use super::super::window::common;
    #[derive(Clone, Copy, Debug)]
    enum Expected {
        Fixed(Option<usize>),
        PageDown,
        Wheel,
        DragToEnd,
        CaptionPress,
        BeginMove,
        MoveOwner,
        ResizeOwner,
        HideOwner,
        CancelOwner,
        CancelPopup,
    }
    let _sta = crate::pane::test_support::apartment();
    let cases = vec![
        (vec![], Expected::CaptionPress),
        (vec![], Expected::BeginMove),
        (vec![], Expected::MoveOwner),
        (vec![], Expected::ResizeOwner),
        (vec![], Expected::CancelOwner),
        (vec![], Expected::CancelPopup),
        (
            vec![
                (WM_MOUSEMOVE, 0, 32 | (20 << 16)),
                (WM_KEYDOWN, VK_HOME as usize, 0),
                (windows_sys::Win32::UI::Controls::WM_MOUSELEAVE, 0, 0),
                (WM_KEYDOWN, VK_RETURN as usize, 0),
                (WM_CLOSE, 0, 0),
            ],
            Expected::Fixed(Some(0)),
        ),
        (
            vec![
                (WM_KEYDOWN, VK_HOME as usize, 0),
                (WM_MOUSEMOVE, 0, 32 | (64 << 16)),
                (windows_sys::Win32::UI::Controls::WM_MOUSELEAVE, 0, 0),
                (WM_KEYDOWN, VK_RETURN as usize, 0),
                (WM_CLOSE, 0, 0),
            ],
            Expected::Fixed(Some(0)),
        ),
        (
            vec![
                (WM_KEYDOWN, VK_DOWN as usize, 0),
                (WM_KEYDOWN, VK_RETURN as usize, 0),
            ],
            Expected::Fixed(Some(42)),
        ),
        (
            vec![
                (WM_KEYDOWN, VK_END as usize, 0),
                (WM_KEYDOWN, VK_RETURN as usize, 0),
            ],
            Expected::Fixed(Some(99)),
        ),
        (
            vec![
                (WM_KEYDOWN, VK_HOME as usize, 0),
                (WM_KEYDOWN, VK_NEXT as usize, 0),
                (WM_KEYDOWN, VK_RETURN as usize, 0),
            ],
            Expected::PageDown,
        ),
        (
            "device 090"
                .chars()
                .map(|ch| (WM_CHAR, ch as usize, 0))
                .chain([(WM_KEYDOWN, VK_RETURN as usize, 0)])
                .collect(),
            Expected::Fixed(Some(90)),
        ),
        (
            vec![
                (WM_MOUSEWHEEL, ((-120i16 as u16) as usize) << 16, 0),
                (WM_KEYDOWN, VK_DOWN as usize, 0),
                (WM_KEYDOWN, VK_RETURN as usize, 0),
            ],
            Expected::Wheel,
        ),
        (vec![(WM_KEYDOWN, VK_ESCAPE as usize, 0)], Expected::Fixed(None)),
        (vec![(WM_KEYDOWN, VK_RETURN as usize, 0)], Expected::Fixed(Some(40))),
        (vec![(WM_LBUTTONDOWN, usize::MAX, 16 | (16 << 16))], Expected::Fixed(None)),
        (
            vec![
                (WM_LBUTTONDOWN, 0, 0),
                (WM_MOUSEMOVE, 0, 0),
                (WM_LBUTTONUP, 0, 0),
                (WM_KEYDOWN, VK_DOWN as usize, 0),
                (WM_KEYDOWN, VK_RETURN as usize, 0),
            ],
            Expected::DragToEnd,
        ),
    ];
    for round in 0..3 {
        // Hiding or destroying the owner can asynchronously transfer foreground
        // activation to another process. Exercise teardown after all input cases.
        let teardown = (round == 2).then(|| [
            (vec![(WM_CLOSE, usize::MAX, 0)], Expected::Fixed(None)),
            (vec![], Expected::HideOwner),
        ]);
        for (commands, expected) in cases.iter().cloned().chain(teardown.into_iter().flatten()) {
            let measured_rows = Rc::new(Cell::new(None));
            let sent = measured_rows.clone();
            let visible_after_move = Rc::new(Cell::new(None));
            let visibility = visible_after_move.clone();
            let started = Instant::now();
            let owner = windows_window::Window::new("Dropdown input fixture")
                .style(WS_POPUP)
                .ex_style(WS_EX_TOOLWINDOW)
                .size(400, 200)
                .on_message(move |raw, message, _, _| {
                    // Keep the synthetic caption press out of the blocking system drag loop.
                    if matches!(message, WM_DESTROY | WM_NCLBUTTONDOWN) {
                        return Some(0);
                    }
                    if message == WM_TIMER {
                        let hwnd: HWND = raw.cast();
                        unsafe extern "system" fn find_popup(window: HWND, data: isize) -> i32 {
                            unsafe {
                                let pair = &mut *(data as *mut (HWND, HWND));
                                if GetWindow(window, GW_OWNER) == pair.0
                                    && IsWindowVisible(window) != 0
                                {
                                    pair.1 = window;
                                }
                            }
                            1
                        }
                        let mut pair = (hwnd, std::ptr::null_mut::<std::ffi::c_void>());
                        unsafe {
                            EnumThreadWindows(
                                windows_sys::Win32::System::Threading::GetCurrentThreadId(),
                                Some(find_popup),
                                (&raw mut pair) as isize,
                            );
                        }
                        let popup = pair.1;
                        if !popup.is_null() {
                            if sent.get().is_none() {
                                let client = common::client(popup);
                                let scale = common::scale(hwnd);
                                let height = client.bottom as f32 / scale;
                                let visible = ((height - 2.0 * PADDING) / ROW_HEIGHT).round() as usize;
                                let mut center = windows_sys::Win32::Foundation::POINT { x: 132, y: 32 };
                                unsafe {
                                    ClientToScreen(hwnd, &raw mut center);
                                    windows_sys::Win32::Graphics::Gdi::ScreenToClient(popup, &raw mut center);
                                }
                                let slot = ((center.y as f32 / scale - PADDING) / ROW_HEIGHT) as usize;
                                let first = 40usize.saturating_sub(slot);
                                sent.set(Some((visible, first, center.x, client.right)));
                                if commands.is_empty() {
                                    unsafe {
                                        let flags = SWP_NOACTIVATE | SWP_NOZORDER;
                                        match expected {
                                            Expected::HideOwner => {
                                                ShowWindow(hwnd, SW_HIDE);
                                            }
                                            Expected::CancelOwner => {
                                                SendMessageW(hwnd, WM_CANCELMODE, 0, 0);
                                            }
                                            Expected::CancelPopup => {
                                                SendMessageW(popup, WM_CANCELMODE, 0, 0);
                                            }
                                            Expected::CaptionPress => {
                                                SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                                            }
                                            Expected::BeginMove => {
                                                SendMessageW(hwnd, WM_ENTERSIZEMOVE, 0, 0);
                                            }
                                            Expected::MoveOwner => {
                                                SetWindowPos(hwnd, std::ptr::null_mut(), 72, 72, 0, 0, flags | SWP_NOSIZE);
                                            }
                                            _ => {
                                                SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 456, 276, flags | SWP_NOMOVE);
                                            }
                                        }
                                        // Still inside the owner's callback, before the popup loop resumes.
                                        visibility.set(Some(IsWindowVisible(popup) != 0));
                                        if IsWindowVisible(popup) != 0 {
                                            PostMessageW(popup, WM_CLOSE, 0, 0);
                                        }
                                    }
                                    return Some(0);
                                }
                                let mut drag_start = 0;
                                if matches!(expected, Expected::DragToEnd) {
                                    // Exercise the timer-failure fallback and paint the full track
                                    // synchronously before dragging, independent of animation speed.
                                    unsafe {
                                        SendMessageW(popup, super::super::menu::POPUP_FINISH_REVEAL, 0, 0);
                                        windows_sys::Win32::Graphics::Gdi::UpdateWindow(popup);
                                    }
                                    let mut model = Model::new(&rows(100), Some(40), visible);
                                    model.first = first;
                                    let (top, thumb) = model.scrollbar(height).unwrap();
                                    drag_start = ((top + thumb / 2.0) * scale).round() as i32;
                                }
                                for &(message, wp, lp) in &commands {
                                    unsafe {
                                        let lp = if matches!(expected, Expected::DragToEnd)
                                            && matches!(
                                                message,
                                                WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP
                                            ) {
                                            let x = client.right - (4.0 * scale).round() as i32;
                                            let y = if message == WM_LBUTTONDOWN {
                                                drag_start
                                            } else {
                                                client.bottom - 1
                                            };
                                            ((y as isize) << 16) | x as isize
                                        } else {
                                            lp
                                        };
                                        PostMessageW(
                                            if wp == usize::MAX { hwnd } else { popup },
                                            message,
                                            if wp == usize::MAX { 0 } else { wp },
                                            lp,
                                        );
                                    }
                                }
                            } else if started.elapsed() > Duration::from_secs(5) {
                                unsafe {
                                    PostMessageW(popup, WM_CLOSE, 0, 0);
                                }
                            }
                        }
                        return Some(0);
                    }
                    None
                })
                .create()
                .unwrap();
            let hwnd = owner.hwnd().cast();
            if matches!(expected, Expected::HideOwner) {
                unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE); }
            }
            let mut point = windows_sys::Win32::Foundation::POINT { x: 16, y: 16 };
            unsafe {
                ClientToScreen(hwnd, &raw mut point);
                SetTimer(hwnd, 99, 25, None);
            }
            let mut entries = rows(100);
            entries[41].enabled = false;
            entries[40].id = 700;
            entries[42].id = 900;
            let result = show(
                hwnd,
                RECT {
                    left: point.x,
                    top: point.y,
                    right: point.x + 232,
                    bottom: point.y + 32,
                },
                (
                    luciddesk_core::PanelTheme::Dark,
                    luciddesk_core::Backdrop::Mica,
                ),
                entries,
                Some(40),
            );
            unsafe {
                KillTimer(hwnd, 99);
            }
            let (visible, initial_first, center_x, width) = measured_rows.get().unwrap_or_else(|| {
                panic!("popup closed before input: {expected:?}, round {round}, elapsed {:?}", started.elapsed())
            });
            assert!((0..width).contains(&center_x) && (initial_first..initial_first + visible).contains(&40));
            let index = match expected {
                Expected::Fixed(index) => index,
                Expected::PageDown => Some(visible.saturating_sub(1).max(1)),
                Expected::Wheel => {
                    // One notch scrolls three rows. Down focuses the first enabled row.
                    let first = initial_first + 3;
                    Some(if first == 41 { 42 } else { first })
                }
                Expected::DragToEnd => Some(100 - visible),
                Expected::CaptionPress | Expected::BeginMove | Expected::MoveOwner | Expected::ResizeOwner
                | Expected::HideOwner | Expected::CancelOwner | Expected::CancelPopup => {
                    assert_eq!(visible_after_move.get(), Some(false), "case={expected:?}");
                    None
                }
            };
            assert_eq!(result, index, "case={expected:?}, visible={visible}");
        }
        let process = unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() };
        let mut handles = 0;
        unsafe {
            windows_sys::Win32::System::Threading::GetProcessHandleCount(process, &raw mut handles);
        }
        println!("round={round} handles={handles}");
    }
}
