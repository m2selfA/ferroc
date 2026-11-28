param(
    [switch]$Release,
    [string]$OutputDirectory,
    [string]$Target = 'x86_64-pc-windows-msvc',
    [switch]$Plan
)
$ErrorActionPreference = 'Stop'
$arguments = @('-B', (Join-Path $PSScriptRoot 'verify.py'), '--target', $Target)
if ($Release) { $arguments += '--release' }
if ($OutputDirectory) { $arguments += @('--output', $OutputDirectory) }
if ($Plan) { $arguments += '--plan' }
& python @arguments
if ($LASTEXITCODE -ne 0) { throw "shared native verification failed with exit $LASTEXITCODE" }
