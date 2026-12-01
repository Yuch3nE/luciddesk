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

Read `data.cli.phase`, `outcome`, and `issue` to classify results. `result_path` is a JSON Pointer to the original response (`""` for direct calls, `/data/result` for `request get`). `issue.path` points to the underlying error or status even when `ok:true`. When hints are absent (older CLIs), use the original response and retained arguments.

For `request get`, outer `ok:true` only confirms the lookup itself; check the original apply statuses inside `data.result.data` while following the outer `data.cli` and `data.next_step`:

```json
{
  "ok": true,
  "data": {
    "result": {
      "ok": true,
      "request_id": "APPLY_ID",
      "data": { "commit_status": "committed", "presentation_status": "failed", "presentation_error": "..." }
    },
    "cli": { "phase": "receipt", "outcome": "partial", "result_path": "/data/result", "issue": { "code": "EFFECT_FAILED", "path": "/data/result/data/presentation_error" } },
    "next_step": { "action": "inspect_state", "args": ["workspace", "get", "--json"], "automatic_retry": false }
  }
}
```

| Action | Decision |
| --- | --- |
| `wait_for_idle` | No operation was submitted. Wait at least `retry_after_ms`, run the read-only `args`, and check `until`. Stop at a deadline; once idle, fetch fresh context and preview again (never apply an old token). |
| `review_then_apply` | Review `data.diff`, then apply within existing task authorization. |
| `wait_and_preview` | Pure preview is pending metadata; send `stdin_json` to `args`, keeping the same preview request ID within a bounded deadline. No apply occurred. |
| `retry_preview` | Pure preview timed out, lost transport, or hit temporary `BUSY`; send `stdin_json` as UTF-8 JSON to `args` with the same preview request ID. |
| `query_receipt` | Query the original apply receipt; poll `pending` within a bounded deadline. |
| `retry_read` / `poll_resource` | Repeat the supplied read (`folder get`, `search get`, `startup get`, `font list`, etc.) with preserved filters after `retry_after_ms` within a deadline. For search, match the expected `generation`. |
| `verify_state` | Confirm final state using `args` when provided, or the target/path from the reviewed plan/receipt (for example `path`/`rollback_path` on backups). |
| `refresh_and_preview` | Read fresh state, then build a new plan preserving concurrent changes. |
| `inspect_state` | Inspect current state before acting again; also query folder/search/settings/startup/backups as relevant (workspace alone does not cover them). |
| `resolve_target` / `inspect_lock` / `inspect_capabilities` | Re-query live IDs, check pane/tab-group locks, or inspect app capabilities and backend availability. |
| `read_help` | Run the supplied targeted help `args` and fix input before retrying. |
| `start_matching_app` / `check_access_and_cli_setting` / `check_cli_and_app_versions` / `check_workspace` | Manual environment/version/access checks; follow [CLI launch and connection](cli-launch.md) without bypassing restrictions. |
| `inspect_error` | Handle the original `error.code`; no generic retry is implied. |

Some manual actions omit `args`. After verifying action and scope, pass `data.next_step.args` unchanged as the CLI argument array using [CLI launch and connection](cli-launch.md). When a step includes `stdin_json`, send UTF-8 JSON without BOM and close stdin.

## Recover without repeating effects

Direct `plan apply` and shortcut submissions return `data.recovery`: retain the whole object (`query_args` looks up the original receipt; `retry_args` replays the exact apply with the original token, request ID, `--data-dir`, protocol version, and timeout).

**Core safety rules:**
- **Never repeat an uncertain mutation with a new request ID:** On timeout or transport error after submission, query the receipt first. Rerunning a shortcut creates a new plan and can duplicate effects. A timeout does not cancel work already accepted by the app. Reusing a request ID with different content returns `REQUEST_ID_REUSED`.
- **Receipt status handling:**
  - `pending`: unresolved; poll `request get` (for example 250 ms backing off to 2 s) within a bounded deadline, then report the original request ID if still unresolved. Query the receipt, not the full workspace.
  - `presentation_status: failed` (`partial`): database commit succeeded and is not rolled back; inspect the error and target resource before another plan.
  - `superseded`: later changes replaced the requested desktop membership; preserve those changes.
  - App restart or `RESULT_UNKNOWN`: receipts and item IDs are instance-local; inspect current state before deciding whether further edits are needed.
- **Connection reuse:** The CLI may reuse a pipe across phases of one invocation, but never retries a failed mutation automatically.

| Error code | Recovery |
| --- | --- |
| `CONFLICT`, `PLAN_EXPIRED` | Refresh state and preview a new plan; use a new request ID only for the new plan. |
| `PLAN_ALREADY_APPLIED`, `REQUEST_ID_REUSED` | Inspect the original receipt and current postconditions. |
| `INVALID_REQUEST` | Fix input using `help RESOURCE COMMAND --json` or `schema --json`. |
| `CAPABILITY_UNAVAILABLE` | Check `capabilities --json` and backend/desktop connection; folders and search may work without desktop integration. |
| `BUSY` | If `data.busy.phase` is `preview` with `operation_submitted:false`, follow `wait_for_idle`; otherwise inspect the busy cause and retain mutation identity if apply may have been sent. |
| `SORT_METADATA_PENDING` | Pure preview is still reading file metadata; nothing was saved. CLI polls up to `--timeout-ms` and preserves `pending_preview`; continue with the same preview request ID and never query an apply receipt. |
| `NOT_FOUND`, `PANE_LOCKED` | Re-query live targets or resolve locks within task scope. |
| `PERSISTENCE_ERROR` | Report failure and inspect current state before planning again. |
| `APP_NOT_RUNNING`, `TRANSPORT_ERROR`, `ACCESS_DENIED`, `DATA_DIR_MISMATCH`, `PROTOCOL_MISMATCH` | See [CLI launch and connection](cli-launch.md). |

Prefer `error.code` over parsing error messages. Stop polling once a result is terminal; queries and previews never persist changes.
