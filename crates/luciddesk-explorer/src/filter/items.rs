mod placement;
mod sort;
mod sync;
pub(super) use sync::{Batch, Goal};

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use super::diagnostics::Stage;
use super::OriginExchange;
use super::wire::DesktopDrop;
use windows::{
    Win32::{
        Foundation::{POINT, RECT, S_FALSE, S_OK},
        UI::Shell::{Common::ITEMIDLIST, *},
    },
    checked::Pidl,
    core::{Interface, Result},
};

#[derive(Debug)]
pub struct ApplyError {
    pub error: windows::core::Error,
    pub before_write: bool,
    pub stage: Stage,
}
impl ApplyError {
    pub fn retryable(&self) -> bool {
        self.before_write || matches!(self.stage, Stage::VerifyAdd | Stage::VerifyRemove)
    }
    fn at(error: windows::core::Error, stage: Stage) -> Self {
        Self { error, before_write: false, stage }
    }
    pub fn code(&self) -> windows::core::HRESULT {
        self.error.code()
    }
}
impl From<windows::core::Error> for ApplyError {
    fn from(error: windows::core::Error) -> Self {
        Self {
            error,
            before_write: false,
            stage: Stage::Membership,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LayoutMode {
    Automatic,
    Manual(u32),
    // The native view cannot tell us how to restore positions safely.
    Unmanaged,
}

// The same transaction runs against COM in production and a fault-injecting
// view in tests. No test-only branch changes the recovery decisions.
trait View {
    fn snapshot(&mut self, positions: bool) -> Result<Vec<Item>>;
    fn release_layout(&mut self, current: &[Item], released: &[&Item]) -> Result<Vec<Item>>;
    fn present(&mut self, targets: &[&Item], known: &[Item]) -> Result<BTreeSet<String>>;
    fn exists(&mut self, name: &str) -> Result<bool>;
    fn add(&mut self, row: &Item) -> Result<()>;
    fn remove(&mut self, row: &Item) -> Result<()>;
    fn position(&mut self, rows: &[(*const ITEMIDLIST, POINT)]) -> Result<()>;
    fn layout_mode(&mut self) -> LayoutMode;
    fn manual_metrics(&self) -> Option<(i32, i32, u32)>;
    fn contains_icon(&self, point: POINT, size: u32) -> bool;
    fn sort_columns(&self) -> Vec<SORTCOLUMN>;
    fn set_sort_columns(&mut self, columns: &[SORTCOLUMN]) -> Result<()>;
    fn layout_warning(&self, _error: windows::core::Error) {}
    fn drop_area(&mut self, drop: &DesktopDrop, icon_size: u32) -> Option<DropArea>;
}
struct ShellView<'a> {
    hwnd: windows_sys::Win32::Foundation::HWND,
    folder: &'a IFolderView2,
    objects: &'a IShellFolderView,
    clean: &'a [RowRevision],
}

// Exact PIDLs from the validated snapshot are either targets or known bystanders.
// Only a PIDL we have never seen needs Shell's semantic comparison (ILIsEqual).
struct PresenceIndex<'a>(HashMap<&'a [u8], Option<&'a str>>);

impl<'a> PresenceIndex<'a> {
    fn build(targets: &[&'a Item], known: &'a [Item], clean: &'a [RowRevision]) -> Result<Self> {
        let mut index = Self(HashMap::with_capacity(clean.len() + known.len() + targets.len()));
        for row in clean {
            index.0.insert(&row.id, None);
        }
        let names: HashSet<_> = targets.iter().map(|item| item.name.as_str()).collect();
        for row in known {
            // A partial AddObject retry may already contain some targets with
            // different PIDL bytes. Leave these for the Shell comparison.
            if !names.contains(row.name.as_str()) {
                index.0.insert(pidl_data(row)?, None);
            }
        }
        for target in targets {
            index.0.insert(pidl_data(target)?, Some(&target.name));
        }
        Ok(index)
    }

    fn observe(&self, id: &[u8], present: &mut BTreeSet<String>, fallback: impl FnOnce(&mut BTreeSet<String>)) {
        match self.0.get(id) {
            Some(Some(name)) => { present.insert((*name).to_owned()); }
            Some(None) => {}
            None => fallback(present),
        }
    }
}
// LVM_GETORIGIN is the view coordinate at client (0, 0).
struct ViewOrigin(POINT);

impl ViewOrigin {
    fn read(hwnd: windows_sys::Win32::Foundation::HWND) -> Self {
        use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
        const LVM_GETORIGIN: u32 = 0x1029;
        let mut origin = POINT::default();
        // The pointer stays on Explorer's STA. Non-icon views have no offset.
        if unsafe { SendMessageW(hwnd, LVM_GETORIGIN, 0, (&raw mut origin) as isize) } == 0 {
            origin = POINT::default();
        }
        Self(origin)
    }

    fn to_view(&self, client: windows_sys::Win32::Foundation::POINT) -> Option<POINT> {
        Some(POINT {
            x: client.x.checked_add(self.0.x)?,
            y: client.y.checked_add(self.0.y)?,
        })
    }

    fn to_client(&self, point: POINT) -> Option<windows_sys::Win32::Foundation::POINT> {
        Some(windows_sys::Win32::Foundation::POINT {
            x: point.x.checked_sub(self.0.x)?,
            y: point.y.checked_sub(self.0.y)?,
        })
    }
}

impl View for ShellView<'_> {
    fn contains_icon(&self, point: POINT, size: u32) -> bool {
        use windows_sys::Win32::{
            Foundation::RECT as WinRect,
            Graphics::Gdi::{ClientToScreen, MonitorFromPoint, MONITOR_DEFAULTTONULL},
            UI::WindowsAndMessaging::GetClientRect,
        };
        // Stored coordinates are untrusted view pixels. Check the current
        // client and reject gaps between monitors, even with matching metrics.
        let mut bounds = WinRect::default();
        let radius = (size / 2).cast_signed();
        let Some(mut center) = ViewOrigin::read(self.hwnd).to_client(POINT {
            x: point.x.saturating_add(radius),
            y: point.y.saturating_add(radius),
        }) else { return false; };
        unsafe {
            GetClientRect(self.hwnd, &raw mut bounds) != 0
                && (bounds.left..bounds.right).contains(&center.x)
                && (bounds.top..bounds.bottom).contains(&center.y)
                && ClientToScreen(self.hwnd, &raw mut center) != 0
                && !MonitorFromPoint(center, MONITOR_DEFAULTTONULL).is_null()
        }
    }
    fn layout_warning(&self, error: windows::core::Error) {
        super::diagnostics::failure(self.hwnd, Stage::Position, error.code());
    }
    fn snapshot(&mut self, positions: bool) -> Result<Vec<Item>> {
        Ok(read_snapshot(self.folder, positions)?.items)
    }
    fn release_layout(&mut self, current: &[Item], released: &[&Item]) -> Result<Vec<Item>> {
        let mut names: HashMap<_, _> = self.clean.iter().map(|row| (row.id.as_slice(), "")).collect();
        for row in current.iter().chain(released.iter().copied()) {
            names.insert(pidl_data(row)?, row.parsing_name.as_str());
        }
        // Match present() when AddObject canonicalizes a PIDL. Unrelated rows
        // still occupy space without needing a parsing name.
        read_rows(self.folder, true, |pidl, id| {
            if let Some(&name) = names.get(id) { return Ok(name.to_owned()); }
            let target = released.iter().find(|row| unsafe { ILIsEqual(pidl, row.pidl()).as_bool() });
            Ok(target.map_or_else(String::new, |row| row.parsing_name.clone()))
        }).map(|snapshot| snapshot.items)
    }
    fn present(&mut self, targets: &[&Item], known: &[Item]) -> Result<BTreeSet<String>> {
        let identities = PresenceIndex::build(targets, known, self.clean)?;
        // Verify identities without invoking unrelated metadata or layout reads.
        unsafe {
            let count = self.folder.ItemCount(SVGIO_ALLVIEW)?;
            let mut present = BTreeSet::new();
            for index in 0..count {
                let row = read_item(self.folder, index, false)?;
                identities.observe(pidl_data(&row)?, &mut present, |present| {
                    for target in targets {
                        if ILIsEqual(row.pidl(), target.pidl()).as_bool() {
                            present.insert(target.name.clone());
                        }
                    }
                });
            }
            if self.folder.ItemCount(SVGIO_ALLVIEW)? != count { return Err(changed_snapshot()); }
            Ok(present)
        }
    }
    fn exists(&mut self, name: &str) -> Result<bool> { exists(name) }
    fn add(&mut self, row: &Item) -> Result<()> { unsafe { self.objects.AddObject(row.pidl()).map(|_| ()) } }
    fn remove(&mut self, row: &Item) -> Result<()> { unsafe { self.objects.RemoveObject(Some(row.pidl())).map(|_| ()) } }
    fn position(&mut self, rows: &[(*const ITEMIDLIST, POINT)]) -> Result<()> {
        let ids: Vec<_> = rows.iter().map(|(id, _)| *id).collect();
        let points: Vec<_> = rows.iter().map(|(_, point)| *point).collect();
        unsafe { self.folder.SelectAndPositionItems(ids.len() as u32, ids.as_ptr(), Some(points.as_ptr()), SVSI_POSITIONITEM.0.cast_unsigned()) }
    }
    fn sort_columns(&self) -> Vec<SORTCOLUMN> {
        unsafe {
            let Ok(count @ 1..=64) = self.folder.GetSortColumnCount() else { return Vec::new(); };
            let mut columns = vec![SORTCOLUMN::default(); count as usize];
            if self.folder.GetSortColumns(&mut columns).is_err()
                || columns.iter().any(|column| !matches!(column.direction, SORT_ASCENDING | SORT_DESCENDING))
            {
                return Vec::new();
            }
            columns
        }
    }
    fn set_sort_columns(&mut self, columns: &[SORTCOLUMN]) -> Result<()> {
        unsafe { self.folder.SetSortColumns(columns) }
    }
    fn manual_metrics(&self) -> Option<(i32, i32, u32)> {
        let mut spacing = POINT::default();
        unsafe {
            self.folder.GetSpacing(&raw mut spacing).ok()?;
            let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(self.hwnd).max(96);
            Some((spacing.x, spacing.y, dpi))
        }
    }
    fn layout_mode(&mut self) -> LayoutMode {
        unsafe {
            let status = (self.folder.vtable().base__.GetAutoArrange)(self.folder.as_raw());
            let automatic = match status {
                S_FALSE => false,
                S_OK => true,
                _ => match self.folder.GetCurrentFolderFlags() {
                    Ok(flags) => flags & FWF_AUTOARRANGE.0 as u32 != 0,
                    Err(_) => return LayoutMode::Unmanaged,
                },
            };
            if automatic { return LayoutMode::Automatic; }
            if crate::discovery::fences_auto_arrange() { return LayoutMode::Unmanaged; }
            let mut size = 0;
            let mut mode = FOLDERVIEWMODE::default();
            if self.folder.GetViewModeAndIconSize(&raw mut mode, &raw mut size).is_err() || size <= 0 {
                return LayoutMode::Unmanaged;
            }
            LayoutMode::Manual(size.cast_unsigned())
        }
    }
    fn drop_area(&mut self, drop: &DesktopDrop, icon_size: u32) -> Option<DropArea> {
        use windows_sys::Win32::{
            Foundation::POINT as WinPoint,
            Graphics::Gdi::{GetMonitorInfoW, MONITORINFO, MONITOR_DEFAULTTONULL, MonitorFromPoint, ScreenToClient},
        };
        unsafe {
            let screen = WinPoint { x: drop.x, y: drop.y };
            let monitor = MonitorFromPoint(screen, MONITOR_DEFAULTTONULL);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let origin = ViewOrigin::read(self.hwnd);
            if monitor.is_null() || GetMonitorInfoW(monitor, &raw mut info) == 0 {
                return None;
            }
            let to_view = |mut point: WinPoint| {
                if ScreenToClient(self.hwnd, &raw mut point) == 0 { return None; }
                origin.to_view(point)
            };
            let top_left = to_view(WinPoint { x: info.rcWork.left, y: info.rcWork.top })?;
            let bottom_right = to_view(WinPoint { x: info.rcWork.right, y: info.rcWork.bottom })?;
            let mut spacing = POINT::default();
            if self.folder.GetSpacing(&raw mut spacing).is_err() {
                spacing = POINT::default();
            }
            Some(DropArea {
                cursor: to_view(screen)?,
                bounds: RECT { left: top_left.x, top: top_left.y, right: bottom_right.x, bottom: bottom_right.y },
                step: POINT { x: spacing.x.max(icon_size as i32), y: spacing.y.max(icon_size as i32) },
            })
        }
    }
}

struct DropArea {
    cursor: POINT,
    bounds: RECT,
    step: POINT,
}

#[derive(Clone, Copy)]
struct AnchorBounds {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

impl AnchorBounds {
    fn intersect(self, other: Self) -> Option<Self> {
        let intersection = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        (intersection.left <= intersection.right && intersection.top <= intersection.bottom)
            .then_some(intersection)
    }

    fn shifted(self, x: i64, y: i64) -> Self {
        Self {
            left: self.left + x,
            top: self.top + y,
            right: self.right + x,
            bottom: self.bottom + y,
        }
    }
}

impl DropArea {
    fn place(&self, icon_size: u32, offsets: &[POINT], stationary: &[POINT]) -> Option<Vec<POINT>> {
        let half = (icon_size / 2) as i32;
        let preferred = POINT {
            x: self.cursor.x.saturating_sub(half),
            y: self.cursor.y.saturating_sub(half),
        };
        // Translation preserves a valid formation, but cannot separate icons
        // that already overlap in a free-layout pane.
        if offsets.iter().enumerate().all(|(i, &offset)| {
            offsets[..i].iter().all(|&other| slots_separate(other, offset, icon_size))
        }) && let Some(anchor) = self.nearest_free(preferred, icon_size, offsets, stationary)
        {
            return Some(offsets.iter().map(|&offset| offset_point(anchor, offset)).collect());
        }

        let preferred_slots = offsets.iter().map(|offset| POINT {
            x: preferred.x.saturating_add(offset.x),
            y: preferred.y.saturating_add(offset.y),
        });
        if let Some(positions) = self.place_separately(icon_size, preferred_slots, stationary) {
            return Some(positions);
        }

        // An icon centered in a narrow gap can consume space for two icons.
        // Look for a complete rectangle before reserving any individual slot.
        if let Some(positions) = self.place_compact(preferred, icon_size, offsets.len(), stationary) {
            return Some(positions);
        }

        // Fragmented gaps may still have enough room when filled from an edge.
        [
            POINT { x: self.bounds.left, y: self.bounds.top },
            POINT { x: self.bounds.right, y: self.bounds.top },
            POINT { x: self.bounds.left, y: self.bounds.bottom },
            POINT { x: self.bounds.right, y: self.bounds.bottom },
        ].into_iter().find_map(|corner| {
            self.place_separately(icon_size, std::iter::repeat_n(corner, offsets.len()), stationary)
        })
    }

    fn place_separately(
        &self,
        icon_size: u32,
        preferred: impl Iterator<Item = POINT>,
        stationary: &[POINT],
    ) -> Option<Vec<POINT>> {
        let mut occupied = stationary.to_vec();
        preferred.map(|preferred| {
            let target = self.nearest_free(preferred, icon_size, &[POINT::default()], &occupied)?;
            occupied.push(target);
            Some(target)
        }).collect()
    }

    fn place_compact(&self, preferred: POINT, icon_size: u32, count: usize, stationary: &[POINT]) -> Option<Vec<POINT>> {
        let size = i64::from(icon_size);
        let width = i64::from(self.bounds.right) - i64::from(self.bounds.left);
        let height = i64::from(self.bounds.bottom) - i64::from(self.bounds.top);
        let max_columns = count.min((width.max(0) / size) as usize);
        let max_rows = (height.max(0) / size) as usize;
        let mut best = None;
        let mut previous_rows = 0;
        for columns in 1..=max_columns {
            let rows = count.div_ceil(columns);
            // For equal row counts, a wider rectangle cannot fit any closer.
            if rows > max_rows || rows == previous_rows {
                continue;
            }
            previous_rows = rows;
            let width = columns as i64 * size;
            let height = rows as i64 * size;
            let bounds = AnchorBounds {
                left: i64::from(self.bounds.left),
                top: i64::from(self.bounds.top),
                right: i64::from(self.bounds.right) - width,
                bottom: i64::from(self.bounds.bottom) - height,
            };
            let blocked = stationary.iter().map(|point| {
                let x = i64::from(point.x);
                let y = i64::from(point.y);
                AnchorBounds { left: x - width + 1, top: y - height + 1, right: x + size - 1, bottom: y + size - 1 }
            });
            if let Some(anchor) = nearest_unblocked(bounds, preferred, blocked) {
                let distance = i128::from(anchor.x.abs_diff(preferred.x)).pow(2)
                    + i128::from(anchor.y.abs_diff(preferred.y)).pow(2);
                if best.is_none_or(|(previous, _, _)| distance < previous) {
                    best = Some((distance, anchor, columns));
                }
                if distance == 0 {
                    break;
                }
            }
        }
        let (_, anchor, columns) = best?;
        Some((0..count).map(|index| POINT {
            x: (i64::from(anchor.x) + (index % columns) as i64 * size) as i32,
            y: (i64::from(anchor.y) + (index / columns) as i64 * size) as i32,
        }).collect())
    }

    fn nearest_free(
        &self,
        preferred: POINT,
        icon_size: u32,
        offsets: &[POINT],
        stationary: &[POINT],
    ) -> Option<POINT> {
        let size = i64::from(icon_size);
        let monitor = AnchorBounds {
            left: i64::from(self.bounds.left),
            top: i64::from(self.bounds.top),
            right: i64::from(self.bounds.right) - size,
            bottom: i64::from(self.bounds.bottom) - size,
        };
        let bounds = offsets.iter().try_fold(monitor, |bounds, offset| {
            bounds.intersect(monitor.shifted(-i64::from(offset.x), -i64::from(offset.y)))
        })?;
        let preferred_x = i64::from(preferred.x);
        let preferred_y = i64::from(preferred.y);
        let nearest = POINT {
            x: preferred_x.clamp(bounds.left, bounds.right) as i32,
            y: preferred_y.clamp(bounds.top, bounds.bottom) as i32,
        };
        if offsets.iter().all(|&offset| {
            let target = offset_point(nearest, offset);
            stationary.iter().all(|&point| slots_separate(point, target, icon_size))
        }) {
            return Some(nearest);
        }

        // Each occupied icon excludes a rectangle of anchors for each offset.
        let radius = size - 1;
        let blocked = stationary.iter().flat_map(|point| {
            offsets.iter().map(move |offset| {
                let x = i64::from(point.x) - i64::from(offset.x);
                let y = i64::from(point.y) - i64::from(offset.y);
                AnchorBounds {
                    left: x - radius,
                    top: y - radius,
                    right: x + radius,
                    bottom: y + radius,
                }
            })
        });
        nearest_unblocked(bounds, preferred, blocked)
    }
}

fn nearest_unblocked(bounds: AnchorBounds, preferred: POINT, obstacles: impl Iterator<Item = AnchorBounds>) -> Option<POINT> {
    let preferred_x = i64::from(preferred.x);
    let preferred_y = i64::from(preferred.y);
    let mut blocked = Vec::new();
    let mut rows = BTreeSet::from([preferred_y.clamp(bounds.top, bounds.bottom)]);
    // The nearest anchor is on the preferred row or just outside a blocked
    // rectangle: otherwise a step toward the preferred row is still free.
    for obstacle in obstacles.filter_map(|obstacle| bounds.intersect(obstacle)) {
        rows.insert((obstacle.top - 1).max(bounds.top));
        rows.insert((obstacle.bottom + 1).min(bounds.bottom));
        blocked.push(obstacle);
    }
    blocked.sort_unstable_by_key(|rect| rect.left);
    let mut rows: Vec<_> = rows.into_iter().collect();
    rows.sort_unstable_by_key(|&y| (y.abs_diff(preferred_y), y));

    let mut best = None;
    for y in rows {
        let dy = i128::from(y - preferred_y).pow(2);
        if best.is_some_and(|(distance, _)| dy >= distance) {
            break;
        }
        let mut next = bounds.left;
        let x = blocked.iter()
            .filter(|rect| (rect.top..=rect.bottom).contains(&y))
            .map(|rect| (rect.left, rect.right))
            .chain(std::iter::once((bounds.right + 1, bounds.right + 1)))
            .filter_map(|(left, right)| {
                let free = (next < left).then(|| preferred_x.clamp(next, left - 1));
                next = next.max(right + 1);
                free
            })
            .min_by_key(|&x| x.abs_diff(preferred_x));
        if let Some(x) = x {
            let distance = dy + i128::from(x - preferred_x).pow(2);
            if best.is_none_or(|(previous, _)| distance < previous) {
                best = Some((distance, POINT { x: x as i32, y: y as i32 }));
            }
        }
    }
    best.map(|(_, point)| point)
}

fn offset_point(origin: POINT, offset: POINT) -> POINT {
    POINT { x: origin.x + offset.x, y: origin.y + offset.y }
}

fn slots_separate(point: POINT, target: POINT, icon_size: u32) -> bool {
    target.x.abs_diff(point.x) >= icon_size || target.y.abs_diff(point.y) >= icon_size
}

fn slot_free(occupied: &[POINT], index: usize, target: POINT, icon_size: u32) -> bool {
    occupied.iter().enumerate().all(|(other, &point)| other == index || slots_separate(point, target, icon_size))
}

fn append_free_slots(
    current: &[Item],
    occupied: &mut [POINT],
    returning: impl Iterator<Item = (usize, Option<POINT>)>,
    icon_size: u32,
    positions: &mut Vec<(*const ITEMIDLIST, POINT)>,
) {
    let mut movable = vec![false; current.len()];
    let mut pending = Vec::new();
    let mut candidates = Vec::new();
    for (index, origin) in returning {
        if origin == Some(occupied[index]) { continue; }
        movable[index] = true;
        candidates.push(index);
        if let Some(point) = origin { pending.push((index, point)); }
    }

    // Prefer free moves. Once stuck, trade temporary slots only among returning
    // rows, including rows without a saved origin. Each successful pass locks
    // at least one destination, so an impossible layout cannot spin.
    loop {
        let remaining = pending.len();
        pending.retain(|&(index, origin)| {
            if !slot_free(occupied, index, origin, icon_size) { return true; }
            occupied[index] = origin;
            movable[index] = false;
            positions.push((current[index].pidl(), origin));
            false
        });
        if pending.is_empty() { return; }
        if pending.len() == remaining { break; }
    }
    candidates.retain(|&index| movable[index]);
    while !pending.is_empty() {
        let remaining = pending.len();
        pending.retain(|&(index, origin)| {
            let mut blockers = occupied.iter().enumerate().filter_map(|(other, &point)| {
                (other != index && !slots_separate(point, origin, icon_size)).then_some(other)
            });
            if let Some(other) = blockers.next() {
                let spare = occupied[index];
                if !movable[other] || blockers.next().is_some()
                    || spare.x == i32::MAX || spare.y == i32::MAX
                    || !slots_separate(spare, origin, icon_size)
                    || occupied.iter().enumerate().any(|(i, &point)| {
                        i != index && i != other && !slots_separate(point, spare, icon_size)
                    })
                {
                    return true;
                }
                occupied[other] = spare;
            }
            occupied[index] = origin;
            movable[index] = false;
            false
        });
        if pending.len() == remaining { break; }
    }
    // One final position per PIDL, regardless of how many swaps it took.
    for index in candidates {
        if occupied[index] != current[index].position {
            positions.push((current[index].pidl(), occupied[index]));
        }
    }
}

fn restore_free_slots(
    current: &[Item],
    slots: &BTreeMap<String, POINT>,
    released: &[String],
    icon_size: u32,
) -> Vec<(*const ITEMIDLIST, POINT)> {
    let mut occupied: Vec<_> = current.iter().map(|row| row.position).collect();
    let returning = current.iter().enumerate().filter_map(|(index, row)| {
        let origin = slots.get(&row.name).copied();
        (origin.is_some() || released.binary_search(&row.name).is_ok()).then_some((index, origin))
    });
    let mut positions = Vec::new();
    append_free_slots(current, &mut occupied, returning, icon_size, &mut positions);
    positions
}

impl From<windows::core::HRESULT> for ApplyError {
    fn from(error: windows::core::HRESULT) -> Self {
        windows::core::Error::from_hresult(error).into()
    }
}

pub struct Item {
    pidl: Option<Pidl>,
    // The comparison key is not necessarily a valid filesystem path.
    pub name: String,
    parsing_name: String,
    pub position: POINT,
    position_known: bool,
}
impl Item {
    fn pidl(&self) -> *const ITEMIDLIST {
        self.pidl.as_ref().map_or(std::ptr::null(), Pidl::as_ptr)
    }

    fn saved_position(&self) -> Option<POINT> {
        // Explorer reports LONG_MAX until a newly added row has a real position.
        (self.position_known && self.position.x != i32::MAX && self.position.y != i32::MAX)
            .then_some(self.position)
    }
}

#[derive(PartialEq, Eq)]
struct RowRevision {
    id: Vec<u8>,
    position: (i32, i32),
}

fn changed_snapshot() -> windows::core::Error {
    windows::core::Error::new(
        windows::Win32::Foundation::ERROR_RETRY.to_hresult(),
        "桌面过滤清单在读取期间变化，暂不写入",
    )
}

fn pidl_data(row: &Item) -> Result<&[u8]> {
    row.pidl
        .as_ref()
        .and_then(|pidl| pidl.as_bytes().ok())
        .filter(|bytes| bytes.len() > size_of::<u16>())
        .ok_or_else(changed_snapshot)
}

fn row_revision(row: &Item) -> Result<RowRevision> {
    Ok(RowRevision {
        id: pidl_data(row)?.to_vec(),
        position: (row.position.x, row.position.y),
    })
}

fn validate_snapshot(before: &[RowRevision], after: &[RowRevision]) -> Result<()> {
    let ids: BTreeSet<_> = before.iter().map(|row| &row.id).collect();
    if before != after || ids.len() != before.len() || before.iter().any(|row| row.id.is_empty()) {
        return Err(changed_snapshot());
    }
    Ok(())
}

#[cfg(test)]
pub fn snapshot(folder: &IFolderView2) -> Result<Vec<Item>> {
    Ok(read_snapshot(folder, true)?.items)
}

struct Snapshot {
    items: Vec<Item>,
    revisions: Vec<RowRevision>,
}

// Compare every ordered PIDL even when Explorer sent no change notification.
// This path never supplies rows for writes. A single mismatch forces a full snapshot.
fn same_view(
    cached: &[RowRevision],
    mut count: impl FnMut() -> Result<i32>,
    mut matches: impl FnMut(i32, &[u8]) -> Result<bool>,
) -> Result<bool> {
    let initial = count()?;
    if usize::try_from(initial).ok() != Some(cached.len()) { return Ok(false); }
    for (index, previous) in (0..initial).zip(cached) {
        if !matches(index, &previous.id)? { return Ok(false); }
    }
    Ok(count()? == initial)
}

// Paint checks and sorted automatic layouts only need identities.
// Any plan that uses coordinates validates them on both passes.
fn read_snapshot(folder: &IFolderView2, positions: bool) -> Result<Snapshot> {
    let parent: IShellFolder = unsafe { folder.GetFolder()? };
    read_rows(folder, positions, |pidl, _| {
        unsafe {
            let item: IShellItem = SHCreateItemWithParent(None, &parent, pidl)?;
            let raw = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING)?;
            windows::checked::TaskMemWide::take_string(raw)
        }
    })
}

pub(super) fn view_id(folder: &IFolderView2, index: i32) -> Option<Vec<u8>> {
    let row = read_item(folder, index, false).ok()?;
    Some(pidl_data(&row).ok()?.to_vec())
}

fn read_item(folder: &IFolderView2, index: i32, positions: bool) -> Result<Item> {
    unsafe {
        let mut row = Item {
            pidl: Some(Pidl::new(folder.Item(index)?).map_err(|_| changed_snapshot())?),
            name: String::new(),
            parsing_name: String::new(),
            position_known: positions,
            position: POINT::default(),
        };
        if positions {
            row.position = folder.GetItemPosition(row.pidl())?;
        }
        Ok(row)
    }
}

fn read_rows(
    folder: &IFolderView2,
    positions: bool,
    mut name: impl FnMut(*const ITEMIDLIST, &[u8]) -> Result<String>,
) -> Result<Snapshot> {
    unsafe {
        let count = folder.ItemCount(SVGIO_ALLVIEW)?;
        let capacity = usize::try_from(count).map_err(|_| changed_snapshot())?;
        let mut result = Vec::with_capacity(capacity);
        let mut before = Vec::with_capacity(capacity);
        for index in 0..count {
            let mut row = read_item(folder, index, positions)?;
            let revision = row_revision(&row)?;
            row.parsing_name = name(row.pidl(), &revision.id)?;
            row.name = row.parsing_name.to_lowercase();
            result.push(row);
            before.push(revision);
        }
        // Names may invoke Shell extensions and reenter Explorer. Verify the
        // ordered PIDLs and any requested positions before using a write plan
        // or restoration baseline. These reads never freeze or mutate the view.
        let mut names = BTreeSet::new();
        if result.iter().any(|row| !row.name.is_empty() && !names.insert(row.name.as_str())) {
            return Err(changed_snapshot());
        }
        let count = folder.ItemCount(SVGIO_ALLVIEW)?;
        if usize::try_from(count).ok() != Some(result.len()) {
            return Err(changed_snapshot());
        }
        let mut after = Vec::with_capacity(result.len());
        for index in 0..count {
            after.push(row_revision(&read_item(folder, index, positions)?)?);
        }
        if folder.ItemCount(SVGIO_ALLVIEW)? != count {
            return Err(changed_snapshot());
        }
        validate_snapshot(&before, &after)?;
        Ok(Snapshot { items: result, revisions: before })
    }
}

#[derive(Default)]
pub struct Membership {
    placement: Option<placement::Check>,
    target: FilterTarget,
    recovery: RecoveryJournal,
    layout: LayoutState,
    // This cache may be discarded at any time. It never owns recovery data.
    clean_view: Option<Vec<RowRevision>>,
}

#[derive(Default)]
struct FilterTarget {
    desired: BTreeSet<String>,
    desktop_drops: Vec<DesktopDrop>,
    origins: Option<(OriginExchange, Vec<String>)>,
}

#[derive(Default)]
struct RecoveryJournal {
    hidden: BTreeMap<String, Item>,
    // Visible after preview or a partial restore. Keep their PIDLs for placement
    // without treating them as missing on the next recovery attempt.
    revealed: Vec<Item>,
    // Only managed slots survive preview and partial recovery.
    manual_restore_slots: Option<BTreeMap<String, POINT>>,
}

#[derive(Default, PartialEq, Eq)]
enum AutomaticOrder {
    #[default]
    Original,
    CheckVisible,
    Changed,
}

#[derive(Default)]
struct LayoutState {
    synced_origins: HashSet<String>,
    baseline: BTreeMap<String, POINT>,
    baseline_order: Vec<String>,
    automatic_order: AutomaticOrder,
    // Last verified peers before filtering. Partial releases can append rows
    // in a different order from the original, even without any user action.
    visible_order: HashMap<String, (usize, Option<POINT>)>,
    pending_sort: Option<Vec<SORTCOLUMN>>,
    manual_icon_size: Option<u32>,
    manual_metrics: Option<(i32, i32, u32)>,
    stale_snapshot: bool,
}

// Larger returns skip per-file existence probes before notifying Shell
// and use the view's normal full invalidation.
const SMALL_RETURN_LIMIT: usize = 16;

impl Membership {
    pub(super) fn return_ids(&self) -> Option<Vec<Vec<u8>>> {
        let hidden = &self.recovery.hidden;
        let desired = &self.target.desired;
        let count = hidden.len().checked_sub(desired.len())?;
        if !(1..=SMALL_RETURN_LIMIT).contains(&count) { return None; }
        // A mixed hide/release produces more candidates than the net change.
        let ids = hidden.iter()
            .filter(|(name, _)| !desired.contains(*name))
            .take(count + 1)
            .map(|(_, row)| Some(pidl_data(row).ok()?.to_vec()))
            .collect::<Option<Vec<_>>>()?;
        (ids.len() == count).then_some(ids)
    }

    pub fn has_targets(&self) -> bool {
        !self.target.desired.is_empty()
    }

    pub fn set_desired(&mut self, names: &[String], mut drops: Vec<DesktopDrop>) {
        self.cancel_position();
        self.clean_view = None;
        self.target.origins = None;
        self.target.desired = names.iter().map(|name| name.to_lowercase()).collect();
        let mut seen = BTreeSet::new();
        // A newer drop takes precedence for an item. Keep the other offsets
        // relative to their original cursor, even if the original anchor moved.
        for drop in drops.iter_mut().rev() {
            drop.items.retain_mut(|item| {
                item.name = item.name.to_lowercase();
                !self.target.desired.contains(&item.name) && seen.insert(item.name.clone())
            });
        }
        self.target.desktop_drops.retain_mut(|drop| {
            drop.items.retain(|item| !self.target.desired.contains(&item.name) && !seen.contains(&item.name));
            !drop.items.is_empty()
        });
        self.target.desktop_drops.extend(drops.into_iter().filter(|drop| !drop.items.is_empty()));
    }

    pub(super) fn exchange_origins(&mut self, names: &[String], exchange: OriginExchange) {
        if names.len() == self.target.desired.len() {
            self.target.origins = Some((exchange, names.iter().map(|name| name.to_lowercase()).collect()));
        }
    }

    pub fn paint_is_clean(&mut self, folder: &IFolderView2) -> std::result::Result<bool, ApplyError> {
        self.check_paint(|cached| {
            same_view(cached, || unsafe { folder.ItemCount(SVGIO_ALLVIEW) }, |index, id| {
                Ok(pidl_data(&read_item(folder, index, false)?)? == id)
            })
        }, || read_snapshot(folder, false))
    }

    fn check_paint(
        &mut self,
        unchanged: impl FnOnce(&[RowRevision]) -> Result<bool>,
        read: impl FnOnce() -> Result<Snapshot>,
    ) -> std::result::Result<bool, ApplyError> {
        let failure = |error| ApplyError { error, before_write: true, stage: Stage::Snapshot };
        // A verified clean view belongs to one desired set. Consume it on
        // mismatch or error so no failed check can authorize a later paint.
        if let Some(cached) = self.clean_view.take() {
            let clean = unchanged(&cached).map_err(failure)?;
            if clean { self.clean_view = Some(cached); }
            return Ok(clean);
        }
        if self.target.desired.is_empty() || !self.target.desktop_drops.is_empty()
            || !self.has_baseline() || self.recovery.hidden.keys().any(|name| !self.target.desired.contains(name)) {
            return Ok(false);
        }
        let current = read().map_err(failure)?;
        if current.items.iter().any(|row| self.target.desired.contains(&row.name)) {
            return Ok(false);
        }
        self.clean_view = Some(current.revisions);
        Ok(true)
    }

    fn needs_position_restore(&self, current: &[Item], added: bool) -> bool {
        // New rows may need their original auto-arrange order even when their
        // current coordinates happen to match. Otherwise leave equal positions alone.
        added
            || current.iter().any(|row| {
                self.layout.baseline
                    .get(&row.name)
                    .is_some_and(|point| point.x != row.position.x || point.y != row.position.y)
            })
    }

    fn has_baseline(&self) -> bool {
        !self.layout.baseline.is_empty() || !self.layout.baseline_order.is_empty()
    }

    fn remember_manual_slots(&mut self) {
        self.recovery.manual_restore_slots.get_or_insert_with(|| self.recovery.hidden.iter()
            .filter_map(|(name, row)| Some((name.clone(), row.saved_position()?))).collect());
    }

    fn automatic_positions(&self, current: &[Item]) -> Vec<(*const ITEMIDLIST, POINT)> {
        // Auto-arrange insertion depends on the order of the position batch.
        let rows: HashMap<_, _> = current.iter().map(|row| (row.name.as_str(), row)).collect();
        self.layout.baseline_order.iter().filter_map(|name| {
            let row = rows.get(name.as_str())?;
            Some((row.pidl(), *self.layout.baseline.get(name)?))
        }).collect()
    }

    fn released_positions(
        &self,
        current: &[Item],
        release: &[String],
        icon_size: u32,
        mut area: impl FnMut(&DesktopDrop) -> Option<DropArea>,
    ) -> Vec<(*const ITEMIDLIST, POINT)> {
        let indices: BTreeMap<_, _> = current.iter().enumerate()
            .map(|(index, row)| (row.name.as_str(), index)).collect();
        let mut occupied: Vec<_> = current.iter().map(|row| row.position).collect();
        let mut positions = Vec::new();
        for drop in &self.target.desktop_drops {
            let Some(area) = area(drop) else { continue; };
            let items: Vec<_> = drop.items.iter().filter_map(|item| {
                let index = *indices.get(item.name.as_str())?;
                let offset = POINT {
                    x: (item.offset[0] * area.step.x as f32).round() as i32,
                    y: (item.offset[1] * area.step.y as f32).round() as i32,
                };
                Some((index, offset))
            }).collect();
            if items.is_empty() {
                continue;
            }
            let moving: BTreeSet<_> = items.iter().map(|&(index, _)| index).collect();
            let stationary: Vec<_> = occupied.iter().enumerate()
                .filter_map(|(index, &point)| (!moving.contains(&index)).then_some(point)).collect();
            let offsets: Vec<_> = items.iter().map(|&(_, offset)| offset).collect();
            let Some(targets) = area.place(icon_size, &offsets, &stationary) else {
                continue;
            };
            for ((index, _), target) in items.into_iter().zip(targets) {
                let here = occupied[index];
                if here.x != target.x || here.y != target.y {
                    occupied[index] = target;
                    positions.push((current[index].pidl(), target));
                }
            }
        }
        let dropped: BTreeSet<_> = self.target.desktop_drops.iter().flat_map(|drop| &drop.items)
            .map(|item| item.name.as_str()).collect();
        let returning = release.iter()
            .filter(|name| !dropped.contains(name.as_str()))
            .filter_map(|name| {
                let index = *indices.get(name.as_str())?;
                Some((index, self.recovery.hidden[name].saved_position()))
            });
        append_free_slots(current, &mut occupied, returning, icon_size, &mut positions);
        positions
    }

    pub fn replace_identity(&mut self, old: &str, parsing_name: &str) -> Result<()> {
        self.clean_view = None;
        let old = old.to_lowercase();
        let new = parsing_name.to_lowercase();
        if !self.target.desired.contains(&old) {
            return Ok(());
        }
        let pidl = Pidl::parse(parsing_name.as_ref())?;
        let manual_slot = self.recovery.manual_restore_slots.as_mut().and_then(|slots| {
            let position = slots.remove(&old)?;
            slots.insert(new.clone(), position);
            Some(position)
        });
        let position = manual_slot
            .or_else(|| self.recovery.hidden.get(&old).and_then(Item::saved_position))
            .or_else(|| self.layout.baseline.get(&old).copied());
        self.recovery.hidden.remove(&old);
        self.recovery.revealed.retain(|row| row.name != old);
        self.recovery.hidden.insert(
            new.clone(),
            Item {
                pidl: Some(pidl),
                name: new.clone(),
                parsing_name: parsing_name.to_owned(),
                position_known: position.is_some(),
                position: position.unwrap_or_default(),
            },
        );
        self.target.desired.remove(&old);
        if self.layout.synced_origins.remove(&old) {
            self.layout.synced_origins.insert(new.clone());
        }
        self.target.desired.insert(new.clone());
        if let Some(position) = self.layout.baseline.remove(&old) {
            self.layout.baseline.insert(new.clone(), position);
        }
        for name in &mut self.layout.baseline_order {
            if *name == old {
                *name = new.clone();
            }
        }
        Ok(())
    }
    pub fn layout_gesture(&mut self) {
        // The same messages also end a marquee, a drag into a pane or Refresh.
        // Defer the decision until we have a validated view, outside the window
        // callback. Never downgrade an explicit external sort.
        if self.layout.automatic_order == AutomaticOrder::Original && !self.layout.baseline.is_empty() {
            self.layout.automatic_order = AutomaticOrder::CheckVisible;
        }
    }

    fn check_visible_order(&mut self, rows: &[Item]) {
        if self.layout.automatic_order != AutomaticOrder::CheckVisible { return; }
        // Compare only surviving desktop rows. New icons, rows entering a pane
        // and AddObject's temporary insertion order say nothing about a sort.
        let peers = rows.iter()
            .filter(|row| !self.target.desired.contains(&row.name)
                && !self.recovery.hidden.contains_key(&row.name))
            .filter_map(|row| Some((row, self.layout.visible_order.get(&row.name)?)));
        let reordered = !peers.clone().map(|(_, (index, _))| *index).is_sorted();
        // The desktop fills down each column. DefView can move icons without
        // renumbering their indices, so also compare the visible slot order.
        let mut slots: Vec<_> = peers.filter_map(|(row, (_, old))| {
            let now = row.saved_position()?;
            let old = old.as_ref()?;
            Some(((now.x, now.y), (old.x, old.y)))
        }).collect();
        slots.sort_unstable();
        self.layout.automatic_order = if reordered || !slots.iter().map(|(_, old)| old).is_sorted() {
            AutomaticOrder::Changed
        } else {
            AutomaticOrder::Original
        };
    }

    pub fn user_changed_layout(&mut self) {
        self.layout.automatic_order = AutomaticOrder::Changed;
    }

    pub fn display_changed(&mut self) {
        self.cancel_position();
        // Old pixel coordinates may no longer be on a connected display.
        self.user_changed_layout();
        self.layout.visible_order.clear();
        self.target.origins = None;
        self.layout.stale_snapshot = true;
        self.layout.synced_origins.clear();
        self.layout.manual_icon_size = None;
        self.layout.manual_metrics = None;
        self.layout.baseline.clear();
        self.recovery.manual_restore_slots = None;
        self.recovery.revealed.clear();
        for row in self.recovery.hidden.values_mut() {
            row.position_known = false;
        }
    }
}

fn exists(name: &str) -> Result<bool> {
    if name.starts_with("::{") {
        return Ok(true);
    }
    // No file content is opened. A deleted/renamed file must never be resurrected
    // as a stale Shell item when its membership is released.
    let wide = windows_sys::wide(name);
    unsafe {
        let attributes = windows_sys::Win32::Storage::FileSystem::GetFileAttributesW(wide.as_ptr());
        if attributes != windows_sys::Win32::Storage::FileSystem::INVALID_FILE_ATTRIBUTES {
            Ok(true)
        } else {
            missing_or_error(windows_sys::Win32::Foundation::GetLastError())
        }
    }
}

fn missing_or_error(code: u32) -> Result<bool> {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    match code {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(false),
        _ => Err(windows::core::Error::from_hresult(if code == 0 {
            windows::Win32::Foundation::E_FAIL
        } else { windows::core::WIN32_ERROR(code).to_hresult() })),
    }
}

#[cfg(test)]
mod native_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FaultView {
        visible: BTreeSet<String>,
        reverse_order: bool,
        missing: BTreeSet<String>,
        unknown: bool,
        unknown_names: BTreeSet<String>,
        failed_add_names: BTreeSet<String>,
        add_error: bool,
        add_noop: bool,
        remove_error_after_write: bool,
        remove_noop: bool,
        reads: usize,
        fail_read: Option<usize>,
        fail_verify: bool,
        verify_reads: usize,
        fail_verify_at: Option<usize>,
        fail_position: bool,
        layout_reads: usize,
        changing_reads: usize,
        fail_layout: bool,
        manual_icon_size: Option<u32>,
        external_arrangement: bool,
        manual_metrics: Option<(i32, i32, u32)>,
        sort: Vec<SORTCOLUMN>,
        sort_writes: Vec<Vec<SORTCOLUMN>>,
        fail_sort: BTreeSet<usize>,
        last_known: BTreeSet<String>,
        positions: BTreeMap<String, POINT>,
        position_batches: Vec<Vec<(i32, i32)>>,
    }
    fn row(name: &str) -> Item {
        Item {
            name: name.into(),
            parsing_name: name.into(),
            pidl: None,
            position_known: true,
            position: POINT::default(),
        }
    }
    impl FaultView {
        fn rows(&self) -> impl Iterator<Item = Item> + '_ {
            self.visible.iter().map(|name| {
                let mut item = row(name);
                item.position = self.positions.get(name).copied().unwrap_or_default();
                item
            })
        }
    }
    impl View for FaultView {
        fn contains_icon(&self, point: POINT, _: u32) -> bool {
            (0..1920).contains(&point.x) && (0..1080).contains(&point.y)
        }
        fn present(&mut self, targets: &[&Item], known: &[Item]) -> Result<BTreeSet<String>> {
            self.last_known = known.iter().map(|item| item.name.clone()).collect();
            self.verify_reads += 1;
            if self.fail_verify || self.fail_verify_at == Some(self.verify_reads) { return Err(windows::Win32::Foundation::E_FAIL.into()); }
            Ok(targets.iter().filter(|row| self.visible.contains(&row.name)).map(|row| row.name.clone()).collect())
        }
        fn snapshot(&mut self, positions: bool) -> Result<Vec<Item>> {
            self.reads += 1;
            if self.fail_read == Some(self.reads) { return Err(windows::Win32::Foundation::E_FAIL.into()); }
            let mut rows: Vec<_> = self.rows().map(|mut row| {
                row.position_known = positions;
                row
            }).collect();
            if self.reverse_order { rows.reverse(); }
            Ok(rows)
        }
        fn release_layout(&mut self, current: &[Item], released: &[&Item]) -> Result<Vec<Item>> {
            self.layout_reads += 1;
            if self.layout_reads <= self.changing_reads { return Err(changed_snapshot()); }
            if self.fail_layout { return Err(windows::Win32::Foundation::E_FAIL.into()); }
            let known: BTreeSet<_> = current.iter().chain(released.iter().copied())
                .map(|item| item.name.as_str()).collect();
            Ok(self.rows().map(|mut item| {
                if !known.contains(item.name.as_str()) {
                    item.name.clear();
                }
                item
            }).collect())
        }
        fn exists(&mut self, name: &str) -> Result<bool> {
            if self.unknown || self.unknown_names.contains(name) { return Err(windows::Win32::Foundation::E_ACCESSDENIED.into()); }
            Ok(!self.missing.contains(name))
        }
        fn add(&mut self, row: &Item) -> Result<()> {
            if self.add_error || self.failed_add_names.contains(&row.name) { return Err(windows::Win32::Foundation::E_FAIL.into()); }
            if !self.add_noop { self.visible.insert(row.name.clone()); }
            Ok(())
        }
        fn remove(&mut self, row: &Item) -> Result<()> {
            if !self.remove_noop { self.visible.remove(&row.name); }
            if self.remove_error_after_write { return Err(windows::Win32::Foundation::E_FAIL.into()); }
            Ok(())
        }
        fn position(&mut self, rows: &[(*const ITEMIDLIST, POINT)]) -> Result<()> {
            if self.fail_position { return Err(windows::Win32::Foundation::E_FAIL.into()); }
            self.position_batches.push(rows.iter().map(|(_, point)| (point.x, point.y)).collect());
            Ok(())
        }
        fn sort_columns(&self) -> Vec<SORTCOLUMN> { self.sort.clone() }
        fn set_sort_columns(&mut self, columns: &[SORTCOLUMN]) -> Result<()> {
            self.sort_writes.push(columns.to_vec());
            if self.fail_sort.contains(&self.sort_writes.len()) {
                return Err(windows::Win32::Foundation::E_FAIL.into());
            }
            self.sort = columns.to_vec();
            Ok(())
        }
        fn manual_metrics(&self) -> Option<(i32, i32, u32)> { self.manual_metrics }
        fn layout_mode(&mut self) -> LayoutMode {
            if self.external_arrangement { return LayoutMode::Unmanaged; }
            self.manual_icon_size.map_or(LayoutMode::Automatic, LayoutMode::Manual)
        }
        fn drop_area(&mut self, drop: &DesktopDrop, _: u32) -> Option<DropArea> {
            Some(DropArea {
                cursor: POINT { x: drop.x, y: drop.y },
                bounds: RECT { left: -800, top: 0, right: 800, bottom: 600 },
                step: POINT { x: 64, y: 64 },
            })
        }
    }
    fn hidden() -> Membership {
        let mut membership = Membership::default();
        membership.recovery.hidden.insert("a".into(), row("a"));
        membership
    }
    fn desktop_drop(x: i32, y: i32, items: &[(&str, [f32; 2])]) -> DesktopDrop {
        DesktopDrop {
            x,
            y,
            items: items.iter().map(|&(name, offset)| super::super::wire::DesktopDropItem {
                name: name.into(), offset,
            }).collect(),
        }
    }
    #[test]
    fn manual_adds_and_positioning_share_a_single_turn() {
        let mut members = hidden();
        members.recovery.hidden.insert("b".into(), row("b"));
        members.layout.baseline.insert("a".into(), POINT::default());
        let mut view = FaultView { manual_icon_size: Some(32), ..Default::default() };
        let pending = members.advance(&mut view, Goal::Restore, None, || {}, || true).unwrap();
        assert!(pending.is_none());
        assert_eq!(view.visible.len(), 2);
        assert!(members.recovery.hidden.is_empty());
    }

