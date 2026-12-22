//! Explicit ordinary pane sorting with asynchronous file metadata reads.
use super::*;
use luciddesk_api::FolderColumn;
use std::collections::HashSet;

#[cfg(test)]
pub(super) fn apply(workspace: &mut Workspace, id: PanelId, descending: bool) -> Result<bool, String> {
    apply_with_folders(workspace, id, descending, None)
}

pub(super) fn apply_with_folders(
    workspace: &mut Workspace,
    id: PanelId,
    descending: bool,
    folders: Option<&HashSet<String>>,
) -> Result<bool, String> {
    apply_order(workspace, id, descending, None, folders)
}

pub(super) fn apply_order(
    workspace: &mut Workspace,
    id: PanelId,
    descending: bool,
    ranks: Option<&HashMap<String, usize>>,
    folders: Option<&HashSet<String>>,
) -> Result<bool, String> {
    let panel = workspace.panel(id).ok_or("panel does not exist")?;
    if !panel.supports_tabs() { return Err("only desktop panels support sorting".into()); }

    struct Entry {
        index: usize,
        folder: bool,
        name: Vec<u16>,
        key: String,
        position: (u32, u32),
    }
    let mut entries: Vec<_> = workspace.desktop_items().iter().enumerate()
        .filter_map(|(index, item)| match item.placement() {
            DesktopPlacement::Pane { pane_id, position } if *pane_id == id => {
                let key = item.identity().persistent_key();
                Some(Entry {
                    index,
                    folder: folders.is_some_and(|set| set.contains(&key)),
                    name: if ranks.is_some() { Vec::new() } else {
                        item.display_name().encode_utf16().chain(Some(0)).collect()
                    },
                    key,
                    position: (position.row, position.column),
                })
            }
            _ => None,
        }).collect();
    if let Some(ranks) = ranks {
        entries.sort_by_cached_key(|entry| ranks[&entry.key]);
    } else {
        entries.sort_unstable_by(|a, b| {
            let cmp = b.folder.cmp(&a.folder)
                .then_with(|| unsafe { windows_sys::Win32::UI::Shell::StrCmpLogicalW(a.name.as_ptr(), b.name.as_ptr()) }.cmp(&0))
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.key.cmp(&b.key));
            if descending { cmp.reverse() } else { cmp }
        });
    }
    // Compact grids are unchanged when already ordered by existing positions (identity breaks ties).
    // Fixed and free grids are only no-ops when every item already sits on its compact sorted slot.
    let fixed = panel.fixed_grid();
    let columns = fixed_grid::visible_columns(workspace, id);
    let free = panel.free_layout();
    let metrics = free_layout::grid(workspace, id);
    if (!fixed || entries.iter().enumerate().all(|(at, e)| {
        let p = fixed_grid::position(at, columns);
        e.position == (p.row, p.column) && (!free || workspace.desktop_items()[e.index].pane_position() == Some(luciddesk_core::PointDip::new(p.column as f32 * metrics.cell_width, p.row as f32 * metrics.cell_height)))
    })) && entries.windows(2).all(|pair| {
        (pair[0].position, &pair[0].key) <= (pair[1].position, &pair[1].key)
    }) {
        return Ok(false);
    }
    // The item slice has not changed; use its indices instead of hashing every
    // desktop identity again and scanning unrelated panes to apply the result.
    let items = workspace.desktop_items_mut();
    for (at, entry) in entries.into_iter().enumerate() {
        fixed_grid::set_position(&mut items[entry.index], id, if fixed { fixed_grid::position(at, columns) } else { GridPosition::new(at as u32, 0) }, free, metrics);
    }
    Ok(true)
}

