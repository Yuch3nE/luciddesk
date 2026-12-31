# Creates only uniquely named owned fixtures and a temporary panel in the running app.
param(
 [ValidateRange(1, 100)][int]$Count=20,
 [ValidateRange(1, 20)][int]$Rounds=5,
 [string]$CliPath="$env:LOCALAPPDATA/Programs/LucidDesk/luciddesk-cli.exe",
 [string]$ProbePath="$PSScriptRoot/../../target/debug/examples/desktop_snapshot.exe",
 [string]$DataDirectory
)
$ErrorActionPreference='Stop'
$cli=$CliPath
$probe=$ProbePath
$invokeCli=Join-Path $PSScriptRoot 'support/invoke-cli.ps1'
$tag='LucidDesk-hook-check-'+[guid]::NewGuid().ToString('N')
$content=[Text.Encoding]::UTF8.GetBytes($tag)
$planPath=Join-Path "$PSScriptRoot/../../target" "$tag-plan.json"
$desktop=[Environment]::GetFolderPath('DesktopDirectory')
Add-Type @"
using System;using System.Runtime.InteropServices;
public static class HookFixtureNotify {
 [DllImport("shell32.dll",CharSet=CharSet.Unicode)] public static extern void SHChangeNotify(int e,uint f,string p,IntPtr other);
}
"@
$owned=@();$pane=$null;$ids=@()
function Invoke-HookCli([string[]]$Command) {
 if($DataDirectory){$Command+=@('--data-dir',$DataDirectory)}
 $response=& $invokeCli -Executable $cli -CliArgs ($Command + @('--json'))
 $value=$response.Stdout|ConvertFrom-Json
 if($response.ExitCode -ne 0 -or -not $value.ok){throw $response.Stdout}
 return $value
}
function Wait-Check([scriptblock]$Check,[string]$Condition) {
 $watch=[Diagnostics.Stopwatch]::StartNew()
 $limit=[DateTime]::UtcNow.AddSeconds(20)
 do {if(& $Check){Write-Host "$Condition ($($watch.ElapsedMilliseconds) ms)";return};Start-Sleep -Milliseconds 200}while([DateTime]::UtcNow -lt $limit)
 throw "Timed out waiting for $Condition"
}
function Plan([object[]]$Ops) {
 $context=(Invoke-HookCli @('workspace','get')).context
 @{protocol_version=1;base=$context;operations=$Ops}|ConvertTo-Json -Depth 15|Set-Content -LiteralPath $planPath -Encoding utf8
 $preview=Invoke-HookCli @('plan','preview','--input',$planPath)
 $rid=[guid]::NewGuid().ToString()
 $watch=[Diagnostics.Stopwatch]::StartNew()
 $result=Invoke-HookCli @('plan','apply','--token',$preview.data.plan_token,'--request-id',$rid)
 Wait-Check { $receipt=(Invoke-HookCli @('request','get','--id',$rid)).data.result
  if($receipt.data.presentation_status -eq 'failed'){throw 'Presentation failed'}
  $receipt.data.presentation_status -eq 'applied'
 } 'presentation applied'
 Write-Host "Apply through presentation: $(($Ops | ForEach-Object op) -join ',') $($watch.ElapsedMilliseconds) ms"
 return $result
}
function Snapshot {
 $response=& $invokeCli -Executable $probe -CliArgs @()
 if($response.ExitCode -ne 0){throw "Native snapshot failed ($($response.ExitCode)) $($response.Stderr.Trim())"}
 return ($response.Stdout|ConvertFrom-Json)
}
function Count-Owned {
 $s=Snapshot
 if($s.icons_hidden){throw 'Desktop icons unexpectedly hidden'}
 return @($s.items|Where-Object {$_.path -in $owned}).Count
}
function Test-OwnedFile([string]$Path) {
 $item=Get-Item -LiteralPath $Path -ErrorAction SilentlyContinue
 return ($item -is [IO.FileInfo] -and -not ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
  $item.Length -eq $content.Length -and [IO.File]::ReadAllText($Path) -ceq $tag)
}
$before=(Invoke-HookCli @('pane','list')).data|ConvertTo-Json -Depth 30 -Compress
$nativeBefore=Snapshot
try {
 for($i=0;$i -lt $Count;$i++){
  $path=Join-Path $desktop "$tag-$i.txt"
  $f=[IO.File]::Open($path,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::Read)
  try { $f.Write($content,0,$content.Length) } finally { $f.Dispose() }
  $owned+=$path
 }
 Wait-Check {(Count-Owned) -eq $Count} 'fixtures visible'
 Wait-Check { $script:ids=@((Invoke-HookCli @('item','list')).data.items|Where-Object {$_.path -in $owned}|ForEach-Object id);$script:ids.Count -eq $Count } 'fixtures in inventory'
 $pane=(Plan @(@{op='pane.create';ref='owned';title=$tag})).data.refs.owned
 for($i=0;$i -lt $Rounds;$i++){
  $null=Plan @(@{op='item.assign';item_ids=$ids;pane_id=$pane})
  Wait-Check {(Count-Owned) -eq 0} 'fixtures hidden'
  [HookFixtureNotify]::SHChangeNotify(0x1000,0x1005,$desktop,[IntPtr]::Zero)
  Start-Sleep -Milliseconds 200
  Wait-Check {(Count-Owned) -eq 0} 'fixtures hidden after Shell refresh'

  $null=Plan @(@{op='item.release';item_ids=$ids})
  Wait-Check {(Count-Owned) -eq $Count} 'fixtures restored'
 }
 # No synthetic delete notifications or explicit refresh during the check:
 # these can mask rows left behind by a coalesced directory change.
 foreach($path in $owned){
  if(-not (Test-OwnedFile $path)){throw 'Fixture changed before bulk deletion'}
 }
 foreach($path in $owned){[IO.File]::Delete($path)}
 if(@($owned|Where-Object {Test-Path -LiteralPath $_}).Count){throw 'Fixture still on disk'}
 Wait-Check {(Count-Owned) -eq 0} 'deleted fixtures absent from Explorer'
 Wait-Check {
  @((Invoke-HookCli @('item','list')).data.items|Where-Object {$_.path -in $owned -or $_.id -in $ids}).Count -eq 0
 } 'deleted fixtures absent from inventory'
 $owned=@()
 Write-Output "Verified $Rounds hide/restore cycles and bulk deletion of $Count fixtures."
} finally {
 try {
  if($pane){$null=Plan @(@{op='pane.remove';pane_id=$pane;release_items=$true})}
 } finally {
  if(Test-Path -LiteralPath $planPath){Remove-Item -LiteralPath $planPath -ErrorAction Continue}
  foreach($path in $owned){
   if(Test-OwnedFile $path){
    Remove-Item -LiteralPath $path -ErrorAction Continue
   }
   if(-not (Test-Path -LiteralPath $path)){[HookFixtureNotify]::SHChangeNotify(4,0x1005,$path,[IntPtr]::Zero)}
  }
 }
}
Wait-Check {
 $afterNative=Snapshot
 if($afterNative.icons_hidden -or $afterNative.items.Count -ne $nativeBefore.items.Count){return $false}
 $positions=@{}
 foreach($item in $afterNative.items){$positions[$item.key]=$item}
 foreach($item in $nativeBefore.items){
  $match=$positions[$item.key]
  if(-not $match -or $match.x -ne $item.x -or $match.y -ne $item.y){return $false}
 }
 return $true
} 'original icon layout restored'
$after=(Invoke-HookCli @('pane','list')).data|ConvertTo-Json -Depth 30 -Compress
if($before -ne $after){throw 'Existing pane state changed'}
Write-Output 'Fixtures cleaned. Existing pane state and native icon coordinates are unchanged.'
