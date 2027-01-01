use super::*;

#[test]
fn drag_across_coordinate_limits_preserves_extent() {
    let origin = DragOrigin::new(
        RectPx {
            left: 40,
            top: -50,
            right: 340,
            bottom: 150,
        },
        PointPx {
            x: i32::MIN,
            y: i32::MAX,
        },
    );
    let proposal = origin.proposal(PointPx {
        x: i32::MAX,
        y: i32::MIN,
    });
    assert_eq!((proposal.left, proposal.right), (i32::MAX - 300, i32::MAX));
    assert_eq!((proposal.top, proposal.bottom), (i32::MIN, i32::MIN + 200));
}

#[test]
fn distant_edges_never_wrap_into_snap_range() {
    let peer = RectPx {
        left: i32::MIN,
        top: 0,
        right: i32::MIN + 300,
        bottom: 300,
    };
    let proposal = RectPx {
        left: i32::MAX - 300,
        top: 4,
        right: i32::MAX,
        bottom: 304,
    };
    let mut rect = proposal;
    snap(&mut rect, &[peer], None, 5, 14);
    assert_eq!((rect.left, rect.top), (proposal.left, proposal.top));
    resize(&mut rect, &proposal, ResizeEdge::TopRight, &[peer], 5, 14);
    assert_eq!((rect.right, rect.top), (proposal.right, proposal.top));
}
#[test]
fn short_search_pane_escapes_peer_corner_during_slow_drag() {
    for scale in [1, 2] {
        let peer = RectPx {
            left: 0,
            top: 0,
            right: 400 * scale,
            bottom: 400 * scale,
        };
        let bounds = RectPx {
            left: peer.right + 5,
            top: peer.bottom - 56 * scale,
            right: peer.right + 5 + 360 * scale,
            bottom: peer.bottom,
        };
        let origin = DragOrigin::new(bounds, PointPx::default());
        for distance in 1..=30 * scale {
            let mut proposal = origin.proposal(PointPx {
                x: distance,
                y: distance,
            });
            snap(&mut proposal, &[peer], None, 5, 14 * scale);
            if distance <= 14 * scale {
                assert_eq!((proposal.left, proposal.top), (bounds.left, bounds.top));
            } else {
                assert_eq!(
                    (proposal.left, proposal.top),
                    (bounds.left + distance, bounds.top + distance)
                );
            }
        }
    }
}

#[test]
fn resizing_adjacent_panes_aligns_only_dragged_edges() {
    for scale in [1, 2] {
        let peer = RectPx {
            left: -400 * scale,
            top: 100 * scale,
            right: 0,
            bottom: 400 * scale,
        };
        for edge in [
            ResizeEdge::Top,
            ResizeEdge::Bottom,
            ResizeEdge::TopRight,
            ResizeEdge::BottomRight,
        ] {
            let proposal = RectPx {
                left: 5,
                top: 106 * scale,
                right: 305 * scale,
                bottom: 406 * scale,
            };
            let mut rect = proposal;
            resize(&mut rect, &proposal, edge, &[peer], 5, 14 * scale);
            assert_eq!((rect.left, rect.right), (proposal.left, proposal.right));
            if matches!(edge, ResizeEdge::Top | ResizeEdge::TopRight) {
                assert_eq!((rect.top, rect.bottom), (peer.top, proposal.bottom));
            } else {
                assert_eq!((rect.top, rect.bottom), (proposal.top, peer.bottom));
            }
        }
        for edge in [
            ResizeEdge::Left,
            ResizeEdge::Right,
            ResizeEdge::BottomLeft,
            ResizeEdge::BottomRight,
        ] {
            let proposal = RectPx {
                left: -394 * scale,
                top: peer.bottom + 5,
                right: 6 * scale,
                bottom: 700 * scale,
            };
            let mut rect = proposal;
            resize(&mut rect, &proposal, edge, &[peer], 5, 14 * scale);
            assert_eq!((rect.top, rect.bottom), (proposal.top, proposal.bottom));
            if matches!(edge, ResizeEdge::Left | ResizeEdge::BottomLeft) {
                assert_eq!((rect.left, rect.right), (peer.left, proposal.right));
            } else {
                assert_eq!((rect.left, rect.right), (proposal.left, peer.right));
            }
        }
    }
}