/// Snapshots avoid repeating metadata work and database writes on idle wakes.
#[derive(Default)]
pub(super) struct State {
    pub orders: Rc<RefCell<HashMap<PanelId, (u8, bool)>>>,
    pending: HashMap<PanelId, Pending>,
    workers: HashMap<PanelId, Worker>,
    observed: HashMap<PanelId, Arc<HashMap<ShellIdentity, luciddesk_core::DesktopItem>>>,
    checked_revision: Option<u64>,
}
struct Pending {
    before: Arc<HashMap<ShellIdentity, luciddesk_core::DesktopItem>>,
    panel: Panel,
    order: (u8, bool),
    previous_order: Option<(u8, bool)>,
}

struct Worker {
    cancelled: Arc<std::sync::atomic::AtomicBool>,
    receiver: mpsc::Receiver<Vec<Item>>,
}

impl Drop for Worker {
    fn drop(&mut self) { self.cancelled.store(true, std::sync::atomic::Ordering::Relaxed); }
}

pub(super) fn next_order(previous: Option<(u8, bool)>, column: u8) -> (u8, bool) {
    (column, match previous {
        Some((old, descending)) if old == column => !descending,
        _ => matches!(columns::ORDER.get(usize::from(column)), Some(FolderColumn::Modified | FolderColumn::Size)),
    })
}

pub(super) fn request(state: &mut PaneApp, id: PanelId, column: u8) -> Result<(), String> {
    request_direction(state, id, column, None)
}

pub(super) fn request_direction(state: &mut PaneApp, id: PanelId, column: u8, descending: Option<bool>) -> Result<(), String> {
    if column > 3 { return Err("invalid sort column".into()); }
    let panel = state.workspace.panel(id).ok_or("panel does not exist")?;
    if !panel.supports_tabs() { return Err("only desktop panels can be sorted".into()); }
    let previous = state.sorting.pending.get(&id).map(|p| p.order)
        .or_else(|| state.sorting.orders.borrow().get(&id).copied());
    let order = descending.map_or_else(|| next_order(previous, column), |desc| (column, desc));
    state.invalidate_panel_settings(id);
    if column == columns::index(FolderColumn::Name) {
        cancel_pending(&mut state.sorting, id);
        return sort_by_name(state, id, order);
    }
    // Reuse a metadata request for repeated clicks; stale inventory is still
    // rejected by poll before any result is applied.
    if let Some(pending) = state.sorting.pending.get_mut(&id) {
        pending.order = order;
        pending.panel = state.workspace.panel(id).unwrap().clone();
        state.sorting.orders.borrow_mut().insert(id, order);
        return Ok(());
    }
    let panel = panel.clone();
    let before = observe(state, id);
    state.sorting.pending.insert(id, Pending { before, panel, order, previous_order: previous });
    if let Err(error) = start_worker(state, id) {
        cancel_pending(&mut state.sorting, id);
        return Err(error);
    }
    state.sorting.orders.borrow_mut().insert(id, order);
    Ok(())
}

fn observe(state: &mut PaneApp, id: PanelId) -> Arc<HashMap<ShellIdentity, luciddesk_core::DesktopItem>> {
    let items = state.workspace.desktop_items().iter()
        .filter(|i| matches!(i.placement(), DesktopPlacement::Pane { pane_id, .. } if *pane_id == id))
        .map(|i| (i.identity().clone(), i.clone())).collect();
    let items = Arc::new(items);
    state.sorting.observed.insert(id, Arc::clone(&items));
    items
}

fn sort_by_name(state: &mut PaneApp, id: PanelId, order: (u8, bool)) -> Result<(), String> {
    let before = state.workspace.clone();
    let folders = hybrid::folder_keys(state);
    if apply_with_folders(&mut state.workspace, id, order.1, Some(&folders))? {
        if let Err(error) = save_sort(state, id, &before) {
            state.workspace = before;
            return Err(error);
        }
    }
    state.sorting.orders.borrow_mut().insert(id, order);
    observe(state, id);
    Ok(())
}

