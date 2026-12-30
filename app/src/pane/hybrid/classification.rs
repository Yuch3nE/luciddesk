//! Desktop classification over accepted inventories and explicit manual previews.
use super::*;
use luciddesk_core::{ClassificationInput, ClassificationItemType, CompiledClassificationRule};
use std::cell::{LazyCell, OnceCell};
use std::collections::HashSet;
use std::time::SystemTime;

pub(in crate::pane) const KEY: &str = "desktop.classification";
const NAME_SETTLE: Duration = Duration::from_secs(1);
const TMP_SETTLE: Duration = Duration::from_secs(60);

// Use the same identity as persistent_key without formatting an ID for every
// unchanged file on every pass. Shell-only and path-only items keep its fallback.
#[derive(PartialEq, Eq, Hash)]
enum IconKey {
    File(u64, u128),
    Other(String),
}

impl From<&ShellIdentity> for IconKey {
    fn from(identity: &ShellIdentity) -> Self {
        match identity {
            ShellIdentity::FileSystem { volume_id: Some(volume), file_id: Some(id), .. } => Self::File(*volume, *id),
            _ => Self::Other(identity.persistent_key()),
        }
    }
}

struct PendingName {
    name: std::ffi::OsString,
    label: String,
    stable_at: Instant,
    evaluated: bool,
}

#[derive(Default)]
pub(super) struct Automatic {
    enabled: bool,
    // None means the next accepted inventory establishes a baseline.
    seen: Option<HashSet<IconKey>>,
    deadline: Option<Instant>,
    pending: HashMap<IconKey, PendingName>,
    renaming: bool,
}

impl Automatic {
    pub(super) fn set_enabled(&mut self, enabled: bool) -> bool {
        if self.enabled == enabled {
            return false;
        }
        self.enabled = enabled;
        self.seen = None;
        self.pending.clear();
        self.renaming = false;
        self.deadline = None;
        true
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    pub(super) fn take_due(&mut self, now: Instant) -> bool {
        self.deadline.take_if(|deadline| *deadline <= now).is_some()
    }

    fn remember(&mut self, identity: &ShellIdentity) {
        if let Some(seen) = &mut self.seen {
            let key = IconKey::from(identity);
            self.pending.remove(&key);
            seen.insert(key);
        }
    }

    pub(super) fn record_released(&mut self, before: &Workspace, after: &Workspace) {
        if self.seen.is_none() {
            return;
        }
        let grouped: HashSet<_> = before.desktop_items().iter()
            .filter(|item| !unassigned(item))
            .map(|item| IconKey::from(item.identity()))
            .collect();
        for item in after.desktop_items().iter().filter(|item| unassigned(item)) {
            if grouped.contains(&IconKey::from(item.identity())) {
                self.remember(item.identity());
            }
        }
    }

    #[cfg(test)]
    fn candidates<'a>(
        &mut self,
        items: &'a [DesktopItem],
        times: &InventoryMetadata<'_>,
        now: Instant,
        renaming: bool,
    ) -> Vec<&'a DesktopItem> {
        self.collect_ready(items, times, now, || renaming)
    }

    fn collect_ready<'a>(
        &mut self,
        items: &'a [DesktopItem],
        times: &InventoryMetadata<'_>,
        now: Instant,
        check_rename: impl FnOnce() -> bool,
    ) -> Vec<&'a DesktopItem> {
        self.deadline = None;
        if !self.enabled {
            return Vec::new();
        }
        let Some(seen) = &mut self.seen else {
            self.seen = Some(
                items
                    .iter()
                    .map(|item| IconKey::from(item.identity()))
                    .collect(),
            );
            return Vec::new();
        };
        // A synchronous Explorer query may wait for up to 50 ms. Probe at most once,
        // and only if a new or renamed icon might actually be classified.
        let renaming = LazyCell::new(check_rename);
        let was_renaming = std::mem::take(&mut self.renaming);
        let mut next_seen = HashSet::with_capacity(items.len());
        // Only carry pending names that are still present and unassigned.
        let mut previous = std::mem::take(&mut self.pending);
        let mut candidates = Vec::new();
        for item in items {
            let key = IconKey::from(item.identity());
            if seen.contains(&key) || !unassigned(item) || item.identity().file_system_path().is_none() {
                next_seen.insert(key);
                continue;
            }
            let name = item.identity().activation_name();
            let pending = self
                .pending
                .entry(key)
                .or_insert_with_key(|key| previous.remove(key).unwrap_or_else(|| PendingName {
                    name: name.to_owned(),
                    label: item.display_name().into(),
                    stable_at: now + NAME_SETTLE,
                    evaluated: false,
                }));
            let name_changed = pending.name != name || pending.label != item.display_name();
            if name_changed {
                pending.evaluated = false;
                name.clone_into(&mut pending.name);
                item.display_name().clone_into(&mut pending.label);
            }
            if pending.evaluated { continue; }
            if name_changed {
                pending.stable_at = now + NAME_SETTLE;
            }
            // An unfinished download can be renamed without changing its file ID.
            let Some(file_wait) = times.ready_in(item) else { continue; };
            self.renaming = *renaming;
            if self.renaming || was_renaming {
                pending.stable_at = now + NAME_SETTLE;
            }
            let wait = file_wait.max(pending.stable_at.saturating_duration_since(now));
            if wait.is_zero() {
                pending.evaluated = true;
                candidates.push(item);
            } else if let Some(due) = now.checked_add(wait) {
                self.deadline = Some(self.deadline.map_or(due, |old| old.min(due)));
            }
        }
        *seen = next_seen;
        candidates
    }
}

fn unassigned(item: &DesktopItem) -> bool {
    matches!(item.placement(), DesktopPlacement::FreeDesktop { .. })
}

fn download_or_lock(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with("~$"))
        || path.extension().is_some_and(|extension| {
            [
                "crdownload",
                "part",
                "partial",
                "download",
                "!ut",
                "opdownload",
            ]
            .iter()
            .any(|suffix| extension.eq_ignore_ascii_case(suffix))
        })
}

fn is_tmp(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("tmp"))
}

