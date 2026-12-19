# PeerSpec

PeerSpec is a desktop app for spec-driven development. Review Markdown specifications and HTML designs with teammates over a local network. Each person can use their own Codex CLI, Claude Code or OpenCode setup.

[Website](https://peerspec.byintent.dev/) · [Feature guide](docs/features/README.md) · [Plugin SDK](sdk/plugins/README.md) · [Build and run](#build-and-run)

## Install

- [Windows x64 installer, unsigned](https://github.com/stefan-foo/peer-spec/releases/download/v0.0.2/PeerSpec_0.0.2_x64-unsigned-setup.exe)
- [macOS 14+ on Apple silicon (0.0.1)](https://github.com/stefan-foo/peer-spec/releases/download/v0.0.1/PeerSpec_0.0.1_macOS_arm64.zip)
- [Android 10+ companion](https://github.com/stefan-foo/peer-spec/releases/download/v0.0.2/PeerSpec_0.1.1_android.apk) · [Pairing guide](docs/features/phone-access.md)

[Release notes and checksums](https://github.com/stefan-foo/peer-spec/releases/tag/v0.0.2) · [Installation and upgrade](docs/features/installation-and-upgrade.md)

## Project access and storage

PeerSpec reads `.specs/`, `specs/`, `openspec/changes/` and `openspec/specs/` by default. Configure other folders in [Specification locations](docs/features/projects-and-catalog.md).

Untrusted projects allow reading and comments with agents disabled. In a trusted project, [agent edits](docs/features/agent-and-proposals.md#in-place-edits-and-undo) can change files directly. `/ask` requests an answer without edits. It does not restrict file permissions. Cloud providers may receive prompts and project content.

Specifications stay in your repository. PeerSpec stores settings, discussions and [history](docs/features/settings-and-storage.md) locally, by default in `%USERPROFILE%\.peerspec` on Windows.

## Build and run

Install [Rust 1.98.1](rust-toolchain.toml) via rustup and Node.js with npm (24.x recommended). Run the commands from the repository root.

### Windows x64

Install PowerShell 7, Python 3.11.4 or later, and Visual Studio Build Tools with MSVC x64 and **C++ CMake tools for Windows**.

```powershell
pwsh scripts/run-desktop.ps1 -DataDirectory "$HOME\.peerspec-dev"
```

This keeps development data separate. Edits still affect your project files. [Back up the installed app’s data](docs/features/installation-and-upgrade.md#choose-a-windows-data-folder) before opening it with a newer build.

### macOS 14 or later on Apple silicon

Install the Xcode Command Line Tools and Python 3.11 or later. The build script runs Cargo offline, so fetch the locked Rust dependencies before the first build.

```sh
cargo fetch --locked --target aarch64-apple-darwin
./scripts/run-desktop.sh
```

## Development

[Engineering guide](AGENTS.md) · [Specification index](.specs/README.md) · [Desktop test scenarios](scripts/e2e/README.md)

Contact [byintentdev@gmail.com](mailto:byintentdev@gmail.com).

## License

PeerSpec is source-available under the [PeerSpec license](LICENSE). You can use, modify, and share it under those terms, including within a company. You cannot sell PeerSpec or charge for a product or service whose value comes entirely or substantially from PeerSpec. Dependencies retain their [third-party notices](THIRD_PARTY_NOTICES.md).
