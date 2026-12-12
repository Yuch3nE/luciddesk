$ErrorActionPreference = 'Stop'
$root = Join-Path $PSScriptRoot '../..'
$metadata = cargo metadata --manifest-path (Join-Path $root 'Cargo.toml') --no-deps --format-version 1 --locked | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Could not read package version.' }
$version = ($metadata.packages | Where-Object name -eq 'luciddesk').version
if (-not $version) { throw 'Missing luciddesk package version.' }

$manifest = Get-Content -LiteralPath (Join-Path $root 'version.json') -Raw -Encoding utf8 |
    ConvertFrom-Json -AsHashtable -NoEnumerate
if ($manifest -isnot [Collections.IDictionary]) { throw 'version.json must be a JSON object.' }
if ($manifest.version -isnot [string] -or $manifest.version -cne $version) {
    throw "version.json must match the app version $version (found '$($manifest.version)')."
}
if ($env:GITHUB_REF -clike 'refs/tags/*' -and @($version, "v$version") -cnotcontains $env:GITHUB_REF_NAME) {
    throw "Release tag must be $version or v$version."
}
