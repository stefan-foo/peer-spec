# Windows

Read `scripts/install-windows.ps1`, `scripts/package-windows.ps1`,
`crates/peer-spec-desktop/tauri.package-windows.conf.json`, and the Windows installation guide.

## Prepare once

Discover the actual destination and launch arguments from the existing shortcut, executable or
per-user uninstall registration. Preserve the data-directory choice from arguments or `PEERSPEC_HOME`.
Do not infer the installation destination from a sandbox-redirected `LOCALAPPDATA` value.

Use a current verified NSIS artifact, or build once with `pwsh scripts/package-windows.ps1`.
`-SkipFrontend` is only for a frontend already known current. Do not substitute a debug executable.
Record the successful source/build evidence and artifact SHA-256 so later reinstalls can reuse it.
Approved pinned inputs may be fetched by the script; add no dependencies.

Before the first use of a new build, run `python scripts/test-dependency-gate.py` and inspect it with
`7z l <installer>`: app, probe, CEF and third-party notices must be present, WebView2 absent. Verify
the generated updater signature when available. Reuse this evidence for unchanged bytes rather
than repeating the checks. Do not install inspection tools without approval.

## Background reinstall (default)

Peer Spec and any existing installer must be closed. Do not reopen Peer Spec until replacement ends;
NSIS itself can close a process started during installation. Other applications can remain in use.
Never force-close active work, use the uninstaller, or choose data deletion.

Run from the repository, with the existing destination and the checksum of the verified artifact:

```powershell
pwsh scripts/install-windows.ps1 -Installer $verifiedInstaller -InstallerSha256 $verifiedSha256 -InstallDirectory $existingInstallDirectory
```

The script backs up and verifies the program files, uses NSIS `/S /UPDATE /NS` with the existing
directory, verifies installed files against the packaged files, and writes a JSON receipt in the
backup directory. Do not compare with the raw Cargo executable: Tauri patches the packaged copy.
It does not launch the app or take mouse/keyboard focus. Preserve any previous shortcut arguments.

## Plugins (only when requested)

Obtain the requested extension package from its publisher.

Build the headless tool with the existing environment and shared target directory:

```powershell
$ToolName = 'build-extension-installer'
. ./scripts/windows-build-environment.ps1
Initialize-WindowsBuildEnvironment
cargo build --release --locked -p peer-spec-core --features specta --bin peer-spec-install-extensions
```

The result is `$env:CARGO_TARGET_DIR/release/peer-spec-install-extensions.exe`. `specta` matches
the desktop core's feature set so its compilation can be reused. It introduces no dependency.

Add `-DataDirectory`, matching `-PluginPackage` and `-PluginSha256` arrays, and `-ExtensionInstaller`
to `install-windows.ps1`. Supply only packages explicitly requested and approved by the user,
with checksums from the verified build; a checksum alone does not establish publisher trust.
The script backs up extension state and the database. The core validates all packages first and
installs them under its exclusive data-directory lock. A new usable plugin starts enabled;
replacements preserve disabled preferences. Check each returned `problem` and `enabled` value.

When the app was already replaced, keep the existing verified backup and invoke only the tool:

```powershell
& $extensionInstaller --data-directory $existingDataDirectory --package $approvedPackage $approvedSha256
```

Repeat `--package <path> <sha256>` for more packages. Preserve a database/extension backup first.
The normal workbench startup can perform recovery and schema upgrades. An in-use directory is
refused; do not work around it, alter the registry manually, or expose a debug port.

## Finish

Report receipt, artifact, destination, backup and plugin state. Default to leaving the app closed
while the user works. Verify startup from the installed location with the original launch choices
when requested or when the user resumes a paused UI check; report it as unverified otherwise.
Do not claim an extension viewer works solely from a successful package install.
