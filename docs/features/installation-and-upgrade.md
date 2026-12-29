# Installation and upgrade

How the desktop app is installed, updated and removed. This section covers the Windows installer and updater; the Linux `.deb` and the macOS `.dmg` are not built yet (SPEC-008 T5.2).

## Tauri app on macOS (local development)

On an Apple Silicon Mac with macOS 14+, Rust 1.98.1, Python 3.11+, Command Line Tools, npm and Node.js 22.13+, 24.x or 26+, run:

```sh
./scripts/run-desktop.sh
```

`CARGO_BIN` and `NODE_BIN` can select already-installed executables when they are not on PATH. The script installs locked frontend packages with lifecycle scripts disabled and builds Rust offline. Review the dependency audits ([2026-10-13](../../supply-chain/reviews/2026-10-13-tauri-macos.md), [2026-11-03](../../supply-chain/reviews/2026-11-03-dependency-security.md)) again before accepting changed dependency pins.

The script produces `.build/cargo-desktop-macos/aarch64-apple-darwin/debug/bundle/macos/PeerSpec.app`, an ad-hoc signed development bundle using system WebKit, the bundled containment probe and reviewed SQLite. It does not build the Swift app or generate UniFFI bindings. Its bundle identifier is `local.peerspec.tauri`, separate from the native app. This is a debug app, not a notarized distribution or DMG.

Launches use `~/.peerspec` by default, or `PEERSPEC_HOME` when set. `--data-directory PATH` chooses another directory; `--build-only` builds without launching, and `--skip-frontend` reuses an existing `desktop/dist`. Use disposable data for smoke tests: the current core can upgrade an existing database.

Focused validation: `./scripts/run-desktop.sh --build-only`; `./scripts/test-core.sh -p peer-spec-desktop --features tauri/custom-protocol app_windows::tests`; `./scripts/test-core.sh -p peer-spec-desktop --features tauri/custom-protocol content::`. In the real bundle, open the untrusted project under `scripts/e2e/fixtures/reading-project`, inspect the Design document and Mermaid diagram, switch Read/Source, search with Cmd+F, open settings with Cmd+, and quit/reopen with the same disposable data.

## Choose a Windows data folder