    #[test]
    fn cancelled_batch_recovers_only_issued_writes() {
        let all: BTreeSet<String> = (0..12).map(|i| format!("row-{i:02}")).collect();
        for stop in 1..12 {
            let mut view = FaultView { visible: all.clone(), ..Default::default() };
            let mut members = Membership::default();
            members.set_desired(&all.iter().cloned().collect::<Vec<_>>(), vec![]);
            let mut pending = None;
            for _ in 0..stop {
                pending = members.advance(&mut view, Goal::Filter, pending, || {}, || true).unwrap();
                assert!(pending.is_some());
            }
            drop(pending);
            assert_eq!(members.recovery.hidden.len(), stop);
            assert_eq!(view.visible.len(), all.len() - stop);
            members.restore_view(&mut view).unwrap();
            assert_eq!(view.visible, all);
            assert!(members.recovery.hidden.is_empty());
        }
    }

    #[test]
    fn interrupted_release_keeps_the_whole_journal_until_verified() {
        let mut members = hidden();
        for name in ["b", "c", "d"] {
            members.recovery.hidden.insert(name.into(), row(name));
        }
        let mut view = FaultView::default();
        let pending = members.advance(&mut view, Goal::Preview, None, || {}, || true).unwrap();
        assert!(pending.is_some());
        assert_eq!(members.recovery.hidden.len(), 4);
        assert_eq!(view.visible.len(), 1);
        drop(pending);
        let mut pending = members.advance(&mut view, Goal::Restore, None, || {}, || true).unwrap();
        assert!(pending.is_some());
        // A refresh makes a previously confirmed row disappear between slices.
        view.visible.remove("a");
        let error = loop {
            match members.advance(&mut view, Goal::Restore, pending, || {}, || true) {
                Ok(Some(batch)) => pending = Some(batch),
                Ok(None) => panic!("the missing row must stay recoverable"),
                Err(error) => break error,
            }
        };
        assert_eq!(error.stage, Stage::VerifyAdd);
        assert_eq!(members.recovery.hidden.keys().cloned().collect::<Vec<_>>(), ["a"]);
        members.restore_view(&mut view).unwrap();
        assert_eq!(view.visible.len(), 4);
    }

