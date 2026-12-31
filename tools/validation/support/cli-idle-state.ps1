function Get-SharedHash([string]$Path) {
    $stream = [IO.FileStream]::new($Path,[IO.FileMode]::Open,[IO.FileAccess]::Read,([IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete))
    try { return [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream)) } finally { $stream.Dispose() }
}

function Get-CliDiskSnapshot {
    param([Parameter(Mandatory)][string]$Directory)
    $snapshot = [ordered]@{}
    foreach ($file in (Get-ChildItem -LiteralPath $Directory -Recurse -File | Sort-Object FullName)) {
        $snapshot[[IO.Path]::GetRelativePath($Directory,$file.FullName)] = @($file.Length,$file.LastWriteTimeUtc.Ticks,(Get-SharedHash $file.FullName))
    }
    return ($snapshot | ConvertTo-Json -Depth 5 -Compress)
}

# Wait for prior saves and automatic backup work before measuring read-only calls.
# ReadState returns { snapshot: serialized disk state; busy: boolean }.
function Wait-CliIdleSnapshot {
    param(
        [Parameter(Mandatory)][scriptblock]$ReadState,
        [Parameter(Mandatory)][scriptblock]$RecordState,
        [double]$QuietSeconds = 12,
        [double]$TimeoutSeconds = 60,
        [scriptblock]$Clock,
        [scriptblock]$Pause = { Start-Sleep -Milliseconds 250 }
    )
    $timer = [Diagnostics.Stopwatch]::StartNew()
    if (-not $Clock) { $Clock = { $timer.Elapsed.TotalSeconds }.GetNewClosure() }
    $started = & $Clock
    $stableSince = $null
    $previous = $null
    do {
        if ((& $Clock) - $started -ge $TimeoutSeconds) { throw 'Data directory did not become idle before the deadline' }
        $state = & $ReadState
        $now = & $Clock
        if ($state.busy -isnot [bool] -or $state.snapshot -isnot [string]) { throw 'Invalid idle observation' }
        if ($state.busy -or $null -eq $previous -or $state.snapshot -cne $previous) {
            $stableSince = if ($state.busy) { $null } else { $now }
            & $RecordState $state ($now - $started)
        } elseif ($null -eq $stableSince) {
            $stableSince = $now
        }
        $previous = $state.snapshot
        if ($now - $started -ge $TimeoutSeconds) { throw 'Data directory did not become idle before the deadline' }
        if ($null -ne $stableSince -and $now - $stableSince -ge $QuietSeconds) { return $state.snapshot }
        & $Pause
    } while ($true)
}
