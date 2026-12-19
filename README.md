# PeerSpec

PeerSpec is a desktop workbench for spec-driven development. Write requirements in your repository, try out a web design, and turn the decisions into implementation tasks. Bring a teammate or a coding agent into the discussion right where a question comes up.

![A discussion pinned to a shipment requirement in the PeerSpec workbench](website/assets/workspace-overview-1260.webp)

## From a first draft to a plan

Suppose a requirement says “Show the latest shipment status.” What happens if a scan from yesterday arrives after the package was delivered?

1. **Ask about the passage.** Select the line and ask your agent which timestamps the carrier sends. The [discussion](docs/features/discussions.md) stays with the passage as you revise it.
2. **Agree on the rule.** [Invite a teammate](docs/features/collaboration.md) over your private network. You can match Git commits so both agents see the same code. An editor’s agent can propose a change for the host to review.
3. **Try the design.** Open an [HTML prototype](docs/features/design.md), point to the status label, and ask for a revision. Compare versions side by side or inspect the HTML diff.
4. **Write down the decision.** Capture the rule, edge cases, and implementation tasks in the specification files. Review the changes in Git and use your usual coding tools to implement the plan.

Connect [ChatGPT through the Codex CLI, Claude Code, or OpenCode](docs/features/agent-and-proposals.md). Use your own skills, ask for an answer only, or let the agent edit your local specification and review what changed.

The [Android companion](android/README.md) lets you read specifications and continue discussions over a private network. Your computer serves the files and runs the agent. See [pairing and revoking access](docs/features/phone-access.md).

For a custom format, use the [extension SDK](sdk/plugins/README.md) and [examples](examples/plugins/) to build a viewer or a validator. For example, a decision table could flag a proposed rule that leaves a shipment state unhandled.

## Build and run

On Windows, install PowerShell 7, Visual Studio Build Tools with MSVC x64 and CMake, Python 3.11.4 or later, Node.js, and the Rust toolchain pinned in [rust-toolchain.toml](rust-toolchain.toml). From the repository root, run

```powershell
pwsh scripts/run-desktop.ps1
```

The script prepares CEF and SQLite, builds PeerSpec, and opens it with disposable state under `%LOCALAPPDATA%\peerspec-demo-data`. Use `-DataDirectory` to choose another directory, `-BuildOnly` to skip launching, or `-SkipFrontend` to reuse an existing interface build.

For the Apple silicon build, Windows installer, and upgrade instructions, see [Installation and upgrade](docs/features/installation-and-upgrade.md). The [feature guide](docs/features/README.md) lists focused checks. The [specification index](.specs/README.md), [engineering guide](AGENTS.md), and [desktop scenarios](scripts/e2e/README.md) cover development and testing.

To preview the [website](website/index.html), run `python -m http.server 8188 --bind 127.0.0.1 --directory website` and open [the local preview](http://127.0.0.1:8188/).

## Where your data lives

Specification files stay in the folders you choose. PeerSpec stores discussions, history, settings, and run data on your computer. When you use a cloud model, the agent can send prompts and relevant project content to its provider.

PeerSpec uses `--data-directory` when supplied, then `PEERSPEC_HOME`, then `~/.peerspec`. Only one instance can use a data directory at a time. Network shares are refused. **Start fresh** archives an incompatible store before creating a new one. See [Settings and storage](docs/features/settings-and-storage.md).

## License

The [PeerSpec license](LICENSE) applies to all first-party code and documentation. You can use, modify, and share PeerSpec under its terms, including within a company. You cannot charge others for PeerSpec or for a product or service whose value comes entirely or substantially from PeerSpec. This includes rebranding the app for resale or offering it as a paid hosted service.

PeerSpec is source-available. The Apache License 2.0 and the Commons Clause form a single set of terms. See [third-party notices](THIRD_PARTY_NOTICES.md) for dependencies.
