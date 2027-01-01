use super::*;

#[test]
fn scrollbar_rejects_invalid_tracks_and_handles_large_offsets() {
    let viewport = Bounds::new(10.0, 20.0, 240.0, 360.0);
    for bad in [0.0, -1.0, f32::INFINITY, f32::NAN] {
        assert!(
            Scrollbar::new(
                Bounds {
                    width: bad,
                    ..viewport
                },
                80.0,
                0.0
            )
            .is_none()
        );
        assert!(
            Scrollbar::new(
                Bounds {
                    height: bad,
                    ..viewport
                },
                80.0,
                0.0
            )
            .is_none()
        );
        assert!(Scrollbar::new(viewport, bad, 0.0).is_none());
    }
    assert!(Scrollbar::new(viewport, 80.0, f32::NAN).is_none());
    let bar = Scrollbar::new(viewport, f32::MAX, f32::MAX).unwrap();
    assert_eq!(
        bar.thumb.y + bar.thumb.height,
        viewport.y + viewport.height - Scrollbar::GUTTER / 2.0
    );
}

#[test]
fn scrollbar_drag_maps_the_full_range_and_hides_when_content_fits() {
    let viewport = Bounds::new(20.0, 30.0, 160.0, 240.0);
    assert!(Scrollbar::new(viewport, 0.0, 0.0).is_none());
    let bar = Scrollbar::new(viewport, 480.0, 120.0).unwrap();
    let grab = bar.grab(bar.thumb.y + 5.0);
    assert_eq!(grab, 5.0);
    assert!((bar.drag_to(bar.thumb.y + grab, grab) - 120.0).abs() < 0.01);
    assert_eq!(bar.drag_to(viewport.y, grab), 0.0);
    assert_eq!(bar.drag_to(viewport.y + viewport.height, grab), 480.0);
}

#[test]
fn scrollbar_hit_test_includes_only_the_visible_gutter() {
    let bar = Scrollbar::new(Bounds::new(12.0, 20.0, 180.0, 100.0), 250.0, 100.0).unwrap();
    assert!(bar.hit_test(176.0, 20.0));
    assert!(bar.hit_test(191.5, 119.5));
    assert!(!bar.hit_test(175.5, 70.0));
    assert!(!bar.hit_test(192.0, 70.0));
    assert!(!bar.hit_test(184.0, 120.0));
    assert!(!bar.hit_test(184.0, 19.5));
}

#[test]
fn discrete_drag_reaches_the_exact_last_row_even_for_saturated_extents() {
    for max in [16_777_217, u32::MAX as usize, usize::MAX] {
        let track = ScrollTrack::for_items(4.0, 200.0, 3, max, 0.0, 20.0).unwrap();
        assert_eq!(track.drag_index(184.0, 0.0, max), max);
        assert_eq!(track.drag_index(204.0, 0.0, max), max);
        assert!(track.drag_index(183.5, 0.0, max) < max);
        assert_eq!(track.page_to(99.0, max - 1, 3, max), max);
        assert_eq!(track.page_to(1.0, 1, 3, max), 0);
    }
}

#[test]
fn tracks_preserve_each_hosts_minimum_and_handle_short_viewports() {
    for min in [16.0, 18.0, 24.0, 28.0] {
        let track = ScrollTrack::for_items(6.0, 200.0, 1, 100, 50.0, min).unwrap();
        assert_eq!(track.thumb_length, min);
        assert_eq!(track.thumb_start, 6.0 + (200.0 - min) / 2.0);
        assert_eq!(track.grab(7.0), min / 2.0);
        assert!(track.on_thumb(track.thumb_start));
        assert!(!track.on_thumb(track.thumb_start + min));
        assert_eq!(track.grab(track.thumb_start), 0.0);
        assert_eq!(track.grab(track.thumb_start + min), min / 2.0);
        let short = ScrollTrack::for_items(6.0, 12.0, 1, 100, 50.0, min).unwrap();
        assert_eq!(short.thumb_length, 12.0);
        assert_eq!(short.drag_index(300.0, 3.0, 100), 0);
    }
    assert!(ScrollTrack::for_items(0.0, 0.0, 1, 2, 1.0, 16.0).is_none());
    assert!(ScrollTrack::for_items(0.0, 60.0, 1, 0, 0.0, 16.0).is_none());
    assert!(ScrollTrack::new(0.0, 60.0, f32::NAN, 1.0, 0.0, 16.0).is_none());
}
