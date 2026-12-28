use super::*;
use crate::pane::{test_support::apartment, tests::test_state};

fn grouped() -> Rc<RefCell<PaneApp>> {
    let mut app = test_state();
    let [a, b, c, d] = [1, 2, 3, 4].map(PanelId::new);
    for id in [c, d] {
        app.workspace.add_panel(Panel::new(id, "Extra", RectDip::default())).unwrap();
    }
    app.workspace.set_appearance(luciddesk_core::PanelTheme::Dark, luciddesk_core::Backdrop::Mica);
    app.workspace.set_tab_groups(vec![PaneTabs { active: a, members: vec![a, b, c] }]).unwrap();
    app.store.save_workspace(&app.workspace).unwrap();
    let state = Rc::new(RefCell::new(app));
    create_view(&state, a).unwrap();
    state
}

#[test]
fn gaps_follow_tab_midpoints_including_overflow_and_single_titles() {
    let _sta = apartment();
    let mut model = create_model(&test_state(), PanelId::new(1)).unwrap();
    assert_eq!(insertion(&model, 360.0, 5.0, None).0, 0);
    assert_eq!(insertion(&model, 360.0, 300.0, None).0, 1);
    model.tabs = (1..=9).map(|n| (PanelId::new(n), format!("Tab {n}"))).collect();
    model.active_tab = PanelId::new(7);
    for style in [PanelTabStyle::Tab, PanelTabStyle::Button] {
        model.tab_style = style;
        for left in [false, true] {
            model.tab_left_aligned = left;
            for width in [260.0, 800.0] {
                let tabs = strip(&model, width);
                for (id, r) in tabs {
                    let mid = r.x + r.width / 2.0;
                    let (before, x) = insertion(&model, width, mid - 1.0, None);
                    let (after, y) = insertion(&model, width, mid + 1.0, None);
                    assert_eq!(model.tabs[before].0, id);
                    assert_eq!(after, before + 1);
                    assert!(x <= r.x && y >= r.x + r.width);
                }
            }
        }
    }
}

#[test]
fn edge_crossing_reorders_before_the_pointer_reaches_the_next_title() {
    let _sta = apartment();
    let mut model = create_model(&test_state(), PanelId::new(1)).unwrap();
    model.tabs = ["A", "项目资料和文档", "Notes", "工作区"]
        .into_iter()
        .enumerate()
        .map(|(i, title)| (PanelId::new(i as u64 + 1), title.to_owned()))
        .collect();
    for left in [false, true] {
        model.tab_left_aligned = left;
        for style in [PanelTabStyle::Tab, PanelTabStyle::Button] {
            model.tab_style = style;
            let tabs = strip(&model, 640.);
            let (id, r) = tabs[1];
            let next = tabs[2].1;
            let prev = tabs[0].1;
            let right = next.x + next.width / 3.0 - (r.x + r.width);
            let left = prev.x + prev.width * 2.0 / 3.0 - r.x;
            for offset in [2., r.width * 0.5, r.width - 2.] {
                let grab = r.x + offset;
                let slot = |dx| insertion(&model, 640., grab + dx, Some((id, grab))).0;
                assert_eq!(slot(right - 1.), 2);
                assert_eq!(slot(right + 1.), 3);
                assert_eq!(slot(left + 1.), 1);
                assert_eq!(slot(left - 1.), 0);
                assert_eq!(slot(600.), 4);
            }
        }
    }
}

#[test]
fn raised_tab_keeps_the_material_visible_in_both_themes() {
    let _sta = apartment();
    let mut model = create_model(&test_state(), PanelId::new(1)).unwrap();
    model.tabs = vec![(PanelId::new(1), "A".into()), (PanelId::new(2), "B".into())];
    model.tab_left_aligned = false;
    model.native_material = true;
    model.show_background = true;
    model.options.text_protection = false;
    model.backdrop = luciddesk_core::Backdrop::Mica;
    for dark in [false, true] {
        model.dark = dark;
        for style in [PanelTabStyle::Tab, PanelTabStyle::Button] {
            model.tab_style = style;
            let mut renderer = crate::pane::render::Renderer::new().unwrap();
            renderer.lift_tab(Some(Lift::new(model.active_tab, 0, 0.)));
            let pixels = renderer.pixels(480, 100, 1.0, &model).unwrap();
            let alpha = pixels[(15 * 480 + 30) * 4 + 3];
            assert!((1..64).contains(&alpha), "lifted fill alpha {alpha}");
        }
    }
}

