# Plans and recovery

## Batch plans

Batch related desktop edits into one plan for validation and persistence. Use a separate single-operation plan for each backup, settings update, startup change, folder navigation or refresh, and search action.

1. Use `workspace get --agent` for fresh `context`, IDs, pane kinds, locks, memberships and tab groups. If positions, paths or geometry matter, start with `workspace get --json` or run the summary's `data.cli.full_args`. Use the complete `context` from the snapshot you reviewed. Refresh cached capabilities after an instance change.
2. Build UTF-8 JSON without a BOM. Set `protocol_version` to 1, copy `context` to `base` and order the `operations`. Use dotted names in JSON and space-separated words on the CLI. See `help plan preview --agent` for templates.

```json
{
  "protocol_version": 1,
  "base": {
    "instance_id": "...", "state_version": "...",
    "inventory_version": "...", "topology_token": "..."
  },
  "operations": [{"op": "pane.update", "pane_id": "1", "title": "Work"}]
}
```
3. Run `plan preview --input FILE_OR_DASH --agent`. For `--input -`, send the JSON on stdin and close it.
   - Check `ok`, `data.provisional_refs`, and the relevant sections of `data.diff`.
   - Use `data.diff_summary` to locate up to 50 changes. Paths are JSON Pointers relative to `diff.before` and `diff.after`. Array indices are positions. Check `truncated` and inspect each `additional_sections` entry in `data.diff`. A zero count can still include a geometry change or runtime action.
4. After review, submit `data.next_step.args` exactly once for `review_then_apply`. Save the token, request ID and connection flags together. The returned array uses `--json`. Appending `--agent` would block submission. Resolve new IDs with `data.refs`, verify the result and get fresh context before another plan.

### Plans and shortcuts
- To create and assign in one plan, put `pane.create` (`ref`, `title`) before `item.assign` (`pane_ref`, `item_ids`). Other operations require real pane IDs. Preview tokens expire after 5 minutes and may be evicted earlier.
- Shortcut `--input` omits `op`. Send a plain settings map for `settings update`. `item reorder` can also take a complete array of item IDs. Do not repeat fields across flags and JSON. Use JSON for structured fields and literal strings starting with `--` or equal to `-h`.

## Next-step decisions

Use `help --json` for the full `data.output_contract`. Read `data.cli.phase`, `data.cli.outcome` and any `data.cli.issue.path` along with the original response. For `request get`, outer `ok:true` confirms only the lookup. Inspect `data.result.ok` and `data.result.data` for the original submission. A successful lookup can contain a failed or partially applied change.

Follow `data.next_step` within the user's scope. Pass `args` unchanged as an argument array, including its output mode and workspace assertion. Send any `stdin_json` as UTF-8 without BOM and close stdin. A manual step may omit arguments.