pub(super) struct InventoryMetadata<'a> {
    entries: &'a [luciddesk_shell::ShellEntry],
    latest: OnceCell<HashMap<&'a Path, SystemTime>>,
    wall_now: SystemTime,
}

impl<'a> InventoryMetadata<'a> {
    pub(super) fn new(entries: &'a [luciddesk_shell::ShellEntry], wall_now: SystemTime) -> Self {
        Self { entries, latest: OnceCell::new(), wall_now }
    }

    fn item_types(
        &self,
        rules: &[CompiledClassificationRule<'_>],
        only: Option<&Path>,
    ) -> HashMap<&'a Path, ClassificationItemType> {
        if !rules.iter().any(CompiledClassificationRule::requires_item_type) {
            return HashMap::new();
        }
        self.entries
            .iter()
            .filter_map(|entry| {
                let path = entry.identity.file_system_path()?;
                if only.is_some_and(|candidate| path != candidate) {
                    return None;
                }
                let directory = entry.attributes.filesystem_directory?;
                let item_type = if directory {
                    ClassificationItemType::Folder
                } else if entry.attributes.link
                    || path.extension().is_some_and(|extension| {
                        ["lnk", "url", "website"]
                            .iter()
                            .any(|suffix| extension.eq_ignore_ascii_case(suffix))
                    })
                {
                    ClassificationItemType::Shortcut
                } else {
                    ClassificationItemType::File
                };
                Some((path, item_type))
            })
            .collect()
    }

    /// Zero means ready. Unknown timestamps and unfinished names wait for a later inventory.
    fn ready_in(&self, item: &DesktopItem) -> Option<Duration> {
        self.readiness(item).ok()
    }

    fn readiness(&self, item: &DesktopItem) -> Result<Duration, SkipReason> {
        let Some(path) = item.identity().file_system_path() else {
            return Ok(Duration::ZERO);
        };
        if download_or_lock(path) {
            return Err(SkipReason::DownloadOrLock);
        }
        if !is_tmp(path) {
            return Ok(Duration::ZERO);
        }
        let latest = self.latest.get_or_init(|| self.entries.iter().filter_map(|entry| {
            let path = entry.identity.file_system_path().filter(|path| is_tmp(path))?;
            let timestamp = entry.created.into_iter().chain(entry.modified).max()?;
            Some((path, timestamp))
        }).collect());
        let ready_at = latest.get(path).and_then(|time| time.checked_add(TMP_SETTLE))
            .ok_or(SkipReason::UnknownTime)?;
        Ok(ready_at.duration_since(self.wall_now).unwrap_or_default())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::pane) struct Move {
    pub(in crate::pane) identity: ShellIdentity,
    pub(in crate::pane) item_name: String,
    pub(in crate::pane) target: PanelId,
    pub(in crate::pane) target_name: String,
    pub(in crate::pane) rule: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::pane) enum SkipReason {
    DownloadOrLock,
    TemporaryFile,
    UnknownTime,
    VirtualIcon,
    MissingTarget,
    NoMatch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::pane) enum PreviewEntry {
    Move(Move),
    Skip { identity: ShellIdentity, item_name: String, reason: SkipReason },
}

impl PreviewEntry {
    pub(super) fn identity(&self) -> &ShellIdentity {
        match self {
            Self::Move(entry) => &entry.identity,
            Self::Skip { identity, .. } => identity,
        }
    }
}

/// Bind targets and inventory types once per pass. Rule numbers always refer to
/// the saved order, including disabled rules and deleted targets.
struct Matcher<'a> {
    rules: Vec<(&'a CompiledClassificationRule<'a>, Option<&'a Panel>)>,
    types: HashMap<&'a Path, ClassificationItemType>,
}

impl<'a> Matcher<'a> {
    fn new(
        workspace: &'a Workspace,
        rules: &'a [CompiledClassificationRule<'a>],
        metadata: &'a InventoryMetadata<'_>,
        only: Option<&Path>,
    ) -> Self {
        let types = metadata.item_types(rules, only);
        let rules = rules.iter().map(|rule| {
            let target = workspace.panel(PanelId::new(rule.target_panel())).filter(|panel| panel.supports_tabs());
            (rule, target)
        }).collect();
        Self { rules, types }
    }

    fn input<'i>(&self, item: &'i DesktopItem) -> Option<ClassificationInput<'i>> {
        let kind = item.identity().file_system_path().and_then(|path| self.types.get(path).copied());
        ClassificationInput::new(item, kind)
    }

    fn first(&self, input: &ClassificationInput<'_>) -> Result<(usize, &'a Panel), SkipReason> {
        let mut reason = SkipReason::NoMatch;
        for (index, (rule, target)) in self.rules.iter().enumerate() {
            if rule.matches_input(input) {
                if let Some(target) = target {
                    return Ok((index + 1, target));
                }
                reason = SkipReason::MissingTarget;
            }
        }
        Err(reason)
    }

    fn plan(&self, item: &DesktopItem) -> Result<Move, SkipReason> {
        let input = self.input(item).ok_or(SkipReason::VirtualIcon)?;
        let (rule, target) = self.first(&input)?;
        Ok(Move {
            identity: item.identity().clone(),
            item_name: item.display_name().into(),
            target: target.id(),
            target_name: target.title().into(),
            rule,
        })
    }
}

#[derive(Default)]
pub(in crate::pane) struct RuleTrial {
    pub(in crate::pane) matched: usize,
    pub(in crate::pane) superseded: usize,
    pub(in crate::pane) examples: Vec<String>,
}

