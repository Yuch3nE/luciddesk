# Worked LucidDesk tasks

Use live IDs, monitors and paths in place of the examples. For every change, [review the diff and submit the exact returned arguments](plans-and-recovery.md#next-step-decisions). Verify the result before starting a dependent step.

## Choose the first step

- “Group loose PDFs in my LucidDesk Work pane” calls for the read-only inventory checks below. Use the monitor list first for a cross-display request.
- “Clean up the desktop” or “Put these PDFs in Work” can mean grouping icons or moving files. Clarify the intended effect and destination before running commands.
- Moving downloads to a directory, searching all Windows drives and reviewing unrelated startup programs fall outside this skill.

## Sort loose PDFs into an existing Work pane

1. Use `item list --unassigned --json` to check actual PDF paths even when Explorer hides extensions. Resolve Work with `pane list --agent`. If titles repeat, use `pane get 1 --agent` and `item list --pane 1 --agent` to check kind, location and contents. Clarify any remaining ambiguity.
2. If the user specified Work, use that destination. For rule-based grouping, check `organize preview --agent` when supported and intersect its matches with the requested loose PDFs. Leave uncertain items and other pane members alone.
3. Preview `item assign --pane 1 --ids ITEM_A,ITEM_B --agent`. Skip an empty selection. After apply and desktop sync, check `item list --pane 1 --agent` and the unassigned list. Report skipped items. Keep layout and future rules unchanged.

## Create two groups in one transaction

For a request to create Work and Games, first check for existing destinations. If both are new, use the complete `context` from `workspace get --agent` as `base`. Replace the sample items and context before sending this plan to `plan preview --input - --agent`.

```json
{
  "protocol_version": 1,
  "base": {
    "instance_id": "...", "state_version": "...",
    "inventory_version": "...", "topology_token": "..."
  },
  "operations": [
    {"op":"pane.create","ref":"work","title":"Work"},
    {"op":"item.assign","pane_ref":"work","item_ids":["ITEM_A"]},
    {"op":"pane.create","ref":"games","title":"Games"},
    {"op":"item.assign","pane_ref":"games","item_ids":["ITEM_B"]}
  ]
}
```

Check both provisional refs and all moves. For an existing destination, omit its create and replace `pane_ref` with the real `pane_id`. After apply use `data.refs` for new IDs and confirm both memberships. Plan any requested fits separately with these IDs.

## Arrange two columns on the second monitor

Use `monitor list --agent` to identify the display by work area and DPI. Confirm the target when ambiguous. Read `workspace get --json` for full geometry, tabs, locks, expanded state and content layout. For an explicit top-right layout, preview `pane arrange --input layout.json --agent` using this file.

```json
{"monitor_id":"MONITOR_ID","columns":[["1","2"],["3"]],"icon_columns":6}
```

Panes 1 and 2 form the left column. Pane 3 sits at the top right. Check the monitor ID in `data.diff.geometry`. After applying, verify `window_bounds_px` and gaps on that monitor, especially when the displays use different scales. For an existing anchor use [snap or geometry](desktop-layout.md#fit-and-snap-semantics) instead. On a topology change, refresh monitors and preview again.

## Map a project folder and fit five visible rows

Check `pane list --json` for existing `folder_path` mappings. If needed, preview `folder create --title Projects --path "C:\Projects" --agent`. After apply resolve `data.refs.created` and use that ID in place of 1. With [pagination](folder-search.md#page-through-a-large-directory), check `folder get 1 --limit 1 --agent` for the intended path and `pane get 1 --agent` for layout readiness.

For a requested list view, preview `folder update --id 1 --list-view true --agent` and verify the change before previewing `folder fit --id 1 --max-rows 5 --agent`. Confirm bounds and scrolling. Stop if the mapping is unavailable or loading fails.

## Other LucidDesk requests

Only when the user asks for the corresponding LucidDesk feature, see [future classification](settings-startup.md#route-future-pdfs-to-work), [search across pages](folder-search.md#find-pdfs-across-search-pages) or [backup export recovery](plans-and-recovery.md#recover-a-timed-out-backup-export).
