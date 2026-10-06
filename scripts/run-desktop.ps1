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

$ErrorActionPreference = 'Stop'
$Repo = Split-Path -Parent $PSScriptRoot
$Target = 'x86_64-pc-windows-msvc'
$CefDir = Join-Path $env:LOCALAPPDATA 'peerspec-cef'
$SqliteDir = Join-Path $env:LOCALAPPDATA 'peerspec-sqlite'
# Short on purpose: the CEF wrapper build fails when its object or PDB paths pass 260 characters.
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'peerspec-target'

function Step([string] $Message) { Write-Host "==> $Message" -ForegroundColor Cyan }
function Fail([string] $Message) { throw "run-desktop: $Message" }

function Invoke-Checked([string] $Description, [scriptblock] $Command) {
    & $Command
    if ($LASTEXITCODE -ne 0) { Fail "$Description failed (exit code $LASTEXITCODE)." }
}

# Applies the `$env:NAME = 'value'` lines that cef_fetch.py and sqlite-build print.
function Import-PrintedEnvironment([string[]] $Lines) {
    foreach ($line in $Lines) {
        if ($line -notmatch '^\s*\$env:[A-Za-z0-9_]+\s*=') { Fail "unexpected tool output: $line" }
        Invoke-Expression $line
    }
}

function Find-VisualStudioFile([string] $InstallPath, [string] $Name) {
    Get-ChildItem -Path (Join-Path $InstallPath 'Common7\IDE\CommonExtensions\Microsoft\CMake') `
        -Recurse -Filter $Name -ErrorAction SilentlyContinue | Select-Object -First 1
}

# --- Prerequisites ---------------------------------------------------------------------------

Step 'Checking prerequisites'
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
$env:PATH = "$cargoBin;$env:PATH"
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Fail 'cargo was not found. Install Rust with rustup (https://rustup.rs); rust-toolchain.toml selects the version.'
}
if (-not (Get-Command node -ErrorAction SilentlyContinue) -or -not (Get-Command npm -ErrorAction SilentlyContinue)) {
    Fail 'Node.js and npm were not found on PATH. Install Node.js (LTS).'
}
$python = Get-Command python -ErrorAction SilentlyContinue
if (-not $python) { Fail 'Python 3.11.4 or later was not found on PATH.' }
$pythonVersion = [version] ((& python -c 'import sys; print("%d.%d.%d" % sys.version_info[:3])').Trim())
if ($pythonVersion -lt [version] '3.11.4') {
    Fail "Python 3.11.4 or later is required (found $pythonVersion)."
}

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (-not (Test-Path $vswhere)) {
    Fail 'vswhere.exe was not found. Install Visual Studio Build Tools with the "Desktop development with C++" workload.'
}
$vsPath = (& $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath) | Select-Object -First 1
if (-not $vsPath) {
    Fail 'No Visual Studio installation with the MSVC x64 tools was found. Add the "Desktop development with C++" workload to Visual Studio Build Tools.'
}
$vcvars = Join-Path $vsPath 'VC\Auxiliary\Build\vcvars64.bat'
if (-not (Test-Path $vcvars)) { Fail "vcvars64.bat was not found under $vsPath." }
$cmake = Find-VisualStudioFile $vsPath 'cmake.exe'
$ninja = Find-VisualStudioFile $vsPath 'ninja.exe'
if (-not $cmake -or -not $ninja) {
    Fail 'The Visual Studio CMake tools (cmake.exe, ninja.exe) were not found. Add the "C++ CMake tools for Windows" component.'
}

# --- Build environment -----------------------------------------------------------------------

Step "Loading the MSVC x64 environment from $vsPath"
$vcvarsOutput = & cmd.exe /d /c "`"$vcvars`" >nul && set"
if ($LASTEXITCODE -ne 0) { Fail 'vcvars64.bat failed.' }
foreach ($line in $vcvarsOutput) {
    if ($line -match '^([^=]+)=(.*)$') { Set-Item -Path "Env:$($Matches[1])" -Value $Matches[2] }
}
$env:PATH = "$cargoBin;$($cmake.DirectoryName);$($ninja.DirectoryName);$env:PATH"

# --- CEF and SQLite (reused when they still verify) ------------------------------------------

$cefFetch = Join-Path $Repo 'tools\cef-fetch\cef_fetch.py'
Step "Verifying CEF in $CefDir"
$cefEnvironment = & python $cefFetch verify --out $CefDir --format powershell
if ($LASTEXITCODE -ne 0) {
    Step 'Preparing CEF (downloads the pinned archive and verifies it)'
    $cefEnvironment = & python $cefFetch prepare --out $CefDir --format powershell
    if ($LASTEXITCODE -ne 0) { Fail 'cef_fetch.py prepare failed.' }
}
Import-PrintedEnvironment $cefEnvironment

$sqliteManifest = Join-Path $Repo 'tools\sqlite-build\Cargo.toml'
function Invoke-SqliteBuildTool([string] $Command) {
    & cargo run -q --release --locked --manifest-path $sqliteManifest -- $Command `
        --target $Target --out $SqliteDir --format powershell
}
Step "Verifying the reviewed SQLite in $SqliteDir"
$sqliteEnvironment = Invoke-SqliteBuildTool 'env' 2>$null
if ($LASTEXITCODE -ne 0) {
    Step 'Building the reviewed SQLite'
    $sqliteEnvironment = Invoke-SqliteBuildTool 'build'
    if ($LASTEXITCODE -ne 0) { Fail 'sqlite-build build failed.' }
}
Import-PrintedEnvironment $sqliteEnvironment

# --- Frontend --------------------------------------------------------------------------------

if ($SkipFrontend) {
    if (-not (Test-Path (Join-Path $Repo 'desktop\dist\index.html'))) {
        Fail 'desktop\dist is missing; run without -SkipFrontend once.'
    }
} else {
    Step 'Building the frontend'
    Push-Location (Join-Path $Repo 'desktop')
    try {
        Invoke-Checked 'npm ci' { npm ci --ignore-scripts }
        Invoke-Checked 'npm run build' { npm run build }
    } finally {
        Pop-Location
    }
}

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
