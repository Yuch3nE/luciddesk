# CLI launch and connection

- **MSIX:** Use the Windows execution alias registered by the intended package. The standard name is `luciddesk-cli.exe`. Test or parallel installations can choose a different alias. If the name is missing from PATH, check the user's `%LOCALAPPDATA%\Microsoft\WindowsApps` alias directory or read the intended package's registered manifest to confirm the exact alias. Versioned paths under `Program Files\WindowsApps` can be readable but deny direct process creation.
- **Regular or portable installation:** Run the `luciddesk-cli.exe` beside the intended GUI executable. Prefer its absolute path when several versions are installed.
- **After resolving the CLI:** Use `--version`, `help --json`, `schema --json`, or `skill show --json` offline (these work even when CLI control is disabled or the app is closed). For an [offline install or upgrade](installation.md), use `help skill install --json` to check support first. The CLI never starts LucidDesk automatically; online commands require the matching GUI running in the intended Windows session. If the task authorizes starting an installed MSIX app, launch it via its Start menu entry or registered application ID, then verify `status --json`.

For a missing reference, list available paths via `help skill show --json`. Read the matching release's `data.content` with `skill show --file references/workflows.md --json`, substituting the required path.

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
| `APP_NOT_RUNNING` | Check that the matching LucidDesk GUI is running in the intended Windows session. Once connected, verify `status --json` before previewing edits. |
| `TRANSPORT_ERROR` | Follow `data.next_step` for the phase that failed. If the error occurred during apply, query the original request receipt. |
| `ACCESS_DENIED` | Check the intended Windows session and **Allow CLI and Agent control** in Settings > General > Automation. Respect the current setting. |
| `DATA_DIR_MISMATCH` | Confirm the intended instance and use `--data-dir` to assert the workspace. |
| `PROTOCOL_MISMATCH` | Check the CLI and GUI versions against the intended installation. |

For IPC timing or transport troubleshooting, set `LUCIDDESK_CLI_TRACE=1` to emit payload-free JSONL diagnostics to stderr while keeping `--json` on stdout.