#[test]
fn resize_uses_raw_proposal_for_capture_and_releases_beyond_threshold() {
    let peer = RectPx {
        left: 0,
        top: 0,
        right: 300,
        bottom: 300,
    };
    for (bottom, expected) in [(309, 300), (315, 310)] {
        let proposal = RectPx {
            left: 305,
            top: 0,
            right: 605,
            bottom,
        };
        let mut grid_snapped = RectPx {
            bottom: 310,
            ..proposal
        };
        resize(
            &mut grid_snapped,
            &proposal,
            ResizeEdge::Bottom,
            &[peer],
            5,
            14,
        );
        assert_eq!(grid_snapped.bottom, expected);
    }
    let proposal = RectPx {
        left: 900,
        top: 0,
        right: 1200,
        bottom: 309,
    };
    let mut rect = proposal;
    resize(&mut rect, &proposal, ResizeEdge::Bottom, &[peer], 5, 14);
    assert_eq!(rect.bottom, 309, "distant panels must not attract resizing");
    let close = RectPx {
        bottom: 305,
        ..peer
    };
    let proposal = RectPx {
        left: 305,
        top: 0,
        right: 605,
        bottom: 307,
    };
    let mut rect = proposal;
    resize(
        &mut rect,
        &proposal,
        ResizeEdge::Bottom,
        &[peer, close],
        5,
        14,
    );
    assert_eq!(rect.bottom, 305, "nearest edge wins");
}

#[test]
fn slow_drag_can_escape_the_top_edge_without_accumulating_snap_feedback() {
    let origin = DragOrigin::new(
        RectPx {
            left: 100,
            top: 12,
            right: 400,
            bottom: 312,
        },
        PointPx { x: 150, y: 24 },
    );
    let work = RectPx {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };
    let mut result = RectPx::default();
    for dy in 1..=100 {
        result = origin.proposal(PointPx { x: 150, y: 24 + dy });
        snap(&mut result, &[], Some(&work), 12, 14);
    }
    assert_eq!((result.left, result.top, result.bottom), (100, 112, 412));
}
#[test]
fn adjacent_panes_keep_gap_align_and_preserve_size() {
    let peer = RectPx {
        left: -400,
        top: 100,
        right: 0,
        bottom: 400,
    };
    let mut rect = RectPx {
        left: 18,
        top: 106,
        right: 318,
        bottom: 406,
    };
    snap(&mut rect, &[peer], None, 12, 14);
    assert_eq!(
        (rect.left, rect.top, rect.right, rect.bottom),
        (12, 100, 312, 400)
    );
    let mut far = RectPx {
        left: 500,
        top: 600,
        right: 800,
        bottom: 900,
    };
    snap(&mut far, &[peer], None, 12, 14);
    assert_eq!((far.left, far.top), (500, 600));
}

#[test]
fn desktop_corners_respect_work_area_and_negative_monitor_coordinates() {
    let work = RectPx {
        left: -1920,
        top: 0,
        right: 0,
        bottom: 1040,
    };
    for (left, top, expected) in [(-1915, 5, (-1908, 12)), (-310, 735, (-312, 728))] {
        let mut rect = RectPx {
            left,
            top,
            right: left + 300,
            bottom: top + 300,
        };
        snap(&mut rect, &[], Some(&work), 12, 14);
        assert_eq!((rect.left, rect.top), expected);
        assert_eq!((rect.right - rect.left, rect.bottom - rect.top), (300, 300));
    }
    let mut far = RectPx {
        left: -1000,
        top: 400,
        right: -700,
        bottom: 700,
    };
    snap(&mut far, &[], Some(&work), 12, 14);
    assert_eq!((far.left, far.top), (-1000, 400));
}

#[test]
fn nearest_pane_edge_wins_over_desktop_edge() {
    let work = RectPx {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };
    let peer = RectPx {
        left: 20,
        top: 0,
        right: 320,
        bottom: 100,
    };
    let mut rect = RectPx {
        left: 22,
        top: 114,
        right: 322,
        bottom: 414,
    };
    snap(&mut rect, &[peer], Some(&work), 12, 14);
    assert_eq!((rect.left, rect.top), (20, 112));
}

#[test]
fn equal_distances_keep_first_target_and_preserve_extent() {
    let first = RectPx {
        left: -80,
        top: 0,
        right: -5,
        bottom: 100,
    };
    let second = RectPx {
        left: 115,
        top: 0,
        right: 215,
        bottom: 100,
    };
    for (peers, left) in [([first, second], 0), ([second, first], 10)] {
        let mut rect = RectPx {
            left: 5,
            top: 0,
            right: 105,
            bottom: 100,
        };
        snap(&mut rect, &peers, None, 5, 14);
        assert_eq!((rect.left, rect.right), (left, left + 100));
    }
}

#[test]
fn centered_placement_rounds_half_pixels_away_from_the_anchor() {
    assert_eq!(AxisTargets::new(-100, 1, 100, 5).center, -99);
    assert_eq!(AxisTargets::new(-100, -1, 100, 5).center, -101);
}
