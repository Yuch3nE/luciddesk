# Folder and search workflows

Preview mutations with `--dry-run --json`, apply the reviewed token, then verify the resource. Desktop icon IDs and folder/search entries are distinct resources. For snapping or arrangement, also read [Desktop and layout](desktop-layout.md); ordinary queries do not need it.

## Map a folder, choose its view, then fit

1. Reuse a suitable mapping or preview `folder create --title Projects --path "C:\Projects" --dry-run --json` for an existing absolute directory. Apply and resolve the new pane ID from `data.refs`.
2. Check state with `folder get --id 1 --limit 1 --json` (when `capabilities.folder_pagination` is present, to avoid large payloads) or `folder get --id 1 --json`. Verify `current_path`, view, `available`, `loading`, `error`, and `content_layout.ready`. New mappings inherit `folder_defaults.list_view` and default visible columns—query rather than assuming. Wait for a ready snapshot before fitting.
3. Set the requested view/sort first: preview/apply `folder update --id 1 --list-view false --dry-run --json`, then re-query. Apply sorting before fitting because label wrapping affects the last row.
4. Preview/apply the matching fit:
   - Icons: `folder fit --id 1 --icon-columns 4 --max-rows 5 --dry-run --json`.
   - List: `folder fit --id 1 --max-rows 5 --dry-run --json` (omit `--icon-columns`; width is retained subject to minimum and height includes the column header).
5. Verify actual bounds, path/view, and entries. Use `--max-rows` only for a requested bounded viewport (adds scrolling, not truncation); omit it to fit all entries. Newly created or remapped folders must finish loading before a separate fit plan.

**Folder preferences & options:**
- Use `pane.update` for per-pane icon-only mode and icon size when `capabilities.pane_display` supports them; see [Change one pane](desktop-layout.md#change-one-pane).
- `folder.update` changes saved mapping/view/sort preferences. Note the column index orders: `column_widths` is `[name, modified, type, size]` (4 finite positive ratios summing to `1`), whereas `runtime.sort_column_index` uses `name=0, type=1, modified=2, size=3`. `name` stays visible.
- Pane options, geometry, and `pane.remove` apply to folder panes; removing a mapping never deletes files on disk.

## Page through a large directory

- When `capabilities.folder_pagination` is present, start with `folder get --id 1 --limit 100 --json` (`--limit` is `1..500`, an upper bound; long paths can yield shorter pages).
- Check `available`, `loading`, and `error` (or `data.cli.outcome`: `pending` -> `poll_resource`, `unavailable`/`failed` -> `inspect_state`) before reading `items`.
- Follow `data.next_step.args` (`continue_folder_listing`), or pass `data.page.next_cursor` unchanged to `folder get --id 1 --cursor CURSOR --json` until `next_cursor` is `null`.
- Paged responses return cached file types (`kind` may be empty) and `content_layout.required_height_dip: null`—query `pane get --id 1 --json` if layout measurement is needed.
- On `CONFLICT`, discard partial pages and restart via `restart_folder_listing` args or a fresh first-page query. If an unpaged `folder get` hits `RESULT_TOO_LARGE`, check `capabilities.folder_pagination` and follow `start_folder_listing`.

## Refresh or navigate

- **Refresh:** Preview/apply `folder refresh --id 1 --dry-run --json` once, then poll `folder get` within a deadline until ready and error-free at the intended path.
- **Navigate:** `folder navigate --id 1 --path "C:\Projects\Demo" --dry-run --json`; return via `folder back` or `folder home`.
- Submit each refresh/navigation action as its own plan (`commit_status:not_persisted`). Read `runtime_result` for path, loading state, and `content_revision`, then query `folder get` (paged for large directories) to read entries.
- `content_revision` identifies the loaded snapshot in-process; a rename or completed scan can invalidate a preview without changing item count. On `CONFLICT`, re-query and preview fresh context within a bounded deadline.

## Search, wait for its generation, then page

1. Query `pane list --json` for an existing `kind:"search"` pane and `search get --id 1 --json` for its state (desktop/folder panes are not substitutes). Enable search settings only if authorized.
2. Preview/apply `search query --id 1 --query "*.pdf" --dry-run --json` and retain `runtime_result.generation`.
3. Poll `search get` within a deadline (following `poll_resource` while `data.cli.outcome` is `pending`) until `generation` matches with `busy:false`, `replacing:false`, and `failed:false`. Old entries can stay visible while a replacement loads—never report them as the new result.
4. Check `has_more` before previewing/applying `search more --id 1 --dry-run --json`; verify before requesting another page. `search refresh` reruns the current query; an empty query clears results.

Each search action requires its own plan (`commit_status:not_persisted`). Never start a search backend beyond user authorization. Report loaded results/remaining pages, or the unresolved generation and error; never poll without a deadline.