/// The last rule is the enabled draft. Test it first, then check whether an
/// earlier available rule would win. No preview, moves or undo state are created.
pub(super) fn trial(
    workspace: &Workspace,
    rules: &[CompiledClassificationRule<'_>],
    metadata: &InventoryMetadata<'_>,
) -> RuleTrial {
    let mut result = RuleTrial::default();
    let mut matcher = Matcher::new(workspace, rules, metadata, None);
    let Some((draft, Some(_))) = matcher.rules.pop() else { return result; };
    for item in workspace.desktop_items().iter().filter(|item| unassigned(item)) {
        let Some(input) = matcher.input(item) else { continue; };
        if !draft.matches_input(&input) || metadata.ready_in(item) != Some(Duration::ZERO) {
            continue;
        }
        if matcher.first(&input).is_ok() {
            result.superseded += 1;
        } else {
            result.matched += 1;
            if result.examples.len() < 3 {
                result.examples.push(item.display_name().into());
            }
        }
    }
    result
}

pub(super) fn preview(
    workspace: &Workspace,
    rules: &[CompiledClassificationRule<'_>],
    metadata: &InventoryMetadata<'_>,
) -> Vec<PreviewEntry> {
    let matcher = Matcher::new(workspace, rules, metadata, None);
    workspace.desktop_items().iter().filter(|item| unassigned(item)).map(|item| {
        let result = match metadata.readiness(item) {
            Err(reason) => Err(reason),
            Ok(Duration::ZERO) => matcher.plan(item),
            Ok(_) => Err(SkipReason::TemporaryFile),
        };
        match result {
            Ok(entry) => PreviewEntry::Move(entry),
            Err(reason) => PreviewEntry::Skip {
                identity: item.identity().clone(), item_name: item.display_name().into(), reason,
            },
        }
    }).collect()
}

pub(super) fn moves<'a>(
    workspace: &Workspace,
    items: impl IntoIterator<Item = &'a DesktopItem>,
    rules: &[CompiledClassificationRule<'_>],
    metadata: &InventoryMetadata<'_>,
) -> Vec<Move> {
    // A typical download adds just one icon. Avoid indexing every other file's type.
    let mut items = items.into_iter().peekable();
    let only = if items.size_hint().1 == Some(1) {
        items.peek().and_then(|item| item.identity().file_system_path())
    } else {
        None
    };
    let matcher = Matcher::new(workspace, rules, metadata, only);
    items
        .filter(|item| unassigned(item) && metadata.ready_in(item) == Some(Duration::ZERO))
        .filter_map(|item| matcher.plan(item).ok())
        .collect()
}

/// Every move comes from this inventory (manual previews are revalidated first).
/// Fill each sparse grid in one pass and append compact positions in rule-output order.
pub(super) fn apply_moves(workspace: &mut Workspace, moves: &[Move]) {
    if moves.is_empty() {
        return;
    }
    let mut fixed = HashMap::<PanelId, Vec<String>>::new();
    let mut compact = HashMap::<PanelId, u32>::new();
    for entry in moves {
        let Some(panel) = workspace.panel(entry.target).filter(|p| p.supports_tabs()) else {
            continue;
        };
        if panel.fixed_grid() {
            fixed.entry(entry.target).or_default().push(entry.identity.persistent_key());
        } else {
            compact.entry(entry.target).or_default();
        }
    }
    for (id, keys) in fixed {
        fixed_grid::place(workspace, id, &keys, GridPosition::new(0, 0));
    }
    if compact.is_empty() {
        return;
    }
    for item in workspace.desktop_items() {
        if let DesktopPlacement::Pane { pane_id, position } = item.placement()
            && let Some(next) = compact.get_mut(pane_id)
        {
            *next = (*next).max(position.column.saturating_add(1));
        }
    }
    let mut placements = HashMap::new();
    for entry in moves {
        if let Some(next) = compact.get_mut(&entry.target) {
            placements.insert(&entry.identity, DesktopPlacement::Pane {
                pane_id: entry.target,
                position: GridPosition::new(*next, 0),
            });
            *next = next.saturating_add(1);
        }
    }
    for item in workspace.desktop_items_mut() {
        if unassigned(item) && let Some(placement) = placements.remove(item.identity()) {
            item.set_placement(placement);
        }
    }
}

// Query only the desktop ListView; unrelated Explorer windows must not hold up
// desktop classification. A busy/disconnected view is conservatively deferred.
fn desktop_renaming(view: isize) -> bool {
    use windows_sys::Win32::UI::Controls::LVM_GETEDITCONTROL;
    let mut edit = 0;
    unsafe {
        SendMessageTimeoutW(
            view as _,
            LVM_GETEDITCONTROL,
            0,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            50,
            &raw mut edit,
        ) == 0
            || edit != 0
    }
}

pub(super) fn apply(s: &mut PaneApp, changed: bool) -> Result<bool, String> {
    let config = s.store.classification_rules().map_err(|error| error.to_string())?;
    let session = s.session.as_mut().unwrap();
    let automatic = &mut session.classification;
    automatic.set_enabled(config.enabled);
    // Unmatched names stay pending to catch subsequent renames. An unchanged
    // inventory cannot make an already evaluated name match.
    if !config.enabled || (!changed && automatic.seen.is_some()
        && automatic.pending.values().all(|name| name.evaluated))
    {
        return Ok(false);
    }
    let metadata = InventoryMetadata::new(&session.snapshot.items, SystemTime::now());
    let candidates = automatic.collect_ready(
        s.workspace.desktop_items(),
        &metadata,
        Instant::now(),
        || desktop_renaming(session.view),
    );
    if candidates.is_empty() {
        return Ok(false);
    }
    let rules = config.compile().map_err(|error| error.to_string())?;
    let planned = moves(&s.workspace, candidates, &rules, &metadata);
    // Preserve deliberate releases even if they happen before the next inventory.
    for entry in &planned {
        automatic.remember(&entry.identity);
    }
    apply_moves(&mut s.workspace, &planned);
    Ok(!planned.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use luciddesk_core::Classification;
    use luciddesk_storage::SettingValue;

    fn item(file: &str, id: u128) -> DesktopItem {
        DesktopItem::new(
            ShellIdentity::FileSystem {
                path: file.into(),
                volume_id: Some(1),
                file_id: Some(id),
            },
            file,
        )
    }

    fn settled_candidates<'a>(
        automatic: &mut Automatic,
        items: &'a [DesktopItem],
    ) -> Vec<&'a DesktopItem> {
        let now = Instant::now();
        let times = InventoryMetadata::new(&[], SystemTime::now());
        let mut result = automatic.candidates(items, &times, now, false);
        result.extend(automatic.candidates(items, &times, now + NAME_SETTLE, false));
        result
    }

    #[test]
    fn tracking_keys_have_the_same_equality_as_persisted_desktop_identities() {
        let identities = [
            item("renamed.pdf", 42).identity().clone(),
            item("original.pdf", 42).identity().clone(),
            ShellIdentity::FileSystem {
                path: "original.pdf".into(), volume_id: Some(2), file_id: Some(42),
            },
            ShellIdentity::from_path("original.pdf"),
            ShellIdentity::from_path("Original.PDF"),
            ShellIdentity::FileSystem {
                path: "original.pdf".into(), volume_id: Some(1), file_id: None,
            },
            ShellIdentity::Namespace { parsing_name: "original.pdf".into() },
        ];
        for a in &identities {
            for b in &identities {
                assert_eq!(IconKey::from(a) == IconKey::from(b), a.persistent_key() == b.persistent_key());
            }
        }
    }

    #[test]
    fn rename_probe_only_runs_once_per_pass_with_an_eligible_pending_name() {
        let metadata = InventoryMetadata::new(&[], SystemTime::now());
        let mut auto = Automatic::default();
        auto.set_enabled(true);
        let now = Instant::now();
        let items = [
            item("old.pdf", 1), item("a.part", 2),
            DesktopItem::new(ShellIdentity::Namespace { parsing_name: "test:virtual".into() }, "Virtual"),
            item("b.pdf", 3), item("c.pdf", 4),
        ];
        let never = || panic!("unnecessary Explorer query");
        auto.collect_ready(&items[..1], &metadata, now, never);
        auto.collect_ready(&items[..3], &metadata, now, never);
        assert_eq!(auto.deadline(), None);
        let mut calls = 0;
        let pending = auto.collect_ready(&items, &metadata, now, || { calls += 1; false });
        assert_eq!(pending.len(), 0);
        let ready = auto.collect_ready(&items, &metadata, now + NAME_SETTLE, || { calls += 1; false });
        assert_eq!(calls, 2);
        assert_eq!(ready, [&items[3], &items[4]]);
        auto.collect_ready(&items, &metadata, now + 2 * NAME_SETTLE, never);
        assert!(metadata.latest.get().is_none(), "no .tmp files require an index");
    }

    #[test]
    fn trial_counts_only_eligible_items_and_obeys_earlier_available_targets() {
        let mut workspace = Workspace::from_panels(vec![
            Panel::new(PanelId::new(1), "Work", RectDip::default()),
            Panel::new(PanelId::new(2), "Other", RectDip::default()),
        ]).unwrap();
        let mut grouped = item("kept.pdf", 1);
        grouped.set_placement(DesktopPlacement::Pane { pane_id: PanelId::new(1), position: GridPosition::new(0, 0) });
        workspace.reconcile_desktop_items([
            grouped, item("first.pdf", 2), item("~$draft.pdf", 3), item("a.PDF", 4),
            item("b.pdf", 5), item("c.pdf", 6), item("d.pdf", 7), item("x.png", 8),
        ]);
        let config: Classification = serde_json::from_str(r#"{"rules":[
            {"target_panel":99,"extensions":["pdf"]},
            {"target_panel":1,"enabled":false,"extensions":["pdf"]},
            {"target_panel":1,"name_regex":"^first"},
            {"target_panel":2,"extensions":[".pdf"]}
        ]}"#).unwrap();
        let rules = config.compile().unwrap();
        let metadata = InventoryMetadata::new(&[], SystemTime::now());
        let before = workspace.desktop_items().to_vec();
        let result = trial(&workspace, &rules, &metadata);
        assert_eq!(result.examples, ["a.PDF", "b.pdf", "c.pdf"]);
        assert_eq!((result.matched, result.superseded), (4, 1));
        assert_eq!(workspace.desktop_items(), before);
        let planned = moves(&workspace, workspace.desktop_items(), &rules, &metadata);
        assert_eq!(planned.iter().filter(|entry| entry.rule == 4).count(), result.matched);
        assert_eq!(planned.len(), result.matched + result.superseded);
    }

    #[test]
    fn mixed_batch_preserves_sparse_grid_free_rectangles_and_append_order() {
        let mut workspace = Workspace::from_panels((1..=3).map(|id| {
            let mut panel = Panel::new(PanelId::new(id), "Group", RectDip { width: 450.0, height: 300.0, ..RectDip::default() });
            panel.set_fixed_grid(id != 1);
            panel.set_free_layout(id == 3);
            panel
        }).collect()).unwrap();
        let existing = (1..=3).map(|id| {
            let mut entry = item(&format!("existing{id}"), id.into());
            entry.set_placement(DesktopPlacement::Pane {
                pane_id: PanelId::new(id), position: GridPosition::new(if id == 1 { 7 } else { 1 }, 0),
            });
            if id == 3 {
                entry.set_pane_position(Some(luciddesk_core::PointDip::new(40.0, 15.0)));
            }
            entry
        });
        workspace.reconcile_desktop_items(existing.chain((4..=51).map(|id| item(&format!("报告{id}.p{}", 1 + id % 3), id))));
        let config: Classification = serde_json::from_str(r#"{"rules":[
            {"target_panel":1,"extensions":["p1"]},
            {"target_panel":2,"extensions":["p2"]},
            {"target_panel":3,"extensions":["p3"]}
        ]}"#).unwrap();
        let metadata = InventoryMetadata::new(&[], SystemTime::now());
        let planned = moves(&workspace, workspace.desktop_items(), &config.compile().unwrap(), &metadata);
        assert_eq!(planned.len(), 48);
        let mut single = workspace.clone();
        for entry in &planned {
            apply_moves(&mut single, std::slice::from_ref(entry));
        }
        apply_moves(&mut workspace, &planned);
        assert_eq!(workspace.desktop_items(), single.desktop_items());
        assert_eq!(workspace.desktop_items()[3].placement(), &DesktopPlacement::Pane {
            pane_id: PanelId::new(2), position: GridPosition::new(0, 0),
        });
        assert_eq!(workspace.desktop_items()[5].placement(), &DesktopPlacement::Pane {
            pane_id: PanelId::new(1), position: GridPosition::new(8, 0),
        });
    }

    #[test]
    fn pending_batch_keeps_independent_deadlines_after_rename_removal_and_reorder() {
        let mut auto = Automatic::default();
        auto.set_enabled(true);
        let times = InventoryMetadata::new(&[], SystemTime::now());
        let now = Instant::now();
        auto.candidates(&[], &times, now, false);
        let initial = [item("a.pdf", 1), item("b.pdf", 2), item("c.pdf", 3)];
        assert!(auto.candidates(&initial, &times, now, false).is_empty());
        let changed = [item("renamed.pdf", 3), item("a.pdf", 1)];
        let renamed_at = now + NAME_SETTLE / 2;
        assert!(auto.candidates(&changed, &times, renamed_at, false).is_empty());
        assert_eq!(auto.deadline(), Some(now + NAME_SETTLE));
        assert_eq!(auto.candidates(&changed, &times, now + NAME_SETTLE, false), [&changed[1]]);
        assert_eq!(auto.deadline(), Some(renamed_at + NAME_SETTLE));
        assert_eq!(auto.candidates(&changed, &times, renamed_at + NAME_SETTLE, false), [&changed[0]]);
        assert_eq!(auto.deadline(), None);
        assert!(auto.candidates(&changed, &times, now + NAME_SETTLE * 2, false).is_empty());
    }

    #[test]
    fn enabling_and_reconnecting_baseline_existing_icons() {
        let mut automatic = Automatic::default();
        let existing = item("existing.pdf", 1);
        assert!(settled_candidates(&mut automatic, std::slice::from_ref(&existing)).is_empty());

        assert!(automatic.set_enabled(true));
        assert!(settled_candidates(&mut automatic, std::slice::from_ref(&existing)).is_empty());
        let items = [existing, item("new.pdf", 2)];
        assert_eq!(settled_candidates(&mut automatic, &items), [&items[1]]);
        assert!(settled_candidates(&mut automatic, &items).is_empty());

        automatic.set_enabled(false);
        automatic.set_enabled(true);
        assert!(settled_candidates(&mut automatic, &items).is_empty());
        let mut reconnected = Automatic::default();
        reconnected.set_enabled(true);
        assert!(settled_candidates(&mut reconnected, &items).is_empty());
    }

    #[test]
    fn restored_automatic_classification_establishes_a_fresh_baseline() {
        let root = tempfile::tempdir().unwrap();
        let mut store = WorkspaceStore::open(&root.path().join("workspace.db")).unwrap();
        let configure = |store: &WorkspaceStore, enabled| {
            let raw = serde_json::to_string(&Classification { enabled, rules: Vec::new() }).unwrap();
            store.save_settings(&[(KEY.into(), SettingValue::Text(raw))].into()).unwrap();
        };
        configure(&store, true);
        let backup = root.path().join("backup.db");
        store.export_backup(&backup).unwrap();
        configure(&store, false);
        store.restore_backup_tracked(&backup).unwrap();
        let (_, restored) = store.classification().unwrap();
        assert!(restored.enabled);
        let mut reconnected = Automatic::default();
        reconnected.set_enabled(restored.enabled);
        let existing = item("existing.pdf", 1);
        assert!(settled_candidates(&mut reconnected, std::slice::from_ref(&existing)).is_empty());
        let items = [existing, item("new.pdf", 2)];
        assert_eq!(settled_candidates(&mut reconnected, &items), [&items[1]]);
    }

    #[test]
    fn a_download_can_complete_under_the_same_identity() {
        let mut automatic = Automatic::default();
        automatic.set_enabled(true);
        let already_downloading = item("old.pdf.crdownload", 1);
        settled_candidates(&mut automatic, &[already_downloading]);

        let pending = [item("old.pdf", 1), item("new.pdf.CRDOWNLOAD", 2)];
        assert!(settled_candidates(&mut automatic, &pending).is_empty());
        assert!(settled_candidates(&mut automatic, &pending).is_empty());

        let finished = [item("old.pdf", 1), item("new.pdf", 2)];
        assert_eq!(
            settled_candidates(&mut automatic, &finished),
            [&finished[1]]
        );
        assert!(settled_candidates(&mut automatic, &finished).is_empty());
    }

    #[test]
    fn new_icons_wait_for_the_final_stable_name() {
        let mut automatic = Automatic::default();
        automatic.set_enabled(true);
        let start = Instant::now();
        let times = InventoryMetadata::new(&[], SystemTime::now());
        let old = [item("existing.pdf", 1)];
        assert!(automatic.candidates(&old, &times, start, false).is_empty());
        let first = [item("existing.pdf", 1), item("draft.txt", 2)];
        assert!(
            automatic
                .candidates(&first, &times, start, false)
                .is_empty()
        );
        let renamed = [item("existing-renamed.pdf", 1), item("final.pdf", 2)];
        let changed_at = start + Duration::from_millis(800);
        assert!(
            automatic
                .candidates(&renamed, &times, changed_at, false)
                .is_empty()
        );
        assert!(
            automatic
                .candidates(&renamed, &times, start + NAME_SETTLE, false)
                .is_empty()
        );
        assert_eq!(
            automatic.candidates(&renamed, &times, changed_at + NAME_SETTLE, false),
            [&renamed[1]]
        );
        assert!(
            automatic
                .candidates(&renamed, &times, changed_at + NAME_SETTLE * 2, false)
                .is_empty()
        );
    }

    #[test]
    fn unmatched_new_icons_retry_on_rename_without_revisiting_baseline() {
        let mut automatic = Automatic::default();
        automatic.set_enabled(true);
        let now = Instant::now();
        let times = InventoryMetadata::new(&[], SystemTime::now());
        automatic.candidates(&[item("old.txt", 1)], &times, now, false);
        let items = [item("old.txt", 1), item("draft.unknown", 2)];
        automatic.candidates(&items, &times, now, false);
        assert_eq!(automatic.candidates(&items, &times, now + NAME_SETTLE, false), [&items[1]]);
        assert!(automatic.candidates(&items, &times, now + NAME_SETTLE * 2, false).is_empty());
        assert_eq!(automatic.deadline(), None);
        let renamed = [item("old.pdf", 1), item("final.pdf", 2)];
        assert!(automatic.candidates(&renamed, &times, now + NAME_SETTLE * 3, false).is_empty());
        assert_eq!(automatic.candidates(&renamed, &times, now + NAME_SETTLE * 4, false), [&renamed[1]]);
    }

    #[test]
    fn native_rename_edit_waits_until_confirm_or_cancel_then_settles() {
        for committed in [false, true] {
            let mut automatic = Automatic::default();
            automatic.set_enabled(true);
            let start = Instant::now();
            let times = InventoryMetadata::new(&[], SystemTime::now());
            automatic.candidates(&[], &times, start, false);
            let draft = [item("new.txt", 2)];
            assert!(automatic.candidates(&draft, &times, start, true).is_empty());
            assert!(
                automatic
                    .candidates(&draft, &times, start + Duration::from_secs(20), true)
                    .is_empty()
            );
            let final_items = [item(if committed { "final.pdf" } else { "new.txt" }, 2)];
            let finished = start + Duration::from_secs(21);
            assert!(
                automatic
                    .candidates(&final_items, &times, finished, false)
                    .is_empty()
            );
            assert_eq!(automatic.deadline(), Some(finished + NAME_SETTLE));
            assert_eq!(
                automatic.candidates(&final_items, &times, finished + NAME_SETTLE, false),
                [&final_items[0]]
            );
        }
    }

    #[test]
    fn disappearing_and_assigned_candidates_do_not_leave_a_retry() {
        let mut automatic = Automatic::default();
        automatic.set_enabled(true);
        let start = Instant::now();
        let times = InventoryMetadata::new(&[], SystemTime::now());
        automatic.candidates(&[], &times, start, false);
        let mut items = [item("new.txt", 2)];
        automatic.candidates(&items, &times, start, false);
        items[0].set_placement(DesktopPlacement::Pane {
            pane_id: PanelId::new(1),
            position: GridPosition::new(0, 0),
        });
        assert!(
            automatic
                .candidates(&items, &times, start + NAME_SETTLE, false)
                .is_empty()
        );
        assert!(automatic.pending.is_empty());
        assert_eq!(automatic.deadline(), None);
        items[0].set_placement(DesktopPlacement::default());
        assert!(
            automatic
                .candidates(&items, &times, start + NAME_SETTLE * 2, false)
                .is_empty()
        );
        automatic.candidates(&[], &times, start + NAME_SETTLE * 3, false);
        automatic.candidates(&items, &times, start + NAME_SETTLE * 4, false);
        automatic.candidates(&[], &times, start + NAME_SETTLE * 5, false);
        assert!(automatic.pending.is_empty());
        assert_eq!(automatic.deadline(), None);
    }

    #[test]
    fn a_manual_release_between_inventories_cancels_pending_classification() {
        let mut automatic = Automatic::default();
        automatic.set_enabled(true);
        let now = Instant::now();
        let times = InventoryMetadata::new(&[], SystemTime::now());
        automatic.candidates(&[], &times, now, false);
        let id = PanelId::new(1);
        let mut workspace = Workspace::from_panels(vec![Panel::new(id, "Target", RectDip::default())]).unwrap();
        workspace.reconcile_desktop_items([item("new.pdf", 1), item("other.pdf", 2)]);
        automatic.candidates(workspace.desktop_items(), &times, now, false);

        workspace.desktop_items_mut()[0].set_placement(DesktopPlacement::Pane {
            pane_id: id, position: GridPosition::new(0, 0),
        });
        let grouped = workspace.clone();
        workspace.desktop_items_mut()[0].set_placement(DesktopPlacement::default());
        automatic.record_released(&grouped, &workspace);
        let later = now + NAME_SETTLE;
        assert_eq!(automatic.candidates(workspace.desktop_items(), &times, later, false), [&workspace.desktop_items()[1]]);

        automatic.candidates(&[], &times, later, false);
        let new = [item("new.pdf", 1)];
        automatic.candidates(&new, &times, later, false);
        assert_eq!(automatic.candidates(&new, &times, later + NAME_SETTLE, false), [&new[0]]);
    }

    #[test]
    fn tmp_deadline_uses_the_latest_timestamp_and_rechecks_writes() {
        let start = Instant::now();
        let wall = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        let mut automatic = Automatic::default();
        automatic.set_enabled(true);
        settled_candidates(&mut automatic, &[]);
        let items = [
            item("stable.TMP", 1),
            item("file.pdf.opdownload", 2),
            item("~$file.docx", 3),
        ];
        let mut entry = luciddesk_shell::ShellEntry {
            identity: items[0].identity().clone(),
            display_name: "stable.TMP".into(),
            attributes: Default::default(),
            created: Some(wall),
            modified: Some(wall - Duration::from_secs(5)),
            size: None,
        };
        let scan = |automatic: &mut Automatic, entry: &luciddesk_shell::ShellEntry, seconds| {
            let offset = Duration::from_secs(seconds);
            let times = InventoryMetadata::new(std::slice::from_ref(entry), wall + offset);
            automatic.candidates(&items, &times, start + offset, false)
        };
        assert!(scan(&mut automatic, &entry, 0).is_empty());
        assert_eq!(automatic.deadline(), Some(start + TMP_SETTLE));
        assert!(automatic.take_due(start + TMP_SETTLE));
        entry.modified = Some(wall + Duration::from_secs(30));
        assert!(scan(&mut automatic, &entry, 60).is_empty());
        assert_eq!(automatic.deadline(), Some(start + Duration::from_secs(90)));
        assert_eq!(scan(&mut automatic, &entry, 90), [&items[0]]);
        assert_eq!(automatic.deadline(), None);
    }

    #[test]
    fn manual_preview_excludes_grouped_and_partial_icons_but_accepts_a_locked_target() {
        let source = PanelId::new(1);
        let target = PanelId::new(2);
        let mut workspace = Workspace::from_panels(vec![
            Panel::new(source, "Existing", RectDip::default()),
            Panel::new(target, "Documents", RectDip::default()),
        ])
        .unwrap();
        let mut grouped = item("grouped.pdf", 1);
        grouped.set_placement(DesktopPlacement::Pane {
            pane_id: source,
            position: GridPosition::new(0, 0),
        });
        workspace.reconcile_desktop_items([
            grouped.clone(),
            item("report.pdf", 2),
            item("report2.pdf.part", 3),
        ]);
        let config: Classification = serde_json::from_str(
            r#"{"enabled":false,"rules":[{"target_panel":2,"name_contains":"report"},{"target_panel":2,"extensions":["pdf"]}]}"#,
        )
        .unwrap();
        let rules = config.compile().unwrap();
        let times = InventoryMetadata::new(&[], SystemTime::now());
        let preview = moves(&workspace, workspace.desktop_items(), &rules, &times);
        assert_eq!(preview.len(), 1);
        assert_eq!(preview[0].item_name, "report.pdf");
        assert_eq!(preview[0].rule, 1);
        assert!(unassigned(&workspace.desktop_items()[1]));

        workspace.panel_mut(target).unwrap().set_locked(true);
        assert_eq!(moves(&workspace, workspace.desktop_items(), &rules, &times), preview);
        apply_moves(&mut workspace, &preview);
        assert_eq!(workspace.desktop_item(grouped.identity()), Some(&grouped));
        assert!(matches!(workspace.desktop_items()[1].placement(),
            DesktopPlacement::Pane { pane_id, .. } if *pane_id == target));
        assert!(unassigned(&workspace.desktop_items()[2]));
    }

    #[test]
    fn preview_explains_skips_and_keeps_the_first_available_matching_rule() {
        let now = SystemTime::now();
        let mut workspace = Workspace::from_panels(vec![Panel::new(
            PanelId::new(1), "Available", RectDip::default(),
        )]).unwrap();
        let pending = item("pending.tmp", 4);
        let pending_entry = luciddesk_shell::ShellEntry {
            identity: pending.identity().clone(),
            display_name: pending.display_name().into(),
            attributes: Default::default(),
            created: None,
            modified: Some(now),
            size: None,
        };
        workspace.reconcile_desktop_items([
            item("report.pdf", 1),
            item("missing.png", 2),
            item("download.pdf.part", 3),
            pending,
            item("unknown.tmp", 5),
            item("unmatched.docx", 6),
            DesktopItem::new(ShellIdentity::Namespace { parsing_name: "test:virtual".into() }, "Virtual"),
        ]);
        let config: Classification = serde_json::from_str(
            r#"{"rules":[{"target_panel":2,"extensions":["pdf","png"]},{"target_panel":1,"extensions":["pdf"]},{"target_panel":1,"extensions":["docx"],"enabled":false}]}"#,
        ).unwrap();
        let rules = config.compile().unwrap();
        let entries = [pending_entry];
        let times = InventoryMetadata::new(&entries, now);
        let decisions = preview(&workspace, &rules, &times);
        assert!(matches!(decisions.as_slice(), [
            PreviewEntry::Move(entry),
            PreviewEntry::Skip { reason: SkipReason::MissingTarget, .. },
            PreviewEntry::Skip { reason: SkipReason::DownloadOrLock, .. },
            PreviewEntry::Skip { reason: SkipReason::TemporaryFile, .. },
            PreviewEntry::Skip { reason: SkipReason::UnknownTime, .. },
            PreviewEntry::Skip { reason: SkipReason::NoMatch, .. },
            PreviewEntry::Skip { reason: SkipReason::VirtualIcon, .. },
        ] if entry.rule == 2 && entry.target == PanelId::new(1)));
        assert!(matches!(moves(&workspace, workspace.desktop_items(), &rules, &times).as_slice(),
            [entry] if entry.rule == 2 && entry.target == PanelId::new(1)));
    }

    #[test]
    fn preview_and_automatic_share_types_and_keep_untyped_rule_matching() {
        let mut workspace = Workspace::from_panels(
            (1..=4).map(|id| Panel::new(PanelId::new(id), format!("Group {id}"), RectDip::default())).collect(),
        ).unwrap();
        let specifications = [
            ("Report.PDF", Some(false), false, false),
            ("Archive.pdf", Some(true), true, false),
            ("Folder shortcut.lnk", Some(false), true, true),
            ("Web.URL", Some(false), false, false),
            ("Site.website", Some(false), false, false),
            ("Real directory.lnk", Some(true), true, true),
            ("Browsable.pdf", Some(false), true, false),
            ("Unknown type.pdf", None, true, false),
        ];
        let entries: Vec<_> = specifications.into_iter().enumerate().map(
            |(index, (name, directory, folder, link))| luciddesk_shell::ShellEntry {
                identity: item(name, index as u128 + 1).identity().clone(),
                display_name: name.into(),
                attributes: luciddesk_shell::ShellAttributes {
                    filesystem_directory: directory,
                    folder,
                    link,
                    ..Default::default()
                },
                created: None,
                modified: None,
                size: None,
            },
        ).collect();
        workspace.reconcile_desktop_items(entries.iter().map(|entry| {
            DesktopItem::new(entry.identity.clone(), &entry.display_name)
        }).chain([item("Without metadata.pdf", 9)]));
        let config: Classification = serde_json::from_str(
            r#"{"rules":[
                {"target_panel":1,"item_type":"file","extensions":["pdf"]},
                {"target_panel":2,"item_type":"folder"},
                {"target_panel":3,"item_type":"shortcut"},
                {"target_panel":4,"extensions":["pdf"]}
            ]}"#,
        ).unwrap();
        let rules = config.compile().unwrap();
        let metadata = InventoryMetadata::new(&entries, SystemTime::now());
        let documents = trial(&workspace, &rules[..1], &metadata);
        assert_eq!(documents.examples, ["Report.PDF", "Browsable.pdf"]);
        let report = &workspace.desktop_items()[0];
        let types = metadata.item_types(&rules, report.identity().file_system_path());
        assert_eq!(types.len(), 1);
        let single = moves(&workspace, [report], &rules, &metadata);
        assert_eq!(single[0].rule, 1);
        assert_eq!(moves(&workspace, [&workspace.desktop_items()[7]], &rules, &metadata)[0].rule, 4);
        let fallback = trial(&workspace, &rules, &metadata);
        assert_eq!(fallback.examples, ["Unknown type.pdf", "Without metadata.pdf"]);
        assert_eq!(fallback.superseded, 3);
        let decisions = preview(&workspace, &rules, &metadata);
        let preview_moves: Vec<_> = decisions.iter().filter_map(|decision| match decision {
            PreviewEntry::Move(entry) => Some(entry.clone()),
            PreviewEntry::Skip { .. } => None,
        }).collect();
        assert_eq!(preview_moves.iter().map(|entry| entry.target.get()).collect::<Vec<_>>(),
            [1, 2, 3, 3, 3, 2, 1, 4, 4]);

        let mut automatic = Automatic::default();
        automatic.set_enabled(true);
        let start = Instant::now();
        assert!(automatic.candidates(&[], &metadata, start, false).is_empty());
        assert!(automatic.candidates(workspace.desktop_items(), &metadata, start, false).is_empty());
        let candidates = automatic.candidates(workspace.desktop_items(), &metadata, start + NAME_SETTLE, false);
        assert_eq!(moves(&workspace, candidates, &rules, &metadata), preview_moves);

        let legacy = moves(&workspace, workspace.desktop_items(), &rules[3..], &metadata);
        assert!(legacy.iter().any(|entry| entry.item_name == "Archive.pdf"));
    }

    #[test]
    fn automatic_organize_groups_new_files_from_a_windows_inventory_and_persists_membership() {
        let fixture = tempfile::tempdir().unwrap();
        let desktop = fixture.path().join("desktop");
        std::fs::create_dir(&desktop).unwrap();
        std::fs::write(desktop.join("Existing.pdf"), b"existing").unwrap();
        let database = fixture.path().join("workspace.db");
        let mut store = WorkspaceStore::open(&database).unwrap();
        let rules_json = r#"{"enabled":true,"rules":[
            {"target_panel":99,"item_type":"file","extensions":["pdf"]},
            {"target_panel":1,"item_type":"file","extensions":["pdf"]},
            {"target_panel":2,"item_type":"folder"},
            {"target_panel":3,"item_type":"shortcut"},
            {"target_panel":2,"extensions":["pdf"]}
        ]}"#;
        store.save_settings(&[(KEY.into(), SettingValue::Text(rules_json.into()))].into())
            .unwrap();
        let (_, config) = store.classification().unwrap();
        let rules = config.compile().unwrap();
        let mut workspace = Workspace::from_panels(vec![
            Panel::new(PanelId::new(1), "Documents", RectDip::default()),
            Panel::new(PanelId::new(2), "Folders", RectDip::default()),
            Panel::new(PanelId::new(3), "Shortcuts", RectDip::default()),
        ]).unwrap();
        let scan = |workspace: &mut Workspace| {
            let entries = luciddesk_shell::enumerate_folder(&desktop).unwrap();
            workspace.reconcile_desktop_items(entries.iter().map(|entry| {
                DesktopItem::new(entry.identity.clone(), &entry.display_name)
            }));
            entries
        };
        let group_of = |workspace: &Workspace, name| {
            match workspace.desktop_items().iter().find(|item| item.display_name() == name).unwrap().placement() {
                DesktopPlacement::Pane { pane_id, .. } => Some(pane_id.get()),
                _ => None,
            }
        };
        let mut automatic = Automatic::default();
        automatic.set_enabled(config.enabled);
        let start = Instant::now();
        let baseline = scan(&mut workspace);
        let metadata = InventoryMetadata::new(&baseline, SystemTime::now());
        assert!(automatic.candidates(workspace.desktop_items(), &metadata, start, false).is_empty());

        std::fs::write(desktop.join("Report.PDF"), b"report").unwrap();
        std::fs::create_dir(desktop.join("Project.pdf")).unwrap();
        std::fs::write(desktop.join("Quick.url"), b"[InternetShortcut]\r\nURL=file:///C:/\r\n").unwrap();
        std::fs::write(desktop.join("Download.pdf.crdownload"), b"download").unwrap();
        let next = scan(&mut workspace);
        let metadata = InventoryMetadata::new(&next, SystemTime::now());
        assert!(automatic.candidates(workspace.desktop_items(), &metadata, start, false).is_empty());
        let ready = automatic.candidates(workspace.desktop_items(), &metadata, start + NAME_SETTLE, false);
        let planned = moves(&workspace, ready, &rules, &metadata);
        assert_eq!(planned.len(), 3);
        assert!(planned.iter().any(|entry| entry.item_name == "Report.PDF" && entry.rule == 2));
        apply_moves(&mut workspace, &planned);
        assert_eq!(group_of(&workspace, "Report.PDF"), Some(1));
        assert_eq!(group_of(&workspace, "Project.pdf"), Some(2));
        assert_eq!(group_of(&workspace, "Quick.url"), Some(3));
        assert_eq!(group_of(&workspace, "Existing.pdf"), None);
        assert_eq!(group_of(&workspace, "Download.pdf.crdownload"), None);

        std::fs::rename(desktop.join("Download.pdf.crdownload"), desktop.join("Download.pdf")).unwrap();
        let finished = scan(&mut workspace);
        let metadata = InventoryMetadata::new(&finished, SystemTime::now());
        let renamed_at = start + 2 * NAME_SETTLE;
        assert!(automatic.candidates(workspace.desktop_items(), &metadata, renamed_at, false).is_empty());
        let ready = automatic.candidates(workspace.desktop_items(), &metadata, renamed_at + NAME_SETTLE, false);
        let planned = moves(&workspace, ready, &rules, &metadata);
        assert!(matches!(planned.as_slice(), [entry] if entry.item_name == "Download.pdf"));
        apply_moves(&mut workspace, &planned);
        assert_eq!(group_of(&workspace, "Download.pdf"), Some(1));
        assert!(matches!(preview(&workspace, &rules, &metadata).as_slice(),
            [PreviewEntry::Move(entry)] if entry.item_name == "Existing.pdf"));

        store.save_workspace(&workspace).unwrap();
        drop(store);
        let reopened = WorkspaceStore::open(&database).unwrap();
        let saved_workspace = reopened.load_workspace().unwrap();
        assert_eq!(saved_workspace.desktop_items().len(), workspace.desktop_items().len());
        for item in workspace.desktop_items() {
            assert_eq!(saved_workspace.desktop_item(item.identity()), Some(item));
        }
        assert_eq!(std::fs::read(desktop.join("Report.PDF")).unwrap(), b"report");
        assert_eq!(std::fs::read(desktop.join("Download.pdf")).unwrap(), b"download");
        assert!(desktop.join("Project.pdf").is_dir());
    }
}