fn start_worker(state: &mut PaneApp, id: PanelId) -> Result<(), String> {
    // A cancelled request can still be blocked inside Shell or filesystem IO.
    // Keep its slot until it exits, with only the newest request waiting.
    if state.sorting.workers.contains_key(&id) {
        return Ok(());
    }
    let inventory = Arc::clone(&state.sorting.pending[&id].before);
    let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let cancel = Arc::clone(&cancelled);
    let wake = state.wake.clone();
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("pane-sort".into())
        .spawn(move || {
            let _exit = wake.on_drop();
            let sender = sender;
            let items = {
                let _sta = luciddesk_shell::ShellApartment::initialize_sta().ok();
                let mut types = TypeCache::default();
                read_items(&inventory, &cancel, |identity| file_details_cached(identity, &mut types))
            };
            if let Some(items) = items {
                let _ = sender.send(items);
            }
        })
        .map_err(|e| e.to_string())?;
    state.sorting.workers.insert(id, Worker { receiver, cancelled });
    Ok(())
}

fn read_items(inventory: &HashMap<ShellIdentity, luciddesk_core::DesktopItem>, cancel: &std::sync::atomic::AtomicBool,
    mut details: impl FnMut(&ShellIdentity) -> ItemDetails) -> Option<Vec<Item>> {
    let mut items = Vec::with_capacity(inventory.len());
    for item in inventory.values() {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) { return None; }
        let detail = details(item.identity());
        if cancel.load(std::sync::atomic::Ordering::Relaxed) { return None; }
        items.push(Item { identity: item.identity().clone(), label: item.display_name().to_owned(), image: None, details: detail });
    }
    Some(items)
}

/// Called by refresh after a committed change, not on every runtime wake.
pub(super) fn maintain(state: &mut PaneApp) {
    let revision = state.store.change_count();
    let pending_save = hybrid::workspace_save_pending(state);
    if !pending_save && state.sorting.checked_revision == Some(revision) { return; }
    state.sorting.checked_revision = (!pending_save).then_some(revision);
    let expired: Vec<_> = state.sorting.pending.iter().filter_map(|(&id, pending)|
        (!panel_matches(state.workspace.panel(id), &pending.panel) || !snapshot_matches(&state.workspace, id, &pending.before)).then_some(id)).collect();
    for id in expired {
        invalidate(&mut state.sorting, id);
        state.invalidate_panel_settings(id);
    }
    let mut cleared = None;
    state.sorting.observed.retain(|id, items| {
        if state.sorting.pending.contains_key(id) && state.workspace.panel(*id).is_some() { return true; }
        let unchanged = state.workspace.panel(*id).is_some() && snapshot_matches(&state.workspace, *id, items);
        if !unchanged {
            state.sorting.orders.borrow_mut().remove(id);
            if state.panel_settings.as_ref().is_some_and(|(target, _)| id == target) {
                cleared = Some(*id);
            }
        }
        unchanged
    });
    if let Some(id) = cleared { state.invalidate_panel_settings(id); }
}

// Geometry, collapse, lock, title and theme updates do not invalidate an in-flight content sort.
fn panel_matches(current: Option<&Panel>, original: &Panel) -> bool {
    current.is_some_and(|panel| {
        panel.supports_tabs()
            && panel.fixed_grid() == original.fixed_grid()
            && panel.free_layout() == original.free_layout()
    })
}

fn snapshot_matches(workspace: &Workspace, id: PanelId, snapshot: &HashMap<ShellIdentity, luciddesk_core::DesktopItem>) -> bool {
    let mut count = 0;
    workspace.desktop_items().iter().filter(|item| matches!(item.placement(), DesktopPlacement::Pane { pane_id, .. } if *pane_id == id))
        .all(|item| { count += 1; snapshot.get(item.identity()) == Some(item) }) && count == snapshot.len()
}

fn restore_order(state: &State, id: PanelId, order: Option<(u8, bool)>) {
    let mut orders = state.orders.borrow_mut();
    if let Some(order) = order {
        orders.insert(id, order);
    } else {
        orders.remove(&id);
    }
}

