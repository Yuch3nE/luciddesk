//! One reconciliation pass for filtering, temporary preview and final recovery.
//! Only verified visibility (or confirmed deletion) retires a recovery PIDL.
use super::*;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::filter) enum Goal {
    Filter,
    Preview,
    Restore,
}

struct Layout {
    mode: LayoutMode,
    metrics: Option<(i32, i32, u32)>,
    sort: Vec<SORTCOLUMN>,
}

impl Layout {
    fn read(view: &mut impl View, needed: bool) -> Self {
        let mode = if needed {
            view.layout_mode()
        } else {
            LayoutMode::Unmanaged
        };
        let sort = if mode == LayoutMode::Automatic {
            view.sort_columns()
        } else {
            Vec::new()
        };
        let metrics = if matches!(mode, LayoutMode::Manual(_)) { view.manual_metrics() } else { None };
        Self { mode, metrics, sort }
    }

    fn unchanged(&self, view: &mut impl View) -> bool {
        self.mode == view.layout_mode()
            && self.metrics.is_none_or(|metrics| view.manual_metrics() == Some(metrics))
            && (self.mode != LayoutMode::Automatic || self.sort == view.sort_columns())
    }
}

#[derive(Default)]
struct Release {
    names: Vec<String>,
    // Rows that were absent from the initial snapshot and observed after AddObject.
    added: HashSet<String>,
    positions: Option<Result<Vec<Item>>>,
    visible: bool,
}

// The journal stays on Membership, never in a continuation. Dropping a batch
// on owner exit loses only its plan, even if a Shell write already took effect.
pub(in crate::filter) enum Batch {
    Discover { names: Vec<String>, due: Instant, attempt: usize },
    Check,
    Apply(Box<Pass>),
}

impl Batch {
    pub(in crate::filter) fn deadline(&self, membership: &Membership) -> Option<Instant> {
        match self {
            Self::Discover { due, .. } => Some(*due),
            Self::Check => membership.position_deadline(),
            Self::Apply(_) => None,
        }
    }
}

pub(in crate::filter) struct Pass {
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

type Progress = std::result::Result<Option<Box<Pass>>, ApplyError>;

// A retry must never replay AddObject or a partially applied position batch.
pub(super) fn read_layout(mut read: impl FnMut() -> Result<Vec<Item>>) -> Result<Vec<Item>> {
    for _ in 0..2 {
        match read() {
            Err(error) if error.code() == windows::Win32::Foundation::ERROR_RETRY.to_hresult() => {}
            result => return result,
        }
    }
    read()
}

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
        self.placement = None;
        let Batch::Apply(batch) = batch else { return; };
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

    fn returning(&self, goal: Goal) -> impl Iterator<Item = (&String, &Item)> {
        self.recovery.hidden.iter()
            .filter(move |(name, _)| goal != Goal::Filter || !self.target.desired.contains(*name))
    }

    // An AddObject-only row can outlive a coalesced directory deletion.
    // Let Shell enumerate the source directory once. An item-level update
    // can absorb a subsequent delete of that same file. Virtual items and
    // confirmed missing files still use the normal PIDL transaction.
    pub(super) fn discover(&self, goal: Goal, mut notify: impl FnMut(&str)) -> Option<Batch> {
        use std::path::Path;
        let files: Vec<_> = self.returning(goal)
            .filter(|(_, row)| Path::new(&row.parsing_name).is_absolute())
            .collect();
        let bulk = files.len() > SMALL_RETURN_LIMIT;
        let mut names = Vec::with_capacity(files.len());
        let mut directories = HashSet::new();
        for (name, row) in files {
            let path = row.parsing_name.as_str();
            // Don't stat the entire desktop on the Explorer thread for a
            // large return. The transaction checks any rows still missing.
            if !bulk && !exists(path).unwrap_or(false) { continue; }
            let Some(parent) = Path::new(path).parent().and_then(Path::to_str) else { continue };
            if directories.insert(parent) { notify(parent); }
            names.push(name.clone());
        }
        (!names.is_empty()).then(|| Batch::Discover {
            names, due: Instant::now() + Duration::from_millis(60), attempt: 0,
        })
    }

