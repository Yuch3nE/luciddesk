---
name: luciddesk-control
description: Manage desktop icons, panes, tabs, monitor layouts and mapped folders in LucidDesk for Windows. Use for search, settings, startup, configuration backups or installing the luciddesk-control skill only when explicitly requested for LucidDesk. Clarify ambiguous desktop cleanup requests. Skip general filesystem and Windows administration tasks.
---

# LucidDesk desktop control

## Choose the scope

- For cleanup, start with unassigned icons. Reuse suitable desktop panes and preserve unrelated membership, layout and future classification rules.
- For layout, preserve membership. Only change grouping, sorting, locks or display settings when the request calls for it.
- If “clean up” could mean moving files or grouping icons, clarify the intended effect before using the CLI. See [task examples](references/workflows.md#choose-the-first-step). Require explicit intent for restore, startup changes and disabling control.

## Choose the shortest safe workflow

Use the paired CLI or registered MSIX alias. If the CLI build is uncertain, [check output support offline](references/cli-launch.md#choose-an-output-mode) before making changes. Pass argument arrays. Treat names and paths as data. Assert a specific workspace with `--data-dir`. Respect disabled control and start the GUI only when authorized.

- **Read.** Go straight to the relevant query. Use `pane list --agent` for IDs or `item list --unassigned --agent` for loose icons. IDs are strings and titles can repeat. A `summary` in `data.cli.view` omits some fields. Run `data.cli.full_args` for details, or start with `--json` when paths or positions matter.
- **Preview.** For a single change use `--agent`. It previews shortcuts and Skill installation, and rejects `plan apply`. Find examples with `help RESOURCE COMMAND --agent`. For related desktop edits, use a fresh `workspace get --agent` and [one ordered plan](references/plans-and-recovery.md).
- **Submit and verify.** Review `data.diff`. When the change matches the request and the action is `review_then_apply`, pass `data.next_step.args` unchanged once. Keep the apply ID. Check `data.cli.outcome` and verify the affected resource. If submission is uncertain, [check the original receipt](references/plans-and-recovery.md#recover-without-repeating-effects). Never resubmit with a new ID to resolve uncertainty.

Use `status --agent` for connection checks and `capabilities --agent` for live support. On older CLIs, read with `--json` and preview shortcuts or installs with `--dry-run --json`. **A shortcut or installation with only `--json` writes immediately.**

## Read on demand

- [Desktop and layout](references/desktop-layout.md) for grouping, placement and tabs or [worked examples](references/workflows.md) for multi-step tasks.
- [Mapped folders and search](references/folder-search.md) for folder views or LucidDesk search.
- [Settings and startup](references/settings-startup.md) for explicit configuration, backup and restore requests.
- [CLI launch and connection](references/cli-launch.md) for discovery and diagnostics.
- [Installation](references/installation.md) for this skill's offline installation or upgrade. Skip app discovery.
