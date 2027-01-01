//! Snap preferences and Win32 coordinate conversion. The core uses physical pixels.
pub use luciddesk_core::snap::AxisTargets;
use luciddesk_core::snap::{self as geometry, PointPx, RectPx, ResizeEdge};
use windows_sys::Win32::Foundation::{POINT, RECT};

pub const DEFAULT_GAP: u32 = 5;
pub const MAX_GAP: u32 = 64;
static GAP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(DEFAULT_GAP);

pub fn gap() -> u32 {
    GAP.load(std::sync::atomic::Ordering::Relaxed)
}
pub fn read_gap(store: &luciddesk_storage::WorkspaceStore) -> Result<u32, String> {
    Ok(store
        .preference("pane_snap_gap")
        .map_err(|e| e.to_string())?
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|value| *value <= MAX_GAP)
        .unwrap_or(DEFAULT_GAP))
}
pub fn load_gap(store: &luciddesk_storage::WorkspaceStore) -> Result<(), String> {
    GAP.store(read_gap(store)?, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}
pub fn save_gap(store: &luciddesk_storage::WorkspaceStore, value: u32) -> Result<(), String> {
    if value > MAX_GAP {
        return Err(format!("snap gap must be between 0 and {MAX_GAP}"));
    }
    store
        .save_preference("pane_snap_gap", &value.to_string())
        .map_err(|e| e.to_string())?;
    GAP.store(value, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}
pub fn gap_px() -> i32 {
    gap().cast_signed()
}
pub fn threshold(scale: f32) -> i32 {
    (14.0 * scale).round() as i32
}

pub(super) fn bounds(rect: RECT) -> RectPx {
    RectPx {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    }
}

fn native(rect: RectPx) -> RECT {
    RECT {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    }
}

fn point(value: POINT) -> PointPx {
    PointPx {
        x: value.x,
        y: value.y,
    }
}

pub(super) struct DragOrigin(geometry::DragOrigin);

impl DragOrigin {
    pub fn new(rect: RECT, pointer: POINT) -> Self {
        Self(geometry::DragOrigin::new(bounds(rect), point(pointer)))
    }

    pub fn proposal(&self, pointer: POINT) -> RECT {
        native(self.0.proposal(point(pointer)))
    }
}

pub(super) fn snap(
    rect: &mut RECT,
    peers: &[RectPx],
    work: Option<&RECT>,
    gap: i32,
    threshold: i32,
) {
    let mut target = bounds(*rect);
    let work = work.copied().map(bounds);
    geometry::snap(&mut target, peers, work.as_ref(), gap, threshold);
    *rect = native(target);
}

fn resize_edge(edge: u32) -> Option<ResizeEdge> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        WMSZ_BOTTOM, WMSZ_BOTTOMLEFT, WMSZ_BOTTOMRIGHT, WMSZ_LEFT, WMSZ_RIGHT, WMSZ_TOP,
        WMSZ_TOPLEFT, WMSZ_TOPRIGHT,
    };
    Some(match edge {
        WMSZ_TOPLEFT => ResizeEdge::TopLeft,
        WMSZ_TOPRIGHT => ResizeEdge::TopRight,
        WMSZ_BOTTOMLEFT => ResizeEdge::BottomLeft,
        WMSZ_BOTTOMRIGHT => ResizeEdge::BottomRight,
        WMSZ_LEFT => ResizeEdge::Left,
        WMSZ_RIGHT => ResizeEdge::Right,
        WMSZ_TOP => ResizeEdge::Top,
        WMSZ_BOTTOM => ResizeEdge::Bottom,
        _ => return None,
    })
}

pub(super) fn resize(
    rect: &mut RECT,
    proposal: &RECT,
    edge: u32,
    peers: &[RectPx],
    gap: i32,
    threshold: i32,
) {
    let Some(edge) = resize_edge(edge) else {
        return;
    };
    let mut target = bounds(*rect);
    geometry::resize(&mut target, &bounds(*proposal), edge, peers, gap, threshold);
    *rect = native(target);
}

#[cfg(test)]
pub(super) fn restore_gap_after_test() -> impl Drop {
    struct Restore(u32);
    impl Drop for Restore {
        fn drop(&mut self) {
            GAP.store(self.0, std::sync::atomic::Ordering::Relaxed);
        }
    }
    Restore(gap())
}

#[cfg(test)]
mod distance_tests {
    use super::*;
    #[test]
    fn native_resize_edges_and_drag_coordinates_round_trip() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        for (native, expected) in [
            (WMSZ_TOPLEFT, ResizeEdge::TopLeft),
            (WMSZ_TOPRIGHT, ResizeEdge::TopRight),
            (WMSZ_BOTTOMLEFT, ResizeEdge::BottomLeft),
            (WMSZ_BOTTOMRIGHT, ResizeEdge::BottomRight),
            (WMSZ_LEFT, ResizeEdge::Left),
            (WMSZ_RIGHT, ResizeEdge::Right),
            (WMSZ_TOP, ResizeEdge::Top),
            (WMSZ_BOTTOM, ResizeEdge::Bottom),
        ] {
            assert_eq!(resize_edge(native), Some(expected));
        }
        assert_eq!(resize_edge(0), None);
        let rect = RECT {
            left: -800,
            top: 100,
            right: -400,
            bottom: 400,
        };
        let origin = DragOrigin::new(rect, POINT { x: -500, y: 120 });
        let result = origin.proposal(POINT { x: -600, y: 220 });
        assert_eq!(
            bounds(result),
            RectPx {
                left: -900,
                top: 200,
                right: -500,
                bottom: 500
            }
        );
    }

    #[test]
    fn gap_persists_without_changing_capture_threshold() {
        let _sta = crate::pane::test_support::apartment();
        let _restore = restore_gap_after_test();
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
                let work = RECT {
                    left: -1000,
                    top: 0,
                    right: 1000,
                    bottom: 1000,
                };
                for delta in [limit, limit + 1] {
                    let mut rect = RECT {
                        left: 200,
                        right: 400,
                        top: gap_px() + delta,
                        bottom: gap_px() + delta + 100,
                    };
                    snap(&mut rect, &[], Some(&work), gap_px(), limit);
                    assert_eq!(
                        rect.top,
                        if delta <= limit {
                            gap_px()
                        } else {
                            gap_px() + delta
                        }
                    );
                    let peer = RECT {
                        left: 0,
                        top: 0,
                        right: 100,
                        bottom: 100,
                    };
                    let mut adjacent = RECT {
                        left: peer.right + gap_px() + delta,
                        top: 0,
                        right: peer.right + gap_px() + delta + 100,
                        bottom: 100,
                    };
                    snap(&mut adjacent, &[bounds(peer)], None, gap_px(), limit);
                    assert_eq!(
                        adjacent.left - peer.right,
                        gap_px() + if delta <= limit { 0 } else { delta }
                    );
                    let proposal = RECT {
                        left: 100 + gap_px(),
                        top: delta,
                        right: 200 + gap_px(),
                        bottom: 100,
                    };
                    let mut resized = proposal;
                    resize(
                        &mut resized,
                        &proposal,
                        windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_TOP,
                        &[bounds(peer)],
                        gap_px(),
                        limit,
                    );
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
