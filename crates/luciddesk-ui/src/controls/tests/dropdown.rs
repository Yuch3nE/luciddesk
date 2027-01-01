use super::{DropdownModel, DropdownScroll};
use std::time::{Duration, Instant};

#[test]
fn current_selection_is_visible_keyboard_skips_disabled_and_wheel_never_commits() {
    let rows = (0..100).map(|i| ("Device", i != 98));
    let mut model = DropdownModel::new(rows, Some(95), 8);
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
    let top = model.scrollbar(264.0).unwrap().thumb_start;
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
        .map(|label| (label, true));
    let mut model = DropdownModel::new(rows, Some(0), 2);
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
    let mut empty = DropdownModel::new([], None, 8);
    empty.type_char('n', now);
    empty.step(1);
    empty.edge(true);
    assert!(empty.focus.is_none());
}

#[test]
fn scrollbar_expands_smoothly_and_stays_open_during_capture() {
    let mut scroll = DropdownScroll::default();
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
fn disabled_selection_partial_wheel_and_invalid_pointer_do_not_commit() {
    let mut model = DropdownModel::new(
        [
            ("alpha", false),
            ("beta", true),
            ("中文", true),
            ("gamma", true),
        ],
        Some(0),
        1,
    );
    assert_eq!(model.current, None);
    assert_eq!(model.focus, Some(1));
    assert_eq!(model.first, 1);
    assert!(!model.wheel(-60));
    assert!(model.wheel(-60));
    assert_eq!(model.first, 3);
    assert_eq!(model.focus, Some(1));
    assert_eq!(model.hit(f32::NAN, 10.0, 200.0), None);
    assert!(model.over_scrollbar(191.0, 200.0));
    assert_eq!(model.hit(191.0, 10.0, 200.0), None);
    model.type_char('中', Instant::now());
    assert_eq!(model.focus, Some(2));
    assert_eq!(model.first, 2);
    assert_eq!(model.current, None);
    let mut disabled = DropdownModel::new([("a", false)], Some(0), 0);
    disabled.type_char('a', Instant::now());
    assert!(disabled.focus.is_none());
    assert!(disabled.hit(20.0, 8.0, 200.0).is_none());
    assert!(disabled.scrollbar(200.0).is_none());
}
