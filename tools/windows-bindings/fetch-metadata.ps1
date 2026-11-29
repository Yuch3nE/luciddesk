$ErrorActionPreference = 'Stop'
$revision = '32c3144490c016fe496a0aed769bce60987a2e9d'
$upstream = "https://raw.githubusercontent.com/microsoft/windows-rs/$revision/crates/libs/bindgen/default"
$destination = Join-Path $PSScriptRoot '../../target/windows-bindings-metadata'
$files = [ordered]@{
    'Windows.Win32.winmd' = '97D24CF1A9DC3E50782BBF1DBA0952BF6A025FA583D8B3AE6C5EF713B463C869'
    'Windows.Wdk.winmd'   = '54B8E48866B0A7E066981B63BB6F82FC6947FE8C57E2B5CB4513B1537AA836C2'
    'Windows.winmd'      = 'E74592F1E74A77058D041F9C018BD30FFD10628BC839B451742A19680823098A'
}

New-Item -ItemType Directory -Force -Path $destination | Out-Null
foreach ($entry in $files.GetEnumerator()) {
    $file = Join-Path $destination $entry.Key
    if ((Test-Path -LiteralPath $file -PathType Leaf) -and
        ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -eq $entry.Value)) {
        continue
    }

    $download = Join-Path $destination "$($entry.Key).$PID.download"
    try {
        Invoke-WebRequest -Uri "$upstream/$($entry.Key)" -OutFile $download -TimeoutSec 60
        if ((Get-FileHash -LiteralPath $download -Algorithm SHA256).Hash -ne $entry.Value) {
            throw "Unexpected SHA-256 for $($entry.Key) at windows-rs $revision."
        }
        Move-Item -LiteralPath $download -Destination $file -Force
    } finally {
        if (Test-Path -LiteralPath $download) {
            Remove-Item -LiteralPath $download
        }
    }
}
