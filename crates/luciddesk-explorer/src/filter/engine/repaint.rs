//! Narrow only the full invalidations caused by a small item return.
//! Explorer may sort asynchronously and invalidate again when it resumes redraw.
use super::*;
use std::{
    collections::HashMap,
    ptr::null,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{GetUpdateRect, InvalidateRect, ValidateRect},
};

pub(super) const RETRY: usize = MAGIC + 2;
const LIFETIME: Duration = Duration::from_millis(600);
const SORT_WAIT: Duration = Duration::from_millis(150);
type Bounds = [i32; 4];
type Slots = HashMap<Vec<u8>, Bounds>;

pub(super) struct ReturnPaint {
    client: Bounds,
    before: Slots,
    added: Vec<Vec<u8>>,
    started: Instant,
    trigger: Trigger,
    previous: Vec<Bounds>,
}

#[derive(PartialEq, Eq)]
enum Trigger {
    Add,
    Waiting,
    ShellUpdate,
    Resume,
}

fn bounds(r: RECT) -> Bounds {
    [r.left, r.top, r.right, r.bottom]
}

fn client(hwnd: HWND) -> Option<Bounds> {
    let mut rect = RECT::default();
    (unsafe { GetClientRect(hwnd, &raw mut rect) } != 0).then_some(bounds(rect))
}

fn pending(hwnd: HWND) -> Option<Bounds> {
    let mut dirty = RECT::default();
    (unsafe { GetUpdateRect(hwnd, &raw mut dirty, 0) } != 0).then_some(bounds(dirty))
}

pub(super) fn fully_invalid(hwnd: HWND) -> bool {
    pending(hwnd).is_some_and(|area| Some(area) == client(hwnd))
}

fn count(hwnd: HWND) -> usize {
    unsafe { SendMessageW(hwnd, LVM_GETITEMCOUNT, 0, 0) as usize }
}

fn slots(hwnd: HWND, folder: &IFolderView2, n: usize) -> Option<Slots> {
    if unsafe { folder.ItemCount(SVGIO_ALLVIEW).ok()? } as usize != n {
        return None;
    }
    let mut rows = Slots::with_capacity(n);
    for index in 0..n {
        let id = items::view_id(folder, index as i32)?;
        let mut rect = RECT::default(); // LVIR_BOUNDS includes the label.
        if unsafe { SendMessageW(hwnd, LVM_GETITEMRECT, index, (&raw mut rect) as isize) } == 0
            || rect.left >= rect.right
            || rect.top >= rect.bottom
            || rows.insert(id, bounds(rect)).is_some()
        {
            return None;
        }
    }
    (count(hwnd) == n).then_some(rows)
}

fn damage(before: &Slots, now: &Slots, added: &[Vec<u8>]) -> Option<Vec<Bounds>> {
    if now.len() != before.len() + added.len() {
        return None;
    }
    let mut dirty = Vec::new();
    for (index, id) in added.iter().enumerate() {
        if before.contains_key(id) || added[..index].contains(id) {
            return None;
        }
        dirty.push(*now.get(id)?);
    }
    for (id, old) in before {
        let new = now.get(id)?;
        if new != old {
            dirty.extend([*old, *new]);
        }
    }
    Some(dirty)
}

// Bound the number of GDI calls for a large shift in automatic arrangement.
fn coalesce(mut dirty: Vec<Bounds>) -> Vec<Bounds> {
    if dirty.len() > 256 {
        return dirty
            .into_iter()
            .reduce(|[l, t, r, b], [x, y, z, w]| [l.min(x), t.min(y), r.max(z), b.max(w)])
            .into_iter()
            .collect();
    }
    dirty.sort_unstable();
    dirty.dedup();
    dirty
}

impl ReturnPaint {
    pub(super) fn capture(
        hwnd: HWND,
        folder: &IFolderView2,
        membership: &items::Membership,
    ) -> Option<Self> {
        let added = membership.return_ids()?;
        let n = count(hwnd);
        // Bound the extra reads on the Explorer STA. Bulk transactions
        // continue to use the normal redraw gate.
        if n > 2048 {
            return None;
        }
        let client = client(hwnd)?;
        // Preserve selection/drag damage on either side of reentrant Shell reads.
        let prior = pending(hwnd);
        if prior == Some(client) {
            return None;
        }
        let before = slots(hwnd, folder, n)?;
        let current = pending(hwnd);
        if current == Some(client) {
            return None;
        }
        Some(Self {
            client,
            before,
            added,
            started: Instant::now(),
            trigger: Trigger::Add,
            previous: prior.into_iter().chain(current).collect(),
        })
    }

    fn preserve_pending(&mut self, hwnd: HWND) -> bool {
        if let Some(area) = pending(hwnd) {
            if area == self.client {
                return false;
            }
            self.previous.push(area);
        }
        true
    }

