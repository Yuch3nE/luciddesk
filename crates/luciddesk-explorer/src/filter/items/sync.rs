//! One reconciliation pass for filtering, temporary preview and final recovery.
//! Only verified visibility (or confirmed deletion) retires a recovery PIDL.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::filter) enum Goal {
    Filter,
    Preview,
    Restore,
}

struct Layout {
    mode: LayoutMode,
    sort: Vec<SORTCOLUMN>,
}

impl Layout {
    fn read(view: &mut impl View, needed: bool) -> Self {
        let mode = if needed {
            view.layout_mode()
        } else {
            LayoutMode::Unknown
        };
        let sort = if mode == LayoutMode::Automatic {
            view.sort_columns()
        } else {
            Vec::new()
        };
        Self { mode, sort }
    }

    fn unchanged(&self, view: &mut impl View) -> bool {
        self.mode == view.layout_mode()
            && (self.mode != LayoutMode::Automatic || self.sort == view.sort_columns())
    }
}

#[derive(Default)]
struct Release {
    names: Vec<String>,
    // Rows that were absent from the initial snapshot and observed after AddObject.
    added: HashSet<String>,
    positions: Option<Vec<Item>>,
    visible: bool,
}

// The journal stays on Membership, never in a continuation. Dropping a batch
// on owner exit loses only its plan, even if a Shell write already took effect.
pub(in crate::filter) struct Batch {
    goal: Goal,
    layout: Layout,
    current: Vec<Item>,
    step: Step,
}

enum Step {
    Reveal(Additions),
    Hide {
        remaining: Vec<Item>,
        removed: Vec<String>,
    },
}

#[derive(Default)]
struct Additions {
    names: Vec<String>,
    initial: BTreeSet<String>,
    next: usize,
    attempted: bool,
    missing: HashSet<String>,
    failure: Option<ApplyError>,
}

type Progress = std::result::Result<Option<Box<Batch>>, ApplyError>;

impl Membership {
    #[cfg(test)]
    pub(super) fn apply_view(
        &mut self,
        view: &mut impl View,
        paused: bool,
        before_write: impl FnMut(),
    ) -> std::result::Result<(), ApplyError> {
        let goal = if paused { Goal::Preview } else { Goal::Filter };
        self.advance(view, goal, None, before_write, || false)
            .map(|_| ())
    }

    #[cfg(test)]
    pub(super) fn restore_view(
        &mut self,
        view: &mut impl View,
    ) -> std::result::Result<(), ApplyError> {
        self.advance(view, Goal::Restore, None, || {}, || false)
            .map(|_| ())
    }

    // Reuse identities for the immediate recovery scan, not for a paint.
    // Unissued rows still belong to Explorer and require no re-addition.
    pub(in crate::filter) fn cancel_batch(&mut self, batch: &Batch) {
        let remaining = match &batch.step {
            Step::Hide { remaining, .. } => remaining.as_slice(),
            Step::Reveal(_) => &[],
        };
        self.clean_view = batch
            .current
            .iter()
            .chain(remaining)
            .filter(|row| !self.recovery.hidden.contains_key(&row.name))
            .map(row_revision)
            .collect::<Result<_>>()
            .ok();
    }

    pub(in crate::filter) fn run_slice(
        &mut self,
        hwnd: windows_sys::Win32::Foundation::HWND,
        folder: &IFolderView2,
        objects: &IShellFolderView,
        goal: Goal,
        pending: Option<Box<Batch>>,
        before_write: impl FnMut(),
    ) -> Progress {
        let clean = self.clean_view.take();
        let mut view = ShellView {
            hwnd,
            folder,
            objects,
            clean: if goal == Goal::Restore {
                clean.as_deref().unwrap_or_default()
            } else {
                &[]
            },
        };
        let started = std::time::Instant::now();
        let result = self.advance(&mut view, goal, pending, before_write, || {
            // Allow longer runs when idle: every trip through the Shell message
            // loop may relayout the whole desktop. Also yield for synchronous
            // messages, e.g. from the UI thread creating desktop-owned panes.
            use windows_sys::Win32::UI::WindowsAndMessaging::{GetQueueStatus, QS_INPUT, QS_SENDMESSAGE};
            let elapsed = started.elapsed();
            elapsed >= std::time::Duration::from_millis(32)
                || (elapsed >= std::time::Duration::from_millis(5)
                    && unsafe { GetQueueStatus(QS_INPUT | QS_SENDMESSAGE) >> 16 != 0 })
        });
        if goal == Goal::Restore && !matches!(result, Ok(None)) {
            self.clean_view = clean;
        }
        result
    }

