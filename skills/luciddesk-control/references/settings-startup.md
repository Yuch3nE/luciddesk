# Settings, defaults and startup

Use only for a request about LucidDesk. A one-time cleanup does not authorize changing future defaults, exporting data, restoring a backup or changing Windows startup.

## Choose scope before changing values

Read `settings get --agent`. `data.values` holds loaded TOML settings and `data.workspace_values` holds SQLite workspace preferences. Keep each `settings.update` in a separate plan for one persistence domain. Omitted keys stay unchanged. Disk edits only appear after reload.

| User intent | Scope |
| --- | --- |
| Change one pane's icon/list view, icon-only mode, or icon size | `pane.update`; check `capabilities.pane_display` and [Change one pane](desktop-layout.md#change-one-pane). |
| Choose global icon display | `panel_defaults.icon_only` and `panel_defaults.icon_size` also update existing panes that inherit each setting. |
| Choose global folder view or columns | `folder_defaults.list_view` and `folder_defaults.show_*` apply to new folders and existing folder panes that inherit the view or column selection. |
| Set snapped-pane gap | `interface.snap_gap` in physical pixels (not the drag threshold). |
| Enable snapping during manual dragging | `panel_defaults.snap` (use `pane snap` to position a pane now). |

Check the scope of each `panel_defaults.*` key. Global changes can affect existing panes immediately. Read `view_inheritance` with `pane get 1 --agent` or `pane list --json` for multiple panes. For folders, check `preferences.inherit_columns` with `folder get` when available. Appearance and fonts can affect the whole app or workspace.

## Preview a settings map

Write a typed JSON map to `settings.json` in UTF-8 without a BOM.

```json
{"panel_defaults.snap":true}
```

Preview with `settings update --input settings.json --agent` (or `--input -` via stdin). After applying, verify saved values and `data.runtime` separately. If activation fails (`presentation_status:failed`), inspect the error or dependency before considering a fresh same-value preview.

- Disable `cli.enabled` only on explicit request. On a confirmed save with `data.cli_enabled: false`, verify in Settings → General → Automation. Older apps can omit this field, so check the reviewed plan and commit status. A failed save alone gives no evidence the switch changed. Only the UI can re-enable control.
- **`diagnostics.level`**: Change only for requested diagnostics and restore its prior value afterward.
- **Backup policy keys (`backup.*`)**: Configure schedule/retention only; for backup files and restore use the workflow below.

## Edit automatic classification rules

1. Read `settings get --agent` and `pane list --agent`.
2. Read `data.values["desktop.classification"]`—it is a JSON **string** containing `enabled` and the ordered `rules` array (for first-time setup with no saved key, start from `{"enabled":false,"rules":[]}`).
3. Parse once, apply only requested edits, and preserve unrelated rules, priority order (first matching rule with a usable target wins), and the global `enabled` flag. Set `target_panel` to a live `kind:"desktop"` pane ID as a **JSON integer** (not a string).
4. Serialize the classification object to a JSON string, then wrap it in the outer settings map (UTF-8 without BOM):

```json
{"desktop.classification":"{\"enabled\":false,\"rules\":[{\"target_panel\":1,\"item_type\":\"file\",\"extensions\":[\"pdf\"]}]}"}
```

5. Preview with `settings update --input classification.json --agent`, inspect the full diff, apply, and verify saved rules. Global `enabled` governs new desktop icons; for existing icons see [Preview one-click organize](desktop-layout.md#preview-one-click-organize).

## Route future PDFs to Work

Read `settings get --agent` and identify the desktop target with `pane list --agent`. Follow the rules above to add the PDF rule without displacing higher-priority rules. If classification is disabled, explain that enabling it affects all saved rules and confirm scope if unclear.

Preview `settings update --input classification.json --agent`. Verify the saved rule order, numeric target and global flag. Use `organize preview --agent` to inspect matches on current icons, even when automatic classification is off. That preview cannot prove future activation. Leave existing icons in place unless separately requested.

## Back up, export or restore configuration

For a list, run `backup list --agent` directly. Before a change, check `capabilities --agent` if backup support is uncertain. Backups cover settings and panel layouts. They exclude user files and plugin-owned settings. Never copy or edit the live database directly.

- `backup create --agent` previews a manual backup in the app backup directory.
- `backup export --path C:\Backups\export.db --agent` previews exporting the current configuration. Add `--source ABSOLUTE_BACKUP_PATH` for an existing backup.
- `backup restore --path ABSOLUTE_BACKUP_PATH --agent` previews replacing settings and layout. Restore only on explicit request.

If a preview returns `BUSY`, follow [`data.next_step`](plans-and-recovery.md#next-step-decisions). For `wait_for_idle`, poll until idle and preview again with fresh context. For `retry_preview`, reuse the supplied arguments and plan unchanged. Exports require an existing parent and a new filename. Restore preview freezes a private copy of a standalone backup. Later edits to the source are ignored. Read `data.backup.max_source_bytes` from live capabilities. A null value means no fixed size cap. Staging and rollback still need disk space.

Before applying a restore, check `data.diff.restored_cli_enabled`. If false, warn that a successful restore blocks receipt lookup.

For all three operations, keep the apply ID and poll `request get` within a deadline while pending. For create or export, verify the output `path`.

After a restore, keep any `rollback_path` and discard stale plans and resource IDs. Never retry automatically. Verify both `settings get --agent` and `workspace get --json`. A backup listing only shows records. If access stops, verify in the app and report any remaining uncertainty.

- `committed` with a failed operation means configuration was replaced. Check the restored state.
- For `rolled_back` or `not_committed`, check the previous state and report any cleanup error.
- For `unknown` or a non-null `rollback_error`, preserve the recovery copy, report uncertainty and stop.

## Fonts

1. Run `font list --agent`. While `busy:true` (`data.cli.outcome:pending`), follow `next_step` (`poll_resource`) within a deadline. If `error` is non-null (the CLI reports it as `data.cli.issue.code: "FONT_DISCOVERY_FAILED"` with `data.cli.outcome: "failed"`), follow `inspect_state` and inspect `data.error` rather than treating the empty list as no fonts.
2. Pick an exact returned family (or `""` for the language default), apply `{"font.family":"EXACT_RETURNED_FAMILY"}` via `settings update` (do not mix with TOML settings in one plan), and verify `data.runtime.font_family`.
3. Results cache for 60 seconds and invalidate on language sample changes; compare `generation` across polls.

## Login startup

1. Run `startup get --agent`. Follow `poll_resource` while `busy:true` within a deadline. Inspect `error` and `warning`. Registration and effective startup can differ.
2. If `status` is `disabled_by_windows`, the registration still exists but `effective_enabled` is false. Even with `editable:true`, re-enabling requires Windows Startup Apps. Report this to the user. Remove the registration only when explicitly requested. Stop for policy restrictions, another installation, unknown state or `editable:false`.
3. For `off` or `enabled`, skip an already satisfied request. Otherwise preview `startup set --enabled true --expected-status off --agent` or `startup set --enabled false --expected-status enabled --agent`. For authorized removal of a disabled registration, use `--enabled false --expected-status disabled_by_windows`. Always match the observed status. Submit alone and retain the apply ID.
4. Poll `request get --id APPLY_ID --json` until `operation_status` is terminal within a deadline. Inspect `commit_status`, `startup_status` and `error`. Re-query `startup get` and verify both `registered` and `effective_enabled`. On `unknown`, inspect OS state before acting again. See [Plans and recovery](plans-and-recovery.md).