    pub(in crate::filter) fn run_slice(
        &mut self,
        hwnd: windows_sys::Win32::Foundation::HWND,
        folder: &IFolderView2,
        objects: &IShellFolderView,
        goal: Goal,
        pending: Option<Batch>,
        mut before_write: impl FnMut(),
    ) -> std::result::Result<Option<Batch>, ApplyError> {
        let pending = match pending {
            None => {
                let wait = self.discover(goal, |path| {
                    before_write();
                    let path = windows_sys::wide(path);
                    unsafe {
                        SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                            Some(path.as_ptr().cast()), None);
                    }
                });
                if wait.is_some() { return Ok(wait); }
                None
            }
            Some(Batch::Discover { names, due, attempt }) => {
                if Instant::now() < due {
                    return Ok(Some(Batch::Discover { names, due, attempt }));
                }
                // A deleted file cannot reappear through enumeration. Bound
                // path probes on the Shell thread and verify again in the pass.
                let missing = names.iter()
                    .filter_map(|name| self.recovery.hidden.get(name))
                    .filter(|item| unsafe { folder.GetItemPosition(item.pidl()) }.is_err());
                if let Some(&delay) = [100, 300].get(attempt)
                    && missing.enumerate().any(|(index, item)| {
                        index >= SMALL_RETURN_LIMIT || !matches!(exists(&item.parsing_name), Ok(false))
                    })
                {
                    return Ok(Some(Batch::Discover {
                        names, due: Instant::now() + Duration::from_millis(delay), attempt: attempt + 1,
                    }));
                }
                None
            }
            Some(Batch::Check) => {
                self.verify_position(hwnd, folder, objects)
                    .map_err(|error| ApplyError::at(error, Stage::VerifyPosition))?;
                return Ok(self.position_deadline().map(|_| Batch::Check));
            }
            Some(Batch::Apply(batch)) => Some(batch),
        };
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
        // An active session checks positions independently of the membership
        // ACK. Detach must keep its view alive until verification completes.
        match result {
            Ok(Some(batch)) => Ok(Some(Batch::Apply(batch))),
            Ok(None) if goal == Goal::Restore => Ok(self.position_deadline().map(|_| Batch::Check)),
            Ok(None) => Ok(None),
            Err(error) => {
                self.cancel_position();
                Err(error)
            }
        }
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
        let metrics_changed = self.layout.manual_metrics.zip(layout.metrics)
            .is_some_and(|(old, new)| old != new);
        if metrics_changed || self.layout.manual_icon_size.is_some_and(|size| layout.mode != LayoutMode::Manual(size)) {
            // Explorer can resize or re-space icons without a display-change message.
            let exchange = self.target.origins.take();
            self.display_changed();
            // A new SET can be the first notice of the new icon size.
            self.target.origins = exchange;
        }
        self.layout.stale_snapshot = false;
        if filtering && let LayoutMode::Manual(size) = layout.mode {
            self.layout.manual_icon_size = Some(size);
            self.layout.manual_metrics = layout.metrics.or(self.layout.manual_metrics);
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
            self.layout.automatic_order = AutomaticOrder::Original;
        }
        if !restoring && layout.mode == LayoutMode::Automatic && layout.sort.is_empty() {
            self.check_visible_order(&current);
            if filtering && self.layout.automatic_order != AutomaticOrder::Changed {
                self.layout.visible_order = current.iter().enumerate()
                    .filter(|(_, row)| !self.target.desired.contains(&row.name))
                    .map(|(index, row)| (row.name.clone(), (index, row.saved_position())))
                    .collect();
            }
        }
        if !filtering && matches!(layout.mode, LayoutMode::Manual(_)) {
            self.remember_manual_slots();
        }

