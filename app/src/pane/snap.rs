pub const DEFAULT_GAP: u32 = 5;
pub const MAX_GAP: u32 = 64;
static GAP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(DEFAULT_GAP);

pub fn gap() -> u32 { GAP.load(std::sync::atomic::Ordering::Relaxed) }
pub fn read_gap(store: &luciddesk_storage::WorkspaceStore) -> Result<u32, String> {
    Ok(store.preference("pane_snap_gap").map_err(|e| e.to_string())?
        .and_then(|value| value.parse::<u32>().ok()).filter(|value| *value <= MAX_GAP)
        .unwrap_or(DEFAULT_GAP))
}
pub fn load_gap(store: &luciddesk_storage::WorkspaceStore) -> Result<(), String> {
    GAP.store(read_gap(store)?, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}
pub fn save_gap(store: &luciddesk_storage::WorkspaceStore, value: u32) -> Result<(), String> {
    if value > MAX_GAP { return Err(format!("snap gap must be between 0 and {MAX_GAP}")); }
    store.save_preference("pane_snap_gap", &value.to_string()).map_err(|e| e.to_string())?;
    GAP.store(value, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}
pub fn gap_px() -> i32 { gap() as i32 }
pub fn threshold(scale: f32) -> i32 { (14.0 * scale).round() as i32 }

use windows_sys::Win32::Foundation::RECT;

/// Integer-pixel origins shared by proximity snapping and explicit CLI placement.
pub struct AxisTargets {
    pub before: i64,
    pub after: i64,
    pub start: i64,
    pub center: i64,
    pub end: i64,
}

impl AxisTargets {
    pub fn new(start: i32, end: i32, extent: i32, gap: i32) -> Self {
        Span::new(start, end).targets(i64::from(extent), i64::from(gap))
    }
}

// Two valid Win32 coordinates can be more than i32::MAX pixels apart.
// Widen before subtracting, then constrain both translated edges together.
#[derive(Clone, Copy)]
struct Span {
    start: i64,
    end: i64,
}

impl Span {
    fn new(start: i32, end: i32) -> Self {
        Self { start: i64::from(start), end: i64::from(end) }
    }

    fn x(r: &RECT) -> Self { Self::new(r.left, r.right) }
    fn y(r: &RECT) -> Self { Self::new(r.top, r.bottom) }

    fn targets(self, extent: i64, gap: i64) -> AxisTargets {
        let offset = self.end - self.start - extent;
        AxisTargets {
            before: self.start - extent - gap,
            after: self.end + gap,
            start: self.start,
            // Round a half pixel away from zero on either side of the anchor.
            center: self.start + offset.midpoint(offset.signum()),
            end: self.end - extent,
        }
    }

    fn overlaps(self, other: Self, margin: i64) -> bool {
        self.start < other.end + margin && self.end > other.start - margin
    }

    fn adjacent(self, other: Self, margin: i64) -> bool {
        (self.start - other.end).abs() <= margin || (self.end - other.start).abs() <= margin
    }

    fn shifted(self, delta: i64) -> (i32, i32) {
        let delta = delta.clamp(
            i64::from(i32::MIN) - self.start.min(self.end),
            i64::from(i32::MAX) - self.start.max(self.end),
        );
        ((self.start + delta) as i32, (self.end + delta) as i32)
    }

    fn snapped(
        self,
        cross: Self,
        peers: impl Iterator<Item = (Self, Self)>,
        work: Option<Self>,
        gap: i64,
        threshold: i64,
    ) -> (i32, i32) {
        let mut nearest = Nearest::new(threshold);
        if let Some(work) = work {
            nearest.pair(work.start + gap - self.start, work.end - gap - self.end);
        }
        for (along, across) in peers {
            if !cross.overlaps(across, gap + threshold) { continue; }
            let targets = along.targets(self.end - self.start, gap);
            nearest.pair(targets.after - self.start, targets.before - self.start);
            if cross.adjacent(across, gap + threshold) {
                nearest.pair(targets.start - self.start, targets.end - self.start);
            }
        }
        self.shifted(nearest.best.unwrap_or(0))
    }
}

/// Derive each proposal from the original pointer offset, never from a snapped frame.
pub struct DragOrigin {
    bounds: RECT,
    pointer: windows_sys::Win32::Foundation::POINT,
}
impl DragOrigin {
    pub fn new(bounds: RECT, pointer: windows_sys::Win32::Foundation::POINT) -> Self {
        Self { bounds, pointer }
    }

    pub fn proposal(&self, pointer: windows_sys::Win32::Foundation::POINT) -> RECT {
        let dx = i64::from(pointer.x) - i64::from(self.pointer.x);
        let dy = i64::from(pointer.y) - i64::from(self.pointer.y);
        let (left, right) = Span::x(&self.bounds).shifted(dx);
        let (top, bottom) = Span::y(&self.bounds).shifted(dy);
        RECT { left, top, right, bottom }
    }
}

// Keep the first candidate on ties, just like Iterator::min_by_key.
// A drag can generate several candidates per peer on every mouse move.
struct Nearest {
    threshold: i64,
    best: Option<i64>,
}

impl Nearest {
    fn new(threshold: i64) -> Self {
        Self { threshold, best: None }
    }

    fn consider(&mut self, delta: i64) {
        let distance = delta.abs();
        if distance <= self.threshold && self.best.is_none_or(|old| distance < old.abs()) {
            self.best = Some(delta);
        }
    }

    fn target(value: i32, threshold: i64, targets: impl Iterator<Item = i32>) -> Option<i32> {
        targets.min_by_key(|target| target.abs_diff(value))
            .filter(|target| i64::from(target.abs_diff(value)) <= threshold)
    }

    fn pair(&mut self, first: i64, second: i64) {
        self.consider(first);
        self.consider(second);
    }
}

// The horizontal snap determines which peers are in range for vertical snapping.
pub fn snap(rect: &mut RECT, peers: &[RECT], work: Option<&RECT>, gap: i32, threshold: i32) {
    let (gap, threshold) = (i64::from(gap), i64::from(threshold));
    (rect.left, rect.right) = Span::x(rect).snapped(
        Span::y(rect), peers.iter().map(|p| (Span::x(p), Span::y(p))),
        work.map(Span::x), gap, threshold,
    );
    (rect.top, rect.bottom) = Span::y(rect).snapped(
        Span::x(rect), peers.iter().map(|p| (Span::y(p), Span::x(p))),
        work.map(Span::y), gap, threshold,
    );
}

/// Resize only the dragged edges. Peer alignment overrides grid snapping, but
/// capture distance always comes from the original Windows sizing proposal.
pub fn resize(
    rect: &mut RECT,
    proposal: &RECT,
    edge: u32,
    peers: &[RECT],
    gap: i32,
    threshold: i32,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let left = matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT);
    let right = matches!(edge, WMSZ_RIGHT | WMSZ_TOPRIGHT | WMSZ_BOTTOMRIGHT);
    let top = matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT);
    let bottom = matches!(edge, WMSZ_BOTTOM | WMSZ_BOTTOMLEFT | WMSZ_BOTTOMRIGHT);
    let threshold = i64::from(threshold);
    let margin = i64::from(gap) + threshold;
    let (x, y) = (Span::x(proposal), Span::y(proposal));
    let beside = |peer: &&RECT| {
        x.adjacent(Span::x(peer), margin) && y.overlaps(Span::y(peer), threshold)
    };
    let stacked = |peer: &&RECT| {
        y.adjacent(Span::y(peer), margin) && x.overlaps(Span::x(peer), threshold)
    };

    if left || right {
        let value = if left { proposal.left } else { proposal.right };
        let candidates = peers
            .iter()
            .filter(stacked)
            .map(|peer| if left { peer.left } else { peer.right })
            .filter(|target| {
                if left {
                    *target < proposal.right
                } else {
                    *target > proposal.left
                }
            });
        if let Some(target) = Nearest::target(value, threshold, candidates) {
            if left {
                rect.left = target;
            } else {
                rect.right = target;
            }
        }
    }
    if top || bottom {
        let value = if top { proposal.top } else { proposal.bottom };
        let candidates = peers
            .iter()
            .filter(beside)
            .map(|peer| if top { peer.top } else { peer.bottom })
            .filter(|target| {
                if top {
                    *target < proposal.bottom
                } else {
                    *target > proposal.top
                }
            });
        if let Some(target) = Nearest::target(value, threshold, candidates) {
            if top {
                rect.top = target;
            } else {
                rect.bottom = target;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_across_coordinate_limits_preserves_extent() {
        use windows_sys::Win32::Foundation::POINT;
        let origin = DragOrigin::new(
            RECT { left: 40, top: -50, right: 340, bottom: 150 },
            POINT { x: i32::MIN, y: i32::MAX },
        );
        let proposal = origin.proposal(POINT { x: i32::MAX, y: i32::MIN });
        assert_eq!((proposal.left, proposal.right), (i32::MAX - 300, i32::MAX));
        assert_eq!((proposal.top, proposal.bottom), (i32::MIN, i32::MIN + 200));
    }

    #[test]
    fn distant_edges_never_wrap_into_snap_range() {
        use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_TOPRIGHT;
        let peer = RECT { left: i32::MIN, top: 0, right: i32::MIN + 300, bottom: 300 };
        let proposal = RECT { left: i32::MAX - 300, top: 4, right: i32::MAX, bottom: 304 };
        let mut rect = proposal;
        snap(&mut rect, &[peer], None, 5, 14);
        assert_eq!((rect.left, rect.top), (proposal.left, proposal.top));
        resize(&mut rect, &proposal, WMSZ_TOPRIGHT, &[peer], 5, 14);
        assert_eq!((rect.right, rect.top), (proposal.right, proposal.top));
    }
    #[test]
    fn short_search_pane_escapes_peer_corner_during_slow_drag() {
        use windows_sys::Win32::Foundation::POINT;
        for scale in [1, 2] {
            let peer = RECT {
                left: 0,
                top: 0,
                right: 400 * scale,
                bottom: 400 * scale,
            };
            let bounds = RECT {
                left: peer.right + 5,
                top: peer.bottom - 56 * scale,
                right: peer.right + 5 + 360 * scale,
                bottom: peer.bottom,
            };
            let origin = DragOrigin::new(bounds, POINT::default());
            for distance in 1..=30 * scale {
                let mut proposal = origin.proposal(POINT {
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
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        for scale in [1, 2] {
            let peer = RECT {
                left: -400 * scale,
                top: 100 * scale,
                right: 0,
                bottom: 400 * scale,
            };
            for edge in [WMSZ_TOP, WMSZ_BOTTOM, WMSZ_TOPRIGHT, WMSZ_BOTTOMRIGHT] {
                let proposal = RECT {
                    left: 5,
                    top: 106 * scale,
                    right: 305 * scale,
                    bottom: 406 * scale,
                };
                let mut rect = proposal;
                resize(&mut rect, &proposal, edge, &[peer], 5, 14 * scale);
                assert_eq!((rect.left, rect.right), (proposal.left, proposal.right));
                if matches!(edge, WMSZ_TOP | WMSZ_TOPRIGHT) {
                    assert_eq!((rect.top, rect.bottom), (peer.top, proposal.bottom));
                } else {
                    assert_eq!((rect.top, rect.bottom), (proposal.top, peer.bottom));
                }
            }
            for edge in [WMSZ_LEFT, WMSZ_RIGHT, WMSZ_BOTTOMLEFT, WMSZ_BOTTOMRIGHT] {
                let proposal = RECT {
                    left: -394 * scale,
                    top: peer.bottom + 5,
                    right: 6 * scale,
                    bottom: 700 * scale,
                };
                let mut rect = proposal;
                resize(&mut rect, &proposal, edge, &[peer], 5, 14 * scale);
                assert_eq!((rect.top, rect.bottom), (proposal.top, proposal.bottom));
                if matches!(edge, WMSZ_LEFT | WMSZ_BOTTOMLEFT) {
                    assert_eq!((rect.left, rect.right), (peer.left, proposal.right));
                } else {
                    assert_eq!((rect.left, rect.right), (proposal.left, peer.right));
                }
            }
        }
    }

    #[test]
    fn resize_uses_raw_proposal_for_capture_and_releases_beyond_threshold() {
        use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_BOTTOM;
        let peer = RECT {
            left: 0,
            top: 0,
            right: 300,
            bottom: 300,
        };
        for (bottom, expected) in [(309, 300), (315, 310)] {
            let proposal = RECT {
                left: 305,
                top: 0,
                right: 605,
                bottom,
            };
            let mut grid_snapped = RECT {
                bottom: 310,
                ..proposal
            };
            resize(&mut grid_snapped, &proposal, WMSZ_BOTTOM, &[peer], 5, 14);
            assert_eq!(grid_snapped.bottom, expected);
        }
        let proposal = RECT {
            left: 900,
            top: 0,
            right: 1200,
            bottom: 309,
        };
        let mut rect = proposal;
        resize(&mut rect, &proposal, WMSZ_BOTTOM, &[peer], 5, 14);
        assert_eq!(rect.bottom, 309, "distant panels must not attract resizing");
        let close = RECT {
            bottom: 305,
            ..peer
        };
        let proposal = RECT {
            left: 305,
            top: 0,
            right: 605,
            bottom: 307,
        };
        let mut rect = proposal;
        resize(&mut rect, &proposal, WMSZ_BOTTOM, &[peer, close], 5, 14);
        assert_eq!(rect.bottom, 305, "nearest edge wins");
    }

    #[test]
    fn slow_drag_can_escape_the_top_edge_without_accumulating_snap_feedback() {
        use windows_sys::Win32::Foundation::POINT;
        let origin = DragOrigin::new(
            RECT {
                left: 100,
                top: 12,
                right: 400,
                bottom: 312,
            },
            POINT { x: 150, y: 24 },
        );
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let mut result = RECT::default();
        for dy in 1..=100 {
            result = origin.proposal(POINT { x: 150, y: 24 + dy });
            snap(&mut result, &[], Some(&work), 12, 14);
        }
        assert_eq!((result.left, result.top, result.bottom), (100, 112, 412));
    }
    #[test]
    fn adjacent_panes_keep_gap_align_and_preserve_size() {
        let peer = RECT {
            left: -400,
            top: 100,
            right: 0,
            bottom: 400,
        };
        let mut rect = RECT {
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
        let mut far = RECT {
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
        let work = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        for (left, top, expected) in [(-1915, 5, (-1908, 12)), (-310, 735, (-312, 728))] {
            let mut rect = RECT {
                left,
                top,
                right: left + 300,
                bottom: top + 300,
            };
            snap(&mut rect, &[], Some(&work), 12, 14);
            assert_eq!((rect.left, rect.top), expected);
            assert_eq!((rect.right - rect.left, rect.bottom - rect.top), (300, 300));
        }
        let mut far = RECT {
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
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let peer = RECT {
            left: 20,
            top: 0,
            right: 320,
            bottom: 100,
        };
        let mut rect = RECT {
            left: 22,
            top: 114,
            right: 322,
            bottom: 414,
        };
        snap(&mut rect, &[peer], Some(&work), 12, 14);
        assert_eq!((rect.left, rect.top), (20, 112));
    }
}

#[cfg(test)]
mod distance_tests {
    use super::*;
    #[test]
    fn gap_persists_without_changing_capture_threshold() {
        let _sta = crate::pane::test_support::apartment();
        struct Restore(u32);
        impl Drop for Restore {
            fn drop(&mut self) { GAP.store(self.0, std::sync::atomic::Ordering::Relaxed); }
        }
        let _restore = Restore(gap());
        let store = luciddesk_storage::WorkspaceStore::open_in_memory().unwrap();
        load_gap(&store).unwrap();
        assert_eq!(gap(), DEFAULT_GAP);
        for value in [0, 4, 14, MAX_GAP] {
            save_gap(&store, value).unwrap();
            GAP.store(99, std::sync::atomic::Ordering::Relaxed);
            load_gap(&store).unwrap();
            assert_eq!(gap(), value);
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let limit = threshold(scale);
                assert_eq!(limit, (14.0 * scale).round() as i32);
                let work = RECT { left: -1000, top: 0, right: 1000, bottom: 1000 };
                for delta in [limit, limit + 1] {
                    let mut rect = RECT { left: 200, right: 400, top: gap_px() + delta, bottom: gap_px() + delta + 100 };
                    snap(&mut rect, &[], Some(&work), gap_px(), limit);
                    assert_eq!(rect.top, if delta <= limit { gap_px() } else { gap_px() + delta });
                    let peer = RECT { left: 0, top: 0, right: 100, bottom: 100 };
                    let mut adjacent = RECT { left: peer.right + gap_px() + delta, top: 0,
                        right: peer.right + gap_px() + delta + 100, bottom: 100 };
                    snap(&mut adjacent, &[peer], None, gap_px(), limit);
                    assert_eq!(adjacent.left - peer.right, gap_px() + if delta <= limit { 0 } else { delta });
                    let proposal = RECT { left: 100 + gap_px(), top: delta, right: 200 + gap_px(), bottom: 100 };
                    let mut resized = proposal;
                    resize(&mut resized, &proposal, windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_TOP, &[peer], gap_px(), limit);
                    assert_eq!(resized.top, if delta <= limit { 0 } else { delta });
                }
            }
        }
        assert!(save_gap(&store, MAX_GAP + 1).is_err());
        assert_eq!(read_gap(&store).unwrap(), MAX_GAP);
        for invalid in ["bad", "-1", "65"] {
            store.save_preference("pane_snap_gap", invalid).unwrap();
            load_gap(&store).unwrap();
            assert_eq!(gap(), DEFAULT_GAP);
        }
    }
}
