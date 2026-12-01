# Desktop organization and layout

## Preview one-click organize

When `capabilities --json` lists `organize.preview`, run `organize preview --json` to inspect the app's existing classification rules against its current desktop snapshot. Read `groups` by target pane and `skipped` for machine-readable skip reasons. The preview is read-only and has no apply token. For explicitly requested moves, use the app's **Apply organize** workflow or preview and apply a separate CLI assignment plan for the requested items.

## Change one pane

Check `capabilities.pane_display` before using display fields on an older app.

- **Per-pane display:** `pane update --id ID --list-view false --icon-only true --icon-size medium --dry-run --json` updates only the named desktop or folder pane (including inactive tabs). `icon_size` accepts `small`, `medium`, or `large`; omitted fields keep their current value.
- **View interaction:** List view saves icon preferences for the next switch back to icon view; icon size does not change list rows. Pass `--list-view false` to show icons.
- **Locks & tab scope:** Locked panes still allow display changes; position, size, and title changes require an explicit unlock. Lock, collapse, and always-on-top apply to the whole tab group.
- **Scope vs defaults:** For "make this pane compact", update the named pane rather than global defaults. Use `panel_defaults.icon_only` / `panel_defaults.icon_size` in `settings.update` only for future panes, and never use `panel_defaults.grid_scale` as a substitute for icon size (it scales layout spacing too).
- **Resizing after display edits:** Changing display options does not resize the pane. To resize in one transaction, place `pane.update` before `pane.fit` or `folder.fit` in the same plan.

## Group icons, then size and place panes

1. Query `workspace get --json` for multi-pane organization, or `pane list` / `item list --unassigned` / `item list --pane ID` (with `--json`) for narrow edits. Folder entries are not desktop item IDs.
2. Classify only the requested items by display name/path. Reuse suitable panes, preserve unrelated membership, and leave ambiguous items unchanged or clarify their destination.
3. Batch membership edits in one plan using [Plans and recovery](plans-and-recovery.md) (example `operations` array, not a full plan):

```json
[
  {"op":"pane.create","ref":"work","title":"Work"},
  {"op":"item.assign","pane_ref":"work","item_ids":["WORK_ITEM_ID"]},
  {"op":"pane.create","ref":"games","title":"Games"},
  {"op":"item.assign","pane_ref":"games","item_ids":["GAME_ITEM_ID"]}
]
```

4. Apply once and verify membership/presentation completion. Resolve new pane IDs from `data.refs` before planning layout (fit/snap require real pane IDs).
5. If requested, order operations as: sort/reorder -> fit -> place. For known IDs these can share one plan; fit each anchor before snapping dependents so later ops see updated geometry.
6. Verify final bounds, membership, and order. Report unresolved or unchanged ambiguous items; stop resizing once the requested layout is satisfied.

## Choose the operation

Mutation examples below preview only; apply the reviewed token via `data.next_step.args` before dependent queries or actions.

| Intent | Preview command | Verify |
| --- | --- | --- |
| Six icons per row, tight content height | `pane fit --id 1 --icon-columns 6 --dry-run --json` | `pane get`: `content_layout`, `geometry`, `window_bounds_px` |
| Fit and place below pane 2, left-aligned | `pane snap --id 1 --target 2 --side bottom --align start --icon-columns 6 --dry-run --json` | Source size, shared gap, unchanged anchor |
| Keep size and place beside a pane | Same `pane snap`, omit `--icon-columns` | Source DIP size and relative position |
| Natural name order | `pane sort --id 1 --dry-run --json` | Order by `placement.row`/`column`; add `--descending true` to reverse |
| Newest modified files first | `pane sort --id 1 --sort-column modified --descending true --dry-run --json` | One-time order; arrangement mode retained |
| Preserve gaps and existing positions | `pane update --id 1 --auto-compact false --dry-run --json` | `auto_compact=false`, grid alignment retained |
| Place one grid icon | `item position --pane 1 --item-id ITEM_A --column 2 --row 3 --dry-run --json` | Exact `placement.column`/`row`; empty cell required |
| Enable free positions | `pane update --id 1 --align-icons-to-grid false --dry-run --json` | `align_icons_to_grid=false`, `auto_compact=false` |
| Place one free icon | `item position --pane 1 --item-id ITEM_A --x 180.5 --y 90 --dry-run --json` | `placement.position_dip` (content-relative DIP) |
| Rename | `pane update --id 1 --title Work --dry-run --json` | Title and unchanged membership |
| Assign selected icons | `item assign --pane 1 --ids ITEM_A,ITEM_B --dry-run --json` | Target membership and presentation completion |
| Return icons to desktop | `item release --ids ITEM_A,ITEM_B --dry-run --json` | Desktop placement; real files unchanged |
| Combine panes as tabs | `tab merge --id 1 --into 2 --dry-run --json` | Group members and retained target active tab |

For an explicitly requested top-right column layout, query `monitor list --json`, then run `pane arrange --input FILE_OR_DASH --dry-run --json`:

```json
{"monitor_id":"ID_FROM_QUERY","columns":[["LEFT_TOP_ID","LEFT_NEXT_ID"],["RIGHT_TOP_ID"]],"icon_columns":6}
```

