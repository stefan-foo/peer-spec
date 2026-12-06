#Requires -Version 7
<#
.SYNOPSIS
    Builds the unsigned per-user Windows installer of Peer Spec (SPEC-008 T5.2).

.DESCRIPTION
    Prepares the pinned CEF distribution and the reviewed SQLite like run-desktop.ps1, builds the
    frontend, writes the release inventory (third-party notices and SBOM, T5.1) for
    x86_64-pc-windows-msvc, builds the release probe helper and runs `tauri build --bundles nsis`
    with the Windows packaging configuration (crates\peer-spec-desktop\tauri.package-windows.conf.json).
    The installer installs per user without administrator rights, does not bundle or download
    WebView2 (the app runs on CEF, D29), and carries the CEF runtime, the probe helper, the product
    license, third-party notices and SBOM. It is named as an unsigned internal build (signing is T5.3).

    Tauri downloads its pinned NSIS build and plugins into %LOCALAPPDATA%\tauri on the first build
    (recorded in supply-chain/approvals.toml). Everything else runs offline from the locks.

    If EULA.txt exists in the repository root it becomes the installer's license page and is
    installed with the application; without it the installer has no license page and the script
    says so. The script changes no system settings.

    When the updater key is available (TAURI_SIGNING_PRIVATE_KEY, or
    %USERPROFILE%\.peerspec-release\updater.key), the script also writes the update feed for the
    build's version to <output>\update-feed: the installer, its signature and latest.json
    (REQ-261.3, scripts\update-feed.py). Without the key it warns and builds only the installer.

.PARAMETER SkipFrontend
    Reuse desktop\dist instead of running npm ci and npm run build.

.PARAMETER UpdateBaseUrl
    URL of the folder that will serve the update feed. Default: the directory of the first
    plugins.updater.endpoints entry in tauri.conf.json, else http://127.0.0.1:8787/ (local testing only).

.PARAMETER UpdateNotes
    Release notes that latest.json carries.
#>
[CmdletBinding()]
param(
    [switch] $SkipFrontend,
    [string] $UpdateBaseUrl,
    [string] $UpdateNotes
)

$ToolName = 'package-windows'
. (Join-Path $PSScriptRoot 'windows-build-environment.ps1')

$OutputDir = Join-Path $Repo ".build\release\$Target"
$StageDir = Join-Path $OutputDir 'stage'
$HostDir = Join-Path $Repo 'crates\peer-spec-desktop'
$Eula = Join-Path $Repo 'EULA.txt'

Initialize-WindowsBuildEnvironment
Build-DesktopFrontend -Skip:$SkipFrontend

# --- Notices and SBOM (T5.1) -----------------------------------------------------------------

$cefRecord = Get-Content (Join-Path $Repo 'tools\cef-fetch\cef-archives.json') -Raw | ConvertFrom-Json
$cefTree = Join-Path $CefDir (Join-Path ($cefRecord.cef_version -split '\+')[0] $cefRecord.archives.$Target.directory)
Step "Writing notices and SBOM to $OutputDir"
Push-Location $Repo
try {
    Invoke-Checked 'release-inventory' {
        python scripts/release-inventory.py all --target $Target --out $OutputDir --cef-dir $cefTree
    }

    # --- Probe helper ------------------------------------------------------------------------

    Step "Building the release probe helper (target directory $env:CARGO_TARGET_DIR)"
    Invoke-Checked 'cargo build (probe)' { cargo build --release --locked -p peer-spec-probe }
} finally {
    Pop-Location
}
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
Copy-Item -Force (Join-Path $env:CARGO_TARGET_DIR 'release\peer-spec-probe.exe') $StageDir
foreach ($notice in 'LICENSE', 'THIRD_PARTY_NOTICES.txt', 'RUST_NOTICES.txt', 'sbom.cdx.json', 'cef\CREDITS.html') {
    if (-not (Test-Path (Join-Path $OutputDir $notice))) { Fail "release-inventory did not write $notice." }
}

