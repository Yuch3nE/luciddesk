# Desktop organization and layout

## Decide what to change

- For a general cleanup, inspect existing panes and unassigned icons. Start with the user's categories, then consult existing rules with `organize preview --agent` when available. Reuse suitable desktop panes. Keep assigned icons, existing positions and unrelated panes intact unless the task includes changing them.
- For a one-time classification, assign only clear matches. Create a pane when the task calls for a new group and no suitable destination exists. Leave ambiguous items in place and report them. If multiple targets still fit after checking kind, group, monitor and membership, clarify before moving items.
- For a layout request, preserve membership and rules. Sort or repack only when requested. A locked pane, collapsed window or occupied cell is a constraint to report or work around within scope.
- For future icons, edit [automatic classification rules](settings-startup.md#edit-automatic-classification-rules) only when requested. Treat applying rules to existing icons as a separate decision.

## Preview one-click organize

When `capabilities --agent` lists `organize.preview`, run `organize preview --agent` to inspect the app's existing classification rules against its current desktop snapshot. Read `data.groups` by target pane and `data.skipped` for machine-readable skip reasons. The preview is read-only and has no apply token. For explicitly requested moves, use the app's **Apply organize** workflow or preview and apply a separate CLI assignment plan for the requested items.

## Change one pane

Find the pane with `pane list --agent`. Use `pane get 1 --agent` for its current options and `help pane update --agent` for the accepted fields. Check `data.pane_display` in capabilities when support is uncertain. Use `pane update` on the named desktop or folder pane, including an inactive tab: `list_view`, `icon_only`, and `icon_size` apply to both kinds and pin those settings independently. On desktop panes only, `auto_compact` and `align_icons_to_grid` pin the arrangement. Use `folder update` for folder sorting and column selection (`visible_columns`, `column_widths`). List view stores icon preferences for the next switch back. Adjust global defaults only when requested. Changing display options alone leaves the window size unchanged.

A locked pane still permits display changes. Position, size and title edits require an unlock within the user's scope. Lock, collapse and topmost settings affect the tab group.

## Group icons, then size and place panes

Use `item list --unassigned --agent` for loose icons or `item list --pane 1 --agent` for membership. Folder entries and desktop icon IDs belong to different resources. Batch related moves using the [create and assign example](workflows.md#create-two-groups-in-one-transaction). After apply, resolve new IDs from `data.refs` and verify membership and desktop sync.

For paths and grid or free positions, use `item list --pane 1 --json` or the summary's `data.cli.full_args`. For multi-pane geometry, tab membership and occupied cells, use `workspace get --json`. For existing IDs, apply requested display and order changes before fitting. Fit anchors before placing dependents. These operations can share one reviewed plan. Verify membership, order and final bounds.

## Fit and snap semantics

| Goal | Decision | Verify |
| --- | --- | --- |
| Size to content | Use `pane fit` or `folder fit` after the content is ready. A tab window fits its tallest member. | Check `content_layout`, actual columns and bounds. Labels, tabs and occupied cells can increase the required size. |
| Place beside a fixed anchor | Use `pane snap`. Omit the column count to preserve DIP size. Keep both windows expanded. The anchor may be locked. | Check `window_bounds_px` and the configured physical-pixel gap. The anchor must stay fixed. |
| Make top-right columns | Use [the monitor example](workflows.md#arrange-two-columns-on-the-second-monitor) only for this requested arrangement. | Check the work-area edge, column order and spacing. |
| Position explicitly | Use `pane geometry` with the queried monitor and work-area-relative DIPs. Respect `minimum_size_dip`. | Compare saved geometry and visible bounds in their own units. Re-query after display changes. |

Snap and arrange are one-time operations. Exclude dynamic search windows and duplicate tab groups. Check for collisions, auto-hide and work-area overflow. On conflict, refresh bounds and review a new preview. Never shrink icons, hide items or change global snapping to force a fit.

## Sorting and precise icon layout

- `pane sort` and `item reorder` repack into the visible columns and can erase gaps. Reorder needs every member once. Use `folder update` for folder sorting. Verify grid order by row and column.
- To preserve gaps, turn off automatic packing. For free placement, disable grid alignment. Enabling packing enables alignment. Re-enabling alignment alone snaps to nearby cells while keeping packing off.
- Assign an icon before `item position` and use `help item position --agent` for the coordinate pair matching the layout. Swap occupied grid cells through a free cell. Free positions may overlap. Verify `placement.position_dip` for free layouts.
- Fit preserves occupied positions, which can increase the requested column count. Narrowing the window can introduce horizontal scrolling.

## Membership and tabs

- **Desktop sync and removal.** Assignment and release require desktop integration. Receipts may stay `pending` while Explorer confirms visibility. Check `data.desktop_sync_status` with `status --agent`. An open native menu can defer sync. Removing a nonempty desktop pane requires `release_items:true`. Releasing icons and removing a pane leave the actual files intact.
- **Tab operations:** Ordinary desktop panes support `tab.merge`, `tab.select`, `tab.reorder` (complete `pane_ids`), and `tab.detach`.
- **Locks & bounds in tab groups:** `tab.merge` appends an unlocked source group while keeping the target's active tab, window bounds, and shared options (including target lock). Locked groups still allow `tab.select` and `tab.reorder`; `tab.detach` requires an unlock and keeps expanded bounds.
- **Scope & verification:** Window geometry and lock/collapse/topmost apply to the whole tab group; titles, display, arrangement, and item order belong to individual panes. After `tab.merge` + `tab.select` in one plan, verify active tab plus both saved `geometry` and `window_bounds_px`.
