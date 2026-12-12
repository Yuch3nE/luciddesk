# Read-only. Run beside portable luciddesk.exe or pass its directory with -Directory.
[CmdletBinding()]
param([string]$Directory = $PSScriptRoot)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $Directory).Path
$work = @(Get-ChildItem -LiteralPath $root -Directory -Force -Filter '.luciddesk-update-*')
if (!$work.Count -and !(Test-Path -LiteralPath (Join-Path $root 'portable') -PathType Leaf)) {
    throw 'Run beside the portable luciddesk.exe or supply -Directory <portable folder>.'
}

function Read-UpdateText([string]$Path) {
    # The updater keeps write/delete handles open during replacement.
    $share = [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete
    $file = [IO.File]::Open($Path, 'Open', 'Read', $share)
    try {
        $reader = [IO.StreamReader]::new($file, [Text.Encoding]::UTF8)
        try { $reader.ReadToEnd() } finally { $reader.Dispose() }
    } finally { $file.Dispose() }
}

function Get-LucidDeskBuild([string]$Folder) {
    try {
        $manifest = Join-Path $Folder 'build.json'
        if (!(Test-Path -LiteralPath $manifest -PathType Leaf)) { return 'absent' }
        $build = Read-UpdateText $manifest | ConvertFrom-Json
        return "$($build.version) ($($build.revision))"
    } catch { return 'unreadable' }
}

$os = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
Write-Output "Windows build $($os.CurrentBuild).$($os.UBR)"
Write-Output "Portable build $(Get-LucidDeskBuild $root)"
$exe = Join-Path $root 'luciddesk.exe'
$app = @(Get-Process -Name luciddesk -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe })
Write-Output "Main processes in this folder $($app.Count)"
$cache = Join-Path ([IO.Path]::GetTempPath()) 'LucidDesk-Updaters'
$helpers = @(Get-Process -Name updater -ErrorAction SilentlyContinue | Where-Object {
    $_.Path -and (Split-Path -Parent (Split-Path -Parent $_.Path)) -eq $cache
})
Write-Output "Active LucidDesk updaters for this user $($helpers.Count)"
foreach ($helper in $helpers) {
    if (!$helper.Path -or !$helper.StartTime) { continue }
    $run = Split-Path -Parent $helper.Path
    $stage = 'unknown'
    try { $stage = Read-UpdateText (Join-Path $run 'status.json') } catch {}
    $signals = @('install','decision','failure.txt','status.warning') | Where-Object {
        Test-Path -LiteralPath (Join-Path $run $_)
    }
    $seconds = [int]((Get-Date) - $helper.StartTime).TotalSeconds
    Write-Output "Updater PID $($helper.Id), elapsed $seconds s, window $($helper.MainWindowHandle -ne 0), stage $stage, signals [$($signals -join ', ')]"
}
Write-Output "Workspace count $($work.Count)"
foreach ($folder in $work) {
    Write-Output "Workspace $($folder.Name)"
    foreach ($phase in @('new','backup-preparing','backup','backup-files','backup-completed','cleanup-ready')) {
        $path = Join-Path $folder.FullName $phase
        if (Test-Path -LiteralPath $path -PathType Container) {
            $files = @(Get-ChildItem -LiteralPath $path -File -Force -ErrorAction SilentlyContinue)
            Write-Output "  $phase, top-level files $($files.Count), build $(Get-LucidDeskBuild $path)"
        } elseif (Test-Path -LiteralPath $path -PathType Leaf) {
            Write-Output "  $phase (marker file)"
        }
    }
}
$log = Join-Path $root 'data\logs\updater.log'
if (Test-Path -LiteralPath $log -PathType Leaf) {
    Get-Content -LiteralPath $log -Encoding UTF8 -Tail 30 -ErrorAction SilentlyContinue |
        Where-Object { $_ -match 'component="update\.(apply|cleanup|restart|helper)"' } |
        Select-Object -Last 10
} else {
    Write-Output 'No updater.log'
}
if (!$PSBoundParameters.ContainsKey('Directory')) { $null = Read-Host 'Press Enter to close' }
