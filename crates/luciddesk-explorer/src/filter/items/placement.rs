//! A successful positioning call can still be undone by a later `DefView` layout.
//! Never hold the paint gate across these checks or retry the membership change.
use super::{
    Item, LayoutMode, Membership, ShellView, View, changed_snapshot, pidl_data, slots_separate,
    sync,
};
use std::{
    collections::{BTreeMap, HashMap},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::POINT,
        UI::Shell::{
            Common::ITEMIDLIST, IFolderView2, ILClone, IShellFolderView, IShellView2,
            SVSI_NOTAKEFOCUS, SVSI_POSITIONITEM,
        },
    },
    checked::Pidl,
    core::{Interface, Result},
};

// A first rollback can arrive after ~250 ms, followed by further layout passes
// through ~1.75 s. Only an observed mismatch pays for the settling interval.
const CHECK_AFTER: Duration = Duration::from_millis(350);
const SETTLE: Duration = Duration::from_millis(1550);
const CONFIRM_AFTER: Duration = Duration::from_millis(550);
// This _SVSIF flag is missing from the Windows metadata.
const SVSI_NOSTATECHANGE: u32 = 0x8000_0000;

enum Step {
    Observe,
    Correct,
    Confirm,
}

struct Target {
    id: Pidl,
    from: Option<POINT>,
    baseline: Option<POINT>,
    observed: Option<POINT>,
    to: POINT,
}

pub(super) struct Check {
    due: Instant,
    size: u32,
    metrics: Option<(i32, i32, u32)>,
    targets: Vec<Target>,
    step: Step,
}

impl Check {
    pub(super) fn new(
        size: u32,
        metrics: Option<(i32, i32, u32)>,
        baseline: &BTreeMap<String, POINT>,
        rows: &[Item],
        points: &[(*const ITEMIDLIST, POINT)],
    ) -> Result<Option<Self>> {
        let requested: HashMap<_, _> = points.iter().copied().collect();
        let mut targets = Vec::with_capacity(points.len());
        for row in rows {
            let Some(id) = &row.pidl else { continue };
            if let Some(&to) = requested.get(&id.as_ptr()) {
                // The release snapshot is about to go away. Own only the
                // PIDLs that actually received a position, on the same STA.
                targets.push(Target {
                    id: unsafe { Pidl::new(ILClone(id.as_ptr()))? },
                    from: row.saved_position(),
                    baseline: baseline.get(&row.name).copied(),
                    observed: None,
                    to,
                });
            }
        }
        Ok((!targets.is_empty()).then(|| Self {
            due: Instant::now() + CHECK_AFTER,
            size,
            metrics,
            targets,
            step: Step::Observe,
        }))
    }

    fn unchanged(&self, view: &mut ShellView<'_>) -> bool {
        view.layout_mode() == LayoutMode::Manual(self.size)
            && self
                .metrics
                .is_none_or(|metrics| view.manual_metrics() == Some(metrics))
    }

    fn advance(&mut self, view: &mut ShellView<'_>) -> Result<bool> {
        if Instant::now() < self.due {
            return Ok(false);
        }
        if !self.unchanged(view) {
            return Ok(true);
        }

        // The common path reads just the returned PIDLs, no parsing names.
        self.targets.retain_mut(|target| {
            let at = unsafe { view.folder.GetItemPosition(target.id.as_ptr()) }.ok();
            if matches!(self.step, Step::Observe) {
                target.observed = at;
            }
            at != Some(target.to)
        });
        if self.targets.is_empty() {
            return Ok(true);
        }
        match self.step {
            Step::Observe => {
                self.step = Step::Correct;
                self.due = Instant::now() + SETTLE;
            }
            Step::Correct | Step::Confirm => {
                if !self.resolve_mismatches(view)? {
                    return Ok(true);
                }
                self.step = Step::Confirm;
                self.due = Instant::now() + CONFIRM_AFTER;
            }
        }
        Ok(false)
    }

