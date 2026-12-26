[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
# Unhandled PowerShell errors include the absolute script location. Do not
# let a build or privacy rejection disclose that directory in public CI logs.
trap {
    [Console]::Error.WriteLine('Decision Windows build failed. Check native requirements, versions and release privacy.')
    exit 1
}
$repository = Split-Path -Parent $PSScriptRoot
if (-not $IsWindows -or $env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
    throw 'Native hook builds require Windows x86_64 and PowerShell 7.'
}
$taskTarget = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else {
    Join-Path $env:LOCALAPPDATA 'Codex\build\codex-decision'
}
if ([System.IO.Path]::GetPathRoot([System.IO.Path]::GetFullPath($taskTarget)) -eq 'D:\') {
    throw 'Cargo build output must remain outside D:.'
}
& python -B (Join-Path $PSScriptRoot 'build_release.py') windows-x86_64 $taskTarget
if ($LASTEXITCODE) { exit 1 }
$release = Join-Path $taskTarget 'x86_64-pc-windows-msvc\release'
& (Join-Path $release 'decisionctl.exe') check-release-versions --root $repository 2>$null
if ($LASTEXITCODE) { throw 'Release versions differ.' }
$destination = Join-Path $repository 'hooks\bin\windows-x86_64'
New-Item -ItemType Directory -Path $destination -Force | Out-Null
foreach ($name in @('decision-hook', 'decisionctl')) {
    $binary = Join-Path $release ($name + '.exe')
    $actual = & $binary --version
    $version = (Get-Content -LiteralPath (Join-Path $repository 'vscode-control\package.json') -Raw | ConvertFrom-Json).codexDecisionHookVersion
    if ($LASTEXITCODE -or $actual -ne "$name $version") { throw 'Native binary version differs.' }
    Copy-Item -LiteralPath $binary -Destination (Join-Path $destination ($name + '.exe'))
}
& python -B (Join-Path $PSScriptRoot 'verify_packages.py') --runtimes windows-x86_64
if ($LASTEXITCODE) { exit 1 }
