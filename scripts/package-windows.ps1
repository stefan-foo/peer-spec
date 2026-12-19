#Requires -Version 7
<#
.SYNOPSIS
    Builds the per-user Windows installer of PeerSpec for internal or public use.

.DESCRIPTION
    Prepares the pinned CEF distribution and the reviewed SQLite like run-desktop.ps1, builds the
    frontend, writes the release inventory (third-party notices and SBOM, T5.1) for
    x86_64-pc-windows-msvc, builds the release probe helper and runs `tauri build --bundles nsis`
    with the Windows packaging configuration (crates\peer-spec-desktop\tauri.package-windows.conf.json).
    The installer installs per user without administrator rights, does not bundle or download
    WebView2 (the app runs on CEF, D29), and carries the CEF runtime, the probe helper, the product
    license, third-party notices and SBOM. Internal builds are marked unsigned. Public builds require signing.

    Tauri downloads its pinned NSIS build and plugins into %LOCALAPPDATA%\tauri on the first build
    (recorded in supply-chain/approvals.toml). Everything else runs offline from the locks.

    If EULA.txt exists in the repository root it becomes the installer's license page and is
    installed with the application; without it the installer has no license page and the script
    says so. The script changes no system settings.

    When the updater key is available (TAURI_SIGNING_PRIVATE_KEY, or
    %USERPROFILE%\.peerspec-release\updater.key), the script also writes the update feed for the
    build's version to <output>\update-feed: the installer, its signature and latest.json
    (REQ-261.3, scripts\update-feed.py). Without the key it warns and builds only the installer.

    Public packaging requires all three public parameters below and the updater key that matches
    the app's pinned public key. It writes the verified feed to <output>\public-update-feed\<version>.
    A successfully prepared version must be moved aside before packaging the same version again.

.PARAMETER SkipFrontend
    Reuse desktop\dist instead of running npm ci and npm run build.

.PARAMETER UpdateBaseUrl
    Internal feed folder URL. Default: the directory of the first
    plugins.updater.endpoints entry in tauri.conf.json, else http://127.0.0.1:8787/ (local testing only).

.PARAMETER UpdateNotes
    Release notes that latest.json carries.

.PARAMETER PublicSiteUrl
    HTTPS origin of the public download site, for example https://downloads.example.com.
    The packaged app checks <origin>/releases/latest.json.

.PARAMETER CertificateThumbprint
    The 40 hexadecimal digits of the code-signing certificate's SHA-1 thumbprint.

.PARAMETER TimestampUrl
    HTTP or HTTPS URL of the code-signing provider's RFC 3161 timestamp server.
#>
[CmdletBinding()]
param(
    [switch] $SkipFrontend,
    [string] $UpdateBaseUrl,
    [string] $UpdateNotes,
    [string] $PublicSiteUrl,
    [string] $CertificateThumbprint,
    [string] $TimestampUrl
)

$ToolName = 'package-windows'
. (Join-Path $PSScriptRoot 'windows-build-environment.ps1')

$OutputDir = Join-Path $Repo ".build\release\$Target"
$StageDir = Join-Path $OutputDir 'stage'
$HostDir = Join-Path $Repo 'crates\peer-spec-desktop'
$Eula = Join-Path $Repo 'EULA.txt'
$updaterKey = Join-Path $HOME '.peerspec-release\updater.key'

function Read-AppVersion {
    $cargoManifest = Get-Content (Join-Path $HostDir 'Cargo.toml') -Raw
    if ($cargoManifest -notmatch '(?ms)^\[package\][^\[]*?^version\s*=\s*"([^"]+)"') {
        Fail 'The [package] version was not found in crates\peer-spec-desktop\Cargo.toml.'
    }
    return $Matches[1]
}

function Assert-TrustedPublicInstaller([string] $Path, [string] $Thumbprint) {
    $authenticode = Get-AuthenticodeSignature -LiteralPath $Path
    if ($authenticode.Status -ne 'Valid' -or $authenticode.SignatureType -ne 'Authenticode') {
        Fail "The public installer must have a trusted Authenticode signature (status: $($authenticode.Status))."
    }
    if ($authenticode.SignerCertificate.Thumbprint -ne $Thumbprint) {
        Fail 'The public installer signer does not match -CertificateThumbprint.'
    }
    if (-not $authenticode.TimeStamperCertificate) {
        Fail 'The public installer Authenticode signature has no verified timestamp.'
    }
}

$publicRelease = $PSBoundParameters.ContainsKey('PublicSiteUrl') -or
    $PSBoundParameters.ContainsKey('CertificateThumbprint') -or $PSBoundParameters.ContainsKey('TimestampUrl')
