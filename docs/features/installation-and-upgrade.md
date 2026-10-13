# Installation and upgrade

How the desktop app is installed, upgraded and removed. This section covers the Windows installer; the Linux `.deb` and the macOS `.dmg` are not built yet (SPEC-008 T5.2).

## Tauri app on macOS (local development)

On an Apple Silicon Mac with macOS 14+, Rust 1.98.1, Python 3.11+, Command Line Tools, npm and Node.js 22.13+, 24.x or 26+, run:

```sh
./scripts/run-desktop.sh
```

`CARGO_BIN` and `NODE_BIN` can select already-installed executables when they are not on PATH. The script installs locked frontend packages with lifecycle scripts disabled and builds Rust offline. Review the [dependency audit](../../supply-chain/reviews/2026-10-13-tauri-macos.md) again before accepting changed dependency pins.

The script produces `.build/cargo-desktop-macos/aarch64-apple-darwin/debug/bundle/macos/PeerSpec Tauri.app`, an ad-hoc signed development bundle using system WebKit, the bundled containment probe and reviewed SQLite. It does not build the Swift app or generate UniFFI bindings. Its bundle identifier is `local.peerspec.tauri`, separate from the native app. This is a debug app, not a notarized distribution or DMG.

Launches use `~/.peerspec` by default, or `PEERSPEC_HOME` when set. `--data-directory PATH` chooses another directory; `--build-only` builds without launching, and `--skip-frontend` reuses an existing `desktop/dist`. Use disposable data for smoke tests: the current core can upgrade an existing database.

Focused validation: `./scripts/run-desktop.sh --build-only`; `./scripts/test-core.sh -p peer-spec-desktop --features tauri/custom-protocol app_windows::tests`; `./scripts/test-core.sh -p peer-spec-desktop --features tauri/custom-protocol content::`. In the real bundle, open the untrusted project under `scripts/e2e/fixtures/reading-project`, inspect the Design document and Mermaid diagram, switch Read/Source, search with Cmd+F, open settings with Cmd+, and quit/reopen with the same disposable data.

### Migrating existing native data

The native and Tauri interfaces use the same core database format. Tauri opens `~/.peerspec` and applies the existing transactional upgrade while preserving registered projects, discussions, drafts and settings. Close the native app first: the two interfaces cannot open the same data directory together. A newer core can upgrade the database beyond what an older native build accepts; keep a verified backup before switching. To try Tauri separately, use a verified snapshot with an explicit `--data-directory`. A safe snapshot requires the source application's exclusive data-directory lock, a SQLite backup that includes committed WAL data, the durable companion files, and integrity checks; copying a live database file alone is insufficient. Runtime locks, holder metadata and agent leases must not be copied. Opening the snapshot lets the core apply its existing transactional schema upgrade.

This separates application history, drafts and settings. Registered projects still point to the same source folders: accepted edits in either interface change those shared files. Missing project folders remain missing until explicitly relocated. Queued work starts paused and requires Resume.

## Windows installer

`scripts/package-windows.ps1` builds one NSIS installer, `Peer Spec_<version>_x64-unsigned-internal-setup.exe`, under `%LOCALAPPDATA%\peerspec-target\release\bundle\nsis\` and prints its path. Builds made before signing exists (T5.3) carry `unsigned-internal` in the file name and are not for customers.

- **Per user, no administrator rights.** It installs to `%LOCALAPPDATA%\Peer Spec` (or the folder you choose), writes only to your own registry hive and creates a Start menu shortcut. There is no machine-wide mode.
- **No WebView2.** Peer Spec runs on the Chromium engine it ships (CEF), so the installer neither bundles nor downloads WebView2. The CEF runtime files, the containment probe `peer-spec-probe.exe` (the app runs it from beside `peer-spec-desktop.exe` before agent turns) and the reviewed SQLite (linked into the executable) come with it. The installer is about 177 MB.
- **Notices.** The third-party notices (`THIRD_PARTY_NOTICES.txt`, `RUST_NOTICES.txt`, Chromium's `cef\CREDITS.html`) and the software bill of materials (`sbom.cdx.json`, CycloneDX) are installed in the `THIRD_PARTY_NOTICES` folder of the installation folder. Settings → About names that folder.
- **Project license.** See the [repository license](../../LICENSE).

## Upgrade and uninstall keep your data

Install a newer release over the existing one; there is no update check and nothing is downloaded (the updater is SPEC-013). Close Peer Spec first, or let the installer close it. Upgrading replaces the program files only.

Your data directory, `~/.peerspec` by default (or the one chosen with `--data-directory` or `PEERSPEC_HOME`), is never touched by installing, upgrading or uninstalling. The uninstaller's **Delete the application data** checkbox is unchecked by default and, when checked, removes only `%APPDATA%\local.peerspec.desktop` and `%LOCALAPPDATA%\local.peerspec.desktop` plus the installer's own registry keys. It does not remove `~/.peerspec`, so to delete your specifications' history and settings delete that folder yourself.

## Building

```powershell
pwsh scripts/package-windows.ps1 [-SkipFrontend]
```

It prepares the pinned CEF and the reviewed SQLite like `scripts/run-desktop.ps1` (both use `scripts/windows-build-environment.ps1`), writes the notices and SBOM with `scripts/release-inventory.py`, builds the release probe and runs `tauri build --bundles nsis` with `crates/peer-spec-desktop/tauri.package-windows.conf.json`. The first build downloads the pinned NSIS 3.11 and its plug-in into `%LOCALAPPDATA%\tauri` (recorded in `supply-chain/approvals.toml`). Use a short Cargo target directory; the script sets `%LOCALAPPDATA%\peerspec-target`.

The installer uses the Tauri default LZMA compression. Its stub embeds the unmodified LZMA SDK code under CPL-1.0 (weak copyleft, approved by the user on 2026-10-06); only changes to that code itself would have to be shared.

Validate with `python scripts/test-dependency-gate.py`, then inspect the installer with `7z l <installer>` (no WebView2 files; `peer-spec-probe.exe`, `libcef.dll` and `THIRD_PARTY_NOTICES\` present). A per-user silent test into a disposable folder is `"<installer>" /S /D=<folder>`, then `<folder>\uninstall.exe /S`.
