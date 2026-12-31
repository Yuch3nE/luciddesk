function Get-CargoTestExecutable([string]$TargetName, [string[]]$Selection, [string[]]$CargoOptions) {
    $artifacts = & cargo test @Selection @CargoOptions --no-run --message-format=json-render-diagnostics
    if ($LASTEXITCODE -ne 0) { throw "Could not build the $TargetName test executable." }
    $executables = @($artifacts | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object {
        $_.reason -eq 'compiler-artifact' -and $_.profile.test -and $_.target.name -eq $TargetName -and $_.executable
    } | ForEach-Object executable)
    if ($executables.Count -ne 1) { throw "Expected one $TargetName test executable." }
    $executables[0]
}

function Test-SingleCargoResult([string]$Log, [int]$ExitCode) {
    if ($ExitCode -ne 0) { return $false }
    $summaries = @(Select-String -LiteralPath $Log -Pattern '^test result:')
    return $summaries.Count -eq 1 -and $summaries[0].Line -match '^test result: ok\. 1 passed; 0 failed; 0 ignored;'
}
