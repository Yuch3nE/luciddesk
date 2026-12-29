# Invoked by test-cli-plan.ps1 -LiveDesktopItems; inherits its isolated GUI/CLI helpers.
$ErrorActionPreference = 'Stop'
$probe = Join-Path $build 'examples/desktop_snapshot.exe'
if (-not (Test-Path -LiteralPath $probe)) { throw 'Build luciddesk-shell --example desktop_snapshot first' }
$desktop = [IO.Path]::GetFullPath([Environment]::GetFolderPath('DesktopDirectory'))
$fixtureTag = 'LucidDesk-CLI-test-' + [guid]::NewGuid().ToString('N')
$fixtures = @{}
if (-not ('CliFixtureNotify' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class CliFixtureNotify {
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    public static extern void SHChangeNotify(int change, uint flags, string path, IntPtr other);
}
'@
}
$ownedPane = $null
$layoutPane = $null
function Native-Items {
    $raw = & $probe
    if ($LASTEXITCODE -ne 0) { throw 'Independent Explorer snapshot failed' }
    return ($raw | ConvertFrom-Json).items
}
function Same-Path($Left, $Right) {
    if (-not $Left -or -not $Right) { return $false }
    return ([IO.Path]::GetFullPath($Left) -replace '^\\\\\?\\','') -eq ([IO.Path]::GetFullPath($Right) -replace '^\\\\\?\\','')
}
function Fixture-Items($Items) {
    return @($Items | Where-Object { $item = $_; @($fixtures.Keys | Where-Object { Same-Path $item.path $_ }).Count -gt 0 })
}
function Expect-Failure([string[]]$Command, [string]$Code) {
    $raw = & $cli @Command --data-dir $root --json
    $result = $raw | ConvertFrom-Json
    if ($LASTEXITCODE -eq 0 -or $result.error.code -ne $Code) { throw "Expected $Code : $raw" }
}
try {
    foreach ($suffix in @('A','B')) {
        $path = Join-Path $desktop "$fixtureTag-$suffix.txt"
        $content = "LucidDesk CLI owned fixture $fixtureTag $suffix"
        $stream = [IO.File]::Open($path,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::Read)
        try {
            $bytes = [Text.Encoding]::UTF8.GetBytes($content)
            $stream.Write($bytes,0,$bytes.Length)
            $fixtures[$path] = $content
        } finally { $stream.Dispose() }
        [CliFixtureNotify]::SHChangeNotify(2, 0x1005, $path, [IntPtr]::Zero)
    }
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    do {
        $items = @(Fixture-Items (Invoke-Cli @('item','list')).data.items | Sort-Object path)
        if ($items.Count -eq 2) { break }
        if ([DateTime]::UtcNow -gt $deadline) { throw 'Desktop fixtures not discovered' }
        Start-Sleep -Milliseconds 150
    } while ($true)
    $nativeBefore = @(Native-Items)
    $ids = @($items | ForEach-Object { [string]$_.id })
    $created = Invoke-Plan @(@{op='pane.create';ref='live';title=$fixtureTag},@{op='item.assign';item_ids=$ids;pane_ref='live'})
    $ownedPane = [string]$created.data.refs.live
    if ($created.data.presentation_status -ne 'applied') { throw ($created | ConvertTo-Json -Depth 20) }
    $inside = (Invoke-Cli @('item','list','--pane',$ownedPane)).data.items
    if ($inside.Count -ne 2) { throw 'Assigned pane does not contain both fixtures' }
    $nativeHidden = @(Native-Items)
    foreach ($path in $fixtures.Keys) {
        if ($nativeHidden | Where-Object { Same-Path $_.path $path }) { throw 'Confirmed receipt still leaves item on native desktop' }
        if ([IO.File]::ReadAllText($path) -cne $fixtures[$path]) { throw 'Assignment modified file contents' }
    }
    $null = Invoke-Plan @(@{op='item.reorder';pane_id=$ownedPane;item_ids=@($ids[1],$ids[0])})
    $ordered = @((Invoke-Cli @('item','list','--pane',$ownedPane)).data.items | Sort-Object { $_.placement.row }, { $_.placement.column })
    if ($ordered[0].id -ne $ids[1] -or $ordered[1].id -ne $ids[0]) { throw 'Explicit item order was not applied' }
    Expect-Failure @('pane','remove','--id',$ownedPane) 'INVALID_REQUEST'
    $null = Invoke-Plan @(@{op='pane.update';pane_id=$ownedPane;locked=$true})
    Expect-Failure @('pane','update','--id',$ownedPane,'--title','blocked','--dry-run') 'PANE_LOCKED'
    $null = Invoke-Plan @(@{op='item.release';item_ids=@($ids[0])})
    if (-not ((Native-Items) | Where-Object { Same-Path $_.path $items[0].path })) { throw 'Locked pane did not release the fixture' }
    $null = Invoke-Plan @(@{op='item.assign';pane_id=$ownedPane;item_ids=@($ids[0])})
    if ((Native-Items) | Where-Object { Same-Path $_.path $items[0].path }) { throw 'Locked pane did not reclaim the fixture' }
    $lockedPane = (Invoke-Cli @('pane','get','--id',$ownedPane)).data
    if (-not $lockedPane.locked -or $lockedPane.title -ne $fixtureTag) { throw 'Content changes modified the pane lock or title' }
    $null = Invoke-Plan @(@{op='pane.update';pane_id=$ownedPane;locked=$false})
    $stale = Invoke-Cli @('pane','update','--id',$ownedPane,'--title','stale','--dry-run')
    $null = Invoke-Plan @(@{op='pane.update';pane_id=$ownedPane;title='concurrent preserved'})
    Expect-Failure @('plan','apply','--token',$stale.data.plan_token,'--request-id',([guid]::NewGuid().ToString())) 'CONFLICT'
    if ((Invoke-Cli @('pane','get','--id',$ownedPane)).data.title -ne 'concurrent preserved') { throw 'Stale plan overwrote current title' }
    $null = Invoke-Plan @(@{op='pane.update';pane_id=$ownedPane;auto_compact=$false;align_icons_to_grid=$true},@{op='item.position';pane_id=$ownedPane;item_id=$ids[0];column=0;row=1})
    $positioned = (Invoke-Cli @('item','list','--pane',$ownedPane)).data.items | Where-Object id -eq $ids[0]
    if ($positioned.placement.row -ne 1 -or $positioned.placement.column -ne 0) { throw 'Manual item position did not apply' }
    $null = Invoke-Plan @(@{op='pane.update';pane_id=$ownedPane;auto_compact=$true})
    foreach ($sort in @('name','size','modified','type')) {
        $null = Invoke-Plan @(@{op='pane.sort';pane_id=$ownedPane;sort_column=$sort;descending=$false})
    }
    $null = Invoke-Plan @(@{op='pane.fit';pane_id=$ownedPane;icon_columns=3})
    $layoutCreated = Invoke-Plan @(@{op='pane.create';ref='layout';title=($fixtureTag+' layout')})
    $layoutPane = [string]$layoutCreated.data.refs.layout
    $monitor = (Invoke-Cli @('monitor','list')).data.monitors | Select-Object -First 1
    $columns = [object[]]@(, @($ownedPane,$layoutPane))
    $null = Invoke-Plan @(@{op='pane.arrange';monitor_id=$monitor.id;columns=$columns;icon_columns=3})
    $null = Invoke-Plan @(@{op='pane.snap';pane_id=$layoutPane;target_pane_id=$ownedPane;side='bottom';align='start'})
    $null = Invoke-Plan @(@{op='pane.remove';pane_id=$layoutPane})
    $layoutPane = $null
    $released = Invoke-Plan @(@{op='item.release';item_ids=@($ids[0])})
    if ($released.data.presentation_status -ne 'applied') { throw 'Release was not confirmed' }
    if (-not (@(Native-Items) | Where-Object { Same-Path $_.path $items[0].path })) { throw 'Released item absent from native desktop' }
    $removed = Invoke-Plan @(@{op='pane.remove';pane_id=$ownedPane;release_items=$true})
    if ($removed.data.presentation_status -ne 'applied') { throw 'Remove-and-release was not confirmed' }
    $ownedPane = $null
    $nativeAfter = @(Native-Items)
    foreach ($item in $nativeBefore) {
        $after = @($nativeAfter | Where-Object key -eq $item.key)
        if ($after.Count -ne 1 -or $after[0].x -ne $item.x -or $after[0].y -ne $item.y) { throw "Desktop position changed for $($item.key)" }
    }
    foreach ($path in $fixtures.Keys) {
        if ([IO.File]::ReadAllText($path) -cne $fixtures[$path]) { throw 'Release changed file contents' }
    }
} finally {
    if ($layoutPane) {
        try { $null = Invoke-Plan @(@{op='pane.remove';pane_id=$layoutPane}) }
        catch { Write-Warning "Could not remove layout fixture before GUI exit: $_" }
    }
    if ($ownedPane) {
        try { $null = Invoke-Plan @(@{op='pane.update';pane_id=$ownedPane;locked=$false},@{op='pane.remove';pane_id=$ownedPane;release_items=$true}) }
        catch { Write-Warning "Could not release fixture panel before GUI exit: $_" }
    }
    foreach ($path in $fixtures.Keys) {
        # Exact owned leaf files only; preserve any file edited by someone else during testing.
        if ([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($path)) -ne $desktop -or -not [IO.Path]::GetFileName($path).StartsWith($fixtureTag)) { throw 'Invalid fixture cleanup target' }
        if (Test-Path -LiteralPath $path -PathType Leaf) {
            if ([IO.File]::ReadAllText($path) -ceq $fixtures[$path]) {
                Remove-Item -LiteralPath $path
                # Explorer can retain a stale row when the app exits immediately after cleanup.
                if (-not (Test-Path -LiteralPath $path)) {
                    [CliFixtureNotify]::SHChangeNotify(4, 0x1005, $path, [IntPtr]::Zero)
                }
            }
            else { Write-Warning "Preserving changed fixture: $path" }
        }
    }
}

# Explorer and the GUI consume deletion notifications asynchronously. A pending
# inventory update can invalidate the next plan between preview and apply.
$deadline = [DateTime]::UtcNow.AddSeconds(20)
$previous = $null
do {
    $list = Invoke-Cli @('item','list')
    $version = $list.context.inventory_version
    if (-not $version) { throw 'Missing desktop inventory version' }
    if (@(Fixture-Items $list.data.items).Count -eq 0 -and @(Fixture-Items (Native-Items)).Count -eq 0) {
        if ($previous -eq $version) { break }
        $previous = $version
    } else {
        $previous = $null
    }
    if ([DateTime]::UtcNow -gt $deadline) { throw 'Desktop fixtures still present or inventory did not settle after cleanup' }
    Start-Sleep -Milliseconds 150
} while ($true)
@{result='passed';fixtures=2;native_visibility_verified=$true;positions_restored=$true;conflict_preserved=$true} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $root 'desktop-items-result.json')