fn cancel_pending(state: &mut State, id: PanelId) {
    if let Some(pending) = state.pending.remove(&id) {
        restore_order(state, id, pending.previous_order);
        if let Some(worker) = state.workers.get(&id) {
            worker.cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

fn invalidate(state: &mut State, id: PanelId) {
    cancel_pending(state, id);
    state.orders.borrow_mut().remove(&id);
    state.observed.remove(&id);
}

/// Commit a successful manual move and its sorting transition atomically.
pub(super) fn finish_move(state: &mut PaneApp, before: Workspace, source: PanelId, target: PanelId) -> Result<(), String> {
    if state.workspace.desktop_items() == before.desktop_items() { return Ok(()); }
    if let Err(error) = save(state) { state.workspace = before; return Err(error); }
    for id in [source, target] {
        invalidate(&mut state.sorting, id);
    }
    state.wake.notify();
    Ok(())
}

/// Returns members whose rank changed in an explicit reorder of the same pane membership.
pub(super) fn reordered_keys(
    before: impl IntoIterator<Item = String>,
    after: impl IntoIterator<Item = String>,
) -> impl Iterator<Item = String> {
    before.into_iter().zip(after).filter_map(|(old, new)| (old != new).then_some(old))
}

fn save_sort(state: &mut PaneApp, id: PanelId, before: &Workspace) -> Result<(), String> {
    save(state)?;
    if before.panel(id).is_some_and(|panel| !panel.fixed_grid())
        && let Some(undo) = &mut state.last_organize
    {
        let keys = |workspace| ordered_desktop_items(workspace, id).into_iter()
            .map(|item| item.identity().persistent_key());
        undo.forget_moves(reordered_keys(keys(before), keys(&state.workspace)));
    }
    refresh_views(state);
    Ok(())
}

#[derive(Default)]
pub(super) struct TypeCache {
    by_extension: HashMap<Option<Vec<u16>>, String>,
}

impl TypeCache {
    pub(super) fn file_type(&mut self, path: &Path) -> String {
        use std::os::windows::ffi::OsStrExt;
        let key = path.extension().map(|ext| {
            ext.encode_wide()
                .map(|c| if c < 128 { u16::from((c as u8).to_ascii_lowercase()) } else { c })
                .collect::<Vec<_>>()
        });
        if let Some(cached) = self.by_extension.get(&key) {
            return cached.clone();
        }
        let kind = query_file_type(path);
        self.by_extension.insert(key, kind.clone());
        kind
    }
}

/// Ask for the file's own registered type via attributes; never touches disk or resolves shortcuts.
fn query_file_type(path: &Path) -> String {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{Storage::FileSystem::FILE_ATTRIBUTE_NORMAL, UI::Shell::*};
    let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut info = SHFILEINFOW::default();
    if unsafe {
        SHGetFileInfoW(
            wide.as_ptr(),
            FILE_ATTRIBUTE_NORMAL,
            &raw mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES,
        )
    } != 0
    {
        let end = info.szTypeName.iter().position(|c| *c == 0).unwrap_or(info.szTypeName.len());
        String::from_utf16_lossy(&info.szTypeName[..end])
    } else {
        String::new()
    }
}

pub(super) fn file_details_cached(identity: &ShellIdentity, types: &mut TypeCache) -> ItemDetails {
    let ShellIdentity::FileSystem { path, .. } = identity else { return ItemDetails::default(); };
    let Ok(metadata) = std::fs::symlink_metadata(path) else { return ItemDetails::default(); };
    let folder = metadata.is_dir();
    ItemDetails {
        folder,
        modified_time: metadata.modified().ok(),
        size: (!folder).then_some(metadata.len()),
        // Folder sorting ignores `kind`, so skip the Shell registry lookup for directories.
        kind: if folder { String::new() } else { types.file_type(path) },
        ..Default::default()
    }
}

#[cfg(test)]
pub(super) fn file_details(identity: &ShellIdentity) -> ItemDetails {
    file_details_cached(identity, &mut TypeCache::default())
}

pub(super) fn poll(state: &mut PaneApp) {
    let ready: Vec<_> = state.sorting.workers.iter().filter_map(|(&id, worker)| {
        match worker.receiver.try_recv() {
            Ok(items) => Some((id, Some(items))),
            Err(mpsc::TryRecvError::Disconnected) => Some((id, None)),
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }).collect();
    for (id, items) in ready {
        state.invalidate_panel_settings(id);
        let worker = state.sorting.workers.remove(&id).unwrap();
        let Some(pending) = state.sorting.pending.get(&id) else { continue; };
        if !panel_matches(state.workspace.panel(id), &pending.panel)
            || !snapshot_matches(&state.workspace, id, &pending.before)
        {
            invalidate(&mut state.sorting, id);
            continue;
        }
        if worker.cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            if let Err(error) = start_worker(state, id) {
                cancel_pending(&mut state.sorting, id);
                report_error(error);
            }
            continue;
        }
        let pending = state.sorting.pending.remove(&id).unwrap();
        let Some(mut items) = items else {
            restore_order(&state.sorting, id, pending.previous_order);
            continue;
        };
        folder::sort_items(&mut items, pending.order);
        let ranks = items.iter().enumerate().map(|(i, item)| (item.identity.persistent_key(), i)).collect();
        let previous = state.workspace.clone();
        let applied = apply_order(&mut state.workspace, id, false, Some(&ranks), None);
        let result = applied.and_then(|changed| {
            if changed {
                save_sort(state, id, &previous)?;
            }
            Ok(())
        });
        if let Err(error) = result {
            state.workspace = previous;
            restore_order(&state.sorting, id, pending.previous_order);
            report_error(error);
        } else { state.sorting.orders.borrow_mut().insert(id, pending.order); observe(state, id); }
    }
}

fn report_error(error: String) {
    luciddesk_diagnostics::log(luciddesk_diagnostics::Level::Error, "pane.sort", &error);
    window::defer_action(move || window::error(&error));
}

#[cfg(test)]
mod tests {
    use super::*;
    fn finish(state: &mut PaneApp) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !state.sorting.pending.is_empty() {
            poll(state);
            assert!(std::time::Instant::now() < deadline, "sort worker timed out");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    fn names(state: &PaneApp) -> Vec<String> {
        ordered_desktop_items(&state.workspace, PanelId::new(1)).iter().map(|i| i.display_name().to_owned()).collect()
    }
    fn pending_worker(
        state: &mut PaneApp,
        id: PanelId,
        order: (u8, bool),
    ) -> (mpsc::Sender<Vec<Item>>, Arc<std::sync::atomic::AtomicBool>) {
        let before = observe(state, id);
        let previous_order = state.sorting.orders.borrow_mut().insert(id, order);
        let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (sender, receiver) = mpsc::channel();
        state.sorting.pending.insert(id, Pending {
            before, panel: state.workspace.panel(id).unwrap().clone(), order, previous_order,
        });
        state.sorting.workers.insert(id, Worker { receiver, cancelled: Arc::clone(&cancelled) });
        (sender, cancelled)
    }
    #[test]
    fn cancellation_stops_before_reading_another_file() {
        let mut state = super::super::tests::test_state();
        let id = PanelId::new(1);
        let snapshot = observe(&mut state, id);
        assert!(Arc::ptr_eq(&snapshot, &state.sorting.observed[&id]));
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut reads = 0;
        let result = read_items(&snapshot, &cancel, |_| {
            reads += 1;
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            ItemDetails::default()
        });
        assert!(result.is_none());
        assert_eq!(reads, 1);
    }

    #[test]
    fn metadata_reader_handles_precancel_completion_and_empty_inventory() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let mut state = super::super::tests::test_state();
        let snapshot = observe(&mut state, PanelId::new(1));
        let cancel = AtomicBool::new(true);
        assert!(read_items(&snapshot, &cancel, |_| panic!("cancelled work must not read metadata")).is_none());
        cancel.store(false, Ordering::Relaxed);
        let mut reads = 0;
        let result = read_items(&snapshot, &cancel, |_| {
            reads += 1;
            ItemDetails { size: Some(123), ..Default::default() }
        }).unwrap();
        assert_eq!(reads, snapshot.len());
        assert_eq!(result.len(), snapshot.len());
        for item in result {
            assert_eq!(item.label, snapshot[&item.identity].display_name());
            assert_eq!(item.details.size, Some(123));
            assert!(item.image.is_none());
        }
        assert!(read_items(&HashMap::new(), &cancel, |_| panic!("empty inventory")).unwrap().is_empty());
    }

    #[test]
    fn committed_change_cancels_pending_work_without_waiting_for_a_result() {
        for change_layout in [false, true] {
            let mut state = super::super::tests::test_state();
            let id = PanelId::new(1);
            let (sender, cancel) = pending_worker(&mut state, id, (3, true));
            maintain(&mut state);
            assert!(!cancel.load(std::sync::atomic::Ordering::Relaxed));
            // Cosmetic panel changes must not cancel an in-flight sort.
            {
                let panel = state.workspace.panel_mut(id).unwrap();
                panel.set_title("Renamed");
                panel.set_collapsed(true);
                panel.set_locked(true);
            }
            save(&mut state).unwrap();
            maintain(&mut state);
            assert!(!cancel.load(std::sync::atomic::Ordering::Relaxed));
            assert!(state.sorting.pending.contains_key(&id));
            if change_layout { state.workspace.panel_mut(id).unwrap().set_fixed_grid(true); }
            else { state.workspace.desktop_items_mut()[0].set_display_name("Changed"); }
            save(&mut state).unwrap();
            let writes = state.store.change_count();
            let items = state.workspace.desktop_items().to_vec();
            maintain(&mut state);
            assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
            assert!(state.sorting.pending.is_empty());
            assert!(state.sorting.observed.is_empty());
            assert!(state.sorting.orders.borrow().is_empty());
            assert!(state.sorting.workers.contains_key(&id));
            sender.send(Vec::new()).unwrap();
            drop(sender);
            poll(&mut state);
            assert!(state.sorting.workers.is_empty());
            assert_eq!(state.store.change_count(), writes);
            assert_eq!(state.workspace.desktop_items(), items);
        }
    }

    #[test]
    fn name_sort_cancels_pending_metadata_worker_and_groups_folders() {
        let mut state = super::super::tests::test_state();
        let id = PanelId::new(1);
        let (_sender, cancel) = pending_worker(&mut state, id, (3, true));
        request(&mut state, id, 0).unwrap();
        assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
        assert!(state.sorting.pending.is_empty());
        assert_eq!(state.sorting.orders.borrow().get(&id), Some(&(0, false)));

        let folder_key = state.workspace.desktop_items()
            .iter()
            .find(|item| item.display_name() == "C")
            .unwrap()
            .identity()
            .persistent_key();
        let folders = HashSet::from([folder_key]);
        apply_with_folders(&mut state.workspace, id, false, Some(&folders)).unwrap();
        assert_eq!(names(&state), ["C", "A", "B"]);
        apply_with_folders(&mut state.workspace, id, true, Some(&folders)).unwrap();
        assert_eq!(names(&state), ["B", "A", "C"]);
    }

    #[test]
    fn snapshot_comparison_ignores_inventory_order_but_detects_removal() {
        let mut state = super::super::tests::test_state();
        let id = PanelId::new(1);
        let snapshot = observe(&mut state, id);
        state.workspace.desktop_items_mut().reverse();
        assert!(snapshot_matches(&state.workspace, id, &snapshot));
        let identity = state.workspace.desktop_items()[0].identity().clone();
        state.workspace.desktop_item_mut(&identity).unwrap().set_placement(DesktopPlacement::Pane {
            pane_id: PanelId::new(999), position: GridPosition::new(0, 0),
        });
        assert!(!snapshot_matches(&state.workspace, id, &snapshot));
    }

    #[test]
    fn stale_worker_clears_old_rule_and_later_committed_changes_invalidate_new_rule() {
        let mut state = super::super::tests::test_state();
        let id = PanelId::new(1);
        request(&mut state, id, 0).unwrap();
        let (sender, _) = pending_worker(&mut state, id, (3, false));
        state.workspace.desktop_items_mut()[0].set_display_name("Renamed during sorting");
        sender.send(Vec::new()).unwrap();
        poll(&mut state);
        assert!(!state.sorting.orders.borrow().contains_key(&id));
        assert!(!state.sorting.observed.contains_key(&id));
        request(&mut state, id, 0).unwrap();
        let writes = state.store.change_count();
        for _ in 0..20 { super::super::refresh_views(&mut state); }
        assert_eq!(state.store.change_count(), writes);
        assert_eq!(state.sorting.orders.borrow().get(&id), Some(&(0, false)));
        let identity = ordered_desktop_items(&state.workspace, id)[0].identity().clone();
        state.workspace.desktop_item_mut(&identity).unwrap().set_display_name("Changed after sorting");
        state.store.save_workspace(&state.workspace).unwrap();
        super::super::refresh_views(&mut state);
        assert!(!state.sorting.orders.borrow().contains_key(&id));
    }

    #[test]
    fn cancelled_worker_keeps_its_slot_and_only_the_latest_sort_waits() {
        let mut state = super::super::tests::test_state();
        let id = PanelId::new(1);
        let (blocked, cancel) = pending_worker(&mut state, id, (3, true));
        for column in [3, 1, 2] {
            request(&mut state, id, 0).unwrap();
            request(&mut state, id, column).unwrap();
            poll(&mut state);
            assert_eq!(state.sorting.workers.len(), 1);
            assert!(Arc::ptr_eq(&state.sorting.workers[&id].cancelled, &cancel));
            assert_eq!(state.sorting.pending[&id].order.0, column);
        }
        drop(blocked);
        poll(&mut state);
        assert!(!Arc::ptr_eq(&state.sorting.workers[&id].cancelled, &cancel));
        finish(&mut state);
        assert_eq!(state.sorting.orders.borrow().get(&id), Some(&(2, true)));
    }

    #[test]
    fn failed_name_save_restores_applied_order_after_cancelling_metadata() {
        let mut state = super::super::tests::test_state();
        let id = PanelId::new(1);
        request(&mut state, id, 0).unwrap();
        request(&mut state, id, 0).unwrap();
        let original = names(&state);
        assert_eq!(original, ["C", "B", "A"]);
        let (blocked, _) = pending_worker(&mut state, id, (3, true));
        // A panel ID outside SQLite's integer range forces a real save error.
        state.workspace.add_panel(Panel::new(PanelId::new(u64::MAX), "Invalid", RectDip::default())).unwrap();
        assert!(request(&mut state, id, 0).is_err());
        assert_eq!(names(&state), original);
        assert_eq!(state.sorting.orders.borrow().get(&id), Some(&(0, true)));
        assert!(state.sorting.pending.is_empty());
        drop(blocked);
        poll(&mut state);
        assert!(state.sorting.workers.is_empty());
    }

    #[test]
    fn explicit_sort_uses_visible_columns_and_preserves_manual_mode() {
        for free in [false, true] {
            let mut state = super::super::tests::test_state();
            let id = PanelId::new(1);
            let g = free_layout::grid(&state.workspace, id);
            let mut rect = state.workspace.panel(id).unwrap().rect();
            rect.width = layout::PADDING * 2.0 + g.cell_width * 2.0;
            state.workspace.panel_mut(id).unwrap().set_rect(rect);
            state.workspace.panel_mut(id).unwrap().set_fixed_grid(true);
            state.workspace.panel_mut(id).unwrap().set_free_layout(free);
            for (index, item) in state.workspace.desktop_items_mut().iter_mut().enumerate() {
                fixed_grid::set_position(item, id, GridPosition::new((index * 4) as u32, 0), free, g);
            }
            assert!(fixed_grid::columns(&state.workspace, id) > 2);
            assert_eq!(fixed_grid::visible_columns(&state.workspace, id), 2);
            assert!(apply(&mut state.workspace, id, false).unwrap());
            for (index, item) in ordered_desktop_items(&state.workspace, id).iter().enumerate() {
                assert_eq!(item.placement(), &DesktopPlacement::Pane { pane_id: id, position: fixed_grid::position(index, 2) });
            }
            assert_eq!(state.workspace.panel(id).unwrap().free_layout(), free);
            assert!(state.workspace.panel(id).unwrap().fixed_grid());
            assert!(!apply(&mut state.workspace, id, false).unwrap());
        }
    }

    #[test]
    fn clicks_toggle_only_the_same_field_and_remain_one_shot() {
        for column in 0..4 {
            let default_desc = matches!(column, 2 | 3);
            assert_eq!(next_order(None, column), (column, default_desc));
            assert_eq!(next_order(Some((column, false)), column), (column, true));
            assert_eq!(next_order(Some((column, true)), column), (column, false));
            assert_eq!(next_order(Some(((column + 1) % 4, true)), column), (column, default_desc));
        }
        let mut state = super::super::tests::test_state();
        let id = PanelId::new(1);
        request(&mut state, id, 0).unwrap();
        let ascending = names(&state);
        request(&mut state, id, 0).unwrap();
        assert_eq!(names(&state), ascending.into_iter().rev().collect::<Vec<_>>());
        assert!(!state.workspace.panel(id).unwrap().fixed_grid());
    }
    #[test]
    fn async_size_sort_uses_shortcut_file_and_discards_changed_snapshot() {
        let _sta = crate::pane::test_support::apartment();
        let root = tempfile::tempdir().unwrap();
        let mut state = super::super::tests::test_state();
        let id = PanelId::new(1);
        let mut items = Vec::new();
        for (index, (name, size)) in [("Large.lnk", 100), ("Small.txt", 2), ("Medium.txt", 10)].into_iter().enumerate() {
            let path = root.path().join(name);
            std::fs::write(&path, vec![0; size]).unwrap();
            let identity = ShellIdentity::FileSystem { path, volume_id: None, file_id: None };
            assert_eq!(file_details(&identity).size, Some(size as u64));
            let mut item = luciddesk_core::DesktopItem::new(identity, name);
            item.set_placement(DesktopPlacement::Pane { pane_id: id, position: GridPosition::new(index as u32, 0) });
            items.push(item);
        }
        let dir_path = root.path().join("Folder");
        std::fs::create_dir(&dir_path).unwrap();
        let dir_details = file_details(&ShellIdentity::FileSystem { path: dir_path, volume_id: None, file_id: None });
        assert!(dir_details.folder && dir_details.kind.is_empty() && dir_details.size.is_none());

        state.workspace.reconcile_desktop_items(items);
        request(&mut state, id, 3).unwrap();
        assert_eq!(state.sorting.orders.borrow().get(&id), Some(&(3, true)));
        finish(&mut state);
        assert_eq!(names(&state), ["Large.lnk", "Medium.txt", "Small.txt"]);
        request(&mut state, id, 3).unwrap();
        assert_eq!(state.sorting.orders.borrow().get(&id), Some(&(3, false)));
        finish(&mut state);
        assert_eq!(names(&state), ["Small.txt", "Medium.txt", "Large.lnk"]);
        std::fs::write(root.path().join("Small.txt"), vec![0; 200]).unwrap();
        let writes = state.store.change_count();
        for _ in 0..20 { maintain(&mut state); poll(&mut state); }
        assert_eq!(state.store.change_count(), writes);
        assert_eq!(names(&state), ["Small.txt", "Medium.txt", "Large.lnk"]);
        request(&mut state, id, 2).unwrap();
        state.workspace.panel_mut(id).unwrap().set_locked(true);
        finish(&mut state);
        assert!(state.workspace.panel(id).unwrap().locked());
        assert!(state.sorting.orders.borrow().contains_key(&id));
    }
}