    #[test]
    fn changed_sort_between_slices_wins_and_reinserted_rows_force_retry() {
        let mut members = hidden();
        let mut view = FaultView {
            visible: ["b".into(), "c".into(), "d".into()].into(),
            sort: vec![SORTCOLUMN { direction: SORT_ASCENDING, ..Default::default() }],
            ..Default::default()
        };
        members.set_desired(&["b".into(), "c".into()], vec![]);
        let pending = members.advance(&mut view, Goal::Filter, None, || {}, || true).unwrap();
        assert!(pending.is_some() && view.visible.contains("a"));
        view.sort[0].direction = SORT_DESCENDING;
        let pending = members.advance(&mut view, Goal::Filter, pending, || {}, || true).unwrap();
        assert!(pending.is_some() && !view.visible.contains("c"));
        assert!(view.sort_writes.is_empty());
        view.visible.insert("c".into());
        let error = members.advance(&mut view, Goal::Filter, pending, || {}, || true).err().unwrap();
        assert_eq!(error.stage, Stage::VerifyRemove);
        members.apply_view(&mut view, false, || {}).unwrap();
        assert_eq!(view.visible, ["a".into(), "d".into()].into());
        members.restore_view(&mut view).unwrap();
        assert_eq!(view.visible.len(), 4);
    }

