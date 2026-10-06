#Requires -Version 7
<#
.SYNOPSIS
    Builds and launches the Peer Spec desktop app (Tauri host with CEF) on Windows.

.DESCRIPTION
    Loads the MSVC x64 environment, prepares the pinned CEF distribution and the reviewed SQLite
    under %LOCALAPPDATA% (reusing them when they still verify), builds the frontend and the host,
    and starts the executable. Needs no administrator rights and changes no system settings.

.PARAMETER DataDirectory
    Absolute or relative data directory for the app. Default: %LOCALAPPDATA%\peerspec-demo-data
    (outside the repository, because the core refuses data directories under OneDrive)
    (disposable state, like the macOS run command in AGENTS.md).

.PARAMETER SkipFrontend
    Reuse desktop\dist instead of running npm ci and npm run build.

.PARAMETER BuildOnly
    Build but do not launch.
#>
[CmdletBinding()]
param(
    [string] $DataDirectory,
    [switch] $SkipFrontend,
    [switch] $BuildOnly
)

$ToolName = 'run-desktop'
. (Join-Path $PSScriptRoot 'windows-build-environment.ps1')

Initialize-WindowsBuildEnvironment
Build-DesktopFrontend -Skip:$SkipFrontend

# --- Host ------------------------------------------------------------------------------------

Step "Building the desktop host (target directory $env:CARGO_TARGET_DIR)"
Push-Location $Repo
try {
    Invoke-Checked 'cargo build' { cargo build -p peer-spec-desktop --features tauri/custom-protocol }
    # The core runs the containment probe from beside the application executable (T1.24).
    Invoke-Checked 'cargo build (probe)' { cargo build -p peer-spec-probe }
} finally {
    Pop-Location
}
$exe = Join-Path $env:CARGO_TARGET_DIR 'debug\peer-spec-desktop.exe'
if (-not (Test-Path $exe)) { Fail "The build did not produce $exe." }
$probe = Join-Path $env:CARGO_TARGET_DIR 'debug\peer-spec-probe.exe'
if (-not (Test-Path $probe)) { Fail "The build did not produce $probe." }
Write-Host "Built $exe"
if ($BuildOnly) { return }

# --- Launch ----------------------------------------------------------------------------------

if (-not $DataDirectory) { $DataDirectory = Join-Path $env:LOCALAPPDATA 'peerspec-demo-data' }
$DataDirectory = [System.IO.Path]::GetFullPath($DataDirectory, (Get-Location).Path)
New-Item -ItemType Directory -Force -Path $DataDirectory | Out-Null
Step "Launching with data directory $DataDirectory"
Start-Process -FilePath $exe -ArgumentList '--data-directory', "`"$DataDirectory`"" -WorkingDirectory (Split-Path $exe)