        let adds = self.plan_additions(view, goal, &current)?;
        Ok(Some(Box::new(Pass {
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
        let names: Vec<_> = self.returning(goal).map(|(name, _)| name.clone()).collect();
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
        pending: Option<Box<Pass>>,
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
                let Some(item) = self.recovery.hidden.remove(&name) else { continue; };
                if filtering && release.added.remove(&name) {
                    // These are now known bystanders, including during immediate detach.
                    current.push(item);
                } else if goal == Goal::Preview && self.recovery.manual_restore_slots.is_some() {
                    self.recovery.revealed.push(item);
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
            self.recovery.revealed.clear();
            self.layout.synced_origins.retain(|name| self.target.desired.contains(name));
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
            } else if let Some(slots) = &mut self.recovery.manual_restore_slots {
                if let Some(&point) = slots.get(&name) {
                    row.position = point;
                    row.position_known = true;
                } else if let Some(point) = row.saved_position() {
                    slots.insert(name.clone(), point);
                }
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
            self.layout.synced_origins.extend(names.iter().filter(|name| {
                self.recovery.hidden.contains_key(*name)
            }).cloned());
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
        let saved: HashMap<_, _> = names.iter().zip(exchange.points())
            .filter_map(|(name, point)| Some((name, point?))).collect();
        // A SET during display debounce can hide rows before the first exchange.
        // Seed those rows once as well, then keep the live journal authoritative.
        for row in self.recovery.hidden.values_mut().chain(remaining) {
            if let Some(&[x, y]) = saved.get(&row.name)
                && !self.layout.synced_origins.contains(&row.name)
                && view.contains_icon(POINT { x, y }, size)
            {
                row.position = POINT { x, y };
                row.position_known = true;
                if let Some(slots) = &mut self.recovery.manual_restore_slots {
                    slots.insert(row.name.clone(), row.position);
                }
            }
        }
    }

    fn clear_layout(&mut self) {
        self.layout.manual_icon_size = None;
        self.layout.manual_metrics = None;
        self.layout.baseline.clear();
        self.layout.synced_origins.clear();
        self.layout.baseline_order.clear();
        self.layout.visible_order.clear();
        self.layout.automatic_order = AutomaticOrder::Original;
        self.recovery.manual_restore_slots = None;
        self.recovery.revealed.clear();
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
        let positions = if (attempted || restoring) && matches!(mode, LayoutMode::Manual(_)) {
            let known = if restoring { self.recovery.revealed.as_slice() } else { current };
            Some(read_layout(|| view.release_layout(known, &targets)))
        } else {
            None
        };
        let observed = if !attempted {
            &initial
        } else if let Some(Ok(rows)) = &positions {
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
                    for (name, row) in self.recovery.hidden.extract_if(.., |name, _| {
                        observed.contains(name) || missing.contains(name)
                    }) {
                        if observed.contains(&name) && self.recovery.manual_restore_slots.is_some() {
                            self.recovery.revealed.push(row);
                        }
                    }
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
            LayoutMode::Unmanaged => return Ok(()),
            LayoutMode::Automatic
                if filtering
                    || !layout.sort.is_empty()
                    || self.layout.baseline.is_empty()
                    || self.recovery.manual_restore_slots.is_some()
                    || self.layout.automatic_order == AutomaticOrder::Changed =>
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
            Some(Ok(rows)) => rows.as_slice(),
            Some(Err(error)) if error.code() == windows::Win32::Foundation::ERROR_RETRY.to_hresult() => {
                return Err(error.clone());
            }
            // Retain the independent fallback on hard errors, never on a layout race.
            _ if goal == Goal::Restore || added => &read_layout(|| view.snapshot(true))?,
            _ => current,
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
                .map_or_else(Vec::new, |slots| restore_free_slots(rows, slots, &release.names, size)),
            LayoutMode::Automatic if self.needs_position_restore(rows, added) => {
                // Exit deliberately skips the pre-add snapshot. Hidden rows are
                // still journalled here, so we can ignore their insertion order.
                self.check_visible_order(rows);
                if self.layout.automatic_order == AutomaticOrder::Changed { return Ok(()); }
                self.automatic_positions(rows)
            }
            _ => Vec::new(),
        };
        if !points.is_empty() && layout.unchanged(view) {
            before_write();
            view.position(&points)?;
            if let LayoutMode::Manual(size) = layout.mode
                && goal != Goal::Preview
                && self.target.desktop_drops.is_empty()
            {
                self.placement = placement::Check::new(size, layout.metrics, &self.layout.baseline, rows, &points)?;
            }
        }
        Ok(())
    }
}