Columns run left-to-right; panes within a column run top-to-bottom. **`pane.arrange` anchors to the top-right work-area edges**—do not use it for an unspecified organization request. For other placements, keep/place an anchor and snap dependents, or use explicit `pane.geometry`.

## Fit and snap semantics

- **Measurement & sizing:** Query `content_layout` instead of guessing grid formulas. Fit uses live row measurement (icon scale, wrapped labels, padding, actual last row) and sizes a tab window to its tallest member. Single panes may be narrower than initial defaults; tabs and list views can need more width. Check returned columns rather than assuming an exact count.
- **Fit boundaries:** Fit keeps position where possible and shifts inward only to stay on-screen. Insufficient space returns an error—adjust columns/grouping within user intent rather than shrinking icon scale, hiding items, or capping rows.
- **Gaps & alignment:** Snap and arrange use `interface.snap_gap` (default **5 physical pixels**, no per-op gap parameter), not DIP or icon-grid spacing. `side` is `left|right|top|bottom`; `align` is `start|center|end` (default `start`: top/center/bottom beside a pane, or left/center/right above/below).
- **Preconditions & conflicts:**
  - Snap uses visible window bounds (or earlier geometry in the same plan) and preserves DIP size across monitors unless `--icon-columns` is set.
  - The anchor stays fixed and may be locked; the moving pane must be unlocked. Both must be actually expanded (including effective auto-hide state)—do not alter locks or auto-hide without task authorization.
  - Out-of-bounds placement, overlap with other panes, self-snapping, duplicate tab-window entries, and search panes (dynamic height) are rejected. Loaded folders are supported.
  - Changed window bounds or collapse state between preview and apply returns `CONFLICT`: re-query and preview fresh state. For uncertain submissions, use receipt recovery.
  - Snap/arrange are one-time placements, not permanent bindings; `panel_defaults.snap` only governs manual dragging and is not required for CLI snapping.
- **Verification & explicit geometry:** Verify visual placement and physical gaps with `window_bounds_px` (never compare raw DIPs to pixels; auto-hide makes visible height differ from saved `geometry`). For `pane.geometry`, supply the queried `monitor_id` and work-area-relative DIPs fitting wholly inside the work area (minimums follow `minimum_size_dip`; search retains 260 x 160 DIP). Re-query after display topology changes.

## Sorting and precise icon layout

- **Capabilities & one-time sort:** Check `capabilities.pane_sort_columns`, `pane_arrangement`, and `item_position` on older apps. `pane.sort` accepts `sort_column=name|modified|type|size`, always defaults to ascending (pass `descending:true` for newest-first; repeating never toggles), and sorts shortcuts by their own file properties (not targets) via a background preview worker so apply uses the prepared order.
- **Reorder vs folder sort:** `item.reorder` requires every current item ID exactly once; verify grid order by `placement.row`/`column`, not array order. Folder sorting uses `folder.update`. Already-satisfied sort/fit is a no-op.
- **Arrangement modes (`pane.update`):** `auto_compact` is continuous packing, not auto-sorting. Enabling `auto_compact` enables grid alignment; disabling `align_icons_to_grid` disables `auto_compact`; re-enabling alignment snaps to nearby free cells without re-enabling compact packing. The conflicting pair `auto_compact:true, align_icons_to_grid:false` is rejected. Both fields apply only to the named desktop pane, not sibling tabs.
- **Pinning icons (`item.position`):** Turn off `auto_compact`, then position each icon (can share a plan). Provide one complete coordinate pair matching the mode: `column`/`row` (`0..10000`, occupied cells rejected—use an empty temporary cell in the same plan to swap) or content-relative DIP `x`/`y` (`0..1000000`, overlap allowed). Assign cross-pane items first (`item.position` never changes membership).
- **Layout interactions:** `pane.sort` and `item.reorder` repack into the current visible column count—never use them to refresh icons or preserve holes. `pane.fit` includes all occupied positions and may exceed requested columns. Explicit width reduction preserves icon positions with transient horizontal scrolling. Verify free layout via `placement.position_dip`, not array order or grid coordinates.

## Membership and tabs

- **Desktop sync & removal:** Assign/release require desktop integration; receipts may remain `pending` while icons load or Explorer confirms visibility (check `status.desktop_sync_status`; an open native menu can defer sync). Removing a nonempty desktop pane requires `release_items:true`; release/remove never moves or deletes real files.
- **Tab operations:** Ordinary desktop panes support `tab.merge`, `tab.select`, `tab.reorder` (complete `pane_ids`), and `tab.detach`.
- **Locks & bounds in tab groups:** `tab.merge` appends an unlocked source group while keeping the target's active tab, window bounds, and shared options (including target lock). Locked groups still allow `tab.select` and `tab.reorder`; `tab.detach` requires an unlock and keeps expanded bounds.
- **Scope & verification:** Window geometry and lock/collapse/topmost apply to the whole tab group; titles, display, arrangement, and item order belong to individual panes. After `tab.merge` + `tab.select` in one plan, verify active tab plus both saved `geometry` and `window_bounds_px`.