# --- Installer -------------------------------------------------------------------------------

$tauriCli = Join-Path $Repo 'desktop\node_modules\@tauri-apps\cli\tauri.js'
if (-not (Test-Path $tauriCli)) { Fail 'The Tauri CLI is missing; run without -SkipFrontend once (npm ci).' }
$configs = @('--config', 'tauri.package-windows.conf.json')
if (Test-Path $Eula) {
    $configs += @('--config', 'tauri.eula-windows.conf.json')
} else {
    Write-Warning 'EULA.txt is missing from the repository root: the installer has no license page. To include one, add the file and run this script again.'
}

$bundleDir = Join-Path $env:CARGO_TARGET_DIR 'release\bundle\nsis'
if (Test-Path $bundleDir) { Get-ChildItem $bundleDir -Filter '*-setup.exe' | Remove-Item -Force }

Step 'Building the NSIS installer (downloads the pinned NSIS on the first run)'
Push-Location $HostDir
try {
    Invoke-Checked 'tauri build' { node $tauriCli build --bundles nsis --ci @configs }
} finally {
    Pop-Location
}

$installer = Get-ChildItem $bundleDir -Filter '*-setup.exe' | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $installer) { Fail "The build did not produce an installer in $bundleDir." }
# Unsigned internal builds are labelled in the file name (REQ-058.2); T5.3 signs release builds.
$labelled = $installer.Name -replace '-setup\.exe$', '-unsigned-internal-setup.exe'
$installer = Move-Item -Force -Path $installer.FullName -Destination (Join-Path $bundleDir $labelled) -PassThru
Write-Host ("Installer: {0} ({1:N1} MB, unsigned internal build)" -f $installer.FullName, ($installer.Length / 1MB))

# --- Update feed (REQ-261.3) -------------------------------------------------------------------

$updaterKey = Join-Path $HOME '.peerspec-release\updater.key'
if (-not $env:TAURI_SIGNING_PRIVATE_KEY -and -not (Test-Path $updaterKey)) {
    Write-Warning "No updater key (TAURI_SIGNING_PRIVATE_KEY or $updaterKey): the update feed was skipped. See docs/features/installation-and-upgrade.md."
    return
}

$cargoManifest = Get-Content (Join-Path $HostDir 'Cargo.toml') -Raw
if ($cargoManifest -notmatch '(?ms)^\[package\][^\[]*?^version\s*=\s*"([^"]+)"') {
    Fail 'The [package] version was not found in crates\peer-spec-desktop\Cargo.toml.'
}
$appVersion = $Matches[1]

if (-not $UpdateBaseUrl) {
    $endpoints = (Get-Content (Join-Path $HostDir 'tauri.conf.json') -Raw | ConvertFrom-Json).plugins.updater.endpoints
    if ($endpoints -and $endpoints.Count -gt 0) {
        $UpdateBaseUrl = $endpoints[0] -replace '[^/]*$', ''
    } else {
        $UpdateBaseUrl = 'http://127.0.0.1:8787/'
        Write-Warning "No update feed URL is pinned (plugins.updater.endpoints is empty): the feed uses $UpdateBaseUrl and is for local testing only."
    }
}

$feedDir = Join-Path $OutputDir 'update-feed'
Step "Writing the update feed for version $appVersion to $feedDir"
$feedArguments = @('feed', '--installer', $installer.FullName, '--version', $appVersion, '--out', $feedDir, '--base-url', $UpdateBaseUrl)
if ($UpdateNotes) { $feedArguments += @('--notes', $UpdateNotes) }
Push-Location $Repo
try {
    Invoke-Checked 'update-feed' { python scripts/update-feed.py @feedArguments }
} finally {
    Pop-Location
}
Write-Host "Update feed: $feedDir"
Write-Host ("Manifest:    {0}" -f (Join-Path $feedDir 'latest.json'))
