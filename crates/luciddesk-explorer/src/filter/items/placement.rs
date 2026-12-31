//! One delayed check for a manual placement. The membership transaction is
//! already complete, so this can only move verified rows, never re-add them.
use super::{Item, LayoutMode, Membership, ShellView, View, pidl_data, slots_separate, sync};
use std::{
    collections::{BTreeMap, HashMap},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::POINT,
        UI::Shell::{
            Common::ITEMIDLIST, IFolderView2, ILClone, IShellFolderView, SVSI_NOTAKEFOCUS,
        },
    },
    checked::Pidl,
    core::Result,
};

const CHECK_AFTER: Duration = Duration::from_millis(350);

struct Target {
    id: Pidl,
    temporary: Option<POINT>,
    baseline: Option<POINT>,
    to: POINT,
}

pub(super) struct Check {
    due: Instant,
    size: u32,
    metrics: Option<(i32, i32, u32)>,
    targets: Vec<Target>,
}

impl Check {
    pub(super) fn new(
        size: u32,
        metrics: Option<(i32, i32, u32)>,
        initial: &BTreeMap<String, POINT>,
        rows: &[Item],
        points: &[(*const ITEMIDLIST, POINT)],
    ) -> Result<Option<Self>> {
        let requested: HashMap<_, _> = points.iter().copied().collect();
        let mut targets = Vec::with_capacity(points.len());
        for row in rows {
            let Some(id) = &row.pidl else { continue };
            let Some(&to) = requested.get(&id.as_ptr()) else {
                continue;
            };
            // Only a return to a different, previously observed slot is
            // evidence of rollback. Never reclaim an unrelated new position.
            let temporary = row.saved_position().filter(|&p| p != to);
            let baseline = initial.get(&row.name).copied().filter(|&p| p != to);
            if temporary.is_none() && baseline.is_none() {
                continue;
            }
            targets.push(Target {
                // The release snapshot is dropped before the timer runs.
                id: unsafe { Pidl::new(ILClone(id.as_ptr()))? },
                temporary,
                baseline,
                to,
            });
        }
        Ok((!targets.is_empty()).then(|| Self {
            due: Instant::now() + CHECK_AFTER,
            size,
            metrics,
            targets,
        }))
    }
}

impl Membership {
    pub(in crate::filter) fn position_deadline(&self) -> Option<Instant> {
        self.placement.as_ref().map(|check| check.due)
    }

    pub(in crate::filter) fn cancel_position(&mut self) -> bool {
        self.placement.take().is_some()
    }

    pub(in crate::filter) fn verify_position(
        &mut self,
        hwnd: windows_sys::Win32::Foundation::HWND,
        folder: &IFolderView2,
        objects: &IShellFolderView,
    ) -> Result<()> {
        let Some(check) = self.placement.take_if(|check| Instant::now() >= check.due) else {
            return Ok(());
        };

        // The common path reads just the returned PIDLs, without names.
        let mut rolled_back = HashMap::new();
        for target in &check.targets {
            if let Ok(at) = unsafe { folder.GetItemPosition(target.id.as_ptr()) }
                && (target.temporary == Some(at) || target.baseline == Some(at))
            {
                rolled_back.insert(target.id.as_bytes()?, (at, target.to));
            }
        }
        if rolled_back.is_empty() {
            return Ok(());
        }

        let mut view = ShellView {
            hwnd,
            folder,
            objects,
            clean: &[],
        };
        let rows = sync::read_layout(|| view.release_layout(&[], &[]))?;
        if view.layout_mode() != LayoutMode::Manual(check.size)
            || check
                .metrics
                .is_some_and(|old| view.manual_metrics() != Some(old))
        {
            return Ok(());
        }

        // Recheck the exact identity, current position and bystanders together.
        // A deletion, rename, later move or occupied slot is a normal skip.
        let mut points = Vec::new();
        for row in &rows {
            if let Some(&(at, to)) = rolled_back.get(pidl_data(row)?)
                && row.saved_position() == Some(at)
                && view.contains_icon(to, check.size)
                && rows.iter().all(|other| {
                    std::ptr::eq(row, other) || slots_separate(other.position, to, check.size)
                })
            {
                points.push((row.pidl(), to));
            }
        }
        if !points.is_empty() {
            // A delayed move must preserve any selection made since the return.
            // This _SVSIF flag is missing from the Windows metadata.
            const SVSI_NOSTATECHANGE: u32 = 0x8000_0000;
            view.position_with_flags(
                &points,
                SVSI_NOSTATECHANGE | SVSI_NOTAKEFOCUS.0.cast_unsigned(),
            )?;
        }
        Ok(())
    }
}
