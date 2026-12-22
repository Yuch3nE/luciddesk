//! A plan changes placements, never the order or identity of inventory slots.
use super::*;

pub(super) struct ItemIndex {
    slots: HashMap<String, usize>,
    tokens: HashMap<String, String>,
}

impl ItemIndex {
    pub(super) fn new(workspace: &Workspace, ids: &HashMap<String, String>) -> Self {
        let mut slots = HashMap::with_capacity(workspace.desktop_items().len());
        let mut tokens = HashMap::with_capacity(ids.len());
        for (slot, item) in workspace.desktop_items().iter().enumerate() {
            let key = item.identity().persistent_key();
            if let Some(token) = ids.get(&key) {
                tokens.insert(token.clone(), key.clone());
            }
            slots.entry(key).or_insert(slot);
        }
        Self { slots, tokens }
    }

    pub(super) fn keys(&self, tokens: &[String]) -> Result<Vec<String>, (String, String)> {
        // The API validated cardinality and uniqueness. Only liveness depends on the workspace.
        tokens
            .iter()
            .map(|token| self.key(token).cloned())
            .collect()
    }

    fn key(&self, token: &str) -> Result<&String, (String, String)> {
        self.tokens.get(token).ok_or_else(|| {
            (
                "NOT_FOUND".into(),
                "item ID expired or does not exist; query workspace again".into(),
            )
        })
    }

    pub(super) fn slot(&self, token: &str) -> Result<usize, (String, String)> {
        Ok(self.slots[self.key(token)?])
    }
}

pub(super) fn ordered(workspace: &Workspace, pane: PanelId) -> Vec<String> {
    let mut items: Vec<_> = workspace
        .desktop_items()
        .iter()
        .filter_map(|item| match item.placement() {
            DesktopPlacement::Pane { pane_id, position } if *pane_id == pane => Some((
                (position.row, position.column),
                item.identity().persistent_key(),
            )),
            _ => None,
        })
        .collect();
    items.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    items.into_iter().map(|(_, key)| key).collect()
}
impl ItemIndex {
    pub(super) fn order(&self, workspace: &mut Workspace, pane: PanelId, keys: &[String]) {
        let fixed = workspace.panel(pane).is_some_and(Panel::fixed_grid);
        let columns = fixed_grid::visible_columns(workspace, pane);
        let free = workspace.panel(pane).is_some_and(Panel::free_layout);
        let metrics = free_layout::grid(workspace, pane);
        for (at, key) in keys.iter().enumerate() {
            if let Some(&slot) = self.slots.get(key) {
                let item = &mut workspace.desktop_items_mut()[slot];
                fixed_grid::set_position(
                    item,
                    pane,
                    if fixed {
                        fixed_grid::position(at, columns)
                    } else {
                        GridPosition::new(at as u32, 0)
                    },
                    free,
                    metrics,
                );
            }
        }
    }
    pub(super) fn release(
        &self,
        workspace: &mut Workspace,
        moving: &[String],
    ) -> Result<(), (String, String)> {
        let mut sources = HashSet::new();
        for key in moving {
            let slot = self.slots[key];
            if let DesktopPlacement::Pane { pane_id, .. } =
                *workspace.desktop_items()[slot].placement()
            {
                editable(workspace, pane_id)?;
                sources.insert(pane_id);
                workspace.desktop_items_mut()[slot].set_placement(DesktopPlacement::default());
            }
        }
        self.repack(workspace, sources);
        Ok(())
    }