    #[test]
    fn paint_check_only_skips_transactions_with_no_membership_work() {
        let mut membership = hidden();
        membership.set_desired(&["a".into()], vec![]);
        let no_cache = |_: &[RowRevision]| panic!("stale cache");
        let no_read = || panic!("unexpected name resolution");
        let snapshot = |name: &str| Ok(Snapshot {
            items: vec![row(name)],
            revisions: vec![RowRevision { id: name.as_bytes().to_vec(), position: (0, 0) }],
        });
        assert!(!membership.check_paint(no_cache, no_read).unwrap());
        membership.layout.baseline.insert("a".into(), POINT { x: 10, y: 20 });
        assert!(membership.check_paint(no_cache, || snapshot("other")).unwrap());
        for _ in 0..120 {
            assert!(membership.check_paint(|ids| same_view(ids, || Ok(1), |_, id| Ok(id == b"other")), no_read).unwrap());
        }
        // Same count, but Explorer silently brought the hidden item back.
        assert!(!membership.check_paint(|ids| same_view(ids, || Ok(1), |_, id| Ok(id == b"a")), no_read).unwrap());
        assert!(!membership.check_paint(no_cache, || snapshot("a")).unwrap());
        assert!(membership.check_paint(no_cache, || snapshot("new")).unwrap());
        membership.set_desired(&["a".into(), "new".into()], vec![]);
        assert!(!membership.check_paint(no_cache, || snapshot("new")).unwrap());
        assert!(membership.check_paint(no_cache, || snapshot("other")).unwrap());
        let error = membership.check_paint(|_| Err(changed_snapshot()), no_read).unwrap_err();
        assert!(error.before_write && error.retryable());
        assert_eq!(error.stage, Stage::Snapshot);
        assert!(membership.clean_view.is_none());
        membership.set_desired(&[], vec![]);
        assert!(!membership.check_paint(no_cache, no_read).unwrap());
        assert!(membership.recovery.hidden.contains_key("a"));
        assert_eq!(membership.layout.baseline["a"].x, 10);
    }

    #[test]
    fn cached_paint_detects_reorder_and_mutation_during_enumeration() {
        let rows = [1, 2].map(|id| RowRevision { id: vec![id], position: (0, 0) });
        assert!(!same_view(&rows, || Ok(1), |_, _| unreachable!()).unwrap());
        assert!(!same_view(&rows, || Ok(2), |i, id| Ok(id == [if i == 0 { 2 } else { 1 }])).unwrap());
        let mut counts = [2, 3].into_iter();
        assert!(!same_view(&rows, || Ok(counts.next().unwrap()), |_, _| Ok(true)).unwrap());
    }

    #[test]
    fn release_and_exit_check_the_original_path_even_when_case_folding_expands_it() {
        let path = "İstanbul.txt";
        let id = path.to_lowercase();
        assert_ne!(id, path);
        for exiting in [false, true] {
            let mut membership = Membership::default();
            let mut item = row(&id);
            item.parsing_name = path.into();
            membership.recovery.hidden.insert(id.clone(), item);
            let mut view = FaultView { missing: [id.clone()].into(), ..Default::default() };
            if exiting {
                membership.restore_view(&mut view).unwrap();
            } else {
                membership.apply_view(&mut view, false, || {}).unwrap();
            }
            assert!(view.visible.contains(&id));
        }
    }

