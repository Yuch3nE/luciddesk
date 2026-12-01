[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][AllowEmptyCollection()][string[]]$CliArgs,
    [string]$StdinJson
)
$ErrorActionPreference = 'Stop'
$encoding = [Text.UTF8Encoding]::new($false)
$start = [Diagnostics.ProcessStartInfo]::new($Executable)
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$start.RedirectStandardInput = $true
$start.RedirectStandardOutput = $true
$start.RedirectStandardError = $true
$start.StandardInputEncoding = $encoding
$start.StandardOutputEncoding = $encoding
$start.StandardErrorEncoding = $encoding
foreach ($arg in $CliArgs) { $start.ArgumentList.Add($arg) }

$process = [Diagnostics.Process]::Start($start)
try {
    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
    try {
        if ($PSBoundParameters.ContainsKey('StdinJson')) { $process.StandardInput.Write($StdinJson) }
    } finally {
        $process.StandardInput.Close()
    }
    $process.WaitForExit()
    [pscustomobject]@{
        ExitCode = $process.ExitCode
        Stdout = $stdout.GetAwaiter().GetResult()
        Stderr = $stderr.GetAwaiter().GetResult()
    }
} finally {
    $process.Dispose()
}
