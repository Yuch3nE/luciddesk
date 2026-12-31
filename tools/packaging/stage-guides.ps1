[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Destination,
    [switch]$Portable
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$stage = (Resolve-Path -LiteralPath $Destination).ProviderPath
$readme = if ($Portable) { 'docs/portable.md' } else { 'docs/package.md' }
$guides = [ordered]@{ 'README.md' = $readme }
foreach ($name in 'usage.md', 'usage.en.md', 'brand.md', 'installer.md', 'portable.md') {
    $guides[$name] = "docs/$name"
}
foreach ($name in 'PRIVACY.md', 'PRIVACY.en.md', 'CHANGELOG.md', 'CHANGELOG.en.md') {
    $guides[$name] = $name
}
foreach ($name in $guides.Keys) {
    $source = $guides[$name]
    $target = Join-Path $stage $name
    if (Test-Path -LiteralPath $target) { throw "Guide already staged: $target" }
    # Both repository levels share the ZIP root. Keep fragments and external URLs intact.
    $text = [IO.File]::ReadAllText((Join-Path $root $source))
    $text = $text -creplace '\]\((?:docs/|\.\./)(?=[\w.-]+\.md[)#])', ']('
    [IO.File]::WriteAllText($target, $text)
}
