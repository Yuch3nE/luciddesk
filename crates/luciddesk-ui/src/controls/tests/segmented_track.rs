use super::*;

#[test]
fn segmented_track_shades_the_background_and_distinguishes_focus_from_selection() {
    let track = Bounds::new(0.0, 0.0, 200.0, 32.0);
    let item = Bounds::new(3.0, 3.0, 96.0, 26.0);
    for dark in [false, true] {
        for glass in [false, true] {
            let mut canvas = RecordingCanvas {
                glass,
                dark,
                ..Default::default()
            };
            SegmentedTrack::paint_track(&mut canvas, track);
            assert!(canvas.fills.is_empty());
            assert_eq!(
                canvas.colors,
                [(track, Palette::rgba(0, if dark { 0.28 } else { 0.052 }))]
            );
            canvas.colors.clear();
            SegmentedTrack::paint_pill(&mut canvas, item, 0.0, 0.0);
            if glass {
                let expected = [1.0, 1.0, 1.0, if dark { 0.115 } else { 0.88 }];
                assert_eq!(canvas.colors, [(item, expected)]);
            } else {
                let neutral = if dark { 0x003e_3e3e } else { 0x00ff_ffff };
                assert_eq!(canvas.colors, [(item, Palette::rgba(neutral, 1.0))]);
            }
            let before_focus = canvas.borders.len();
            let state = State {
                enabled: true,
                active: false,
                focused: true,
            };
            Segment {
                bounds: item.into(),
                state,
                selected: true,
                motion: motion::ControlMotion::default(),
            }
            .paint(&mut canvas, "Auto", Some(track.into()), 1.0);
            assert_eq!(canvas.labels[0].1, Tone::Ink);
            assert_eq!(canvas.borders[before_focus..], [(1.0, Tone::Accent)]);
            assert_eq!(canvas.strokes.last(), Some(&(item.inset(-1.0, -1.0), 1.0)));
            assert_eq!(
                canvas.fills.len() + canvas.colors.len(),
                1,
                "the moving pill is painted only once"
            );
        }
    }
}

#[test]
fn segment_and_pill_controls_render_through_canvas_tokens() {
    let mut canvas = RecordingCanvas::default();
    let active = State {
        enabled: true,
        active: true,
        focused: false,
    };
    SegmentedTrack::paint_track(&mut canvas, Bounds::new(0.0, 0.0, 200.0, 32.0));
    SegmentedTrack::paint_pill(&mut canvas, Bounds::new(3.0, 3.0, 96.0, 26.0), 0.0, 0.0);
    Segment {
        bounds: Bounds::new(3.0, 3.0, 96.0, 26.0).into(),
        state: active,
        selected: true,
        motion: motion::ControlMotion::default(),
    }
    .paint(
        &mut canvas,
        "Light",
        Some(Bounds::new(0.0, 0.0, 200.0, 32.0).into()),
        1.0,
    );
    NeutralPill::paint(
        &mut canvas,
        Bounds::new(0.0, 40.0, 120.0, NeutralPill::HEIGHT),
        "Use global",
        true,
    );
    ResetPill::paint(
        &mut canvas,
        Bounds::new(130.0, 40.0, 80.0, ResetPill::HEIGHT),
        "Use global",
        active,
        1.0,
        0.0,
    );
    assert!(canvas.icons.contains(&style::RESET_ICON.to_owned()));
    assert_eq!(canvas.labels[0].1, Tone::Ink);
}

