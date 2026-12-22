[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$SourceRoot,
    [Parameter(Mandatory)][string]$Destination
)
$ErrorActionPreference = 'Stop'
$SourceRoot = (Resolve-Path -LiteralPath $SourceRoot).Path
$Destination = [IO.Path]::GetFullPath($Destination)
$payload = [ordered]@{
    'docs/cli.md' = 'cli.md'
    'crates/luciddesk-api/protocol.schema.json' = 'protocol.schema.json'
}
$prefix = 'skills/luciddesk-control'
$manifest = Get-Content -LiteralPath (Join-Path $SourceRoot "$prefix/references/manifest.md") -Raw | ConvertFrom-Json -AsHashtable
if ($manifest.name -cne 'luciddesk-control' -or $manifest.manifest_version -ne 1 -or
    $manifest.protocol_version -ne 1 -or !$manifest.skill_version -or
    !$manifest.files.Contains('SKILL.md') -or !$manifest.files.Contains('references/installation.md')) {
    throw 'Invalid Skill manifest'
}
$payload["$prefix/references/manifest.md"] = "$prefix/references/manifest.md"
foreach ($name in $manifest.files.Keys) {
    if ($name -cnotmatch '^(SKILL\.md|references/[a-z0-9_-]+\.md)$' -or $name -eq 'references/manifest.md') {
        throw "Invalid Skill path: $name"
    }
    $relative = "$prefix/$name"
    if ((Get-FileHash -LiteralPath (Join-Path $SourceRoot $relative) -Algorithm SHA256).Hash -ne $manifest.files[$name]) {
        throw "Stale Skill manifest: $name"
    }
    $payload[$relative] = $relative
}
$sourceFiles = @(Get-ChildItem -LiteralPath (Join-Path $SourceRoot $prefix) -Recurse -File -Force |
    ForEach-Object { [IO.Path]::GetRelativePath($SourceRoot, $_.FullName).Replace('\', '/') })
$expected = @($payload.Keys | Where-Object { $_ -like "$prefix/*" })
if (Compare-Object -ReferenceObject $expected -DifferenceObject $sourceFiles -CaseSensitive) {
    throw 'Skill directory differs from the manifest'
}
foreach ($entry in $payload.GetEnumerator()) {
    $source = Join-Path $SourceRoot $entry.Key
    if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { throw "Missing Agent payload: $source" }
    $target = Join-Path $Destination $entry.Value
    New-Item -ItemType Directory -Path (Split-Path -Parent $target) -Force | Out-Null
    Copy-Item -LiteralPath $source -Destination $target
    [ordered]@{ file = $entry.Value; sha256 = (Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash.ToLowerInvariant() }
}
