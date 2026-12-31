# One set of pins for installation, packaging and language validation.
function Get-InnoTooling {
    $version = '7.1.1'
    $root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot "../../target/tooling/inno-$version"))
    $file = "innosetup-$version-x64.exe"
    [pscustomobject]@{
        Root = $root
        Compiler = Join-Path $root 'ISCC.exe'
        Download = Join-Path $root $file
        Uri = "https://github.com/jrsoftware/issrc/releases/download/is-$($version.Replace('.', '_'))/$file"
        Sha256 = '8a5a6711c3766a6e5fb74f280ba0e3551e719ce94538d901fdbd1f8f9920b3f0'
    }
}

function Get-WixTooling {
    param([switch]$AllowMissing)
    $version = '5.0.2'
    $root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot "../../target/tooling/wix-$version"))
    $compiler = Join-Path $root 'wix.exe'
    $extension = Join-Path $root ".wix/extensions/WixToolset.UI.wixext/$version/wixext5/WixToolset.UI.wixext.dll"
    if (-not $AllowMissing -and (-not (Test-Path -LiteralPath $compiler -PathType Leaf) -or
        -not (Test-Path -LiteralPath $extension -PathType Leaf))) {
        throw 'Run ./tools/ensure-wix.ps1 first. WiX is kept inside the project.'
    }
    [pscustomobject]@{ Version = $version; Root = $root; Compiler = $compiler; Extension = $extension }
}
