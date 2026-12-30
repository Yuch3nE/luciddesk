# CLI launch and connection

- **MSIX:** Use the Windows execution alias registered by the intended package. The standard name is `luciddesk-cli.exe`. Test or parallel installations can choose a different alias. If the name is missing from PATH, check the user's `%LOCALAPPDATA%\Microsoft\WindowsApps` alias directory or read the intended package's registered manifest to confirm the exact alias. Versioned paths under `Program Files\WindowsApps` can be readable but deny direct process creation.
- **Regular or portable installation:** Run the `luciddesk-cli.exe` beside the intended GUI executable. Prefer its absolute path when several versions are installed.
- **Connection.** Online commands need the intended GUI running in this Windows session. The CLI never starts it. If authorized to start an MSIX installation, use its Start menu entry or registered application ID and check `status --agent`.

## Choose an output mode

Use one output option per call. The paired CLI accepts `--agent`. When uncertain, check `--version --json` offline once per CLI build. If the CLI rejects this flag combination or `data.output_options` lacks `--agent`, use the legacy flags below. Two builds with the same app version can support different options.

| Task | Use |
| --- | --- |
| Discover commands offline | `help --agent` or `help RESOURCE COMMAND --agent`. Substitute live values in `data.example_details[].args`. Use `help --json` for the complete output contract. |
| Find IDs or supported commands | `--agent` shortens `pane list`, `item list`, `workspace get` and `capabilities`. For `data.cli.view` equal to `summary`, `data.cli.full_args` repeats the read with full fields. Recheck context if it changed. |
| Inspect geometry, paths or full capability metadata | Request `--json` on the read. For a single pane, `pane get 1 --agent` already returns details. |
| Preview a change | Use `--agent` on shortcuts, `plan preview` and [Skill checks](installation.md). Review the full diff before any plan submission. |
| Submit, verify or recover | Pass the returned argument array unchanged, including its output option. Retain the original apply ID. |
| Inspect offline files | `skill show --agent` returns the entrypoint. `skill show --json` exports all files. `schema --json` emits the raw schema. |

For legacy CLIs, use `--json` for reads, help and `plan preview`. Spell positional IDs as `--id ID`. Before previewing a shortcut or Skill installation, check `help RESOURCE COMMAND --json` for `data.supports_dry_run`, then use `--dry-run --json`. Stop if preview support is unclear. A transport failure or unknown outcome requires [receipt recovery](plans-and-recovery.md#recover-without-repeating-effects).

For a missing reference, use `help skill show --agent` to list available paths, then read `data.content` from `skill show --file references/workflows.md --agent` with the required path.

## Run without opening a console window

Invoke the resolved alias or executable directly from the Agent process using a Windows no-console launch option. Use an argument array, capture stdout and stderr separately, and retain the exit code. For `--input -`, send UTF-8 JSON without a BOM and close stdin. This applies to the process the Agent starts. A new terminal or PowerShell wrapper can open its own window.

Use the following example in an already-running PowerShell 7 (`pwsh`) host. Windows PowerShell 5.1 (`powershell.exe`) lacks `ArgumentList` and `StandardInputEncoding`. In that environment, launch the CLI directly from the Agent host with equivalent process options. Set `$cliPath` to the resolved alias or the paired executable and `$cliArgs` to the command argument array. Set `$stdinJson` to the serialized JSON for commands using `--input -`, or to `$null` for other commands.

```powershell
$encoding = [Text.UTF8Encoding]::new($false)
$start = [Diagnostics.ProcessStartInfo]::new($cliPath)
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$start.RedirectStandardInput = $true
$start.RedirectStandardOutput = $true
$start.RedirectStandardError = $true
$start.StandardInputEncoding = $encoding
$start.StandardOutputEncoding = $encoding
$start.StandardErrorEncoding = $encoding
foreach ($arg in $cliArgs) { $start.ArgumentList.Add($arg) }

$process = [Diagnostics.Process]::Start($start)
try {
    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
    try {
        if ($null -ne $stdinJson) { $process.StandardInput.Write($stdinJson) }
    } finally {
        $process.StandardInput.Close()
    }
    $process.WaitForExit()
    $exitCode = $process.ExitCode
    $responseText = $stdout.GetAwaiter().GetResult()
    $diagnostics = $stderr.GetAwaiter().GetResult()
} finally {
    $process.Dispose()
}
```

## Diagnose failures

| Observation | Check |
| --- | --- |
| Windows cannot find or start the executable, or denies process creation | Resolve the correct alias or paired executable. If an older MSIX has no alias, use a same-version standalone CLI supplied with that release or ask for an updated package. |
| `APP_NOT_RUNNING` | Check that the matching LucidDesk GUI is running in the intended Windows session. Once connected, verify `status --agent` before previewing edits. |
| `TRANSPORT_ERROR` | Follow `data.next_step` for the phase that failed. If the error occurred during apply, query the original request receipt. |
| `ACCESS_DENIED` | Check the intended Windows session and **Allow CLI and Agent control** in Settings > General > Automation. Respect the current setting. |
| `DATA_DIR_MISMATCH` | Confirm the intended instance and use `--data-dir` to assert the workspace. |
| `PROTOCOL_MISMATCH` | Check the CLI and GUI versions against the intended installation. |

For transport troubleshooting, set `LUCIDDESK_CLI_TRACE=1`. It emits payload-free JSONL diagnostics to stderr and leaves the JSON response on stdout.
