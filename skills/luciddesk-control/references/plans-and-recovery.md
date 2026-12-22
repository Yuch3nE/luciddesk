# Plans and recovery

## Batch plans

Batch related desktop edits into one plan so validation and persistence form a single transaction. Backup, settings, startup, folder navigation/refresh, and search actions must each run as a separate single-operation plan.

1. Query `workspace get --json` for fresh `context`, exact IDs, pane kinds, and lock state (reuse cached capabilities unless `instance_id` changed).
2. Build UTF-8 JSON (without BOM) with `protocol_version: 1`, `base` equal to the complete returned `context`, and ordered `operations` (use dotted names in JSON, space-separated words on the CLI; see `help plan preview --json`):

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
3. Run `plan preview --input FILE_OR_DASH --json` and review before applying:
   - Check `ok`, `data.provisional_refs`, and the relevant sections of `data.diff`.
   - Use `data.diff_summary` (up to 50 leaf changes; JSON Pointer paths relative to `diff.before` / `diff.after`; array indices are positions, not IDs) as an index—always check `truncated` and every `additional_sections` entry (such as `geometry` or `runtime_action`) in `data.diff`. `change_count: 0` does not mean no layout or runtime effect.
4. Apply via `data.next_step.args` (`review_then_apply`) or `plan apply --token TOKEN --request-id UNIQUE_ID --json`, retaining the exact token, request ID, and flags. Verify postconditions using returned `data.refs` and fetch fresh context before any subsequent plan.

**Plan vs shortcut rules:**
- To create and assign in one plan, put `pane.create` (`ref`, `title`) before `item.assign` (`pane_ref`, `item_ids`). Other operations require real pane IDs. Preview tokens expire after 5 minutes and may be evicted earlier.
- Shortcut `--input` omits `op`; `settings update` takes a plain settings map, and `item reorder` also accepts a complete item-ID array. Never duplicate a field across flags and `--input`. Use `--input` JSON for structured fields or literal values starting with `--` or equal to `-h`.

## Next-step decisions

Use `help --json` for the full `data.output_contract`. Read `data.cli.phase`, `data.cli.outcome` and any `data.cli.issue.path` along with the original response. For `request get`, outer `ok:true` confirms only the lookup. Inspect `data.result.ok` and `data.result.data` for the original submission. A successful lookup can contain a failed or partially applied change.

Follow `data.next_step` within the user's scope. Pass `args` unchanged as an argument array. Send any `stdin_json` as UTF-8 without BOM and close stdin. A manual step may omit arguments.

- For `review_then_apply` review the full relevant diff before submitting. Keep the suggested ID and token together.
- For `wait_for_idle`, nothing was submitted. Poll only the supplied read until the condition holds. Recheck targets and use fresh context as `base` with `data.next_step.operations` or the original operations. Pass any `data.next_step.apply_request_id` to the new preview via `--apply-request-id`. Review the new diff.
- For `wait_and_preview` or `retry_preview`, pass the supplied plan and arguments unchanged. `--request-id` identifies the preview. Keep `--apply-request-id` when present so the eventual `review_then_apply` uses the reserved submission ID. No apply receipt exists for a preview.
- For reads, follow the provided filters, cursors and delays. Discard partial pages on a listing restart. See [folder and search paging](folder-search.md).
- For `query_receipt`, poll the original apply ID. For `inspect_state` or `verify_state`, check the resource affected by the reviewed operation. See [restore verification](settings-startup.md#back-up-export-or-restore-configuration) for backup restores.

Respect `retry_after_ms` and a bounded deadline. If hints are absent, use the original statuses and retained request arguments. Stop when terminal, superseded or blocked.

## Recover without repeating effects

Direct `plan apply` and shortcut submissions return `data.recovery`: retain the whole object (`query_args` looks up the original receipt; `retry_args` replays the exact apply with the original token, request ID, `--data-dir`, protocol version, and timeout).

**Core safety rules:**
- **Never repeat an uncertain mutation with a new request ID:** On timeout or transport error after submission, query the receipt first. Rerunning a shortcut creates a new plan and can duplicate effects. A timeout does not cancel work already accepted by the app. Reusing a request ID with different content returns `REQUEST_ID_REUSED`.
- **Receipt status handling:**
  - `pending`: unresolved; poll `request get --id APPLY_ID --json` (for example 250 ms backing off to 2 s) within a bounded deadline, then report the original request ID if still unresolved. Query the receipt, not the full workspace.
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
| `INVALID_REQUEST` | Fix input using `help RESOURCE COMMAND --json` or `schema --json`. |
| `CAPABILITY_UNAVAILABLE` | Check `capabilities --json` and backend/desktop connection; folders and search may work without desktop integration. |
| `BUSY` | If `data.busy.phase` is `preview` with `operation_submitted:false`, follow `wait_for_idle`; otherwise inspect the busy cause and retain mutation identity if apply may have been sent. |
| `SORT_METADATA_PENDING` | Pure preview is still reading file metadata; nothing was saved. CLI polls up to `--timeout-ms` and preserves `pending_preview`; continue with the same preview request ID and never query an apply receipt. |
| `NOT_FOUND`, `PANE_LOCKED` | Re-query live targets or resolve locks within task scope. |
| `TIMEOUT`, `RESULT_TOO_LARGE` | Check the phase first. For a read or preview, follow the supplied read, paging or preview step. For a possible submission, look up the original receipt. If the receipt itself is too large, inspect the affected resources and report anything still unverified. |
| `PERSISTENCE_ERROR` | Report failure and inspect current state before planning again. |
| `APP_NOT_RUNNING`, `TRANSPORT_ERROR`, `ACCESS_DENIED`, `DATA_DIR_MISMATCH`, `PROTOCOL_MISMATCH` | See [CLI launch and connection](cli-launch.md). |

Prefer `error.code` over parsing error messages. Stop polling once a result is terminal; queries and previews never persist changes.

## Recover a timed-out backup export

Keep the original request ID and destination. Use `data.recovery.query_args` or `request get --id APPLY_ID --json` in the same instance. While pending, poll within a deadline. Inspect `data.result.ok` and `data.result.data.operation_status`. On completion, confirm the reported path matches the requested export. If the receipt is unavailable or the app restarted, inspect the destination and report uncertainty. Never repeat the export blindly.
