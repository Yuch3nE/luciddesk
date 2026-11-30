# Plans and recovery

## Batch plans

For related desktop changes, use a single plan so validation and durable workspace changes form one transaction. Backup operations, settings, startup, folder navigation/refresh and search actions require separate single-operation plans.

1. Query `workspace get --json` for fresh `context`, exact IDs, pane kinds and lock state. Use already-discovered capabilities unless the instance changed.
2. Build JSON with `protocol_version:1`, `base` equal to the complete returned context, and ordered `operations`. Use dotted operation names (`pane.update`) in JSON and words (`pane update`) at the CLI. `help plan preview --json` includes a complete `stdin_json` example. Use UTF-8 without BOM for stdin or files.
3. Run `plan preview --input FILE_OR_DASH --json`. Inspect `ok`, `data.diff`, and `data.provisional_refs` against the requested scope. New CLIs add `data.diff_summary`: changed leaf paths and before/after values, limited to 50 entries. Paths are JSON Pointers relative to `diff.before` / `diff.after`; array indices are positions, not IDs. Check `truncated` and every `additional_sections` entry (such as geometry or runtime actions) in the full diff. A zero `change_count` does not mean no runtime/layout effect. Older CLIs may omit the summary; the full diff remains authoritative.
4. Apply via `data.next_step.args` for `review_then_apply`, or `plan apply --token TOKEN --request-id UNIQUE_ID --json`. Retain the exact token/ID/options. Check original result fields and query postconditions by returned `refs`; use fresh context for subsequent plans.

To create then assign, put `pane.create` with `ref`/`title` before `item.assign` with `pane_ref`/`item_ids`. Other operations require actual pane IDs as defined by the schema. Tokens expire after five minutes and may be evicted earlier.

Shortcut input differs from a plan: operation fields omit `op`; `settings update` accepts a plain settings map, and `item reorder` also accepts a complete ID array. Flags and input cannot duplicate fields. Use JSON for structured fields or literal values beginning with `--` or equal to `-h`; query command help for types, required fields and aliases.

## Next-step decisions

Read `data.cli.phase`, `outcome` and `issue` to identify what happened. `result_path` points to the original response using JSON Pointer. For `request get`, the hint is on the outer `data` and the original result is normally at `/data/result`. `issue.path` points to the underlying problem, including cases where the envelope has `ok:true`. When hints are absent, use the original response and retained arguments.

| Action | Decision |
| --- | --- |
| `wait_for_idle` | No operation was submitted. Wait at least `retry_after_ms`, execute the read-only `args`, and test `until` against that response. Stop at a task deadline; once idle, query fresh context and preview again. Never apply an old token. |
| `review_then_apply` | Review diff, then apply within existing authorization. |
| `wait_and_preview` | Pure preview is pending; pass `stdin_json` to the returned `args`, keeping the preview request ID and a bounded deadline. No apply occurred. |
| `retry_preview` | The preview timed out, lost its connection or hit a temporary busy state. Send `stdin_json` as UTF-8 JSON to the supplied args and keep the preview request ID. |
| `query_receipt` | Query original receipt; poll pending status within a deadline. |
| `retry_read` / `poll_resource` | Repeat the supplied read with the same filters. Use the delay and stop at the task deadline. Search results must match the intended generation. |
| `verify_state` | Check the affected resource against the reviewed change. When args are absent, take the resource from the plan. |
| `refresh_and_preview` | Read fresh state, then build a new plan preserving concurrent changes. |
| `inspect_state` | Inspect current state; also query folder/search/settings/startup as relevant. Workspace alone may not establish their state. |
| `resolve_target` / `inspect_lock` / `inspect_capabilities` | Confirm live IDs, the target's lock state, or the app feature and dependencies. |
| `read_help` | Execute the supplied help args; newer CLIs target the specific command or nearest known group. Fix input before retrying. |
| `start_matching_app` | Resolve intended GUI/session within authorization. |
| `check_access_and_cli_setting` | Resolve access without bypassing restrictions. |
| `check_cli_and_app_versions` / `check_workspace` | Check the intended GUI installation or workspace instance. |
| `inspect_error` | Handle the original error code; no generic retry is implied. |

Some manual actions omit `args`. In PowerShell, invoke a supplied array with `$nextArgs = [string[]]$result.data.next_step.args; & $cli @nextArgs`, after interpreting its action and scope.

## Recover without repeating effects

Direct and shortcut submissions provide `data.recovery`. Retain the entire object: `query_args` finds the original receipt; `retry_args` replays the exact apply. Both preserve token, request ID, directory assertion, protocol and timeout. If absent, use retained original arguments.

On timeout or transport failure after submission, query first. Exact replay is only for recovery after inspecting the result; rerunning a shortcut creates a new plan and can repeat effects. Same ID with a different request produces `REQUEST_ID_REUSED`. A timeout does not cancel submitted work. The CLI may reuse a negotiated pipe within one invocation; this never retries a failed mutation automatically and does not change receipt recovery.

- `pending`: completion unresolved. Stop polling at the deadline and report the original ID; do not resubmit with a new ID.
- Presentation `failed`: a committed save is not rolled back. Inspect error and current resource state before another plan.
- `superseded`: later changes replaced the desired desktop membership; preserve those changes.
- Restart or `RESULT_UNKNOWN`: receipts/item IDs are instance-local; inspect current state before deciding whether further action is needed.

| Error code | Recovery |
| --- | --- |
| `CONFLICT`, `PLAN_EXPIRED` | Refresh state and preview a new plan. Use a new ID only for the new request. |
| `PLAN_ALREADY_APPLIED`, `REQUEST_ID_REUSED` | Inspect original receipt and postconditions. |
| `PROTOCOL_MISMATCH`, `DATA_DIR_MISMATCH` | Select matching CLI/GUI or intended workspace; do not silently switch instances. |
| `INVALID_REQUEST` | Fix input using command help/schema. |
| `CAPABILITY_UNAVAILABLE` | Inspect relevant loading/backend state; folders/search may work without desktop integration. |
| `BUSY` | For `busy.phase:preview` with `operation_submitted:false`, follow `wait_for_idle` using `busy.reason`; otherwise inspect the actual busy condition. Retain mutation identity if a submission may have occurred. |
| `SORT_METADATA_PENDING` | Pure preview is still reading file properties; nothing was saved. The CLI polls within its timeout and preserves the last pending response when the budget is exhausted. If still pending, use the returned `pending_preview` with the same preview request ID; do not query an apply receipt or claim a commit. |
| `NOT_FOUND`, `PANE_LOCKED` | Re-query targets or resolve lock within task scope. |
| `PERSISTENCE_ERROR` | Report failure and inspect state before another plan. |

For receipt polling, start with a short delay (for example 250 ms), increase up to 2 seconds while unchanged, and stop at a bounded task deadline. Query the receipt, not the full workspace. Terminal success needs one targeted postcondition check, not more polling.

Prefer `error.code` over parsing messages. Stop polling terminal results; queries and previews do not save.
