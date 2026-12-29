#Requires -Version 7
<#
.SYNOPSIS
    Reinstalls a verified PeerSpec installer without taking mouse or keyboard focus.
.DESCRIPTION
    Requires an existing installation and an installer whose source and checksum the caller
    has already verified. Backs up and verifies the program files, uses NSIS silent mode,
    then compares installed files with the installer. Extensions are opt-in and use the core's
    headless installer, never direct registry edits. PeerSpec must already be closed safely.
    Does not build, download, force-close applications, or launch PeerSpec.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Installer,
    [Parameter(Mandatory)] [string] $InstallerSha256,
    [Parameter(Mandatory)] [string] $InstallDirectory,
    [string] $DataDirectory,
    [string[]] $PluginPackage = @(),
    [string[]] $PluginSha256 = @(),
    [string] $ExtensionInstaller
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot

function Absolute-Path([string] $Value, [string] $Label) {
    if (-not [IO.Path]::IsPathFullyQualified($Value) -or $Value -match '["\r\n]') {
        throw "$Label must be an absolute path without quotes or line breaks."
    }
    [IO.Path]::GetFullPath($Value)
}

function Assert-Checksum([string] $Path, [string] $Expected) {
    if ($Expected -cnotmatch '^[0-9a-f]{64}$') { throw 'Expected SHA-256 must be lowercase hexadecimal.' }
    if ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() -cne $Expected) {
        throw "Checksum mismatch: $Path"
    }
}

function Assert-SameFiles([string] $Source, [string] $Destination) {
    foreach ($file in Get-ChildItem -LiteralPath $Source -File -Recurse) {
        $relative = [IO.Path]::GetRelativePath($Source, $file.FullName)
        Assert-Checksum (Join-Path $Destination $relative) (Get-FileHash -LiteralPath $file.FullName).Hash.ToLowerInvariant()
    }
}

function Assert-Idle {
    if (Get-Process -Name 'peer-spec-desktop' -ErrorAction SilentlyContinue) {
        throw 'PeerSpec is running. Quit it normally after saving work, then rerun this command.'
    }
    if (Get-Process | Where-Object { $_.ProcessName -match '^Peer ?Spec_.*setup' }) {
        throw 'A PeerSpec installer is already running. Finish it before starting a background install.'
    }
}

$Installer = Absolute-Path $Installer 'Installer'
$InstallDirectory = Absolute-Path $InstallDirectory 'InstallDirectory'
Assert-Checksum $Installer $InstallerSha256
if (-not (Test-Path -LiteralPath (Join-Path $InstallDirectory 'peer-spec-desktop.exe') -PathType Leaf)) {
    throw 'The destination is not an existing PeerSpec installation.'
}
if ($PluginPackage.Count -ne $PluginSha256.Count) { throw 'Each extension package needs one matching SHA-256.' }
if ($PluginPackage.Count -gt 0) {
    $DataDirectory = Absolute-Path $DataDirectory 'DataDirectory'
    $ExtensionInstaller = Absolute-Path $ExtensionInstaller 'ExtensionInstaller'
    if (-not (Test-Path -LiteralPath $ExtensionInstaller -PathType Leaf)) { throw 'Build the extension installer first.' }
    if (-not (Test-Path -LiteralPath (Join-Path $DataDirectory 'workbench.sqlite') -PathType Leaf)) {
        throw 'The extension data directory must contain an existing workbench.sqlite.'
    }
    for ($index = 0; $index -lt $PluginPackage.Count; $index++) {
        $PluginPackage[$index] = Absolute-Path $PluginPackage[$index] 'PluginPackage'
        Assert-Checksum $PluginPackage[$index] $PluginSha256[$index]
    }
}

# Never hand an active application to NSIS's close-process flow, including another installation.
Assert-Idle

$sevenZip = (Get-Command 7z -ErrorAction Stop).Source
$archive = & $sevenZip l -ba $Installer
if ($LASTEXITCODE -ne 0) { throw 'Could not inspect the installer archive.' }
$listing = $archive -join "`n"
foreach ($required in @('peer-spec-desktop.exe', 'peer-spec-probe.exe', 'libcef.dll', 'THIRD_PARTY_NOTICES', 'sbom.cdx.json')) {
    if (-not $listing.Contains($required)) { throw "Installer is missing $required." }
}
if ($listing -match '(?i)webview2') { throw 'Installer unexpectedly contains WebView2.' }

