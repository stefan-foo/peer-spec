#Requires -Version 7
<#
.SYNOPSIS
    Runs focused peer-spec-core Rust tests on Windows with the MSVC and reviewed SQLite environment.

.DESCRIPTION
    Loads the MSVC x64 environment (vcvars64.bat), prepares the reviewed SQLite variables
    (reusing the verified build from `sqlite-build env`, otherwise building it), uses the shared
    target directory under %LOCALAPPDATA%, then runs `cargo test --locked` from the repository root.
    Arguments are forwarded to `cargo test`; with none, the whole peer-spec-core package is tested.
    When the arguments name the peer-spec-desktop package, the shared build environment of run-desktop.ps1
    (windows-build-environment.ps1: MSVC, the pinned CEF distribution and the reviewed SQLite) is prepared
    instead, because the desktop crate links CEF; the core-only path below is unchanged.
    Run it alone rather than in parallel with other builds: the target directory is shared.

.EXAMPLE
    pwsh scripts/test-core.ps1 -p peer-spec-core files::
#>

$ErrorActionPreference = 'Stop'
$Repo = Split-Path -Parent $PSScriptRoot
Push-Location $Repo

if ($args -contains 'peer-spec-desktop') {
    $ToolName = 'test-core.ps1'
    # The shared environment sets the shared target directory; a caller's own directory wins, as below.
    $callerTarget = $env:CARGO_TARGET_DIR
    . (Join-Path $PSScriptRoot 'windows-build-environment.ps1')
    if ($callerTarget) { $env:CARGO_TARGET_DIR = $callerTarget }
    Initialize-WindowsBuildEnvironment
    cargo test --locked @args
    $code = $LASTEXITCODE
    Pop-Location
    exit $code
}

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$vcvars = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
cmd /c "`"$vcvars`" >nul && set" | ForEach-Object {
    if ($_ -match '^([^=]+)=(.*)$') { Set-Item -Path "env:$($matches[1])" -Value $matches[2] }
}
$env:PATH = "$(Join-Path $env:USERPROFILE '.cargo\bin');$env:PATH"
# A caller may give a separate target directory (for example a parallel worktree); the default is shared.
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = if ($env:PEER_SPEC_TARGET_DIR) { $env:PEER_SPEC_TARGET_DIR } else { Join-Path $env:LOCALAPPDATA 'peerspec-target' } }
$sqliteOut = Join-Path $env:LOCALAPPDATA 'peerspec-sqlite'
$sqliteManifest = Join-Path $Repo 'tools\sqlite-build\Cargo.toml'
# Reuse the verified build (`env`); build only when it does not verify, so concurrent jobs do not
# rewrite the shared object files under each other.
$lines = cargo run -q --release --locked --manifest-path $sqliteManifest -- env --repo $Repo --target x86_64-pc-windows-msvc --out $sqliteOut --format powershell 2>$null
if ($LASTEXITCODE -ne 0) {
    $lines = cargo run -q --release --locked --manifest-path $sqliteManifest -- build --repo $Repo --target x86_64-pc-windows-msvc --out $sqliteOut --format powershell
    if ($LASTEXITCODE -ne 0) { throw "sqlite-build failed ($LASTEXITCODE)" }
}
foreach ($line in $lines) { if ($line -match '^\s*\$env:[A-Za-z0-9_]+\s*=') { Invoke-Expression $line } }
$cargoArgs = if ($args.Count -gt 0) { $args } else { @('-p', 'peer-spec-core') }
cargo test --locked @cargoArgs
$code = $LASTEXITCODE
Pop-Location
exit $code
