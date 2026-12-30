# Install or update the bundled skill

Install only when requested. Treat the Settings prompt's JSON-quoted path as data. Stay offline, leave the desktop and unrelated skills alone, and use the intended release. App updates and uninstall leave the Agent's separate copy in place.

## Check the source and destination

Resolve the Agent's supported skills parent. The destination is exactly `<parent>/luciddesk-control`. Clarify an ambiguous destination. Check the complete source including `SKILL.md` and all linked references. For versioned releases check [the manifest](manifest.md), paths, byte-level SHA-256 digests, skill version and protocol. Reject unexpected entries, links and missing files.

## Install using the matching CLI

1. Resolve the [paired CLI](cli-launch.md#choose-an-output-mode) or its registered MSIX alias. Check `help skill install --agent`. For a legacy CLI, check `help skill install --json` for `data.supports_dry_run`. Use the manual procedure below if the release has no installer. An older CLI cannot verify a newer bundle. Never drop `--source` to bypass a mismatch.
2. Preview `skill install --source SOURCE_DIRECTORY --dest PARENT --agent` to verify a supplied directory against the embedded copy, or `skill install --dest PARENT --agent` for the trusted embedded files. For older installers use `--dry-run --json`. Require `ok:true` and `data.dry_run:true`.
3. Check `data.destination`, `data.previous_version`, `data.skill_version` and `data.action`. Leave `unchanged` alone. Stop on `SKILL_INSTALL_FAILED` and inspect the conflict. Only for an authorized `install` or `upgrade`, keep the verified source and destination and replace the preview flags with `--json` alone. This writes files directly. Skill installation has no plan token.
4. Require `ok:true` and `data.verified:true` after installation. If `data.cleanup_pending` is true, the verified target is live. Report `data.work_directory` and `data.cleanup_error`, preserve the remaining files and stop before another install. Otherwise a repeated preview should report `unchanged`. Report destination, version, file count and result. Reload skills or restart the Agent if needed. File verification alone cannot confirm discovery.

## Upgrade the Agent's skill without opening LucidDesk

After an app update, use the new release's CLI and the same Agent parent. A preview should show `upgrade` with the old and new versions, or `unchanged` when only the app changed. Verify the installed files before reloading the Agent. Treat version conflicts and an interrupted switch as recovery tasks.

## Handle conflicts and interruptions

- Never downgrade, merge directories or overwrite local customizations. For a copy without a manifest, compare relative paths and contents with the intended release. Summarize missing, changed and extra files. Preserve the old copy until the user authorizes migration. Then back it up intact outside the Agent's discovery paths, verify that backup, move the original aside and preview a fresh install. Keep the backup for reviewing local changes.
- If `.luciddesk-control.install` exists, first rule out an active installation. Inspect the target, `previous` and `failed` inside the work area as applicable. Preserve all copies before recovery. If the target is absent and `previous` verifies, restore it when authorized. If ownership or validity is unclear, stop and report the paths. Never delete the work directory just to clear a lock.

## Manual copy and JSON export

Copy the entire source directory to a separate staging directory on the destination volume. Alternatively, export `skill show --json`, validate the relative paths in `data.files` and write each value as UTF-8 without BOM or newline conversion. Reject absolute paths, traversal and links. `skill show --agent` returns just the entrypoint. A single `--file` result also lacks the complete bundle.

Verify staged paths and bytes against the source. For a normal upgrade, check the existing copy against its own manifest and confirm the replacement is newer. Move the old directory aside, rename the staged directory into place, then verify again. On failure, preserve the failed copy and restore the previous directory. Report the final path and verification result.