- For `review_then_apply`, inspect all affected resources and the full relevant diff before submitting. Only this action carries the reviewed submission. `data.cli.full_args` fetches a fresh read.
- For `wait_for_idle`, nothing was submitted. Poll only the supplied read until the condition holds. Recheck targets and use fresh context as `base` with `data.next_step.operations` or the original operations. Pass any `data.next_step.apply_request_id` to the new preview via `--apply-request-id`. Review the new diff.
- For `wait_and_preview` or `retry_preview`, pass the supplied plan and arguments unchanged. `--request-id` identifies the preview. Keep `--apply-request-id` when present so the eventual `review_then_apply` uses the reserved submission ID. No apply receipt exists for a preview.
- For reads, follow the provided filters, cursors and delays. Discard partial pages on a listing restart. See [folder and search paging](folder-search.md).
- For `query_receipt`, poll the original apply ID. For `inspect_state` or `verify_state`, check the resource affected by the reviewed operation. See [restore verification](settings-startup.md#back-up-export-or-restore-configuration) for backup restores.

Respect `retry_after_ms` and a bounded deadline. If hints are absent, use the original statuses and retained request arguments. Stop when terminal, superseded or blocked.

## Recover without repeating effects

Direct `plan apply` and shortcut submissions return `data.recovery`: retain the whole object (`query_args` looks up the original receipt; `retry_args` replays the exact apply with the original token, request ID, `--data-dir`, protocol version, and timeout).

- On timeout or transport failure after submission, check the receipt first. A timeout leaves accepted work running. Rerunning a shortcut can duplicate effects. Reusing the ID with different content returns `REQUEST_ID_REUSED`.
- Check `data.cli.outcome` and the original receipt.
  - For `pending`, prefer the supplied lookup arguments. Otherwise use `request get --id APPLY_ID --json` in the same workspace. Back off from 250 ms to 2 s within a deadline. Report the original ID if unresolved.
  - Prefer `data.cli.outcome`. A failed presentation or operation alone does not establish a database commit. With `commit_status: committed`, the outcome is `partial`; verify the saved state and inspect the failed effect. With `not_committed` or `not_persisted`, a failed effect is `failed`.
  - `rolled_back`: verify the recovered state and keep the rollback path. `unknown`: inspect the original receipt and target state before deciding how to proceed. Do not replay a restore automatically.
  - `superseded`: later changes replaced the requested desktop membership; preserve those changes.
  - A failed lookup or a blocked replay leaves the original outcome unknown. Even `dispatch_started:false` describes only this attempt. Keep the apply ID. If control was disabled, verify in the app. After a restart or `RESULT_UNKNOWN`, inspect current state because receipts and item IDs are instance-local. Report any remaining uncertainty and stop.
- **Connection reuse:** The CLI may reuse a pipe across phases of one invocation, but never retries a failed mutation automatically.

| Error code | Recovery |
| --- | --- |
| `CONFLICT` | Refresh state and preview only the changes still needed. |
| `PLAN_EXPIRED` | An earlier submission may have succeeded. Check the original receipt and actual effects. If the result remains uncertain, report it and stop. |
| `PLAN_ALREADY_APPLIED`, `REQUEST_ID_REUSED` | Inspect the original receipt and current postconditions. |
| `INVALID_REQUEST` | Follow `read_help` for the closest topic. Use `help RESOURCE COMMAND --agent` for examples or `schema --json` for complete constraints. |
| `CAPABILITY_UNAVAILABLE` | Check `capabilities --agent` and the relevant backend. Folder and search operations can work without desktop integration. |
| `BUSY` | If `data.busy.phase` is `preview` and `data.operation_submitted` is `false`, follow `wait_for_idle`; otherwise inspect the busy cause and retain mutation identity if apply may have been sent. |
| `SORT_METADATA_PENDING` | Pure preview is still reading file metadata; nothing was saved. CLI polls up to `--timeout-ms` and preserves `pending_preview`; continue with the same preview request ID and never query an apply receipt. |
| `NOT_FOUND`, `PANE_LOCKED` | Re-query live targets or resolve locks within task scope. |
| `TIMEOUT`, `RESULT_TOO_LARGE` | Check the phase first. For a read or preview, follow the supplied read, paging or preview step. For a possible submission, look up the original receipt. If the receipt itself is too large, inspect the affected resources and report anything still unverified. |
| `PERSISTENCE_ERROR` | Report failure and inspect current state before planning again. |
| `APP_NOT_RUNNING`, `TRANSPORT_ERROR`, `ACCESS_DENIED`, `DATA_DIR_MISMATCH`, `PROTOCOL_MISMATCH` | See [CLI launch and connection](cli-launch.md). |

Prefer `error.code` over parsing error messages. Stop polling once a result is terminal; queries and previews never persist changes.

## Recover a timed-out backup export

Keep the original request ID and destination. Use `data.recovery.query_args` or `request get --id APPLY_ID --json` in the same instance. While pending, poll within a deadline. Inspect `data.result.ok` and `data.result.data.operation_status`. On completion, confirm the reported path matches the requested export. If the receipt is unavailable or the app restarted, inspect the destination and report uncertainty. Never repeat the export blindly.