    fn begin(&mut self, view: &mut impl View, goal: Goal) -> Progress {
        self.clean_view = None;
        if goal == Goal::Restore {
            self.target.desired.clear();
            self.target.desktop_drops.clear();
        }
        if goal != Goal::Filter {
            self.target.origins = None;
        }
        let managed_layout = self.has_baseline() || self.recovery.manual_restore_slots.is_some();
        if self.target.desired.is_empty()
            && self.recovery.hidden.is_empty()
            && !managed_layout
            && self.target.desktop_drops.is_empty()
            && self.layout.pending_sort.is_none()
        {
            return Ok(None);
        }

        let restoring = goal == Goal::Restore;
        let filtering = goal == Goal::Filter;
        let layout = Layout::read(
            view,
            !restoring || managed_layout || self.layout.pending_sort.is_some(),
        );
        if let Some(size) = self.layout.manual_icon_size
            && layout.mode != LayoutMode::Manual(size)
        {
            // Explorer can resize desktop icons without a display-change message.
            self.display_changed();
        }
        self.layout.stale_snapshot = false;
        if filtering && let LayoutMode::Manual(size) = layout.mode {
            self.layout.manual_icon_size = Some(size);
        }
        // Recovery must work even if unrelated names or positions are unreadable.
        let current = if restoring {
            Vec::new()
        } else {
            let rows = view
                .snapshot(layout.sort.is_empty())
                .map_err(|error| ApplyError {
                    error,
                    before_write: true,
                    stage: Stage::Snapshot,
                })?;
            if !layout.unchanged(view) {
                return Err(ApplyError {
                    error: changed_snapshot(),
                    before_write: true,
                    stage: Stage::Snapshot,
                });
            }
            rows
        };
        if filtering && !self.has_baseline() && !self.target.desired.is_empty() {
            self.layout.baseline_order = current.iter().map(|row| row.name.clone()).collect();
            self.layout.baseline = current
                .iter()
                .filter_map(|row| Some((row.name.clone(), row.saved_position()?)))
                .collect();
            self.layout.automatic_order_changed = false;
        }
        if !filtering && matches!(layout.mode, LayoutMode::Manual(_)) {
            self.remember_manual_slots();
        }

        let adds = self.plan_additions(view, goal, &current)?;
        Ok(Some(Box::new(Batch {
            goal,
            layout,
            current,
            step: Step::Reveal(adds),
        })))
    }

    fn plan_additions(
        &self,
        view: &mut impl View,
        goal: Goal,
        current: &[Item],
    ) -> std::result::Result<Additions, ApplyError> {
        let names: Vec<_> = self
            .recovery
            .hidden
            .keys()
            .filter(|name| goal != Goal::Filter || !self.target.desired.contains(*name))
            .cloned()
            .collect();
        if names.is_empty() {
            return Ok(Additions::default());
        }
        let targets: Vec<_> = names
            .iter()
            .map(|name| &self.recovery.hidden[name])
            .collect();
        let restoring = goal == Goal::Restore;
        let initial = if restoring {
            view.present(&targets, &[])
                .map_err(|e| ApplyError::at(e, Stage::VerifyAdd))?
        } else {
            current.iter().map(|row| row.name.clone()).collect()
        };

        Ok(Additions {
            names,
            initial,
            ..Default::default()
        })
    }

