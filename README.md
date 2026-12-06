# Peer Spec

A desktop application for writing and reviewing implementation specifications together with local coding agents (Codex, Claude Code, OpenCode). It adds project navigation, discussions anchored in the text, agent-authored proposals you accept or reject, and checked source history on top of the specification files in your own folders. Several people can share one specification over the LAN.

Peer Spec is source-available under the Apache License 2.0 with the Commons Clause. Individuals and companies can use and modify it internally. The clause restricts charging others for a product or service whose value comes entirely or substantially from Peer Spec. See the [project license](LICENSE) and [third-party notices](THIRD_PARTY_NOTICES.md).

## Status

The primary application is the Tauri desktop app in [`desktop/`](desktop/README.md) on the shared Rust core in `crates/peer-spec-core`; it runs daily on Windows. Linux and macOS builds, signing and packaging are still open.

Every specification, with what it delivers and its verified status, is listed in the **[specification index](.specs/README.md)**. Engineering rules and validation commands are in [AGENTS.md](AGENTS.md).

## Features

User-facing behavior is documented by area in [docs/features](docs/features/README.md): projects and catalog, reader, discussions, agent and proposals, collaboration, repositories, settings and storage, extensions, installation and upgrade. Each section names its focused validation command.

Extensions add file viewers and, as program extensions, a program that checks proposed files and gives agents tools. They are installed from a package file in Settings > Extensions; the SDK is in [`sdk/plugins`](sdk/plugins/README.md).

## Build and run (Windows)

Needs PowerShell 7, Visual Studio Build Tools (MSVC x64 and CMake), Python 3.11.4+, Node and Rust (version pinned in `rust-toolchain.toml`).

```powershell
pwsh scripts/run-desktop.ps1
```

This prepares CEF and the reviewed SQLite, builds the app and runs it with disposable state under `%LOCALAPPDATA%\peerspec-demo-data`. Useful options: `-DataDirectory`, `-SkipFrontend`, `-BuildOnly`.

```powershell
pwsh scripts/test-core.ps1 -p peer-spec-core <test-filter>   # focused core tests
node scripts/e2e/run.mjs [scenario...]                       # real-window scenarios, after -BuildOnly
```

Scenarios are described in [scripts/e2e/README.md](scripts/e2e/README.md). The macOS build (`scripts/run-desktop.sh`) and its core test script are listed in [AGENTS.md](AGENTS.md) and are not currently exercised.

## Local data

The app stores local state in its data directory: the SQLite database, captured objects, provider settings and run files, and presentation preferences. It is `--data-directory` if given, else `PEERSPEC_HOME`, else `~/.peerspec`. Only one Peer Spec application can use a data directory at a time, and network shares are refused. A store from before the current baseline is refused unmodified; **Start fresh** archives it beside the new one and never deletes it. Details are in [Settings and storage](docs/features/settings-and-storage.md). Specification files stay in the folders you select.