    fn localize(&mut self, hwnd: HWND, folder: &IFolderView2) -> Option<()> {
        if !fully_invalid(hwnd) {
            return None;
        }
        let n = self.before.len() + self.added.len();
        if count(hwnd) != n {
            return None;
        }
        let mut paused = false;
        let _gate = MembershipRedraw::new(hwnd, &mut paused, false);
        let now = slots(hwnd, folder, n)?;
        let mut dirty = damage(&self.before, &now, &self.added)?;
        // Include transient positions from the previous frame if sorting moved them.
        dirty.append(&mut self.previous);
        self.previous = coalesce(dirty);
        if client(hwnd)? != self.client {
            return None;
        }
        // Keep the original dirty area if any of the membership/layout checks failed.
        unsafe {
            if ValidateRect(hwnd, null()) == 0 {
                return None;
            }
            for &[left, top, right, bottom] in &self.previous {
                // Include the list view's selection and shadow margins.
                let rect = RECT {
                    left: left.saturating_sub(16),
                    top: top.saturating_sub(16),
                    right: right.saturating_add(16),
                    bottom: bottom.saturating_add(16),
                };
                if InvalidateRect(hwnd, &rect, 1) == 0 {
                    InvalidateRect(hwnd, null(), 1);
                    return None;
                }
            }
        }
        Some(())
    }
}

impl State {
    pub(super) fn return_message(&mut self, msg: u32, wp: usize) -> bool {
        let hwnd = self.hwnd;
        if msg == WM_TIMER && wp == RETRY {
            unsafe {
                // A timer message may have been queued before a successful paint.
                if KillTimer(hwnd, RETRY) != 0 {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            return true;
        }
        let Some(paint) = self.return_paint.as_mut() else {
            return false;
        };
        if self.phase != Phase::Active
            // A deferred return can spend several turns behind its own paint
            // gate. Keep observing invalidating input during that interval.
            || (self.redraw_paused && self.running.is_none())
            || paint.started.elapsed() > LIFETIME
            || matches!(
                msg,
                WM_SIZE
                    | WM_DISPLAYCHANGE
                    | WM_SETTINGCHANGE
                    | WM_THEMECHANGED
                    | WM_DPICHANGED
                    | WM_KEYDOWN
                    | WM_LBUTTONDOWN
                    | WM_RBUTTONDOWN
                    | LVM_SORTITEMS
                    | LVM_SORTITEMSEX
            )
        {
            self.return_paint = None;
            return false;
        }
        match msg {
            WM_SETREDRAW if wp == 0 => {
                if paint.trigger == Trigger::Waiting && !paint.preserve_pending(hwnd) {
                    self.return_paint = None;
                } else {
                    paint.trigger = Trigger::ShellUpdate;
                }
            }
            WM_SETREDRAW if paint.trigger == Trigger::ShellUpdate => {
                // Forward both native messages unchanged. Only their own new
                // invalidation may be narrowed on the following paint.
                if !paint.preserve_pending(hwnd) {
                    self.return_paint = None;
                } else {
                    paint.trigger = Trigger::Resume;
                }
            }
            WM_PAINT => {
                // SetSortColumns can temporarily expose an empty list. Never
                // paint that intermediate frame; bound the wait if sorting stalls.
                if paint.trigger != Trigger::Waiting
                    && !paint.before.is_empty()
                    && count(hwnd) == 0
                    && paint.started.elapsed() < SORT_WAIT
                    && unsafe { SetTimer(hwnd, RETRY, 30, None) } != 0
                {
                    unsafe {
                        ValidateRect(hwnd, null());
                    }
                    return true;
                }
                unsafe {
                    KillTimer(hwnd, RETRY);
                }
                if paint.trigger == Trigger::Waiting
                    || paint.localize(hwnd, &self.folder).is_none()
                    || paint.trigger == Trigger::Resume
                {
                    self.return_paint = None;
                } else {
                    paint.trigger = Trigger::Waiting;
                }
            }
            _ => {}
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Bounds = [0, 0, 75, 60];
    const B: Bounds = [75, 0, 150, 60];
    const C: Bounds = [150, 0, 225, 60];

    #[test]
    fn returning_one_icon_keeps_stationary_rows_clean() {
        let before = Slots::from([(vec![1], A), (vec![2], B)]);
        let after = Slots::from([(vec![3], C), (vec![2], B), (vec![1], A)]);
        assert_eq!(damage(&before, &after, &[vec![3]]), Some(vec![C]));
    }

    #[test]
    fn a_sort_repaints_the_old_and_new_slots() {
        let before = Slots::from([(vec![1], A), (vec![2], B)]);
        let after = Slots::from([(vec![1], A), (vec![2], C), (vec![3], B)]);
        assert_eq!(
            coalesce(damage(&before, &after, &[vec![3]]).unwrap()),
            [B, C]
        );
    }

    #[test]
    fn a_mismatched_view_never_loses_its_invalidation() {
        let before = Slots::from([(vec![1], A)]);
        let added = [vec![2]];
        assert!(damage(&before, &Slots::new(), &added).is_none());
        assert!(damage(&before, &Slots::from([(vec![1], A), (vec![3], B)]), &added).is_none());
        assert!(damage(&before, &Slots::from([(vec![3], A), (vec![2], B)]), &added).is_none());
    }

    #[test]
    fn duplicate_return_ids_cannot_mask_a_new_row() {
        let after = Slots::from([(vec![1], A), (vec![2], B)]);
        assert!(damage(&Slots::new(), &after, &[vec![1], vec![1]]).is_none());
    }

    #[test]
    fn a_large_shift_has_one_bounded_repaint() {
        let mut dirty = vec![B; 1000];
        dirty.extend([C, A]);
        assert_eq!(coalesce(dirty), [[0, 0, 225, 60]]);
    }
}