#[test]
fn segment_layout_tries_uniform_then_compact_then_dropdown() {
    use windows::canvas::Rect;
    let labels = [20.0, 70.25];
    let uniform = SegmentLayout::fit(labels, 240.0, 240.0).unwrap();
    assert_eq!(uniform.width(), 200.5);
    let track = Rect::from_xywh(7.0, 20.0, uniform.width(), 32.0);
    let items: Vec<_> = uniform.items(track).collect();
    assert_eq!((items[0].left, items[0].right), (10.0, 106.25));
    assert_eq!((items[1].left, items[1].right), (108.25, 204.5));

    let compact = SegmentLayout::fit(labels, 100.0, 151.0).unwrap();
    assert_eq!(compact.width(), 151.0);
    let track = Rect::from_xywh(0.0, 0.0, compact.width(), 32.0);
    let items: Vec<_> = compact.items(track).collect();
    assert_eq!(
        (items[0].right, items[1].left, items[1].right),
        (59.0, 61.0, 148.0)
    );
    assert!(SegmentLayout::fit(labels, 100.0, 150.0).is_none());
    assert!(SegmentLayout::fit([], 100.0, 200.0).is_none());
}

#[test]
fn segment_edges_keep_equal_pixel_padding_at_fractional_origins() {
    use windows::canvas::Rect;
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25] {
        for x in [0.0, 0.25, 7.5, -12.25] {
            let layout = SegmentLayout::fit([80.25, 46.5], 120.0, 220.0).unwrap();
            let track = Rect::from_xywh(x, 12.5, layout.width(), 32.0);
            let outer = snap_rect(track, scale);
            let mut items = layout
                .items(track)
                .map(|item| SegmentedTrack::snapped_item(track, item, scale));
            let first = items.next().unwrap();
            let last = items.next().unwrap();
            let pad = (3.0 * scale).round();
            for delta in [
                first.left - outer.left,
                outer.right - last.right,
                first.top - outer.top,
                outer.bottom - first.bottom,
                last.top - outer.top,
                outer.bottom - last.bottom,
            ] {
                assert_eq!((delta * scale).round(), pad);
            }
        }
    }
}

#[test]
fn moving_selection_hides_only_the_dividers_it_crosses() {
    use windows::canvas::Rect;
    let track = Rect::from_xywh(0.0, 0.0, 212.0, 32.0);
    let items = [3.0, 55.0, 107.0, 159.0].map(|x| Segment {
        bounds: Rect::from_xywh(x, 3.0, 50.0, 26.0),
        state: State {
            enabled: true,
            active: false,
            focused: false,
        },
        selected: false,
        motion: motion::ControlMotion::default(),
    });
    let render = |items: [Segment; 4], moving| {
        let mut canvas = RecordingCanvas::default();
        SegmentedTrack::paint(&mut canvas, track, 1.0, items.into_iter(), moving);
        canvas
            .colors
            .into_iter()
            .map(|(bounds, _)| bounds)
            .collect::<Vec<_>>()
    };
    let base = render(items, None);
    assert_eq!(base.len(), 4);
    let pill = Rect::from_xywh(80.0, 3.0, 50.0, 26.0);
    assert_eq!(
        render(items, Some(pill)),
        [base[0], base[1], base[3], Bounds::from(pill)]
    );
    let mut hovered = items;
    hovered[1].motion.hover = Some(0.5);
    assert_eq!(render(hovered, None), [base[0], base[3]]);
    hovered[1].state.enabled = false;
    hovered[1].selected = true;
    assert_eq!(render(hovered, None), base);
}

#[test]
fn disabled_standalone_segment_ignores_stale_animation_and_focus() {
    let mut canvas = RecordingCanvas::default();
    let segment = Segment {
        bounds: Bounds::new(3.0, 3.0, 80.0, 26.0).into(),
        selected: true,
        state: State {
            enabled: false,
            active: true,
            focused: true,
        },
        motion: motion::ControlMotion {
            hover: Some(1.0),
            selection: Some(0.7),
            press: 1.0,
            ..Default::default()
        },
    };
    segment.paint(&mut canvas, "Disabled", None, 1.25);
    assert!(canvas.colors.is_empty() && canvas.fills.is_empty() && canvas.strokes.is_empty());
    assert_eq!(canvas.labels[0].1, Tone::Disabled);
}