#[test]
fn floating_tab_keeps_its_width_and_opens_a_matching_gap_in_both_directions() {
    let _sta = apartment();
    let mut model = create_model(&test_state(), PanelId::new(1)).unwrap();
    model.tabs = ["A", "项目文档", "Downloads", "Local tools"]
        .into_iter()
        .enumerate()
        .map(|(i, title)| (PanelId::new(i as u64 + 1), title.to_owned()))
        .collect();
    let width = 640.0;
    for style in [PanelTabStyle::Tab, PanelTabStyle::Button] {
        model.tab_style = style;
        for left in [false, true] {
            model.tab_left_aligned = left;
            for (at, to) in [(0, 2), (3, 0), (1, 1)] {
                let mut strip = visible_strip(&model, width, left);
                let tab = strip.tabs[at].0;
                let original = strip.bounds[at];
                let lift = Lift { tab, slot: to + usize::from(at < to), dx: 48.0 };
                let (_, floating) = lift.arrange(&model, &mut strip, width, 1.0).unwrap();
                assert_eq!(floating.width, original.width);
                assert!(floating.y < original.y);
                let mut final_model = model.clone();
                let moved = final_model.tabs.remove(at);
                final_model.tabs.insert(to, moved);
                let expected = super::super::strip(&final_model, width);
                for ((id, _), bounds) in strip.tabs.iter().zip(strip.bounds) {
                    if *id != tab {
                        let expected = expected.iter().find(|(t, _)| t == id).unwrap().1;
                        assert!((bounds.x - expected.x).abs() < 0.01);
                        assert_eq!(bounds.width, expected.width);
                    }
                }
                let mut renderer = crate::pane::render::Renderer::new().unwrap();
                let before = renderer.pixels(640, 120, 1.0, &model).unwrap();
                renderer.lift_tab(Some(lift));
                let raised = renderer.pixels(640, 120, 1.0, &model).unwrap();
                let header = (layout::HEADER as usize) * 640 * 4;
                assert!(before[..header] != raised[..header]);
                assert!(before[header..] == raised[header..]);
                renderer.lift_tab(None);
                assert!(renderer.pixels(640, 120, 1.0, &model).unwrap() == before);
            }
        }
    }
}

