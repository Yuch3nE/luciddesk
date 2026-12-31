[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'packaging/installer-tooling.ps1')
$tools = Get-WixTooling -AllowMissing
$wix = $tools.Compiler
if (-not (Test-Path -LiteralPath $wix -PathType Leaf)) {
    & dotnet tool install wix --version $tools.Version --tool-path $tools.Root --source https://api.nuget.org/v3/index.json | Out-Host
    if ($LASTEXITCODE -ne 0) { throw 'Project-local WiX download failed. A .NET SDK is required on the build machine.' }
}
if (-not (Test-Path -LiteralPath $tools.Extension -PathType Leaf)) {
    Push-Location -LiteralPath $tools.Root
    try {
        & $wix extension add "WixToolset.UI.wixext/$($tools.Version)" | Out-Host
        if ($LASTEXITCODE -ne 0) { throw 'WiX UI extension download failed.' }
    } finally { Pop-Location }
}
(Get-WixTooling).Compiler
