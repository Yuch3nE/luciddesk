# Settings, defaults and startup

## Choose scope before changing values

Query `settings get --json`. `data.values` holds loaded TOML settings; `data.workspace_values` holds SQLite workspace preferences. Each `settings.update` must be the sole operation in its plan and cannot mix both persistence domains. Omitted keys stay unchanged; unreloaded edits on disk are not reflected.

| User intent | Scope |
| --- | --- |
| Change one pane's icon/list view, icon-only mode, or icon size | `pane.update`; check `capabilities.pane_display` and [Change one pane](desktop-layout.md#change-one-pane). |
| Choose icon display for future panes | `panel_defaults.icon_only` / `panel_defaults.icon_size` (existing panes unchanged). |
| Choose default folder view/columns | `folder_defaults.*` (existing folder panes unchanged). |
| Set snapped-pane gap | `interface.snap_gap` in physical pixels (not the drag threshold). |
| Enable snapping during manual dragging | `panel_defaults.snap` (use `pane snap` to position a pane now). |

Do not assume every `panel_defaults.*` key is new-pane-only (`grid_scale` and `snap` also affect current behavior). Appearance and font settings are app/workspace settings, not per-pane overrides.

## Preview a settings map

Write a typed UTF-8 JSON map without BOM, for example `{"panel_defaults.snap":true}`, then run `settings update --input settings.json --dry-run --json` (or `--input -` via stdin). Review `data.diff`, apply `data.next_step.args`, then verify saved values and `data.runtime` separately. If runtime activation fails (`presentation_status:failed`), inspect the error/dependency before deciding whether to preview a fresh same-value update to retry activation.

- **`cli.enabled: false`**: Cuts off subsequent online queries and receipts; only use when explicitly requested, inspect the apply response, and note that re-enabling requires the Settings UI.
- **`diagnostics.level`**: Change only for requested diagnostics and restore its prior value afterward.
- **Backup policy keys (`backup.*`)**: Configure schedule/retention only; for backup files and restore use the workflow below.

## Edit automatic classification rules

1. Run `settings get --json` and `pane list --json`.
2. Read `data.values["desktop.classification"]`—it is a JSON **string** containing `enabled` and the ordered `rules` array (for first-time setup with no saved key, start from `{"enabled":false,"rules":[]}`).
3. Parse once, apply only requested edits, and preserve unrelated rules, priority order (first matching rule with a usable target wins), and the global `enabled` flag. Set `target_panel` to a live `kind:"desktop"` pane ID as a **JSON integer** (not a string).
4. Serialize the classification object to a JSON string, then wrap it in the outer settings map (UTF-8 without BOM):

```json
{"desktop.classification":"{\"enabled\":false,\"rules\":[{\"target_panel\":1,\"item_type\":\"file\",\"extensions\":[\"pdf\"]}]}"}
```

5. Preview with `settings update --input classification.json --dry-run --json`, inspect the full diff, apply, and verify saved rules. Global `enabled` governs new desktop icons; for existing icons see [Preview one-click organize](desktop-layout.md#preview-one-click-organize).

## Back up, export or restore configuration

Check `capabilities --json` first (older apps omit `backup.*`). Backups store settings and panel layouts—never user files or plugin-owned settings. Never copy or edit the live database directly.

- `backup list --json`: list exact backup paths and `busy` state.
- `backup create --dry-run --json`: create a manual backup in the app backup directory.
- `backup export --path C:\Backups\export.db --dry-run --json`: export current config (add `--source ABSOLUTE_BACKUP_PATH` to export an existing backup).
- `backup restore --path ABSOLUTE_BACKUP_PATH --dry-run --json`: replace current settings and layout—use only when explicitly requested, never as cleanup or troubleshooting.

**Operational rules:**
- **Idle gate:** Check `status.data.workspace_save_pending` before previewing; if busy, a blocked preview returns `BUSY` with `operation_submitted:false` and `next_step.action:wait_for_idle` (`status` or `backup list`). Wait using the provided read-only query within a deadline, then fetch fresh context and preview again (never apply an old token). GUI and CLI share this busy gate.
- **Preview limits:** Each backup action requires its own plan. Export targets need an existing parent directory and must not already exist (no overwrite flag). Restore preview validates and freezes a private copy (max 64 MiB; standalone backup files only, not the live DB); edits to the source afterward are ignored.
- **Async receipts & rollback:** Retain the apply request ID and poll `request get` until `data.result.data.operation_status` is terminal (`pending` is acceptance, not completion). Create/export return `path`; restore returns `rollback_path`. Restore aborts on concurrent edits and rolls back on reload failure (`commit_status:rolled_back` means restore failed and prior state was recovered). On `unknown` or `rollback_error`, inspect state and keep `rollback_path`—never auto-retry restore.
- **After restore:** Discard prior plans/cached IDs and re-query settings and workspace. If the restored config disables CLI control, verify in the app UI without bypassing the setting.

## Fonts

1. Run `font list --json`. While `busy:true` (`data.cli.outcome:pending`), follow `next_step` (`poll_resource`) within a deadline. If `error` is set (`FONT_DISCOVERY_FAILED`), inspect the failure (`inspect_state`) rather than reading an empty list.
2. Pick an exact returned family (or `""` for the language default), apply `{"font.family":"EXACT_RETURNED_FAMILY"}` via `settings update` (do not mix with TOML settings in one plan), and verify `data.runtime.font_family`.
3. Results cache for 60 seconds and invalidate on language sample changes; compare `generation` across polls.

## Login startup

1. Run `startup get --json`. Follow `poll_resource` within a deadline while `busy:true`, and check `error` before acting. Distinguish `status`, `registered`, and `effective_enabled`; require `editable:true` before changing startup.
2. Preview `startup set --enabled true --expected-status OBSERVED_STATUS --dry-run --json` (or `--enabled false`) using the exact freshly observed `status` (`off`, `enabled`, or `disabled_by_windows`). Submit alone and retain the request ID; never bypass Windows policy or switch installations.
3. Poll `request get` until `operation_status` is terminal, inspect `commit_status`, `startup_status`, and `error`, then re-query `startup get`. On `unknown`, inspect OS state before acting again; see [Plans and recovery](plans-and-recovery.md).
