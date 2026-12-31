[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'packaging/installer-tooling.ps1')
$tools = Get-InnoTooling
$compilerRoot = $tools.Root
$compiler = $tools.Compiler
if (Test-Path -LiteralPath $compiler -PathType Leaf) { Write-Output $compiler; return }
New-Item -ItemType Directory -Force -Path $compilerRoot | Out-Null
$download = $tools.Download
Invoke-WebRequest -Uri $tools.Uri -OutFile $download
if ((Get-FileHash -LiteralPath $download -Algorithm SHA256).Hash -ne $tools.Sha256) {
    throw 'Inno Setup compiler download failed SHA256 verification.'
}
$process = Start-Process -FilePath $download -ArgumentList @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/NOICONS', "/DIR=`"$compilerRoot`"") -WindowStyle Hidden -Wait -PassThru
if ($process.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $compiler)) {
    throw "Inno Setup compiler installation failed: $($process.ExitCode)"
}
Write-Output $compiler
