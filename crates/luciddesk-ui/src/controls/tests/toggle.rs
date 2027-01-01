use super::*;

#[test]
fn toggle_track_leaves_space_for_focus_and_preserves_disabled_state() {
    let hit = Bounds::new(10.0, 20.0, 46.0, 24.0);
    let track = Toggle::track(hit);
    assert_eq!(track, Bounds::new(13.0, 22.0, 40.0, 20.0));
    for dark in [true, false] {
        for glass in [true, false] {
            let draw = |selected, enabled, progress| {
                let mut canvas = RecordingCanvas {
                    dark,
                    glass,
                    ..Default::default()
                };
                let state = State {
                    enabled,
                    active: false,
                    focused: true,
                };
                Toggle { selected, progress }
                    .paint_animated(&mut canvas, hit, state, 0.0, 0.0)
                    .unwrap();
                canvas
            };
            let idle = draw(false, true, 0.0);
            assert!(idle.fills.is_empty());
            assert_eq!(idle.colors.len(), 1);
            assert_eq!(idle.colors[0].0, Toggle::thumb(track, 0.0));
            let on = draw(true, true, 1.0);
            let halfway = draw(true, true, 0.5);
            let alpha = on.colors[0].1[3];
            assert!(alpha > 0.0 && alpha < 1.0);
            assert_eq!(halfway.colors[0].1[3], alpha * 0.5);
            assert_eq!(on.strokes, [(track.inset(-2.0, -2.0), 1.0)]);
            assert_eq!(on.borders, [(1.0, Tone::Accent)]);
            assert_eq!(on.colors[0].0, track);
            assert_eq!(on.colors[1].0, Toggle::thumb(track, 1.0));
            let disabled = draw(true, false, 0.25);
            assert!(disabled.strokes.is_empty());
            assert!(disabled.colors[0].1[3] < on.colors[0].1[3]);
            assert_eq!(disabled.colors[1].0, Toggle::thumb(track, 1.0));
            let off = draw(false, false, 0.75);
            assert_eq!(off.fills, [(Toggle::thumb(track, 0.0), Tone::Disabled)]);
            assert_eq!(off.borders, [(1.0, Tone::DisabledBorder)]);
        }
    }
}

#[test]
fn toggle_thumb_feedback_expands_stretches_and_stays_inside_track() {
    let bounds = Bounds::new(10.0, 20.0, 40.0, 20.0);
    let rest = Toggle::thumb(bounds, 0.0);
    let hovered = Toggle::thumb_with_feedback(bounds, 0.0, 1.0, 0.0);
    let pressed = Toggle::thumb_with_feedback(bounds, 0.0, 1.0, 1.0);
    assert!(hovered.height > rest.height);
    assert!(pressed.width > pressed.height);
    for progress in [0.0, 0.5, 1.0] {
        for hover in [0.0, 0.5, 1.0] {
            for press in [0.0, 0.5, 1.0] {
                let thumb = Toggle::thumb_with_feedback(bounds, progress, hover, press);
                assert!(thumb.x >= bounds.x + 3.0 - 0.001);
                assert!(thumb.x + thumb.width <= bounds.x + bounds.width - 3.0 + 0.001);
                let center_y = thumb.y + thumb.height * 0.5;
                assert!((center_y - (bounds.y + bounds.height * 0.5)).abs() < 0.001);
            }
        }
    }
}