if ($publicRelease) {
    if (-not $PublicSiteUrl -or -not $CertificateThumbprint -or -not $TimestampUrl) {
        Fail 'Public packaging requires -PublicSiteUrl, -CertificateThumbprint and -TimestampUrl.'
    }
    if ($PSBoundParameters.ContainsKey('UpdateBaseUrl')) {
        Fail '-UpdateBaseUrl is for internal builds. Public packaging derives asset URLs from -PublicSiteUrl.'
    }

    $siteUri = $null
    if ($PublicSiteUrl -cnotmatch '\Ahttps://[^/?#@\\\s]+/?\z' -or
        -not [uri]::TryCreate($PublicSiteUrl, [UriKind]::Absolute, [ref] $siteUri) -or
        -not $siteUri.IsWellFormedOriginalString() -or -not $siteUri.Host) {
        Fail '-PublicSiteUrl must be an HTTPS origin with no credentials, path, query or fragment.'
    }
    $PublicSiteUrl = $PublicSiteUrl.TrimEnd('/')

    if ($CertificateThumbprint -notmatch '\A[0-9a-f]{40}\z') {
        Fail '-CertificateThumbprint must be a SHA-1 certificate thumbprint of 40 hexadecimal digits.'
    }
    $timestampUri = $null
    if (-not [uri]::TryCreate($TimestampUrl, [UriKind]::Absolute, [ref] $timestampUri) -or
        -not $timestampUri.IsWellFormedOriginalString() -or $timestampUri.Scheme -notin 'http', 'https' -or
        -not $timestampUri.Host -or $timestampUri.UserInfo -or $timestampUri.Fragment) {
        Fail '-TimestampUrl must be an HTTP or HTTPS RFC 3161 server URL with no credentials or fragment.'
    }
    if (-not $env:TAURI_SIGNING_PRIVATE_KEY -and -not (Test-Path -LiteralPath $updaterKey -PathType Leaf)) {
        Fail 'Public packaging requires the pinned updater signing key. See docs/features/installation-and-upgrade.md.'
    }

    $appVersion = Read-AppVersion
    if ($appVersion -notmatch '\A(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}\z') {
        Fail 'Public packaging requires a stable major.minor.patch version.'
    }
    $publicFeedRoot = Join-Path $OutputDir 'public-update-feed'
    $feedDir = Join-Path $publicFeedRoot $appVersion
    if (Test-Path -LiteralPath $feedDir) {
        Fail "Public feed already prepared at $feedDir. Move it aside before rebuilding this version."
    }
}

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
if ($publicRelease) {
    $publicConfig = @{
        version = $appVersion
        bundle = @{ windows = @{
            certificateThumbprint = $CertificateThumbprint
            digestAlgorithm = 'sha256'
            timestampUrl = $TimestampUrl
            tsp = $true
        } }
        plugins = @{ updater = @{ endpoints = @("$PublicSiteUrl/releases/latest.json") } }
    }
    $publicConfigPath = Join-Path $StageDir 'tauri.public-windows.conf.json'
    $publicConfig | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $publicConfigPath -Encoding utf8
    $configs += @('--config', $publicConfigPath)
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

$installers = @(Get-ChildItem $bundleDir -Filter '*-setup.exe' -File)
if ($installers.Count -eq 0) { Fail "The build did not produce an installer in $bundleDir." }
if ($publicRelease) {
    if ($installers.Count -ne 1) { Fail "Expected one public installer in $bundleDir." }
    $installer = $installers[0]
} else {
    $installer = $installers | Sort-Object LastWriteTime -Descending | Select-Object -First 1
    # Unsigned internal builds are labelled in the file name (REQ-058.2).
    $labelled = $installer.Name -replace '-setup\.exe$', '-unsigned-internal-setup.exe'
    $installer = Move-Item -Force -Path $installer.FullName -Destination (Join-Path $bundleDir $labelled) -PassThru
    Write-Host ("Installer: {0} ({1:N1} MB, unsigned internal build)" -f $installer.FullName, ($installer.Length / 1MB))
}

# --- Update feed (REQ-261.3) -------------------------------------------------------------------

if ($publicRelease) {
    $UpdateBaseUrl = "$PublicSiteUrl/releases/$appVersion"
    $feedOutput = Join-Path $StageDir "public-update-feed-$([guid]::NewGuid())"
} else {
    if (-not $env:TAURI_SIGNING_PRIVATE_KEY -and -not (Test-Path $updaterKey)) {
        Write-Warning "No updater key (TAURI_SIGNING_PRIVATE_KEY or $updaterKey): the update feed was skipped. See docs/features/installation-and-upgrade.md."
        return
    }
    $appVersion = Read-AppVersion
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
    $feedOutput = $feedDir
}

Push-Location $Repo
try {
    if ($publicRelease) {
        New-Item -ItemType Directory -Path $feedOutput | Out-Null
        # Verify the exact bytes that the updater signs and that promotion makes available.
        $installer = Copy-Item -LiteralPath $installer.FullName -Destination $feedOutput -PassThru
        Assert-TrustedPublicInstaller $installer.FullName $CertificateThumbprint
    }

    Step "Writing the update feed for version $appVersion to $feedDir"
    $feedArguments = @('feed', '--installer', $installer.FullName, '--version', $appVersion, '--out', $feedOutput, '--base-url', $UpdateBaseUrl)
    if ($publicRelease) { $feedArguments += '--require-pinned-key' }
    if ($UpdateNotes) { $feedArguments += @('--notes', $UpdateNotes) }
    $feedMessages = Invoke-Checked 'update-feed' { python scripts/update-feed.py @feedArguments }
    if ($publicRelease) {
        Invoke-Checked 'verify public update signature' {
            python scripts/update-feed.py verify --file $installer.FullName --signature "$($installer.FullName).sig" --version $appVersion
        }
        New-Item -ItemType Directory -Force -Path $publicFeedRoot | Out-Null
        # Promote the complete staged directory without replacing an existing candidate.
        [System.IO.Directory]::Move($feedOutput, $feedDir)
        Write-Host ("Installer: {0} (signed and timestamped)" -f (Join-Path $feedDir $installer.Name))
    } else {
        $feedMessages
    }
} finally {
    Pop-Location
    if ($publicRelease -and (Test-Path -LiteralPath $feedOutput)) {
        Get-ChildItem -LiteralPath $feedOutput -File | Remove-Item -Force
        Remove-Item -LiteralPath $feedOutput
    }
}
Write-Host "Update feed: $feedDir"
Write-Host ("Manifest:    {0}" -f (Join-Path $feedDir 'latest.json'))
