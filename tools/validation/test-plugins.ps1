[CmdletBinding()]
param([string]$TargetDirectory = 'target/plugin-tests', [switch]$Offline)
$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
Push-Location -LiteralPath $repoRoot
$previousMonitor = $env:LUCIDDESK_TEST_MONITOR_PLUGIN
$previousExample = $env:LUCIDDESK_TEST_EXAMPLE_PLUGIN
$previousSettings = $env:LUCIDDESK_TEST_SETTINGS_PLUGIN

function Get-TestExecutable([string]$TargetName, [string[]]$Selection, [string[]]$CargoOptions) {
    $artifacts = & cargo test @Selection @CargoOptions --no-run --message-format=json-render-diagnostics
    if ($LASTEXITCODE -ne 0) { throw "Could not build the $TargetName test executable." }
    $executables = @($artifacts | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object {
        $_.reason -eq 'compiler-artifact' -and $_.profile.test -and $_.target.name -eq $TargetName -and $_.executable
    } | ForEach-Object executable)
    if ($executables.Count -ne 1) { throw "Expected one $TargetName test executable." }
    $executables[0]
}

try {
    # Real-DLL assertions run only after deploying this build's fixtures.
    $env:LUCIDDESK_TEST_MONITOR_PLUGIN = $null
    $env:LUCIDDESK_TEST_EXAMPLE_PLUGIN = $null
    $env:LUCIDDESK_TEST_SETTINGS_PLUGIN = $null
    $common = @('--locked', '--target-dir', $TargetDirectory)
    if ($Offline) { $common += '--offline' }
    # Run host unit tests and doctests once, together with the real DLL cases below.
    & cargo test -p luciddesk-plugin-api -p luciddesk-monitor @common -- --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'Plugin unit tests failed.' }
    $executable = Get-TestExecutable 'luciddesk' @('-p', 'luciddesk', '--bin', 'luciddesk') $common
    $runtimeExecutable = Get-TestExecutable 'luciddesk_plugin_host' @('-p', 'luciddesk-plugin-host', '--lib') $common
    $destination = Join-Path (Split-Path -Parent $executable) 'plugins'
    $runtimeDestination = Join-Path (Split-Path -Parent $runtimeExecutable) 'plugins'
    $filters = @('pane::settings::plugin_page::', 'pane::monitor::', 'pane::settings::plugin_content::')
    # The host uses the Windows GUI subsystem; a pipeline makes PowerShell wait.
    $listing = @(& $executable --list | ForEach-Object { $_ })
    if ($LASTEXITCODE -ne 0) { throw 'Could not list host tests.' }
    foreach ($filter in ($filters + @('plugins::tests::'))) {
        if (-not ($listing | Where-Object { $_.StartsWith($filter) -and $_.EndsWith(': test') })) {
            throw "No host tests found for $filter"
        }
    }
    $null = & (Join-Path $PSScriptRoot '../build-plugins.ps1') -TargetDirectory $TargetDirectory -Destination $destination -Offline:$Offline
    & cargo build -p luciddesk-plugin-api --examples @common
    if ($LASTEXITCODE -ne 0) { throw 'Example plugin build failed.' }
    Copy-Item -LiteralPath (Join-Path $TargetDirectory 'debug/examples/minimal.dll') -Destination (Join-Path $destination 'echo-example.dll') -Force
    Copy-Item -LiteralPath (Join-Path $TargetDirectory 'debug/examples/settings.dll') -Destination (Join-Path $destination 'settings-example.dll') -Force
    # Cargo can put the app and runtime test executables in separate directories.
    if ($runtimeDestination -ne $destination) {
        New-Item -ItemType Directory -Path $runtimeDestination -Force | Out-Null
        foreach ($fixture in 'luciddesk_monitor.dll', 'echo-example.dll', 'settings-example.dll') {
            Copy-Item -LiteralPath (Join-Path $destination $fixture) -Destination $runtimeDestination -Force
        }
    }
    $env:LUCIDDESK_TEST_EXAMPLE_PLUGIN = '1'
    $env:LUCIDDESK_TEST_SETTINGS_PLUGIN = '1'
    $env:LUCIDDESK_TEST_MONITOR_PLUGIN = '1'
    & cargo test -p luciddesk-plugin-host @common -- --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw 'Plugin runtime DLL tests failed.' }
    & $executable @filters plugins::tests:: --test-threads=1 | Out-Host
    if ($LASTEXITCODE -ne 0) { throw 'Plugin host tests failed.' }
    # Temporarily disable only our staged monitor DLL; leave other plugins untouched.
    $dll = Join-Path $destination 'luciddesk_monitor.dll'
    $disabled = "$dll.disabled"
    Move-Item -LiteralPath $dll -Destination $disabled
    try {
        $env:LUCIDDESK_TEST_MONITOR_PLUGIN = '0'
        # Controller IPC/lifecycle tests do not load the monitor DLL and already ran above.
        # Keep the content, panel lifecycle and settings tests that branch on availability.
        & $executable @filters --skip pane::monitor::process:: --test-threads=1 | Out-Host
        if ($LASTEXITCODE -ne 0) { throw 'Missing-plugin host tests failed.' }
    } finally {
        Move-Item -LiteralPath $disabled -Destination $dll
    }
} finally {
    $env:LUCIDDESK_TEST_MONITOR_PLUGIN = $previousMonitor
    $env:LUCIDDESK_TEST_EXAMPLE_PLUGIN = $previousExample
    $env:LUCIDDESK_TEST_SETTINGS_PLUGIN = $previousSettings
    Pop-Location
}