#[test]
fn leaving_and_reentering_the_strip_projects_the_right_page_without_changing_the_live_view() {
    use windows_sys::Win32::Graphics::Gdi::{GetUpdateRect, ValidateRect};
    let _sta = apartment();
    let state = grouped();
    let [a, b, c] = [1, 2, 3].map(PanelId::new);
    let s = state.borrow();
    let owner = s.views[0].window.hwnd().cast();
    window::set_layer(owner, true);
    let mut rect = RECT::default();
    assert_ne!(unsafe { GetWindowRect(owner, &raw mut rect) }, 0);
    let inside = POINT { x: rect.left + 60, y: rect.top + 20 };
    let outside = POINT { x: rect.left + 60, y: rect.top + 160 };
    let saved = s.store.load_workspace().unwrap();
    let model = s.views[0].model.clone();
    let damage = || unsafe {
        let mut r = RECT::default();
        let changed = GetUpdateRect(owner, &raw mut r, 0) != 0;
        ValidateRect(owner, std::ptr::null());
        changed.then_some((r.left, r.top, r.right, r.bottom))
    };
    let client = window::common::client(owner);
    let full = Some((0, 0, client.right, client.bottom));
    let strip = (layout::HEADER * window::common::scale(owner)).round() as i32;
    for (tab, active, remaining) in [(a, b, [b, c]), (b, a, [a, c])] {
        let mut preview = Preview::new(owner, tab, PointDip::new(60., 20.));
        damage();
        preview.update(&s, a, inside);
        assert_eq!(damage(), Some((0, 0, client.right, strip)));
        preview.update(&s, a, inside);
        assert_eq!(damage(), None);
        assert_eq!(preview.lift.unwrap().tab, tab);
        assert!(preview.floating.is_none() && preview.source().is_none());
        preview.update(&s, a, outside);
        assert_eq!(damage(), full);
        let (hwnd, floating, count) = preview.floating.as_ref().unwrap().inspect();
        assert_eq!(floating, tab);
        assert_eq!(count, items_for(&s, tab).len());
        assert_ne!(unsafe { IsWindowVisible(hwnd) }, 0);
        assert!(preview.lift.is_none());
        let source = preview.source().unwrap();
        assert_eq!(source.borrow().active_tab, active);
        assert_eq!(source.borrow().tabs.iter().map(|t| t.0).collect::<Vec<_>>(), remaining);
        assert_eq!(s.views.len(), 1);
        assert_eq!(model.borrow().active_tab, a);
        assert_eq!(model.borrow().tabs.len(), 3);
        assert_eq!(s.store.load_workspace().unwrap(), saved);
        preview.update(&s, a, inside);
        assert_eq!(damage(), full);
        assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
        assert!(preview.lift.is_some() && preview.source().is_none());
        preview.update(&s, a, outside);
        assert_eq!(preview.floating.as_ref().unwrap().inspect().0, hwnd);
        drop(preview);
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        assert_eq!(s.store.load_workspace().unwrap(), saved);
    }
}

#[test]
fn moving_one_tab_preserves_both_windows_and_target_selection() {
    let _sta = apartment();
    let state = grouped();
    let [a, b, c, d] = [1, 2, 3, 4].map(PanelId::new);
    state.borrow_mut().workspace.panel_mut(d).unwrap().set_locked(true);
    create_view(&state, d).unwrap();
    let windows = || state.borrow().views.iter().map(|v| v.window.hwnd()).collect::<Vec<_>>();
    let before = windows();
    let desktop = state.borrow().workspace.desktop_items().to_vec();
    state.borrow().views[0].model.borrow_mut().select_item(1, false, false);
    relocate(&state, c, Destination::Group { active: d, slot: 0 }).unwrap();
    assert_eq!(state.borrow().workspace.tab_members(&a), &[a, b]);
    assert_eq!(state.borrow().workspace.tab_members(&d), &[c, d]);
    assert_eq!(state.borrow().views[0].id, a);
    relocate(&state, a, Destination::Group { active: d, slot: 1 }).unwrap();
    assert_eq!(windows(), before);
    {
        let s = state.borrow();
        assert!(s.workspace.tab_group(b).is_none());
        assert_eq!(s.views[0].id, b);
        assert_eq!(s.views[0].target.get(), b);
        assert!(s.views[0].model.borrow().tabs.is_empty());
        assert_eq!(s.views[1].id, d);
        assert_eq!(s.workspace.tab_members(&d), &[c, a, d]);
        assert!(s.workspace.panel(a).unwrap().locked());
        assert_eq!(s.workspace.desktop_items(), desktop);
        assert_eq!(s.store.load_workspace().unwrap(), s.workspace);
    }
    assert!(relocate(&state, a, Destination::Group { active: b, slot: 0 }).is_err());
    select(&state, d, a).unwrap();
    assert_eq!(state.borrow().views[1].model.borrow().selected, Some(1));
}

