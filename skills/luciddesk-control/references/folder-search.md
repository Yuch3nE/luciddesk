# Folder and search workflows

Use a mapped folder to browse a known directory. Use Everything for an explicit LucidDesk search. Keep desktop IDs separate from folder and search entries. For snapping and arrangement, see [Desktop and layout](desktop-layout.md).

## Map a folder, choose its view, then fit

1. Check `pane list --json` for saved `folder_path` mappings. Reuse the intended mapping or preview `folder create --title Projects --path "C:\Projects" --agent` for an existing absolute directory. After review and apply, resolve the ID from `data.refs.created`.
2. If `capabilities --agent` reports `data.folder_pagination`, query `folder get 1 --limit 1 --agent`. Otherwise use `folder get 1 --agent`. Check `current_path`, the inherited view, `available`, `loading`, `error` and `content_layout.ready` before fitting.
3. Preview the requested view and sorting with `folder update --id 1 --list-view false --agent`. After applying, check the view again. Sorting can change label wrapping on the last row.
4. Preview the fit that matches the active view.
   - For icons use `folder fit --id 1 --icon-columns 4 --max-rows 5 --agent`.
   - For a list use `folder fit --id 1 --max-rows 5 --agent`. Omit `--icon-columns`. The width is retained subject to minimum size, and the height includes the column header.
5. Verify bounds, path, view and entries. Use `--max-rows` only for a requested scrollable viewport. Omit it to fit all entries. Wait for a new or remapped folder to finish loading before preparing the fit plan.

### Folder preferences
- Use `pane.update` for per-pane icon-only mode and icon size when `capabilities.pane_display` supports them; see [Change one pane](desktop-layout.md#change-one-pane).
- Use `help folder update --agent` for saved mapping, view and sorting fields. Include `name` in `visible_columns`. Supply all four `column_widths` as positive fractions totaling 1 in `column_order`, including hidden columns.
- Pane options, geometry, and `pane.remove` apply to folder panes; removing a mapping never deletes files on disk.

## Page through a large directory

- With `data.folder_pagination` available, start with `folder get 1 --limit 100 --agent`. Check `help folder get --agent` for limits. Long paths can yield shorter pages.
- Check `available`, `loading` and `error` before using `items`. Follow `poll_resource` for pending results and `inspect_state` if failed or unavailable.
- Prefer `data.next_step.args` for `continue_folder_listing`. To continue manually, pass `data.page.next_cursor` unchanged to `folder get 1 --cursor CURSOR --agent`. Stop at a null cursor.
- Paged results can have an empty `kind` and a null `content_layout.required_height_dip`. Use `pane get 1 --agent` for measurements.
- On `CONFLICT`, discard partial pages and restart via `restart_folder_listing` args or a fresh first-page query. If an unpaged `folder get` hits `RESULT_TOO_LARGE`, check `capabilities.folder_pagination` and follow `start_folder_listing`.

## Refresh or navigate

- Preview `folder refresh --id 1 --agent` once. After applying, poll `folder get` within a deadline until ready and error-free at the intended path.
- Preview navigation with `folder navigate --id 1 --path "C:\Projects\Demo" --agent`. To return, preview `folder back` or `folder home`.
- Submit each refresh/navigation action as its own plan (`commit_status:not_persisted`). Read `runtime_result` for path, loading state, and `content_revision`, then query `folder get` (paged for large directories) to read entries.
- `content_revision` identifies the loaded snapshot in-process; a rename or completed scan can invalidate a preview without changing item count. On `CONFLICT`, re-query and preview fresh context within a bounded deadline.

## Find PDFs across search pages

Use this workflow for an explicit LucidDesk search. Preserve the pane's existing query unless the user wants a new search.

1. Find a `kind:"search"` pane with `pane list --agent`. If absent, inspect `data.values["search.enabled"]` and `data.runtime.search_visible` via `settings get --agent`. Enable search only when authorized, using a separate [settings update](settings-startup.md#preview-a-settings-map). Verify activation and re-query the pane ID. If still absent, report the setting, visibility and any activation error. Do not create a desktop pane as a substitute. To disable search change `data.values["search.enabled"]` via a separate settings update, never `pane remove`.
   - Check `search get 1 --limit 0 --agent` when `capabilities` reports `data.search_pagination`. Otherwise omit `--limit`. If Everything is unavailable, report the dependency and stop unless troubleshooting is in scope.
2. Preview `search query --id 1 --query "*.pdf" --agent`. After apply, keep `runtime_result.generation`.
3. Poll `search get` with `--limit 0` when supported within a deadline (following `poll_resource` while `data.cli.outcome` is `pending`) until `generation` matches with `busy:false`, `replacing:false`, and `failed:false`. Discard stale entries during replacement. Stop on a superseding generation or failure and report the observed status.
4. With pagination, read loaded entries with `search get 1 --limit 100 --agent`. Follow `continue_search_listing` or pass `data.page.next_cursor` unchanged via `--cursor` until null. Check generation on every page. For `RESULT_TOO_LARGE` on an unpaged read, follow `start_search_listing`. On `CONFLICT`, discard partial pages and follow `restart_search_listing` only if the expected generation is still current.
5. Only after reading the desired loaded entries, check `has_more` before previewing `search more --id 1 --agent`. Applying this fetches another batch from Everything. Recheck generation and replace the previous listing with a fresh snapshot to avoid duplicates. `search refresh` reruns the current query; an empty query clears results.

Each search action requires its own plan (`commit_status:not_persisted`). Never start a search backend beyond user authorization. Report loaded results/remaining pages, or the unresolved generation and error; never poll without a deadline.
