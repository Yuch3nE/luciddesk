[CmdletBinding()]
param([Parameter(Mandatory)][string]$Directory, [switch]$NoPlugins)
$ErrorActionPreference = 'Stop'
$Directory = (Resolve-Path -LiteralPath $Directory).Path
# Inspect imports before executing the CLI; a missing CRT can otherwise open a
# loader error dialog even when the installer or command is running silently.
& (Join-Path $PSScriptRoot 'test-runtime-dependencies.ps1') -Directory $Directory
$build = Get-Content -LiteralPath (Join-Path $Directory 'build.json') -Raw | ConvertFrom-Json
$pluginPath = 'plugins/luciddesk_monitor.dll'
$hasPlugin = Test-Path -LiteralPath (Join-Path $Directory $pluginPath) -PathType Leaf
if ($hasPlugin -ne [bool]$build.systemMonitorPlugin) { throw 'Plugin payload does not match build manifest' }
$pluginEntries = @($build.files | Where-Object { $_.file -like 'plugins/*' })
$actualPlugins = @(if (Test-Path -LiteralPath (Join-Path $Directory 'plugins')) {
    Get-ChildItem -LiteralPath (Join-Path $Directory 'plugins') -File -Filter '*.dll'
})
if ($NoPlugins -and ($build.plugins.Count -or $build.systemMonitorPlugin -or $actualPlugins.Count -or $pluginEntries.Count)) {
    throw 'Release payload must not contain plugins.'
}
if ($actualPlugins.Count -ne $pluginEntries.Count) { throw 'Plugin file count does not match build manifest' }
foreach ($plugin in $actualPlugins) {
    $entries = @($pluginEntries | Where-Object file -eq ('plugins/' + $plugin.Name))
    if ($entries.Count -ne 1 -or (Get-FileHash -LiteralPath $plugin.FullName -Algorithm SHA256).Hash -ne $entries[0].sha256) {
        throw "Plugin payload hash mismatch: $($plugin.Name)"
    }
}
$required = @('luciddesk-cli.exe', 'cli.md', 'protocol.schema.json', 'skills/luciddesk-control/SKILL.md')
if (!(Test-Path -LiteralPath (Join-Path $Directory 'msix'))) { $required += 'updater.exe' }
foreach ($file in $required) {
    $entry = @($build.files | Where-Object file -eq $file)
    if ($entry.Count -ne 1) { throw "Missing or duplicate manifest entry: $file" }
    $hash = (Get-FileHash -LiteralPath (Join-Path $Directory $file) -Algorithm SHA256).Hash
    if ($hash -ne $entry[0].sha256) { throw "Payload hash mismatch: $file" }
}
$cli = Join-Path $Directory 'luciddesk-cli.exe'
$invokeCli = Join-Path $PSScriptRoot 'support/invoke-cli.ps1'
$version = & $invokeCli -Executable $cli -CliArgs @('--version')
if ($version.ExitCode -ne 0 -or $version.Stdout.TrimEnd() -ne "luciddesk-cli $($build.version) protocol 1") { throw 'Packaged CLI version mismatch' }
$skillResult = & $invokeCli -Executable $cli -CliArgs @('skill', 'show', '--json')
if ($skillResult.ExitCode -ne 0) {
    $message = "Offline skill discovery failed (exit code $($skillResult.ExitCode))."
    $stderr = $skillResult.Stderr.Trim()
    if ($stderr) { $message += " $stderr" }
    throw $message
}
$embedded = $skillResult.Stdout | ConvertFrom-Json -AsHashtable
if (-not $embedded.ok) { throw 'Offline skill discovery did not report success' }
$skillPrefix = 'skills/luciddesk-control'
$skillRoot = Join-Path $Directory $skillPrefix
$skill = [IO.File]::ReadAllText((Join-Path $skillRoot 'SKILL.md'))
if ($embedded.data.content -cne $skill) { throw 'Embedded and distributed Skills differ' }
$entryResult = & $invokeCli -Executable $cli -CliArgs @('skill', 'show', '--agent')
if ($entryResult.ExitCode -ne 0) { throw 'Offline Agent skill discovery failed' }
$entry = $entryResult.Stdout | ConvertFrom-Json -AsHashtable
if (!$entry.ok -or $entry.data.path -cne 'SKILL.md' -or $entry.data.content -cne $skill -or $entry.data.Contains('files')) {
    throw 'Agent skill discovery must return just the packaged entrypoint'
}
$inventory = Get-Content -LiteralPath (Join-Path $skillRoot 'references/manifest.md') -Raw | ConvertFrom-Json -AsHashtable
if ($build.skillVersion -cne $inventory.skill_version -or $inventory.skill_version -cne $embedded.data.skill_version -or $inventory.protocol_version -ne $embedded.data.protocol_version) {
    throw 'Embedded and packaged Skill versions differ'
}
$embeddedFiles = $embedded.data.files
if ($embedded.data.bundle_version -ne 1 -or $embeddedFiles -isnot [Collections.IDictionary] -or $embeddedFiles.Count -eq 0) {
    throw 'Missing Skill bundle'
}
$embeddedPaths = @($embeddedFiles.Keys | ForEach-Object { "$skillPrefix/$_" })
$manifestEntries = @($build.files | Where-Object file -like "$skillPrefix/*")
$fileLists = [ordered]@{
    'packaged directory' = @(Get-ChildItem -LiteralPath $skillRoot -Recurse -File -Force | ForEach-Object {
        [IO.Path]::GetRelativePath($Directory, $_.FullName).Replace('\', '/')
    })
    'build.json' = @($manifestEntries | ForEach-Object file)
}
foreach ($fileList in $fileLists.GetEnumerator()) {
    $difference = @(Compare-Object -ReferenceObject $embeddedPaths -DifferenceObject $fileList.Value -CaseSensitive)
    if ($difference.Count) {
        $details = ($difference | ForEach-Object { "$($_.InputObject) ($($_.SideIndicator))" }) -join ', '
        throw "Skill file list differs between the embedded bundle and $($fileList.Key): $details"
    }
}
foreach ($file in $embeddedFiles.GetEnumerator()) {
    $relative = "$skillPrefix/$($file.Key)"
    $entry = $manifestEntries | Where-Object file -CEQ $relative
    $path = Join-Path $Directory $relative
    if ([IO.File]::ReadAllText($path) -cne $file.Value) { throw "Skill bundle content mismatch: $relative" }
    if ($file.Key -cne 'references/manifest.md' -and $inventory.files[$file.Key] -ne $entry.sha256) {
        throw "Skill inventory mismatch: $relative"
    }
    if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $entry.sha256) { throw "Skill bundle hash mismatch: $relative" }
}
$preview = & $invokeCli -Executable $cli -CliArgs @(
    'skill', 'install', '--source', $skillRoot, '--dest', (Split-Path -Parent $skillRoot), '--agent'
)
if ($preview.ExitCode -ne 0) { throw "Skill installation preflight failed: $($preview.Stdout)" }
$plan = $preview.Stdout | ConvertFrom-Json
if (!$plan.ok -or !$plan.data.dry_run -or !$plan.data.verified -or $plan.data.action -cne 'unchanged') {
    throw 'Bundled Skill did not pass the offline installation preflight'
}
$schemaResult = & $invokeCli -Executable $cli -CliArgs @('schema', '--json')
if ($schemaResult.ExitCode -ne 0) { throw 'Offline schema discovery failed' }
$schema = $schemaResult.Stdout
$packagedSchema = [IO.File]::ReadAllText((Join-Path $Directory 'protocol.schema.json'))
if (-not [System.Text.Json.Nodes.JsonNode]::DeepEquals([System.Text.Json.Nodes.JsonNode]::Parse($schema),[System.Text.Json.Nodes.JsonNode]::Parse($packagedSchema))) { throw 'Embedded and distributed schema differ' }
[ordered]@{ result='passed'; directory=$Directory; version=$build.version; files=$required } | ConvertTo-Json
