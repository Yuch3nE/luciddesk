# Folder and search workflows

Use a mapped folder for browsing a known directory. Use Everything only for an explicit LucidDesk search. Desktop icon IDs and folder/search entries are distinct resources. For snapping or arrangement, also read [Desktop and layout](desktop-layout.md); ordinary queries do not need it.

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
- Use `help folder update --json` for saved mapping, view and sorting fields. Include `name` in `visible_columns`. Supply all four `column_widths` as positive fractions totaling 1 in `column_order`, including hidden columns.
- Pane options, geometry, and `pane.remove` apply to folder panes; removing a mapping never deletes files on disk.

## Page through a large directory

- When `capabilities.folder_pagination` is present, start with `folder get --id 1 --limit 100 --json`. Read the current page limit from `help folder get --json`. Long paths can yield shorter pages.
- Check `available`, `loading`, and `error` (or `data.cli.outcome`: `pending` -> `poll_resource`, `unavailable`/`failed` -> `inspect_state`) before reading `items`.
- Follow `data.next_step.args` (`continue_folder_listing`), or pass `data.page.next_cursor` unchanged to `folder get --id 1 --cursor CURSOR --json` until `next_cursor` is `null`.
- Paged responses return cached file types (`kind` may be empty) and `content_layout.required_height_dip: null`—query `pane get --id 1 --json` if layout measurement is needed.
- On `CONFLICT`, discard partial pages and restart via `restart_folder_listing` args or a fresh first-page query. If an unpaged `folder get` hits `RESULT_TOO_LARGE`, check `capabilities.folder_pagination` and follow `start_folder_listing`.

## Refresh or navigate

- **Refresh:** Preview/apply `folder refresh --id 1 --dry-run --json` once, then poll `folder get` within a deadline until ready and error-free at the intended path.
- **Navigate:** `folder navigate --id 1 --path "C:\Projects\Demo" --dry-run --json`; return via `folder back` or `folder home`.
- Submit each refresh/navigation action as its own plan (`commit_status:not_persisted`). Read `runtime_result` for path, loading state, and `content_revision`, then query `folder get` (paged for large directories) to read entries.
- `content_revision` identifies the loaded snapshot in-process; a rename or completed scan can invalidate a preview without changing item count. On `CONFLICT`, re-query and preview fresh context within a bounded deadline.

## Find PDFs across search pages

Use this workflow for an explicit LucidDesk search. Preserve the pane's existing query unless the user wants a new search.

1. Find a `kind:"search"` pane with `pane list --json`. If absent, inspect `data.values["search.enabled"]` and `data.runtime.search_visible` via `settings get --json`. Enable search only when authorized, using a separate [settings update](settings-startup.md#preview-a-settings-map). Verify activation and re-query the pane ID. If still absent, report the setting, visibility and any activation error. Do not create a desktop pane as a substitute. To disable search change `data.values["search.enabled"]` via a separate settings update, never `pane remove`.
   - Check `search get --id 1 --limit 0 --json` when `capabilities` reports `data.search_pagination`. Otherwise omit `--limit`. If Everything is unavailable, report the dependency and stop unless troubleshooting is in scope.
2. Preview/apply `search query --id 1 --query "*.pdf" --dry-run --json` and retain `runtime_result.generation`.
3. Poll `search get` with `--limit 0` when supported within a deadline (following `poll_resource` while `data.cli.outcome` is `pending`) until `generation` matches with `busy:false`, `replacing:false`, and `failed:false`. Discard stale entries during replacement. Stop on a superseding generation or failure and report the observed status.
4. With pagination, read loaded entries with `search get --id 1 --limit 100 --json`. Follow `continue_search_listing` or pass `data.page.next_cursor` unchanged via `--cursor` until null. Check generation on every page. For `RESULT_TOO_LARGE` on an unpaged read, follow `start_search_listing`. On `CONFLICT`, discard partial pages and follow `restart_search_listing` only if the expected generation is still current.
5. Only after reading the desired loaded entries, check `has_more` before previewing/applying `search more --id 1 --dry-run --json`. This fetches another batch from Everything. Recheck generation and replace the previous listing with a fresh snapshot to avoid duplicates. `search refresh` reruns the current query; an empty query clears results.

Each search action requires its own plan (`commit_status:not_persisted`). Never start a search backend beyond user authorization. Report loaded results/remaining pages, or the unresolved generation and error; never poll without a deadline.
