# PeerSpec

PeerSpec is a desktop app for writing and reviewing software specifications in your repository. Select a passage to discuss it with a teammate or ask a coding agent how the code works today.

[Website](https://peerspec.byintent.dev/) · [Install](#install) · [Build and run](#build-and-run) · [Try it out](#try-it-out) · [Feature guide](docs/features/README.md) · [Extension SDK](sdk/plugins/README.md)

## Install

For everyday use, [download PeerSpec for Windows x64](https://github.com/stefan-foo/peer-spec/releases/download/v0.0.1/PeerSpec_0.0.1_x64-setup.exe), run the installer and open **PeerSpec** from the Start menu. Choose **Add project…** and select your repository. You do not need Rust, Node.js or a coding agent to read and discuss a specification.

The desktop app keeps your settings, discussions and local history in `%USERPROFILE%\.peerspec` by default. Your specification files stay in the project you opened.

[Download the Android companion](https://github.com/stefan-foo/peer-spec/releases/download/v0.0.1/PeerSpec_0.1.0_android.apk) for Android 10 or later. On the PC, open **Settings → Remote control → Turn on and pair**. Connect both devices to the same Wi-Fi network, choose the PC on the phone and confirm that the codes match. See the [pairing guide](docs/features/phone-access.md) and [release checksums](https://github.com/stefan-foo/peer-spec/releases/tag/v0.0.1).

## What counts as the latest shipment status?

“Show the latest shipment status” sounds clear until yesterday’s *In transit* scan arrives after today’s *Delivered* scan.

Select that sentence and ask your agent which timestamps the carrier sends. A teammate can weigh in on what customers should see. Keep the [discussion](docs/features/discussions.md) on the passage and commit the revised rule alongside the code.

> Order events by the carrier’s scan time. Include late scans in the shipment history. An older scan must never change *Delivered* back to *In transit*.

## Build and run

Install [Rust 1.98.1](rust-toolchain.toml) via rustup and Node.js with npm (24.x recommended). Run the commands for your platform from the repository root to build a development version.

### Windows x64

Install PowerShell 7, Python 3.11.4 or later, and Visual Studio Build Tools with MSVC x64 and **C++ CMake tools for Windows**.

```powershell
pwsh scripts/run-desktop.ps1 -DataDirectory "$HOME\.peerspec-dev"
```

This builds the full app with Chromium (CEF) and SQLite. Open your own repository and use the same command each time to keep your development settings and discussions. Edits still change the files in that repository.

To use the installed app's data instead, close PeerSpec and back up the data folder first. A newer build may upgrade it. See [choosing a data folder](docs/features/installation-and-upgrade.md#choose-a-windows-data-folder) for the exact commands.

### macOS 14 or later on Apple silicon

Install the Xcode Command Line Tools and Python 3.11 or later. The build script runs Cargo offline, so fetch the locked Rust dependencies before the first build.

```sh
cargo fetch --locked --target aarch64-apple-darwin
./scripts/run-desktop.sh
```

See [Installation and upgrade](docs/features/installation-and-upgrade.md) for build options, the Windows installer, and updates.

## Try it out

You can read and comment on PeerSpec’s own specifications without setting up an agent.

1. Choose **Add project…**, select this repository’s root folder, and choose **Don’t trust**, then **Add**.
2. Open **SPEC-035** and select `requirements.md`. Find [the rule for Undo](.specs/SPEC-035-agent-access-and-tools/requirements.md#d5-edit-automatically-edits-in-place-with-undo).
3. In **Read** mode, select a sentence and press **C** to start a discussion. Post a comment such as “What happens if I edit the same file before I click Undo?”

For your own project, put a file such as `requirements.md` in `.specs/my-feature/` or `specs/my-feature/`. PeerSpec [discovers these locations](docs/features/projects-and-catalog.md) by default, along with `openspec/changes/` for proposals and `openspec/specs/` for current capabilities.

**To use an agent**, install one of the supported tools (Codex CLI for ChatGPT, Claude Code, or OpenCode) and configure it in **Settings → Providers**. In a trusted project, select a passage and press **A**. Start your message with `/ask` for an answer only. An [edit request](docs/features/agent-and-proposals.md#in-place-edits-and-undo) can change local files directly.

## More ways to review a spec

- **[Review a design](docs/features/design.md).** Open an HTML prototype, point to a control, and ask for a change. Compare versions side by side.
- **[Work with a teammate](docs/features/collaboration.md).** Share a spec over your private network. PeerSpec shows when you’re on different Git commits or have uncommitted changes.
- **Continue on Android.** Pair your phone over Wi-Fi to read a draft and ask a question about a passage. Your computer runs the agent. [Build and install the Android app](android/README.md).
- **[Build a viewer](examples/plugins/hello-viewer/README.md).** The Hello viewer example renders each property in a `.hello.json` file as a card you can discuss.

## Where your data lives

Your specs stay in the folders you choose. PeerSpec keeps discussions, settings, and [local history](docs/features/settings-and-storage.md) on your computer. If you use a cloud model, your agent can send prompts and relevant project content to the provider.

## Development

[Engineering guide](AGENTS.md) · [Specification index](.specs/README.md) · [Desktop test scenarios](scripts/e2e/README.md)

## License

PeerSpec is source-available under the [PeerSpec license](LICENSE). You can use, modify, and share it under those terms, including within a company. You cannot sell PeerSpec or charge for a product or service whose value comes entirely or substantially from PeerSpec. Dependencies retain their [third-party notices](THIRD_PARTY_NOTICES.md).