    #[test]
    fn return_notifications_skip_kept_virtual_and_deleted_items() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        let kept = file("kept.txt");
        let released = file("returned.txt");
        let deleted = file("missing.txt");
        std::fs::write(&kept, []).unwrap();
        std::fs::write(&released, []).unwrap();
        let mut membership = Membership::default();
        for name in [kept.as_str(), &released, &deleted, "::{virtual}"] {
            let mut item = row(name);
            item.name = name.to_lowercase();
            membership.recovery.hidden.insert(item.name.clone(), item);
        }
        membership.set_desired(&[kept], vec![]);
        let mut calls = Vec::new();
        let pending = membership.discover(Goal::Filter, |path| calls.push(path.to_owned()));
        assert_eq!(calls, [dir.path().to_string_lossy()]);
        let Some(Batch::Discover { ref names, .. }) = pending else { panic!("missing return probe") };
        assert_eq!(names, &[released.to_lowercase()]);
        let batch = pending.unwrap();
        assert!(batch.deadline().is_some());
        membership.cancel_batch(&batch);
        assert_eq!(membership.recovery.hidden.len(), 4, "a notification is not proof of visibility");
    }

    #[test]
    fn bulk_returns_notify_each_desktop_source_once() {
        let mut membership = Membership::default();
        for folder in [r"C:\Desktop", r"C:\Public\Desktop"] {
            for index in 0..SMALL_RETURN_LIMIT {
                let name = format!(r"{folder}\file-{index}.txt");
                membership.recovery.hidden.insert(name.clone(), row(&name));
            }
        }
        let mut calls = Vec::new();
        let pending = membership.discover(Goal::Restore, |path| calls.push(path.to_owned()));
        calls.sort();
        assert_eq!(calls, [r"C:\Desktop", r"C:\Public\Desktop"]);
        let Some(Batch::Discover { names, .. }) = pending else { panic!("missing return probe") };
        assert_eq!(names.len(), 2 * SMALL_RETURN_LIMIT);
    }

    #[test]
    fn existence_only_discards_confirmed_missing_files() {
        for code in [2, 3] { assert!(!missing_or_error(code).unwrap()); }
        for code in [5, 32, 53, 64, 121, 0] { assert!(missing_or_error(code).is_err()); }
        let mut membership = hidden();
        let mut view = FaultView { unknown: true, ..Default::default() };
        let error = membership.apply_view(&mut view, false, || {}).unwrap_err();
        assert_eq!(error.stage, Stage::Existence);
        assert!(membership.recovery.hidden.contains_key("a"));
        view.unknown = false;
        view.missing.insert("a".into());
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert!(membership.recovery.hidden.is_empty());
        assert!(view.visible.is_empty());
    }
    #[test]
    fn failed_or_noop_add_retains_pidl_until_presence_is_verified() {
        for noop in [false, true] {
            let mut membership = hidden();
            let mut view = FaultView { add_error: !noop, add_noop: noop, ..Default::default() };
            let error = membership.apply_view(&mut view, false, || {}).unwrap_err();
            assert_eq!(error.stage, if noop { Stage::VerifyAdd } else { Stage::Add });
            assert!(membership.recovery.hidden.contains_key("a"));
            // Delayed Shell enumeration or Refresh eventually exposes the item.
            view.visible.insert("a".into());
            membership.apply_view(&mut view, false, || {}).unwrap();
            assert!(membership.recovery.hidden.is_empty());
        }
    }
    #[test]
    fn failed_remove_after_mutation_remains_recoverable() {
        let mut membership = Membership::default();
        membership.target.desired.insert("a".into());
        let mut view = FaultView { visible: ["a".into(), "unrelated".into()].into(), remove_error_after_write: true, ..Default::default() };
        let error = membership.apply_view(&mut view, false, || {}).unwrap_err();
        assert_eq!(error.stage, Stage::Remove);
        assert!(!error.before_write);
        assert!(!view.visible.contains("a"));
        assert!(membership.recovery.hidden.contains_key("a"));
        membership.target.desired.clear();
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert!(view.visible.contains("a"));
        assert!(view.visible.contains("unrelated"));
        assert!(membership.recovery.hidden.is_empty());
    }
    #[test]
    fn successful_noop_remove_is_not_acknowledged_as_filtered() {
        let mut membership = Membership::default();
        membership.target.desired.insert("a".into());
        let mut view = FaultView { visible: ["a".into()].into(), remove_noop: true, ..Default::default() };
        let error = membership.apply_view(&mut view, false, || {}).unwrap_err();
        assert_eq!(error.stage, Stage::VerifyRemove);
        assert!(membership.recovery.hidden.contains_key("a"));
        membership.target.desired.clear();
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert!(membership.recovery.hidden.is_empty());
        assert!(view.visible.contains("a"));
    }
    #[test]
    fn read_failure_after_add_retains_release_records() {
        let mut membership = hidden();
        let mut view = FaultView { fail_verify: true, ..Default::default() };
        let error = membership.apply_view(&mut view, false, || {}).unwrap_err();
        assert_eq!(error.stage, Stage::VerifyAdd);
        assert!(!error.before_write);
        assert!(membership.recovery.hidden.contains_key("a"));
        assert!(view.visible.contains("a"));
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert!(membership.recovery.hidden.is_empty());
    }
    #[test]
    fn layout_failure_does_not_keep_visibility_recovery_alive() {
        for fail_read in [None, Some(1)] {
            let mut membership = hidden();
            membership.layout.baseline.insert("a".into(), POINT { x: 20, y: 30 });
            membership.layout.baseline_order.push("a".into());
            let mut view = FaultView { fail_position: true, fail_read, ..Default::default() };
            assert_eq!(membership.restore_view(&mut view).unwrap_err().stage, Stage::Position);
            assert!(membership.recovery.hidden.is_empty());
            assert!(view.visible.contains("a"));
            membership.restore_view(&mut view).unwrap();
        }
    }
    #[test]
    fn recovery_restores_members_even_when_all_layout_reads_fail() {
        let mut membership = hidden();
        let mut view = FaultView { fail_read: Some(1), ..Default::default() };
        membership.restore_view(&mut view).unwrap();
        assert!(view.visible.contains("a"));
        assert!(membership.recovery.hidden.is_empty());
        assert_eq!(view.reads, 0);
    }
    #[test]
    fn recovery_keeps_unverified_members_and_can_retry() {
        for (unknown, noop, verify) in [(true, false, false), (false, true, false), (false, false, true)] {
            let mut membership = hidden();
            let mut view = FaultView { unknown, add_noop: noop, fail_verify: verify, ..Default::default() };
            assert!(membership.restore_view(&mut view).is_err());
            assert!(membership.recovery.hidden.contains_key("a"));
            view.unknown = false;
            view.add_noop = false;
            view.fail_verify = false;
            membership.restore_view(&mut view).unwrap();
            assert!(membership.recovery.hidden.is_empty());
            assert!(view.visible.contains("a"));
        }
    }
    #[test]
    fn recovery_retains_records_when_verification_fails_after_add() {
        let mut membership = hidden();
        let mut view = FaultView { fail_verify_at: Some(2), ..Default::default() };
        assert_eq!(membership.restore_view(&mut view).unwrap_err().stage, Stage::VerifyAdd);
        assert!(view.visible.contains("a"));
        assert!(membership.recovery.hidden.contains_key("a"));
        membership.restore_view(&mut view).unwrap();
        assert!(membership.recovery.hidden.is_empty());
    }
    #[test]
    fn one_failed_member_does_not_block_healthy_or_deleted_members() {
        for existence_error in [false, true] {
            let mut membership = hidden();
            for name in ["b", "c", "d"] { membership.recovery.hidden.insert(name.into(), row(name)); }
            let mut view = FaultView { visible: ["d".into()].into(), missing: ["c".into()].into(), ..Default::default() };
            if existence_error { view.unknown_names.insert("a".into()); }
            else { view.failed_add_names.insert("a".into()); }
            assert!(membership.restore_view(&mut view).is_err());
            assert_eq!(membership.recovery.hidden.keys().cloned().collect::<Vec<_>>(), vec!["a"]);
            assert_eq!(view.visible, ["b".into(), "d".into()].into());
            view.unknown_names.clear();
            view.failed_add_names.clear();
            membership.restore_view(&mut view).unwrap();
            assert!(membership.recovery.hidden.is_empty());
            assert_eq!(view.visible, ["a".into(), "b".into(), "d".into()].into());
        }
    }
    #[test]
    fn empty_recovery_does_not_wait_for_unreadable_layout() {
        let mut membership = Membership::default();
        membership.layout.baseline.insert("a".into(), POINT::default());
        let mut view = FaultView { fail_read: Some(1), ..Default::default() };
        assert_eq!(membership.restore_view(&mut view).unwrap_err().stage, Stage::Position);
        membership.restore_view(&mut view).unwrap();
        assert_eq!(view.reads, 1);
    }
    #[test]
    fn presence_index_skips_known_rows_and_falls_back_for_unfamiliar_pidls() {
        let _sta = luciddesk_shell::ShellApartment::initialize_sta().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let make = |leaf: &str| {
            let path = temp.path().join(leaf);
            std::fs::write(&path, []).unwrap();
            let name = path.to_string_lossy();
            let mut item = row(&name);
            item.pidl = Some(Pidl::parse(path.as_os_str()).unwrap());
            item
        };
        let target = make("目标 📂.txt");
        let known = [make("other.txt")];
        let clean: Vec<_> = (0..500_u32).map(|n| RowRevision { id: n.to_le_bytes().to_vec(), position: (0, 0) }).collect();
        let index = PresenceIndex::build(&[&target], &known, &clean).unwrap();
        let mut present = BTreeSet::new();
        for row in &clean {
            index.observe(&row.id, &mut present, |_| panic!("unexpected Shell comparison"));
        }
        index.observe(pidl_data(&known[0]).unwrap(), &mut present, |_| unreachable!());
        assert!(present.is_empty());
        index.observe(pidl_data(&target).unwrap(), &mut present, |_| unreachable!());
        assert_eq!(present, [target.name.clone()].into());
        let mut calls = 0;
        index.observe(b"unknown", &mut present, |_| calls += 1);
        assert_eq!(calls, 1);
    }

    #[test]
    fn removal_verification_does_not_read_layout_again() {
        let mut membership = Membership::default();
        membership.target.desired.insert("a".into());
        let mut view = FaultView { visible: ["a".into(), "unrelated".into()].into(), fail_read: Some(2), ..Default::default() };
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert_eq!(view.reads, 1);
        assert_eq!(view.visible, ["unrelated".into()].into());
    }
    #[test]
    fn verification_failure_retains_desired_membership_for_retry() {
        let mut membership = Membership::default();
        membership.target.desired.insert("a".into());
        let mut view = FaultView { visible: ["a".into()].into(), fail_verify: true, ..Default::default() };
        let error = membership.apply_view(&mut view, false, || {}).unwrap_err();
        assert!(error.retryable());
        assert!(!error.before_write);
        view.fail_verify = false;
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert!(membership.recovery.hidden.contains_key("a"));
        assert!(membership.target.desired.contains("a"));
    }
    #[test]
    fn batch_validation_allows_unrelated_items_and_preserves_other_members() {
        let mut membership = hidden();
        membership.recovery.hidden.insert("b".into(), row("b"));
        membership.target.desired.insert("b".into());
        let mut view = FaultView { visible: ["unrelated".into()].into(), ..Default::default() };
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert!(!membership.recovery.hidden.contains_key("a"));
        assert!(membership.recovery.hidden.contains_key("b"));
        assert_eq!(view.visible, ["a".into(), "unrelated".into()].into());
    }
    #[test]
    fn persistent_slots_require_a_manual_matching_view_and_never_override_a_live_record() {
        use crate::filter::client::test_windows::Window;
        let controller = Window::new();
        let names = ["b".to_owned(), "A".to_owned()];
        let saved = [Some([i32::MAX, 50]), Some([125, 50])];
        for size in [None, Some(48), Some(32)] {
            let mut membership = Membership::default();
            let mut view = FaultView {
                manual_icon_size: size,
                visible: ["a".into(), "b".into(), "other".into()].into(),
                positions: [("a".into(), POINT { x: 225, y: 50 }), ("b".into(), POINT { x: 325, y: 50 })].into(),
                ..Default::default()
            };
            let attach = |members: &mut Membership, seq, points: &[Option<[i32; 2]>]| {
                let client = OriginExchange::publish(controller.hwnd, seq, 32, points).unwrap();
                members.set_desired(&names, vec![]);
                members.exchange_origins(&names, OriginExchange::open(controller.hwnd, controller.hwnd, seq, 2).unwrap());
                client
            };
            let client = attach(&mut membership, 1, &saved);
            membership.apply_view(&mut view, false, || {}).unwrap();
            assert_eq!(view.visible, ["other".into()].into());
            assert_eq!(view.position_batches.len(), 0);
            if size != Some(32) {
                assert!(client.confirmed().is_none());
                assert_eq!(membership.recovery.hidden["a"].position.x, 225);
                continue;
            }
            let actual = vec![Some([325, 50]), Some([125, 50])];
            assert_eq!(client.confirmed().unwrap(), actual);
            // Even an explicit repeat with a different hint cannot redefine a
            // position that was captured before the Shell refreshed its rows.
            view.visible.insert("a".into());
            let client = attach(&mut membership, 2, &[None, Some([825, 50])]);
            membership.apply_view(&mut view, false, || {}).unwrap();
            assert_eq!(client.confirmed().unwrap(), actual);
            view.manual_icon_size = Some(64);
            membership.restore_view(&mut view).unwrap();
            assert_eq!(view.position_batches.len(), 0);
        }
    }

    #[test]
    fn display_change_mid_batch_discards_both_hidden_and_pending_slots() {
        use crate::filter::client::test_windows::Window;
        let owner = Window::new();
        let mut members = Membership::default();
        let names = ["a".to_owned(), "b".to_owned()];
        let mut view = FaultView {
            manual_icon_size: Some(32), visible: names.clone().into(), ..Default::default()
        };
        let exchange = OriginExchange::publish(owner.hwnd, 1, 32, &[Some([125, 50]), Some([225, 50])]).unwrap();
        members.set_desired(&names, vec![]);
        members.exchange_origins(&names, OriginExchange::open(owner.hwnd, owner.hwnd, 1, 2).unwrap());
        let batch = members.advance(&mut view, Goal::Filter, None, || {}, || true).unwrap();
        assert!(batch.is_some());
        assert_eq!(members.recovery.hidden.len(), 1);
        members.display_changed();
        members.advance(&mut view, Goal::Filter, batch, || {}, || false).unwrap();
        assert!(exchange.confirmed().is_none());
        assert!(members.recovery.hidden.values().all(|item| item.saved_position().is_none()));
        members.restore_view(&mut view).unwrap();
        assert_eq!(view.visible, names.into());
        assert_eq!(view.position_batches.len(), 0);
    }

    #[test]
    fn manual_exit_keeps_free_slots_after_desktop_gestures_and_never_moves_bystanders() {
        let slot = |x| POINT { x, y: 50 };
        for (temporary, expected) in [
            (300, vec![(200, 50)]),
            // Explorer put a on b's slot. Only these two rows may trade places.
            (200, vec![(400, 50), (200, 50)]),
        ] {
            let mut membership = Membership::default();
            let mut view = FaultView {
                manual_icon_size: Some(32),
                visible: ["a".into(), "b".into(), "other".into()].into(),
                positions: [("a".into(), slot(100)), ("b".into(), slot(200)), ("other".into(), slot(300))].into(),
                ..Default::default()
            };
            membership.set_desired(&["a".into(), "b".into()], vec![]);
            membership.apply_view(&mut view, false, || {}).unwrap();
            membership.user_changed_layout();
            view.positions.insert("other".into(), slot(100));
            view.positions.insert("a".into(), slot(temporary));
            view.positions.insert("b".into(), slot(400));
            membership.restore_view(&mut view).unwrap();
            assert_eq!(view.position_batches, [expected]);
        }
    }

    #[test]
    fn manual_exit_only_reuses_real_positions_from_the_current_display() {
        let mut membership = Membership::default();
        let old = POINT { x: -750, y: 32 };
        let fresh = POINT { x: 250, y: 50 };
        let pending = POINT { x: i32::MAX, y: i32::MAX };
        let mut view = FaultView {
            manual_icon_size: Some(32),
            visible: ["a".into(), "b".into(), "c".into()].into(),
            positions: [("a".into(), old), ("b".into(), fresh), ("c".into(), pending)].into(),
            ..Default::default()
        };
        membership.set_desired(&["a".into()], vec![]);
        membership.apply_view(&mut view, false, || {}).unwrap();
        membership.display_changed();
        membership.set_desired(&["a".into(), "b".into(), "c".into()], vec![]);
        membership.apply_view(&mut view, false, || {}).unwrap();
        view.positions.clear();
        membership.restore_view(&mut view).unwrap();
        assert_eq!(view.position_batches, [vec![(fresh.x, fresh.y)]]);
        assert_eq!(view.visible.len(), 3);
    }

    #[test]
    fn view_origin_round_trips_signed_offsets_and_rejects_overflow() {
        let client = windows_sys::Win32::Foundation::POINT { x: 120, y: 60 };
        let origin = ViewOrigin(POINT { x: -1920, y: 250 });
        let point = origin.to_view(client).unwrap();
        assert_eq!(point, POINT { x: -1800, y: 310 });
        let back = origin.to_client(point).unwrap();
        assert_eq!((back.x, back.y), (120, 60));
        assert!(origin.to_client(POINT { x: i32::MAX, y: 0 }).is_none());
        assert!(ViewOrigin(POINT { x: 0, y: i32::MAX }).to_view(client).is_none());
    }

    #[test]
    fn manual_exit_retries_only_unstable_position_reads_without_resolving_names() {
        for changing_reads in [0, 2, 3] {
            let mut membership = hidden();
            membership.layout.manual_icon_size = Some(32);
            membership.layout.baseline_order.push("a".into());
            membership.recovery.hidden.get_mut("a").unwrap().position.x = 200;
            let mut view = FaultView {
                changing_reads,
                fail_read: Some(1),
                manual_icon_size: Some(32),
                visible: ["unreadable".into()].into(),
                ..Default::default()
            };
            let result = membership.restore_view(&mut view);
            assert_eq!(view.reads, 0);
            assert_eq!(view.layout_reads, (changing_reads + 1).min(3));
            assert!(membership.recovery.hidden.is_empty() && view.visible.contains("a"));
            if changing_reads == 3 {
                assert_eq!(result.unwrap_err().stage, Stage::Position);
                assert_eq!(view.position_batches.len(), 0);
            } else {
                result.unwrap();
                assert_eq!(view.position_batches, [vec![(200, 0)]]);
            }
        }
    }

    #[test]
    fn exit_during_preview_retains_visible_identities_without_another_name_scan() {
        let mut membership = Membership::default();
        let mut view = FaultView {
            manual_icon_size: Some(32),
            visible: ["a".into(), "other".into()].into(),
            positions: [("a".into(), POINT { x: 100, y: 50 })].into(),
            ..Default::default()
        };
        membership.set_desired(&["a".into()], vec![]);
        membership.apply_view(&mut view, false, || {}).unwrap();
        membership.apply_view(&mut view, true, || {}).unwrap();
        assert!(membership.recovery.hidden.is_empty());
        view.positions.insert("a".into(), POINT { x: 300, y: 50 });
        view.fail_read = Some(view.reads + 1);
        membership.restore_view(&mut view).unwrap();
        assert_eq!(view.position_batches, [vec![(100, 50)]]);
        assert!(membership.recovery.revealed.is_empty());
    }

    #[test]
    fn manual_resume_preserves_the_original_slot_before_explorer_assigns_a_position() {
        let mut membership = Membership::default();
        let original = POINT { x: 150, y: 10 };
        let mut view = FaultView {
            manual_icon_size: Some(32),
            visible: ["a".into()].into(),
            positions: [("a".into(), original)].into(),
            ..Default::default()
        };
        membership.set_desired(&["a".into()], vec![]);
        membership.apply_view(&mut view, false, || {}).unwrap();
        membership.apply_view(&mut view, true, || {}).unwrap();
        view.positions.insert("a".into(), POINT { x: i32::MAX, y: i32::MAX });
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert_eq!(membership.recovery.hidden["a"].saved_position(), Some(original));
    }

    #[test]
    fn external_arrangement_owns_slots_on_partial_release_and_exit() {
        let mut membership = Membership::default();
        let names = ["first".to_owned(), "last".to_owned()];
        let mut view = FaultView {
            visible: names.clone().into(),
            positions: [(names[1].clone(), POINT { x: 0, y: 100 })].into(),
            manual_icon_size: Some(32),
            ..Default::default()
        };
        membership.set_desired(&names, vec![]);
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert!(view.visible.is_empty());
        // Fences can compact the last row while Explorer still reports manual.
        view.external_arrangement = true;
        view.positions.clear();
        membership.set_desired(&names[..1], vec![]);
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert_eq!(view.visible, [names[1].clone()].into());
        view.positions.insert(names[1].clone(), POINT { x: 0, y: 100 });
        membership.restore_view(&mut view).unwrap();
        assert_eq!(view.visible, names.into());
        assert!(view.sort_writes.is_empty() && view.position_batches.is_empty());
        assert!(membership.position_deadline().is_none());
    }

    #[test]
    fn delayed_exchange_seeds_an_already_hidden_row_once() {
        use crate::filter::client::test_windows::Window;
        let controller = Window::new();
        let mut membership = Membership::default();
        let names = ["a".to_owned()];
        let mut view = FaultView {
            manual_icon_size: Some(32),
            visible: ["a".into()].into(),
            ..Default::default()
        };
        membership.set_desired(&names, vec![]);
        membership.apply_view(&mut view, false, || {}).unwrap();
        for (seq, size, spacing, dpi, hint, expected) in [
            (1, 32, 75, 96, 100, 100),
            (2, 32, 75, 96, 200, 100),
            (3, 48, 75, 96, 300, 300),
            (4, 48, 90, 96, 400, 400),
            (5, 48, 90, 144, 500, 500),
            (6, 32, 75, 96, 100, 100),
        ] {
            view.manual_icon_size = Some(size);
            view.manual_metrics = Some((spacing, 82, dpi));
            let client = OriginExchange::publish(controller.hwnd, seq, size.cast_signed(), &[Some([hint, 10])]).unwrap();
            membership.set_desired(&names, vec![]);
            membership.exchange_origins(&names, OriginExchange::open(controller.hwnd, controller.hwnd, seq, 1).unwrap());
            membership.apply_view(&mut view, false, || {}).unwrap();
            assert!(view.visible.is_empty());
            assert_eq!(client.confirmed().unwrap(), [Some([expected, 10])]);
        }
    }

    #[test]
    fn returning_rows_can_displace_unassigned_peers_but_never_bystanders() {
        for restoring in [false, true] {
            let mut membership = hidden();
            membership.layout.baseline_order.push("a".into());
            membership.recovery.hidden.get_mut("a").unwrap().position.x = 120;
            let mut b = row("b");
            b.position_known = false;
            membership.recovery.hidden.insert("b".into(), b);
            let mut view = FaultView {
                manual_icon_size: Some(32),
                visible: ["other".into()].into(),
                positions: [("a".into(), POINT { x: 80, y: 0 }), ("b".into(), POINT { x: 105, y: 0 })].into(),
                ..Default::default()
            };
            if restoring { membership.restore_view(&mut view).unwrap(); }
            else { membership.apply_view(&mut view, false, || {}).unwrap(); }
            assert_eq!(view.position_batches, [vec![(120, 0), (80, 0)]]);
        }
    }

    #[test]
    fn swap_pass_revisits_origins_after_multiple_blockers_move() {
        let point = |x| POINT { x, y: 0 };
        let current = ["a", "b", "c", "d", "e"].map(row);
        let mut occupied = [300, 80, 120, 400, 200].map(point);
        let targets = [100, 400, 200, 60, 140].map(point);
        let returning = targets.into_iter().map(Some).enumerate();
        let mut positions = Vec::new();
        append_free_slots(&current, &mut occupied, returning, 32, &mut positions);
        assert_eq!(occupied, targets);
        assert_eq!(positions.len(), targets.len());
    }

    #[test]
    fn manual_exit_restores_cycles_of_temporary_positions_in_one_batch() {
        for count in [2, 3, 16] {
            let mut membership = Membership::default();
            let mut view = FaultView { manual_icon_size: Some(32), ..Default::default() };
            let names: Vec<_> = (0..count).map(|i| format!("item-{i:02}")).collect();
            let slot = |i: i32| POINT { x: i * 100 - 600, y: 50 };
            for (i, name) in (0..count).zip(&names) {
                view.visible.insert(name.clone());
                view.positions.insert(name.clone(), slot(i));
            }
            membership.set_desired(&names, vec![]);
            membership.apply_view(&mut view, false, || {}).unwrap();
            // Explorer placed every new row on a different returning row's original slot.
            for (i, name) in (0..count).zip(&names) {
                view.positions.insert(name.clone(), slot((i + 1) % count));
            }
            membership.restore_view(&mut view).unwrap();
            assert_eq!(view.position_batches.len(), 1);
            assert_eq!(view.position_batches[0], (0..count).map(|i| (slot(i).x, 50)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn manual_preview_and_exit_only_restore_unoccupied_managed_slots() {
        for preview in [false, true] {
            for occupied in [false, true] {
                let mut membership = Membership::default();
                let mut view = FaultView {
                    manual_icon_size: Some(32),
                    visible: ["a".into(), "b".into()].into(),
                    positions: [("a".into(), POINT { x: 100, y: 50 }), ("b".into(), POINT { x: 200, y: 50 })].into(),
                    ..Default::default()
                };
                membership.set_desired(&["a".into()], vec![]);
                membership.apply_view(&mut view, false, || {}).unwrap();
                view.positions.insert("a".into(), POINT { x: 300, y: 50 });
                view.positions.insert("b".into(), POINT { x: 400, y: 50 });
                if occupied {
                    view.visible.insert("new".into());
                    view.positions.insert("new".into(), POINT { x: 100, y: 50 });
                }
                if preview { membership.apply_view(&mut view, true, || {}).unwrap(); }
                else { membership.restore_view(&mut view).unwrap(); }
                assert!(view.visible.contains("a"));
                if occupied { assert_eq!(view.position_batches.len(), 0); }
                else { assert_eq!(view.position_batches, [vec![(100, 50)]]); }
            }
        }
    }

    #[test]
    fn native_order_survives_partial_release_preview_and_detach_without_sort_messages() {
        let mut primary = SORTCOLUMN { direction: SORT_DESCENDING, ..Default::default() };
        primary.propkey.pid = 10;
        let mut secondary = SORTCOLUMN { direction: SORT_ASCENDING, ..Default::default() };
        secondary.propkey.pid = 12;
        for preview in [false, true] {
            let mut membership = Membership::default();
            let mut view = FaultView {
                visible: ["a".into(), "b".into(), "c".into(), "d".into()].into(),
                ..Default::default()
            };
            membership.set_desired(&["a".into(), "b".into(), "c".into()], vec![]);
            membership.apply_view(&mut view, false, || {}).unwrap();
            // A programmatic change may bypass every subclass notification.
            view.sort = vec![primary, secondary];
            membership.set_desired(&["b".into()], vec![]);
            membership.apply_view(&mut view, false, || {}).unwrap();
            assert_eq!(view.sort_writes, [vec![primary, secondary], vec![primary, secondary, secondary], vec![primary, secondary]]);
            assert_eq!(view.visible, ["a".into(), "c".into(), "d".into()].into());
            view.sort_writes.clear();
            view.sort = vec![secondary];
            if preview {
                membership.apply_view(&mut view, true, || {}).unwrap();
            }
            membership.restore_view(&mut view).unwrap();
            assert_eq!(view.sort_writes, [vec![secondary], vec![secondary, secondary], vec![secondary]]);
            assert!(view.position_batches.is_empty());
            assert_eq!(view.visible.len(), 4);
        }
    }

    #[test]
    fn sorted_batch_never_restores_unread_coordinates_after_switch_to_manual() {
        for detach in [false, true] {
            let mut membership = Membership::default();
            let mut view = FaultView {
                visible: ["a".into(), "b".into()].into(),
                positions: [("a".into(), POINT { x: 250, y: 70 }), ("b".into(), POINT { x: 450, y: 70 })].into(),
                sort: vec![SORTCOLUMN { direction: SORT_ASCENDING, ..Default::default() }],
                ..Default::default()
            };
            membership.set_desired(&["a".into()], vec![]);
            membership.apply_view(&mut view, false, || {}).unwrap();
            assert_eq!(membership.recovery.hidden["a"].saved_position(), None);
            view.manual_icon_size = Some(32);
            view.positions.insert("a".into(), POINT { x: 650, y: 70 });
            if detach {
                membership.restore_view(&mut view).unwrap();
            } else {
                membership.set_desired(&[], vec![]);
                membership.apply_view(&mut view, false, || {}).unwrap();
            }
            assert!(view.sort_writes.is_empty() && view.position_batches.is_empty());
            assert_eq!(view.visible.len(), 2);
        }
    }

    #[test]
    fn sort_failure_cannot_undo_a_swap_or_leave_a_temporary_column() {
        for failure in [1, 2, 3] {
            let mut membership = Membership::default();
            let sort = vec![SORTCOLUMN { direction: SORT_DESCENDING, ..Default::default() }];
            let mut view = FaultView {
                visible: ["a".into(), "b".into()].into(),
                sort: sort.clone(),
                fail_sort: [failure].into(),
                ..Default::default()
            };
            membership.set_desired(&["a".into()], vec![]);
            membership.apply_view(&mut view, false, || {}).unwrap();
            membership.set_desired(&["b".into()], vec![]);
            membership.apply_view(&mut view, false, || {}).unwrap();
            assert_eq!(view.visible, ["a".into()].into());
            assert_eq!(view.sort, sort);
            membership.restore_view(&mut view).unwrap();
            assert_eq!(view.sort, sort);
            assert_eq!(view.visible.len(), 2);
        }
    }

    #[test]
    fn pending_sort_repair_only_reverts_our_own_temporary_column() {
        let primary = SORTCOLUMN { direction: SORT_DESCENDING, ..Default::default() };
        let changed = SORTCOLUMN { direction: SORT_ASCENDING, ..Default::default() };
        for external in [false, true] {
            let mut membership = hidden();
            let mut view = FaultView {
                sort: vec![primary],
                fail_sort: [3, 4].into(),
                ..Default::default()
            };
            membership.apply_view(&mut view, false, || {}).unwrap();
            assert!(membership.recovery.hidden.is_empty() && view.visible.contains("a"));
            assert_eq!(view.sort, [primary, primary]);
            assert_eq!(membership.layout.pending_sort, Some(vec![primary]));
            if external { view.sort = vec![changed]; }
            membership.restore_view(&mut view).unwrap();
            assert!(membership.layout.pending_sort.is_none());
            assert_eq!(view.sort, [if external { changed } else { primary }]);
            assert_eq!(view.sort_writes.len(), if external { 4 } else { 5 });
        }
    }

    #[test]
    fn preview_position_error_keeps_the_filter_ready_to_resume() {
        let mut membership = hidden();
        membership.target.desired.insert("a".into());
        membership.layout.baseline.insert("a".into(), POINT::default());
        membership.layout.baseline_order.push("a".into());
        let mut view = FaultView { fail_position: true, ..Default::default() };
        membership.apply_view(&mut view, true, || {}).unwrap();
        assert!(membership.recovery.hidden.is_empty() && view.visible.contains("a"));
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert!(membership.recovery.hidden.contains_key("a") && view.visible.is_empty());
    }

    #[test]
    fn swap_verification_knows_the_released_bystanders() {
        let mut membership = hidden();
        membership.set_desired(&["b".into()], vec![]);
        let mut view = FaultView { visible: ["b".into(), "c".into()].into(), ..Default::default() };
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert_eq!(view.last_known, ["a".into(), "c".into()].into());
        assert_eq!(view.visible, view.last_known);
        assert_eq!(membership.recovery.hidden.len(), 1);
    }

    #[test]
    fn manual_layout_ignores_shell_sort_columns() {
        let mut membership = hidden();
        let mut view = FaultView {
            manual_icon_size: Some(32),
            sort: vec![SORTCOLUMN { direction: SORT_ASCENDING, ..Default::default() }],
            ..Default::default()
        };
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert!(view.sort_writes.is_empty());
        assert!(view.visible.contains("a"));
    }

    #[test]
    fn automatic_gestures_only_cancel_restore_when_visible_peers_reorder() {
        for preview in [false, true] {
            for reorder in [false, true] {
                let mut membership = Membership::default();
                let mut view = FaultView {
                    visible: ["a".into(), "b".into(), "c".into(), "d".into()].into(),
                    ..Default::default()
                };
                membership.set_desired(&["c".into()], vec![]);
                membership.apply_view(&mut view, false, || {}).unwrap();
                membership.layout_gesture();
                view.reverse_order = reorder;
                view.visible.remove("b");
                view.visible.insert("new".into());
                // Compaction can change absolute positions without a reorder.
                view.positions.insert("d".into(), POINT { x: 0, y: 120 });
                if preview { membership.apply_view(&mut view, true, || {}).unwrap(); }
                else { membership.restore_view(&mut view).unwrap(); }
                assert_eq!(view.position_batches.len(), usize::from(!reorder));
            }
        }
    }

    #[test]
    fn refresh_after_partial_release_ignores_the_shells_temporary_insertion_slot() {
        let mut membership = Membership::default();
        let slot = |y| POINT { x: 100, y };
        let mut view = FaultView {
            visible: ["a".into(), "b".into(), "c".into(), "d".into()].into(),
            positions: [("b".into(), slot(100)), ("c".into(), slot(200)), ("d".into(), slot(300))].into(),
            ..Default::default()
        };
        membership.set_desired(&["a".into(), "b".into()], vec![]);
        membership.apply_view(&mut view, false, || {}).unwrap();
        membership.set_desired(&["a".into()], vec![]);
        membership.apply_view(&mut view, false, || {}).unwrap();
        view.positions.insert("b".into(), slot(400));
        membership.layout_gesture();
        membership.restore_view(&mut view).unwrap();
        assert_eq!(view.position_batches.len(), 1);
        assert_eq!(view.position_batches[0][1], (100, 100));
    }

    #[test]
    fn automatic_gesture_preserves_visual_reorder_even_with_unchanged_indices() {
        let mut membership = Membership::default();
        let first = POINT { x: 100, y: 100 };
        let second = POINT { x: 100, y: 200 };
        let mut view = FaultView {
            visible: ["a".into(), "b".into(), "c".into()].into(),
            positions: [("b".into(), first), ("c".into(), second)].into(),
            ..Default::default()
        };
        membership.set_desired(&["a".into()], vec![]);
        membership.apply_view(&mut view, false, || {}).unwrap();
        membership.layout_gesture();
        view.positions.insert("b".into(), second);
        view.positions.insert("c".into(), first);
        membership.restore_view(&mut view).unwrap();
        assert_eq!(view.position_batches.len(), 0);
    }

    #[test]
    fn dragging_into_a_pane_preserves_order_but_explicit_sort_always_wins() {
        for explicit in [false, true] {
            let mut membership = Membership::default();
            let mut view = FaultView {
                visible: ["a".into(), "b".into(), "c".into()].into(),
                ..Default::default()
            };
            membership.set_desired(&["a".into()], vec![]);
            membership.apply_view(&mut view, false, || {}).unwrap();
            if explicit { membership.user_changed_layout(); }
            membership.layout_gesture();
            view.reverse_order = true;
            membership.set_desired(&["a".into(), "b".into()], vec![]);
            membership.apply_view(&mut view, false, || {}).unwrap();
            membership.restore_view(&mut view).unwrap();
            assert_eq!(view.position_batches.len(), usize::from(!explicit));
        }
    }

    #[test]
    fn external_sort_survives_preview_and_exit_but_auto_arrange_keeps_original_order_otherwise() {
        for sorted in [false, true] {
            for preview in [false, true] {
                let mut membership = Membership::default();
                let mut view = FaultView {
                    visible: ["a".into(), "b".into(), "c".into()].into(),
                    positions: [("b".into(), POINT { x: 100, y: 0 }), ("c".into(), POINT { x: 200, y: 0 })].into(),
                    ..Default::default()
                };
                membership.set_desired(&["a".into()], vec![]);
                membership.apply_view(&mut view, false, || {}).unwrap();
                view.positions.insert("b".into(), POINT { x: 200, y: 0 });
                view.positions.insert("c".into(), POINT { x: 100, y: 0 });
                if sorted { membership.user_changed_layout(); }
                membership.apply_view(&mut view, false, || {}).unwrap();
                if preview { membership.apply_view(&mut view, true, || {}).unwrap(); }
                else { membership.restore_view(&mut view).unwrap(); }
                if sorted { assert_eq!(view.position_batches.len(), 0); }
                else { assert_eq!(view.position_batches, [vec![(0, 0), (100, 0), (200, 0)]]); }
            }
        }
    }

    #[test]
    fn manual_release_restores_the_original_slot_without_replaying_the_desktop() {
        for keep_hidden in [false, true] {
            let mut membership = hidden();
            let original = POINT { x: 100, y: 0 };
            membership.recovery.hidden.get_mut("a").unwrap().position = original;
            membership.layout.baseline = [("a".into(), original), ("other".into(), POINT { x: 200, y: 0 })].into();
            membership.layout.baseline_order = vec!["a".into(), "other".into()];
            if keep_hidden {
                membership.recovery.hidden.insert("b".into(), row("b"));
                membership.target.desired.insert("b".into());
            }
            let mut view = FaultView {
                visible: ["other".into()].into(),
                positions: [("a".into(), POINT { x: 400, y: 0 })].into(),
                manual_icon_size: Some(32),
                ..Default::default()
            };
            membership.apply_view(&mut view, false, || {}).unwrap();
            assert_eq!(view.position_batches, [vec![(100, 0)]]);
            assert_eq!(view.reads, 1, "only the initial read resolves Shell names");
            assert_eq!(view.layout_reads, 1);
            assert_eq!(view.verify_reads, 0, "the layout also confirms added PIDLs");
            assert!(view.visible.contains("a"));
            assert!(!membership.recovery.hidden.contains_key("a"));
            assert_eq!(membership.recovery.hidden.contains_key("b"), keep_hidden);
        }
    }
    #[test]
    fn manual_release_reuses_freed_slots_without_moving_occupied_ones() {
        let mut membership = hidden();
        membership.recovery.hidden.get_mut("a").unwrap().position = POINT { x: 200, y: 0 };
        for (name, x) in [("b", 100), ("c", 20)] {
            let mut item = row(name);
            item.position = POINT { x, y: 0 };
            membership.recovery.hidden.insert(name.into(), item);
        }
        let mut view = FaultView {
            visible: ["other".into()].into(),
            positions: [
                ("a".into(), POINT { x: 300, y: 0 }),
                ("b".into(), POINT { x: 200, y: 0 }),
                ("c".into(), POINT { x: 400, y: 0 }),
            ].into(),
            manual_icon_size: Some(32),
            ..Default::default()
        };
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert_eq!(view.position_batches, [vec![(100, 0), (200, 0)]]);
        assert_eq!(view.visible.len(), 4);
        assert!(membership.recovery.hidden.is_empty());
    }
    #[test]
    fn release_in_auto_arrange_leaves_positioning_to_explorer() {
        let mut membership = hidden();
        membership.layout.baseline = [
            ("a".into(), POINT { x: 100, y: 0 }),
            ("other".into(), POINT { x: 200, y: 0 }),
        ].into();
        membership.layout.baseline_order = vec!["a".into(), "other".into()];
        membership.set_desired(&[], vec![desktop_drop(316, 216, &[("a", [0.0, 0.0])])]);
        let mut view = FaultView { visible: ["other".into()].into(), ..Default::default() };
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert_eq!(view.reads, 1, "auto arrange only reads the initial snapshot");
        assert!(view.position_batches.is_empty());
        assert!(membership.target.desktop_drops.is_empty());
        assert!(view.visible.contains("a"));
    }
    #[test]
    fn manual_drop_uses_the_cursor_instead_of_the_old_position() {
        let mut membership = hidden();
        membership.recovery.hidden.get_mut("a").unwrap().position = POINT { x: 100, y: 0 };
        membership.set_desired(&[], vec![desktop_drop(-320, 216, &[("A", [0.0, 0.0])])]);
        let mut view = FaultView {
            manual_icon_size: Some(32),
            fail_verify_at: Some(1),
            fail_layout: true,
            ..Default::default()
        };
        assert_eq!(membership.apply_view(&mut view, false, || {}).unwrap_err().stage, Stage::VerifyAdd);
        // A plain SET retry can arrive after AddObject succeeded and before verification did.
        membership.set_desired(&[], Vec::new());
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert_eq!(view.position_batches, [vec![(-336, 200)]]);
        assert!(membership.target.desktop_drops.is_empty());
    }
    #[test]
    fn manual_drop_moves_the_whole_group_to_avoid_an_occupied_slot() {
        let mut membership = Membership::default();
        membership.set_desired(&[], vec![desktop_drop(316, 216, &[
            ("a", [0.0, 0.0]), ("b", [1.0, 0.0]),
        ])]);
        let mut view = FaultView {
            visible: ["a".into(), "b".into(), "other".into()].into(),
            positions: [("other".into(), POINT { x: 364, y: 200 })].into(),
            manual_icon_size: Some(32),
            ..Default::default()
        };
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert_eq!(view.position_batches, [vec![(268, 200), (332, 200)]]);
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert_eq!(view.position_batches.len(), 1, "positions apply only once");
    }
    #[test]
    fn preview_and_exit_keep_drop_and_restore_only_unoccupied_original_slots() {
        for (preview, occupied) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut membership = hidden();
            membership.recovery.hidden.insert("b".into(), row("b"));
            let original = POINT { x: 100, y: 0 };
            let landing = POINT { x: 300, y: 200 };
            let other_origin = if occupied { landing } else { POINT { x: 200, y: 0 } };
            membership.recovery.hidden.get_mut("a").unwrap().position = original;
            membership.recovery.hidden.get_mut("b").unwrap().position = other_origin;
            membership.layout.baseline = [("a".into(), original), ("b".into(), other_origin)].into();
            membership.layout.baseline_order = vec!["a".into(), "b".into()];
            membership.set_desired(&["b".into()], vec![desktop_drop(316, 216, &[("a", [0.0, 0.0])])]);
            let mut view = FaultView {
                manual_icon_size: Some(32),
                positions: [("a".into(), POINT { x: 400, y: 0 }), ("b".into(), POINT { x: 500, y: 0 })].into(),
                ..Default::default()
            };
            membership.apply_view(&mut view, false, || {}).unwrap();
            assert_eq!(view.position_batches, [vec![(300, 200)]]);
            // Reflect the successful position write before the next snapshot.
            view.positions.insert("a".into(), landing);
            let mut expected = vec![vec![(300, 200)]];
            if preview {
                view.fail_layout = !occupied;
                membership.apply_view(&mut view, true, || {}).unwrap();
                assert!(view.visible.contains("b"));
                if !occupied {
                    expected.push(vec![(200, 0)]);
                    view.positions.insert("b".into(), other_origin);
                }
                assert_eq!(view.position_batches, expected);
                membership.apply_view(&mut view, false, || {}).unwrap();
                assert!(!view.visible.contains("b"));
                let saved = membership.recovery.hidden["b"].position;
                assert_eq!((saved.x, saved.y), (other_origin.x, other_origin.y));
                // Explorer can pick a temporary slot when the item is next added.
                view.positions.insert("b".into(), POINT { x: 500, y: 0 });
            }
            membership.restore_view(&mut view).unwrap();
            assert!(view.visible.contains("b"));
            if !occupied {
                expected.push(vec![(200, 0)]);
            }
            assert_eq!(view.position_batches, expected);
        }
    }
    #[test]
    fn exit_retry_preserves_original_slots_after_partial_visibility_recovery() {
        let mut membership = hidden();
        for (name, x) in [("b", 200), ("c", 300)] {
            let mut item = row(name);
            item.position = POINT { x, y: 0 };
            membership.recovery.hidden.insert(name.into(), item);
        }
        membership.set_desired(&["b".into(), "c".into()], vec![desktop_drop(416, 216, &[("a", [0.0, 0.0])])]);
        let mut view = FaultView { manual_icon_size: Some(32), ..Default::default() };
        membership.apply_view(&mut view, false, || {}).unwrap();
        view.positions.insert("a".into(), POINT { x: 400, y: 200 });
        view.positions.insert("b".into(), POINT { x: 500, y: 0 });
        view.positions.insert("c".into(), POINT { x: 600, y: 0 });

        view.failed_add_names.insert("c".into());
        assert_eq!(membership.restore_view(&mut view).unwrap_err().stage, Stage::Add);
        assert_eq!(view.visible, ["a".into(), "b".into()].into());
        view.failed_add_names.clear();
        view.fail_read = Some(view.reads + 1);
        membership.restore_view(&mut view).unwrap();
        assert_eq!(view.visible, ["a".into(), "b".into(), "c".into()].into());
        assert_eq!(view.position_batches, [vec![(400, 200)], vec![(200, 0), (300, 0)]]);
    }
    #[test]
    fn overlapping_source_icons_get_distinct_unoccupied_desktop_slots() {
        let mut membership = Membership::default();
        membership.set_desired(&[], vec![desktop_drop(316, 216, &[
            ("a", [0.0, 0.0]), ("b", [0.0, 0.0]), ("c", [0.25, 0.0]),
        ])]);
        let other = POINT { x: 350, y: 200 };
        let mut view = FaultView {
            visible: ["a".into(), "b".into(), "c".into(), "other".into()].into(),
            positions: [("other".into(), other)].into(),
            manual_icon_size: Some(32),
            ..Default::default()
        };
        membership.apply_view(&mut view, false, || {}).unwrap();
        let [batch] = view.position_batches.as_slice() else { panic!("expected one position batch"); };
        assert_eq!(batch.len(), 3);
        assert_eq!(batch[0], (300, 200));
        for (index, &(x, y)) in batch.iter().enumerate() {
            let target = POINT { x, y };
            assert!(slots_separate(other, target, 32));
            assert!(batch[..index].iter().all(|&(x, y)| slots_separate(POINT { x, y }, target, 32)));
        }
    }
    #[test]
    fn drop_search_uses_slots_between_grid_steps_and_beyond_the_old_search_radius() {
        let mut area = DropArea {
            cursor: POINT { x: 116, y: 116 },
            bounds: RECT { left: 100, top: 100, right: 228, bottom: 132 },
            step: POINT { x: 64, y: 64 },
        };
        let occupied = [POINT { x: 100, y: 100 }, POINT { x: 164, y: 100 }];
        let nearest = area.place(32, &[POINT::default()], &occupied).unwrap()[0];
        assert_eq!((nearest.x, nearest.y), (132, 100));

        area.cursor = POINT { x: 32, y: 32 };
        area.bounds = RECT { left: 0, top: 0, right: 1536, bottom: 64 };
        let occupied: Vec<_> = (0..21).map(|column| POINT { x: column * 64, y: 0 }).collect();
        let nearest = area.place(64, &[POINT::default()], &occupied).unwrap()[0];
        assert_eq!((nearest.x, nearest.y), (21 * 64, 0));
    }
    #[test]
    fn fragmented_desktop_splits_a_group_only_if_all_icons_fit() {
        let area = DropArea {
            cursor: POINT { x: 16, y: 16 },
            bounds: RECT { left: 0, top: 0, right: 96, bottom: 32 },
            step: POINT { x: 32, y: 32 },
        };
        let occupied = [POINT { x: 32, y: 0 }];
        let offsets = [POINT::default(), POINT { x: 32, y: 0 }, POINT { x: 64, y: 0 }];
        let targets = area.place(32, &offsets[..2], &occupied).unwrap();
        assert_eq!(targets.iter().map(|point| (point.x, point.y)).collect::<Vec<_>>(), [(0, 0), (64, 0)]);
        assert!(area.place(32, &offsets, &occupied).is_none());
    }
    #[test]
    fn overlapping_group_fills_a_narrow_space_before_centering_individual_icons() {
        let area = DropArea {
            cursor: POINT { x: 32, y: 16 },
            bounds: RECT { left: 0, top: 0, right: 64, bottom: 32 },
            step: POINT { x: 64, y: 64 },
        };
        let targets = area.place(32, &[POINT::default(); 2], &[]).unwrap();
        assert_eq!(targets.iter().map(|point| (point.x, point.y)).collect::<Vec<_>>(), [(0, 0), (32, 0)]);
    }
    #[test]
    fn fragmented_gaps_can_be_filled_from_the_edges_after_a_centered_attempt_fails() {
        let area = DropArea {
            cursor: POINT { x: 32, y: 16 },
            bounds: RECT { left: 0, top: 0, right: 160, bottom: 32 },
            step: POINT { x: 64, y: 64 },
        };
        let occupied = [POINT { x: 64, y: 0 }];
        let targets = area.place(32, &[POINT::default(); 4], &occupied).unwrap();
        assert_eq!(targets.iter().map(|point| (point.x, point.y)).collect::<Vec<_>>(), [(0, 0), (32, 0), (96, 0), (128, 0)]);
    }
    #[test]
    fn manual_drop_preserves_five_columns_and_a_wrapped_row_from_an_interior_anchor() {
        let mut membership = Membership::default();
        let items = [
            ("c", [0.0, 0.0]), ("a", [-2.0, 0.0]), ("b", [-1.0, 0.0]),
            ("d", [1.0, 0.0]), ("e", [2.0, 0.0]), ("f", [-2.0, 1.0]),
        ];
        for (name, _) in items {
            membership.recovery.hidden.insert(name.into(), row(name));
        }
        membership.set_desired(&[], vec![desktop_drop(-750, 570, &items)]);
        let mut view = FaultView { manual_icon_size: Some(32), ..Default::default() };
        membership.apply_view(&mut view, false, || {}).unwrap();
        assert_eq!(view.visible.len(), 6);
        assert_eq!(view.position_batches, [vec![
            (-672, 504), (-800, 504), (-736, 504), (-608, 504), (-544, 504), (-800, 568),
        ]]);
    }
    #[test]
    fn failed_manual_positioning_keeps_verified_icons_on_the_desktop() {
        for fail_layout in [false, true] {
            let mut membership = hidden();
            membership.recovery.hidden.get_mut("a").unwrap().position = POINT { x: 100, y: 0 };
            let mut view = FaultView {
                fail_layout,
                fail_position: true,
                manual_icon_size: Some(32),
                ..Default::default()
            };
            membership.apply_view(&mut view, false, || {}).unwrap();
            assert!(view.visible.contains("a"));
            assert!(membership.recovery.hidden.is_empty());
            assert_eq!(view.verify_reads, usize::from(fail_layout));
        }
    }
    #[test]
    fn unchanged_layout_does_not_reposition_but_insertions_keep_original_order() {
        let mut membership = Membership::default();
        membership
            .layout.baseline
            .insert("one".into(), POINT { x: 10, y: 20 });
        let mut rows = vec![Item {
            pidl: None,
            name: "one".into(),
            parsing_name: "one".into(),
            position_known: true,
            position: POINT { x: 10, y: 20 },
        }];
        assert!(!membership.needs_position_restore(&rows, false));
        assert!(membership.needs_position_restore(&rows, true));
        rows[0].position.x += 1;
        assert!(membership.needs_position_restore(&rows, false));
        rows[0].name = "unrelated".into();
        assert!(!membership.needs_position_restore(&rows, false));
    }
    #[test]
    #[ignore = "Read-only live Explorer snapshot; requires an interactive desktop"]
    fn live_filter_snapshot_reads_without_mutating_desktop() {
        use windows::{
            Win32::System::{
                Com::{CLSCTX_ALL, CoCreateInstance, IServiceProvider},
                Variant::VARIANT,
            },
            core::Interface,
        };
        let _apartment = windows::core::init_sta().unwrap();
        unsafe {
            let shell: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).unwrap();
            let mut raw = 0;
            let dispatch = shell
                .FindWindowSW(
                    &VARIANT::from(CSIDL_DESKTOP.cast_signed()),
                    &VARIANT::default(),
                    SWC_DESKTOP,
                    &raw mut raw,
                    SWFO_NEEDDISPATCH,
                )
                .unwrap();
            let provider: IServiceProvider = dispatch.cast().unwrap();
            let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser).unwrap();
            let folder: IFolderView2 = browser.QueryActiveShellView().unwrap().cast().unwrap();
            let rows = snapshot(&folder).unwrap();
            let mut membership = Membership::default();
            membership.set_desired(&["not-a-real-desktop-item".into()], vec![]);
            membership.layout.baseline.insert("baseline".into(), POINT::default());
            assert!(membership.paint_is_clean(&folder).unwrap());
            // A second check reuses the validated view without changing membership.
            assert!(membership.paint_is_clean(&folder).unwrap());
            assert!(
                rows.iter()
                    .all(|row| !row.pidl().is_null() && !row.name.is_empty())
            );
        }
    }
    #[test]
    fn filter_snapshot_rejects_partial_reordered_replaced_and_moved_rows() {
        let rows = |ids: &[u8]| {
            ids.iter()
                .map(|id| RowRevision {
                    id: vec![*id],
                    position: (10, 20),
                })
                .collect::<Vec<_>>()
        };
        let before = rows(&[1, 2]);
        assert!(validate_snapshot(&before, &rows(&[1, 2])).is_ok());
        for ids in [&[1][..], &[1, 2, 3], &[2, 1], &[1, 3]] {
            assert!(validate_snapshot(&before, &rows(ids)).is_err());
        }
        let mut moved = rows(&[1, 2]);
        moved[1].position.0 += 1;
        assert!(validate_snapshot(&before, &moved).is_err());
        assert!(validate_snapshot(&rows(&[1, 1]), &rows(&[1, 1])).is_err());
        assert!(validate_snapshot(&[], &[]).is_ok());
        let invalid = vec![RowRevision {
            id: Vec::new(),
            position: (0, 0),
        }];
        assert!(validate_snapshot(&invalid, &invalid).is_err());
    }
    #[test]
    fn renamed_membership_uses_new_pidl_and_keeps_original_restore_position() {
        let _apartment = windows::core::init_sta().unwrap();
        let root = std::env::temp_dir().join(format!(
            "luciddesk-membership-rename-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let before = root.join("before.txt");
        let after = root.join("İstanbul.txt");
        std::fs::write(&before, b"owned rename regression").unwrap();
        {
            let old = before.to_string_lossy().to_lowercase();
            let new = after.to_string_lossy().to_lowercase();
            let mut membership = Membership::default();
            membership.target.desired.insert(old.clone());
            membership
                .layout.baseline
                .insert(old.clone(), POINT { x: 120, y: 240 });
            membership.layout.baseline_order.push(old.clone());
            std::fs::rename(&before, &after).unwrap();
            membership.replace_identity(&old, &after.to_string_lossy()).unwrap();
            assert_eq!(membership.recovery.hidden[&new].parsing_name, after.to_string_lossy());
            assert!(exists(&membership.recovery.hidden[&new].parsing_name).unwrap());
            assert!(!membership.target.desired.contains(&old));
            assert!(membership.target.desired.contains(&new));
            assert_eq!(membership.layout.baseline_order, vec![new.clone()]);
            assert_eq!(membership.layout.baseline[&new].x, 120);
            assert_eq!(membership.recovery.hidden[&new].position.y, 240);
            assert!(!membership.recovery.hidden[&new].pidl().is_null());
            let item: IShellItem =
                unsafe { SHCreateItemFromIDList(membership.recovery.hidden[&new].pidl()).unwrap() };
            let raw = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH).unwrap() };
            let actual = unsafe { windows::checked::TaskMemWide::take_string(raw).unwrap() };
            assert_eq!(actual.to_lowercase(), new);
            assert!(
                membership
                    .replace_identity(&new, &root.join("missing.txt").to_string_lossy())
                    .is_err()
            );
            assert!(membership.target.desired.contains(&new));
            // A later collection can have a different position than when the
            // first panel was populated. Renaming must keep the latest slot.
            membership.recovery.hidden.get_mut(&new).unwrap().position = POINT { x: 480, y: 300 };
            std::fs::rename(&after, &before).unwrap();
            membership.replace_identity(&new, &before.to_string_lossy()).unwrap();
            assert_eq!(membership.recovery.hidden[&old].position, POINT { x: 480, y: 300 });
        }
        std::fs::remove_file(before).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