    // Return true only when a corrective write needs a final check. A missing
    // PIDL can mean the user already deleted or renamed a returned file.
    fn resolve_mismatches(&self, view: &mut ShellView<'_>) -> Result<bool> {
        let rows = sync::read_layout(|| view.release_layout(&[], &[]))?;
        if !self.unchanged(view) {
            return Ok(false);
        }
        let identities = rows
            .iter()
            .map(|row| Ok((pidl_data(row)?, row)))
            .collect::<Result<HashMap<_, _>>>()?;
        let mut pending = Vec::new();
        for target in &self.targets {
            if let Some(&row) = identities.get(target.id.as_bytes()?)
                && row.saved_position() != Some(target.to)
            {
                pending.push((target, row));
            }
        }
        if pending.is_empty() {
            return Ok(false);
        }
        if matches!(self.step, Step::Confirm) {
            return Err(changed_snapshot());
        }
        let specific: IShellView2 = view.folder.cast()?;
        let mut moved = false;
        for (target, row) in pending {
            let Some(at) = row.saved_position() else {
                continue;
            };
            if !stable_rollback(at, target.observed, target.from, target.baseline, target.to)
                || !view.contains_icon(target.to, self.size)
                || !rows.iter().all(|other| {
                    std::ptr::eq(row, other) || slots_separate(other.position, target.to, self.size)
                })
            {
                continue;
            }
            // A second bulk write can restart the same relayout. Leave the
            // current selection and focus alone when moving a single row.
            let flags = SVSI_POSITIONITEM.0.cast_unsigned()
                | SVSI_NOTAKEFOCUS.0.cast_unsigned()
                | SVSI_NOSTATECHANGE;
            unsafe {
                specific.SelectAndPositionItem(row.pidl(), flags, &raw const target.to)?;
            }
            moved = true;
        }
        if !moved {
            return Err(changed_snapshot());
        }
        Ok(true)
    }
}

// After a successful correction followed by a restart, the session can
// already start at the destination. Shell's older persisted slot is then
// visible only after its first layout pass. Require the same position on both
// delayed reads. Input and display changes cancel the check independently.
fn stable_rollback(
    at: POINT,
    observed: Option<POINT>,
    temporary: Option<POINT>,
    baseline: Option<POINT>,
    destination: POINT,
) -> bool {
    observed == Some(at)
        && (temporary == Some(at) || baseline == Some(at) || baseline == Some(destination))
}

impl Membership {
    pub(in crate::filter) fn position_deadline(&self) -> Option<Instant> {
        self.placement.as_ref().map(|check| check.due)
    }

    pub(in crate::filter) fn cancel_position(&mut self) {
        self.placement = None;
    }

    pub(in crate::filter) fn verify_position(
        &mut self,
        hwnd: windows_sys::Win32::Foundation::HWND,
        folder: &IFolderView2,
        objects: &IShellFolderView,
    ) -> Result<()> {
        let Some(mut check) = self.placement.take() else {
            return Ok(());
        };
        let mut view = ShellView {
            hwnd,
            folder,
            objects,
            clean: &[],
        };
        if !check.advance(&mut view)? {
            self.placement = Some(check);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{POINT, stable_rollback};

    #[test]
    fn a_restart_can_reveal_an_older_slot_only_after_the_first_layout_pass() {
        let requested = POINT { x: 700, y: 400 };
        let old = POINT { x: 300, y: 200 };
        let temporary = POINT { x: 50, y: 50 };
        let later = POINT { x: 500, y: 500 };
        let eligible = |at, observed, baseline| {
            stable_rollback(at, observed, Some(temporary), Some(baseline), requested)
        };
        assert!(eligible(old, Some(old), old));
        assert!(eligible(old, Some(old), requested));
        assert!(eligible(temporary, Some(temporary), old));
        assert!(!eligible(later, Some(old), requested));
        assert!(!eligible(later, Some(later), old));
        assert!(!eligible(old, None, requested));
    }
}