#[test]
fn preview_is_transparent_to_header_hits_and_release_moves_only_one_tab() {
    let _sta = apartment();
    let state = grouped();
    let [a, b, c, d] = [1, 2, 3, 4].map(PanelId::new);
    create_view(&state, d).unwrap();
    let owner = state.borrow().views[0].window.hwnd().cast();
    let other = state.borrow().views[1].window.hwnd().cast();
    window::set_layer(other, true);
    let mut bounds = RECT::default();
    assert_ne!(unsafe { GetWindowRect(other, &raw mut bounds) }, 0);
    let point = POINT { x: bounds.left + 30, y: bounds.top + 20 };
    let grab = PointDip::new(30.0, 20.0);
    let original = state.borrow().workspace.clone();
    {
        let s = state.borrow();
        let mut preview = Preview::new(owner, b, grab);
        preview.update(&s, a, point);
        assert!(preview.floating.is_some());
        let marker = preview.marker.as_ref().unwrap().0;
        let [blue, green, red, _] = marker.color.to_le_bytes();
        assert_eq!([blue, red], [green; 2]);
        let line_hit = target(&s, POINT { x: marker.x, y: marker.y + 1 }, a, b, grab).unwrap();
        assert_eq!(line_hit.active, d);
        assert_eq!(line_hit.slot, 0);
        assert_eq!(s.workspace, original);
    }
    handle(&state, a, Event::DropTab(b, point, grab)).unwrap();
    assert_eq!(state.borrow().workspace.tab_members(&a), &[a, c]);
    assert_eq!(state.borrow().workspace.tab_members(&d), &[b, d]);
    let point = POINT { x: bounds.left + 70, y: bounds.top + 170 };
    let panel_rect = state.borrow().workspace.panel(d).unwrap().rect();
    let Destination::Desktop { logical, .. } =
        placement(panel_rect, point, grab, PlacementScreen::at(point).unwrap())
    else {
        unreachable!()
    };
    handle(&state, d, Event::DropTab(b, point, grab)).unwrap();
    let s = state.borrow();
    assert!(s.workspace.tab_group(b).is_none());
    assert!(s.workspace.tab_group(d).is_none());
    assert_eq!(s.workspace.panel(b).unwrap().rect(), logical);
    assert_eq!(s.views.len(), 3);
    assert_eq!(s.views[0].window.hwnd().cast(), owner);
    assert_eq!(s.views[1].window.hwnd().cast(), other);
    assert_eq!(s.store.load_workspace().unwrap(), s.workspace);
}

#[test]
fn desktop_drop_uses_destination_dpi_grab_offset_and_work_area() {
    let screen = PlacementScreen { work: RECT { left: -1920, top: -120, right: 0, bottom: 960 }, dpi: 144 };
    for (x, y, left, top) in [(-720, 120, -870, 90), (-1900, -110, -1920, -120), (-1, 950, -630, 420)] {
        let Destination::Desktop { logical, physical } =
            placement(RectDip::default(), POINT { x, y }, PointDip::new(100.0, 20.0), screen)
        else {
            unreachable!()
        };
        assert_eq!(physical, RectDip::from_bounds(left as f32, top as f32, 630.0, 540.0));
        assert_eq!(logical, RectDip::from_bounds(left as f32 / 1.5, top as f32 / 1.5, 420.0, 360.0));
    }
}

#[test]
fn failed_transfer_or_detach_restores_source_selection_and_database() {
    let _sta = apartment();
    let state = grouped();
    let [a, d] = [1, 4].map(PanelId::new);
    create_view(&state, d).unwrap();
    let saved = state.borrow().store.load_workspace().unwrap();
    state
        .borrow_mut()
        .workspace
        .add_panel(Panel::new(PanelId::new(u64::MAX), "Invalid", RectDip::default()))
        .unwrap();
    let previous = state.borrow().workspace.clone();
    let hwnd = state.borrow().views[0].window.hwnd();
    for destination in [Destination::Group { active: d, slot: 0 }, Destination::Offset] {
        assert!(relocate(&state, a, destination).is_err());
        let s = state.borrow();
        assert_eq!(s.views.len(), 2);
        assert_eq!(s.views[0].window.hwnd(), hwnd);
        assert_eq!(s.views[0].id, a);
        assert_eq!(s.views[0].target.get(), a);
        assert_eq!(s.views[0].model.borrow().active_tab, a);
        assert_eq!(s.workspace, previous);
        assert_eq!(s.store.load_workspace().unwrap(), saved);
    }
}

