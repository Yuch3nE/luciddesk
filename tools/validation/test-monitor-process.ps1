param(
    [string]$TargetDirectory = 'target/review-validation',
    [ValidateRange(1, 2147483647)][int]$Cycles = 10,
    [ValidateRange(0, 2147483647)][int]$FirstSampleMilliseconds = 63000,
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'support/cargo-tests.ps1')
$destinations = @()
Push-Location -LiteralPath (Join-Path $PSScriptRoot '../..')
$oldCycles = $env:LUCIDDESK_MEMORY_CYCLES
$oldFirst = $env:LUCIDDESK_MEMORY_FIRST_MS
try {
    $common = @('--locked', '--target-dir', $TargetDirectory)
    if ($Offline) { $common += '--offline' }
    & cargo build -p luciddesk -p luciddesk-monitor --features luciddesk-monitor/test-diagnostics @common
    if ($LASTEXITCODE -ne 0) { throw 'Monitor process build failed.' }
    $executable = Get-CargoTestExecutable 'luciddesk' @('-p', 'luciddesk', '--bin', 'luciddesk') $common
    $debug = Join-Path $TargetDirectory 'debug'
    $destinations = @((Join-Path $debug 'plugins'), (Join-Path (Split-Path -Parent $executable) 'plugins'))
    foreach ($destination in $destinations) {
        New-Item -ItemType Directory -Force $destination | Out-Null
        Copy-Item (Join-Path $debug 'luciddesk_monitor.dll') (Join-Path $destination 'luciddesk_monitor.dll') -Force
    }
    $env:LUCIDDESK_MEMORY_CYCLES = "$Cycles"
    $env:LUCIDDESK_MEMORY_FIRST_MS = "$FirstSampleMilliseconds"
    $cases = [ordered]@{
        'monitor-and-host-snap.log' = 'monitor_and_host_snap_to_each_others_live_windows'
        'monitor-process-memory.log' = 'isolated_monitor_closes_process_and_keeps_host_sampling_empty'
    }
    foreach ($case in $cases.GetEnumerator()) {
        $log = Join-Path $TargetDirectory $case.Key
        $name = "pane::monitor::process::tests::$($case.Value)"
        & $executable $name --ignored --exact --nocapture --test-threads=1 2>&1 | Tee-Object -FilePath $log
        if (-not (Test-SingleCargoResult -Log $log -ExitCode $LASTEXITCODE)) {
            throw "Expected one passing monitor test: $name. Log: $log"
        }
    }
} finally {
    $env:LUCIDDESK_MEMORY_CYCLES = $oldCycles
    $env:LUCIDDESK_MEMORY_FIRST_MS = $oldFirst
    try {
        # Always put the ordinary plugin back, even if a live test failed.
        if ($destinations) {
            & cargo build -p luciddesk-monitor @common
            if ($LASTEXITCODE -ne 0) { throw 'Could not restore the regular monitor build.' }
            foreach ($destination in $destinations) {
                Copy-Item -LiteralPath (Join-Path $debug 'luciddesk_monitor.dll') -Destination $destination -Force
            }
        }
    } finally {
        Pop-Location
    }
}