    pub(super) fn assign(
        &self,
        workspace: &mut Workspace,
        target: PanelId,
        tokens: &[String],
    ) -> Result<(), (String, String)> {
        editable(workspace, target)?;
        let moving = self.keys(tokens)?;
        let mut sources = HashSet::new();
        let mut added = Vec::new();
        for key in moving {
            let item = &workspace.desktop_items()[self.slots[&key]];
            if let DesktopPlacement::Pane { pane_id, .. } = *item.placement() {
                if pane_id == target {
                    continue;
                }
                if sources.insert(pane_id) {
                    editable(workspace, pane_id)?;
                }
            }
            added.push(key);
        }
        if workspace.panel(target).is_some_and(Panel::fixed_grid) {
            fixed_grid::place(workspace, target, &added, GridPosition::new(0, 0));
        } else {
            let mut destination = ordered(workspace, target);
            destination.extend(added);
            self.order(workspace, target, &destination);
        }
        self.repack(workspace, sources);
        Ok(())
    }

    // Group remaining members after each change. Placements, unlike slots, are
    // mutable across operations, so a cached initial membership would be stale.
    fn repack(&self, workspace: &mut Workspace, mut sources: HashSet<PanelId>) {
        sources.retain(|id| !workspace.panel(*id).is_some_and(Panel::fixed_grid));
        if sources.is_empty() {
            return;
        }
        let mut groups = HashMap::<PanelId, Vec<_>>::new();
        for item in workspace.desktop_items() {
            if let DesktopPlacement::Pane { pane_id, position } = *item.placement()
                && sources.contains(&pane_id)
            {
                groups.entry(pane_id).or_default().push((
                    position.row,
                    position.column,
                    item.identity().persistent_key(),
                ));
            }
        }
        for (pane, mut entries) in groups {
            entries.sort_unstable();
            let keys: Vec<_> = entries.into_iter().map(|(_, _, key)| key).collect();
            self.order(workspace, pane, &keys);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use luciddesk_core::{DesktopItem, ShellIdentity};

    #[test]
    fn full_batch_keeps_input_order_and_rejects_stale_and_duplicate_tokens() {
        let mut workspace = Workspace::new();
        let pane = PanelId::new(1);
        workspace
            .add_panel(Panel::new(pane, "Batch", RectDip::default()))
            .unwrap();
        workspace.reconcile_desktop_items((0..10_000).map(|n| {
            DesktopItem::new(
                ShellIdentity::FileSystem {
                    path: format!("D:/Desktop/{n}.txt").into(),
                    volume_id: Some(23),
                    file_id: Some(n),
                },
                format!("{n}.txt"),
            )
        }));
        let mut ids: HashMap<_, _> = workspace
            .desktop_items()
            .iter()
            .enumerate()
            .map(|(i, item)| (item.identity().persistent_key(), format!("item-{i}")))
            .collect();
        ids.insert("no-longer-present".into(), "expired".into());
        let tokens: Vec<_> = (0..10_000).rev().map(|n| format!("item-{n}")).collect();
        let start = Instant::now();
        let index = ItemIndex::new(&workspace, &ids);
        let keys = index.keys(&tokens).unwrap();
        eprintln!("10k index + lookup: {:?}", start.elapsed());
        index.order(&mut workspace, pane, &keys);
        assert_eq!(ordered(&workspace, pane), keys);
        let other = PanelId::new(2);
        workspace
            .add_panel(Panel::new(other, "Other", RectDip::default()))
            .unwrap();
        index
            .assign(&mut workspace, other, &tokens[..5000])
            .unwrap();
        assert_eq!(ordered(&workspace, pane), keys[5000..]);
        assert_eq!(ordered(&workspace, other), keys[..5000]);
        index.assign(&mut workspace, other, &tokens).unwrap();
        assert!(ordered(&workspace, pane).is_empty());
        assert_eq!(ordered(&workspace, other), keys);
        assert_eq!(index.slot("item-0"), Ok(0));
        assert_eq!(index.slot("expired").unwrap_err().0, "NOT_FOUND");
        assert!(
            Operation::Release {
                item_ids: vec!["item-0".into(), "item-0".into()],
            }
            .validate()
            .is_err()
        );
        index.release(&mut workspace, &keys).unwrap();
        assert!(ordered(&workspace, other).is_empty());
    }
}