For everyday use, install [PeerSpec for Windows](https://github.com/stefan-foo/peer-spec/releases/tag/v0.0.2) and start it from the Start menu. Your projects, settings, discussions and local history reopen from `%USERPROFILE%\.peerspec` unless you set `PEERSPEC_HOME`. The app reads and writes specifications in your chosen repository.

When you build from source, choose a folder according to which history you want to open.

| Purpose | PowerShell command |
| --- | --- |
| Keep a separate development profile across launches | `pwsh scripts/run-desktop.ps1 -DataDirectory "$HOME\.peerspec-dev"` |
| Reopen the installed app's default profile | `pwsh scripts/run-desktop.ps1 -DataDirectory "$HOME\.peerspec"` |
| Reopen the launcher's original profile in `%LOCALAPPDATA%\peerspec-demo-data` | `pwsh scripts/run-desktop.ps1` |

All three commands run the full app. The folder name only determines which saved state you see. The Windows build script passes an explicit directory, so if you normally use `PEERSPEC_HOME`, supply `-DataDirectory $env:PEERSPEC_HOME` to use that same folder. Close the other copy and back up the folder before opening it with a newer development build. Database upgrades may prevent older builds from reopening it.

## Windows installer

By default, `scripts/package-windows.ps1` builds the NSIS installer, `PeerSpec_<version>_x64-unsigned-setup.exe`, under `%LOCALAPPDATA%\peerspec-target\release\bundle\nsis\` and prints its path. Use the signed packaging mode below to publish automatic updates.

- **Per user, no administrator rights.** It installs to `%LOCALAPPDATA%\PeerSpec` (or the folder you choose), writes only to your own registry hive and creates a Start menu shortcut. There is no machine-wide mode.
- When upgrading the former **Peer Spec** installation, the installer reuses its registered folder, including a custom location. Windows lists the updated app as **PeerSpec**. Existing shortcuts to the app keep their launch arguments when renamed. The upgrade leaves the application data directory in place.
- **No WebView2.** PeerSpec runs on the Chromium engine it ships (CEF), so the installer neither bundles nor downloads WebView2. The CEF runtime files, the containment probe `peer-spec-probe.exe` (the app runs it from beside `peer-spec-desktop.exe` before agent turns) and the reviewed SQLite (linked into the executable) come with it. The installer is about 177 MB.
- **Notices.** The third-party notices, including the Phosphor license and Chromium's `cef\CREDITS.html`, and the CycloneDX software bill of materials (`sbom.cdx.json`) are installed in `THIRD_PARTY_NOTICES`. Settings → About names that folder.
- **Product license.** The installer puts the [Peer Spec license](../../LICENSE) in the installation folder as `LICENSE`.

## Updates

An installed public build reads `/releases/latest.json` from the HTTPS site chosen at packaging time. The manifest contains the version, notes, date, and each target's installer URL and updater signature. The default configuration in `crates/peer-spec-desktop/tauri.conf.json` has an empty endpoint list. Builds made with that configuration show that they have no update source in Settings → About → Updates. Install the first public build manually to move from one of those builds to automatic updates.

- **Checks.** About a minute after launch and then every six hours while **Check for updates automatically** is on (the default); **Check now** checks once at any time. The title bar shows **Update** when a newer version is found; **Later** hides it until the next launch.
- **Installing.** **Install and restart** downloads the installer while you keep working and verifies its signature against the public key pinned in `tauri.conf.json` (`plugins.updater.pubkey`), including the version it was signed for, so a feed cannot pass an older signed installer off as newer. Only a higher version is offered. Then the quit flow runs as for quitting (the same warning for running turns, queues, Git and source operations and drafts; **Keep working** cancels and keeps the download for this session). Confirming releases the data directory and starts the installer in passive mode (a progress window, no questions) outside PeerSpec's process job; PeerSpec reopens with the new version and the same launch arguments when it finishes. If the installer cannot be written, the update stays ready and you keep working; if it cannot start after the data directory was released, PeerSpec offers only **Quit**.
- **Your data.** Updating replaces the program files only; `~/.peerspec` (or the directory chosen with `--data-directory` or `PEERSPEC_HOME`) is kept.
- **Linux** `.deb` installations will show the same notice with **Download**, which opens the installer link in the browser. **macOS** installs the signed `.app.tar.gz` and restarts. Neither is validated yet.
- **Testing a feed.** `PEER_SPEC_UPDATE_FEED=<url of latest.json>` replaces the pinned feed for one launch, also in a development build. It must be HTTPS, or plain HTTP on `127.0.0.1`, `localhost` or `[::1]`; any other value is ignored and logged. Signatures are still required.

You can still update without the updater: install a newer release over the existing one. Close PeerSpec first, or let the installer close it.

### Background reinstall on Windows

The repository's `$install` skill defaults to reinstalling the app only. It reuses a verified current
installer when possible; extensions are included when requested. Routine reinstalls use native
NSIS silent mode, so you can continue working in other applications without mouse or keyboard
automation. Quit PeerSpec normally first and do not reopen it until the command finishes. The
script refuses a running PeerSpec process or another installer; it never force-quits either.
NSIS itself can close a process started during installation, which is why PeerSpec must stay closed.

After verifying the installer and its source, run:

```powershell
pwsh scripts/install-windows.ps1 -Installer $verifiedInstaller -InstallerSha256 $verifiedSha256 -InstallDirectory $existingInstallDirectory
```

The checksum must identify an already trusted artifact, not establish trust by itself. The script
requires the existing installation directory, keeps shortcuts, creates and verifies a unique backup
under `.build/application-backups/`, and compares the installed executable, probe, CEF library and
notices with the actual installer contents. It leaves the app closed to avoid taking focus. Its JSON
receipt records the artifact, destination, backup and installed extensions. A file check does not
verify app startup; launch from the existing shortcut when convenient.

For requested extensions, build their packages as described in [Extensions](extensions.md), then
build the small headless installer with the existing Windows environment and caches:

```powershell
$ToolName = 'build-extension-installer'
. ./scripts/windows-build-environment.ps1
Initialize-WindowsBuildEnvironment
cargo build --release --locked -p peer-spec-core --features specta --bin peer-spec-install-extensions
```

Pass the resulting executable as `-ExtensionInstaller`, the existing `-DataDirectory`, and matching
`-PluginPackage` / `-PluginSha256` arrays to `install-windows.ps1`. The headless tool uses the core's
normal non-waiting data-directory lock, package validation and replacement behavior. A new usable
extension starts enabled; a replacement retains its disabled preference. All packages are checked
before the first install, but the batch is not one transaction. Normal workbench startup recovery
and migrations can run. When installing extensions, the script first backs up the database and copies
`plugins/`, `plugins.json`, `plugin-preferences.json` and `plugin-data/` into the backup when present.

If the app was already upgraded, the tool can install just the requested extensions:

```powershell
& $extensionInstaller --data-directory $existingDataDirectory --package $approvedPackage $approvedSha256
```

Use only explicitly approved packages and retain a data backup before this direct invocation.
An in-use data directory is refused. No GUI, debugging port or network listener is needed, and the
tool never edits the extension registry directly.

Focused validation: `python scripts/test-install-windows.py` and
`pwsh scripts/test-core.ps1 -p peer-spec-core --bin peer-spec-install-extensions`.
The preflight checks do not execute a live installer; verify actual silent replacement separately
when no other installer or PeerSpec process is running.

## Backing up extension data

Close PeerSpec before copying its data directory (`~/.peerspec` by default). Keep the database, extension registry, packages, preferences and `plugin-data/` together. Back up your project folders separately. They contain imported documents, while private extension records and local file copies live in `plugin-data/`. Protect backups as you would the originals.

Updating an extension preserves its [private document data](extensions.md#private-document-data). Uninstalling the extension moves that data into a separate `.removed-…` folder inside `plugin-data/`. A fresh installation with the same ID cannot read the old data automatically.

## Uninstall

Open Windows **Settings → Apps → Installed apps**, find **PeerSpec** and choose **Uninstall**, or run `uninstall.exe` in the installation folder (`/S` runs it silently). It needs no administrator rights and removes the program files, the Start menu shortcut and the installer's registry entries.

Your data directory, `~/.peerspec` by default, is never touched by installing, updating or uninstalling. The uninstaller's **Delete the application data** checkbox is unchecked by default and, when checked, removes only `%APPDATA%\local.peerspec.desktop` and `%LOCALAPPDATA%\local.peerspec.desktop` (the web engine's profile) plus the installer's own registry keys. Deleting the PeerSpec data directory yourself also deletes history, settings, private extension records and saved local copies.

## Building

```powershell
pwsh scripts/package-windows.ps1 [-SkipFrontend]
```

It prepares the pinned CEF and the reviewed SQLite like `scripts/run-desktop.ps1` (both use `scripts/windows-build-environment.ps1`), writes the notices and SBOM with `scripts/release-inventory.py`, builds the release probe and runs `tauri build --bundles nsis` with `crates/peer-spec-desktop/tauri.package-windows.conf.json`. The first build downloads the pinned NSIS 3.11 and its plug-in into `%LOCALAPPDATA%\tauri` (recorded in `supply-chain/approvals.toml`). Use a short Cargo target directory; the script sets `%LOCALAPPDATA%\peerspec-target`.

The installer uses the Tauri default LZMA compression. Its stub embeds the unmodified LZMA SDK code under CPL-1.0 (weak copyleft, approved by the user on 2026-10-06); only changes to that code itself would have to be shared.

### Publishing a Windows release

1. Set the stable version in `crates/peer-spec-desktop/Cargo.toml`. Choose a permanent HTTPS origin for the update feed and your production updater identity before distributing the first public build. The updater public key in the release checkout must match the private key used on the signing machine.
2. On the signing machine, run the command below with the origin of the update feed, the thumbprint of your Windows code-signing certificate, and your issuer's timestamp service. Public packaging embeds the feed endpoint in the application, verifies the Authenticode installer signature, and signs the installer for its specific updater version.
3. Use `python scripts/update-feed.py publish --help` for the inputs to verify and promote the prepared feed. Serve the signed installer and `/releases/latest.json` at the configured origin.

```powershell
pwsh scripts/package-windows.ps1 -PublicSiteUrl $siteOrigin -CertificateThumbprint $thumbprint -TimestampUrl $timestampService -UpdateNotes "Describe this release"
```

Run `python scripts/test-package-windows.py` for the packaging workflow and `python scripts/test-update-feed.py` for signing and promotion. A live rollout also needs a signed two-version test on a disposable Windows installation. Install the older public build, publish the higher version, then use **Settings → About → Updates → Check now → Install and restart** and verify the reported version and retained data.

### Preparing a local test feed

1. Raise `version` in `crates/peer-spec-desktop/Cargo.toml`; the updater offers only a higher version.
2. Run `pwsh scripts/package-windows.ps1 [-UpdateNotes "<what changed>"] [-UpdateBaseUrl <url of the feed folder>]`. When the updater key exists, the script also writes `.build\release\x86_64-pc-windows-msvc\update-feed\`: the installer, its `.sig` and `latest.json` for that version. Without the key it warns that the feed was skipped and builds only the installer, as before. The base URL defaults to the folder of the pinned endpoint, or to `http://127.0.0.1:8787/` for local testing when none is pinned.
3. Serve the test folder on loopback using the command below.

The key is `%USERPROFILE%\.peerspec-release\updater.key` (outside the repository), or `TAURI_SIGNING_PRIVATE_KEY` (the key text or a path) with `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Its public half is `plugins.updater.pubkey`. Back the key up: installations accept only updates signed with it, so a lost key means reinstalling by hand, and a leaked key lets anyone who can serve the feed sign an update. To replace it, run `node desktop/node_modules/@tauri-apps/cli/tauri.js signer generate -w <path>` and put the new `.pub` content in `tauri.conf.json`; installations of builds with the old key then no longer accept updates.

`scripts/update-feed.py` signs installers with the Python standard library only, because the pinned Tauri CLI does not write the app version into the signature and the updater requires it (`requireSignedVersion`). `python scripts/update-feed.py verify --file <installer> --signature <installer>.sig --version <version>` checks a signed installer against the pinned key.

To try an update locally, serve the feed folder and point an installed build at it:

```powershell
python -m http.server 8787 --bind 127.0.0.1 --directory .build\release\x86_64-pc-windows-msvc\update-feed
$env:PEER_SPEC_UPDATE_FEED = 'http://127.0.0.1:8787/latest.json'; & "$env:LOCALAPPDATA\PeerSpec\peer-spec-desktop.exe"
```

Validate with `python scripts/test-update-feed.py` and `python scripts/test-dependency-gate.py`, then inspect the installer with `7z l <installer>` (no WebView2 files; `peer-spec-probe.exe`, `libcef.dll` and `THIRD_PARTY_NOTICES\` present). A per-user silent test into a disposable folder is `"<installer>" /S /D=<folder>`, then `<folder>\uninstall.exe /S`.
