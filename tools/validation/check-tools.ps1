# Local checks only. Do not run installers, release uploads or desktop scenarios.
#Requires -Version 7.0
[CmdletBinding()]
param([switch]$Schema)

$ErrorActionPreference = 'Stop'
$tools = Split-Path -Parent $PSScriptRoot
$scripts = @(Get-ChildItem -LiteralPath $tools -Recurse -File -Filter '*.ps1')
foreach ($script in $scripts) {
    $parseErrors = $null
    $null = [Management.Automation.Language.Parser]::ParseFile($script.FullName, [ref]$null, [ref]$parseErrors)
    if ($parseErrors) { throw "$($script.FullName): $($parseErrors -join [Environment]::NewLine)" }
}
Write-Host "Parsed $($scripts.Count) PowerShell scripts."

Push-Location -LiteralPath (Split-Path -Parent $tools)
try {
    & python -B -X utf8 -m unittest discover -s tools/validation -p 'test_*.py'
    if ($LASTEXITCODE -ne 0) { throw 'Python tool tests failed.' }
    & python -B -X utf8 tools/validation/check-locales.py
    if ($LASTEXITCODE -ne 0) { throw 'Locale validation failed.' }
    if ($Schema) {
        & python -B -X utf8 tools/validation/test-cli-schema.py
        if ($LASTEXITCODE -ne 0) { throw 'CLI schema validation failed.' }
    }
    Write-Host 'Testing release mirroring with simulated uploads.'
    & node --test tools/validation/test-cnb-release.mjs
    if ($LASTEXITCODE -ne 0) { throw 'Release mirror tests failed.' }

    & (Join-Path $PSScriptRoot 'check-release-version.ps1')
    & (Join-Path $PSScriptRoot 'test-cli-backup-wait.ps1')
    & (Join-Path $PSScriptRoot 'test-cli-idle.ps1')
    & (Join-Path $PSScriptRoot 'test-existing-dump-collector.ps1')
} finally {
    Pop-Location
}