    pub(super) fn advance(
        &mut self,
        view: &mut impl View,
        goal: Goal,
        pending: Option<Box<Batch>>,
        mut before_write: impl FnMut(),
        mut expired: impl FnMut() -> bool,
    ) -> Progress {
        let mut batch = match pending {
            Some(batch) => batch,
            None => match self.begin(view, goal)? {
                Some(batch) => batch,
                None => return Ok(None),
            },
        };
        debug_assert!(goal == batch.goal);
        if let Step::Reveal(adds) = &mut batch.step {
            // Manual views schedule their own placement as soon as we yield.
            // Keep AddObject and SelectAndPositionItems in one message turn so
            // Shell cannot start competing layout passes between additions.
            let can_yield = !matches!(batch.layout.mode, LayoutMode::Manual(_));
            while let Some(name) = adds.names.get(adds.next) {
                adds.next += 1;
                if adds.initial.contains(name) {
                    continue;
                }
                let item = &self.recovery.hidden[name];

                let result = match view.exists(&item.parsing_name) {
                    Ok(false) => {
                        adds.missing.insert(item.name.clone());
                        if can_yield && expired() {
                            return Ok(Some(batch));
                        }
                        continue;
                    }
                    Ok(true) => {
                        before_write();
                        adds.attempted = true;
                        view.add(item).map_err(|e| ApplyError::at(e, Stage::Add))
                    }
                    Err(e) => Err(ApplyError::at(e, Stage::Existence)),
                };
                if let Err(error) = result {
                    // On exit keep trying independent records, even after a failed write.
                    if goal != Goal::Restore {
                        return Err(error);
                    }
                    adds.failure.get_or_insert(error);
                }
                if can_yield && expired() {
                    return Ok(Some(batch));
                }
            }

            let mut release = self.verify_additions(
                view,
                goal,
                &batch.current,
                batch.layout.mode,
                std::mem::take(adds),
            )?;
            let filtering = goal == Goal::Filter;
            let current = &mut batch.current;
            let layout = &batch.layout;
            // Manual placement needs the original slots while the records are still alive.
            let mut warning = self
                .place(view, goal, layout, current, &release, &mut before_write)
                .err();
            // Trigger Explorer's asynchronous sort before the removal pass. Starting
            // it just before ACK can leave Items(VIEWORDER) transiently unreadable
            // for the next request. Removal by PIDL is independent of view order.
            if (release.visible || self.layout.pending_sort.is_some())
                && layout.mode == LayoutMode::Automatic
                && !layout.sort.is_empty()
                && layout.unchanged(view)
            {
                before_write();
                warning = self
                    .layout
                    .refresh_sort(view, &layout.sort, release.visible)
                    .err()
                    .or(warning);
            }
            for name in release.names {
                if let Some(item) = self.recovery.hidden.remove(&name)
                    && release.added.remove(&name)
                    && filtering
                {
                    // These are now known bystanders, including during immediate detach.
                    current.push(item);
                }
            }

            if let Some(error) = warning {
                if goal == Goal::Restore {
                    self.clear_layout();
                    return Err(ApplyError::at(error, Stage::Position));
                }
                view.layout_warning(error);
            }
            if !filtering {
                if goal == Goal::Restore {
                    self.clear_layout();
                }
                return Ok(None);
            }
            self.target.desktop_drops.clear();
            if let Some(slots) = &mut self.recovery.manual_restore_slots {
                slots.retain(|name, _| self.target.desired.contains(name));
            }
            let mut remaining: Vec<_> = current
                .extract_if(.., |row| self.target.desired.contains(&row.name))
                .collect();
            self.seed_origins(view, layout.mode, &mut remaining);
            batch.step = Step::Hide {
                remaining,
                removed: Vec::new(),
            };
        }
        let Step::Hide { remaining, removed } = &mut batch.step else {
            unreachable!()
        };
        // Use PIDLs, never indices from a previous message turn.
        while let Some(row) = remaining.pop() {
            before_write();
            // Record first: even a failing COM call may have changed the view.
            let name = row.name.clone();
            let mut row = row;
            if let Some(previous) = self.recovery.hidden.get(&name) {
                row.position = previous.position;
                row.position_known = previous.position_known;
            }
            // WM_DISPLAYCHANGE can arrive between two removal slices. Remaining
            // rows, like already hidden rows, still belong to the old snapshot.
            if self.layout.stale_snapshot {
                row.position_known = false;
            }
            if let Some(slots) = &mut self.recovery.manual_restore_slots
                && let Some(point) = row.saved_position()
            {
                row.position = *slots.entry(name.clone()).or_insert(point);
            }
            self.recovery.hidden.insert(name.clone(), row);
            view.remove(&self.recovery.hidden[&name])
                .map_err(|e| ApplyError::at(e, Stage::Remove))?;
            removed.push(name);
            if !remaining.is_empty() && expired() {
                return Ok(Some(batch));
            }
        }

        let current = &batch.current;
        if !removed.is_empty() {
            let targets: Vec<_> = removed
                .iter()
                .map(|name| &self.recovery.hidden[name])
                .collect();
            let observed = view
                .present(&targets, current)
                .map_err(|e| ApplyError::at(e, Stage::VerifyRemove))?;
            if !observed.is_empty() {
                return Err(ApplyError::at(changed_snapshot(), Stage::VerifyRemove));
            }
        }

        if let Some((exchange, names)) = self.target.origins.take()
            && batch.layout.unchanged(view)
        {
            // Publish only after verifying the removals. The application
            // consumes this result only after it sees the matching ACK.
            exchange.reply(names.iter().map(|name| {
                let point = self.recovery.hidden.get(name)?.saved_position()?;
                Some([point.x, point.y])
            }));
        }
        if self.target.desired.is_empty() {
            self.clear_layout();
        } else {
            // This prediction must match every live PIDL before authorizing paint.
            self.clean_view = current.iter().map(row_revision).collect::<Result<_>>().ok();
        }
        Ok(None)
    }