$backup = Join-Path $repo ('.build/application-backups/install-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Path $backup | Out-Null
$expected = Join-Path $backup 'installer-files'
& $sevenZip x -y "-o$expected" $Installer 'peer-spec-desktop.exe' 'peer-spec-probe.exe' 'libcef.dll' 'THIRD_PARTY_NOTICES/*' | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'Could not extract installer verification files.' }
foreach ($required in @('peer-spec-desktop.exe', 'peer-spec-probe.exe', 'libcef.dll', 'THIRD_PARTY_NOTICES/sbom.cdx.json')) {
    if (-not (Test-Path -LiteralPath (Join-Path $expected $required) -PathType Leaf)) { throw "Could not extract $required." }
}
Copy-Item -LiteralPath $InstallDirectory -Destination (Join-Path $backup 'program') -Recurse
Assert-SameFiles $InstallDirectory (Join-Path $backup 'program')

if ($PluginPackage.Count -gt 0) {
    $extensions = Join-Path $backup 'extensions'
    New-Item -ItemType Directory -Path $extensions | Out-Null
    foreach ($name in @('plugins', 'plugins.json', 'plugin-preferences.json', 'plugin-data')) {
        $source = Join-Path $DataDirectory $name
        if (Test-Path -LiteralPath $source) {
            Copy-Item -LiteralPath $source -Destination $extensions -Recurse
            $copy = Join-Path $extensions $name
            if (Test-Path -LiteralPath $source -PathType Container) {
                Assert-SameFiles $source $copy
            } else {
                Assert-Checksum $copy (Get-FileHash -LiteralPath $source).Hash.ToLowerInvariant()
            }
        }
    }
    # Normal core opening can migrate or recover state. Preserve a consistent database beforehand.
    @'
import sqlite3, sys
from pathlib import Path
source, target = map(Path, sys.argv[1:])
with sqlite3.connect(source.as_uri() + '?mode=ro', uri=True) as src:
    with sqlite3.connect(target) as dst:
        src.backup(dst)
        if dst.execute('PRAGMA integrity_check').fetchone()[0] != 'ok':
            raise RuntimeError('Database backup failed its integrity check')
'@ | python - (Join-Path $DataDirectory 'workbench.sqlite') (Join-Path $backup 'workbench.sqlite')
    if ($LASTEXITCODE -ne 0) { throw 'Database backup failed; installation has not started.' }
}

# NSIS requires /D last and unquoted, even for a path with spaces. No shell interprets this string.
# No /R: relaunching would take focus and open data while the user is working elsewhere.
Assert-Checksum $Installer $InstallerSha256
# Backup/extraction can take time; the earlier idle observation no longer establishes this.
Assert-Idle
$process = Start-Process -FilePath $Installer -ArgumentList "/S /UPDATE /NS /D=$InstallDirectory" -WindowStyle Hidden -Wait -PassThru
if ($process.ExitCode -ne 0) { throw "NSIS exited with $($process.ExitCode). Backup: $backup" }
Assert-SameFiles $expected $InstallDirectory

$installedPlugins = @()
if ($PluginPackage.Count -gt 0) {
    $arguments = @('--data-directory', $DataDirectory)
    for ($index = 0; $index -lt $PluginPackage.Count; $index++) {
        $arguments += @('--package', $PluginPackage[$index], $PluginSha256[$index])
    }
    $result = & $ExtensionInstaller @arguments
    if ($LASTEXITCODE -ne 0) { throw "Extension installation failed. Program upgrade is complete; backup: $backup" }
    $installedPlugins = @((($result -join "`n") | ConvertFrom-Json))
}
$receipt = [ordered]@{
    installer = $Installer
    installerSha256 = $InstallerSha256
    destination = $InstallDirectory
    backup = $backup
    plugins = $installedPlugins
    launched = $false
}
$receipt | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $backup 'receipt.json')
$receipt | ConvertTo-Json -Depth 8
