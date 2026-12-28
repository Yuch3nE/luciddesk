//! Validate a plan against a snapshot and construct its uncommitted candidate.
use super::*;
use crate::pane::control;

fn summary(workspace: &Workspace, ids: &HashMap<String, String>) -> serde_json::Value {
    // Only publish items with a wire token. Shell identity keys stay local.
    let placements = workspace.desktop_items().iter().filter_map(|item| {
        let token = ids.get(&item.identity().persistent_key())?;
        let placement = match item.placement() {
            DesktopPlacement::Pane { pane_id, position } => placement_fields(*pane_id, *position, item.pane_position()),
            DesktopPlacement::FreeDesktop { .. } => serde_json::Value::Null,
        };
        Some((token.clone(), placement))
    }).collect::<serde_json::Map<_, _>>();
    object([
        ("tabs", Value::Array(tab_values(workspace))),
        ("panes", Value::Array(workspace.panels().iter().map(pane_fields).collect())),
        ("placements", Value::Object(placements)),
    ])
}

fn changes(before: Value, after: Value) -> Value {
    object([("before", before), ("after", after)])
}

pub(super) fn prepare(
    state: &PaneApp,
    plan: &Plan,
    ids: &HashMap<String, String>,
    monitors: &[luciddesk_window::MonitorDescriptor],
    metadata: Option<&HashMap<String, ItemDetails>>,
) -> Result<Prepared, (String, String)> {
    let workspace = &state.workspace;
    let store = &state.store;
    if plan.protocol_version != 1 {
        return Err(("PROTOCOL_MISMATCH".into(), "plan protocol must be 1".into()));
    }
    if let [operation] = plan.operations.as_slice() && operation.is_runtime() {
        let action =
            control::transient::prepare(workspace, operation).map_err(invalid)?;
        return Ok(Prepared {
            token: luciddesk_api::request_id(),
            base: plan.base.clone(),
            expires: Instant::now() + TTL,
            refs: HashMap::new(),
            diff: json!({"runtime_action":action,"persistence":if matches!(action,Operation::StartupSet{..}){"operating_system"}else{"none"}}),
            action: PreparedAction::Runtime {
                operation: action,
                backup: None,
            },
        });
    }
    if let [Operation::SettingsUpdate { values }] = plan.operations.as_slice() {
        let updates = values
            .iter()
            .map(|(key, value)| {
                use luciddesk_api::SettingValue as Wire;
                use luciddesk_storage::SettingValue as Stored;
                (
                    key.clone(),
                    match value {
                        Wire::Boolean(v) => Stored::Boolean(*v),
                        Wire::Number(v) => Stored::Number(*v),
                        Wire::Text(v) => Stored::Text(v.clone()),
                    },
                )
            })
            .collect();
        let (before, after) = control::settings::preview(store, &updates).map_err(invalid)?;
        return Ok(Prepared {
            token: luciddesk_api::request_id(),
            base: plan.base.clone(),
            expires: Instant::now() + TTL,
            refs: HashMap::new(),
            action: PreparedAction::Settings {
                updates,
                changed: before != after,
            },
            diff: changes(Value::Object(control::settings::values(before)), Value::Object(control::settings::values(after))),
        });
    }
    let needs_layout = plan.operations.iter().any(|op| {
        matches!(
            op,
            Operation::Geometry { .. }
                | Operation::Snap { .. }
                | Operation::Fit { .. }
                | Operation::Arrange { .. }
                | Operation::FolderFit { .. }
                | Operation::TabMerge { .. }
                | Operation::TabSelect { .. }
                | Operation::TabDetach { .. }
                | Operation::TabReorder { .. }
                | Operation::Remove { .. }
        )
    });
    let folder_keys = if plan
        .operations
        .iter()
        .any(|op| matches!(op, Operation::Sort { .. }))
    {
        hybrid::folder_keys(state)
    } else {
        HashSet::new()
    };
    let (snapshots, observed) = if needs_layout {
        (
            control::content_layout::snapshots(state),
            control::geometry::observe_layout(state),
        )
    } else {
        Default::default()
    };
    let (folder_content, observed, folders_set) = (&snapshots, &observed, &folder_keys);
    let index = std::cell::OnceCell::new();
    let items_index = || index.get_or_init(|| ItemIndex::new(workspace, ids));
    let mut next = workspace.clone();
    let mut reordered = HashSet::new();
    let mut refs = HashMap::new();
    let mut membership = false;
    let mut geometry = HashMap::new();
    let topology = display_layout::key(monitors);
    let saved_layout = std::cell::OnceCell::new();
    let saved_positions = || {
        saved_layout
            .get_or_init(|| {
                store
                    .monitor_layout(&topology)
                    .map(|entries| entries.into_iter().collect::<HashMap<_, _>>())
            })
            .as_ref()
            .map_err(|error| invalid(error.to_string()))
    };
    let mut folders: HashMap<PanelId, luciddesk_storage::FolderPreferences> = HashMap::new();
    let mut folders_before = serde_json::Map::new();
    let mut next_id = workspace
        .panels()
        .iter()
        .map(|p| p.id().get())
        .max()
        .unwrap_or(0)
        .max(
            store
                .panel_id_high_water()
                .map_err(|e| invalid(e.to_string()))?,
        );
    let reserved_panel_ids = store
        .classification_panel_ids()
        .map_err(|e| invalid(e.to_string()))?;
    let mut operations: VecDeque<_> = plan.operations.iter().cloned().collect();
    while let Some(operation) = operations.pop_front() {
        let operation = &operation;
        match operation {
            Operation::FolderFit { .. }
            | Operation::Snap { .. }
            | Operation::Fit { .. }
            | Operation::Arrange { .. } => {
                let targets: Vec<&str> = match operation {
                    Operation::FolderFit { pane_id, .. }
                    | Operation::Snap { pane_id, .. }
                    | Operation::Fit { pane_id, .. } => vec![pane_id.as_str()],
                    Operation::Arrange { columns, .. } => {
                        columns.iter().flatten().map(String::as_str).collect()
                    }
                    _ => unreachable!(),
                };
                for raw in targets {
                    let panel = next
                        .panel(id(raw)?)
                        .ok_or_else(|| ("NOT_FOUND".into(), "panel does not exist".into()))?;
                    if panel.locked() {
                        return Err((
                            "PANE_LOCKED".into(),
                            "explicitly unlock the panel first".into(),
                        ));
                    }
                }
                if let Operation::Snap {
                    pane_id,
                    target_pane_id,
                    ..
                } = operation
                {
                    if [id(pane_id)?, id(target_pane_id)?]
                        .iter()
                        .any(|id| observed.collapsed.contains(id))
                    {
                        return Err(invalid(
                            "reveal both panels before snapping; an auto-hidden panel is currently collapsed",
                        ));
                    }
                }
                let mut positions = observed.positions.clone();
                positions.extend(geometry.iter().map(|(id, bounds)| (*id, *bounds)));
                let expanded = control::content_layout::expand_with_folders(
                    &next,
                    store,
                    operation,
                    monitors,
                    &positions,
                    folder_content,
                )
                .map_err(invalid)?;
                for op in expanded.into_iter().rev() {
                    operations.push_front(op);
                }
            }
            Operation::FolderRefresh { .. }
            | Operation::FolderNavigate { .. }
            | Operation::FolderBack { .. }
            | Operation::FolderHome { .. }
            | Operation::SearchQuery { .. }
            | Operation::SearchRefresh { .. }
            | Operation::SearchMore { .. } => unreachable!("handled above"),
            Operation::BackupCreate { .. }
            | Operation::BackupExport { .. }
            | Operation::BackupRestore { .. }
            | Operation::StartupSet { .. }
            | Operation::SettingsUpdate { .. } => unreachable!("handled above"),
            Operation::FolderUpdate { .. } => panes::folder_update(
                &mut next,
                operation,
                store,
                &mut folders,
                &mut folders_before,
            )?,

            Operation::TabMerge { .. }
            | Operation::TabSelect { .. }
            | Operation::TabReorder { .. }
            | Operation::TabDetach { .. } => {
                if let Some(destination) =
                    control::tab_plan::apply(&mut next, operation).map_err(invalid)?
                {
                    // Carry the destination frame forward before a later selection can change
                    // the active ID to one that used to belong to a different window.
                    let panel = next.panel(destination).unwrap();
                    let position = geometry
                        .get(&destination)
                        .copied()
                        .or_else(|| observed.expanded_bounds(panel))
                        .or(saved_positions()?.get(&destination).copied())
                        .unwrap_or_else(|| control::geometry::scale_bounds(panel.rect(), monitors));
                    for member in &next.tab_group(destination).unwrap().members {
                        geometry.insert(*member, position);
                    }
                }
            }

            Operation::Geometry { .. } => panes::geometry(
                &mut next,
                operation,
                monitors,
                folder_content,
                &mut geometry,
            )?,

            Operation::Create { reference, title }
            | Operation::FolderCreate {
                reference, title, ..
            } => {
                if refs.contains_key(reference) {
                    return Err(invalid("invalid or duplicate panel ref"));
                }
                next_id = next_unreserved_panel_id(next_id, &reserved_panel_ids)
                    .ok_or_else(|| invalid("panel ID exhausted"))?;
                let number = next_id;
                let mut panel = Panel::new(
                    PanelId::new(number),
                    title,
                    display_layout::new_pane(&next, false),
                );
                if let Operation::FolderCreate { path, .. } = operation {
                    panel.set_folder(Some(control::folders::path(path).map_err(invalid)?));
                    let defaults = folder::Defaults::load(store).map_err(|e| invalid(e.to_string()))?;
                    panel.inherit_view(defaults.list, next.icon_defaults().icon_only);
                    folders.insert(
                        panel.id(),
                        luciddesk_storage::FolderPreferences {
                            visible_columns: defaults.columns,
                            ..Default::default()
                        },
                    );
                } else {
                    layout_defaults::Mode::load(store)
                        .map_err(invalid)?
                        .apply(&mut panel);
                }
                next.add_panel(panel).map_err(|e| invalid(e.to_string()))?;
                refs.insert(reference.clone(), number.to_string());
            }
            Operation::Update { .. } => panes::update(&mut next, operation, &mut membership)?,
            Operation::Release { item_ids } => {
                let moving = items_index().keys(item_ids)?;
                items_index().release(&mut next, &moving)?;
                membership = true;
            }
            Operation::Remove {
                pane_id,
                release_items,
            } => {
                let target = id(pane_id)?;
                let panel = next
                    .panel(target)
                    .ok_or_else(|| ("NOT_FOUND".into(), "panel does not exist".into()))?;
                if panel.is_search() {
                    return Err(invalid("disable search through settings.update"));
                }
                let members = ordered(&next, target);
                if !members.is_empty() && !release_items {
                    return Err(invalid("panel is not empty; set release_items explicitly"));
                }
                if !members.is_empty() {
                    items_index().release(&mut next, &members)?;
                    membership = true;
                }
                next.remove_panel(target);
            }
            Operation::Assign {
                item_ids,
                pane_id,
                pane_ref,
            } => {
                membership = true;
                let target = match (pane_id, pane_ref) {
                    (Some(raw), None) => id(raw)?,
                    (None, Some(reference)) => id(refs
                        .get(reference)
                        .ok_or_else(|| invalid("unknown panel ref"))?)?,
                    _ => return Err(invalid("provide exactly one of pane_id/pane_ref")),
                };
                items_index().assign(&mut next, target, item_ids)?;
            }
            Operation::Sort {
                pane_id,
                descending,
                sort_column,
            } => {
                let target = id(pane_id)?;
                editable(&next, target)?;
                let previous =
                    (!next.panel(target).unwrap().fixed_grid()).then(|| ordered(&next, target));
                if *sort_column == luciddesk_api::FolderColumn::Name {
                    let order = sorting::Order::Name { descending: *descending, folders: folders_set };
                    sorting::apply_order(&mut next, target, order).map_err(invalid)?;
                } else {
                    let metadata = metadata.ok_or_else(|| invalid("sort metadata is not ready"))?;
                    let mut items: Vec<_> = ordered_desktop_items(&next, target)
                        .iter()
                        .map(|item| {
                            let details = metadata
                                .get(&item.identity().persistent_key())
                                .cloned()
                                .ok_or_else(|| invalid("sort metadata missing for an item"))?;
                            Ok(Item {
                                identity: item.identity().clone(),
                                label: item.display_name().to_owned(),
                                image: None,
                                details,
                            })
                        })
                        .collect::<Result<_, (String, String)>>()?;
                    folder::sort_items(&mut items, (columns::index(*sort_column), *descending));
                    let ranks = items
                        .iter()
                        .enumerate()
                        .map(|(i, item)| (item.identity.persistent_key(), i))
                        .collect();
                    sorting::apply_order(&mut next, target, sorting::Order::Ranked(&ranks))
                        .map_err(invalid)?;
                }
                if let Some(previous) = previous {
                    reordered.extend(sorting::reordered_keys(previous, ordered(&next, target)));
                }
            }
            Operation::Position {
                pane_id,
                item_id,
                column,
                row,
                x,
                y,
            } => {
                let target = id(pane_id)?;
                editable(&next, target)?;
                let panel = next.panel(target).unwrap();
                if !panel.fixed_grid() {
                    return Err(invalid("disable auto_compact before positioning items"));
                }
                let free = panel.free_layout();
                let slot = items_index().slot(item_id)?;
                let item = &mut next.desktop_items_mut()[slot];
                if !matches!(item.placement(), DesktopPlacement::Pane { pane_id, .. } if *pane_id == target)
                {
                    return Err(invalid("item must already belong to the target pane"));
                }
                if free {
                    let (Some(x), Some(y), None, None) = (x, y, column, row) else {
                        return Err(invalid(
                            "free layout requires x/y only, in content-relative DIP",
                        ));
                    };
                    item.set_pane_position(Some(luciddesk_core::PointDip::new(*x, *y)));
                } else {
                    let (Some(column), Some(row), None, None) = (column, row, x, y) else {
                        return Err(invalid("grid layout requires column/row only"));
                    };
                    let position = GridPosition::new(*column, *row);
                    if next.desktop_items().iter().enumerate().any(|(at, i)| {
                        at != slot
                            && i.placement()
                                == &(DesktopPlacement::Pane {
                                    pane_id: target,
                                    position,
                                })
                    }) {
                        return Err(invalid(
                            "target cell is occupied; other icons will not be moved",
                        ));
                    }
                    next.desktop_items_mut()[slot].set_placement(DesktopPlacement::Pane {
                        pane_id: target,
                        position,
                    });
                }
                membership = true;
            }
            Operation::Reorder { pane_id, item_ids } => {
                membership = true;
                let target = id(pane_id)?;
                editable(&next, target)?;
                let requested = items_index().keys(item_ids)?;
                let existing = ordered(&next, target);
                if requested.iter().collect::<HashSet<_>>()
                    != existing.iter().collect::<HashSet<_>>()
                {
                    return Err(invalid(
                        "reorder requires every current member exactly once",
                    ));
                }
                items_index().order(&mut next, target, &requested);
                if !next.panel(target).unwrap().fixed_grid() {
                    reordered.extend(sorting::reordered_keys(existing, requested));
                }
            }
        }
    }
    refs.retain(|_, raw| id(raw).is_ok_and(|id| next.panel(id).is_some()));
    if next.tab_groups() != workspace.tab_groups() {
        let saved = saved_positions()?;
        for group in next.tab_groups() {
            if workspace.tab_group(group.active) == Some(group) {
                continue;
            }
            let panel = next.panel(group.active).unwrap();
            let physical = geometry.get(&group.active).copied()
                .or_else(|| observed.expanded_bounds(panel))
                .or_else(|| saved.get(&group.active).copied())
                .unwrap_or_else(|| control::geometry::scale_bounds(panel.rect(), monitors));
            for id in &group.members {
                geometry.insert(*id, physical);
            }
        }
    }
    let mut diff = changes(summary(workspace, ids), summary(&next, ids));
    folders.retain(|id, _| next.panel(*id).is_some());
    let folders_after: serde_json::Map<_, _> = folders
        .iter()
        .map(|(id, p)| (id.get().to_string(), control::folders::preferences(p)))
        .collect();
    let folders_changed = folders_before != folders_after;
    if !folders.is_empty() {
        diff["folder_preferences"] = changes(Value::Object(folders_before), Value::Object(folders_after));
    }

    let mut physical_moves = HashSet::new();
    let layout = if geometry.is_empty() {
        None
    } else {
        geometry.retain(|id, _| next.panel(*id).is_some());
        diff["geometry"] = Value::Object(
            geometry
                .iter()
                .map(|(id, r)| (
                    id.get().to_string(),
                    control::geometry::describe(*r, monitors)
                ))
                .collect()
        );
        let mut positions = saved_positions()?.clone();
        positions.retain(|id, _| next.panel(*id).is_some());
        // On different DPIs, identical stored DIP rectangles can represent
        // different physical windows. Compare only explicitly targeted panes.
        for (id, target) in geometry {
            if positions.get(&id) != Some(&target)
                || workspace.panel(id).is_some_and(|panel| observed.differs_from_target(panel, target))
            {
                physical_moves.insert(id);
            }
            positions.insert(id, target);
        }
        Some((topology, positions.into_iter().collect()))
    };
    Ok(Prepared {
        token: luciddesk_api::request_id(),
        base: plan.base.clone(),
        expires: Instant::now() + TTL,
        refs,
        diff,
        action: PreparedAction::Workspace(WorkspaceChange {
            operation_count: plan.operations.len(),
            next,
            membership,
            reordered,
            layout_observation: layout.as_ref().map(|_| observed.clone()),
            layout,
            folders: folders.into_iter().collect(),
            folders_changed,
            physical_moves,
        }),
    })
}