    // Apply hints only after the release plan has used the unmodified desktop
    // snapshot. Existing records reappearing after a refresh keep their slot.
    fn seed_origins(&mut self, view: &impl View, mode: LayoutMode, remaining: &mut [Item]) {
        let Some((exchange, names)) = &self.target.origins else { return; };
        let size = match mode {
            LayoutMode::Manual(size) if exchange.matches_size(size) => size,
            _ => {
                self.target.origins = None;
                return;
            }
        };
        if remaining.is_empty() { return; }
        let saved: HashMap<_, _> = names.iter().zip(exchange.points())
            .filter_map(|(name, point)| Some((name, point?))).collect();
        for row in remaining {
            if let Some(&[x, y]) = saved.get(&row.name)
                && !self.recovery.hidden.contains_key(&row.name)
                && view.contains_icon(POINT { x, y }, size)
            {
                row.position = POINT { x, y };
                row.position_known = true;
            }
        }
    }

    fn clear_layout(&mut self) {
        self.layout.manual_icon_size = None;
        self.layout.baseline.clear();
        self.layout.baseline_order.clear();
        self.layout.automatic_order_changed = false;
        self.recovery.manual_restore_slots = None;
    }

    fn verify_additions(
        &mut self,
        view: &mut impl View,
        goal: Goal,
        current: &[Item],
        mode: LayoutMode,
        adds: Additions,
    ) -> std::result::Result<Release, ApplyError> {
        let Additions {
            names,
            initial,
            attempted,
            missing,
            failure,
            ..
        } = adds;
        let targets: Vec<_> = names
            .iter()
            .map(|name| &self.recovery.hidden[name])
            .collect();
        let restoring = goal == Goal::Restore;
        let positions = if attempted && !restoring && matches!(mode, LayoutMode::Manual(_)) {
            view.release_layout(current, &targets).ok()
        } else {
            None
        };
        let observed = if !attempted {
            &initial
        } else if let Some(rows) = &positions {
            &rows.iter().map(|row| row.name.clone()).collect()
        } else {
            &view
                .present(&targets, current)
                .map_err(|e| ApplyError::at(e, Stage::VerifyAdd))?
        };
        let mut release = Release {
            names,
            positions,
            ..Default::default()
        };
        for name in &release.names {
            if observed.contains(name) {
                release.visible = true;
                if !initial.contains(name) {
                    release.added.insert(name.clone());
                }
            } else if !missing.contains(name) {
                if restoring {
                    self.recovery
                        .hidden
                        .retain(|name, _| !observed.contains(name) && !missing.contains(name));
                    return Err(failure
                        .unwrap_or_else(|| ApplyError::at(changed_snapshot(), Stage::VerifyAdd)));
                }
                if view
                    .exists(&self.recovery.hidden[name].parsing_name)
                    .map_err(|e| ApplyError::at(e, Stage::Existence))?
                {
                    return Err(ApplyError::at(changed_snapshot(), Stage::VerifyAdd));
                }
            }
        }
        Ok(release)
    }

    fn place(
        &mut self,
        view: &mut impl View,
        goal: Goal,
        layout: &Layout,
        current: &[Item],
        release: &Release,
        before_write: &mut impl FnMut(),
    ) -> Result<()> {
        let filtering = goal == Goal::Filter;
        let added = !release.added.is_empty();
        match layout.mode {
            LayoutMode::Unknown => return Ok(()),
            LayoutMode::Automatic
                if filtering
                    || !layout.sort.is_empty()
                    || self.layout.baseline.is_empty()
                    || self.recovery.manual_restore_slots.is_some()
                    || self.layout.automatic_order_changed =>
            {
                return Ok(());
            }
            LayoutMode::Manual(_) if !filtering && self.recovery.manual_restore_slots.is_none() => {
                return Ok(());
            }
            LayoutMode::Manual(_)
                if filtering
                    && release.names.is_empty()
                    && self.target.desktop_drops.is_empty() =>
            {
                return Ok(());
            }
            _ => {}
        }
        let rows = match &release.positions {
            Some(rows) => rows.as_slice(),
            None if goal == Goal::Restore || added => &view.snapshot(true)?,
            None => current,
        };
        let points = match layout.mode {
            LayoutMode::Manual(size) if filtering => {
                if !self.target.desktop_drops.is_empty() {
                    let names: HashSet<_> = rows.iter().map(|row| row.name.as_str()).collect();
                    if self
                        .target
                        .desktop_drops
                        .iter()
                        .flat_map(|drop| &drop.items)
                        .any(|item| names.contains(item.name.as_str()))
                    {
                        self.remember_manual_slots();
                    }
                }
                self.released_positions(rows, &release.names, size, |drop| {
                    view.drop_area(drop, size)
                })
            }
            LayoutMode::Manual(size) => self
                .recovery
                .manual_restore_slots
                .as_ref()
                .map_or_else(Vec::new, |slots| restore_free_slots(rows, slots, size)),
            LayoutMode::Automatic if self.needs_position_restore(rows, added) => {
                self.automatic_positions(rows)
            }
            _ => Vec::new(),
        };
        if !points.is_empty() && layout.unchanged(view) {
            before_write();
            view.position(&points)?;
        }
        Ok(())
    }
}