#[test]
fn held_pointer_drag_cancels_or_reorders_locked_tabs_without_selecting() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture;
    let _sta = apartment();
    let state = grouped();
    let [a, b, c] = [1, 2, 3].map(PanelId::new);
    handle(&state, a, Event::SetLocked(true)).unwrap();
    let hwnd = state.borrow().views[0].window.hwnd().cast();
    window::set_layer(hwnd, true);
    let scale = window::common::scale(hwnd);
    let current_tabs =
        || strip(&state.borrow().views[0].model.borrow(), window::common::client(hwnd).right as f32 / scale);
    let tabs = current_tabs();
    let mouse = |message, x: f32| unsafe {
        let coords =
            ((x * scale) as u16 as usize | (((layout::HEADER * 0.5 * scale) as u16 as usize) << 16)) as isize;
        SendMessageW(hwnd, message, usize::from(message != WM_LBUTTONUP), coords);
    };
    let start = tabs[2].1.x + tabs[2].1.width / 2.0;
    let end = tabs[0].1.x + 2.0;
    for cancel in [true, false] {
        mouse(WM_LBUTTONDOWN, start);
        std::thread::sleep(std::time::Duration::from_millis(310));
        mouse(WM_MOUSEMOVE, end);
        assert_eq!(unsafe { GetCapture() }, hwnd);
        assert_eq!(state.borrow().workspace.tab_members(&a), &[a, b, c]);
        if cancel {
            unsafe {
                SendMessageW(hwnd, WM_KEYDOWN, 0x1b, 0);
            }
            assert_ne!(unsafe { GetCapture() }, hwnd);
        }
        mouse(WM_LBUTTONUP, end);
        assert_eq!(state.borrow().views[0].id, a);
        let expected = if cancel { [a, b, c] } else { [c, a, b] };
        assert_eq!(state.borrow().workspace.tab_members(&a), expected);
    }
    // Release immediately after the leading edge crosses a third of the
    // neighbor. The pointer itself is still in C's original hit rectangle.
    let tabs = current_tabs();
    let (first, next) = (tabs[0].1, tabs[1].1);
    let grab = first.x + 2.0;
    let release = grab + (next.x + next.width / 3.0 + 2.0) - (first.x + first.width);
    assert!(release < first.x + first.width);
    mouse(WM_LBUTTONDOWN, grab);
    std::thread::sleep(std::time::Duration::from_millis(310));
    mouse(WM_MOUSEMOVE, release);
    assert_eq!(state.borrow().workspace.tab_members(&a), &[c, a, b]);
    mouse(WM_LBUTTONUP, release);
    assert_eq!(state.borrow().workspace.tab_members(&a), &[a, c, b]);
    assert_eq!(state.borrow().views[0].id, a);
    let previous = state.borrow().workspace.clone();
    finish(&state, a, c, POINT { x: -10000, y: -10000 }, PointDip::default()).unwrap();
    assert_eq!(state.borrow().workspace, previous);
    assert_eq!(state.borrow().store.load_workspace().unwrap(), previous);
}

#[test]
fn insertion_marker_renders_neutral_antialiased_capsule_with_halo() {
    for color in [0x00ff_ffff, 0x001a_1a1a] {
        let pixels = marker_pixels(4, 24, color, 2);
        assert_eq!((pixels.width, pixels.height), (8, 28));
        let at = |x: u32, y: u32| {
            let i = ((y * pixels.width + x) * 4) as usize;
            &pixels.data[i..i + 4]
        };
        for p in pixels.data.chunks_exact(4) {
            assert_eq!([p[0], p[2]], [p[1]; 2], "marker must stay strictly neutral");
            assert!(p[0] <= p[3], "premultiplied channel must not exceed alpha");
        }
        // Center is crisp core; far corner is clear; rounded cap softens cleanly.
        assert!(at(4, 14)[3] >= 230);
        assert_eq!(at(0, 0)[3], 0);
        assert!(at(4, 2)[3] > 0 && at(4, 2)[3] < at(4, 14)[3]);
        // Halo immediately beside the core provides subtle contrast.
        assert!(at(1, 14)[3] > 0 && at(1, 14)[3] < 110);
    }
}
