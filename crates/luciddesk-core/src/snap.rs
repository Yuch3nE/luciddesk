//! Physical-pixel geometry used by interactive moves, sizing and explicit placement.
//! Callers supply the work area, peer bounds, gap and capture distance in the same units.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointPx {
    pub x: i32,
    pub y: i32,
}

/// Signed screen coordinates, including monitors above or left of the origin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RectPx {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeEdge {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Integer-pixel origins shared by proximity snapping and explicit CLI placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AxisTargets {
    pub before: i64,
    pub after: i64,
    pub start: i64,
    pub center: i64,
    pub end: i64,
}

impl AxisTargets {
    #[must_use]
    pub fn new(start: i32, end: i32, extent: i32, gap: i32) -> Self {
        Span::new(start, end).targets(i64::from(extent), i64::from(gap))
    }
}

// Two valid desktop coordinates can be more than i32::MAX pixels apart.
// Widen before subtracting, then constrain both translated edges together.
#[derive(Clone, Copy)]
struct Span {
    start: i64,
    end: i64,
}

impl Span {
    fn new(start: i32, end: i32) -> Self {
        Self {
            start: i64::from(start),
            end: i64::from(end),
        }
    }

    fn x(r: &RectPx) -> Self {
        Self::new(r.left, r.right)
    }
    fn y(r: &RectPx) -> Self {
        Self::new(r.top, r.bottom)
    }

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

    #[allow(
        clippy::cast_possible_truncation,
        reason = "Clamp the translation to both signed edges before narrowing."
    )]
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
            if !cross.overlaps(across, gap + threshold) {
                continue;
            }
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
#[derive(Clone, Copy, Debug)]
pub struct DragOrigin {
    bounds: RectPx,
    pointer: PointPx,
}
impl DragOrigin {
    #[must_use]
    pub fn new(bounds: RectPx, pointer: PointPx) -> Self {
        Self { bounds, pointer }
    }

    #[must_use]
    pub fn proposal(&self, pointer: PointPx) -> RectPx {
        let dx = i64::from(pointer.x) - i64::from(self.pointer.x);
        let dy = i64::from(pointer.y) - i64::from(self.pointer.y);
        let (left, right) = Span::x(&self.bounds).shifted(dx);
        let (top, bottom) = Span::y(&self.bounds).shifted(dy);
        RectPx {
            left,
            top,
            right,
            bottom,
        }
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
        Self {
            threshold,
            best: None,
        }
    }

    fn consider(&mut self, delta: i64) {
        let distance = delta.abs();
        if distance <= self.threshold && self.best.is_none_or(|old| distance < old.abs()) {
            self.best = Some(delta);
        }
    }

    fn target(value: i32, threshold: i64, targets: impl Iterator<Item = i32>) -> Option<i32> {
        targets
            .min_by_key(|target| target.abs_diff(value))
            .filter(|target| i64::from(target.abs_diff(value)) <= threshold)
    }

    fn pair(&mut self, first: i64, second: i64) {
        self.consider(first);
        self.consider(second);
    }
}

/// Translate the entire rectangle to the nearest eligible targets.
/// The horizontal snap determines which peers are in range for vertical snapping.
pub fn snap(rect: &mut RectPx, peers: &[RectPx], work: Option<&RectPx>, gap: i32, threshold: i32) {
    let (gap, threshold) = (i64::from(gap), i64::from(threshold));
    (rect.left, rect.right) = Span::x(rect).snapped(
        Span::y(rect),
        peers.iter().map(|p| (Span::x(p), Span::y(p))),
        work.map(Span::x),
        gap,
        threshold,
    );
    (rect.top, rect.bottom) = Span::y(rect).snapped(
        Span::x(rect),
        peers.iter().map(|p| (Span::y(p), Span::x(p))),
        work.map(Span::y),
        gap,
        threshold,
    );
}

/// Resize only the dragged edges. Peer alignment overrides grid snapping, but
/// capture distance always comes from the original unsnapped sizing proposal.
pub fn resize(
    rect: &mut RectPx,
    proposal: &RectPx,
    edge: ResizeEdge,
    peers: &[RectPx],
    gap: i32,
    threshold: i32,
) {
    let left = matches!(
        edge,
        ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft
    );
    let right = matches!(
        edge,
        ResizeEdge::Right | ResizeEdge::TopRight | ResizeEdge::BottomRight
    );
    let top = matches!(
        edge,
        ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight
    );
    let bottom = matches!(
        edge,
        ResizeEdge::Bottom | ResizeEdge::BottomLeft | ResizeEdge::BottomRight
    );
    let threshold = i64::from(threshold);
    let margin = i64::from(gap) + threshold;
    let (x, y) = (Span::x(proposal), Span::y(proposal));
    let beside =
        |peer: &&RectPx| x.adjacent(Span::x(peer), margin) && y.overlaps(Span::y(peer), threshold);
    let stacked =
        |peer: &&RectPx| y.adjacent(Span::y(peer), margin) && x.overlaps(Span::x(peer), threshold);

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
mod tests;
